//! The chat list: a search field and a virtual list of rows.
use super::perform_in;
use super::theme;
use crate::bridge::Bridge;
use crate::model::chats::{chat_rows, ChatRow, RowMark};
use gpui::{
    div, px, size, AnyElement, AppContext, Context, Entity, EventEmitter,
    InteractiveElement, IntoElement, ParentElement, Pixels, Render, Size,
    StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{
    v_virtual_list, ActiveTheme, VirtualListScrollHandle,
};
use im_app::action::Action;
use im_app::view::ViewId;
use im_core::client::ChatId;
use std::rc::Rc;

const ROW_HEIGHT: f32 = 64.;

/// A person opened a chat from the list.
pub struct Selected;

/// A button of the list header: a new chat or the status sheet.
pub enum HeaderPressed {
    New,
    Status,
}

pub struct Sidebar {
    bridge: Entity<Bridge>,
    view: ViewId,
    pub(crate) search: Entity<InputState>,
    rows: Rc<Vec<ChatRow>>,
    sizes: Rc<Vec<Size<Pixels>>>,
    active: Option<ChatId>,
    scroll: VirtualListScrollHandle,
    /// The snapshot generation and the chat of the shown rows.
    seen: Option<(u64, Option<ChatId>)>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Selected> for Sidebar {}
impl EventEmitter<HeaderPressed> for Sidebar {}

impl Sidebar {
    pub fn new(
        bridge: Entity<Bridge>,
        view: ViewId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let subscriptions = vec![
            cx.observe(&bridge, |this, _, cx| this.refresh(false, cx)),
            cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
                match event {
                    InputEvent::Change => this.refresh(true, cx),
                    InputEvent::PressEnter { .. } => this.open_first(cx),
                    _ => {}
                }
            }),
        ];
        let mut sidebar = Self {
            bridge,
            view,
            search,
            rows: Rc::new(Vec::new()),
            sizes: Rc::new(Vec::new()),
            active: None,
            scroll: VirtualListScrollHandle::new(),
            seen: None,
            _subscriptions: subscriptions,
        };
        sidebar.refresh(true, cx);
        sidebar
    }

    // Rows change only with a new snapshot, another chat, or a new
    // filter; other events do not build them again.
    fn refresh(&mut self, filter_changed: bool, cx: &mut Context<Self>) {
        let filter = self.search.read(cx).value();
        let state = &self.bridge.read(cx).session.state;
        let seen =
            (state.generation(), state.view_in(self.view).active.clone());
        if !filter_changed && self.seen.as_ref() == Some(&seen) {
            return;
        }
        self.seen = Some(seen);
        let rows = chat_rows(state, &filter);
        self.active = state.view_in(self.view).active.clone();
        if rows.len() != self.sizes.len() {
            let row = size(px(1.), px(ROW_HEIGHT));
            self.sizes = Rc::new(vec![row; rows.len()]);
        }
        self.rows = Rc::new(rows);
        cx.notify();
    }

    fn open_first(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.first() {
            let id = row.id.clone();
            self.select(id, cx);
        }
    }

    pub(crate) fn select(&mut self, id: ChatId, cx: &mut Context<Self>) {
        perform_in(&self.bridge, self.view, Action::SelectChat(id), cx);
        perform_in(&self.bridge, self.view, Action::MarkRead, cx);
        cx.emit(Selected);
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let row = &self.rows[index];
        let theme = cx.theme();
        let active = self.active.as_ref() == Some(&row.id);
        let background =
            if active { theme.list_active } else { theme.sidebar };
        let hover = theme.list_hover;
        let mark = match row.mark {
            RowMark::None => None,
            RowMark::Unverified => Some(("!", theme.warning)),
            RowMark::KeyChanged => Some(("✗", theme.danger)),
            RowMark::New => Some(("•", theme.primary)),
        };
        let t = theme::tokens();
        let mut top = div().flex().items_center().gap_1().child(
            div()
                .flex_1()
                .truncate()
                .text_size(t.text_title)
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(row.title.clone()),
        );
        if let Some((text, color)) = mark {
            top = top.child(div().text_color(color).child(text));
        }
        if row.unread > 0 {
            top = top.child(
                div()
                    .px_2()
                    .rounded_full()
                    .text_xs()
                    .bg(theme.primary)
                    .text_color(theme.primary_foreground)
                    .child(row.unread.to_string()),
            );
        }
        let id = row.id.clone();
        let text = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_0p5()
            .child(top)
            .child(
                div()
                    .text_size(t.text_body)
                    .truncate()
                    .text_color(theme::muted_text(cx))
                    .child(row.preview.clone()),
            );
        div()
            .id(index)
            .h(t.row_height)
            .px(t.space[2])
            .mx(t.space[0])
            .rounded(t.radius_small)
            .flex()
            .items_center()
            .gap(t.space[2])
            .bg(background)
            .hover(move |style| style.bg(hover))
            .child(theme::avatar(
                &row.title,
                row.id.as_bytes(),
                t.avatar_list,
            ))
            .child(text)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select(id.clone(), cx)
            }))
            .into_any_element()
    }
}

impl Render for Sidebar {
    fn render(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let list = v_virtual_list(
            cx.entity(),
            "chats",
            self.sizes.clone(),
            |this, range, _, cx| {
                range.map(|index| this.row(index, cx)).collect()
            },
        )
        .track_scroll(&self.scroll);
        let t = theme::tokens();
        let (dot, online) = match self.bridge.read(cx).session.state.online
        {
            Some(true) => (theme.success, "online"),
            Some(false) => (theme.danger, "offline"),
            None => (theme.warning, "connecting"),
        };
        let status = div()
            .id("status")
            .flex()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .text_size(t.text_small)
            .text_color(theme::muted_text(cx))
            .child(div().size(px(8.)).rounded_full().bg(dot))
            .child(online)
            .on_click(
                cx.listener(|_, _, _, cx| cx.emit(HeaderPressed::Status)),
            );
        let header = div()
            .h(t.header_height)
            .flex_none()
            .px(t.space[2])
            .flex()
            .items_center()
            .gap(t.space[1])
            .child(
                div()
                    .flex_1()
                    .text_size(t.text_title)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Chats"),
            )
            .child(status)
            .child(
                Button::new("new")
                    .ghost()
                    .icon(theme::icon(theme::Icon::Plus))
                    .tooltip("New chat")
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.emit(HeaderPressed::New)
                    })),
            );
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.sidebar)
            .child(header)
            .child(
                div()
                    .px(t.space[1])
                    .pb(t.space[1])
                    .child(Input::new(&self.search)),
            )
            .child(div().flex_1().child(list))
    }
}
