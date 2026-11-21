//! Shared native input ownership for the backend and its host test.

use objc2::msg_send;
use objc2::runtime::AnyObject;
use std::cell::Cell;
use std::ffi::c_void;
use std::ptr;

const WINDOW_IVAR: &str = "gpui_window_ptr";

/// Swap the backend's owned input reference on the UIKit main thread.
/// Both objects must have the window-pointer ivar; the slot owns +1.
/// The host must clear composition and resign the old input first.
pub unsafe fn replace(
    slot: &Cell<*mut AnyObject>,
    input: *mut AnyObject,
    window: *mut c_void,
) {
    let old = slot.get();
    if input.is_null() || input == old {
        return;
    }
    unsafe {
        // retain returns an object, even when the value is unused.
        let _: *mut AnyObject = msg_send![input, retain];
        #[allow(deprecated)]
        {
            *(*input).get_mut_ivar::<*mut c_void>(WINDOW_IVAR) = window;
            *(*old).get_mut_ivar::<*mut c_void>(WINDOW_IVAR) =
                ptr::null_mut();
        }
        slot.set(input);
        let _: () = msg_send![old, release];
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use objc2::rc::Retained;
    use objc2::runtime::{ClassBuilder, Sel};
    use objc2::{class, sel};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[link(name = "Foundation", kind = "framework")]
    unsafe extern "C" {}

    static FREED: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn dealloc(this: *mut AnyObject, _: Sel) {
        FREED.fetch_add(1, Ordering::SeqCst);
        unsafe {
            let _: () = msg_send![super(this, class!(NSObject)), dealloc];
        }
    }

    #[test]
    #[allow(deprecated)]
    fn handoff_keeps_new_input_alive_and_detaches_old_input() {
        let mut class =
            ClassBuilder::new(c"ImInputHandoffTest", class!(NSObject))
                .unwrap();
        class.add_ivar::<*mut c_void>(c"gpui_window_ptr");
        unsafe {
            class.add_method(
                sel!(dealloc),
                dealloc as unsafe extern "C" fn(*mut AnyObject, Sel),
            );
        }
        let class = class.register();
        unsafe {
            let old: *mut AnyObject = msg_send![class, new];
            let input: *mut AnyObject = msg_send![class, new];
            let keep_old = Retained::retain(old).unwrap();
            let slot = Cell::new(old);
            let mut marker = 0_u8;
            let window = (&mut marker as *mut u8).cast::<c_void>();
            *(*old).get_mut_ivar::<*mut c_void>(WINDOW_IVAR) = window;

            replace(&slot, input, window);
            assert_eq!(slot.get(), input);
            assert!((*old).get_ivar::<*mut c_void>(WINDOW_IVAR).is_null());
            assert_eq!(
                *(*input).get_ivar::<*mut c_void>(WINDOW_IVAR),
                window
            );
            drop(keep_old);
            assert_eq!(FREED.load(Ordering::SeqCst), 1);

            // Same-object and null requests must not alter ownership.
            replace(&slot, input, window);
            replace(&slot, ptr::null_mut(), window);
            let _: () = msg_send![input, release];
            assert_eq!(FREED.load(Ordering::SeqCst), 1);
            assert_eq!(
                *(*slot.get()).get_ivar::<*mut c_void>(WINDOW_IVAR),
                window
            );
            let _: () = msg_send![slot.get(), release];
            assert_eq!(FREED.load(Ordering::SeqCst), 2);
        }
    }
}
