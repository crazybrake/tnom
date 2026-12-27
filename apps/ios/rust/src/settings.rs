//! Transitional ABI; Settings logic borrows the existing app session.
use super::{update, with_active_root, Shared};
use im_app::{
    native_settings::codec::{
        SettingsPresentation, UiContext, MAX_REQUEST,
    },
    session::Session,
};

use im_gui::model::{
    preferences::PreferenceChange, settings::ThemePreference,
};
use std::sync::mpsc::{Receiver, TryRecvError};

pub(super) struct ThemeWrite {
    flow: u64,
    request: u64,
    choice: ThemePreference,
    result: Receiver<Result<(), &'static str>>,
}

pub(super) fn poll_preferences(cx: &mut gpui::App) {
    let Some(shared) = cx.try_global::<Shared>() else {
        return;
    };
    if !shared.screen.read(cx).active {
        return;
    }
    let Some(pending) = &shared.theme_write else {
        return;
    };
    let result = match pending.result.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => {
            Err("Preference writer stopped")
        }
    };
    let window = shared.window;
    let Some(pending) = cx.global_mut::<Shared>().theme_write.take()
    else {
        return;
    };
    match result {
        Ok(()) => {
            cx.global_mut::<Shared>().theme_error = None;
            let _ = window.update(cx, |_, window, cx| {
                im_gui::views::apply_phone_theme(
                    pending.choice,
                    window,
                    cx,
                );
            });
        }
        Err(reason) => {
            cx.global_mut::<Shared>().theme_error =
                Some((pending.flow, pending.request, reason))
        }
    }
}

fn write_theme(token: u64, choice: u32) -> bool {
    let choice = match choice {
        0 => ThemePreference::System,
        1 => ThemePreference::Light,
        2 => ThemePreference::Dark,
        _ => return false,
    };
    let idle = update(|cx| {
        cx.try_global::<Shared>().is_some_and(|s| s.theme_write.is_none())
    })
    .unwrap_or(false);
    if !idle {
        return false;
    }
    let request = with_settings(token, false, |settings, session| {
        settings
            .flow
            .snapshot(session, 0)
            .map(|_| settings.begin_preference())
    })
    .flatten();
    let Some(request) = request else {
        return false;
    };
    update(|cx| {
        let Some(shared) = cx.try_global::<Shared>() else {
            return false;
        };
        let writer = shared.bridge.read(cx).preferences.clone();
        let result = writer
            .ok_or("Preference writer is unavailable")
            .and_then(|w| w.write(PreferenceChange::Theme(choice)));
        match result {
            Ok(result) => {
                let shared = cx.global_mut::<Shared>();
                shared.theme_error = None;
                shared.theme_write = Some(ThemeWrite {
                    flow: token,
                    request,
                    choice,
                    result,
                });
                true
            }
            Err(reason) => {
                cx.global_mut::<Shared>().theme_error =
                    Some((token, request, reason));
                false
            }
        }
    })
    .unwrap_or(false)
}

fn with_settings<T>(
    token: u64,
    notify: bool,
    run: impl FnOnce(&mut SettingsPresentation, &mut Session) -> T,
) -> Option<T> {
    update(|cx| {
        let shared = cx.try_global::<Shared>()?;
        if !shared.screen.read(cx).active
            || shared.bridge.read(cx).session.is_locking()
        {
            return None;
        }
        if shared.settings.as_ref()?.token() != token {
            return None;
        }
        let bridge = shared.bridge.clone();
        let mut settings = cx.global_mut::<Shared>().settings.take()?;
        let result = bridge.update(cx, |bridge, cx| {
            let result = run(&mut settings, &mut bridge.session);
            if notify {
                cx.notify();
            }
            result
        });
        cx.global_mut::<Shared>().settings = Some(settings);
        Some(result)
    })
    .flatten()
}

#[no_mangle]
pub extern "C" fn im_ios_settings_open(source: u64) -> u64 {
    let allowed = update(|cx| {
        cx.try_global::<Shared>().is_some_and(|s| s.settings.is_none())
    })
    .unwrap_or(false);
    if !allowed {
        return 0;
    }
    let mut devices = false;
    let mut connection = false;
    let mut backup = false;
    if !with_active_root(|root, window, cx| {
        let pending = root.phone_settings_pending_source(cx);
        let system = pending != 0 && pending == source;
        connection =
            system && root.phone_settings_connection_requested(cx);
        backup = system && root.phone_take_backup_request(cx);
        devices = system && !connection && !backup;
        root.phone_settings_begin(source, window, cx)
    }) {
        return 0;
    }
    update(|cx| {
        let Some(shared) = cx.try_global::<Shared>() else { return 0 };
        let bridge = shared.bridge.clone();
        let flow = bridge.update(cx, |bridge, _| {
            SettingsPresentation::open(&mut bridge.session)
        });
        let token = flow.as_ref().map_or(0, SettingsPresentation::token);
        cx.global_mut::<Shared>().settings = flow;
        cx.global_mut::<Shared>().settings_devices = devices;
        cx.global_mut::<Shared>().settings_connection = connection;
        cx.global_mut::<Shared>().settings_backup = backup;
        if token == 0 {
            let active = cx.global::<Shared>().screen.read(cx).active;
            bridge.update(cx, |bridge, _| {
                bridge.native_settings_visible = false;
                bridge.session.set_interface_active(active);
            });
        }
        token
    })
    .unwrap_or(0)
}

/// Output is writable for capacity bytes. Never writes a partial snapshot.
#[no_mangle]
pub unsafe extern "C" fn im_ios_settings_snapshot(
    token: u64,
    output: *mut u8,
    capacity: usize,
) -> usize {
    let mut context = UiContext::default();
    if !with_active_root(|root, _, cx| {
        context = root.phone_settings_context(cx);
        true
    }) {
        return 0;
    }
    context.notifications =
        unsafe { super::im_native_background_enabled() };
    update(|cx| {
        if let Some(shared) = cx.try_global::<Shared>() {
            context.initial_devices = shared.settings_devices;
            context.initial_connection = shared.settings_connection;
            context.initial_backup = shared.settings_backup;
            let authorization = shared
                .settings
                .as_ref()
                .and_then(|s| s.authorization())
                .map(|a| a.0);
            context.biometric_pending =
                shared.biometric_read.as_ref().is_some_and(|r| {
                    r.flow == token && Some(r.request) == authorization
                });
            context.biometric_error = shared
                .biometric_error
                .as_ref()
                .filter(|(flow, request, _)| {
                    *flow == token && Some(*request) == authorization
                })
                .map(|(_, _, reason)| (*reason).to_owned());
            context.preference_pending = shared.theme_write.is_some();
            context.preference_error = shared
                .theme_error
                .as_ref()
                .filter(|(flow, _, _)| *flow == token)
                .map(|(_, _, reason)| (*reason).to_owned());
        }
    });
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    with_settings(token, false, |settings, session| {
        let Some(bytes) = settings.snapshot(session, now, &context) else {
            return 0;
        };
        if !output.is_null() && capacity >= bytes.len() {
            unsafe {
                std::ptr::copy_nonoverlapping(
                    bytes.as_ptr(),
                    output,
                    bytes.len(),
                );
            }
        }
        bytes.len()
    })
    .unwrap_or(0)
}

/// Input is UTF-8 readable for length bytes. Passwords have their own call.
#[no_mangle]
pub unsafe extern "C" fn im_ios_settings_action(
    token: u64,
    input: *const u8,
    length: usize,
) -> bool {
    if input.is_null() || length > MAX_REQUEST {
        return false;
    }
    let bytes = unsafe { std::slice::from_raw_parts(input, length) };
    if let Ok(Some(choice)) =
        im_app::native_settings::codec::theme_request(bytes)
    {
        return write_theme(token, choice);
    }
    with_settings(token, true, |settings, session| {
        settings.request(session, bytes)
    })
    .unwrap_or(false)
}

#[no_mangle]
pub extern "C" fn im_ios_settings_close(token: u64) {
    let closed = update(|cx| {
        let Some(shared) = cx.try_global::<Shared>() else { return false };
        if shared.settings.as_ref().is_none_or(|s| s.token() != token) {
            return false;
        }
        let bridge = shared.bridge.clone();
        let active = shared.screen.read(cx).active;
        if shared.biometric_read.as_ref().is_some_and(|r| r.flow == token)
        {
            cx.global_mut::<Shared>().biometric_read = None;
        }
        let Some(settings) = cx.global_mut::<Shared>().settings.take()
        else {
            return false;
        };
        bridge.update(cx, |bridge, cx| {
            settings.close(&mut bridge.session);
            bridge.native_settings_visible = false;
            bridge.session.set_interface_active(active);
            cx.notify();
        });
        true
    })
    .unwrap_or(false);
    if closed {
        with_active_root(|root, window, cx| {
            root.phone_settings_end(window, cx);
            true
        });
    }
}

pub(super) struct BiometricRead {
    flow: u64,
    request: u64,
    result: Receiver<
        Result<
            zeroize::Zeroizing<String>,
            im_gui::platform::KeychainError,
        >,
    >,
}

pub(super) fn drop_biometrics(cx: &mut gpui::App) {
    if cx.try_global::<Shared>().is_some() {
        cx.global_mut::<Shared>().biometric_read = None;
        cx.global_mut::<Shared>().biometric_error = None;
    }
}

pub(super) fn poll_biometrics(cx: &mut gpui::App) {
    let Some(shared) = cx.try_global::<Shared>() else {
        return;
    };
    if !shared.screen.read(cx).active {
        return;
    }
    let Some(read) = &shared.biometric_read else {
        return;
    };
    let result = match read.result.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => {
            Err(im_gui::platform::KeychainError::Failed)
        }
    };
    let bridge = shared.bridge.clone();
    let Some(read) = cx.global_mut::<Shared>().biometric_read.take()
    else {
        return;
    };
    let valid =
        cx.global::<Shared>().settings.as_ref().is_some_and(|settings| {
            settings.token() == read.flow
                && settings
                    .authorization()
                    .is_some_and(|a| a.0 == read.request)
        });
    if !valid {
        return;
    }
    match result {
        Ok(password) => {
            let Some(mut settings) =
                cx.global_mut::<Shared>().settings.take()
            else {
                return;
            };
            bridge.update(cx, |bridge, cx| {
                settings.password(
                    &mut bridge.session,
                    read.request,
                    password,
                );
                cx.notify();
            });
            cx.global_mut::<Shared>().settings = Some(settings);
        }
        Err(_) => {
            cx.global_mut::<Shared>().biometric_error = Some((
                read.flow,
                read.request,
                concat!(
                    "Biometrics did not authorize linking. ",
                    "Enter the profile password or try again."
                ),
            ));
        }
    }
}

#[no_mangle]
pub extern "C" fn im_ios_settings_pending() -> u64 {
    let mut source = 0;
    with_active_root(|root, _, cx| {
        source = root.phone_settings_pending_source(cx);
        true
    });
    source
}

#[no_mangle]
pub extern "C" fn im_ios_settings_biometrics(
    token: u64,
    request: u64,
) -> bool {
    let mut enabled = false;
    with_active_root(|root, _, cx| {
        enabled = root.phone_settings_context(cx).biometrics;
        true
    });
    if !enabled {
        return false;
    }
    let ready = update(|cx| {
        cx.try_global::<Shared>()
            .is_some_and(|s| s.biometric_read.is_none())
    })
    .unwrap_or(false);
    if !ready {
        return false;
    }
    if !with_settings(token, false, |s, session| {
        s.prepare_biometrics(session, request)
    })
    .unwrap_or(false)
    {
        return false;
    }
    update(|cx| {
        let Some(shared) = cx.try_global::<Shared>() else {
            return false;
        };
        let bridge = shared.bridge.read(cx);
        let Some(platform) = bridge.platform.clone() else {
            return false;
        };
        let profile = bridge.session.state.path.clone();
        let (send, result) = std::sync::mpsc::channel();
        if std::thread::Builder::new()
            .name("im-device-auth".into())
            .spawn(move || {
                let _ = send.send(platform.read_password(&profile));
            })
            .is_err()
        {
            return false;
        }
        cx.global_mut::<Shared>().biometric_error = None;
        cx.global_mut::<Shared>().biometric_read =
            Some(BiometricRead { flow: token, request, result });
        true
    })
    .unwrap_or(false)
}

/// A password is readable for length bytes for this call only.
#[no_mangle]
pub unsafe extern "C" fn im_ios_settings_password(
    token: u64,
    request: u64,
    input: *const u8,
    length: usize,
) -> bool {
    if length > MAX_REQUEST || (input.is_null() && length != 0) {
        return false;
    }
    let bytes = if length == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(input, length) }
    };
    let Ok(password) = std::str::from_utf8(bytes) else {
        return false;
    };
    with_settings(token, true, |settings, session| {
        settings.password(session, request, password.to_owned().into())
    })
    .unwrap_or(false)
}

/// Code and name are readable for their lengths; no input is retained.
#[no_mangle]
pub unsafe extern "C" fn im_ios_settings_join(
    token: u64,
    code: *const u8,
    code_length: usize,
    name: *const u8,
    name_length: usize,
) -> bool {
    if code.is_null()
        || name.is_null()
        || code_length > MAX_REQUEST
        || name_length > MAX_REQUEST
    {
        return false;
    }
    let code = unsafe { std::slice::from_raw_parts(code, code_length) };
    let name = unsafe { std::slice::from_raw_parts(name, name_length) };
    let (Ok(code), Ok(name)) =
        (std::str::from_utf8(code), std::str::from_utf8(name))
    else {
        return false;
    };
    with_settings(token, true, |settings, session| {
        settings.join(session, code.to_owned().into(), name.to_owned())
    })
    .unwrap_or(false)
}

/// The current owned code is copied only to a sufficiently large buffer.
#[no_mangle]
pub unsafe extern "C" fn im_ios_settings_code(
    token: u64,
    output: *mut u8,
    capacity: usize,
) -> usize {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    with_settings(token, false, |settings, session| {
        let Some(code) = settings.flow.link_code(session, now) else {
            return 0;
        };
        if !output.is_null() && capacity >= code.len() {
            unsafe {
                std::ptr::copy_nonoverlapping(
                    code.as_ptr(),
                    output,
                    code.len(),
                );
            }
        }
        code.len()
    })
    .unwrap_or(0)
}

/// The words of a new recovery key, only to a buffer that takes all.
#[no_mangle]
pub unsafe extern "C" fn im_ios_settings_words(
    token: u64,
    output: *mut u8,
    capacity: usize,
) -> usize {
    with_settings(token, false, |settings, session| {
        let Some(words) = settings.flow.recovery_words(session) else {
            return 0;
        };
        if !output.is_null() && capacity >= words.len() {
            unsafe {
                std::ptr::copy_nonoverlapping(
                    words.as_ptr(),
                    output,
                    words.len(),
                );
            }
        }
        words.len()
    })
    .unwrap_or(0)
}

/// The three asked words. True when the key works now.
#[no_mangle]
pub unsafe extern "C" fn im_ios_settings_recovery(
    token: u64,
    input: *const u8,
    length: usize,
) -> bool {
    if input.is_null() || length > MAX_REQUEST {
        return false;
    }
    let bytes = unsafe { std::slice::from_raw_parts(input, length) };
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let words = zeroize::Zeroizing::new(text.to_owned());
    with_settings(token, true, |settings, session| {
        settings.recovery_check(session, words)
    })
    .unwrap_or(false)
}

/// The 24 words of a lost primary. True when the worker has them.
#[no_mangle]
pub unsafe extern "C" fn im_ios_settings_old_words(
    token: u64,
    input: *const u8,
    length: usize,
) -> bool {
    if input.is_null() || length > MAX_REQUEST {
        return false;
    }
    let bytes = unsafe { std::slice::from_raw_parts(input, length) };
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let words = zeroize::Zeroizing::new(text.to_owned());
    with_settings(token, true, |settings, session| {
        settings.old_words(session, words)
    })
    .unwrap_or(false)
}

#[no_mangle]
pub extern "C" fn im_ios_settings_cancel_authorization(token: u64) {
    update(|cx| {
        let Some(shared) = cx.try_global::<Shared>() else {
            return;
        };
        if shared.settings.as_ref().is_none_or(|s| s.token() != token) {
            return;
        }
        let bridge = shared.bridge.clone();
        if shared.biometric_read.as_ref().is_some_and(|r| r.flow == token)
        {
            cx.global_mut::<Shared>().biometric_read = None;
        }
        let Some(mut settings) = cx.global_mut::<Shared>().settings.take()
        else {
            return;
        };
        bridge.update(cx, |bridge, cx| {
            settings.request(
                &mut bridge.session,
                br#"{"op":"cancel_authorization"}"#,
            );
            cx.notify();
        });
        cx.global_mut::<Shared>().settings = Some(settings);
    });
}
