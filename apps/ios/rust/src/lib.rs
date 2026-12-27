//! iOS host for the shared GPUI client. FFI runs on the main thread.
#![cfg(target_os = "ios")]

mod platform;
mod settings;
mod composer;

mod participant;

use gpui::{
    div, point, px, AnyWindowHandle, App, AppContext, Application,
    ApplicationHandle, Context, Entity, Global, IntoElement, KeyBinding,
    ParentElement, Render, Styled, Window, WindowOptions,
};
use gpui_component::input::{
    MoveEnd, MoveHome, MoveToEnd, MoveToNextWord, MoveToPreviousWord,
    MoveToStart, Paste, SelectAll, SelectToEnd, SelectToEndOfLine,
    SelectToNextWordEnd, SelectToPreviousWordStart, SelectToStart,
    SelectToStartOfLine,
};
use gpui_component::ActiveTheme;
use im_app::state::Phase;
use im_gui::bridge::Bridge;
use im_gui::mobile::{MenuFeedback, Mobile, TextSizes};
use im_gui::model::background::BackgroundNotice;
use im_gui::model::mobile::Insets;
use im_gui::views::Root;
use std::cell::RefCell;
use std::ffi::{c_char, CStr};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

thread_local! {
    static PENDING_URL: RefCell<Option<zeroize::Zeroizing<String>>> =
        const { RefCell::new(None) };
    static APP: RefCell<Option<ApplicationHandle>> = const {
        RefCell::new(None)
    };
}

struct Shared {
    biometric_read: Option<settings::BiometricRead>,
    biometric_error: Option<(u64,u64,&'static str)>,
    settings_devices: bool,
    settings_connection: bool,
    settings_backup: bool,
    theme_write: Option<settings::ThemeWrite>,
    theme_error: Option<(u64, u64, &'static str)>,
    settings: Option<im_app::native_settings::codec::SettingsPresentation>,
    bridge: Entity<Bridge>,
    screen: Entity<PhoneRoot>,
    window: AnyWindowHandle,
    notice: BackgroundNotice,
    pending_notice: bool,
    notice_context: Option<(bool, bool)>,
}
impl Global for Shared {}

struct PhoneRoot {
    bridge: Entity<Bridge>,
    content: Option<Entity<Root>>,
    active: bool,
    status_dark: Option<bool>,
}

impl Render for PhoneRoot {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let dark = cx.theme().mode.is_dark();
        if self.status_dark != Some(dark) {
            self.status_dark = Some(dark);
            gpui_mobile::ios::set_status_bar_style(if dark {
                gpui_mobile::StatusBarContentStyle::Light
            } else {
                gpui_mobile::StatusBarContentStyle::Dark
            });
        }
        let base = div().size_full().bg(cx.theme().background);
        if !self.active || self.bridge.read(cx).session.is_locking() {
            return base;
        }
        let bridge = self.bridge.clone();
        let content = self.content.get_or_insert_with(|| {
            cx.new(|cx| {
                Root::new(
                    bridge,
                    Arc::new(platform::IosPlatform),
                    window,
                    cx,
                )
            })
        });
        PENDING_URL.with(|slot| {
            if let Some(code) = slot.borrow_mut().take() {
                content.update(cx, |root, cx| {
                    root.phone_open_url(&code, cx);
                });
            }
        });
        let size = window.viewport_size();
        let [x, y, width, height] = cx
            .global::<Mobile>()
            .insets
            .content(f32::from(size.width), f32::from(size.height));
        base.bg(content.read(cx).phone_background(window, cx)).child(
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(width))
                .h(px(height))
                .child(content.clone()),
        )
    }
}

fn update<T>(run: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|slot| slot.borrow().as_ref().map(|app| app.update(run)))
}

fn bind_text_keys(cx: &mut App) {
    let input = Some("Input");
    cx.bind_keys([
        KeyBinding::new("cmd-a", SelectAll, input),
        KeyBinding::new("alt-left", MoveToPreviousWord, input),
        KeyBinding::new("alt-right", MoveToNextWord, input),
        KeyBinding::new(
            "alt-shift-left",
            SelectToPreviousWordStart,
            input,
        ),
        KeyBinding::new("alt-shift-right", SelectToNextWordEnd, input),
        KeyBinding::new("cmd-left", MoveHome, input),
        KeyBinding::new("cmd-right", MoveEnd, input),
        KeyBinding::new("cmd-shift-left", SelectToStartOfLine, input),
        KeyBinding::new("cmd-shift-right", SelectToEndOfLine, input),
        KeyBinding::new("cmd-up", MoveToStart, input),
        KeyBinding::new("cmd-down", MoveToEnd, input),
        KeyBinding::new("cmd-shift-up", SelectToStart, input),
        KeyBinding::new("cmd-shift-down", SelectToEnd, input),
    ]);
}

extern "C" {
    fn gpui_ios_set_scene_filter(
        filter: Option<
            unsafe extern "C" fn(
                *const std::ffi::c_void,
            ) -> *const std::ffi::c_void,
        >,
    );
}

/// UIKit passes a non-null UTF-8 path valid for this call.
#[no_mangle]
pub unsafe extern "C" fn im_ios_start(profile: *const c_char) -> i32 {
    if profile.is_null() {
        return 1;
    }
    let Ok(path) = (unsafe { CStr::from_ptr(profile) }).to_str() else {
        return 1;
    };
    unsafe { gpui_ios_set_scene_filter(Some(im_ios_mask_scene)) };
    let Ok(mut bridge) = Bridge::new(PathBuf::from(path), false) else {
        return 1;
    };
    bridge.session.set_automatic_tor_bridges(false);
    let state = gpui_mobile::ios::ffi::gpui_ios_initialize();
    if state.is_null() {
        return 1;
    }
    // No log subscriber: the upstream input info logs stay disabled.
    let app = Application::with_platform(Rc::new(
        gpui_mobile::ios::IosPlatform::new(),
    ))
    .with_assets(im_gui::assets::assets())
    .run_embedded(move |cx| {
        gpui_component::init(cx);
        bind_text_keys(cx);
        im_gui::views::bind_keys(cx);
        cx.set_global(Mobile::default());
        cx.set_global(im_gui::mobile::NativeComposer);
        cx.set_global(im_gui::mobile::NativeSettings);
        cx.set_global(MenuFeedback(Rc::new(platform::menu_feedback)));
        cx.set_global(im_gui::mobile::NativeMemberPresenter(
            Rc::new(platform::member_menu)));
        cx.set_global(im_gui::mobile::NativeHeaderPresenter(
            Rc::new(platform::header_menu)));
        let bridge = cx.new(|_| bridge);
        let opened =
            cx.open_window(WindowOptions::default(), |window, cx| {
                let screen = cx.new(|_| PhoneRoot {
                    bridge: bridge.clone(),
                    content: None,
                    active: false,
                    status_dark: None,
                });
                cx.set_global(Shared {
                    biometric_read: None,
                    biometric_error: None,
                    settings_devices: false,
                    settings_connection: false,
                    settings_backup: false,
                    theme_write: None,
                    theme_error: None,
                    settings: None,
                    bridge,
                    screen: screen.clone(),
                    window: window.window_handle(),
                    notice: BackgroundNotice::default(),
                    pending_notice: false,
                    notice_context: None,
                });
                cx.new(|cx| gpui_component::Root::new(screen, window, cx))
            });
        if opened.is_err() {
            cx.quit();
        }
    });
    APP.with(|slot| *slot.borrow_mut() = Some(app));
    gpui_mobile::ios::ffi::gpui_ios_did_finish_launching(state);
    if update(|cx| cx.try_global::<Shared>().is_some()).unwrap_or(false) {
        0
    } else {
        1
    }
}

fn with_active_root(
    action: impl FnOnce(&mut Root, &mut Window, &mut Context<Root>) -> bool,
) -> bool {
    with_root(false, action)
}

fn with_root(
    cleanup: bool,
    action: impl FnOnce(&mut Root, &mut Window, &mut Context<Root>) -> bool,
) -> bool {
    update(|cx| {
        let Some(shared) = cx.try_global::<Shared>() else { return false };
        let screen = shared.screen.read(cx);
        if !cleanup
            && (!screen.active
                || shared.bridge.read(cx).session.is_locking())
        {
            return false;
        }
        let Some(root) = screen.content.clone() else { return false };
        shared
            .window
            .update(cx, |_, window, cx| {
                root.update(cx, |root, cx| action(root, window, cx))
            })
            .unwrap_or(false)
    })
    .unwrap_or(false)
}

#[repr(C)]
pub struct MessageTarget {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    token: u64,
    can_delete: bool,
    chat_actions: u32,
    disabled_actions: u32,
    kind: u32,
    leave_blocked: bool,
}

#[repr(C)]
pub struct HeaderColors {
    background: [f32; 4],
    foreground: [f32; 4],
}

#[no_mangle]
pub unsafe extern "C" fn im_ios_header_colors(colors: *mut HeaderColors)
    -> bool {
    if colors.is_null() { return false; }
    with_active_root(|root, _, cx| {
        let (background, foreground) = root.phone_header_colors(cx);
        unsafe { colors.write(HeaderColors { background, foreground }); }
        true
    })
}

/// Current native chat-list field; the returned length includes NUL.
#[repr(C)]
pub struct ListSearchTarget {
    x: f32, y: f32, width: f32, height: f32,
    clip_x: f32, clip_y: f32, clip_width: f32, clip_height: f32,
    active: bool,
}

#[no_mangle]
pub unsafe extern "C" fn im_ios_list_search(
    target: *mut ListSearchTarget, text: *mut u8, capacity: usize,
) -> usize {
    if target.is_null() { return 0; }
    let mut length = 0;
    with_active_root(|root, window, cx| {
        let Some((bounds, value, active, clip)) =
            root.phone_list_search(window, cx)
            else { return false; };
        length = value.len() + 1;
        unsafe {
            target.write(ListSearchTarget {
                x: bounds.origin.x.into(), y: bounds.origin.y.into(),
                width: bounds.size.width.into(),
                height: bounds.size.height.into(),
                clip_x: clip.origin.x.into(),
                clip_y: clip.origin.y.into(),
                clip_width: clip.size.width.into(),
                clip_height: clip.size.height.into(), active,
            });
            if !text.is_null() && capacity >= length {
                std::ptr::copy_nonoverlapping(value.as_ptr(), text,
                    value.len());
                text.add(value.len()).write(0);
            }
        }
        true
    });
    length
}

#[no_mangle]
pub unsafe extern "C" fn im_ios_list_search_edit(
    text: *const u8, length: usize, command: u32,
) -> bool {
    if command > 3 || length > 65536 || (length > 0 && text.is_null()) {
        return false;
    }
    let bytes = if length == 0 { &[] } else {
        unsafe { std::slice::from_raw_parts(text, length) }
    };
    let Ok(text) = std::str::from_utf8(bytes) else { return false; };
    with_active_root(|root, window, cx| {
        root.phone_list_search_edit(text, command, window, cx)
    })
}

/// The header slot is 1 for Chats or 2 for the open chat.
/// Output pointers are writable for their stated lengths for this call.
#[no_mangle]
pub unsafe extern "C" fn im_ios_header_menu(
    slot: u32,
    target: *mut MessageTarget,
    text: *mut u8,
    capacity: usize,
) -> usize {
    if target.is_null() {
        return 0;
    }
    let mut length = 0;
    with_active_root(|root, window, cx| {
        let Some(menu) = root.phone_header_menu(slot, window, cx) else {
            return false;
        };
        length = menu.text.len();
        unsafe {
            target.write(MessageTarget {
                x: menu.bounds.origin.x.into(),
                y: menu.bounds.origin.y.into(),
                width: menu.bounds.size.width.into(),
                height: menu.bounds.size.height.into(),
                token: menu.token,
                can_delete: false,
                chat_actions: menu.chat_actions,
                disabled_actions: menu.disabled_actions,
                kind: menu.kind,
                leave_blocked: menu.leave_blocked,
            });
            if !text.is_null() && capacity >= length {
                std::ptr::copy_nonoverlapping(
                    menu.text.as_ptr(),
                    text,
                    length,
                );
            }
        }
        true
    });
    length
}

#[no_mangle]
pub extern "C" fn im_ios_header_action(token: u64, code: u32) -> bool {
    with_active_root(|root, window, cx| {
        root.phone_header_action(token, code, window, cx)
    })
}

/// Output pointers are writable for their stated lengths for this call.
#[no_mangle]
pub unsafe extern "C" fn im_ios_message_menu(
    x: f32,
    y: f32,
    target: *mut MessageTarget,
    text: *mut u8,
    capacity: usize,
) -> usize {
    if target.is_null() || !x.is_finite() || !y.is_finite() {
        return 0;
    }
    let mut length = 0;
    with_active_root(|root, window, cx| {
        let Some(menu) =
            root.phone_message_menu(point(px(x), px(y)), window, cx)
        else {
            return false;
        };
        length = menu.text.len();
        unsafe {
            target.write(MessageTarget {
                x: menu.bounds.origin.x.into(),
                y: menu.bounds.origin.y.into(),
                width: menu.bounds.size.width.into(),
                height: menu.bounds.size.height.into(),
                token: menu.token,
                can_delete: menu.can_delete,
                chat_actions: menu.chat_actions,
                disabled_actions: menu.disabled_actions,
                kind: menu.kind,
                leave_blocked: menu.leave_blocked,
            });
            if !text.is_null() && capacity >= length {
                std::ptr::copy_nonoverlapping(
                    menu.text.as_ptr(),
                    text,
                    length,
                );
            }
        }
        true
    });
    length
}

/// The token comes from the native participant-menu presentation queue.
/// Output pointers are writable for their stated lengths for this call.
#[no_mangle]
pub unsafe extern "C" fn im_ios_member_menu(
    token: u64, target: *mut MessageTarget, text: *mut u8, capacity: usize,
) -> usize {
    if target.is_null() { return 0; }
    let mut length = 0;
    with_active_root(|root, window, cx| {
        let Some(menu) = root.phone_member_menu(token, window, cx) else {
            return false;
        };
        length = menu.text.len();
        unsafe {
            target.write(MessageTarget {
                x: menu.bounds.origin.x.into(),
                y: menu.bounds.origin.y.into(),
                width: menu.bounds.size.width.into(),
                height: menu.bounds.size.height.into(),
                token: menu.token, can_delete: false,
                chat_actions: menu.chat_actions,
                disabled_actions: menu.disabled_actions,
                kind: menu.kind, leave_blocked: false,
            });
            if !text.is_null() && capacity >= length {
                std::ptr::copy_nonoverlapping(menu.text.as_ptr(), text,
                    length);
            }
        }
        true
    });
    length
}

#[no_mangle]
pub extern "C" fn im_ios_message_menu_valid(token: u64) -> bool {
    with_active_root(|root, window, cx| {
        root.phone_message_menu_action(token, None, window, cx)
    })
}

#[no_mangle]
pub extern "C" fn im_ios_message_menu_action(
    token: u64,
    action: u32,
) -> bool {
    with_root(action == 0, |root, window, cx| {
        root.phone_message_menu_action(token, Some(action), window, cx)
    })
}

/// A UIKit edge gesture queries first, then commits on completion.
#[no_mangle]
pub extern "C" fn im_ios_back(commit: bool, offset: f32) -> bool {
    with_active_root(|root, window, cx| {
        root.phone_back(window, cx, commit, offset)
    })
}

#[no_mangle]
pub extern "C" fn im_ios_back_touch_allowed(x: f32, y: f32) -> bool {
    with_active_root(|root, window, cx| {
        root.phone_back_touch_allowed(point(px(x), px(y)), window, cx)
    })
}

/// A downward pan can reveal search when it starts in a page header.
#[no_mangle]
pub extern "C" fn im_ios_pull_search(
    y: f32,
    upward: bool,
    finish: bool,
) -> bool {
    with_active_root(|root, window, cx| {
        root.phone_pull_search(window, cx, y, upward, finish)
    })
}

fn with_paste_target(
    action: impl FnOnce(gpui::FocusHandle, &mut Window, &mut App),
) -> bool {
    update(|cx| {
        let Some(shared) = cx.try_global::<Shared>() else {
            return false;
        };
        if !shared.screen.read(cx).active
            || shared.bridge.read(cx).session.is_locking()
        {
            return false;
        }
        shared
            .window
            .update(cx, |_, window, cx| {
                let Some(focus) = window.focused(cx) else {
                    return false;
                };
                if !window.is_action_available_in(&Paste, &focus) {
                    return false;
                }
                action(focus, window, cx);
                true
            })
            .unwrap_or(false)
    })
    .unwrap_or(false)
}

#[no_mangle]
pub extern "C" fn im_ios_can_paste() -> bool {
    with_paste_target(|_, _, _| {})
}

#[no_mangle]
pub extern "C" fn im_ios_paste() {
    with_paste_target(|focus, window, cx| {
        focus.dispatch_action(&Paste, window, cx);
    });
}

/// UIKit supplies UTF-8 bytes valid for this call, on the main thread.
/// No URL text is logged or written to disk.
#[no_mangle]
pub unsafe extern "C" fn im_ios_open_url(
    bytes: *const u8,
    length: usize,
) -> bool {
    if bytes.is_null() || length == 0 || length > 4096 {
        return false;
    }
    let bytes = unsafe { std::slice::from_raw_parts(bytes, length) };
    let Ok(text) = std::str::from_utf8(bytes) else { return false };
    if !text.starts_with("tnom:") {
        return false;
    }
    PENDING_URL.with(|slot| {
        *slot.borrow_mut() = Some(zeroize::Zeroizing::new(text.into()));
    });
    update(|cx| {
        if let Some(shared) = cx.try_global::<Shared>() {
            let screen = shared.screen.clone();
            screen.update(cx, |_, cx| cx.notify());
        }
    });
    true
}

/// Returns true while the worker still owns a closing profile.
#[no_mangle]
pub extern "C" fn im_ios_poll() -> bool {
    update(|cx| {
        settings::poll_preferences(cx);
        settings::poll_biometrics(cx);
        let Some(shared) = cx.try_global::<Shared>() else { return false };
        let (bridge, screen) =
            (shared.bridge.clone(), shared.screen.clone());
        let window = shared.window;
        let _ = window.update(cx, |_, window, cx| {
            im_gui::views::sync_phone_theme(window, cx);
        });
        let (changed, locking) = bridge.update(cx, |bridge, cx| {
            let changed = bridge.pump();
            if changed {
                cx.notify();
            }
            (changed, bridge.session.is_locking())
        });
        if changed {
            screen.update(cx, |_, cx| cx.notify());
        }
        let enabled = unsafe { im_native_background_enabled() };
        let background = !screen.read(cx).active;
        let context = Some((enabled, background));
        if !changed && cx.global::<Shared>().notice_context == context {
            return locking;
        }
        let session = &bridge.read(cx).session;
        let open = matches!(session.state.phase, Phase::Open);
        let ids: Vec<String> = session
            .state
            .snapshot
            .chats
            .iter()
            .filter(|chat| !chat.saved && chat.unread > 0)
            .flat_map(|chat| {
                chat.messages
                    .iter()
                    .skip(chat.first_unread.unwrap_or(chat.messages.len()))
                    .filter(|message| {
                        !message.outgoing
                            && !message.deleted
                            && message.event.is_none()
                    })
                    .map(|message| format!("{}:{}", chat.id, message.id))
            })
            .collect();
        let shared = cx.global_mut::<Shared>();
        shared.notice_context = context;
        let alert = shared.notice.observe(
            enabled && open,
            background,
            ids.iter().map(String::as_str),
        );
        shared.pending_notice = enabled
            && open
            && background
            && (shared.pending_notice || alert);
        locking
    })
    .unwrap_or(false)
}

#[no_mangle]
pub extern "C" fn im_ios_active(active: bool) {
    if !active {
        im_gui::phone_mask::clear();
    }
    update(|cx| {
        if let Some(shared) = cx.try_global::<Shared>() {
            let (screen, bridge) =
                (shared.screen.clone(), shared.bridge.clone());
            let interface_active = active && shared.settings.is_none();
            bridge.update(cx, |bridge, _| {
                bridge.session.set_interface_active(interface_active);
            });
            screen.update(cx, |screen, cx| {
                screen.active = active;
                cx.notify();
            });
        }
    });
}

extern "C" {
    fn im_native_background_enabled() -> bool;
}

#[no_mangle]
pub extern "C" fn im_ios_session_open() -> bool {
    update(|cx| {
        cx.try_global::<Shared>().is_some_and(|shared| {
            matches!(
                shared.bridge.read(cx).session.state.phase,
                Phase::Open
            )
        })
    })
    .unwrap_or(false)
}

#[no_mangle]
pub extern "C" fn im_ios_unread_count() -> i64 {
    update(|cx| {
        cx.try_global::<Shared>().map_or(0, |shared| {
            i64::try_from(shared.notice.unread_count()).unwrap_or(i64::MAX)
        })
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn im_ios_take_notice() -> bool {
    update(|cx| {
        if cx.try_global::<Shared>().is_none() {
            return false;
        }
        std::mem::take(&mut cx.global_mut::<Shared>().pending_notice)
    })
    .unwrap_or(false)
}

#[no_mangle]
pub extern "C" fn im_ios_network(active: bool) {
    update(|cx| {
        let Some(shared) = cx.try_global::<Shared>() else { return };
        let bridge = shared.bridge.clone();
        bridge.update(cx, |bridge, cx| {
            bridge.session.set_network_active(active);
            cx.notify();
        });
    });
}

#[no_mangle]
pub extern "C" fn im_ios_close_profile() {
    update(|cx| {
        settings::drop_biometrics(cx);
        let Some(shared) = cx.try_global::<Shared>() else { return };
        let bridge = shared.bridge.clone();
        bridge.update(cx, |bridge, cx| {
            bridge.session.lock();
            cx.notify();
        });
    });
}

#[no_mangle]
pub extern "C" fn im_ios_background() -> bool {
    update(|cx| {
        settings::drop_biometrics(cx);
        let Some(shared) = cx.try_global::<Shared>() else {
            return false;
        };
        let (bridge, screen) =
            (shared.bridge.clone(), shared.screen.clone());
        let keep = unsafe { im_native_background_enabled() }
            && matches!(bridge.read(cx).session.state.phase, Phase::Open);
        screen.update(cx, |screen, cx| {
            screen.active = false;
            if !keep {
                if let Some(root) = screen.content.take() {
                    let pending = root.update(cx, |r, _|
                        r.phone_take_pending_url());
                    PENDING_URL.with(|slot| {
                        let mut slot = slot.borrow_mut();
                        if slot.is_none() { *slot = pending; }
                    });
                }
            }
            cx.notify();
        });
        bridge.update(cx, |bridge, cx| {
            bridge.session.set_interface_active(false);
            if keep {
                bridge.session.set_network_active(false);
            } else {
                bridge.session.lock();
                bridge
                    .session
                    .state
                    .set_auto_select(im_app::view::ViewId::MAIN, false);
            }
            cx.notify();
        });
        keep
    })
    .unwrap_or(false)
}

#[no_mangle]
pub extern "C" fn im_ios_metrics(
    top: f32,
    bottom: f32,
    left: f32,
    right: f32,
    keyboard: f32,
    reduce_motion: bool,
) {
    update(|cx| {
        cx.set_reduce_motion(reduce_motion);
        let mobile = Mobile {
            insets: Insets { top, bottom, left, right, keyboard },
        };
        if cx.try_global::<Mobile>() != Some(&mobile) {
            cx.set_global(mobile);
            cx.refresh_windows();
        }
    });
}

#[no_mangle]
pub extern "C" fn im_ios_text_sizes(
    body: f32,
    footnote: f32,
    subheadline: f32,
    headline: f32,
    accessibility: bool,
) {
    let sizes = TextSizes {
        body: px(body),
        footnote: px(footnote),
        subheadline: px(subheadline),
        headline: px(headline),
        accessibility,
    };
    update(|cx| {
        if cx.try_global::<TextSizes>() != Some(&sizes) {
            cx.set_global(sizes);
            gpui_component::Theme::global_mut(cx).font_size = sizes.body;
            cx.refresh_windows();
        }
    });
}

// Native code supplies only a blank layer's cached geometric contour.
#[no_mangle]
pub unsafe extern "C" fn im_ios_mask_profile(
    bands: *const im_gui::phone_mask::Band,
    count: usize,
    width: f32,
    height: f32,
) {
    if count > 65536 || (count > 0 && bands.is_null()) {
        return;
    }
    let bands = if count == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(bands, count) }.to_vec()
    };
    im_gui::phone_mask::set_profile(width, height, bands);
}

// The pinned backend lends its Scene only for this synchronous draw.
#[no_mangle]
pub unsafe extern "C" fn im_ios_mask_scene(
    scene: *const std::ffi::c_void,
) -> *const std::ffi::c_void {
    if scene.is_null() {
        return scene;
    }
    im_gui::phone_mask::render(unsafe { &*scene.cast::<gpui::Scene>() })
        .cast()
}
