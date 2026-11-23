// Included by the iOS window after backend preparation.

#[derive(Clone, Copy)]
struct FloatingCursor {
    touch: super::cg_types::ObjcCGPoint,
    field: Bounds<Pixels>,
    line_height: f64,
}

impl IosWindow {
    fn floating_input(&self) -> Option<(Bounds<Pixels>, f64)> {
        let mut handler = self.input_handler.try_borrow_mut().ok()?;
        let handler = handler.as_mut()?;
        if !handler.query_accepts_focused_text_input()
            || handler.marked_text_range().is_some()
        {
            return None;
        }
        let field = handler.element_bounds()?;
        let caret = handler.ime_candidate_bounds()?;
        // Ignore an empty field. Two units cover a leading surrogate pair.
        if handler.selected_text_range(false)?.range.end == 0
            && handler.bounds_for_range(2..2)?.origin == caret.origin
        {
            return None;
        }
        Some((field, f64::from(caret.size.height).max(1.)))
    }

    #[allow(deprecated)]
    unsafe fn floating_cursor_window(
        input: *mut AnyObject,
    ) -> Option<*const Self> {
        let window: *mut c_void =
            unsafe { *(*input).get_ivar(GPUI_WINDOW_IVAR) };
        (!window.is_null()).then_some(window.cast())
    }

    unsafe extern "C" fn begin_floating_cursor(
        input: *mut AnyObject,
        _: Sel,
        touch: super::cg_types::ObjcCGPoint,
    ) {
        let Some(window) =
            (unsafe { Self::floating_cursor_window(input) })
        else {
            return;
        };
        let window = unsafe { &*window };
        window.floating_cursor.set(window.floating_input().map(
            |(field, line_height)| FloatingCursor {
                touch,
                field,
                line_height,
            },
        ));
    }

    unsafe extern "C" fn update_floating_cursor(
        input: *mut AnyObject,
        _: Sel,
        touch: super::cg_types::ObjcCGPoint,
    ) {
        let Some(window) =
            (unsafe { Self::floating_cursor_window(input) })
        else {
            return;
        };
        let window = unsafe { &*window };
        let Some(mut cursor) = window.floating_cursor.get() else {
            return;
        };
        if !window
            .floating_input()
            .is_some_and(|(field, _)| field == cursor.field)
        {
            window.floating_cursor.set(None);
            return;
        }
        // Use the editor's movement commands for wrapping and scrolling.
        let horizontal_step = (cursor.line_height / 3.).max(4.);
        let dx = (touch.x - cursor.touch.x) / horizontal_step;
        let dy = (touch.y - cursor.touch.y) / cursor.line_height;
        let columns = dx as i32;
        let lines = dy as i32;
        cursor.touch.x += f64::from(columns) * horizontal_step;
        cursor.touch.y += f64::from(lines) * cursor.line_height;
        window.floating_cursor.set(Some(cursor));

        for _ in 0..lines.unsigned_abs() {
            window.handle_key_event(
                if lines < 0 { 0x52 } else { 0x51 },
                0,
                true,
            );
        }
        for _ in 0..columns.unsigned_abs() {
            window.handle_key_event(
                if columns < 0 { 0x50 } else { 0x4F },
                0,
                true,
            );
        }
    }

    unsafe extern "C" fn end_floating_cursor(
        input: *mut AnyObject,
        _: Sel,
    ) {
        if let Some(window) =
            unsafe { Self::floating_cursor_window(input) }
        {
            unsafe { &*window }.floating_cursor.set(None);
        }
    }
}
