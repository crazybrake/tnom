//! The first start and unlock screens as a pure state machine. The
//! root view runs each `Step` that a method gives back.
use crate::model::settings::GuiSettings;
use crate::platform::KeychainError;
use im_app::action::Action;
use im_app::onboard;
use im_app::recovery;
use im_app::worker::{
    CodeInput, LinkInput, SetupInput, Start, UnlockFailure, VoucherInput,
};
use im_core::backup::RecoveryKey;
use im_core::client::ConnectionInfo;
use im_core::server_code::ServerCode;
use im_wire::Token;
use std::path::PathBuf;
use zeroize::Zeroizing;

pub const BUSY: &str =
    "The profile is open in another client; close it first";
const SHORT: &str = "Use at least 12 password bytes";
const LONG: &str = "Use at most 1024 password bytes";
const MISMATCH: &str = "Passwords do not match";
const WRONG: &str = "Wrong password";
const EMPTY: &str = "Enter the password";
const NO_TOUCH_ID: &str = if cfg!(target_os = "ios") {
    "Biometric unlock is not available; enter the password"
} else {
    "Touch ID is not available; enter the password"
};
const SETUP_FAILED: &str =
    "The profile could not open; check the server code";
const OPEN_FAILED: &str = "The profile could not open; try again";
const ENDPOINT: &str = "Enter a service endpoint host:port";
const TOKEN: &str = "Enter a canonical 32-byte base64url value";
const NO_FILE: &str = "Choose the backup file first";
const MIN_PASSWORD: usize = 12;
const MAX_PASSWORD: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Welcome,
    ServerCode,
    LinkCode,
    LinkName,
    LinkSas,
    /// The file and the words of a backup.
    Restore,
    NewPassword,
    Confirm,
    TouchIdOffer,
    Password,
    Busy,
    Working,
    Stopped,
}

pub enum Step {
    None,
    Perform(Action),
    ReadKeychain,
    SaveKeychain,
    DeleteKeychain,
    SaveSettings,
}

// Where the password of the last unlock came from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    None,
    Typed,
    Keychain,
}

pub struct UnlockFlow {
    pub screen: Screen,
    pub error: Option<&'static str>,
    settings: GuiSettings,
    // no profile opened yet: the code and the new password make one.
    first: bool,
    // the profile has no server yet: the code finishes it.
    incomplete: bool,
    finished: bool,
    source: Source,
    // the decoded server code or the link code, kept so that a first
    // start can retry.
    setup: Option<Start>,
    // a link code that waits for the name of this device.
    link_code: Option<Zeroizing<String>>,
    // the start of the last attempt was a link code.
    linked: bool,
    // the person wants to restore: the profile opens with no server.
    restore: bool,
    /// The chosen backup file.
    pub file: Option<PathBuf>,
    // the Touch ID question follows the check of the link code.
    touch_offer: bool,
    repair_saved_password: bool,
    // the new or typed password while it can be needed again.
    pending: Option<Zeroizing<String>>,
    // the password of a successful typed unlock, for the Keychain.
    saved: Option<Zeroizing<String>>,
}

impl UnlockFlow {
    /// A first start shows the welcome screen. A later start with Touch
    /// ID reads the Keychain first; with no Touch ID it asks.
    pub fn new(first: bool, settings: &GuiSettings) -> (Self, Step) {
        let mut flow = Self {
            screen: Screen::Welcome,
            error: None,
            settings: settings.clone(),
            first,
            incomplete: false,
            finished: false,
            source: Source::None,
            setup: None,
            link_code: None,
            linked: false,
            restore: false,
            file: None,
            touch_offer: false,
            repair_saved_password: false,
            pending: None,
            saved: None,
        };
        if first {
            return (flow, Step::None);
        }
        let step = flow.start();
        (flow, step)
    }

    /// A flow for a window that opens after the profile is open.
    pub fn done(settings: &GuiSettings) -> Self {
        let (mut flow, _) = Self::new(true, settings);
        flow.first = false;
        flow.finished = true;
        flow
    }

    /// True while the window shows a screen of this flow.
    pub fn shows(&self) -> bool {
        !self.finished
    }

    pub fn settings(&self) -> GuiSettings {
        self.settings.clone()
    }

    /// True when the server code screen finishes an existing profile.
    pub fn is_first(&self) -> bool {
        self.first
    }

    /// An existing profile can opt in after a successful password unlock.
    pub fn request_biometrics(&mut self, yes: bool) {
        if self.screen == Screen::Password && !self.settings.touch_id {
            self.touch_offer = yes;
        }
    }

    pub fn biometrics_requested(&self) -> bool {
        self.touch_offer
    }

    /// The welcome screen goes to the server code.
    pub fn begin(&mut self) {
        if self.screen == Screen::Welcome {
            self.show(Screen::ServerCode, None);
        }
    }

    /// The server code screen or the welcome screen goes to the link
    /// code: the new profile gets its service from the other device.
    pub fn begin_link(&mut self) {
        if matches!(self.screen, Screen::Welcome | Screen::ServerCode) {
            self.show(Screen::LinkCode, None);
        }
    }

    /// The way to a restore: a new profile needs its password first.
    pub fn begin_restore(&mut self) -> Step {
        if !matches!(self.screen, Screen::Welcome | Screen::ServerCode) {
            return Step::None;
        }
        if self.incomplete {
            self.show(Screen::Restore, None);
            return Step::None;
        }
        self.restore = true;
        if self.pending.is_some() {
            return self.unlock_first();
        }
        self.show(Screen::NewPassword, None);
        Step::None
    }

    pub fn cancel_restore(&mut self) {
        if self.screen == Screen::Restore {
            self.show(Screen::ServerCode, None);
        }
    }

    pub fn choose_file(&mut self, file: PathBuf) {
        self.file = Some(file);
        self.error = None;
    }

    /// The file or the words were wrong: the form stays.
    pub fn restore_failed(&mut self, reason: &'static str) {
        if self.incomplete {
            self.show(Screen::Restore, Some(reason));
        }
    }

    /// A system link selects the matching code form, before submission.
    pub fn incoming_code(&mut self, link: bool) {
        if matches!(
            self.screen,
            Screen::Welcome | Screen::ServerCode | Screen::LinkCode
        ) {
            self.show(
                if link { Screen::LinkCode } else { Screen::ServerCode },
                None,
            );
        }
    }

    /// The person compared the check words.
    pub fn link_seen(&mut self) {
        if self.screen != Screen::LinkSas {
            return;
        }
        if self.touch_offer {
            self.show(Screen::TouchIdOffer, None);
        } else {
            self.finished = true;
        }
    }

    /// The field of the current screen is sent.
    pub fn submit(&mut self, input: Zeroizing<String>) -> Step {
        match self.screen {
            Screen::ServerCode if onboard::is_chat_code(&input) => {
                // A contact or group code starts a profile with one
                // chat and no access.
                let code = Zeroizing::new(input.trim().to_owned());
                self.use_start(Start::Code(CodeInput { code }))
            }
            Screen::ServerCode if onboard::is_voucher_code(&input) => {
                // A voucher is a bearer secret: only its fixed error
                // text is shown.
                if let Err(message) = onboard::check_voucher_code(&input) {
                    self.error = Some(message);
                    return Step::None;
                }
                let code = Zeroizing::new(input.trim().to_owned());
                self.use_start(Start::Voucher(VoucherInput { code }))
            }
            Screen::ServerCode => match ServerCode::decode(&input) {
                Ok(code) => {
                    self.use_code(code.connection, code.enrollment)
                }
                Err(error) => {
                    self.error = Some(error.description());
                    Step::None
                }
            },
            Screen::LinkCode => {
                match onboard::check_link_code(input.trim()) {
                    Ok(()) => {
                        self.link_code = Some(input);
                        self.show(Screen::LinkName, None);
                    }
                    Err(text) => self.error = Some(text),
                }
                Step::None
            }
            Screen::LinkName => {
                if let Err(text) = onboard::check_device_name(&input) {
                    self.error = Some(text);
                    return Step::None;
                }
                let Some(code) = self.link_code.take() else {
                    self.show(Screen::LinkCode, None);
                    return Step::None;
                };
                let name = input.trim().to_owned();
                self.use_start(Start::Link(LinkInput { code, name }))
            }
            Screen::Restore => {
                let Some(file) = self.file.clone() else {
                    self.error = Some(NO_FILE);
                    return Step::None;
                };
                if RecoveryKey::parse(&input).is_err() {
                    self.error = Some(recovery::NOT_THE_KEY);
                    return Step::None;
                }
                self.show(Screen::Working, None);
                Step::Perform(Action::Restore { file, words: input })
            }
            Screen::NewPassword => {
                if input.len() < MIN_PASSWORD {
                    self.error = Some(SHORT);
                } else if input.len() > MAX_PASSWORD {
                    self.error = Some(LONG);
                } else {
                    self.pending = Some(input);
                    self.show(Screen::Confirm, None);
                }
                Step::None
            }
            Screen::Confirm => {
                let same = self
                    .pending
                    .as_ref()
                    .is_some_and(|password| **password == *input);
                if !same {
                    self.pending = None;
                    self.show(Screen::NewPassword, Some(MISMATCH));
                    return Step::None;
                }
                self.unlock_first()
            }
            Screen::Password => {
                if input.is_empty() {
                    self.error = Some(EMPTY);
                    return Step::None;
                }
                self.source = Source::Typed;
                // a profile with no server yet finishes like a new one,
                // with the offer of Touch ID, which needs the password
                if self.repair_saved_password
                    || self.touch_offer
                    || !self.settings.touch_id
                {
                    self.pending = Some(input.clone());
                }
                self.show(Screen::Working, None);
                Step::Perform(Action::Unlock {
                    password: input,
                    setup: None,
                })
            }
            _ => Step::None,
        }
    }

    /// The three "advanced" fields in place of a server code.
    pub fn submit_advanced(
        &mut self,
        endpoint: &str,
        pin: &str,
        enrollment: Zeroizing<String>,
    ) -> Step {
        if self.screen != Screen::ServerCode {
            return Step::None;
        }
        let endpoint = endpoint.trim();
        if endpoint.is_empty() || endpoint.len() > 1024 {
            self.error = Some(ENDPOINT);
            return Step::None;
        }
        let (Ok(pin), Ok(enrollment)) = (token(pin), token(&enrollment))
        else {
            self.error = Some(TOKEN);
            return Step::None;
        };
        let connection = ConnectionInfo { endpoint: endpoint.into(), pin };
        self.use_code(connection, enrollment)
    }

    /// The result of the Keychain read with Touch ID.
    pub fn keychain(
        &mut self,
        result: Result<Zeroizing<String>, KeychainError>,
    ) -> Step {
        self.repair_saved_password = matches!(
            result,
            Err(KeychainError::NotFound | KeychainError::Invalidated)
        );
        match result {
            Ok(password) => {
                self.source = Source::Keychain;
                self.show(Screen::Working, None);
                Step::Perform(Action::Unlock { password, setup: None })
            }
            Err(
                KeychainError::Cancelled
                | KeychainError::NotFound
                | KeychainError::Invalidated,
            ) => {
                self.show(Screen::Password, None);
                Step::None
            }
            Err(KeychainError::Failed) => {
                self.show(Screen::Password, Some(NO_TOUCH_ID));
                Step::None
            }
        }
    }

    /// The worker did not open the profile.
    pub fn failed(&mut self, failure: UnlockFailure) -> Step {
        let source = std::mem::replace(&mut self.source, Source::None);
        self.saved = None;
        if failure == UnlockFailure::Busy {
            // a busy profile says nothing about the saved password.
            self.show(Screen::Busy, Some(BUSY));
            return Step::None;
        }
        if self.first {
            if let UnlockFailure::Code(text) = failure {
                // The reason of a refused chat code.
                self.show(Screen::ServerCode, Some(text));
            } else if failure == UnlockFailure::Password {
                self.first = false;
                self.setup = None;
                self.pending = None;
                self.show(Screen::Password, Some(WRONG));
            } else if self.linked {
                self.show(
                    Screen::LinkCode,
                    Some(
                        failure
                            .setup_description()
                            .unwrap_or(onboard::LINK_FAILED),
                    ),
                );
            } else {
                self.show(
                    Screen::ServerCode,
                    Some(
                        failure
                            .setup_description()
                            .unwrap_or(SETUP_FAILED),
                    ),
                );
            }
            return Step::None;
        }
        self.pending = None;
        self.incomplete = false;
        match (failure, source) {
            // the saved password is wrong, or the key file is damaged.
            // the entry goes; a typed unlock saves it again.
            (UnlockFailure::Password, Source::Keychain) => {
                self.repair_saved_password = true;
                self.show(Screen::Password, None);
                Step::DeleteKeychain
            }
            (UnlockFailure::Password, _) => {
                self.show(Screen::Password, Some(WRONG));
                Step::None
            }
            _ => {
                self.show(
                    Screen::Password,
                    Some(
                        failure.setup_description().unwrap_or(OPEN_FAILED),
                    ),
                );
                Step::None
            }
        }
    }

    /// The profile has no server: the server code finishes it.
    pub fn needs_setup(&mut self) {
        self.incomplete = true;
        // the restored chats can show before the setup
        self.finished = false;
        let screen = if std::mem::take(&mut self.restore) {
            Screen::Restore
        } else {
            Screen::ServerCode
        };
        self.show(screen, None);
    }

    /// The worker stopped; no unlock can follow.
    pub fn stopped(&mut self) {
        self.pending = None;
        self.saved = None;
        self.finished = false;
        self.show(Screen::Stopped, None);
    }

    /// The busy screen tries again.
    pub fn retry(&mut self) -> Step {
        if self.screen != Screen::Busy {
            return Step::None;
        }
        if self.first
            && self.pending.is_some()
            && (self.setup.is_some() || self.restore)
        {
            return self.unlock_first();
        }
        if self.first {
            let screen = if self.linked {
                Screen::LinkCode
            } else {
                Screen::ServerCode
            };
            self.show(screen, None);
            return Step::None;
        }
        self.start()
    }

    /// The profile is open.
    pub fn opened(&mut self) -> Step {
        self.setup = None;
        let finished_setup = std::mem::take(&mut self.incomplete);
        let source = std::mem::replace(&mut self.source, Source::None);
        let password = self.pending.take();
        let linked = std::mem::take(&mut self.linked);
        let offer = finished_setup
            && !self.settings.touch_id
            && password.is_some();
        self.file = None;
        if self.first || self.touch_offer || offer {
            self.first = false;
            self.saved = password;
            self.touch_offer = true;
            let screen = if linked {
                Screen::LinkSas
            } else {
                Screen::TouchIdOffer
            };
            self.show(screen, None);
            return Step::None;
        }
        if linked {
            self.touch_offer = false;
            self.show(Screen::LinkSas, None);
            return Step::None;
        }
        self.finished = true;
        // the entry was missing, invalid, or deleted.
        if source == Source::Typed && self.repair_saved_password {
            self.repair_saved_password = false;
            self.saved = password;
            if self.saved.is_some() {
                return Step::SaveKeychain;
            }
        }
        Step::None
    }

    /// The answer to "use Touch ID to open tnom?".
    pub fn accept_touch_id(&mut self, yes: bool) -> Step {
        self.finished = true;
        self.touch_offer = false;
        if yes && self.saved.is_some() {
            return Step::SaveKeychain;
        }
        self.settings.touch_id = false;
        self.saved = None;
        Step::SaveSettings
    }

    pub(crate) fn keychain_saved(&mut self) {
        self.settings.touch_id = true;
    }

    /// The password for `SaveKeychain`, one time.
    pub fn take_password(&mut self) -> Option<Zeroizing<String>> {
        self.saved.take()
    }

    fn start(&mut self) -> Step {
        if self.settings.touch_id {
            self.show(Screen::Working, None);
            Step::ReadKeychain
        } else {
            self.show(Screen::Password, None);
            Step::None
        }
    }

    fn show(&mut self, screen: Screen, error: Option<&'static str>) {
        self.screen = screen;
        self.error = error;
    }

    fn use_code(
        &mut self,
        connection: ConnectionInfo,
        enrollment: Token,
    ) -> Step {
        self.use_start(Start::Server(SetupInput {
            connection,
            enrollment,
        }))
    }

    fn use_start(&mut self, start: Start) -> Step {
        self.linked = matches!(start, Start::Link(_));
        self.restore = false;
        if self.incomplete {
            self.show(Screen::Working, None);
            return Step::Perform(Action::Setup(start));
        }
        self.setup = Some(start);
        if self.first && self.pending.is_some() {
            return self.unlock_first();
        }
        self.show(Screen::NewPassword, None);
        Step::None
    }

    // the new password and the code make the profile. both stay, so
    // that a failed first start can try again.
    fn unlock_first(&mut self) -> Step {
        let setup = self.setup.clone().filter(|_| !self.restore);
        let (Some(password), true) =
            (self.pending.clone(), setup.is_some() || self.restore)
        else {
            self.show(Screen::ServerCode, None);
            return Step::None;
        };
        self.source = Source::Typed;
        self.show(Screen::Working, None);
        Step::Perform(Action::Unlock { password, setup })
    }
}

// a password of 12 bytes is the minimum; 28 bytes and more are full.
pub fn strength(bytes: usize) -> u8 {
    match bytes {
        0..12 => 0,
        12..16 => 1,
        16..20 => 2,
        20..28 => 3,
        _ => 4,
    }
}

// The quotes make a JSON string; the copy stays in zeroized memory.
fn token(text: &str) -> Result<Token, serde_json::Error> {
    let quoted = Zeroizing::new(format!("\"{}\"", text.trim()));
    serde_json::from_str(&quoted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_wire::Fixed;

    fn code() -> Zeroizing<String> {
        ServerCode {
            connection: ConnectionInfo {
                endpoint: "chat.example:7443".into(),
                pin: Fixed([1; 32]),
            },
            enrollment: Fixed([3; 32]),
        }
        .encode()
    }

    fn text(value: &str) -> Zeroizing<String> {
        Zeroizing::new(value.to_owned())
    }

    fn touch_id() -> GuiSettings {
        GuiSettings {
            touch_id: true,
            show_text: false,
            ..GuiSettings::default()
        }
    }

    const PW: &str = "long password 1";

    #[test]
    fn a_first_start_goes_code_password_confirm_then_unlock() {
        let (mut flow, step) =
            UnlockFlow::new(true, &GuiSettings::default());
        assert!(matches!(step, Step::None));
        assert_eq!(flow.screen, Screen::Welcome);
        flow.begin();
        assert_eq!(flow.screen, Screen::ServerCode);
        assert!(matches!(flow.submit(code()), Step::None));
        assert_eq!(flow.screen, Screen::NewPassword);
        assert!(matches!(flow.submit(text(PW)), Step::None));
        assert_eq!(flow.screen, Screen::Confirm);
        let Step::Perform(Action::Unlock { password, setup: Some(s) }) =
            flow.submit(text(PW))
        else {
            panic!("expected an unlock with setup");
        };
        assert_eq!(password.as_str(), PW);
        let Start::Server(s) = s else {
            panic!("expected a server start");
        };
        assert_eq!(s.connection.endpoint, "chat.example:7443");
        assert_eq!(flow.screen, Screen::Working);
        assert!(matches!(flow.opened(), Step::None));
        assert_eq!(flow.screen, Screen::TouchIdOffer);
        assert!(flow.shows());
        let step = flow.accept_touch_id(true);
        assert!(matches!(step, Step::SaveKeychain));
        assert!(!flow.settings().touch_id);
        assert_eq!(
            flow.take_password().as_deref().map(|s| s.as_str()),
            Some(PW)
        );
        assert!(!flow.shows());
    }

    #[test]
    fn a_refused_touch_id_offer_saves_only_the_settings() {
        let (mut flow, _) = UnlockFlow::new(true, &GuiSettings::default());
        flow.begin();
        for value in [code(), text(PW), text(PW)] {
            let _ = flow.submit(value);
        }
        let _ = flow.opened();
        let step = flow.accept_touch_id(false);
        assert!(matches!(step, Step::SaveSettings));
        assert!(!flow.settings().touch_id);
        assert!(flow.take_password().is_none());
    }

    #[test]
    fn a_restore_with_no_server_opens_the_chats() {
        let (mut flow, _) = UnlockFlow::new(true, &GuiSettings::default());
        flow.begin();
        flow.begin_restore();
        assert_eq!(flow.screen, Screen::NewPassword);
        flow.submit(text("a long password"));
        let step = flow.submit(text("a long password"));
        assert!(matches!(
            step,
            Step::Perform(Action::Unlock { setup: None, .. })
        ));
        flow.needs_setup();
        assert_eq!(flow.screen, Screen::Restore);
        let words = RecoveryKey::generate().unwrap().words();
        flow.submit(words.clone());
        assert_eq!(flow.error, Some(NO_FILE));
        flow.choose_file("/b.tnombackup".into());
        flow.submit(text("abandon zoo"));
        assert_eq!(flow.error, Some(recovery::NOT_THE_KEY));
        let step = flow.submit(words);
        assert!(matches!(step, Step::Perform(Action::Restore { .. })));
        flow.restore_failed("Not a tnom backup file");
        assert_eq!(flow.screen, Screen::Restore);
        assert_eq!(flow.error, Some("Not a tnom backup file"));
        // the chats open after the one Touch ID question
        flow.opened();
        assert_eq!(flow.screen, Screen::TouchIdOffer);
        flow.accept_touch_id(false);
        assert!(!flow.shows());
        // the setup of a server and the way back ask nothing more
        flow.needs_setup();
        assert!(flow.shows());
        assert_eq!(flow.screen, Screen::ServerCode);
        flow.opened();
        assert!(!flow.shows());
    }

    #[test]
    fn a_mismatch_asks_for_the_new_password_again() {
        let (mut flow, _) = UnlockFlow::new(true, &GuiSettings::default());
        flow.begin();
        let _ = flow.submit(code());
        let _ = flow.submit(text(PW));
        assert!(matches!(flow.submit(text("other password")), Step::None));
        assert_eq!(flow.error, Some("Passwords do not match"));
        assert_eq!(flow.screen, Screen::NewPassword);
    }

    #[test]
    fn a_group_code_starts_a_profile_with_one_chat() {
        use im_core::group::contact::{ContactCode, GroupAdmission};
        use im_core::group::{GroupKind, InviteKind};
        use im_wire::Fixed;
        let group = ContactCode {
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
        let (mut flow, _) = UnlockFlow::new(true, &GuiSettings::default());
        flow.begin();
        assert!(matches!(flow.submit(group.clone()), Step::None));
        assert_eq!(flow.error, None);
        assert_eq!(flow.screen, Screen::NewPassword);
        assert!(matches!(flow.setup, Some(Start::Code(_))));
    }

    #[test]
    fn a_voucher_starts_the_voucher_path() {
        use base64::Engine;
        use im_wire::{voucher::VoucherCode, Fixed};
        use sha2::{Digest, Sha256};
        let voucher = VoucherCode {
            endpoint: "gw.test:7443".into(),
            pin: Fixed([1; 32]),
            right: Fixed([2; 32]),
        }
        .encode();
        let (mut flow, _) = UnlockFlow::new(true, &GuiSettings::default());
        flow.begin();
        assert!(matches!(flow.submit(text(&voucher)), Step::None));
        assert_eq!(flow.error, None);
        assert_eq!(flow.screen, Screen::NewPassword);
        assert!(matches!(flow.setup, Some(Start::Voucher(_))));
        // the old form
        let mut bytes = vec![1u8, 0, 12];
        bytes.extend_from_slice(b"gw.test:7443");
        bytes.extend_from_slice(&[1; 32]);
        bytes.extend_from_slice(&[2; 32]);
        let sum = Sha256::digest(&bytes);
        bytes.extend_from_slice(&sum[..4]);
        let old = format!(
            "imv1:{}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(&bytes)
        );
        let (mut flow, _) = UnlockFlow::new(true, &GuiSettings::default());
        flow.begin();
        assert!(matches!(flow.submit(text(&old)), Step::None));
        assert!(matches!(flow.setup, Some(Start::Voucher(_))));
    }

    #[test]
    fn a_damaged_voucher_shows_the_voucher_error() {
        let (mut flow, _) = UnlockFlow::new(true, &GuiSettings::default());
        flow.begin();
        assert!(matches!(flow.submit(text("imv1:damaged")), Step::None));
        assert_eq!(
            flow.error,
            Some("This code is damaged; ask for a new code")
        );
        assert_eq!(flow.screen, Screen::ServerCode);
        assert!(flow.setup.is_none());
    }

    #[test]
    fn a_voucher_of_an_onion_server_starts_the_voucher_path() {
        use im_wire::{voucher::VoucherCode, Fixed};
        let voucher = VoucherCode {
            endpoint:
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaam2dqd\
                       .onion:443"
                    .into(),
            pin: Fixed([1; 32]),
            right: Fixed([2; 32]),
        }
        .encode();
        let (mut flow, _) = UnlockFlow::new(true, &GuiSettings::default());
        flow.begin();
        // a terminal copy breaks a long code into lines
        let (head, tail) = voucher.split_at(80);
        let pasted = format!("  {head}\n{tail}\n");
        assert!(matches!(flow.submit(text(&pasted)), Step::None));
        assert_eq!(flow.error, None);
        assert!(matches!(flow.setup, Some(Start::Voucher(_))));
    }

    #[test]
    fn a_bad_server_code_shows_its_reason_and_stays() {
        let (mut flow, _) = UnlockFlow::new(true, &GuiSettings::default());
        flow.begin();
        assert!(matches!(flow.submit(text("ims1:AAAA")), Step::None));
        assert_eq!(
            flow.error,
            Some("The server code is damaged; copy it again")
        );
        assert_eq!(flow.screen, Screen::ServerCode);
        assert!(matches!(flow.submit(code()), Step::None));
        assert_eq!(flow.error, None);
        assert_eq!(flow.screen, Screen::NewPassword);
    }

    #[test]
    fn the_advanced_fields_replace_the_code() {
        let (mut flow, _) = UnlockFlow::new(true, &GuiSettings::default());
        flow.begin();
        let pin = "A".repeat(43);
        let bad = flow.submit_advanced("h:1", "short", text(&pin));
        assert!(matches!(bad, Step::None));
        assert_eq!(flow.error, Some(TOKEN));
        assert_eq!(flow.screen, Screen::ServerCode);
        let _ = flow.submit_advanced("h:1", &pin, text(&pin));
        assert_eq!(flow.screen, Screen::NewPassword);
    }

    #[test]
    fn a_short_password_is_refused() {
        let (mut flow, _) = UnlockFlow::new(true, &GuiSettings::default());
        flow.begin();
        let _ = flow.submit(code());
        assert!(matches!(flow.submit(text("short")), Step::None));
        assert_eq!(flow.error, Some("Use at least 12 password bytes"));
        assert_eq!(flow.screen, Screen::NewPassword);
    }

    #[test]
    fn touch_id_on_reads_the_keychain_first() {
        let (flow, step) = UnlockFlow::new(false, &touch_id());
        assert!(matches!(step, Step::ReadKeychain));
        assert_eq!(flow.screen, Screen::Working);
        let (flow, step) = UnlockFlow::new(false, &GuiSettings::default());
        assert!(matches!(step, Step::None));
        assert_eq!(flow.screen, Screen::Password);
    }

    #[test]
    fn a_busy_profile_keeps_the_keychain_entry() {
        let (mut flow, step) = UnlockFlow::new(false, &touch_id());
        assert!(matches!(step, Step::ReadKeychain));
        let step = flow.keychain(Ok(text(PW)));
        let Step::Perform(Action::Unlock { password, setup: None }) = step
        else {
            panic!("expected an unlock");
        };
        assert_eq!(password.as_str(), PW);
        assert!(matches!(flow.failed(UnlockFailure::Busy), Step::None));
        assert_eq!(flow.screen, Screen::Busy);
        assert_eq!(flow.error, Some(BUSY));
        assert!(matches!(flow.retry(), Step::ReadKeychain));
        assert_eq!(flow.screen, Screen::Working);
    }

    #[test]
    fn a_wrong_keychain_password_deletes_the_entry() {
        let (mut flow, _) = UnlockFlow::new(false, &touch_id());
        let _ = flow.keychain(Ok(text("old password")));
        let step = flow.failed(UnlockFailure::Password);
        assert!(matches!(step, Step::DeleteKeychain));
        assert_eq!(flow.screen, Screen::Password);
        let _ = flow.submit(text(PW));
        assert!(matches!(flow.opened(), Step::SaveKeychain));
        assert!(flow.take_password().is_some());
    }

    #[test]
    fn a_wrong_typed_password_says_so() {
        let (mut flow, _) =
            UnlockFlow::new(false, &GuiSettings::default());
        assert!(matches!(flow.submit(text(PW)), Step::Perform(_)));
        let step = flow.failed(UnlockFailure::Password);
        assert!(matches!(step, Step::None));
        assert_eq!(flow.screen, Screen::Password);
        assert_eq!(flow.error, Some("Wrong password"));
        let _ = flow.submit(text(PW));
        assert!(matches!(flow.opened(), Step::None));
        assert!(flow.take_password().is_none());
        assert!(!flow.shows());
    }

    #[test]
    fn an_invalid_entry_asks_once_then_saves_again() {
        let (mut flow, _) = UnlockFlow::new(false, &touch_id());
        assert!(matches!(
            flow.keychain(Err(KeychainError::Invalidated)),
            Step::None
        ));
        assert_eq!(flow.screen, Screen::Password);
        let step = flow.submit(text(PW));
        assert!(matches!(
            step,
            Step::Perform(Action::Unlock { setup: None, .. })
        ));
        assert!(flow.take_password().is_none());
        assert!(matches!(flow.opened(), Step::SaveKeychain));
        assert!(flow.take_password().is_some());
        assert!(flow.take_password().is_none());
    }

    #[test]
    fn a_cancelled_touch_id_shows_the_password_field() {
        let (mut flow, _) = UnlockFlow::new(false, &touch_id());
        let step = flow.keychain(Err(KeychainError::Cancelled));
        assert!(matches!(step, Step::None));
        assert_eq!(flow.screen, Screen::Password);
        assert_eq!(flow.error, None);
        let (mut flow, _) = UnlockFlow::new(false, &touch_id());
        let _ = flow.keychain(Err(KeychainError::Failed));
        assert_eq!(flow.screen, Screen::Password);
        assert_eq!(flow.error, Some(NO_TOUCH_ID));
    }

    #[test]
    fn a_password_after_cancelled_biometrics_does_not_write_keychain() {
        let (mut flow, step) = UnlockFlow::new(false, &touch_id());
        assert!(matches!(step, Step::ReadKeychain));
        assert!(matches!(
            flow.keychain(Err(KeychainError::Cancelled)),
            Step::None
        ));
        assert!(flow.shows());
        assert!(matches!(flow.submit(text(PW)), Step::Perform(_)));
        assert!(matches!(flow.opened(), Step::None));
        assert!(flow.take_password().is_none());
    }

    #[test]
    fn a_failed_first_start_keeps_the_password_for_a_new_code() {
        let (mut flow, _) = UnlockFlow::new(true, &GuiSettings::default());
        flow.begin();
        for value in [code(), text(PW), text(PW)] {
            let _ = flow.submit(value);
        }
        assert!(matches!(flow.failed(UnlockFailure::Other), Step::None));
        assert_eq!(flow.screen, Screen::ServerCode);
        assert_eq!(flow.error, Some(SETUP_FAILED));
        let Step::Perform(Action::Unlock { password, setup: Some(_) }) =
            flow.submit(code())
        else {
            panic!("expected an unlock with setup");
        };
        assert_eq!(password.as_str(), PW);
    }

    #[test]
    fn a_profile_with_no_server_takes_a_code() {
        let (mut flow, _) =
            UnlockFlow::new(false, &GuiSettings::default());
        let _ = flow.submit(text(PW));
        flow.needs_setup();
        assert_eq!(flow.screen, Screen::ServerCode);
        assert!(matches!(
            flow.submit(code()),
            Step::Perform(Action::Setup(_))
        ));
        assert_eq!(flow.screen, Screen::Working);
    }

    #[test]
    fn an_unfinished_profile_offers_touch_id_after_its_code() {
        let (mut flow, _) =
            UnlockFlow::new(false, &GuiSettings::default());
        let _ = flow.submit(text(PW));
        flow.needs_setup();
        let _ = flow.submit(code());
        assert!(matches!(flow.opened(), Step::None));
        assert_eq!(flow.screen, Screen::TouchIdOffer);
        assert!(matches!(flow.accept_touch_id(true), Step::SaveKeychain));
        assert_eq!(
            flow.take_password().as_deref().map(String::as_str),
            Some(PW)
        );
    }

    #[test]
    fn strength_grows_with_length() {
        assert_eq!(strength(0), 0);
        assert_eq!(strength(11), 0);
        assert!(strength(PW.len()) >= 1);
        assert_eq!(strength(40), 4);
    }
    fn link_text() -> Zeroizing<String> {
        use im_core::group::link_code::{LinkCode, LINK_LIFETIME};
        use im_core::group::MemberId;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let code = LinkCode {
            endpoint: "chat.example:7443".into(),
            pin: Fixed([1; 32]),
            join_box: Fixed([2; 32]),
            write: Fixed([3; 32]),
            secret: Zeroizing::new([4; 32]),
            expires_at: now + LINK_LIFETIME,
            primary: MemberId(Fixed([5; 32])),
        };
        code.encode().unwrap()
    }

    #[test]
    fn a_first_start_can_link_to_the_other_device() {
        let (mut flow, _) = UnlockFlow::new(true, &touch_id());
        flow.begin_link();
        assert_eq!(flow.screen, Screen::LinkCode);
        // a server code is not a link code.
        assert!(matches!(flow.submit(code()), Step::None));
        assert_eq!(flow.screen, Screen::LinkCode);
        assert_eq!(flow.error, Some(onboard::NOT_LINK_CODE));
        assert!(matches!(flow.submit(link_text()), Step::None));
        assert_eq!(flow.screen, Screen::LinkName);
        assert!(matches!(flow.submit(text("  ")), Step::None));
        assert_eq!(flow.screen, Screen::LinkName);
        assert!(matches!(flow.submit(text("Phone")), Step::None));
        assert_eq!(flow.screen, Screen::NewPassword);
        assert!(matches!(flow.submit(text(PW)), Step::None));
        let Step::Perform(Action::Unlock { setup: Some(start), .. }) =
            flow.submit(text(PW))
        else {
            panic!("expected an unlock with a link start");
        };
        let Start::Link(link) = start else {
            panic!("expected a link start");
        };
        assert_eq!(link.name, "Phone");
        assert!(link.code.starts_with("tnom:"));
        assert!(matches!(flow.opened(), Step::None));
        assert_eq!(flow.screen, Screen::LinkSas);
        flow.link_seen();
        assert_eq!(flow.screen, Screen::TouchIdOffer);
    }

    #[test]
    fn a_failed_link_asks_for_a_new_code() {
        let (mut flow, _) = UnlockFlow::new(true, &touch_id());
        flow.begin_link();
        for value in [link_text(), text("Phone"), text(PW), text(PW)] {
            let _ = flow.submit(value);
        }
        let _ = flow.failed(UnlockFailure::Other);
        assert_eq!(flow.screen, Screen::LinkCode);
        assert_eq!(flow.error, Some(onboard::LINK_FAILED));
        // a new code and a name go straight to the unlock again.
        let _ = flow.submit(link_text());
        let step = flow.submit(text("Phone"));
        assert!(matches!(
            step,
            Step::Perform(Action::Unlock { setup: Some(_), .. })
        ));
    }
    #[test]
    fn failed_link_shows_connection_reason_instead_of_bad_code() {
        let (mut flow, _) = UnlockFlow::new(true, &touch_id());
        flow.begin_link();
        for value in [link_text(), text("Phone"), text(PW), text(PW)] {
            let _ = flow.submit(value);
        }
        let _ = flow.failed(UnlockFailure::Connection);
        assert_eq!(flow.screen, Screen::LinkCode);
        assert_eq!(
            flow.error,
            UnlockFailure::Connection.setup_description()
        );
    }
    #[test]
    fn an_existing_profile_can_enable_biometrics_after_password_unlock() {
        let (mut flow, _) =
            UnlockFlow::new(false, &GuiSettings::default());
        flow.request_biometrics(true);
        assert!(flow.biometrics_requested());
        assert!(matches!(flow.submit(text(PW)), Step::Perform(_)));
        assert!(matches!(flow.opened(), Step::None));
        assert_eq!(flow.screen, Screen::TouchIdOffer);
        assert!(!flow.settings().touch_id);
        let step = flow.accept_touch_id(true);
        assert!(matches!(step, Step::SaveKeychain));
        assert!(!flow.settings().touch_id);
        assert_eq!(
            flow.take_password()
                .as_deref()
                .map(|password| password.as_str()),
            Some(PW)
        );
        flow.keychain_saved();
        let (_, next) = UnlockFlow::new(false, &flow.settings());
        assert!(matches!(next, Step::ReadKeychain));
    }

    #[test]
    fn accepting_biometrics_without_a_password_leaves_it_off() {
        let (mut flow, _) =
            UnlockFlow::new(false, &GuiSettings::default());
        flow.accept_touch_id(true);
        assert!(!flow.settings().touch_id);
    }

    #[test]
    fn biometric_setup_never_saves_a_rejected_password() {
        let (mut flow, _) =
            UnlockFlow::new(false, &GuiSettings::default());
        flow.request_biometrics(true);
        let _ = flow.submit(text("wrong password"));
        assert!(matches!(
            flow.failed(UnlockFailure::Password),
            Step::None
        ));
        assert!(flow.take_password().is_none());
        assert!(!flow.settings().touch_id);
        flow.request_biometrics(false);
        assert!(!flow.biometrics_requested());
        let _ = flow.submit(text(PW));
        let _ = flow.opened();
        assert!(!flow.shows());
        assert!(flow.take_password().is_none());
    }
}
