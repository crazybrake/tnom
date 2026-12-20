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
    if !with_active_root(|root, window, cx| {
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

/// Input is UTF-8 readable for length bytes; passwords use a separate call.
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
