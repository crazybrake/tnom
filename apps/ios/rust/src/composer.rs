//! Main-thread native composer ABI. UIKit owns the editing document.
use super::*;
use im_gui::views::{NativeComposerEvent, NativeComposerSnapshot};

#[repr(C)]
pub struct ComposerTarget {
    token: u64,
    revision: u64,
    sequence: u64,
    focus_request: u64,
    dismiss_request: u64,
    send_request: u64,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    font_size: f32,
    foreground: [f32; 4],
    background: [f32; 4],
    border: [f32; 4],
    accent: [f32; 4],
    length: usize,
    focused: bool,
    keyboard_focus: bool,
    history: bool,
    send_x: f32,
    send_y: f32,
    send_width: f32,
    send_height: f32,
    send_enabled: bool,
}

fn color(c: gpui::Rgba) -> [f32; 4] { [c.r, c.g, c.b, c.a] }

impl From<&NativeComposerSnapshot> for ComposerTarget {
    fn from(s: &NativeComposerSnapshot) -> Self {
        Self {
            token: s.token,
            revision: s.revision,
            sequence: s.sequence,
            focus_request: s.focus_request,
            dismiss_request: s.dismiss_request,
            send_request: s.send_request,
            x: s.bounds.origin.x.into(),
            y: s.bounds.origin.y.into(),
            width: s.bounds.size.width.into(),
            height: s.bounds.size.height.into(),
            font_size: s.font_size,
            foreground: color(s.foreground),
            background: color(s.background),
            border: color(s.border),
            accent: color(s.accent),
            length: s.length,
            focused: s.focused,
            keyboard_focus: s.keyboard_focus,
            history: s.history,
            send_x: s.send_bounds.map_or(0., |b| b.origin.x.into()),
            send_y: s.send_bounds.map_or(0., |b| b.origin.y.into()),
            send_width: s.send_bounds.map_or(0., |b| b.size.width.into()),
            send_height: s.send_bounds
                .map_or(0., |b| b.size.height.into()),
            send_enabled: s.send_enabled,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn im_ios_composer_snapshot(
    target: *mut ComposerTarget, text: *mut u8, capacity: usize,
) -> bool {
    if target.is_null() { return false; }
    with_active_root(|root, window, cx| {
        let Some(snapshot) = root.phone_composer(window, cx, !text.is_null()) else {
            return false;
        };
        unsafe {
            target.write(ComposerTarget::from(&snapshot));
            if !text.is_null() && capacity >= snapshot.text.len() {
                std::ptr::copy_nonoverlapping(snapshot.text.as_ptr(),
                    text, snapshot.text.len());
            }
        }
        true
    })
}

#[no_mangle]
pub unsafe extern "C" fn im_ios_composer_event(
    token: u64, revision: u64, sequence: u64,
    text: *const u8, length: usize, command: u32,
    height: f32, focused: bool,
) -> bool {
    if (length > 0 && text.is_null()) || length > isize::MAX as usize
        || command > 7 { return false; }
    let bytes = if length == 0 { &[] } else {
        unsafe { std::slice::from_raw_parts(text, length) }
    };
    let Ok(text) = std::str::from_utf8(bytes) else { return false; };
    let event = NativeComposerEvent {
        token, revision, sequence, text, command, height, focused,
    };
    with_active_root(|root, window, cx|
        root.phone_composer_event(event, window, cx))
}
