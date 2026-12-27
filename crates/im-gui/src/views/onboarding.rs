//! The first start and unlock screens. The model is `UnlockFlow`; this
//! file only draws it and sends the clicks to `Root`.
use super::limited::{limited, MAX_FIELD};
use super::root::Root;
use super::theme;
use crate::model::unlock::{strength, Screen, UnlockFlow};
use gpui::{
    div, img, px, AnyElement, App, AppContext, Context, Entity, Hsla,
    InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::InputState;
use gpui_component::switch::Switch;
use gpui_component::{ActiveTheme, Sizable, Size};
use im_app::onboard;
use im_core::client::Snapshot;
use im_core::group::extension::MAX_DEVICE_NAME;
use std::sync::{Arc, LazyLock};
use zeroize::Zeroizing;

const RESTORE_HINT: &str =
    "You need the backup file and the 24 words of its recovery key. A \
     copy of a phone in iCloud holds no tnom profile.";

static APP_ICON: LazyLock<Arc<gpui::Image>> = LazyLock::new(|| {
    Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        include_bytes!("../../assets/app-icon.png").to_vec(),
    ))
});

/// The text fields of the screens. Each holds a secret, so the root
/// clears it after each submit.
pub struct Fields {
    /// The server code or a password: one masked field.
    pub main: Entity<InputState>,
    /// The name of this device: not a secret.
    pub name: Entity<InputState>,
    /// The words of a recovery key: a person checks them by eye.
    pub words: Entity<InputState>,
    pub endpoint: Entity<InputState>,
    pub pin: Entity<InputState>,
    pub enrollment: Entity<InputState>,
    pub advanced: bool,
    pub tor_line: Entity<InputState>,
    pub tor_expanded: bool,
}

impl Fields {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let masked = |window: &mut Window, cx: &mut App| {
            cx.new(|cx| limited(MAX_FIELD, window, cx).masked(true))
        };
        let plain = |window: &mut Window, cx: &mut App, hint: &str| {
            let hint = hint.to_owned();
            cx.new(|cx| limited(MAX_FIELD, window, cx).placeholder(hint))
        };
        Self {
            main: masked(window, cx),
            name: cx.new(|cx| {
                limited(MAX_DEVICE_NAME, window, cx).placeholder("Phone")
            }),
            words: plain(window, cx, "24 words"),
            endpoint: plain(window, cx, "host:port"),
            pin: plain(window, cx, "TLS pin"),
            enrollment: masked(window, cx),
            advanced: false,
            tor_line: super::tor::line_field(window, cx),
            tor_expanded: false,
        }
    }

    /// Copies the field text into zeroized memory; the field keeps it.
    pub fn peek(
        field: &Entity<InputState>,
        cx: &App,
    ) -> Zeroizing<String> {
        let text = field.read(cx).text();
        let mut out = Zeroizing::new(String::with_capacity(text.len()));
        for chunk in text.chunks() {
            out.push_str(chunk);
        }
        out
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

/// A new profile: no chat and no device yet. It can link to the first
/// device of the person.
pub(super) fn is_new_profile(snapshot: &Snapshot) -> bool {
    snapshot.chats.is_empty() && snapshot.devices.is_empty()
}

fn title(screen: Screen) -> &'static str {
    match screen {
        Screen::Welcome => "Welcome to tnom",
        Screen::ServerCode => {
            "Paste the server code, a voucher, or a chat code"
        }
        Screen::LinkCode => "Paste the link code",
        Screen::LinkName => onboard::LINK_NAME,
        Screen::LinkSas => "Compare the code",
        Screen::Restore => "Restore from a backup",
        Screen::NewPassword => "Make a password",
        Screen::Confirm => "Type the password again",
        Screen::TouchIdOffer => {
            if cfg!(target_os = "ios") {
                "Use Face ID or Touch ID to open tnom?"
            } else {
                "Use Touch ID to open tnom?"
            }
        }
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
            "The server code starts with ims1:. Get it from tnomd --setup. \
             A voucher (tnomd --voucher) starts with tnom: and gives a \
             registration. A contact code or a group code starts a profile with that \
             one chat and no access to make new ones."
        }
        Screen::ServerCode => "The profile has no server yet.",
        Screen::LinkCode => {
            "On your other device open Settings and make a link code."
        }
        Screen::LinkSas => onboard::COMPARE,
        Screen::Restore => RESTORE_HINT,
        // the first start says what a backup is for (NO_BACKUP)
        Screen::NewPassword => {
            "The password encrypts the profile. Use 12 bytes or more. \
             Without a backup, a lost device is a lost profile. After \
             your first chat you can make a recovery key."
        }
        Screen::TouchIdOffer => {
            if cfg!(target_os = "ios") {
                "The Keychain keeps the password; biometrics unlock it."
            } else {
                "The Keychain keeps the password; Touch ID opens it."
            }
        }
        Screen::Stopped => "Quit tnom and start it again.",
        _ => "",
    }
}

pub fn render(root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let flow = &root.flow;
    let t = theme::text_tokens(cx);
    let theme = cx.theme();
    let (danger, muted) = (theme.danger, theme.muted_foreground);
    let background = theme.background;
    // the card shrinks with the window: 400 pt at most, with an outer
    // margin, so that a 360 pt window still shows the whole field.
    let mark = img(APP_ICON.clone()).size(px(56.));
    let mut column = div()
        .w_full()
        .max_w(px(400.))
        .flex()
        .flex_col()
        .gap(t.space[2])
        .child(div().flex().justify_center().pb(t.space[1]).child(mark))
        .child(
            div()
                .text_center()
                .text_xl()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title(flow.screen)),
        );
    let text = hint(flow);
    if !text.is_empty() {
        column = column.child(
            div()
                .text_center()
                .text_size(t.text_body)
                .text_color(muted)
                .child(text),
        );
    }
    column = column.child(div().h(t.space[0]));
    match flow.screen {
        Screen::Welcome => {
            column = column
                .child(button("begin", "Start", cx, |root, cx| {
                    root.begin(cx)
                }))
                .child(link_button(cx))
                .child(restore_button(cx));
        }
        Screen::Restore => {
            let file = flow.file.as_ref().and_then(|f| f.file_name());
            let label = file.map_or_else(
                || "Choose the file…".to_owned(),
                |name| im_app::text::clean_text(&name.to_string_lossy()),
            );
            column = column
                .child(
                    super::form_button("restore-file", cx)
                        .w_full()
                        .label(label)
                        .on_click(cx.listener(|root, _, _, cx| {
                            root.choose_backup(cx)
                        })),
                )
                .child(
                    div()
                        .debug_selector(|| "restore-soon".into())
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(im_app::recovery::RETURN_SOON),
                )
                .child(
                    div()
                        .debug_selector(|| "restore-others".into())
                        .text_sm()
                        .child(im_app::recovery::OTHER_DEVICES),
                )
                .child(
                    div()
                        .debug_selector(|| "restore-words".into())
                        .child(super::form_input(&root.fields.words, cx)),
                )
                .child(submit_button(cx))
                .child(
                    super::form_button("restore-back", cx)
                        .ghost()
                        .w_full()
                        .label("Back")
                        .on_click(cx.listener(|root, _, _, cx| {
                            root.flow.cancel_restore();
                            cx.notify();
                        })),
                );
        }
        Screen::LinkCode => {
            column = column
                .child(super::form_input(&root.fields.main, cx))
                .child(
                    super::form_button("paste", cx)
                        .w_full()
                        .label("Paste")
                        .on_click(cx.listener(|root, _, window, cx| {
                            root.paste(window, cx)
                        })),
                )
                .child(submit_button(cx));
        }
        Screen::LinkName => {
            column = column
                .child(super::name_input(
                    &root.fields.name,
                    MAX_DEVICE_NAME,
                    cx,
                ))
                .child(submit_button(cx));
        }
        Screen::LinkSas => {
            let sas = root
                .bridge()
                .read(cx)
                .session
                .state
                .snapshot
                .link_sas
                .clone()
                .unwrap_or_default();
            column = column
                .child(div().text_center().text_2xl().child(sas))
                .child(button("seen", "Continue", cx, |root, cx| {
                    root.link_seen(cx)
                }));
        }
        Screen::ServerCode => {
            column = column.child(code_form(root, cx));
            let state = &root.bridge().read(cx).session.state;
            column =
                column.child(if state.snapshot.chats.is_empty() {
                    restore_button(cx)
                } else {
                    super::form_button("read", cx)
                        .debug_selector(|| "read-restored".into())
                        .ghost()
                        .w_full()
                        .label("Back to the restored chats")
                        .on_click(cx.listener(|root, _, _, cx| {
                            root.read_restored(cx)
                        }))
                });
        }
        Screen::NewPassword | Screen::Confirm | Screen::Password => {
            column =
                column.child(super::form_input(&root.fields.main, cx));
            if flow.screen == Screen::NewPassword {
                let bytes = root.fields.main.read(cx).text().len();
                column = column.child(bar(strength(bytes), muted, cx));
            }
            // a profile that said no, or never saw the offer, can still
            // turn biometrics on: here, at the next password
            if flow.screen == Screen::Password && !flow.settings().touch_id
            {
                let label = if crate::mobile::is_phone(cx) {
                    "Use Face ID or Touch ID next time"
                } else {
                    "Use Touch ID next time"
                };
                column = column.child(
                    div()
                        .debug_selector(|| "enable-biometrics".into())
                        .child(
                            Switch::new("enable-biometrics")
                                .with_size(Size::Large)
                                .label(label)
                                .checked(flow.biometrics_requested())
                                .on_click(cx.listener(
                                    |root, checked, _, cx| {
                                        root.flow
                                            .request_biometrics(*checked);
                                        cx.notify();
                                    },
                                )),
                        ),
                );
            }
            column = column.child(submit_button(cx));
        }
        Screen::TouchIdOffer => {
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(button(
                        "yes",
                        if cfg!(target_os = "ios") {
                            "Use biometrics"
                        } else {
                            "Use Touch ID"
                        },
                        cx,
                        |root, cx| root.accept(true, cx),
                    ))
                    .child(
                        super::form_button("no", cx)
                            .w_full()
                            .label("Not now")
                            .on_click(cx.listener(|root, _, _, cx| {
                                root.accept(false, cx)
                            })),
                    ),
            );
        }
        Screen::Busy => {
            column =
                column.child(button("retry", "Try again", cx, |r, cx| {
                    r.retry(cx)
                }));
        }
        Screen::Working => {
            // the first connection to an onion server waits for Tor
            let state = &root.bridge().read(cx).session.state;
            if let Some(text) = im_app::commands::tor_text(&state.tor) {
                column = column.child(
                    div()
                        .debug_selector(|| "tor-progress".into())
                        .text_center()
                        .text_sm()
                        .text_color(muted)
                        .child(text),
                );
            }
        }
        Screen::Stopped => {}
    }
    if matches!(
        flow.screen,
        Screen::Welcome
            | Screen::ServerCode
            | Screen::LinkCode
            | Screen::Password
            | Screen::Busy
    ) {
        column = column.child(
            super::form_button("startup-tor", cx)
                .ghost()
                .label("Tor settings")
                .on_click(cx.listener(|root, _, _, cx| {
                    root.fields.tor_expanded = !root.fields.tor_expanded;
                    cx.notify();
                })),
        );
        if root.fields.tor_expanded {
            column = column.child(super::tor::section(
                root.bridge(),
                im_app::view::ViewId::MAIN,
                &root.fields.tor_line,
                cx,
            ));
        }
    }
    if let Some(error) = flow.error {
        column = column.child(
            div()
                .text_center()
                .text_size(t.text_body)
                .text_color(danger)
                .child(error),
        );
    }
    let card = div()
        .size_full()
        .p(t.space[4])
        .flex()
        .items_center()
        .justify_center()
        .bg(background)
        .child(column);
    if crate::mobile::is_phone(cx) {
        div()
            .id("onboarding-scroll")
            .size_full()
            .overflow_y_scroll()
            .child(card.h_auto().min_h_full().items_start().p_3())
            .into_any_element()
    } else {
        card.into_any_element()
    }
}

fn code_form(root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let fields = &root.fields;
    let mut form = div().flex().flex_col().gap_2();
    if fields.advanced {
        form = form
            .child(super::form_input(&fields.endpoint, cx))
            .child(super::form_input(&fields.pin, cx))
            .child(div().child("Enrollment:"))
            .child(super::form_input(&fields.enrollment, cx));
    } else {
        form = form.child(super::form_input(&fields.main, cx)).child(
            super::form_button("paste", cx)
                .w_full()
                .label("Paste")
                .on_click(cx.listener(|root, _, window, cx| {
                    root.paste(window, cx)
                })),
        );
    }
    let label = if fields.advanced { "Server code" } else { "Advanced" };
    form.child(submit_button(cx))
        .child(link_button(cx).ghost())
        .child(
            super::form_button("advanced", cx)
                .ghost()
                .w_full()
                .label(label)
                .on_click(
                    cx.listener(|root, _, _, cx| root.toggle_advanced(cx)),
                ),
        )
        .into_any_element()
}

fn link_button(cx: &mut Context<Root>) -> Button {
    super::form_button("link", cx)
        .w_full()
        .label(onboard::LINK_START)
        .on_click(cx.listener(|root, _, _, cx| root.begin_link(cx)))
}

fn restore_button(cx: &mut Context<Root>) -> Button {
    super::form_button("restore", cx)
        .debug_selector(|| "restore".into())
        .ghost()
        .w_full()
        .label("Restore from a backup")
        .on_click(cx.listener(|root, _, _, cx| root.begin_restore(cx)))
}

fn submit_button(cx: &mut Context<Root>) -> Button {
    super::form_button("submit", cx)
        .primary()
        .w_full()
        .label("Continue")
        .on_click(
            cx.listener(|root, _, window, cx| root.submit(window, cx)),
        )
}

fn button(
    id: &'static str,
    label: &'static str,
    cx: &mut Context<Root>,
    f: impl Fn(&mut Root, &mut Context<Root>) + 'static,
) -> Button {
    super::form_button(id, cx)
        .primary()
        .w_full()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_start_says_what_a_backup_is_for() {
        let settings = crate::model::settings::GuiSettings::default();
        let (mut flow, _) = UnlockFlow::new(true, &settings);
        flow.screen = Screen::NewPassword;
        assert!(hint(&flow).contains(im_app::onboard::NO_BACKUP));
    }
}
