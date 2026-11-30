//! A local-only input fixture using the messenger's prepared backend.
use gpui::{
    div, px, rgb, App, AppContext, Context, Entity, IntoElement,
    ParentElement, Render, Styled, Subscription, Window, WindowOptions,
};
use gpui_component::input::{InputEvent, Textarea, TextareaState};
use std::sync::Mutex;

static OBSERVED: Mutex<String> = Mutex::new(String::new());

struct Fixture {
    input: Entity<TextareaState>,
    _subscription: Subscription,
}

impl Fixture {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx).submit_on_enter(false)
        });
        let subscription = cx.subscribe_in(
            &input,
            window,
            |_, input, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    *OBSERVED.lock().unwrap() =
                        input.read(cx).text().to_string();
                }
            },
        );
        input.update(cx, |input, cx| input.focus(window, cx));
        Self { input, _subscription: subscription }
    }
}

impl Render for Fixture {
    fn render(
        &mut self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(0xf4f6fa))
            .text_color(rgb(0x162334))
            .text_size(px(16.))
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .pt(px(96.))
            .child("GPUI keyboard regression fixture")
            .child("No profile, server, or saved messages.")
            .child(Textarea::new(&self.input).h(px(160.)))
    }
}

#[no_mangle]
pub extern "C" fn im_keyboard_fixture_start() {
    gpui_mobile::ios::ffi::set_app_callback(Box::new(|cx: &mut App| {
        gpui_component::init(cx);
        cx.open_window(WindowOptions::default(), |window, cx| {
            let fixture = cx.new(|cx| Fixture::new(window, cx));
            cx.new(|cx| gpui_component::Root::new(fixture, window, cx))
        })
        .expect("open keyboard fixture");
    }));
    gpui_mobile::ios::ffi::run_app();
}

/// # Safety
/// output must hold capacity writable bytes when capacity is nonzero.
#[no_mangle]
pub unsafe extern "C" fn im_keyboard_fixture_text(
    output: *mut u8,
    capacity: usize,
) {
    if output.is_null() || capacity == 0 {
        return;
    }
    let text = OBSERVED.lock().unwrap();
    let size = text.len().min(capacity - 1);
    std::ptr::copy_nonoverlapping(text.as_ptr(), output, size);
    *output.add(size) = 0;
}
