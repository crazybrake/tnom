//! The chat list: a search field and a virtual list of rows.
use super::perform_in;
use super::theme;
use crate::bridge::Bridge;
use crate::model::chats::{chat_rows, ChatRow, RowMark};
use gpui::{
    canvas, div, point, prelude::FluentBuilder, px, size, AnyElement,
    AppContext, Bounds, Context, Entity, EventEmitter, FocusHandle,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Point, Render, ScrollStrategy, Size,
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
use std::cell::Cell;
use std::rc::Rc;

const ROW_HEIGHT: f32 = 64.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Up,
    Down,
    First,
    Last,
}

/// A person opened a chat from the list.
pub struct Selected;

/// The chat of a row shows in another window.
pub struct ShownElsewhere(pub ChatId);

/// A right click on a row asks for the chat menu at that place.
pub struct MenuRequested {
    pub chat: ChatId,
    pub position: Point<Pixels>,
}

/// A button of the list header: a new chat or the status sheet.
pub enum HeaderPressed {
    /// The plus button; the menu opens with its top right corner here.
    New(Point<Pixels>),
    Status,
}

pub struct Sidebar {
    bridge: Entity<Bridge>,
    view: ViewId,
    pub(crate) search: Entity<InputState>,
    pub(crate) search_open: bool,
    /// The focus of the rows, apart from the search field.
    pub(crate) focus: FocusHandle,
    /// The row of the keyboard cursor.
    pub(crate) cursor: Option<usize>,
    /// True after a key moved the cursor; a mouse press clears it. The
    /// ring shows only for keyboard use.
    pub(crate) keyboard: bool,
    /// The place of the plus button, for the New menu.
    plus: Rc<Cell<Option<Bounds<Pixels>>>>,
    list_focused: bool,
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
impl EventEmitter<MenuRequested> for Sidebar {}
impl EventEmitter<ShownElsewhere> for Sidebar {}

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
            search_open: false,
            focus: cx.focus_handle(),
            cursor: None,
            keyboard: false,
            plus: Rc::default(),
            list_focused: false,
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
        let active = state.view_in(self.view).active.clone();
        let moved = active != self.active;
        self.active = active;
        let at = |id: &ChatId| rows.iter().position(|row| &row.id == id);
        let on_active = self.active.as_ref().and_then(at);
        // the chat under the cursor before this refresh.
        let kept = self.cursor_chat().and_then(|id| at(&id));
        // a typed filter puts the cursor on the first match; another
        // open chat moves it there; a new snapshot keeps its chat.
        self.cursor = if filter_changed && !filter.trim().is_empty() {
            (!rows.is_empty()).then_some(0)
        } else if moved || filter_changed {
            on_active
        } else {
            kept.or(on_active)
        };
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

    pub(crate) fn request_menu(
        &mut self,
        chat: ChatId,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        cx.emit(MenuRequested { chat, position });
    }

    /// Moves the cursor by `step` rows, or to the first or last row.
    pub(crate) fn move_cursor(
        &mut self,
        to: Cursor,
        cx: &mut Context<Self>,
    ) {
        let count = self.rows.len();
        if count == 0 {
            return;
        }
        let next = match (to, self.cursor) {
            (Cursor::Up | Cursor::Down, None) => 0,
            (Cursor::Up, Some(at)) => at.saturating_sub(1),
            (Cursor::Down, Some(at)) => (at + 1).min(count - 1),
            (Cursor::First, _) => 0,
            (Cursor::Last, _) => count - 1,
        };
        self.cursor = Some(next);
        self.keyboard = true;
        self.scroll.scroll_to_item(next, ScrollStrategy::Center);
        cx.notify();
    }

    pub(crate) fn cursor_chat(&self) -> Option<ChatId> {
        let row = self.rows.get(self.cursor?)?;
        Some(row.id.clone())
    }

    pub(crate) fn open_cursor(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.cursor_chat() {
            self.select(id, cx);
        }
    }

    pub(crate) fn show_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reveal_search(cx);
        self.search.update(cx, |search, cx| search.focus(window, cx));
    }

    pub(super) fn can_pull_search(&self, y: Pixels) -> bool {
        let bounds = self.scroll.bounds();
        self.scroll.offset().y >= px(-1.)
            && (bounds.origin.y..bounds.bottom()).contains(&y)
    }

    pub(super) fn reveal_search(&mut self, cx: &mut Context<Self>) {
        self.search_open = true;
        cx.notify();
    }

    pub(crate) fn hide_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_open = false;
        self.clear_filter(window, cx);
        if crate::mobile::is_phone(cx) {
            window.dismiss_virtual_keyboard();
        }
        self.focus.focus(window, cx);
    }

    /// Esc in the search field: the filter goes, and all chats show.
    pub(crate) fn clear_filter(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.refresh(true, cx);
    }

    /// A letter in the list starts the search with that letter.
    pub(crate) fn start_filter(
        &mut self,
        letter: char,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_open = true;
        let text = letter.to_string();
        self.search.update(cx, |search, cx| {
            search.set_value(text, window, cx);
            search.focus(window, cx);
        });
        self.refresh(true, cx);
    }

    pub(crate) fn select(&mut self, id: ChatId, cx: &mut Context<Self>) {
        let state = &self.bridge.read(cx).session.state;
        let other = state.view_showing(&id).filter(|v| *v != self.view);
        if other.is_some() {
            cx.emit(ShownElsewhere(id));
            return;
        }
        perform_in(&self.bridge, self.view, Action::SelectChat(id), cx);
        perform_in(&self.bridge, self.view, Action::MarkRead, cx);
        cx.emit(Selected);
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let row = &self.rows[index];
        let theme = cx.theme();
        let active = self.active.as_ref() == Some(&row.id);
        let (selected, on_selected) = theme::selected(cx);
        let background = if active { selected } else { theme.sidebar };
        let cursor = self.list_focused
            && self.keyboard
            && self.cursor == Some(index);
        let muted = if active {
            on_selected.opacity(0.8)
        } else {
            theme::muted_text(cx)
        };
        let mark = match row.mark {
            RowMark::None => None,
            RowMark::Unverified => Some(("!", theme.warning)),
            RowMark::KeyChanged => Some(("✗", theme.danger)),
            RowMark::New => Some(("•", theme.primary)),
        };
        let t = theme::tokens();
        let query = self.search.read(cx).value();
        let title = if crate::mobile::is_phone(cx) && self.search_open {
            let highlights =
                im_app::search::text_matches(&row.title, query.trim())
                    .into_iter()
                    .map(|range| {
                        (range, super::search::match_style(false))
                    });
            gpui::StyledText::new(row.title.clone())
                .with_highlights(highlights)
                .into_any_element()
        } else {
            row.title.clone().into_any_element()
        };
        let mut top = div().flex().items_center().gap_1().child(
            div()
                .flex_1()
                .truncate()
                .text_size(t.text_title)
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(title),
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
                    .bg(if active { on_selected } else { theme.primary })
                    .text_color(if active {
                        selected
                    } else {
                        theme.primary_foreground
                    })
                    .child(row.unread.to_string()),
            );
        }
        let id = row.id.clone();
        let menu_id = row.id.clone();
        let text = div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap_0p5()
            .child(top)
            .child(
                div()
                    .text_size(t.text_body)
                    .truncate()
                    .text_color(muted)
                    .child(row.preview.clone()),
            );
        div()
            .id(index)
            .debug_selector(|| format!("chat-row-{index}"))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .h(t.row_height)
            .px(t.space[2])
            .rounded(t.radius_small)
            .flex()
            .items_center()
            .gap(t.space[2])
            .bg(background)
            .when(active, |row| row.text_color(on_selected))
            .child(theme::avatar(
                &row.title,
                row.id.as_bytes(),
                t.avatar_list,
            ))
            .child(text)
            .when(cursor, |row| row.border_2().border_color(theme.ring))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select(id.clone(), cx)
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    // a mouse user sees the selection, not a ring.
                    this.cursor = Some(index);
                    this.keyboard = false;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.request_menu(menu_id.clone(), event.position, cx)
                }),
            )
            .into_any_element()
    }
}

impl Render for Sidebar {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.list_focused = self.focus.is_focused(window);
        let phone = crate::mobile::is_phone(cx);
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
                    .id("list-title")
                    .debug_selector(|| "chat-list-title".into())
                    .flex_1()
                    .text_size(t.text_title)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Chats")
                    .when(crate::mobile::is_phone(cx), |title| {
                        title.on_click(cx.listener(|this, _, _, cx| {
                            this.reveal_search(cx);
                        }))
                    }),
            )
            .child(status)
            .child(
                div()
                    .relative()
                    .debug_selector(|| "new-chat".into())
                    .child(
                        Button::new("new")
                            .ghost()
                            .icon(theme::icon(theme::Icon::Plus))
                            .tooltip("New chat")
                            .on_click(cx.listener(|this, _, _, cx| {
                                let at = this.plus.get().map_or(
                                    point(px(300.), px(48.)),
                                    |b| b.bottom_right(),
                                );
                                cx.emit(HeaderPressed::New(at))
                            })),
                    )
                    .child({
                        let place = self.plus.clone();
                        canvas(
                            move |b, _, _| place.set(Some(b)),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0()
                    }),
            );
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.sidebar)
            .child(header)
            .when(!phone || self.search_open, |list| {
                let row = div()
                    .debug_selector(|| "chat-list-search".into())
                    .px(t.space[1])
                    .when(!phone, |row| row.pb(t.space[1]))
                    .flex()
                    .when(phone, |row| row.items_center())
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.search)))
                    .when(phone, |row| {
                        row.child(
                            super::search::close_button(
                                "close-list-search",
                                true,
                            )
                            .debug_selector(|| "close-list-search".into())
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.hide_search(window, cx)
                                }),
                            ),
                        )
                    });
                let list = list.child(super::search::reveal_row(row, cx));
                if phone && !self.search.read(cx).value().trim().is_empty()
                {
                    let count = self.rows.len();
                    list.child(super::search::count_label(
                        "list-search-count",
                        if count == 1 {
                            "1 chat".into()
                        } else {
                            format!("{count} chats")
                        },
                    ))
                } else {
                    list
                }
            })
            .child(
                div()
                    .flex_1()
                    .px(t.space[0])
                    .track_focus(&self.focus)
                    .key_context("ChatList")
                    .child(list),
            )
            .when(crate::mobile::is_phone(cx), |list| {
                list.child(
                    div()
                        .flex()
                        .gap_2()
                        .p_2()
                        .child(
                            Button::new("devices")
                                .h(px(44.))
                                .label("Devices")
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(
                                        Box::new(super::ShowDevices),
                                        cx,
                                    );
                                }),
                        )
                        .child(
                            Button::new("about")
                                .h(px(44.))
                                .label("About")
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(
                                        Box::new(super::ShowAbout),
                                        cx,
                                    );
                                }),
                        ),
                )
            })
    }
}
