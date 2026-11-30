// UIKit keeps context for replacements; GPUI owns the actual document.
impl IosWindow {
    #[allow(deprecated)]
    unsafe fn sync_native_document(&self, input: *mut AnyObject) {
        unsafe {
            let marked: *mut AnyObject = msg_send![input, markedTextRange];
            if !marked.is_null() {
                return;
            }
            let Some(mut slot) = self.input_handler.try_borrow_mut().ok()
            else {
                return;
            };
            let Some(handler) = slot.as_mut() else { return };
            let Some(selection) = handler.selected_text_range(false)
            else {
                return;
            };
            let Some(text) =
                handler.text_for_range(0..usize::MAX, &mut None)
            else {
                return;
            };
            let current: *mut AnyObject = msg_send![input, text];
            let utf8: *const i8 = msg_send![current, UTF8String];
            let same = !utf8.is_null()
                && std::ffi::CStr::from_ptr(utf8).to_bytes()
                    == text.as_bytes();
            if !same {
                let value: *mut AnyObject =
                    msg_send![class!(NSString), alloc];
                let value: *mut AnyObject = msg_send![value,
                    initWithBytes: text.as_ptr().cast::<c_void>(),
                    length: text.len(), encoding: 4_usize];
                let _: () = msg_send![input, setText: value];
                let _: () = msg_send![value, release];
            }
            let range = super::text_input::ObjcNSRange {
                location: selection.range.start,
                length: selection.range.len(),
            };
            let _: () = msg_send![input, setSelectedRange: range];
        }
    }

    #[allow(deprecated)]
    unsafe fn commit_native_document(&self, input: *mut AnyObject) {
        unsafe {
            let Some(mut slot) = self.input_handler.try_borrow_mut().ok()
            else {
                return;
            };
            let Some(handler) = slot.as_mut() else { return };
            let Some(before) =
                handler.text_for_range(0..usize::MAX, &mut None)
            else {
                return;
            };
            let native: *mut AnyObject = msg_send![input, text];
            let utf8: *const i8 = msg_send![native, UTF8String];
            if utf8.is_null() {
                return;
            }
            let after = std::ffi::CStr::from_ptr(utf8).to_string_lossy();
            let (range, text) = text_edit::replacement(&before, &after);
            let marked: *mut AnyObject = msg_send![input, markedTextRange];
            if marked.is_null() {
                if !range.is_empty() || !text.is_empty() {
                    handler.replace_text_in_range(Some(range), text);
                }
                handler.unmark_text();
            } else {
                let origin: *mut AnyObject =
                    msg_send![input, beginningOfDocument];
                let start: *mut AnyObject = msg_send![marked, start];
                let end: *mut AnyObject = msg_send![marked, end];
                let start: isize = msg_send![input,
                    offsetFromPosition: origin, toPosition: start];
                let end: isize = msg_send![input,
                    offsetFromPosition: origin, toPosition: end];
                if start < 0 || end < start {
                    return;
                }
                let units: Vec<u16> = after.encode_utf16().collect();
                let Some(marked) = units.get(start as usize..end as usize)
                else {
                    return;
                };
                let marked = String::from_utf16_lossy(marked);
                let selected: super::text_input::ObjcNSRange =
                    msg_send![input, selectedRange];
                let selected_start =
                    selected.location.saturating_sub(start as usize);
                let replacement =
                    handler.marked_text_range().unwrap_or(range);
                handler.replace_and_mark_text_in_range(
                    Some(replacement),
                    &marked,
                    Some(selected_start..selected_start + selected.length),
                );
            }
        }
    }
}

mod text_edit;
