//! The chat header: back, avatar, title, subtitle, search, and `⋯`.
use super::shell::Shell;
use super::theme::{self, Icon, PHONE_CONTROL_SIZE};
use super::windows::TRAFFIC_LIGHTS;
use crate::model::chat_menu::phone_chat_actions;
use crate::model::header::{header_lines, phone_connection, Subtitle};
use crate::model::layout::Layout;
use gpui::{
    canvas, div, prelude::FluentBuilder, px, Context, Div,
    InteractiveElement, MouseButton, MouseDownEvent, ParentElement,
    Stateful, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::spinner::Spinner;
use gpui_component::{
    ActiveTheme, FocusableExt, Selectable, Sizable, Size,
};
use im_app::state::Unread;

pub(super) fn back_button(id: &'static str, cx: &gpui::App) -> Button {
    Button::new(id).ghost().icon(theme::icon(Icon::Back)).when(
        crate::mobile::is_phone(cx),
        |button| {
            button
                .with_size(Size::Large)
                .min_w(PHONE_CONTROL_SIZE)
                .h(PHONE_CONTROL_SIZE)
        },
    )
}

impl Shell {
    fn back_count(&self, cx: &gpui::App) -> Option<String> {
        let state = &self.bridge().read(cx).session.state;
        match state.other_unread_of(self.view) {
            Unread::None => None,
            Unread::One { count, .. } => Some(count.max(1).to_string()),
            Unread::Many { count } => Some(count.to_string()),
        }
    }

    pub(super) fn header(
        &self,
        shown: &Layout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = theme::text_tokens(cx);
        let state = &self.bridge().read(cx).session.state;
        let theme = cx.theme();
        let ring = theme.ring;
        let keyboard_focus = crate::mobile::focus_visible(window, cx);
        let mut bar = div()
            .id("header")
            .debug_selector(|| "chat-header-bar".into())
            .track_focus(&self.header_focus)
            .key_context("ChatHeader")
            .h(t.header_height)
            .flex_none()
            .px(t.space[2])
            .when(self.secondary, |bar| bar.pl(px(TRAFFIC_LIGHTS)))
            .flex()
            .items_center()
            .gap(t.space[2])
            .border_b_1()
            .border_color(theme.border)
            .focus_visible(move |style| {
                style.border_2().border_color(ring)
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    this.press_bar(event.position)
                }),
            )
            .on_mouse_move(cx.listener(|this, event, window, _| {
                this.move_bar(event, window)
            }));
        if shown.back {
            let mut back = back_button("back", cx)
                .focus_ring(keyboard_focus)
                .tooltip("Chats")
                .on_click(cx.listener(|this, _, window, cx| {
                    if !this.take_drag() {
                        this.close_chat(window, cx);
                    }
                }));
            if let Some(count) = self.back_count(cx) {
                back = back.label(count);
            }
            bar = bar.child(back);
        }
        let Some(chat) = state.active_chat_of(self.view) else {
            return bar;
        };
        let (title, subtitle) =
            header_lines(chat, state.chat_online(chat));
        let title = if crate::mobile::is_phone(cx) {
            crate::model::chats::phone_chat_name(chat)
        } else {
            title
        };
        let has_menu = !crate::mobile::is_phone(cx)
            || !phone_chat_actions(chat, &state.snapshot.gateways)
                .is_empty();
        let muted = theme::muted_text(cx);
        let warn = theme.warning;
        let mut text = div().flex_1().min_w_0().flex().flex_col().child(
            div()
                .truncate()
                .text_size(t.text_title)
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .debug_selector(|| "chat-header-title".into())
                .child(title.clone()),
        );
        let progress = crate::mobile::is_phone(cx)
            .then(|| phone_connection(state, Some(chat)))
            .flatten();
        if crate::mobile::is_phone(cx)
            && (progress.is_some() || !subtitle.phone_text().is_empty())
        {
            let color = if progress.as_ref().is_some_and(|p| p.warns())
                || (progress.is_none() && subtitle.warns())
            {
                warn
            } else {
                muted
            };
            text = text.child(
                div()
                    .id("chat-connection-status")
                    .min_w_0()
                    .h(t.text_small * 1.35)
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(t.text_small)
                    .line_height(t.text_small * 1.35)
                    .text_color(color)
                    .when_some(progress.as_ref(), |line, progress| {
                        line.debug_selector(|| {
                            "chat-connection-progress".into()
                        })
                        .child(
                            div().size(px(14.)).flex_none().when(
                                progress.connecting()
                                    && !cx.reduce_motion(),
                                |slot| {
                                    slot.child(
                                        div()
                                            .debug_selector(|| {
                                                "chat-connection-spinner"
                                                    .into()
                                            })
                                            .child(
                                                Spinner::new()
                                                    .with_size(Size::Small)
                                                    .color(color),
                                            ),
                                    )
                                },
                            ),
                        )
                    })
                    .child(div().min_w_0().truncate().child(
                        progress.as_ref().map_or_else(
                            || subtitle.phone_text(),
                            |hint| hint.short_text(),
                        ),
                    ))
                    .when(progress.is_some(), |line| {
                        line.track_focus(&self.status_focus)
                            .border_1()
                            .border_color(gpui::transparent_black())
                            .when(keyboard_focus, |line| {
                                line.focus_visible(move |style| {
                                    style.border_color(ring)
                                })
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                if !this.take_drag() {
                                    this.show_status(cx);
                                }
                            }))
                    }),
            );
        } else if !crate::mobile::is_phone(cx)
            && subtitle != Subtitle::None
        {
            let color = if subtitle.warns() { warn } else { muted };
            text = text.child(
                div()
                    .truncate()
                    .text_size(t.text_small)
                    .text_color(color)
                    .child(subtitle.text()),
            );
        }
        let who = div()
            .id("who")
            .debug_selector(|| "chat-info-header".into())
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(t.space[2])
            .cursor_pointer()
            .child(theme::chat_avatar(
                &title,
                &chat.id,
                t.avatar_header,
                &state.appearance,
                cx,
            ))
            .child(text)
            .on_click(cx.listener(|this, _, window, cx| {
                if !this.take_drag() {
                    window.dismiss_virtual_keyboard();
                    this.show_info(window, cx)
                }
            }));
        let phone = crate::mobile::is_phone(cx);
        let more_focused = !phone && self.header_focus.is_focused(window);
        let mut more = Button::new("more")
            .focus_ring(keyboard_focus)
            .debug_selector(|| "chat-more".into())
            .ghost()
            .icon(theme::icon(Icon::Ellipsis))
            .tooltip(if phone { "Chat actions" } else { "Chat menu" })
            .when(phone, |button| {
                button
                    .size(PHONE_CONTROL_SIZE)
                    .rounded_full()
                    .primary()
                    .accessibility_label("Chat actions")
            })
            .on_click(cx.listener(|this, _, window, cx| {
                if !this.take_drag() {
                    this.more(window, cx)
                }
            }));
        if more_focused {
            more = more.selected(true);
        }
        let bar = bar
            .child(who)
            .child(
                Button::new("find")
                    .focus_ring(keyboard_focus)
                    .debug_selector(|| "find-in-chat".into())
                    .ghost()
                    .icon(theme::icon(Icon::Search))
                    .tooltip(if crate::mobile::is_phone(cx) {
                        "Search in chat"
                    } else {
                        "Search (Cmd-F)"
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        if !this.take_drag() {
                            this.find(window, cx)
                        }
                    })),
            )
            .when(has_menu, |bar| {
                bar.child(div().relative().child(more).child({
                    let place = self.header_menu_bounds.clone();
                    canvas(
                        move |bounds, _, _| place.set(Some(bounds)),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0()
                }))
            });
        if crate::mobile::is_phone(cx) {
            div()
                .id("chat-sync-header")
                .flex_none()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("phone-service-header")
                        .debug_selector(|| "chat-header".into())
                        .child(bar),
                )
                .child(super::sync_status::strip(
                    self.bridge(),
                    self.view,
                    cx,
                ))
        } else {
            bar
        }
    }
}
