#!/usr/bin/env python3
"""Pin a temporary mobile backend and align it with im-gui's GPUI."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parent
REV = "7548ebc4b24f00494af9976af8852c7163ded9ce"
URL = "https://github.com/longbridge/gpui-mobile.git"
source = ROOT / "backend"
if not source.exists():
    subprocess.run(["git", "clone", URL, str(source)], check=True)
subprocess.run(["git", "checkout", "--detach", REV], cwd=source,
               check=True)
manifest = source / "Cargo.toml"
text = manifest.read_text()
# Align the pinned backend with the shared GPUI version.
text = text.replace('version = "=0.3.10"', 'version = "=0.3.11"')
# The client does not enable offscreen rendering or the vendor patch.
text = text.replace('"gpui_wgpu/offscreen", ', '')
manifest.write_text(text)
window = source / "src/ios/window.rs"
text = window.read_text()
old = 'WgpuContext::new(metal_instance, &surface, None)'
new = 'WgpuContext::new(metal_instance, &surface, &config, None)'
text = text.replace(old, new)
# GPUI 0.3.11 inputs request the keyboard through PlatformWindow.
marker = "impl PlatformWindow for IosWindow {"
hooks = """
    fn show_soft_keyboard(&self) {
        self.show_keyboard_with_type(crate::KeyboardType::Default);
    }

    fn hide_soft_keyboard(&self) {
        self.hide_keyboard();
    }
"""
if "fn show_soft_keyboard(" not in text:
    if text.count(marker) != 1:
        raise RuntimeError("pinned iOS window implementation changed")
    text = text.replace(marker, marker + hooks)
# A fresh UIKit input must replace the pointer used for focus and IME.
if "text_input_view: Cell<*mut AnyObject>" not in text:
    old = "    text_input_view: *mut AnyObject,"
    init = "                text_input_view,"
    field = "self.text_input_view"
    if (text.count(old) != 1 or text.count(init) != 1
            or text.count(field) != 9):
        raise RuntimeError("pinned text input ownership changed")
    text = text.replace(old, "    text_input_view: Cell<*mut AnyObject>,")
    text = text.replace(init,
        "                text_input_view: Cell::new(text_input_view),")
    text = text.replace(field, field + ".get()")
input_hooks = """
    /// Borrow the UIKit input. The host uses this on the main thread.
    pub fn text_input_view_ptr(&self) -> *mut AnyObject {
        self.text_input_view.get()
    }

    /// The host supplies a fresh instance of our text-input subclass.
    /// It clears composition and resigns the old input before this call.
    pub unsafe fn set_text_input_view(&self, input: *mut AnyObject) {
        self.floating_cursor.set(None);
        self.native_state.replace(None);
        unsafe {
            super::input_handoff::replace(
                &self.text_input_view,
                input,
                self as *const Self as *mut c_void,
            );
        }
    }
"""
marker = "    /// Get the raw pointer to the UIViewController."
if text.count(marker) != 1:
    raise RuntimeError("pinned iOS input method anchor changed")
if "pub fn text_input_view_ptr(" in text:
    start = text.index("    /// Borrow the UIKit input.")
    end = text.index(marker, start)
    text = text[:start] + input_hooks.lstrip("\n") + "\n" + text[end:]
else:
    text = text.replace(marker, input_hooks + "\n" + marker)
# A tap uses the rendered caret in GPUI, apart from the UIKit scratch view.
if "fn edit_caret_rect(" not in text:
    marker = "    fn selection_at_document_start(&self) -> Option<bool> {"
    if text.count(marker) != 1:
        raise RuntimeError("pinned iOS caret query anchor changed")
    caret = """    pub fn edit_caret_rect(&self) -> Option<ObjcCGRect> {
        let mut handler = self.input_handler.try_borrow_mut().ok()?;
        let handler = handler.as_mut()?;
        if !handler.query_accepts_focused_text_input() {
            return None;
        }
        let selection = handler.selected_text_range(false)?.range;
        if !selection.is_empty() || handler.marked_text_range().is_some() {
            return None;
        }
        let caret = handler.bounds_for_range(selection)?;
        let field = handler.element_bounds()?;
        if caret.left() < field.left() || caret.left() > field.right()
            || caret.top() >= field.bottom() || caret.bottom() <= field.top()
        {
            return None;
        }
        Some(ObjcCGRect::new(
            f64::from(caret.left()),
            f64::from(caret.top()),
            2.0,
            f64::from(caret.size.height),
        ))
    }

"""
    doc = "    /// Whether the focused GPUI document has nothing"
    if text.count(doc) != 1:
        raise RuntimeError("pinned iOS caret documentation anchor changed")
    text = text.replace(doc, caret + doc)
if "fn focused_input_rect(" not in text:
    marker = "    pub fn edit_caret_rect("
    if text.count(marker) != 1:
        raise RuntimeError("pinned iOS input geometry anchor changed")
    geometry = """    pub fn focused_input_rect(&self) -> Option<ObjcCGRect> {
        let mut handler = self.input_handler.try_borrow_mut().ok()?;
        let handler = handler.as_mut()?;
        if !handler.query_accepts_focused_text_input() {
            return None;
        }
        let field = handler.element_bounds()?;
        Some(ObjcCGRect::new(
            f64::from(field.left()),
            f64::from(field.top()),
            f64::from(field.size.width),
            f64::from(field.size.height),
        ))
    }

"""
    text = text.replace(marker, geometry + marker)
# UIKit delivers software Return through UITextView.insertText(_:).
return_handler = """            // Route an unmarked Return as a GPUI key, not as pasted text.
            let len: usize = msg_send![text, length];
            if len == 1 {
                let unit: u16 = msg_send![text, characterAtIndex: 0_usize];
                let marked: *mut AnyObject = msg_send![this, markedTextRange];
                let window: *mut c_void = *(*this).get_ivar(GPUI_WINDOW_IVAR);
                if matches!(unit, 10 | 13) && marked.is_null()
                    && (*this).get_ivar::<usize>("gpui_edit_depth") == &0
                    && !window.is_null()
                {
                    (&*window.cast::<IosWindow>()).handle_key_event(0x28, 0, true);
                    return;
                }
            }
"""
marker = ('        unsafe extern "C" fn insert_text(this: *mut AnyObject, '
          '_sel: Sel, text: *mut AnyObject) {\n')
if return_handler not in text:
    if text.count(marker) != 1:
        raise RuntimeError("pinned iOS Return input anchor changed")
    text = text.replace(marker, marker + return_handler)
allow_deprecated = "        #[allow(deprecated)]\n"
if allow_deprecated + marker not in text:
    if text.count(marker) != 1:
        raise RuntimeError("pinned iOS Return input anchor changed")
    text = text.replace(marker, allow_deprecated + marker)
# UIKit floats its cursor over our scratch view. Route the gesture to GPUI.
if 'include!("floating_cursor.rs");' not in text:
    for anchor, extra in [
        ("    input_handler: RefCell<Option<PlatformInputHandler>>,",
         "\n    floating_cursor: Cell<Option<FloatingCursor>>,"),
        ("                input_handler: RefCell::new(None),",
         "\n                floating_cursor: Cell::new(None),"),
        ("    pub fn hide_keyboard(&self) {",
         "\n        self.floating_cursor.set(None);"),
    ]:
        if text.count(anchor) != 1:
            raise RuntimeError("pinned iOS floating cursor anchor changed")
        text = text.replace(anchor, anchor + extra)
    marker = "        unsafe {\n            decl.add_method(\n                sel!(hasText),"
    if text.count(marker) != 1:
        raise RuntimeError("pinned UITextView registration anchor changed")
    callbacks = """        unsafe {
            decl.add_method(
                sel!(beginFloatingCursorAtPoint:),
                IosWindow::begin_floating_cursor as unsafe extern "C" fn(
                    *mut AnyObject, Sel, super::cg_types::ObjcCGPoint,
                ),
            );
            decl.add_method(
                sel!(updateFloatingCursorAtPoint:),
                IosWindow::update_floating_cursor as unsafe extern "C" fn(
                    *mut AnyObject, Sel, super::cg_types::ObjcCGPoint,
                ),
            );
            decl.add_method(
                sel!(endFloatingCursor),
                IosWindow::end_floating_cursor as unsafe extern "C" fn(
                    *mut AnyObject, Sel,
                ),
            );
        }

"""
    text = text.replace(marker, callbacks + marker)
    text += '\ninclude!("floating_cursor.rs");\n'
# Keep a native shadow document for UIKit text replacement and smart dashes.
start = text.index('        #[allow(deprecated)]\n        unsafe fn begin_edit(')
end = text.index('        unsafe extern "C" fn has_text(', start)
text = text[:start] + r"""        #[allow(deprecated)]
        unsafe fn begin_edit(this: *mut AnyObject) {
            let depth = *(*this).get_ivar::<usize>("gpui_edit_depth");
            *(*this).get_mut_ivar::<usize>("gpui_edit_depth") += 1;
            if depth == 0 {
                let window: *mut c_void = *(*this).get_ivar(GPUI_WINDOW_IVAR);
                if !window.is_null() {
                    (&*window.cast::<IosWindow>()).sync_native_document(this);
                }
            }
        }

        #[allow(deprecated)]
        unsafe fn end_edit(this: *mut AnyObject) {
            let depth = *(*this).get_ivar::<usize>("gpui_edit_depth");
            if depth == 1 {
                let window: *mut c_void = *(*this).get_ivar(GPUI_WINDOW_IVAR);
                if !window.is_null() {
                    (&*window.cast::<IosWindow>()).commit_native_document(this);
                }
            }
            *(*this).get_mut_ivar::<usize>("gpui_edit_depth") -= 1;
        }

""" + text[end:]
# Refresh context after GPUI focus, cursor movement, or hardware editing.
marker = '        unsafe extern "C" fn has_text('
callback = r"""        #[allow(deprecated)]
        unsafe extern "C" fn sync_document(this: *mut AnyObject, _: Sel) {
            let focused: Bool = msg_send![this, isFirstResponder];
            if focused.as_bool()
                && *(*this).get_ivar::<usize>("gpui_edit_depth") == 0
            {
                begin_edit(this);
                *(*this).get_mut_ivar::<usize>("gpui_edit_depth") -= 1;
            }
        }

"""
if 'fn sync_document(' not in text:
    text = text.replace(marker, callback + marker)
marker = '        unsafe {\n            decl.add_method(\n                sel!(hasText),'
registration = r"""        unsafe {
            decl.add_method(
                sel!(gpuiSyncDocument),
                sync_document as unsafe extern "C" fn(*mut AnyObject, Sel),
            );
        }

"""
if 'sel!(gpuiSyncDocument),' not in text:
    if text.count(marker) != 1:
        raise RuntimeError('native document callback anchor changed')
    text = text.replace(marker, registration + marker)
marker = '        *self.input_handler.borrow_mut() = Some(input_handler);'
refresh = r"""
        unsafe {
            let input = self.text_input_view.get();
            let _: () = msg_send![class!(NSObject),
                cancelPreviousPerformRequestsWithTarget: input,
                selector: sel!(gpuiSyncDocument),
                object: ptr::null::<AnyObject>()];
            let _: () = msg_send![input,
                performSelector: sel!(gpuiSyncDocument),
                withObject: ptr::null::<AnyObject>(), afterDelay: 0.0_f64];
        }
"""
if 'selector: sel!(gpuiSyncDocument)' not in text:
    if text.count(marker) != 1:
        raise RuntimeError('native document focus anchor changed')
    text = text.replace(marker, marker + refresh)
# Keep only a fingerprint and selection, never another retained text copy.
if 'native_state: RefCell<Option<NativeState>>,' not in text:
    field = '    floating_cursor: Cell<Option<FloatingCursor>>,'
    init = '                floating_cursor: Cell::new(None),'
    if text.count(field) != 1 or text.count(init) != 1:
        raise RuntimeError('native state ownership anchor changed')
    text = text.replace(field, field
        + '\n    native_state: RefCell<Option<NativeState>>,')
    text = text.replace(init, init
        + '\n                native_state: RefCell::new(None),')
start = text.index('        #[allow(deprecated)]\n'
                   '        unsafe extern "C" fn reset_composition(')
end = text.index('        unsafe extern "C" fn replace_range(', start)
text = text[:start] + r"""        #[allow(deprecated)]
        unsafe extern "C" fn reset_composition(this: *mut AnyObject, _sel: Sel) {
            // Focus can already name another field. Discard without projection.
            *(*this).get_mut_ivar::<usize>("gpui_edit_depth") += 1;
            let _: () = msg_send![super(this, class!(UITextView)), unmarkText];
            let empty: *mut AnyObject = msg_send![class!(NSString), new];
            let _: () = msg_send![this, setText: empty];
            let _: () = msg_send![empty, release];
            *(*this).get_mut_ivar::<Bool>("gpui_marked_text") = Bool::NO;
            *(*this).get_mut_ivar::<usize>("gpui_edit_depth") -= 1;
            let window: *mut c_void = *(*this).get_ivar(GPUI_WINDOW_IVAR);
            if !window.is_null() {
                (&*window.cast::<IosWindow>()).native_state.replace(None);
            }
        }

""" + text[end:]
if 'include!("native_document.rs");' not in text:
    text += '\ninclude!("native_document.rs");\n'
for name in ['native_document.rs', 'text_edit.rs']:
    (source / 'src/ios' / name).write_bytes((ROOT / name).read_bytes())
# Keep scene filtering optional so the backend can still link standalone.
if "gpui_ios_set_scene_filter" not in text:
    marker = "impl PlatformWindow for IosWindow {"
    hook = """type SceneFilter = unsafe extern "C" fn(*const std::ffi::c_void)
    -> *const std::ffi::c_void;
std::thread_local! {
    static SCENE_FILTER: std::cell::Cell<Option<SceneFilter>> =
        const { std::cell::Cell::new(None) };
}
#[no_mangle]
pub extern "C" fn gpui_ios_set_scene_filter(filter: Option<SceneFilter>) {
    SCENE_FILTER.with(|slot| slot.set(filter));
}

"""
    if text.count(marker) != 1:
        raise RuntimeError("pinned iOS scene-filter anchor changed")
    text = text.replace(marker, hook + marker)
if "let original = scene as *const Scene;" not in text:
    old = "            renderer.draw(scene);"
    new = """            SCENE_FILTER.with(|slot| {
                let original = scene as *const Scene;
                let filtered = slot.get().map_or(original, |filter| {
                    unsafe { filter(original.cast()).cast::<Scene>() }
                });
                // The application owns the scene until the next draw.
                renderer.draw(unsafe { &*filtered });
            });"""
    if text.count(old) != 1:
        raise RuntimeError("pinned iOS scene submission changed")
    text = text.replace(old, new)
window.write_text(text)
(source / "src/ios/floating_cursor.rs").write_bytes(
    (ROOT / "floating_cursor.rs").read_bytes())
# The host test compiles this exact ownership implementation too.
(source / "src/ios/input_handoff.rs").write_bytes(
    (ROOT / "input_handoff.rs").read_bytes())
module = source / "src/ios/mod.rs"
text = module.read_text()
if "mod input_handoff;" not in text:
    if text.count("mod text_input;") != 1:
        raise RuntimeError("pinned iOS module anchor changed")
    module.write_text(text.replace("mod text_input;",
                                  "mod input_handoff;\nmod text_input;"))
ffi = source / "src/ios/ffi.rs"
text = ffi.read_text()
input_ffi = """

/// Borrow the input from a live window on the UIKit main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gpui_ios_text_input_view(
    window: *mut c_void,
) -> *mut c_void {
    if window.is_null() {
        return std::ptr::null_mut();
    }
    unsafe {
        (&*(window as *const super::window::IosWindow))
            .text_input_view_ptr().cast()
    }
}

/// Retain a fresh text-input subclass instance for a live window.
/// The host owns its UIKit hierarchy and calls on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gpui_ios_set_text_input_view(
    window: *mut c_void,
    input: *mut c_void,
) {
    if !window.is_null() {
        unsafe {
            (&*(window as *const super::window::IosWindow))
                .set_text_input_view(input.cast());
        }
    }
}
"""
if "fn gpui_ios_text_input_view(" not in text:
    text += input_ffi
if "fn gpui_ios_caret_rect(" not in text:
    text += """

/// The host supplies writable storage for the caret rectangle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gpui_ios_caret_rect(
    window: *mut c_void,
    rect: *mut super::cg_types::ObjcCGRect,
) -> bool {
    if window.is_null() || rect.is_null() {
        return false;
    }
    let window = unsafe { &*(window as *const super::window::IosWindow) };
    let Some(caret) = window.edit_caret_rect() else {
        return false;
    };
    unsafe { rect.write(caret) };
    true
}
"""
if "fn gpui_ios_focused_input_rect(" not in text:
    text += """

/// The host supplies writable storage for the focused field rectangle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gpui_ios_focused_input_rect(
    window: *mut c_void,
    rect: *mut super::cg_types::ObjcCGRect,
) -> bool {
    if window.is_null() || rect.is_null() {
        return false;
    }
    let window = unsafe { &*(window as *const super::window::IosWindow) };
    let Some(field) = window.focused_input_rect() else {
        return false;
    };
    unsafe { rect.write(field) };
    true
}
"""
ffi.write_text(text)
platform = source / "src/ios/platform.rs"
text = platform.read_text()
old = ("                let ns_string: *mut AnyObject =\n"
       "                    msg_send![class!(NSString), "
       "stringWithUTF8String: text.as_ptr()];\n"
       "                let _: () = msg_send![pasteboard, "
       "setString: ns_string];")
new = """                let string: *mut AnyObject =
                    msg_send![class!(NSString), alloc];
                let string: *mut AnyObject = msg_send![string,
                    initWithBytes:
                        text.as_ptr().cast::<std::ffi::c_void>(),
                    length: text.len(), encoding: 4_usize
                ];
                let _: () = msg_send![pasteboard, setString: string];
                let _: () = msg_send![string, release];"""
if old not in text and new not in text:
    raise RuntimeError("pinned clipboard implementation changed")
platform.write_text(text.replace(old, new))
print(f"mobile source: {REV}; GPUI compatibility override: 0.3.11")
