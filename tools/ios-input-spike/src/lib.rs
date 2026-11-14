//! Throwaway iOS input probe using the macOS client's textarea.
use gpui::{
    div, px, rgb, App, AppContext, ClipboardItem, Context, Entity,
    InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Subscription, Window,
    WindowOptions,
};
use gpui_component::input::{
    Copy, InputEvent, Paste, SelectAll, Textarea, TextareaState,
};
use gpui_component::{Root, Theme, ThemeMode};

const SAMPLE: &str = concat!(
    "Привет, мир!\n",
    "שלום עולם — English 123\n",
    "👨‍👩‍👧‍👦 👍🏽 🇮🇱 e\u{301}",
);

struct Errors;

impl log::Log for Errors {
    fn enabled(&self, meta: &log::Metadata) -> bool {
        meta.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            eprintln!("{}: {}", record.target(), record.args());
        }
    }

    fn flush(&self) {}
}

struct Probe {
    input: Entity<TextareaState>,
    text: String,
    sent: String,
    changes: usize,
    _subscription: Subscription,
}

impl Probe {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 6)
                .submit_on_enter(false)
                .placeholder("Type here / Пиши здесь / הקלד כאן")
        });
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, input, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.text = input.read(cx).text().to_string();
                    this.changes += 1;
                    cx.notify();
                }
            },
        );
        Self {
            input,
            text: String::new(),
            sent: String::new(),
            changes: 0,
            _subscription: subscription,
        }
    }

    fn load(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
        });
        self.text = text.to_owned();
        cx.notify();
    }

    fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
        gpui_mobile::show_keyboard();
    }
}

fn button(
    id: &'static str,
    label: &'static str,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(0xDCE8F8))
        .text_color(rgb(0x122B49))
        .child(label)
}

impl Render for Probe {
    fn render(
        &mut self,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let count = format!(
            "{} bytes · {} scalars · {} UTF-16 · {} edits",
            self.text.len(),
            self.text.chars().count(),
            self.text.encode_utf16().count(),
            self.changes,
        );
        let same = if self.text == SAMPLE {
            "Exact sample match"
        } else {
            "Sample differs (normal while editing)"
        };
        div()
            .size_full()
            .bg(rgb(0xF4F6FA))
            .text_color(rgb(0x162334))
            .text_size(px(16.))
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .pt(px(64.))
            .child(div().text_size(px(22.)).child("im · iOS input probe"))
            .child("Local scratchpad. No messages are sent or saved.")
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(button("focus", "Keyboard").on_click(
                        cx.listener(|this, _, window, cx| {
                            this.focus(window, cx);
                        }),
                    ))
                    .child(
                        button("hide", "Hide").on_click(|_, _, _| {
                            gpui_mobile::hide_keyboard()
                        }),
                    )
                    .child(button("clear", "Clear").on_click(
                        cx.listener(|this, _, window, cx| {
                            this.load("", window, cx);
                        }),
                    )),
            )
            .child(Textarea::new(&self.input).h(px(150.)))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(button("all", "Select all").on_click(
                        cx.listener(|this, _, window, cx| {
                            this.focus(window, cx);
                            window
                                .dispatch_action(Box::new(SelectAll), cx);
                        }),
                    ))
                    .child(button("copy", "Copy").on_click(cx.listener(
                        |this, _, window, cx| {
                            this.focus(window, cx);
                            window.dispatch_action(Box::new(Copy), cx);
                        },
                    )))
                    .child(button("paste", "Paste").on_click(
                        cx.listener(|this, _, window, cx| {
                            this.focus(window, cx);
                            window.dispatch_action(Box::new(Paste), cx);
                        }),
                    )),
            )
            .child(div().text_size(px(12.)).child(count))
            .child(div().text_size(px(12.)).child(same))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(button("fixture", "Load sample").on_click(
                        cx.listener(|this, _, window, cx| {
                            this.load(SAMPLE, window, cx);
                        }),
                    ))
                    .child(
                        button("fixture-copy", "Copy sample").on_click(
                            |_, _, cx| {
                                cx.write_to_clipboard(
                                    ClipboardItem::new_string(
                                        SAMPLE.to_owned(),
                                    ),
                                );
                            },
                        ),
                    ),
            )
            .child(button("send", "Send locally").on_click(cx.listener(
                |this, _, window, cx| {
                    this.sent = this.input.read(cx).text().to_string();
                    this.load("", window, cx);
                },
            )))
            .child(div().text_size(px(12.)).child("Last local message:"))
            .child(self.sent.clone())
    }
}

#[no_mangle]
pub extern "C" fn im_input_start() {
    let _ = log::set_logger(&Errors);
    log::set_max_level(log::LevelFilter::Warn);
    eprintln!("input probe: starting");
    gpui_mobile::ios::ffi::set_app_callback(Box::new(|cx: &mut App| {
        gpui_component::init(cx);
        Theme::change(ThemeMode::Light, None, cx);
        cx.open_window(WindowOptions::default(), |window, cx| {
            let probe = cx.new(|cx| Probe::new(window, cx));
            cx.new(|cx| Root::new(probe, window, cx))
        })
        .expect("open input probe");
        eprintln!("input probe: window opened");
    }));
    gpui_mobile::ios::ffi::run_app();
}
