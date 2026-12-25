//! The search bar above the feed. Enter searches, Up and Down go to
//! the older and newer hit, Esc closes the bar.
use super::perform_in;
use super::theme::PHONE_CONTROL_SIZE;
use crate::bridge::Bridge;
use gpui::{
    div, prelude::FluentBuilder, px, uniform_list, Animation,
    AnimationExt, AnyElement, App, AppContext, Context, Div, Entity,
    EventEmitter, InteractiveElement, IntoElement, ParentElement, Render,
    Styled, StyledText, Subscription, Window,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{
    Escape, InputEvent, InputState, MoveDown, MoveUp,
};
use gpui_component::{ActiveTheme, FocusableExt};
use im_app::action::Action;
use im_app::search::Hit;
use im_app::view::ViewId;
use std::ops::Range;
use std::time::Duration;

type Highlight = (Range<usize>, gpui::HighlightStyle);

/// Build text and ranges together because display filtering changes
/// the byte length of some characters.
pub(super) fn matched_text(
    raw: &str,
    hits: &[(Hit, bool)],
    snippet: bool,
) -> (String, Vec<Highlight>) {
    let valid = |hit: &Hit| {
        hit.start < hit.end
            && raw.is_char_boundary(hit.start)
            && raw.is_char_boundary(hit.end)
    };
    let mut from = 0;
    let mut to = raw.len();
    if let Some((first, _)) =
        hits.iter().find(|(hit, _)| snippet && valid(hit))
    {
        from = raw[..first.start]
            .char_indices()
            .rev()
            .nth(11)
            .map_or(0, |(i, _)| i);
        to = raw[first.end..]
            .char_indices()
            .nth(64)
            .map_or(raw.len(), |(i, _)| first.end + i);
    }
    let display = |part: &str| {
        if snippet {
            im_app::text::clean_text(&part.replace('\n', " "))
        } else {
            crate::model::feed::show_text(part)
        }
    };
    let mut text = if from > 0 { "…".to_owned() } else { String::new() };
    let mut next = from;
    let mut ranges = Vec::new();
    for &(hit, current) in hits {
        if !valid(&hit) || hit.start < next || hit.end > to {
            continue;
        }
        text.push_str(&display(&raw[next..hit.start]));
        let start = text.len();
        text.push_str(&display(&raw[hit.start..hit.end]));
        ranges.push((start..text.len(), match_style(current)));
        next = hit.end;
    }
    text.push_str(&display(&raw[next..to]));
    if to < raw.len() {
        text.push('…');
    }
    (text, ranges)
}

pub(super) fn match_style(current: bool) -> gpui::HighlightStyle {
    gpui::HighlightStyle {
        background_color: Some(
            gpui::rgb(if current { 0xffc640 } else { 0xffeda8 }).into(),
        ),
        color: Some(gpui::black()),
        ..Default::default()
    }
}

pub(super) fn close_button(id: &'static str, phone: bool) -> Button {
    let button = Button::new(id).ghost().tooltip("Close search");
    if phone {
        button
            .size(PHONE_CONTROL_SIZE)
            .p_0()
            .accessibility_label("Close search")
            .child(div().text_size(px(22.)).child("×"))
    } else {
        button.label("Done")
    }
}

pub(super) fn count_label(id: &'static str, text: String) -> Div {
    div()
        .debug_selector(move || id.into())
        .px_4()
        .py_1()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(text)
}

pub(super) fn reveal_row(row: Div, cx: &App) -> AnyElement {
    if !crate::mobile::is_phone(cx) {
        return row.into_any_element();
    }
    let height = super::theme::phone_control_height(cx);
    div()
        .flex_none()
        .overflow_hidden()
        .h(height)
        .child(row.h(height).w_full())
        .with_animation(
            "phone-search-reveal",
            Animation::new(Duration::from_millis(180)),
            move |row, progress| {
                row.h(height * (1. - (1. - progress).powi(3)))
            },
        )
        .into_any_element()
}

/// The bar closed; the chat screen gives the focus to the composer.
pub struct Closed;

pub struct SearchBar {
    bridge: Entity<Bridge>,
    view: ViewId,
    pub(crate) open: bool,
    pub(super) results: bool,
    submitted: bool,
    pub(crate) input: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Closed> for SearchBar {}

impl SearchBar {
    pub fn new(
        bridge: Entity<Bridge>,
        view: ViewId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            super::limited::limited(super::limited::MAX_FIELD, window, cx)
                .placeholder("Search in the chat")
        });
        let subscriptions = vec![
            cx.observe(&bridge, |this, _, cx| {
                if this.open {
                    cx.notify();
                }
            }),
            cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
                match event {
                    InputEvent::PressEnter { .. }
                        if !crate::mobile::is_phone(cx) =>
                    {
                        this.enter(cx)
                    }
                    InputEvent::Change
                        if this.open && crate::mobile::is_phone(cx) =>
                    {
                        this.update_live_query(cx);
                    }
                    _ => {}
                }
            }),
        ];
        Self {
            bridge,
            view,
            open: false,
            results: false,
            submitted: false,
            input,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn show(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open = true;
        self.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn update_live_query(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().trim().to_owned();
        self.submitted = !query.is_empty();
        self.results = false;
        self.bridge.update(cx, |bridge, cx| {
            bridge.session.state.search_live(self.view, query);
            cx.notify();
        });
        cx.notify();
    }

    pub(super) fn floating_arrows(
        search: &Entity<Self>,
        window: &Window,
        cx: &App,
    ) -> Option<Div> {
        let bar = search.read(cx);
        let state = &bar.bridge.read(cx).session.state;
        let found = state.view_in(bar.view).search.as_ref()?;
        if bar.results || found.hits.len() < 2 {
            return None;
        }
        let background = cx.theme().background;
        let button = |older| {
            let id = if older { "search-up" } else { "search-down" };
            let label =
                if older { "Previous match" } else { "Next match" };
            let search = search.clone();
            let button = Button::new(id)
                .focus_ring(crate::mobile::focus_visible(window, cx))
                .debug_selector(move || id.into())
                .primary()
                .size(PHONE_CONTROL_SIZE)
                .p_0()
                .rounded(PHONE_CONTROL_SIZE / 2.)
                .border_2()
                .border_color(background)
                .shadow_sm()
                .accessibility_label(label)
                .tooltip(label)
                .child(div().text_size(px(22.)).child(if older {
                    "↑"
                } else {
                    "↓"
                }))
                .on_click(move |_, _, cx| {
                    search.update(cx, |bar, cx| bar.step(older, cx));
                });
            // A press here must not dismiss the keyboard via the feed.
            div().occlude().child(button)
        };
        Some(
            div()
                .absolute()
                .right_3()
                .bottom_3()
                .flex()
                .flex_col()
                .gap_1()
                .child(button(true))
                .child(button(false)),
        )
    }

    // The first Enter searches; Enter for the same text goes to the
    // next older hit, as Up does.
    pub(crate) fn enter(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().trim().to_owned();
        if query.is_empty() {
            return;
        }
        let state = &self.bridge.read(cx).session.state;
        let same = state
            .view_in(self.view)
            .search
            .as_ref()
            .is_some_and(|s| s.query == query);
        let action = if same {
            Action::SearchPrevious
        } else {
            Action::Search(query)
        };
        self.results = false;
        self.submitted = true;
        perform_in(&self.bridge, self.view, action, cx);
        cx.notify();
    }

    fn step(&mut self, older: bool, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if self
            .bridge
            .read(cx)
            .session
            .state
            .view_in(self.view)
            .search
            .is_none()
        {
            return;
        }
        let action = if older {
            Action::SearchPrevious
        } else {
            Action::SearchNext
        };
        self.results = false;
        perform_in(&self.bridge, self.view, action, cx);
        cx.notify();
    }

    fn choose_hit(&mut self, index: usize, cx: &mut Context<Self>) {
        self.bridge.update(cx, |bridge, cx| {
            let view = bridge.session.state.view_mut_of(self.view);
            if let Some(found) = view.and_then(|v| v.search.as_mut()) {
                if index < found.hits.len() {
                    found.current = index;
                    cx.notify();
                }
            }
        });
        self.results = false;
        cx.notify();
    }

    fn result_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.bridge.read(cx).session.state;
        let mut rows = Vec::new();
        if let (Some(chat), Some(found)) = (
            state.active_chat_of(self.view),
            state.view_in(self.view).search.as_ref(),
        ) {
            let mut index = 0;
            for group in found.hits.chunk_by(|a, b| a.message == b.message)
            {
                if let Some(message) = chat.messages.get(group[0].message)
                {
                    let hits: Vec<_> = group
                        .iter()
                        .enumerate()
                        .map(|(i, hit)| (*hit, index + i == found.current))
                        .collect();
                    let (text, ranges) =
                        matched_text(&message.text, &hits, true);
                    rows.push((index, text, ranges));
                }
                index += group.len();
            }
            rows.reverse();
        }
        let search = cx.weak_entity();
        let height = super::theme::phone_control_height(cx);
        uniform_list(
            "chat-search-results",
            rows.len(),
            move |range, window, cx| {
                range
                    .map(|row| {
                        let (index, text, highlights) = &rows[row];
                        let (index, search) = (*index, search.clone());
                        Button::new(("search-hit", index))
                            .focus_ring(crate::mobile::focus_visible(
                                window, cx,
                            ))
                            .debug_selector(|| "chat-search-hit".into())
                            .ghost()
                            .w_full()
                            .h(height)
                            .child(
                                div().w_full().truncate().child(
                                    StyledText::new(text.clone())
                                        .with_highlights(
                                            highlights.clone(),
                                        ),
                                ),
                            )
                            .on_click(move |_, _, cx| {
                                let _ = search.update(cx, |search, cx| {
                                    search.choose_hit(index, cx)
                                });
                            })
                    })
                    .collect()
            },
        )
        .flex_1()
        .min_h_0()
        .into_any_element()
    }

    pub(crate) fn close(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        self.open = false;
        self.results = false;
        self.submitted = false;
        if crate::mobile::is_phone(cx) {
            window.dismiss_virtual_keyboard();
        }
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        perform_in(&self.bridge, self.view, Action::ClosePanel, cx);
        cx.emit(Closed);
        cx.notify();
    }
}

impl Render for SearchBar {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        let state = &self.bridge.read(cx).session.state;
        let found = &state.view_in(self.view).search;
        let has_hits = found.is_some();
        let phone = crate::mobile::is_phone(cx);
        let count = match found {
            Some(found) if phone => format!(
                "Match {} of {}",
                found.current + 1,
                found.hits.len()
            ),
            Some(found) => {
                format!("{} of {}", found.current + 1, found.hits.len())
            }
            None if phone && self.submitted => "0 matches".to_owned(),
            None => String::new(),
        };
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let row = div()
            .debug_selector(|| "chat-text-search".into())
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .when(phone, |row| {
                row.px(super::theme::text_tokens(cx).space[2])
            })
            .py_1()
            .border_b_1()
            .border_color(border)
            .capture_action(
                cx.listener(|this, _: &MoveUp, _, cx| this.step(true, cx)),
            )
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                this.step(false, cx)
            }))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                this.close(window, cx)
            }))
            .child(div().flex_1().child(
                super::form_input(&self.input, cx).focus_bordered(
                    crate::mobile::focus_visible(window, cx),
                ),
            ))
            .when(!phone, |bar| {
                bar.child(
                    div().text_sm().text_color(muted).child(count.clone()),
                )
            })
            .child(
                close_button("close-search", phone)
                    .focus_ring(crate::mobile::focus_visible(window, cx))
                    .debug_selector(|| "close-chat-search".into())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close(window, cx)
                    })),
            );
        if !phone {
            return row.into_any_element();
        }
        let controls = div()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .child(div().flex_1())
            .child(
                super::form_button("search-results", cx)
                    .focus_ring(crate::mobile::focus_visible(window, cx))
                    .debug_selector(|| "search-results".into())
                    .ghost()
                    .label(if self.results { "Chat" } else { "Results" })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.results = !this.results;
                        window.dismiss_virtual_keyboard();
                        cx.notify();
                    })),
            );
        div()
            .flex()
            .flex_col()
            .when(self.results, |search| search.flex_1().min_h_0())
            .child(row)
            .when(has_hits || self.submitted, |search| {
                search.child(count_label("chat-search-count", count))
            })
            .when(has_hits, |search| search.child(controls))
            .when(self.results, |search| {
                search.child(self.result_list(cx))
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::message;

    #[test]
    fn highlights_follow_filtered_unicode_and_keep_the_current_hit() {
        let raw = "before\u{202e} Тест и тест";
        let hits =
            im_app::search::find(&[message("m", raw, false)], "тест");
        assert_eq!(hits.len(), 2);
        let selected = [(hits[0], false), (hits[1], true)];
        let (text, ranges) = matched_text(raw, &selected, false);
        assert_eq!(&text[ranges[0].0.clone()], "Тест");
        assert_eq!(&text[ranges[1].0.clone()], "тест");
        assert_ne!(
            ranges[0].1.background_color,
            ranges[1].1.background_color
        );

        let (snippet, ranges) = matched_text(raw, &selected, true);
        assert_eq!(&snippet[ranges[0].0.clone()], "Тест");
        assert_eq!(&snippet[ranges[1].0.clone()], "тест");
        assert!(!snippet.contains('\u{202e}'));
    }
}
