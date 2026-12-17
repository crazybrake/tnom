use im_gui::platform::{KeychainError, Platform};
use std::ffi::CString;
use std::path::Path;
use zeroize::Zeroizing;

extern "C" {
    fn im_native_read_password(
        account: *const std::ffi::c_char,
        output: *mut u8,
        capacity: usize,
        length: *mut usize,
    ) -> i32;
    fn im_native_save_password(
        account: *const std::ffi::c_char,
        data: *const u8,
        length: usize,
    ) -> i32;
    fn im_native_delete_password(account: *const std::ffi::c_char);
    fn im_native_menu_feedback();
    fn im_native_member_menu(token: u64);
    fn im_native_header_menu(token: u64);
}

pub struct IosPlatform;

pub fn member_menu(token: u64) {
    // UIKit schedules presentation after the current Rust update.
    unsafe { im_native_member_menu(token) }
}

pub fn header_menu(token: u64) {
    // UIKit schedules presentation after the current Rust update.
    unsafe { im_native_header_menu(token) }
}

pub fn menu_feedback() {
    // Native code checks the active view on the UIKit main thread.
    unsafe { im_native_menu_feedback() }
}

fn account(profile: &Path) -> Result<CString, KeychainError> {
    // The single sandbox profile keeps its name across app updates.
    let name = profile.file_name().ok_or(KeychainError::Failed)?;
    CString::new(name.to_string_lossy().as_bytes())
        .map_err(|_| KeychainError::Failed)
}

fn result(code: i32) -> Result<(), KeychainError> {
    match code {
        0 => Ok(()),
        1 => Err(KeychainError::NotFound),
        2 => Err(KeychainError::Cancelled),
        3 => Err(KeychainError::Invalidated),
        _ => Err(KeychainError::Failed),
    }
}

impl Platform for IosPlatform {
    fn read_password(
        &self,
        profile: &Path,
    ) -> Result<Zeroizing<String>, KeychainError> {
        let account = account(profile)?;
        let mut bytes = Zeroizing::new(vec![0u8; 1024]);
        let mut length = 0;
        // Native code copies at most capacity bytes before returning.
        let code = unsafe {
            im_native_read_password(
                account.as_ptr(),
                bytes.as_mut_ptr(),
                bytes.len(),
                &mut length,
            )
        };
        result(code)?;
        let bytes = bytes.get(..length).ok_or(KeychainError::Failed)?;
        let text = std::str::from_utf8(bytes)
            .map_err(|_| KeychainError::Failed)?;
        Ok(Zeroizing::new(text.to_owned()))
    }

    fn save_password(
        &self,
        profile: &Path,
        password: &str,
    ) -> Result<(), KeychainError> {
        let account = account(profile)?;
        // Both buffers remain valid until the synchronous call returns.
        result(unsafe {
            im_native_save_password(
                account.as_ptr(),
                password.as_ptr(),
                password.len(),
            )
        })
    }

    fn delete_password(&self, profile: &Path) {
        if let Ok(account) = account(profile) {
            // The native function does not retain the pointer.
            unsafe { im_native_delete_password(account.as_ptr()) }
        }
    }
}
