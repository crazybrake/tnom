//! The first start and unlock screens. The model is `UnlockFlow`; this
//! file only draws it and sends the clicks to `Root`.
use super::root::Root;
use crate::model::unlock::{strength, Screen, UnlockFlow};
use gpui::{
    div, px, AnyElement, App, AppContext, Context, Entity, Hsla,
    IntoElement, ParentElement, Styled, Window,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputState};
use gpui_component::ActiveTheme;
use zeroize::Zeroizing;

/// The text fields of the screens. Each holds a secret, so the root
/// clears it after each submit.
pub struct Fields {
    /// The server code or a password: one masked field.
    pub main: Entity<InputState>,
    pub endpoint: Entity<InputState>,
    pub pin: Entity<InputState>,
    pub enrollment: Entity<InputState>,
    pub advanced: bool,
}

impl Fields {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let masked = |window: &mut Window, cx: &mut App| {
            cx.new(|cx| InputState::new(window, cx).masked(true))
        };
        let plain = |window: &mut Window, cx: &mut App, hint: &str| {
            let hint = hint.to_owned();
            cx.new(|cx| InputState::new(window, cx).placeholder(hint))
        };
        Self {
            main: masked(window, cx),
            endpoint: plain(window, cx, "host:port"),
            pin: plain(window, cx, "TLS pin"),
            enrollment: masked(window, cx),
            advanced: false,
        }
    }

    /// Copies the field text into zeroized memory, then clears it.
    pub fn take(
        field: &Entity<InputState>,
        window: &mut Window,
        cx: &mut App,
    ) -> Zeroizing<String> {
        let text = field.read(cx).text();
        let mut out = Zeroizing::new(String::with_capacity(text.len()));
        for chunk in text.chunks() {
            out.push_str(chunk);
        }
        field.update(cx, |state, cx| state.set_value("", window, cx));
        out
    }
}

fn title(screen: Screen) -> &'static str {
    match screen {
        Screen::Welcome => "Welcome to im",
        Screen::ServerCode => "Paste the server code",
        Screen::NewPassword => "Make a password",
        Screen::Confirm => "Type the password again",
        Screen::TouchIdOffer => "Use Touch ID to open im?",
        Screen::Password => "Enter the password",
        Screen::Busy => "The profile is busy",
        Screen::Working => "Opening the profile...",
        Screen::Stopped => "The client stopped",
    }
}

fn hint(flow: &UnlockFlow) -> &'static str {
    match flow.screen {
        Screen::Welcome => {
            "A private messenger. You need a server code from the \
             person who runs your server."
        }
        Screen::ServerCode if flow.is_first() => {
            "The server code starts with ims1:. Get it from imd --setup."
        }
        Screen::ServerCode => "The profile has no server yet.",
        Screen::NewPassword => {
            "The password encrypts the profile. Use 12 bytes or more."
        }
        Screen::TouchIdOffer => {
            "The Keychain keeps the password; Touch ID opens it."
        }
        Screen::Stopped => "Quit im and start it again.",
        _ => "",
    }
}

pub fn render(root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let flow = &root.flow;
    let theme = cx.theme();
    let (danger, muted) = (theme.danger, theme.muted_foreground);
    let mut column = div()
        .flex()
        .flex_col()
        .gap_3()
        .w(px(420.))
        .child(div().text_xl().child(title(flow.screen)))
        .child(div().text_color(muted).child(hint(flow)));
    match flow.screen {
        Screen::Welcome => {
            column =
                column.child(button("begin", "Start", cx, |root, cx| {
                    root.begin(cx)
                }));
        }
        Screen::ServerCode => {
            column = column.child(code_form(root, cx));
        }
        Screen::NewPassword | Screen::Confirm | Screen::Password => {
            column = column.child(Input::new(&root.fields.main));
            if flow.screen == Screen::NewPassword {
                let bytes = root.fields.main.read(cx).text().len();
                column = column.child(bar(strength(bytes), muted, cx));
            }
            column = column.child(submit_button(cx));
        }
        Screen::TouchIdOffer => {
            column = column.child(
                div()
                    .flex()
                    .gap_2()
                    .child(button(
                        "yes",
                        "Use Touch ID",
                        cx,
                        |root, cx| root.accept(true, cx),
                    ))
                    .child(Button::new("no").label("Not now").on_click(
                        cx.listener(|root, _, _, cx| {
                            root.accept(false, cx)
                        }),
                    )),
            );
        }
        Screen::Busy => {
            column =
                column.child(button("retry", "Try again", cx, |r, cx| {
                    r.retry(cx)
                }));
        }
        Screen::Working | Screen::Stopped => {}
    }
    if let Some(error) = flow.error {
        column = column.child(div().text_color(danger).child(error));
    }
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(column)
        .into_any_element()
}

fn code_form(root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let fields = &root.fields;
    let mut form = div().flex().flex_col().gap_2();
    if fields.advanced {
        form = form
            .child(Input::new(&fields.endpoint))
            .child(Input::new(&fields.pin))
            .child(div().child("Enrollment:"))
            .child(Input::new(&fields.enrollment));
    } else {
        form = form.child(Input::new(&fields.main)).child(
            Button::new("paste").label("Paste").on_click(
                cx.listener(|root, _, window, cx| root.paste(window, cx)),
            ),
        );
    }
    let label = if fields.advanced { "Server code" } else { "Advanced" };
    form.child(div().flex().gap_2().child(submit_button(cx)).child(
        Button::new("advanced").ghost().label(label).on_click(
            cx.listener(|root, _, _, cx| root.toggle_advanced(cx)),
        ),
    ))
    .into_any_element()
}

fn submit_button(cx: &mut Context<Root>) -> Button {
    Button::new("submit").primary().label("Continue").on_click(
        cx.listener(|root, _, window, cx| root.submit(window, cx)),
    )
}

fn button(
    id: &'static str,
    label: &'static str,
    cx: &mut Context<Root>,
    f: impl Fn(&mut Root, &mut Context<Root>) + 'static,
) -> Button {
    Button::new(id)
        .primary()
        .label(label)
        .on_click(cx.listener(move |root, _, _, cx| f(root, cx)))
}

// four parts; the filled parts show the strength.
fn bar(level: u8, muted: Hsla, cx: &mut Context<Root>) -> AnyElement {
    let filled = cx.theme().primary;
    let mut row = div().flex().gap_1().h(px(4.));
    for part in 1..=4u8 {
        let color =
            if part <= level { filled } else { muted.opacity(0.3) };
        row = row.child(div().flex_1().h_full().rounded_sm().bg(color));
    }
    row.into_any_element()
}
