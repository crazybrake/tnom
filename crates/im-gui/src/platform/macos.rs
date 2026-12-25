use super::{KeychainError, Platform};
use block2::RcBlock;
use objc2::runtime::Bool;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSImage};
use objc2_foundation::{NSData, NSError, NSProcessInfo, NSString};
use objc2_local_authentication::{LAContext, LAPolicy};
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
use std::path::Path;
use std::sync::mpsc;
use zeroize::Zeroizing;

const SERVICE: &str = im_core::brand::KEYCHAIN_SERVICE;
const NOT_FOUND: i32 = -25300;
const USER_CANCEL: isize = -2;
const APP_CANCEL: isize = -9;
const SYSTEM_CANCEL: isize = -4;

/// Keychain item `tnom` / canonical profile path, guarded by a Touch ID
/// check of the app (plan B): the check runs before each read.
pub struct MacPlatform;

fn account(profile: &Path) -> String {
    let path =
        profile.canonicalize().unwrap_or_else(|_| profile.to_path_buf());
    path.to_string_lossy().into_owned()
}

fn map_status(code: i32) -> KeychainError {
    if code == NOT_FOUND {
        KeychainError::NotFound
    } else {
        KeychainError::Failed
    }
}

fn map_la_code(code: isize) -> KeychainError {
    match code {
        USER_CANCEL | APP_CANCEL | SYSTEM_CANCEL => {
            KeychainError::Cancelled
        }
        _ => KeychainError::Failed,
    }
}

/// Waits for the Touch ID answer on the calling thread. Never call it
/// on the GPUI main thread.
fn check_biometry() -> Result<(), KeychainError> {
    let context = unsafe { LAContext::new() };
    let policy = LAPolicy::DeviceOwnerAuthenticationWithBiometrics;
    unsafe { context.canEvaluatePolicy_error(policy) }
        .map_err(|error| map_la_code(error.code()))?;
    let (sender, receiver) = mpsc::channel::<Result<(), KeychainError>>();
    let reply = RcBlock::new(move |ok: Bool, error: *mut NSError| {
        let result = if ok.as_bool() {
            Ok(())
        } else if error.is_null() {
            Err(KeychainError::Failed)
        } else {
            Err(map_la_code(unsafe { (*error).code() }))
        };
        let _ = sender.send(result);
    });
    let reason = NSString::from_str("unlock your tnom profile");
    unsafe {
        context
            .evaluatePolicy_localizedReason_reply(policy, &reason, &reply)
    };
    receiver.recv().unwrap_or(Err(KeychainError::Failed))
}

impl Platform for MacPlatform {
    fn read_password(
        &self,
        profile: &Path,
    ) -> Result<Zeroizing<String>, KeychainError> {
        check_biometry()?;
        let bytes = Zeroizing::new(
            get_generic_password(SERVICE, &account(profile))
                .map_err(|error| map_status(error.code()))?,
        );
        std::str::from_utf8(&bytes)
            .map(|text| Zeroizing::new(text.to_owned()))
            .map_err(|_| KeychainError::Failed)
    }

    fn save_password(
        &self,
        profile: &Path,
        password: &str,
    ) -> Result<(), KeychainError> {
        set_generic_password(
            SERVICE,
            &account(profile),
            password.as_bytes(),
        )
        .map_err(|error| map_status(error.code()))
    }

    fn delete_password(&self, profile: &Path) {
        let _ = delete_generic_password(SERVICE, &account(profile));
    }
}

const ICON: &[u8] = include_bytes!("../../assets/app-icon.png");

/// Sets the Dock icon and the process name of the app. A plain binary
/// has no bundle, so macOS shows the icon of a terminal program and the
/// file name; this runs on the main thread after the app starts.
pub fn set_identity(name: &str) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(main);
    let data = NSData::with_bytes(ICON);
    if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
        unsafe { app.setApplicationIconImage(Some(&image)) };
    }
    NSProcessInfo::processInfo().setProcessName(&NSString::from_str(name));
}

/// The app menu: "About" shows the build, "Settings…" opens the
/// Settings window of the active window, and Quit ends the app. The Edit
/// menu gives the text keys and the emoji palette, as in each Mac app.
pub fn set_menus(
    cx: &mut gpui::App,
    name: &str,
    about_title: &str,
    about: impl gpui::Action,
    settings: impl gpui::Action,
    emoji: impl gpui::Action,
    quit: impl gpui::Action,
) {
    use gpui::{MenuItem, OsAction};
    use gpui_component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
    cx.set_menus([
        gpui::Menu::new(name.to_owned()).items([
            MenuItem::action(about_title, about),
            MenuItem::separator(),
            MenuItem::action("Settings…", settings),
            MenuItem::separator(),
            MenuItem::action("Quit", quit),
        ]),
        gpui::Menu::new("Edit").items([
            MenuItem::os_action("Undo", Undo, OsAction::Undo),
            MenuItem::os_action("Redo", Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action(
                "Select All",
                SelectAll,
                OsAction::SelectAll,
            ),
            MenuItem::separator(),
            MenuItem::action("Emoji & Symbols", emoji),
        ]),
    ]);
}
