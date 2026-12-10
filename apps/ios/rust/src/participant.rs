//! ABI of the token-bound UIKit participant navigation flow.
use super::{with_active_root, with_root};

#[no_mangle]
pub extern "C" fn im_ios_participant_open(source: u64) -> u64 {
    let mut token = 0;
    with_active_root(|root, window, cx| {
        token = root.phone_participant_open(source, window, cx);
        token != 0
    });
    token
}

/// Output is writable for capacity bytes; no data is copied if too small.
#[no_mangle]
pub unsafe extern "C" fn im_ios_participant_snapshot(
    token: u64, output: *mut u8, capacity: usize,
) -> usize {
    let mut length = 0;
    with_active_root(|root, _, cx| {
        let Some(json) = root.phone_participant_snapshot(token, cx)
            else { return false };
        length = json.len();
        if !output.is_null() && capacity >= length {
            unsafe { std::ptr::copy_nonoverlapping(json.as_ptr(), output,
                length); }
        }
        true
    });
    length
}

/// Text is UTF-8 readable for length bytes, or null when length is zero.
#[no_mangle]
pub unsafe extern "C" fn im_ios_participant_action(
    token: u64, code: u32, text: *const u8, length: usize,
) -> bool {
    if length > 65536 || (length != 0 && text.is_null()) { return false; }
    let bytes = if length == 0 { &[][..] } else {
        unsafe { std::slice::from_raw_parts(text, length) }
    };
    let Ok(text) = std::str::from_utf8(bytes) else { return false };
    with_active_root(|root, _, cx| {
        root.phone_participant_action(token, code, text, cx)
    })
}

#[no_mangle]
pub extern "C" fn im_ios_participant_close(token: u64) {
    with_root(true, |root, window, cx| {
        root.phone_participant_close(token, window, cx);
        true
    });
}
