//! The chat list: a search field and a virtual list of rows.
use super::perform_in;
use super::theme;
use crate::bridge::Bridge;
use crate::model::chats::{chat_rows, ChatRow, RowMark};
use gpui::{
    canvas, div, fill, point, prelude::FluentBuilder, px, size,
    AnyElement, AppContext, Bounds, Context, Entity, EventEmitter,
    FocusHandle, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, Pixels, Point, Render, ScrollStrategy,
    Size, StatefulInteractiveElement, Styled, Subscription, Task, Window,
};
use gpui_base::ScrollBounce;
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::scroll::ScrollbarHandle;
use gpui_component::Sizable;
use gpui_component::{
    v_virtual_list, ActiveTheme, VirtualListScrollHandle,
};
use gpui_component::{Disableable, FocusableExt};
use im_app::action::Action;
use im_app::view::ViewId;
use im_core::client::ChatId;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

const TAP_FEEDBACK: Duration = Duration::from_millis(90);
pub(super) const HOLD_FEEDBACK: Duration = Duration::from_millis(90);
const SCROLL_THUMB_INSET: f32 = 3.;
const SCROLL_THUMB_HOLD: Duration = Duration::from_millis(600);
const SCROLL_THUMB_FADE: Duration = Duration::from_millis(200);

fn scroll_thumb_opacity(elapsed: Duration) -> f32 {
    if elapsed <= SCROLL_THUMB_HOLD {
        1.
    } else {
        (1. - (elapsed - SCROLL_THUMB_HOLD).as_secs_f32()
            / SCROLL_THUMB_FADE.as_secs_f32())
        .max(0.)
    }
}

fn scroll_thumb(
    track: Bounds<Pixels>,
    viewport: Pixels,
    content: Pixels,
    offset: Pixels,
) -> Option<Bounds<Pixels>> {
    let overflow = content - viewport;
    if overflow <= px(0.) || viewport <= px(0.) {
        return None;
    }
    let height = (track.size.height * (viewport / content))
        .max(px(20.))
        .min(track.size.height);
    let progress = (-offset).clamp(px(0.), overflow) / overflow;
    let y = track.top() + (track.size.height - height) * progress;
    Some(Bounds::new(
        point(track.left(), y),
        size(track.size.width, height),
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Up,
    Down,
    First,
    Last,
}

/// A person opened a chat from the list.
pub struct Selected;

/// The trash action revealed by a horizontal phone swipe.
pub struct LeaveRequested(pub ChatId);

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
    search_prefix: Pixels,
    search_reveal_requested: bool,
    search_hide_requested: bool,
    /// The focus of the rows, apart from the search field.
    pub(crate) focus: FocusHandle,
    pub(crate) status_focus: FocusHandle,
    /// The row of the keyboard cursor.
    pub(crate) cursor: Option<usize>,
    /// True after a key moved the cursor; a mouse press clears it. The
    /// ring shows only for keyboard use.
    pub(crate) keyboard: bool,
    /// The place of the plus button, for the New menu.
    plus: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub(super) native_search_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    list_focused: bool,
    rows: Rc<Vec<ChatRow>>,
    sizes: Rc<Vec<Size<Pixels>>>,
    sections: Vec<Option<String>>,
    scroll_activity: Rc<Cell<(Pixels, Option<Instant>)>>,
    active: Option<ChatId>,
    pub(crate) menu_target: Option<ChatId>,
    hold_menu: Option<Task<()>>,
    native_rows: Rc<RefCell<Vec<(ChatId, gpui::Hitbox)>>>,
    native_hold: bool,
    swipe: Option<(ChatId, Pixels)>,
    swiping: Option<(ChatId, Pixels)>,
    tapped: Option<(ChatId, Task<()>)>,
    scroll: VirtualListScrollHandle,
    phone_scroll_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The snapshot generation and the chat of the shown rows.
    seen: Option<(u64, Option<ChatId>)>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Selected> for Sidebar {}
impl EventEmitter<LeaveRequested> for Sidebar {}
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
        let search = cx.new(|cx| {
            super::limited::limited(super::limited::MAX_FIELD, window, cx)
                .placeholder("Search")
        });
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
            search_prefix: px(0.),
            search_reveal_requested: false,
            search_hide_requested: true,
            focus: cx.focus_handle(),
            status_focus: cx.focus_handle(),
            cursor: None,
            keyboard: false,
            plus: Rc::default(),
            native_search_bounds: Rc::default(),
            list_focused: false,
            rows: Rc::new(Vec::new()),
            sizes: Rc::new(Vec::new()),
            sections: Vec::new(),
            scroll_activity: Rc::new(Cell::new((px(0.), None))),
            active: None,
            menu_target: None,
            hold_menu: None,
            native_rows: Rc::default(),
            native_hold: false,
            swipe: None,
            swiping: None,
            tapped: None,
            scroll: VirtualListScrollHandle::new(),
            phone_scroll_bounds: Rc::default(),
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
        let rows = if crate::mobile::is_phone(cx) {
            crate::model::chats::phone_chat_rows(state, &filter)
        } else {
            chat_rows(state, &filter)
        };
        let active = state.view_in(self.view).active.clone();
        let moved = active != self.active;
        if filter_changed || moved {
            self.swipe = None;
            self.swiping = None;
            self.tapped = None;
        }
        if self
            .swipe
            .as_ref()
            .is_some_and(|(id, _)| !rows.iter().any(|r| &r.id == id))
        {
            self.swipe = None;
            self.swiping = None;
        }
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
        self.sections = rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                (crate::mobile::is_phone(cx)
                    && (index == 0
                        || rows[index - 1].server != row.server))
                    .then(|| row.server_title.clone())
            })
            .collect();
        self.rows = Rc::new(rows);
        cx.notify();
    }

    pub(super) fn open_first(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.first() {
            let id = row.id.clone();
            self.select(id, cx);
        }
    }

    pub(crate) fn set_menu_target(
        &mut self,
        target: Option<ChatId>,
        cx: &mut Context<Self>,
    ) {
        if target.is_none() {
            self.hold_menu = None;
        }
        self.menu_target = target;
        cx.notify();
    }

    pub(super) fn native_row(
        &mut self,
        at: Point<Pixels>,
        window: &Window,
    ) -> Option<(ChatId, Bounds<Pixels>)> {
        if self.swipe.is_some() || self.swiping.is_some() {
            return None;
        }
        let (id, hitbox) = self
            .native_rows
            .borrow()
            .iter()
            .rev()
            .find(|(id, h)| {
                h.is_hovered_at(at, window)
                    && self.rows.iter().any(|r| &r.id == id)
            })
            .cloned()?;
        self.tapped = None;
        self.hold_menu = None;
        self.native_hold = true;
        Some((id, hitbox.bounds.intersect(&hitbox.content_mask.bounds)))
    }

    pub(super) fn header_menu_bounds(&self) -> Option<Bounds<Pixels>> {
        self.plus.get()
    }

    pub(super) fn native_row_bounds(
        &self,
        id: &str,
        window: &Window,
    ) -> Option<Bounds<Pixels>> {
        if !self.rows.iter().any(|row| row.id == id) {
            return None;
        }
        self.native_rows.borrow().iter().rev().find_map(|(row, hit)| {
            let bounds = hit.bounds.intersect(&hit.content_mask.bounds);
            (row == id
                && bounds.size.width > px(0.)
                && bounds.size.height > px(0.)
                && hit.is_hovered_at(bounds.center(), window))
            .then_some(bounds)
        })
    }

    fn hold_menu(
        &mut self,
        chat: ChatId,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.swipe = None;
        self.menu_target = Some(chat.clone());
        crate::mobile::menu_feedback(cx);
        self.hold_menu = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOLD_FEEDBACK).await;
            let _ = this.update(cx, |list, cx| {
                list.hold_menu = None;
                if list.rows.iter().any(|row| row.id == chat) {
                    list.request_menu(chat, position, cx);
                } else {
                    list.set_menu_target(None, cx);
                }
            });
        }));
        cx.notify();
    }

    pub(crate) fn swipe_open(&self) -> bool {
        self.swipe.is_some()
    }

    pub(crate) fn close_swipe(&mut self, cx: &mut Context<Self>) {
        self.swipe = None;
        self.swiping = None;
        cx.notify();
    }

    fn swipe_row(
        &mut self,
        chat: ChatId,
        event: &gpui::ScrollEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if self
            .rows
            .iter()
            .find(|row| row.id == chat)
            .is_none_or(|row| row.saved)
        {
            self.swipe = None;
            self.swiping = None;
            return false;
        }
        let delta = event.delta.pixel_delta(px(1.));
        if event.touch_phase == gpui::TouchPhase::Started {
            let base = self
                .swipe
                .as_ref()
                .filter(|(id, _)| *id == chat)
                .map_or(px(0.), |(_, offset)| *offset);
            if delta.x.abs() <= delta.y.abs()
                || (delta.x >= px(0.) && base == px(0.))
            {
                self.swipe = None;
                self.swiping = None;
                cx.notify();
                return false;
            }
            self.hold_menu = None;
            self.menu_target = None;
            self.swiping = Some((chat.clone(), base));
        }
        let Some((target, offset)) = &self.swiping else {
            return false;
        };
        if *target != chat {
            return false;
        }
        let offset = (*offset - delta.x).clamp(px(0.), px(72.));
        self.swipe = match event.touch_phase {
            gpui::TouchPhase::Cancelled => None,
            gpui::TouchPhase::Ended => {
                (offset >= px(36.)).then_some((chat.clone(), px(72.)))
            }
            _ => Some((chat.clone(), offset)),
        };
        self.swiping = if matches!(
            event.touch_phase,
            gpui::TouchPhase::Ended | gpui::TouchPhase::Cancelled
        ) {
            None
        } else {
            Some((chat, offset))
        };
        cx.notify();
        true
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
        self.scroll.scroll_to_item(
            next + usize::from(self.search_prefix > px(0.)),
            ScrollStrategy::Center,
        );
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
        self.search_open = true;
        if !cfg!(target_os = "ios") {
            self.search.update(cx, |search, cx| search.focus(window, cx));
        }
    }

    pub(super) fn can_pull_search(&self, y: Pixels) -> bool {
        let bounds = self.phone_scroll_bounds.get();
        self.scroll.offset().y >= -self.search_prefix - px(1.)
            && (bounds.origin.y..bounds.bottom()).contains(&y)
    }

    pub(super) fn reveal_search(&mut self, cx: &mut Context<Self>) {
        self.search_reveal_requested = true;
        self.search_hide_requested = false;
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    pub(crate) fn search_revealed(&self) -> bool {
        self.search_open
            || (!self.search_hide_requested
                && (self.search_reveal_requested
                    || (self.search_prefix > px(0.)
                        && self.scroll.offset().y
                            > -self.search_prefix + px(0.5))))
    }

    pub(crate) fn search_viewport(&self) -> Bounds<Pixels> {
        self.phone_scroll_bounds.get()
    }

    fn measure_scroll_viewport(
        &mut self,
        viewport: Bounds<Pixels>,
        hidden_top: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let changed =
            self.phone_scroll_bounds.replace(viewport) != viewport;
        if changed && hidden_top {
            self.search_hide_requested = true;
        }
        let mut adjust = false;
        if self.search_hide_requested && self.search_prefix > px(0.) {
            adjust = (self.scroll.offset().y + self.search_prefix).abs()
                > px(0.5);
            if adjust {
                self.scroll.set_offset(point(px(0.), -self.search_prefix));
            } else if !changed {
                self.search_hide_requested = false;
            }
        }
        if changed || adjust {
            cx.notify();
        }
        changed || adjust
    }

    pub(crate) fn hide_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_open = false;
        self.search_reveal_requested = false;
        self.search_hide_requested = true;
        self.scroll.set_offset(point(px(0.), -self.search_prefix));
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
        self.search_reveal_requested = false;
        let text = letter.to_string();
        self.search.update(cx, |search, cx| {
            search.set_value(text, window, cx);
            search.focus(window, cx);
        });
        self.refresh(true, cx);
    }

    fn tap(&mut self, id: ChatId, cx: &mut Context<Self>) {
        if self.native_hold {
            return;
        }
        self.cancel_group_auto_open(cx);
        let chat = id.clone();
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TAP_FEEDBACK).await;
            let _ = this.update(cx, |list, cx| {
                if list.rows.iter().any(|row| row.id == chat) {
                    list.select(chat, cx);
                } else {
                    list.tapped = None;
                    cx.notify();
                }
            });
        });
        self.tapped = Some((id, task));
        cx.notify();
    }

    pub(crate) fn select(&mut self, id: ChatId, cx: &mut Context<Self>) {
        self.cancel_group_auto_open(cx);
        self.tapped = None;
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

    fn cancel_group_auto_open(&self, cx: &mut Context<Self>) {
        if crate::mobile::is_phone(cx) {
            self.bridge.update(cx, |bridge, _| {
                bridge.session.state.cancel_group_auto_open(self.view);
            });
        }
    }

    fn row(
        &self,
        index: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = &self.rows[index];
        let swipe_offset = self
            .swipe
            .as_ref()
            .filter(|(id, _)| *id == row.id)
            .map_or(px(0.), |(_, offset)| *offset);
        let theme = cx.theme();
        let phone = crate::mobile::is_phone(cx);
        let active = !phone && self.active.as_ref() == Some(&row.id);
        let tapped =
            self.tapped.as_ref().is_some_and(|(id, _)| *id == row.id);
        let (selected, on_selected) = theme::selected(cx);
        let appearance = &self.bridge.read(cx).session.state.appearance;
        let feedback = selected.opacity(0.26);
        let background = if tapped
            || self.menu_target.as_ref() == Some(&row.id)
        {
            feedback
        } else if active {
            selected
        } else {
            super::appearance::surface(appearance, None, theme.sidebar, cx)
        };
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
        let t = theme::text_tokens(cx);
        let query = self.search.read(cx).value();
        let title = if phone && self.search_open {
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
                .when(phone, |title| title.line_height(t.text_title * 1.2))
                .debug_selector(|| format!("chat-title-{index}"))
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(title),
        );
        if let Some((text, color)) = mark {
            top = top.child(div().text_color(color).child(text));
        }
        if row.unread > 0 {
            top = top.child(
                div()
                    .debug_selector(|| format!("chat-unread-{index}"))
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
        let native_rows = self.native_rows.clone();
        let hold_id = row.id.clone();
        let sidebar = cx.weak_entity();
        let text = div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap_0p5()
            .child(top)
            .when(!phone || !row.preview.is_empty(), |text| {
                text.child(
                    div()
                        .text_size(t.text_body)
                        .when(phone, |preview| {
                            preview.line_height(t.text_body * 1.2)
                        })
                        .debug_selector(|| format!("chat-preview-{index}"))
                        .truncate()
                        .text_color(muted)
                        .child(row.preview.clone()),
                )
            });
        let content = div()
            .id(index)
            .debug_selector(|| format!("chat-row-{index}"))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .h(t.row_height.ceil())
            .px(t.space[2])
            .rounded(t.radius_small)
            .flex()
            .items_center()
            .gap(t.space[2])
            .bg(background)
            .when(active, |row| row.text_color(on_selected))
            .when(phone, |row| row.active(move |style| style.bg(feedback)))
            .child(theme::chat_avatar(
                &row.title,
                &row.id,
                t.avatar_list,
                appearance,
                cx,
            ))
            .child(text)
            .when(phone && index + 1 < self.rows.len(), |row| {
                row.relative().child(
                    div()
                        .debug_selector(|| {
                            format!("chat-separator-{index}")
                        })
                        .absolute()
                        .left(t.space[2] * 2. + t.avatar_list)
                        .right(t.space[2])
                        .bottom_0()
                        .h(px(0.5))
                        .bg(theme::muted_text(cx).opacity(0.18)),
                )
            })
            .when(cursor, |row| row.border_2().border_color(theme.ring))
            .when(phone, |row| {
                row.relative().child(
                    canvas(
                        |bounds, window, _| {
                            window.insert_hitbox(
                                bounds,
                                gpui::HitboxBehavior::Normal,
                            )
                        },
                        move |bounds, hitbox, window, _| {
                            let mut rows = native_rows.borrow_mut();
                            rows.retain(|(id, _)| id != &hold_id);
                            rows.push((hold_id.clone(), hitbox.clone()));
                            drop(rows);
                            let touch_sidebar = sidebar.clone();
                            let touch_hitbox = hitbox.clone();
                            window.on_mouse_event(
                                move |event: &gpui::TouchDragEvent,
                                      phase, window, cx| {
                                    if phase.bubble()
                                        && event.phase == gpui::TouchPhase::Started
                                        && touch_hitbox.is_hovered_at(
                                            event.start_position, window,
                                        )
                                    {
                                        let _ = touch_sidebar.update(cx,
                                            |s, _| s.native_hold = false);
                                    }
                                },
                            );
                            let drag_sidebar = sidebar.clone();
                            let drag_chat = hold_id.clone();
                            let drag_hitbox = hitbox.clone();
                            let original = Bounds::new(
                                bounds.origin
                                    + point(swipe_offset, px(0.)),
                                bounds.size,
                            );
                            window.on_mouse_event(
                                move |event: &gpui::ScrollEvent,
                                      phase,
                                      window,
                                      cx| {
                                    if !phase.bubble() {
                                        let delta = event.delta
                                            .pixel_delta(px(1.));
                                        if event.touch_phase
                                            == gpui::TouchPhase::Started
                                            && delta.y.abs()
                                                > delta.x.abs()
                                            && original
                                                .contains(&event.position)
                                            && drag_hitbox.is_hovered_at(
                                                event.position, window,
                                            )
                                        {
                                            let _ = drag_sidebar
                                                .update(cx, |s, cx| {
                                                    if s.swipe.is_some()
                                                        || s.swiping
                                                            .is_some()
                                                    {
                                                        s.close_swipe(cx);
                                                    }
                                                });
                                        }
                                        return;
                                    }
                                    if window.default_prevented() { return; }
                                    if event.touch_phase == gpui::TouchPhase::Started {
                                        if !original.contains(&event.position) || !drag_hitbox.is_hovered_at(event.position, window) { return; }
                                    } else {
                                        let owned = drag_sidebar.read_with(cx, |s, _| s.swiping.as_ref().is_some_and(|(id, _)| *id == drag_chat)).unwrap_or(false);
                                        if !owned { return; }
                                    }
                                    let claimed = drag_sidebar
                                        .update(cx, |s, cx| {
                                            s.swipe_row(
                                                drag_chat.clone(),
                                                event,
                                                cx,
                                            )
                                        })
                                        .unwrap_or(false);
                                    if claimed {
                                        window.prevent_default();
                                        cx.stop_propagation();
                                    }
                                },
                            );
                            let hitbox = hitbox.clone();
                            let (sidebar, chat) =
                                (sidebar.clone(), hold_id.clone());
                            window.on_mouse_event(
                                move |event: &gpui::LongPressEvent,
                                      phase,
                                      window,
                                      cx| {
                                    if !cfg!(target_os = "ios")
                                        && phase.bubble()
                                        && event.phase
                                            == gpui::TouchPhase::Started
                                        && hitbox.is_hovered_at(
                                            event.position,
                                            window,
                                        )
                                        && !window.default_prevented()
                                    {
                                        window.prevent_default();
                                        cx.stop_propagation();
                                        let _ =
                                            sidebar.update(cx, |s, cx| {
                                                s.hold_menu(
                                                    chat.clone(),
                                                    event.position,
                                                    cx,
                                                );
                                            });
                                    }
                                },
                            );
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
            .on_click(cx.listener(move |this, event, _, cx| {
                if phone && this.swipe.take().is_some() {
                    cx.notify();
                    return;
                }
                if phone && !matches!(event, gpui::ClickEvent::Keyboard(_))
                {
                    this.tap(id.clone(), cx);
                } else {
                    this.select(id.clone(), cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    // Synthesized touch-down belongs to the release.
                    if !window.last_input_was_touch() {
                        this.native_hold = false;
                    }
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
            );
        if !phone || row.saved {
            return content.into_any_element();
        }
        let chat = row.id.clone();
        let state = &self.bridge.read(cx).session.state;
        let found = state.snapshot.chats.iter().find(|c| c.id == chat);
        let blocked =
            found.and_then(crate::model::chat_menu::phone_leave_block);
        let pending = state.leave_pending(&chat) || state.action_pending();
        let label = match found.is_some_and(|chat| chat.restored) {
            true => "Delete from this device",
            false if row.group => "Leave group",
            false => "Delete chat",
        };
        let trash = super::form_button(("chat-trash", index), cx)
            .focus_ring(crate::mobile::focus_visible(window, cx))
            .debug_selector(move || format!("chat-trash-{index}"))
            .danger()
            .icon(
                gpui_component::Icon::default()
                    .data(include_bytes!("../../assets/icons/trash.svg")),
            )
            .tooltip(blocked.unwrap_or(label))
            .accessibility_label(label)
            .disabled(blocked.is_some() || pending)
            .absolute()
            .right_0()
            .top_0()
            .w(px(72.))
            .h_full()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.swipe = None;
                cx.emit(LeaveRequested(chat.clone()));
                cx.notify();
            }));
        div()
            .relative()
            .w_full()
            .h(t.row_height.ceil())
            .overflow_hidden()
            .when(swipe_offset > px(0.), |wrapper| wrapper.child(trash))
            .child(content.relative().left(-swipe_offset))
            .into_any_element()
    }
}

impl Sidebar {
    fn search_list_row(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = theme::text_tokens(cx);
        let place = self.native_search_bounds.clone();
        div()
            .w_full()
            .px(t.space[1])
            .py(t.space[1])
            .child(
                div()
                    .relative()
                    .when(cfg!(target_os = "ios"), |row| row.opacity(0.))
                    .child(
                        Button::new("reveal-list-search")
                            .label("Search chats")
                            .w_full()
                            .h(theme::phone_control_height(cx))
                            .focus_ring(crate::mobile::focus_visible(
                                window, cx,
                            ))
                            .debug_selector(|| {
                                "chat-list-search-reveal".into()
                            })
                            .on_click(cx.listener(
                                |list, _, window, cx| {
                                    list.show_search(window, cx);
                                },
                            )),
                    )
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                place.set(Some(bounds));
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    ),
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
        self.native_rows.borrow_mut().clear();
        self.native_search_bounds.set(None);
        let t = theme::text_tokens(cx);
        let section_height =
            (t.text_title * 1.35 + t.space[2] * 2.).ceil();
        let phone = crate::mobile::is_phone(cx);
        let prefix = phone && !self.search_open;
        let height = if prefix {
            (theme::phone_control_height(cx) + t.space[1] * 2.).ceil()
        } else {
            px(0.)
        };
        if height != self.search_prefix {
            let old = self.search_prefix;
            let y = self.scroll.offset().y;
            let y = if height == px(0.) {
                (y + old).min(px(0.))
            } else if old > px(0.) && y >= -old {
                y * (height / old)
            } else {
                y + old - height
            };
            self.search_prefix = height;
            self.scroll.set_offset(point(px(0.), y));
        }
        if prefix && self.search_reveal_requested {
            self.scroll.set_offset(point(px(0.), px(0.)));
            self.search_reveal_requested = false;
        }
        if prefix && self.search_hide_requested {
            self.scroll.set_offset(point(px(0.), -height));
        }
        let mut sizes: Vec<_> = self
            .sections
            .iter()
            .map(|section| {
                size(
                    px(1.),
                    t.row_height.ceil()
                        + if section.is_some() {
                            section_height
                        } else {
                            px(0.)
                        },
                )
            })
            .collect();
        let viewport = self.phone_scroll_bounds.get().size.height;
        let viewport = if viewport > px(0.) {
            viewport
        } else {
            crate::mobile::content_bounds(window, cx).size.height
        };
        let content =
            sizes.iter().fold(px(0.), |sum, row| sum + row.height);
        let footer = (viewport - content).max(px(0.));
        if prefix {
            sizes.insert(0, size(px(1.), height));
            sizes.push(size(px(1.), footer));
        }
        if self.sizes.as_ref() != &sizes {
            self.sizes = Rc::new(sizes);
        }
        let keyboard_focus = crate::mobile::focus_visible(window, cx);
        self.list_focused =
            self.focus.is_focused(window) && keyboard_focus;
        let theme = cx.theme();
        let list = v_virtual_list(
            cx.entity(),
            "chats",
            self.sizes.clone(),
            move |this, range, window, cx| {
                range
                    .map(|index| {
                        if prefix && index == 0 {
                            return this.search_list_row(window, cx);
                        }
                        let index = index - usize::from(prefix);
                        if index >= this.rows.len() {
                            return div()
                                .w_full()
                                .h(footer)
                                .into_any_element();
                        }
                        let row = this.row(index, window, cx);
                        if let Some(title) = &this.sections[index] {
                            div()
                                .w_full()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .debug_selector(move || {
                                            format!("chat-server-{index}")
                                        })
                                        .h(section_height)
                                        .flex_none()
                                        .px(t.space[2])
                                        .flex()
                                        .items_center()
                                        .text_size(t.text_title)
                                        .font_weight(
                                            gpui::FontWeight::SEMIBOLD,
                                        )
                                        .child(title.clone()),
                                )
                                .child(row)
                                .into_any_element()
                        } else {
                            row
                        }
                    })
                    .collect()
            },
        )
        .track_scroll(&self.scroll);
        let list = if phone {
            ScrollBounce::new("chat-list-bounce", &self.scroll, list)
                .enabled(true)
                .into_any_element()
        } else {
            list.into_any_element()
        };
        let t = theme::text_tokens(cx);
        let state = &self.bridge.read(cx).session.state;
        let progress = phone
            .then(|| crate::model::header::phone_connection(state, None))
            .flatten();
        let (mut dot, online) = match state.online {
            _ if state.has_no_server() => {
                (theme.muted_foreground, "no server")
            }
            Some(true) => (theme.success, "online"),
            Some(false) => (theme.danger, "offline"),
            None => (
                theme.warning,
                if phone { "Connecting…" } else { "connecting" },
            ),
        };
        let busy = progress.as_ref().is_some_and(|hint| hint.connecting());
        if let Some(hint) = &progress {
            dot = if hint.warns() { theme.danger } else { theme.warning };
        }
        let indicator = div()
            .min_w_0()
            .flex_1()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .size(px(if phone { 16. } else { 8. }))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(busy && !cx.reduce_motion(), |el| {
                        el.child(
                            div()
                                .debug_selector(|| {
                                    "app-connection-spinner".into()
                                })
                                .child(
                                    gpui_component::spinner::Spinner::new(
                                    )
                                    .with_size(gpui_component::Size::Small)
                                    .color(dot),
                                ),
                        )
                    })
                    .when(!busy || cx.reduce_motion(), |el| {
                        el.child(div().size(px(8.)).rounded_full().bg(dot))
                    }),
            )
            .child(
                div().min_w_0().flex_1().truncate().child(
                    progress
                        .as_ref()
                        .map(|hint| hint.short_text())
                        .unwrap_or_else(|| online.into()),
                ),
            );
        let indicator = div()
            .min_w_0()
            .flex_1()
            .flex()
            .overflow_hidden()
            .when(progress.is_some(), |el| {
                el.debug_selector(|| "app-connection-progress".into())
            })
            .child(indicator);
        let status = div()
            .id("status")
            .when(phone, |status| {
                status
                    .track_focus(&self.status_focus)
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .when(keyboard_focus, |status| {
                        status.focus_visible(|style| {
                            style.border_color(theme.ring)
                        })
                    })
            })
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .debug_selector(|| "connection-indicator".into())
            .overflow_hidden()
            .text_size(t.text_small)
            .when(phone, |status| status.line_height(t.text_small * 1.35))
            .text_color(theme::muted_text(cx))
            .child(indicator)
            .when(phone, |status| status.flex_1())
            .cursor_pointer()
            .on_click(
                cx.listener(|_, _, _, cx| cx.emit(HeaderPressed::Status)),
            );
        let title = div()
            .id("list-title")
            .debug_selector(|| "chat-list-title".into())
            .when(!phone, |title| title.flex_1())
            .text_size(t.text_title)
            .when(phone, |title| title.line_height(t.text_title * 1.35))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child("Chats")
            .when(phone, |title| {
                title.on_click(cx.listener(|this, _, _, cx| {
                    this.reveal_search(cx);
                }))
            });
        let heading = div()
            .min_w_0()
            .flex_1()
            .flex()
            .items_center()
            .gap_1()
            .child(title)
            .child(status);
        let height = t.header_height;
        let header = div()
            .debug_selector(|| "chat-list-header".into())
            .min_h(height)
            .when(!phone, |header| header.h(height))
            .when(phone, |header| header.py(t.space[0]))
            .flex_none()
            .px(t.space[2])
            .flex()
            .items_center()
            .gap(t.space[1])
            .child(heading)
            .child(
                div()
                    .relative()
                    .debug_selector(|| "new-chat".into())
                    .child(
                        Button::new("new")
                            .focus_ring(keyboard_focus)
                            .ghost()
                            .icon(theme::icon(if phone {
                                theme::Icon::Ellipsis
                            } else {
                                theme::Icon::Plus
                            }))
                            .tooltip("New chat")
                            .when(phone, |button| {
                                button
                                    .size(theme::PHONE_CONTROL_SIZE)
                                    .rounded_full()
                                    .primary()
                                    .accessibility_label("Chat actions")
                                    .disabled(
                                        self.bridge
                                            .read(cx)
                                            .session
                                            .state
                                            .group_creation_pending(),
                                    )
                            })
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
            .bg(super::appearance::surface(
                &self.bridge.read(cx).session.state.appearance,
                None,
                theme.sidebar,
                cx,
            ))
            .when(!phone || !self.search_open, |list| {
                list.child(header)
                    .child(super::sync_status::strip(
                        &self.bridge,
                        self.view,
                        cx,
                    ))
                    .children(super::comeback::status_line(
                        &self.bridge,
                        self.view,
                        cx,
                    ))
                    .children(super::backup::chats_bar(
                        &self.bridge,
                        self.view,
                        cx,
                    ))
            })
            .when(!phone || self.search_open, |list| {
                let row = div()
                    .debug_selector(|| "chat-list-search".into())
                    .when(!phone, |row| row.pb(t.space[1]))
                    .flex()
                    .when(phone, |row| row.items_center())
                    .gap_2()
                    .child(
                        div().flex_1().child(
                            super::form_input(&self.search, cx)
                                .focus_bordered(keyboard_focus),
                        ),
                    )
                    .when(phone, |row| {
                        row.child(
                            super::search::close_button(
                                "close-list-search",
                                true,
                            )
                            .focus_ring(keyboard_focus)
                            .debug_selector(|| "close-list-search".into())
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.hide_search(window, cx)
                                }),
                            ),
                        )
                    });
                let row = if phone && cfg!(target_os = "ios") {
                    let place = self.native_search_bounds.clone();
                    div()
                        .h(theme::phone_control_height(cx))
                        .w_full()
                        .child(
                            canvas(
                                move |bounds, _, _| {
                                    place.set(Some(bounds));
                                },
                                |_, _, _, _| {},
                            )
                            .size_full(),
                        )
                } else {
                    row
                };
                let row = div()
                    .px(if phone { t.space[2] } else { t.space[1] })
                    .child(row);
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
                    .min_h_0()
                    .overflow_hidden()
                    .px(t.space[0])
                    .debug_selector(|| "chat-list-viewport".into())
                    .track_focus(&self.focus)
                    .key_context("ChatList")
                    .relative()
                    .child(list)
                    .when(phone, |list| {
                        let scroll = self.scroll.clone();
                        let view = cx.entity().downgrade();
                        let hidden_top = self.search_prefix > px(0.)
                            && (self.scroll.offset().y
                                + self.search_prefix)
                                .abs()
                                < px(0.5);
                        let color = theme.muted_foreground;
                        let activity = self.scroll_activity.clone();
                        list.child(
                            canvas(
                                move |viewport, window, cx| {
                                    let redraw = view
                                        .update(cx, |list, cx| {
                                            list.measure_scroll_viewport(
                                                viewport, hidden_top, cx,
                                            )
                                        })
                                        .unwrap_or(false);
                                    if redraw {
                                        window.request_animation_frame();
                                    }
                                },
                                move |viewport, _, window, _| {
                                    let now = Instant::now();
                                    let offset = scroll.offset().y;
                                    let (previous, last) = activity.get();
                                    let last = if previous != offset {
                                        activity.set((offset, Some(now)));
                                        Some(now)
                                    } else {
                                        last
                                    };
                                    let opacity =
                                        last.map_or(0., |last| {
                                            scroll_thumb_opacity(
                                                now - last,
                                            )
                                        });
                                    if opacity <= 0. {
                                        return;
                                    }
                                    window.request_animation_frame();
                                    let inset = px(SCROLL_THUMB_INSET);
                                    let track = Bounds::new(
                                        point(
                                            viewport.right() - px(5.),
                                            viewport.top() + inset,
                                        ),
                                        size(
                                            px(3.),
                                            (viewport.size.height
                                                - inset * 2.)
                                                .max(px(0.)),
                                        ),
                                    );
                                    if let Some(thumb) = scroll_thumb(
                                        track,
                                        scroll.bounds().size.height,
                                        scroll.content_size().height,
                                        scroll.offset().y,
                                    ) {
                                        window.paint_quad(
                                            fill(
                                                thumb,
                                                color.opacity(
                                                    0.72 * opacity,
                                                ),
                                            )
                                            .corner_radii(1.5),
                                        );
                                    }
                                },
                            )
                            .absolute()
                            .inset_0(),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn phone_saved_row_cannot_reveal_delete(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::model::fixtures::{chat, state};
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|cx| {
            gpui_component::init(cx);
            cx.set_global(crate::mobile::Mobile::default());
            let mut saved = chat("s", "Saved messages");
            saved.saved = true;
            let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
            b.session.state = state(vec![saved, chat("d", "Normal")]);
            b.session.state.online = Some(true);
            b
        });
        let (sidebar, cx) = cx.add_window_view(|window, cx| {
            Sidebar::new(bridge, ViewId::MAIN, window, cx)
        });
        cx.simulate_resize(size(px(390.), px(700.)));
        cx.run_until_parked();
        sidebar.update(cx, |s, cx| {
            let event = gpui::ScrollEvent {
                delta: gpui::ScrollDelta::Pixels(point(px(-80.), px(0.))),
                touch_phase: gpui::TouchPhase::Started,
                ..Default::default()
            };
            assert!(!s.swipe_row("s".into(), &event, cx));
            assert!(s.swiping.is_none());
            assert!(s.swipe.is_none());
            assert!(s.swipe_row("d".into(), &event, cx));
        });
    }

    #[gpui::test]
    fn vertical_scroll_drops_stale_horizontal_capture(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|cx| {
            gpui_component::init(cx);
            let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
            b.session.state = crate::model::fixtures::state(vec![
                crate::model::fixtures::chat("a", "Ann"),
            ]);
            b
        });
        let (sidebar, cx) = cx.add_window_view(|window, cx| {
            Sidebar::new(bridge, ViewId::MAIN, window, cx)
        });
        sidebar.update(cx, |s, cx| {
            s.swiping = Some(("a".into(), px(40.)));
            let mut event = gpui::ScrollEvent {
                delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-40.))),
                touch_phase: gpui::TouchPhase::Started,
                ..Default::default()
            };
            assert!(!s.swipe_row("a".into(), &event, cx));
            assert!(s.swiping.is_none());
            event.touch_phase = gpui::TouchPhase::Moved;
            assert!(!s.swipe_row("a".into(), &event, cx));
        });
    }

    #[gpui::test]
    fn phone_chat_rows_keep_room_when_system_text_sizes_change(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::mobile::{Mobile, TextSizes};
        use crate::model::fixtures::{chat, state};

        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|cx| {
            gpui_component::init(cx);
            cx.set_global(Mobile::default());
            let mut bridge =
                Bridge::new(dir.path().join("p"), false).unwrap();
            bridge.session.state = state(
                (0..10)
                    .map(|n| chat(&format!("chat-{n}"), "Chat title"))
                    .collect(),
            );
            bridge
        });
        let (sidebar, cx) = cx.add_window_view(|window, cx| {
            Sidebar::new(bridge, ViewId::MAIN, window, cx)
        });
        cx.simulate_resize(size(px(390.), px(700.)));
        cx.run_until_parked();

        for body in [34., 40.] {
            cx.update(|_, cx| {
                cx.set_global(TextSizes {
                    body: px(body),
                    footnote: px(body - 8.),
                    subheadline: px(body - 4.),
                    headline: px(body),
                    accessibility: true,
                });
                cx.refresh_windows();
            });
            sidebar.update(cx, |list, cx| {
                list.move_cursor(Cursor::First, cx);
            });
            cx.run_until_parked();
            let first = cx.debug_bounds("chat-row-0").unwrap();
            let second = cx.debug_bounds("chat-row-1").unwrap();
            assert!(first.size.height > px(64.));
            assert!(
                first.bottom() <= second.top(),
                "large chat rows overlap: {first:?}, {second:?}"
            );
            sidebar.update(cx, |list, cx| {
                list.move_cursor(Cursor::Last, cx);
            });
            cx.run_until_parked();
            let last = cx.debug_bounds("chat-row-9").unwrap();
            let viewport = sidebar
                .read_with(cx, |list, _| list.phone_scroll_bounds.get());
            assert!(
                last.top() >= viewport.top()
                    && last.bottom() <= viewport.bottom() + px(1.),
                "last row is clipped: {last:?}, viewport {viewport:?}"
            );
        }
    }

    #[gpui::test]
    fn phone_chat_rows_separate_compact_titles_and_previews(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::mobile::{Mobile, TextSizes};
        use crate::model::fixtures::{chat, message, state};
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|cx| {
            gpui_component::init(cx);
            cx.set_global(Mobile::default());
            let mut first = chat("a", "First chat");
            first.messages = vec![message("m", "Last message", false)];
            let mut bridge =
                Bridge::new(dir.path().join("p"), false).unwrap();
            bridge.session.state = state(vec![
                first,
                chat("b", "Second chat"),
                chat("c", "Third chat"),
            ]);
            bridge
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            Sidebar::new(bridge, ViewId::MAIN, window, cx)
        });
        cx.simulate_resize(size(px(390.), px(700.)));
        for font in [17., 34., 40.] {
            cx.update(|_, cx| {
                cx.set_global(TextSizes {
                    body: px(font),
                    footnote: px(font - 4.),
                    subheadline: px(font),
                    headline: px(font),
                    accessibility: font > 17.,
                });
                cx.refresh_windows();
            });
            cx.run_until_parked();
            let title = cx.debug_bounds("chat-title-0").unwrap();
            let preview = cx.debug_bounds("chat-preview-0").unwrap();
            let next = cx.debug_bounds("chat-title-1").unwrap();
            let separator = cx
                .debug_bounds("chat-separator-0")
                .expect("separator between chat rows");
            let row = cx.debug_bounds("chat-row-0").unwrap();
            assert!(title.size.height <= px(font * 1.25 + 1.));
            assert!(preview.size.height <= px(font * 1.25 + 1.));
            assert!(preview.top() - title.bottom() <= px(3.));
            assert!(next.top() - preview.bottom() > px(6.));
            assert_eq!(separator.left(), title.left());
            assert!(separator.right() < row.right());
            assert!(separator.size.height <= px(1.));
            assert!(cx.debug_bounds("chat-preview-1").is_none());
            assert!(cx.debug_bounds("chat-separator-2").is_none());
        }
    }

    #[test]
    fn phone_scroll_indicator_fades_after_scroll_stops() {
        assert_eq!(scroll_thumb_opacity(Duration::ZERO), 1.);
        assert_eq!(scroll_thumb_opacity(SCROLL_THUMB_HOLD), 1.);
        let halfway = SCROLL_THUMB_HOLD + SCROLL_THUMB_FADE / 2;
        assert!((scroll_thumb_opacity(halfway) - 0.5).abs() < 0.001);
        let end = SCROLL_THUMB_HOLD + SCROLL_THUMB_FADE;
        assert_eq!(scroll_thumb_opacity(end), 0.);
        assert_eq!(scroll_thumb_opacity(end * 2), 0.);
    }

    #[test]
    fn the_scroll_thumb_tracks_overflow_and_position() {
        let track =
            Bounds::new(point(px(4.), px(10.)), size(px(3.), px(100.)));
        assert!(scroll_thumb(track, px(100.), px(100.), px(0.)).is_none());
        let top = scroll_thumb(track, px(100.), px(400.), px(0.)).unwrap();
        let middle =
            scroll_thumb(track, px(100.), px(400.), px(-150.)).unwrap();
        let end =
            scroll_thumb(track, px(100.), px(400.), px(-320.)).unwrap();
        assert_eq!(top.size.height, px(25.));
        assert_eq!(top.top(), track.top());
        assert_eq!(middle.top(), px(47.5));
        assert_eq!(end.bottom(), track.bottom());
    }
}
