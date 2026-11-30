// UIKit keeps context for replacements; GPUI owns the actual document.
#[derive(PartialEq, Eq)]
struct NativeState {
    focus: Option<gpui::FocusId>,
    text_hash: u64,
    selection: std::ops::Range<usize>,
}

impl NativeState {
    fn read(
        handler: &mut gpui::PlatformInputHandler,
    ) -> Option<(Self, String)> {
        if !handler.query_accepts_focused_text_input() {
            return None;
        }
        let selection = handler.selected_text_range(false)?.range;
        let text = handler.text_for_range(0..usize::MAX, &mut None)?;
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(&text, &mut hash);
        Some((
            Self {
                focus: handler.focus_id(),
                text_hash: std::hash::Hasher::finish(&hash),
                selection,
            },
            text,
        ))
    }
}

impl IosWindow {
    #[allow(deprecated)]
    unsafe fn sync_native_document(&self, input: *mut AnyObject) {
        unsafe {
            let Some(mut slot) = self.input_handler.try_borrow_mut().ok()
            else {
                return;
            };
            let Some(handler) = slot.as_mut() else { return };
            let Some((state, text)) = NativeState::read(handler) else {
                return;
            };
            // Preserve provisional UIKit selection until the native commit.
            if self.native_state.borrow().as_ref() == Some(&state) {
                return;
            }
            let marked: *mut AnyObject = msg_send![input, markedTextRange];
            if !marked.is_null() {
                let _: () = msg_send![input, unmarkText];
            }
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
                location: state.selection.start,
                length: state.selection.len(),
            };
            let _: () = msg_send![input, setSelectedRange: range];
            self.native_state.replace(Some(state));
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
            if !handler.query_accepts_focused_text_input() {
                self.native_state.replace(None);
                return;
            }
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
            text_edit::commit(handler, &after, selection.clone(), marked);
            let state = NativeState::read(handler)
                .filter(|(state, text)| {
                    text == &after && state.selection == selection
                })
                .map(|(state, _)| state);
            self.native_state.replace(state);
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
