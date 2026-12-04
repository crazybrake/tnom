use im_app::action::Action;
use im_app::onboard;
use im_app::worker::{
    CodeInput, LinkInput, SetupInput, Start, VoucherInput,
};
use im_core::client::ConnectionInfo;
use im_core::group::link_code::is_link_code;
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
    LinkName,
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
    /// The password of a device removal, not of a link.
    remove: bool,
    pub input: Zeroizing<String>,
    password: Zeroizing<String>,
    endpoint: String,
    pin: Option<Token>,
    /// A link code that waits for the name of this device.
    link_code: Option<Zeroizing<String>>,
    /// The form sent its action and waits: it takes no input.
    working: bool,
}

impl Wizard {
    pub fn new(first: bool) -> Self {
        Self {
            stage: Stage::Password,
            first,
            incomplete: false,
            enroll: false,
            link: false,
            remove: false,
            input: Zeroizing::new(String::new()),
            password: Zeroizing::new(String::new()),
            endpoint: String::new(),
            pin: None,
            link_code: None,
            working: false,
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

    /// The hidden password input of `/device remove NAME`.
    pub fn remove_password() -> Self {
        let mut wizard = Self::link_password();
        wizard.remove = true;
        wizard
    }

    pub fn is_remove(&self) -> bool {
        self.remove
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
                | Stage::LinkPassword
                | Stage::LinkName => None,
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

    /// A line above the password of a new profile: it has no backup.
    pub fn note(&self) -> Option<&'static str> {
        let creates = self.first && !self.link && !self.enroll;
        (creates
            && !self.incomplete
            && matches!(self.stage, Stage::Password))
        .then_some(im_app::onboard::NO_BACKUP)
    }

    pub fn is_incomplete(&self) -> bool {
        self.incomplete
    }

    pub fn takes_password(&self) -> bool {
        matches!(self.stage, Stage::Password | Stage::Confirmation)
    }

    pub fn title(&self) -> &'static str {
        if self.remove {
            "Remove a device"
        } else if self.link {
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
        if self.working {
            return "Working...";
        }
        match self.stage {
            Stage::Password | Stage::LinkPassword => "Password:",
            Stage::Confirmation => "Confirm password:",
            Stage::Endpoint => {
                "Server, voucher, link or chat code, or host:port"
            }
            Stage::LinkName => "Name of this device:",
            Stage::Pin => "TLS pin:",
            Stage::Enrollment => "Enrollment:",
        }
    }

    // A server code holds the enrollment secret, a link code holds a
    // link secret, and a voucher holds a right: all are hidden.
    pub fn masked(&self) -> bool {
        matches!(
            self.stage,
            Stage::Password
                | Stage::Confirmation
                | Stage::Enrollment
                | Stage::LinkPassword
        ) || (matches!(self.stage, Stage::Endpoint)
            && (is_server_code(&self.input)
                || is_link_code(self.input.trim())
                || onboard::is_voucher_code(&self.input)
                || onboard::is_chat_code(&self.input)))
    }

    /// Sends the current step. After an action the form waits and
    /// takes no input, so typed text cannot go anywhere.
    pub fn submit(&mut self) -> Result<Option<Action>, &'static str> {
        if self.working {
            return Ok(None);
        }
        let result = self.submit_stage();
        if matches!(result, Ok(Some(_))) {
            self.working = true;
        }
        result
    }

    pub fn is_working(&self) -> bool {
        self.working
    }

    /// The action failed: the form takes input again.
    pub fn resume(&mut self) {
        self.working = false;
        self.input.clear();
    }

    pub fn insert(&mut self, character: char) {
        if !self.working {
            self.input.push(character);
        }
    }

    pub fn erase(&mut self) {
        if !self.working {
            self.input.pop();
        }
    }

    pub fn paste(&mut self, text: &str) {
        if !self.working {
            self.input.push_str(text);
        }
    }

    fn submit_stage(&mut self) -> Result<Option<Action>, &'static str> {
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
                if self.remove {
                    return Ok(Some(Action::RemovePassword(password)));
                }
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
                if is_link_code(self.input.trim()) {
                    if let Err(message) =
                        onboard::check_link_code(self.input.trim())
                    {
                        self.input.clear();
                        return Err(message);
                    }
                    self.link_code = Some(Zeroizing::new(std::mem::take(
                        &mut *self.input,
                    )));
                    self.stage = Stage::LinkName;
                    return Ok(None);
                }
                if onboard::is_voucher_code(&self.input) {
                    if let Err(message) =
                        onboard::check_voucher_code(&self.input)
                    {
                        self.input.clear();
                        return Err(message);
                    }
                    // The taken buffer is wiped when it drops.
                    let taken =
                        Zeroizing::new(std::mem::take(&mut *self.input));
                    let code = Zeroizing::new(taken.trim().to_owned());
                    let voucher = VoucherInput { code };
                    return Ok(Some(self.start(Start::Voucher(voucher))));
                }
                if onboard::is_chat_code(&self.input) {
                    let taken =
                        Zeroizing::new(std::mem::take(&mut *self.input));
                    let code = Zeroizing::new(taken.trim().to_owned());
                    let chat = CodeInput { code };
                    return Ok(Some(self.start(Start::Code(chat))));
                }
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
            Stage::LinkName => {
                onboard::check_device_name(&self.input)?;
                let code =
                    self.link_code.take().ok_or("Enter the code")?;
                let name = self.input.trim().to_owned();
                self.input.clear();
                let link = LinkInput { code, name };
                return Ok(Some(self.start(Start::Link(link))));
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
        self.start(Start::Server(setup))
    }

    fn start(&mut self, start: Start) -> Action {
        if self.incomplete {
            return Action::Setup(start);
        }
        Action::Unlock {
            password: std::mem::replace(
                &mut self.password,
                Zeroizing::new(String::new()),
            ),
            setup: Some(start),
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
    use im_wire::{voucher::VoucherCode, Fixed};

    fn presets() -> SetupPresets {
        SetupPresets {
            endpoint: Some("127.0.0.1:7443".into()),
            pin: Some(Zeroizing::new("A".repeat(43))),
            enrollment: Some(Zeroizing::new("Q".repeat(43))),
        }
    }

    #[test]
    fn the_first_start_says_there_is_no_backup() {
        let wizard = Wizard::new(true);
        assert_eq!(wizard.note(), Some(im_app::onboard::NO_BACKUP));
        // an unlock of an existing profile says nothing of it
        assert_eq!(Wizard::new(false).note(), None);
    }

    #[test]
    fn the_remove_form_sends_the_password_of_a_removal() {
        let mut wizard = Wizard::remove_password();
        assert!(wizard.is_remove());
        assert_eq!(wizard.title(), "Remove a device");
        wizard.paste("the password");
        assert!(matches!(
            wizard.submit(),
            Ok(Some(Action::RemovePassword(password)))
                if password.as_str() == "the password"
        ));
    }

    #[test]
    fn a_sent_form_takes_no_more_input() {
        let mut wizard = Wizard::new(false);
        wizard.paste("a long password");
        assert!(matches!(
            wizard.submit(),
            Ok(Some(Action::Unlock { .. }))
        ));
        assert!(wizard.is_working());
        wizard.insert('x');
        wizard.paste("more");
        assert!(wizard.input.is_empty());
        assert!(matches!(wizard.submit(), Ok(None)));
        assert_eq!(wizard.label(), "Working...");
        wizard.resume();
        wizard.insert('x');
        assert_eq!(wizard.input.as_str(), "x");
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
        let Start::Server(setup) = setup else {
            panic!("expected a server start");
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
        assert_eq!(
            wizard.label(),
            "Server, voucher, link or chat code, or host:port"
        );
        wizard.input.push_str(&code());
        let Ok(Some(Action::Unlock { setup: Some(s), .. })) =
            wizard.submit()
        else {
            panic!("expected an unlock with setup");
        };
        let Start::Server(s) = s else {
            panic!("expected a server start");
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

    fn link_text() -> Zeroizing<String> {
        use im_core::group::link_code::{LinkCode, LINK_LIFETIME};
        use im_core::group::MemberId;
        use im_wire::Fixed;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        LinkCode {
            endpoint: "chat.example:7443".into(),
            pin: Fixed([1; 32]),
            join_box: Fixed([2; 32]),
            write: Fixed([3; 32]),
            secret: Zeroizing::new([4; 32]),
            expires_at: now + LINK_LIFETIME,
            primary: MemberId(Fixed([5; 32])),
        }
        .encode()
        .unwrap()
    }

    #[test]
    fn a_link_code_is_hidden_and_asks_for_a_device_name() {
        let mut wizard = Wizard::new(true);
        for text in ["long password 1", "long password 1"] {
            wizard.input.push_str(text);
            assert!(matches!(wizard.submit(), Ok(None)));
        }
        assert!(!wizard.masked());
        wizard.input.push_str(&link_text());
        assert!(wizard.masked());
        assert!(matches!(wizard.submit(), Ok(None)));
        assert!(wizard.input.is_empty());
        assert_eq!(wizard.label(), "Name of this device:");
        assert!(!wizard.masked());
        wizard.input.push_str("  ");
        assert!(wizard.submit().is_err());
        wizard.input.clear();
        wizard.input.push_str("Phone");
        let Ok(Some(Action::Unlock { setup: Some(start), password })) =
            wizard.submit()
        else {
            panic!("expected an unlock with a link start");
        };
        assert_eq!(password.as_str(), "long password 1");
        let Start::Link(link) = start else {
            panic!("expected a link start");
        };
        assert_eq!(link.name, "Phone");
        assert!(link.code.starts_with("tnom:"));
    }

    #[test]
    fn a_voucher_code_finishes_the_first_start_form() {
        let text = VoucherCode {
            endpoint: "gw.test:7443".into(),
            pin: Fixed([1; 32]),
            right: Fixed([2; 32]),
        }
        .encode();
        let mut wizard = Wizard::new(true);
        for password in ["long password 1", "long password 1"] {
            wizard.input.push_str(password);
            assert!(matches!(wizard.submit(), Ok(None)));
        }
        wizard.input.push_str("imv1:damaged");
        assert!(wizard.masked());
        assert!(wizard.submit().is_err());
        assert!(wizard.input.is_empty());
        wizard.input.push_str(&text);
        assert!(wizard.masked());
        let Ok(Some(Action::Unlock { setup: Some(start), password })) =
            wizard.submit()
        else {
            panic!("expected an unlock with a voucher start");
        };
        assert_eq!(password.as_str(), "long password 1");
        let Start::Voucher(voucher) = start else {
            panic!("expected a voucher start");
        };
        assert_eq!(voucher.code.as_str(), text.as_str());
        assert!(wizard.input.is_empty());
    }

    #[test]
    fn the_first_start_takes_a_group_code() {
        use im_core::group::contact::{ContactCode, GroupAdmission};
        use im_core::group::{GroupKind, InviteKind};
        use im_wire::Fixed;
        let text = ContactCode {
            endpoint: "gw.test:7443".into(),
            pin: Fixed([1; 32]),
            join_box: Fixed([2; 32]),
            write: Fixed([3; 32]),
            secret: Zeroizing::new([4; 32]),
            expires_at: 1,
            kind: GroupKind::Group,
            title: Some("Team".into()),
            admission: Some(GroupAdmission {
                group_id: Fixed([5; 32]),
                kind: InviteKind::Link,
            }),
            right: None,
            note: None,
        }
        .encode()
        .unwrap();
        let mut wizard = Wizard::new(true);
        for password in ["long password 1", "long password 1"] {
            wizard.input.push_str(password);
            assert!(matches!(wizard.submit(), Ok(None)));
        }
        wizard.input.push_str(&text);
        assert!(wizard.masked());
        let Ok(Some(Action::Unlock { setup: Some(start), password })) =
            wizard.submit()
        else {
            panic!("expected an unlock with a code start");
        };
        assert_eq!(password.as_str(), "long password 1");
        let Start::Code(chat) = start else {
            panic!("expected a code start");
        };
        assert_eq!(chat.code.as_str(), text.as_str());
        assert!(wizard.input.is_empty());
    }

    #[test]
    fn an_older_or_newer_chat_code_is_hidden_and_sent() {
        // A magic of 8 bytes and 20 zero bytes: an older and a newer
        // magic in the envelope, and an old plain code.
        let body = |magic: &[u8; 8]| {
            let mut body = magic.to_vec();
            body.extend_from_slice(&[0; 20]);
            body
        };
        let sealed =
            |magic| im_wire::envelope::seal(&body(magic)).unwrap();
        let plain = |magic| {
            use base64::{
                engine::general_purpose::URL_SAFE_NO_PAD, Engine,
            };
            format!("tnom:{}", URL_SAFE_NO_PAD.encode(body(magic)))
        };
        for text in [
            sealed(b"IMINV004").to_string(),
            sealed(b"IMINV099").to_string(),
            plain(b"IMINV007"),
        ] {
            let mut wizard = Wizard::incomplete();
            wizard.input.push_str(&text);
            assert!(wizard.masked());
            // The worker gives the text of the age of the code.
            assert!(matches!(
                wizard.submit(),
                Ok(Some(Action::Setup(Start::Code(_))))
            ));
        }
    }

    #[test]
    fn a_bad_link_code_is_refused_and_cleared() {
        let mut wizard = Wizard::incomplete();
        // The magic of a link code in the envelope, but no fields: it
        // is damaged.
        let mut body = b"IMLNK005".to_vec();
        body.extend_from_slice(&[0; 20]);
        let damaged = im_wire::envelope::seal(&body).unwrap();
        wizard.input.push_str(&damaged);
        assert!(wizard.masked());
        assert_eq!(wizard.submit().err(), Some(onboard::NOT_LINK_CODE));
        assert!(wizard.input.is_empty());
        // An old plain link code is from an older version.
        wizard.input.push_str("tnom:SU1MTkswMDQAAAAA");
        assert!(wizard.masked());
        assert_eq!(
            wizard.submit().err(),
            Some("This code is from an older version; ask for a new code")
        );
        assert!(wizard.input.is_empty());
    }

    #[test]
    fn an_incomplete_profile_sets_up_from_a_link_code() {
        let mut wizard = Wizard::incomplete();
        wizard.input.push_str(&link_text());
        assert!(matches!(wizard.submit(), Ok(None)));
        wizard.input.push_str("Phone");
        assert!(matches!(
            wizard.submit(),
            Ok(Some(Action::Setup(Start::Link(_))))
        ));
    }
}
