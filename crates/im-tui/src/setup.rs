use im_app::action::Action;
use im_app::worker::SetupInput;
use im_core::client::ConnectionInfo;
use im_wire::Token;
use zeroize::Zeroizing;

#[derive(Clone, Copy)]
enum Stage {
    Password,
    Confirmation,
    Endpoint,
    Pin,
    Enrollment,
}

pub struct Wizard {
    stage: Stage,
    first: bool,
    incomplete: bool,
    enroll: bool,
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

    pub fn is_enroll(&self) -> bool {
        self.enroll
    }

    pub fn hint(&self) -> &'static str {
        if self.enroll {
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
        if self.enroll {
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
            Stage::Password => "Password:",
            Stage::Confirmation => "Confirm password:",
            Stage::Endpoint => "Endpoint:",
            Stage::Pin => "TLS pin:",
            Stage::Enrollment => "Enrollment:",
        }
    }

    pub fn masked(&self) -> bool {
        matches!(
            self.stage,
            Stage::Password | Stage::Confirmation | Stage::Enrollment
        )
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
            Stage::Confirmation => {
                if self.input.as_str() != self.password.as_str() {
                    self.input.clear();
                    return Err("Passwords do not match");
                }
                self.input.clear();
                self.stage = Stage::Endpoint;
            }
            Stage::Endpoint => {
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
                let enrollment = token(self.input.as_str())?;
                self.input.clear();
                if self.enroll {
                    return Ok(Some(Action::Enroll(enrollment)));
                }
                let setup = SetupInput {
                    connection: ConnectionInfo {
                        endpoint: std::mem::take(&mut self.endpoint),
                        pin: self.pin.take().ok_or("Enter the TLS pin")?,
                    },
                    enrollment,
                };
                if self.incomplete {
                    return Ok(Some(Action::Setup(setup)));
                }
                return Ok(Some(Action::Unlock {
                    password: std::mem::replace(
                        &mut self.password,
                        Zeroizing::new(String::new()),
                    ),
                    setup: Some(setup),
                }));
            }
        }
        Ok(None)
    }
}

fn token(text: &str) -> Result<Token, &'static str> {
    serde_json::from_value(serde_json::Value::String(text.to_owned()))
        .map_err(|_| "Enter a canonical 32-byte base64url value")
}
