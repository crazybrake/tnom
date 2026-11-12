use im_app::action::Action;
use im_app::worker::SetupInput;
use im_core::client::ConnectionInfo;
use im_core::server_code::{is_server_code, ServerCode};
use im_wire::Token;
use zeroize::Zeroizing;

#[derive(Clone, Copy)]
enum Stage {
    Password,
    Confirmation,
    Endpoint,
    Pin,
    Enrollment,
    LinkPassword,
}

/// Service values from the environment in debug mode, so that a test
/// setup needs no typing. Each value is used once.
#[derive(Default)]
pub struct SetupPresets {
    pub endpoint: Option<String>,
    pub pin: Option<Zeroizing<String>>,
    pub enrollment: Option<Zeroizing<String>>,
}

pub struct Wizard {
    stage: Stage,
    first: bool,
    incomplete: bool,
    enroll: bool,
    link: bool,
    pub input: Zeroizing<String>,
    password: Zeroizing<String>,
    endpoint: String,
    pin: Option<Token>,
}

impl Wizard {
    pub fn new(first: bool) -> Self {
        Self {
            stage: Stage::Password,
            first,
            incomplete: false,
            enroll: false,
            link: false,
            input: Zeroizing::new(String::new()),
            password: Zeroizing::new(String::new()),
            endpoint: String::new(),
            pin: None,
        }
    }

    pub fn incomplete() -> Self {
        let mut wizard = Self::new(false);
        wizard.incomplete = true;
        wizard.stage = Stage::Endpoint;
        wizard
    }

    /// The hidden input of `/enroll` in a running client.
    pub fn enroll() -> Self {
        let mut wizard = Self::new(false);
        wizard.enroll = true;
        wizard.stage = Stage::Enrollment;
        wizard
    }

    /// The hidden password input of `/device link`.
    pub fn link_password() -> Self {
        let mut wizard = Self::new(false);
        wizard.link = true;
        wizard.stage = Stage::LinkPassword;
        wizard
    }

    /// Fills the endpoint, pin, and enrollment steps from the presets,
    /// never a password and never `/enroll`. A refused value is gone, so
    /// the person types it.
    pub fn take_presets(
        &mut self,
        presets: &mut SetupPresets,
    ) -> Result<Option<Action>, &'static str> {
        if self.enroll || self.link {
            return Ok(None);
        }
        loop {
            let value = match self.stage {
                Stage::Endpoint => {
                    presets.endpoint.take().map(Zeroizing::new)
                }
                Stage::Pin => presets.pin.take(),
                Stage::Enrollment => presets.enrollment.take(),
                Stage::Password
                | Stage::Confirmation
                | Stage::LinkPassword => None,
            };
            let Some(value) = value else {
                return Ok(None);
            };
            self.input.clear();
            self.input.push_str(&value);
            match self.submit() {
                Ok(Some(action)) => return Ok(Some(action)),
                Ok(None) => {}
                Err(message) => {
                    self.input.clear();
                    return Err(message);
                }
            }
        }
    }

    pub fn is_enroll(&self) -> bool {
        self.enroll
    }

    pub fn is_link(&self) -> bool {
        self.link
    }

    pub fn hint(&self) -> &'static str {
        if self.link {
            " Enter continue · Esc cancel"
        } else if self.enroll {
            " Enter save · Esc cancel"
        } else {
            " Enter continue · Ctrl-C quit"
        }
    }

    pub fn is_incomplete(&self) -> bool {
        self.incomplete
    }

    pub fn takes_password(&self) -> bool {
        matches!(self.stage, Stage::Password | Stage::Confirmation)
    }

    pub fn title(&self) -> &'static str {
        if self.link {
            "Link a device"
        } else if self.enroll {
            "New enrollment secret"
        } else if self.incomplete {
            "Complete encrypted profile"
        } else if self.first {
            "Create encrypted profile"
        } else {
            "Unlock encrypted profile"
        }
    }

    pub fn label(&self) -> &'static str {
        match self.stage {
            Stage::Password | Stage::LinkPassword => "Password:",
            Stage::Confirmation => "Confirm password:",
            Stage::Endpoint => "Server code, or endpoint host:port",
            Stage::Pin => "TLS pin:",
            Stage::Enrollment => "Enrollment:",
        }
    }

    // A server code holds the enrollment secret, so it is hidden.
    pub fn masked(&self) -> bool {
        matches!(
            self.stage,
            Stage::Password
                | Stage::Confirmation
                | Stage::Enrollment
                | Stage::LinkPassword
        ) || (matches!(self.stage, Stage::Endpoint)
            && is_server_code(&self.input))
    }

    pub fn submit(&mut self) -> Result<Option<Action>, &'static str> {
        match self.stage {
            Stage::Password => {
                if self.input.is_empty()
                    || (self.first && self.input.len() < 12)
                {
                    return Err("Use at least 12 password bytes");
                }
                self.password =
                    Zeroizing::new(std::mem::take(&mut *self.input));
                if self.first {
                    self.stage = Stage::Confirmation;
                } else {
                    return Ok(Some(Action::Unlock {
                        password: std::mem::replace(
                            &mut self.password,
                            Zeroizing::new(String::new()),
                        ),
                        setup: None,
                    }));
                }
            }
            Stage::LinkPassword => {
                if self.input.is_empty() {
                    return Err("Type the password of this profile");
                }
                let password =
                    Zeroizing::new(std::mem::take(&mut *self.input));
                return Ok(Some(Action::LinkPassword(password)));
            }
            Stage::Confirmation => {
                if self.input.as_str() != self.password.as_str() {
                    self.input.clear();
                    return Err("Passwords do not match");
                }
                self.input.clear();
                self.stage = Stage::Endpoint;
            }
            Stage::Endpoint => {
                if is_server_code(&self.input) {
                    let code = self.decode()?;
                    self.input.clear();
                    return Ok(Some(
                        self.finish(code.connection, code.enrollment),
                    ));
                }
                if self.input.is_empty() || self.input.len() > 1024 {
                    return Err("Enter a service endpoint host:port");
                }
                self.endpoint = std::mem::take(&mut *self.input);
                self.stage = Stage::Pin;
            }
            Stage::Pin => {
                self.pin = Some(token(self.input.as_str())?);
                self.input.clear();
                self.stage = Stage::Enrollment;
            }
            Stage::Enrollment => {
                if self.enroll && is_server_code(&self.input) {
                    let code = self.decode()?;
                    self.input.clear();
                    return Ok(Some(Action::EnrollCode(code)));
                }
                let enrollment = token(self.input.as_str())?;
                self.input.clear();
                if self.enroll {
                    return Ok(Some(Action::Enroll(enrollment)));
                }
                let connection = ConnectionInfo {
                    endpoint: std::mem::take(&mut self.endpoint),
                    pin: self.pin.take().ok_or("Enter the TLS pin")?,
                };
                return Ok(Some(self.finish(connection, enrollment)));
            }
        }
        Ok(None)
    }
}

impl Wizard {
    // A refused code is gone, so the person pastes it again.
    fn decode(&mut self) -> Result<ServerCode, &'static str> {
        ServerCode::decode(&self.input).map_err(|error| {
            self.input.clear();
            error.description()
        })
    }

    // The action that ends the first start or the completion form.
    fn finish(
        &mut self,
        connection: ConnectionInfo,
        enrollment: Token,
    ) -> Action {
        let setup = SetupInput { connection, enrollment };
        if self.incomplete {
            return Action::Setup(setup);
        }
        Action::Unlock {
            password: std::mem::replace(
                &mut self.password,
                Zeroizing::new(String::new()),
            ),
            setup: Some(setup),
        }
    }
}

fn token(text: &str) -> Result<Token, &'static str> {
    serde_json::from_value(serde_json::Value::String(text.to_owned()))
        .map_err(|_| "Enter a canonical 32-byte base64url value")
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_core::server_code::ServerCode;

    fn presets() -> SetupPresets {
        SetupPresets {
            endpoint: Some("127.0.0.1:7443".into()),
            pin: Some(Zeroizing::new("A".repeat(43))),
            enrollment: Some(Zeroizing::new("Q".repeat(43))),
        }
    }

    #[test]
    fn presets_fill_the_service_steps_after_the_password() {
        let mut wizard = Wizard::new(true);
        let mut presets = presets();
        assert!(matches!(wizard.take_presets(&mut presets), Ok(None)));
        for text in ["long password 1", "long password 1"] {
            wizard.input.push_str(text);
            assert!(matches!(wizard.submit(), Ok(None)));
        }
        let Ok(Some(Action::Unlock { setup: Some(setup), .. })) =
            wizard.take_presets(&mut presets)
        else {
            panic!("expected an unlock with setup");
        };
        assert_eq!(setup.connection.endpoint, "127.0.0.1:7443");
        assert!(presets.pin.is_none() && presets.enrollment.is_none());
    }

    #[test]
    fn a_bad_preset_is_used_once_and_then_typed() {
        let mut wizard = Wizard::incomplete();
        let mut presets = presets();
        presets.pin = Some(Zeroizing::new("short".into()));
        assert!(wizard.take_presets(&mut presets).is_err());
        assert!(matches!(wizard.take_presets(&mut presets), Ok(None)));
        assert_eq!(wizard.label(), "TLS pin:");
    }

    #[test]
    fn presets_never_fill_enroll() {
        let mut wizard = Wizard::enroll();
        let mut presets = presets();
        assert!(matches!(wizard.take_presets(&mut presets), Ok(None)));
        assert!(presets.enrollment.is_some());
    }

    fn code() -> Zeroizing<String> {
        ServerCode {
            connection: ConnectionInfo {
                endpoint: "chat.example:7443".into(),
                pin: im_wire::Fixed([1; 32]),
            },
            enrollment: im_wire::Fixed([3; 32]),
        }
        .encode()
    }

    #[test]
    fn a_server_code_finishes_the_first_start_form() {
        let mut wizard = Wizard::new(true);
        for text in ["long password 1", "long password 1"] {
            wizard.input.push_str(text);
            assert!(matches!(wizard.submit(), Ok(None)));
        }
        assert_eq!(wizard.label(), "Server code, or endpoint host:port");
        wizard.input.push_str(&code());
        let Ok(Some(Action::Unlock { setup: Some(s), .. })) =
            wizard.submit()
        else {
            panic!("expected an unlock with setup");
        };
        assert_eq!(s.connection.endpoint, "chat.example:7443");
        assert!(wizard.input.is_empty());
    }

    #[test]
    fn a_bad_server_code_shows_its_reason() {
        let mut wizard = Wizard::incomplete();
        wizard.input.push_str("ims1:AAAA");
        assert_eq!(
            wizard.submit().err(),
            Some("The server code is damaged; copy it again")
        );
        assert!(wizard.input.is_empty());
    }

    #[test]
    fn the_enroll_form_takes_a_server_code() {
        let mut wizard = Wizard::enroll();
        wizard.input.push_str(&code());
        let Ok(Some(Action::EnrollCode(code))) = wizard.submit() else {
            panic!("expected an enroll code");
        };
        assert_eq!(code.enrollment, im_wire::Fixed([3; 32]));
    }
}
