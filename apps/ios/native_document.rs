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
            let length: usize = msg_send![current,
                lengthOfBytesUsingEncoding: 4_usize];
            let same = !utf8.is_null()
                && text_edit::native_utf8(utf8.cast(), length) == text;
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
            let native: *mut AnyObject = msg_send![input, text];
            let utf8: *const u8 = msg_send![native, UTF8String];
            if utf8.is_null() {
                return;
            }
            let length: usize = msg_send![native,
                lengthOfBytesUsingEncoding: 4_usize];
            let after = text_edit::native_utf8(utf8, length);
            let selected: super::text_input::ObjcNSRange =
                msg_send![input, selectedRange];
            let selection =
                selected.location..selected.location + selected.length;
            let marked: *mut AnyObject = msg_send![input, markedTextRange];
            let marked = if marked.is_null() {
                None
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
                Some(start as usize..end as usize)
            };
            text_edit::commit(handler, &after, selection, marked);
        }
    }
}

impl text_edit::Document for gpui::PlatformInputHandler {
    fn text(&mut self) -> Option<String> {
        self.text_for_range(0..usize::MAX, &mut None)
    }
    fn selection(&mut self) -> Option<std::ops::Range<usize>> {
        self.selected_text_range(false).map(|s| s.range)
    }
    fn marked(&mut self) -> Option<std::ops::Range<usize>> {
        self.marked_text_range()
    }
    fn replace(&mut self, range: std::ops::Range<usize>, text: &str) {
        self.replace_text_in_range(Some(range), text);
    }
    fn mark(
        &mut self,
        range: std::ops::Range<usize>,
        text: &str,
        selection: std::ops::Range<usize>,
    ) {
        self.replace_and_mark_text_in_range(
            Some(range),
            text,
            Some(selection),
        );
    }
    fn unmark(&mut self) {
        self.unmark_text();
    }
}

mod text_edit;
