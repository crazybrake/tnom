//! The message feed: banners and a virtual list that follows the
//! newest message. Each chat has its own list state, so each chat
//! keeps its scroll place.
use super::perform_quiet;
use crate::bridge::Bridge;
use crate::model::banners::{banners, Banner};
use crate::model::feed::Status;
use crate::model::feed::{changed_range, feed_rows_at, Bubble, FeedRow};
use gpui::{
    div, px, AnyElement, App, AppContext, Context, Entity, IntoElement,
    ParentElement, Render, Styled, Subscription, Window,
};
use gpui_component::message_scroller::{
    MessageScroller, MessageScrollerState,
};
use gpui_component::ActiveTheme;
use im_app::action::Action;
use im_core::client::{ChatId, Setup};
use std::collections::HashMap;
use std::rc::Rc;

const BUBBLE_WIDTH: f32 = 520.;

// The list state and the rows that it shows, for one chat.
struct Place {
    scroller: Entity<MessageScrollerState>,
    rows: Rc<Vec<FeedRow>>,
    _scroll: Subscription,
}

pub struct Feed {
    bridge: Entity<Bridge>,
    chat: Option<ChatId>,
    places: HashMap<ChatId, Place>,
    banners: Vec<Banner>,
    empty: &'static str,
    /// The snapshot generation, marker, and chat of the shown rows.
    seen: Option<(u64, Option<usize>, Option<ChatId>)>,
    _subscriptions: Vec<Subscription>,
}

impl Feed {
    pub fn new(
        bridge: Entity<Bridge>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![
            cx.observe_in(&bridge, window, |this, _, window, cx| {
                this.refresh(window, cx)
            }),
            // a chat that is open in an inactive window is read when
            // the window becomes active.
            cx.observe_window_activation(window, |this, window, cx| {
                this.scrolled(window, cx)
            }),
        ];
        let mut feed = Self {
            bridge,
            chat: None,
            places: HashMap::new(),
            banners: Vec::new(),
            empty: "",
            seen: None,
            _subscriptions: subscriptions,
        };
        feed.refresh(window, cx);
        feed
    }

    // The worker sends events that do not change the snapshot, such as
    // `Synced` each second; the rows are built again only for a new
    // snapshot, a new marker, or another chat.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = &self.bridge.read(cx).session.state;
        let seen =
            (state.generation(), state.new_marker, state.active.clone());
        if self.seen.as_ref() == Some(&seen) {
            return;
        }
        self.seen = Some(seen);
        let Some(chat) = state.active_chat() else {
            self.chat = None;
            self.banners.clear();
            cx.notify();
            return;
        };
        let id = chat.id.clone();
        let rows = feed_rows_at(chat, state.new_marker);
        self.banners = banners(chat);
        self.empty = if chat.setup == Setup::Pending {
            "Waiting for the other person. An invitation works once."
        } else {
            "No messages yet."
        };
        let marker = rows.iter().position(|r| *r == FeedRow::NewMessages);
        match self.places.get_mut(&id) {
            Some(place) => {
                if let Some((range, count)) =
                    changed_range(&place.rows, &rows)
                {
                    place.rows = Rc::new(rows);
                    place.scroller.update(cx, |scroller, cx| {
                        scroller.splice(range, count, cx);
                    });
                }
            }
            None => {
                let count = rows.len();
                let scroller = cx.new(|cx| {
                    let mut scroller =
                        MessageScrollerState::new(count, cx);
                    if let Some(index) = marker {
                        scroller.scroll_to_item(index, cx);
                    }
                    scroller
                });
                let scroll = cx.observe_in(
                    &scroller,
                    window,
                    |this, _, window, cx| this.scrolled(window, cx),
                );
                let place = Place {
                    scroller,
                    rows: Rc::new(rows),
                    _scroll: scroll,
                };
                self.places.insert(id.clone(), place);
            }
        }
        self.chat = Some(id);
        self.scrolled(window, cx);
        cx.notify();
    }

    // The state marks a chat read only while the feed is at the bottom
    // and the window is active. It has no other change, so the views
    // do not redraw.
    fn scrolled(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chat = self.chat.as_ref();
        let Some(place) = chat.and_then(|c| self.places.get(c)) else {
            return;
        };
        let bottom = !place.scroller.read(cx).is_scrolled_up();
        self.bridge.update(cx, |bridge, _| {
            bridge.session.state.at_bottom = bottom;
        });
        if bottom && window.is_window_active() {
            perform_quiet(&self.bridge, Action::MarkRead, cx);
        }
    }
}

fn status(status: Status) -> &'static str {
    match status {
        Status::None => "",
        Status::Clock => "🕓",
        Status::One => "✓",
        Status::Two => "✓✓",
    }
}

fn bubble(bubble: &Bubble, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let (background, color) = if bubble.outgoing {
        (theme.primary, theme.primary_foreground)
    } else {
        (theme.secondary, theme.secondary_foreground)
    };
    let mut body = div()
        .max_w(px(BUBBLE_WIDTH))
        .px_3()
        .py_1p5()
        .rounded_lg()
        .bg(background)
        .text_color(color)
        .flex()
        .flex_col();
    if let Some(sender) = &bubble.sender {
        let mut name = div()
            .flex()
            .gap_1()
            .text_sm()
            .text_color(theme.link)
            .child(sender.clone());
        if let Some(hint) = &bubble.hint {
            name = name.child(
                div()
                    .text_color(theme.muted_foreground)
                    .child(hint.clone()),
            );
        }
        body = body.child(name);
    }
    let mut text = div().child(bubble.text.clone());
    if bubble.deleted {
        text = text.italic().opacity(0.7);
    }
    let mut line = div().flex().items_end().gap_2().child(text);
    let mark = status(bubble.status);
    if !mark.is_empty() {
        line = line.child(div().text_xs().opacity(0.8).child(mark));
    }
    body = body.child(line);
    let row = div().w_full().flex().px_4().py_0p5();
    let row = if bubble.outgoing { row.justify_end() } else { row };
    row.child(body).into_any_element()
}

fn new_messages(cx: &App) -> AnyElement {
    let theme = cx.theme();
    div()
        .w_full()
        .py_2()
        .flex()
        .items_center()
        .gap_2()
        .px_4()
        .text_sm()
        .text_color(theme.primary)
        .child(div().flex_1().h(px(1.)).bg(theme.primary))
        .child("New messages")
        .child(div().flex_1().h(px(1.)).bg(theme.primary))
        .into_any_element()
}

fn row(rows: &[FeedRow], index: usize, cx: &App) -> AnyElement {
    match rows.get(index) {
        Some(FeedRow::Message(b)) => bubble(b, cx),
        Some(FeedRow::NewMessages) => new_messages(cx),
        None => div().into_any_element(),
    }
}

fn banner_row(banner: Banner, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let color =
        if banner.is_error() { theme.danger } else { theme.warning };
    div()
        .px_4()
        .py_1()
        .text_sm()
        .bg(color.opacity(0.15))
        .text_color(color)
        .child(banner.text())
        .into_any_element()
}

impl Render for Feed {
    fn render(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut column = div().flex().flex_col().flex_1().min_h_0();
        for banner in &self.banners {
            if *banner != Banner::ReadOnly {
                column = column.child(banner_row(*banner, cx));
            }
        }
        let place = self.chat.as_ref().and_then(|c| self.places.get(c));
        let Some(place) = place else {
            return column.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(cx.theme().muted_foreground)
                    .child("No chat yet"),
            );
        };
        if place.rows.is_empty() {
            return column.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.empty),
            );
        }
        let rows = place.rows.clone();
        let id = self.chat.clone().unwrap_or_default();
        let list = MessageScroller::new(
            gpui::SharedString::from(format!("feed-{id}")),
            place.scroller.clone(),
            move |index, _, cx| row(&rows, index, cx),
        )
        .with_jump_button_label("Newest");
        column.child(div().flex_1().min_h_0().child(list))
    }
}
