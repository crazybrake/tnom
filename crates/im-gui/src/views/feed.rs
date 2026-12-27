//! The message feed: banners and a virtual list that follows the
//! newest message. Each chat has its own list state, so each chat
//! keeps its scroll place. A right click on a message opens its menu.
use super::onboarding::is_new_profile;
use super::theme::{self, Icon};
use super::{
    buttons, layer, perform_in, perform_quiet_in, popup, sheet, MenuEntry,
    MenuRun,
};
use crate::bridge::Bridge;
use crate::model::banners::{ask_line, banners, AskBar, Banner};
use crate::model::feed::Status;
use crate::model::feed::{
    changed_range, feed_rows_at, phone_feed_rows_at, top_date, Bubble,
    FeedRow,
};
use crate::model::members::{
    access_block, ask_block, chat_balance, chat_registered, member_header,
    member_menu, row as member_row, MemberAction,
};
use crate::model::menu::{
    delete_message_copy, message_actions, MessageAction,
};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    anchored, canvas, deferred, div, point, px, relative, Animation,
    AnimationExt, AnyElement, App, AppContext, Bounds, ClipboardItem,
    Context, DismissEvent, Entity, FocusHandle, Focusable,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    Point, Render, StatefulInteractiveElement, Styled, Subscription,
    WeakEntity, Window,
};
use gpui_component::button::ButtonVariants;
use gpui_component::menu::PopupMenu;
use gpui_component::message_scroller::{
    MessageScroller, MessageScrollerState,
};
use gpui_component::Disableable as _;
use gpui_component::{ActiveTheme, Sizable as _};
use im_app::action::Action;
use im_app::text::request_symbols;
use im_app::view::ViewId;
use im_core::client::{ChatId, MessageId, Setup};
use im_core::group::MemberId;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

/// Feed interactions that the shell handles: keyboard dismissal or
/// a member action in the Info panel.
pub enum FeedEvent {
    DismissKeyboard,
    Member(MemberId, MemberAction),
}

impl gpui::EventEmitter<FeedEvent> for Feed {}

/// How long the date pill stays after the last hand scroll.
pub const DATE_PILL: Duration = Duration::from_secs(2);
/// How long the date pill fades out.
const PILL_FADE: Duration = Duration::from_millis(200);

// The list state and the rows that it shows, for one chat.
struct Place {
    scroller: Entity<MessageScrollerState>,
    rows: Rc<Vec<FeedRow>>,
    _scroll: Subscription,
}

/// In-memory selection handed to the native iOS context menu.
#[derive(Clone)]
pub struct PhoneMessageMenu {
    pub token: u64,
    pub bounds: Bounds<Pixels>,
    pub text: String,
    pub can_delete: bool,
    pub chat_actions: u32,
    pub disabled_actions: u32,
    pub kind: u32,
    pub leave_blocked: bool,
}

type PaintedSenders =
    Rc<RefCell<Vec<(MemberId, MessageId, gpui::Hitbox)>>>;

type PaintedMessages = Rc<RefCell<Vec<(Bubble, gpui::Hitbox)>>>;

pub struct Feed {
    bridge: Entity<Bridge>,
    view: ViewId,
    chat: Option<ChatId>,
    native_covered: bool,
    places: HashMap<ChatId, Place>,
    banners: Vec<Banner>,
    empty: &'static str,
    /// The snapshot generation, marker, and chat of the shown rows.
    seen: Option<(u64, Option<usize>, Option<ChatId>)>,
    /// The message of the open context menu and the click place.
    pub(crate) menu: Option<(Bubble, Point<Pixels>)>,
    popup: Option<Entity<PopupMenu>>,
    painted: PaintedMessages,
    native_menu: Option<(u64, ChatId, Bubble)>,
    painted_senders: PaintedSenders,
    native_member: Option<(super::member_menu::MemberTarget, MessageId)>,
    /// The member menu of a sender name and its place.
    pub(crate) member_menu: Option<(Entity<PopupMenu>, Point<Pixels>)>,
    pub(crate) focus: FocusHandle,
    /// The message of the keyboard cursor.
    pub(crate) cursor: Option<MessageId>,
    cursor_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The message that waits for "Delete for all" to be confirmed.
    pub(crate) confirm: Option<MessageId>,
    /// The query and place of the search hit that the list shows.
    hit: Option<(String, usize)>,
    /// The date pill while a person scrolls, and its fade state.
    pub(crate) pill: Option<String>,
    pill_fading: bool,
    /// Each hand scroll counts up; a timer clears only its own pill.
    pill_count: u64,
    /// Set before the feed itself scrolls the list (a jump, a new
    /// message, an open), so that the next list change shows no date.
    jumping: bool,
    _subscriptions: Vec<Subscription>,
}

/// The search marks of the open chat.
#[derive(Default)]
struct Marks {
    hits: HashMap<MessageId, Vec<(Range<usize>, gpui::HighlightStyle)>>,
    painted: PaintedMessages,
    senders: PaintedSenders,
    current: Option<MessageId>,
    /// The keyboard cursor, while the feed has the focus.
    cursor: Option<MessageId>,
    keyboard_focus: bool,
    /// The bubble at the cursor writes its place here at each frame.
    cursor_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Feed {
    pub fn new(
        bridge: Entity<Bridge>,
        view: ViewId,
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
            view,
            chat: None,
            native_covered: false,
            places: HashMap::new(),
            banners: Vec::new(),
            empty: "",
            seen: None,
            menu: None,
            popup: None,
            painted: Rc::default(),
            native_menu: None,
            painted_senders: Rc::default(),
            native_member: None,
            member_menu: None,
            focus: cx.focus_handle(),
            cursor: None,
            cursor_bounds: Rc::new(Cell::new(None)),
            confirm: None,
            hit: None,
            pill: None,
            pill_fading: false,
            pill_count: 0,
            jumping: false,
            _subscriptions: subscriptions,
        };
        feed.refresh(window, cx);
        feed
    }

    // The worker sends events that do not change the snapshot, such as
    // `Synced` each second; the rows are built again only for a new
    // snapshot, a new marker, or another chat.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_hit(cx);
        let state = &self.bridge.read(cx).session.state;
        let seen = (
            state.generation(),
            state.view_in(self.view).new_marker,
            state.view_in(self.view).active.clone(),
        );
        if self.seen.as_ref() == Some(&seen) {
            return;
        }
        self.seen = Some(seen);
        let Some(chat) = state.active_chat_of(self.view) else {
            self.native_member = None;
            self.painted_senders.borrow_mut().clear();
            self.chat = None;
            self.banners.clear();
            cx.notify();
            return;
        };
        let id = chat.id.clone();
        let previews = state.send_previews(&id);
        let project = if crate::mobile::is_phone(cx) {
            phone_feed_rows_at
        } else {
            feed_rows_at
        };
        let rows = project(
            chat,
            state.view_in(self.view).new_marker,
            previews,
            state.failed_sends(&id),
        );
        self.banners = banners(chat);
        self.empty = if chat.setup == Setup::Pending
            && chat.kind == im_core::group::GroupKind::Group
        {
            "Waiting to be added to the group. A link needs approval by \
             an owner or admin."
        } else if chat.setup == Setup::Pending {
            "Waiting for the other person. An invitation works once."
        } else {
            "No messages yet."
        };
        let marker = rows.iter().position(|r| *r == FeedRow::NewMessages);
        match self.places.get_mut(&id) {
            Some(place) => {
                let show_preview = previews.last().is_some_and(|preview| {
                    !place.rows.last().is_some_and(|row| {
                        matches!(row, FeedRow::Message(bubble) if bubble.id == preview.message.id)
                    })
                });
                if let Some((range, count)) =
                    changed_range(&place.rows, &rows)
                {
                    place.rows = Rc::new(rows);
                    self.jumping = true;
                    place.scroller.update(cx, |scroller, cx| {
                        scroller.splice(range, count, cx);
                        if show_preview {
                            scroller.scroll_to_end(cx);
                        }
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
                    |this, _, window, cx| {
                        this.list_changed(cx);
                        this.scrolled(window, cx)
                    },
                );
                let place = Place {
                    scroller,
                    rows: Rc::new(rows),
                    _scroll: scroll,
                };
                self.places.insert(id.clone(), place);
            }
        }
        if self.chat.as_ref() != Some(&id) {
            self.native_member = None;
            self.painted_senders.borrow_mut().clear();
            self.pill = None;
        }
        self.chat = Some(id);
        self.scrolled(window, cx);
        cx.notify();
    }

    // A new current search hit scrolls the list to its message.
    fn follow_hit(&mut self, cx: &mut Context<Self>) {
        let state = &self.bridge.read(cx).session.state;
        let Some(found) = &state.view_in(self.view).search else {
            self.hit = None;
            return;
        };
        let hit = (found.query.clone(), found.current);
        if self.hit.as_ref() == Some(&hit) {
            return;
        }
        let chat = state.active_chat_of(self.view);
        let message = found.hits.get(found.current).and_then(|h| {
            chat.and_then(|chat| chat.messages.get(h.message))
        });
        let Some(id) = message.map(|m| m.id.clone()) else {
            return;
        };
        self.hit = Some(hit);
        // a jump is not a hand scroll: no date shows.
        self.pill = None;
        let chat = self.chat.as_ref();
        let Some(place) = chat.and_then(|c| self.places.get(c)) else {
            return;
        };
        let index = place.rows.iter().position(
            |row| matches!(row, FeedRow::Message(b) if b.id == id),
        );
        if let Some(index) = index {
            self.jumping = true;
            place.scroller.update(cx, |scroller, cx| {
                scroller.scroll_to_item(index, cx);
            });
        }
        cx.notify();
    }

    fn marks(&self, cx: &App) -> Marks {
        let state = &self.bridge.read(cx).session.state;
        let (Some(found), Some(chat)) = (
            &state.view_in(self.view).search,
            state.active_chat_of(self.view),
        ) else {
            return Marks::default();
        };
        let id = |index: usize| {
            chat.messages.get(index).map(|message| message.id.clone())
        };
        let mut hits = HashMap::new();
        let mut index = 0;
        for group in found.hits.chunk_by(|a, b| a.message == b.message) {
            if let Some(message) = chat.messages.get(group[0].message) {
                let marks: Vec<_> = group
                    .iter()
                    .enumerate()
                    .map(|(i, hit)| (*hit, index + i == found.current))
                    .collect();
                let (_, ranges) = super::search::matched_text(
                    &message.text,
                    &marks,
                    false,
                );
                hits.insert(message.id.clone(), ranges);
            }
            index += group.len();
        }
        Marks {
            hits,
            current: found
                .hits
                .get(found.current)
                .and_then(|h| id(h.message)),
            cursor: None,
            keyboard_focus: false,
            cursor_bounds: Rc::default(),
            painted: Rc::default(),
            senders: Rc::default(),
        }
    }

    pub(crate) fn native_prepare(
        &mut self,
        at: Point<Pixels>,
        window: &Window,
        cx: &App,
    ) -> Option<PhoneMessageMenu> {
        if !crate::mobile::is_phone(cx)
            || self.has_menu()
            || self.has_dialog()
            || !crate::mobile::content_bounds(window, cx).contains(&at)
        {
            return None;
        }
        let state = &self.bridge.read(cx).session.state;
        let chat = state.active_chat_of(self.view)?;
        let (bubble, bounds) = self
            .painted
            .borrow()
            .iter()
            .rev()
            .find(|(_, hitbox)| hitbox.is_hovered_at(at, window))
            .cloned()?;
        if self.chat.as_ref() != Some(&chat.id) {
            return None;
        }
        let current = chat
            .messages
            .iter()
            .chain(
                state.send_previews(&chat.id).iter().map(|s| &s.message),
            )
            .chain(state.failed_sends(&chat.id).iter().map(|s| &s.message))
            .find(|m| m.id == bubble.id && !m.deleted)?;
        if crate::model::feed::show_text(&current.text) != bubble.text {
            return None;
        }
        let token = crate::mobile::native_menu_token();
        let can_delete = message_actions(chat, &bubble)
            .contains(&MessageAction::DeleteForAll);
        self.native_menu = Some((token, chat.id.clone(), bubble.clone()));
        Some(PhoneMessageMenu {
            token,
            bounds: bounds.bounds.intersect(&bounds.content_mask.bounds),
            text: bubble.text,
            can_delete,
            chat_actions: 0,
            disabled_actions: 0,
            kind: if chat.saved { 4 } else { 0 },
            leave_blocked: false,
        })
    }

    pub(crate) fn native_valid(&self, token: u64, cx: &App) -> bool {
        let Some((current, chat_id, bubble)) = &self.native_menu else {
            return false;
        };
        if token != *current {
            return false;
        }
        let state = &self.bridge.read(cx).session.state;
        state.active_chat_of(self.view).is_some_and(|chat| {
            chat.id == *chat_id
                && chat
                    .messages
                    .iter()
                    .chain(
                        state
                            .send_previews(&chat.id)
                            .iter()
                            .map(|s| &s.message),
                    )
                    .chain(
                        state
                            .failed_sends(&chat.id)
                            .iter()
                            .map(|s| &s.message),
                    )
                    .any(|m| {
                        m.id == bubble.id
                            && !m.deleted
                            && crate::model::feed::show_text(&m.text)
                                == bubble.text
                    })
        })
    }

    pub(crate) fn native_action(
        &mut self,
        token: u64,
        action: u32,
        cx: &mut Context<Self>,
    ) -> bool {
        if action == 0 {
            if self.native_menu.as_ref().is_some_and(|m| m.0 == token) {
                self.native_menu = None;
                return true;
            }
            return false;
        }
        if !self.native_valid(token, cx) {
            return false;
        }
        let (_, _, bubble) = self.native_menu.take().unwrap();
        let action = match action {
            1 => MessageAction::Copy,
            2 => MessageAction::DeleteForAll,
            _ => return false,
        };
        let state = &self.bridge.read(cx).session.state;
        if !state.active_chat_of(self.view).is_some_and(|chat| {
            message_actions(chat, &bubble).contains(&action)
        }) {
            return false;
        }
        self.menu = Some((bubble, point(px(0.), px(0.))));
        self.choose(action, cx);
        true
    }

    pub(crate) fn open_menu(
        &mut self,
        bubble: Bubble,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = Some((bubble, position));
        // a deleted message has no action: no empty menu shows.
        if self.menu_actions(cx).is_empty() {
            self.menu = None;
            return;
        }
        let saved = crate::mobile::is_phone(cx)
            && self
                .bridge
                .read(cx)
                .session
                .state
                .active_chat_of(self.view)
                .is_some_and(|chat| chat.saved);
        let feed = cx.weak_entity();
        let entries = self
            .menu_actions(cx)
            .into_iter()
            .map(|action| {
                let feed = feed.clone();
                MenuEntry::Item(
                    action.label_for(saved),
                    Rc::new(move |_, cx| {
                        let _ = feed.update(cx, |feed, cx| {
                            feed.choose(action, cx)
                        });
                    }),
                )
            })
            .collect();
        let popup = popup(entries, window, cx);
        self._subscriptions.push(
            cx.subscribe(&popup, |this, _, _: &DismissEvent, cx| {
                this.close_menu(cx)
            }),
        );
        popup.focus_handle(cx).focus(window, cx);
        self.popup = Some(popup);
        cx.notify();
    }

    pub(crate) fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        self.popup = None;
        self.member_menu = None;
        cx.notify();
    }

    pub(crate) fn has_menu(&self) -> bool {
        self.menu.is_some() || self.member_menu.is_some()
    }

    /// The menu of a sender name: a header with the names, then the
    /// items of the member menu of Info.
    pub(crate) fn native_member_identity(
        &self,
        token: u64,
    ) -> Option<MemberId> {
        self.native_member
            .as_ref()
            .map(|(t, _)| t)
            .filter(|t| t.snapshot.token == token)
            .map(|t| t.member.clone())
    }

    pub(crate) fn has_native_member_token(&self, token: u64) -> bool {
        self.native_member
            .as_ref()
            .is_some_and(|(t, _)| t.snapshot.token == token)
    }

    pub(crate) fn native_member_snapshot(
        &self,
        token: u64,
        _window: &Window,
        cx: &App,
    ) -> Option<PhoneMessageMenu> {
        let (target, source) = self.native_member.as_ref()?;
        if target.snapshot.token != token
            || !target
                .valid(&self.bridge.read(cx).session.state, self.view)
            || !self.painted_senders.borrow().iter().any(|(id, msg, h)| {
                *id == target.member
                    && msg == source
                    && h.bounds.intersect(&h.content_mask.bounds)
                        == target.snapshot.bounds
            })
        {
            return None;
        }
        Some(target.snapshot.clone())
    }

    pub(crate) fn native_member_action(
        &mut self,
        token: u64,
        action: u32,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.has_native_member_token(token) {
            return false;
        }
        if action == 0 {
            self.native_member = None;
            return true;
        }
        let (target, _) = self.native_member.as_ref().unwrap();
        let Some(action) = target.action(
            action,
            &self.bridge.read(cx).session.state,
            self.view,
        ) else {
            return false;
        };
        let (target, _) = self.native_member.take().unwrap();
        cx.emit(FeedEvent::Member(target.member, action));
        true
    }

    pub(crate) fn open_member_menu(
        &mut self,
        member: MemberId,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::mobile::native_member_menus(cx) {
            let hit = self
                .painted_senders
                .borrow()
                .iter()
                .find(|(id, _, hit)| {
                    *id == member && hit.is_hovered_at(position, window)
                })
                .map(|(_, source, hit)| {
                    (
                        source.clone(),
                        hit.bounds.intersect(&hit.content_mask.bounds),
                    )
                });
            if let Some((source, bounds)) = hit {
                let state = &self.bridge.read(cx).session.state;
                if let Some(target) = super::member_menu::MemberTarget::new(
                    state, self.view, member, bounds,
                ) {
                    let token = target.snapshot.token;
                    self.native_member = Some((target, source));
                    crate::mobile::present_member_menu(token, cx);
                }
            }
            return;
        }
        let state = &self.bridge.read(cx).session.state;
        let Some(chat) = state.active_chat_of(self.view) else {
            return;
        };
        let Some(found) = chat.members.iter().find(|m| m.id == member)
        else {
            return;
        };
        let member_row = member_row(found);
        let actions = member_menu(chat, &member_row);
        if actions.is_empty() {
            return;
        }
        let balance = chat_balance(&state.snapshot.gateways, chat);
        let registered = chat_registered(&state.snapshot.gateways, chat);
        let blocks: Vec<_> = actions
            .iter()
            .map(|action| {
                access_block(&member_row, *action, balance, registered)
            })
            .collect();
        let feed = cx.weak_entity();
        let mut entries: Vec<MenuEntry> = member_header(found)
            .into_iter()
            .map(MenuEntry::Label)
            .collect();
        entries.push(MenuEntry::Separator);
        entries.extend(actions.into_iter().zip(blocks).map(
            |(action, block)| {
                if let Some(reason) = block {
                    return MenuEntry::Label(format!(
                        "{} ({reason})",
                        action.label()
                    ));
                }
                let (feed, member) = (feed.clone(), member.clone());
                MenuEntry::Item(
                    action.label(),
                    Rc::new(move |_: &mut Window, cx: &mut App| {
                        let member = member.clone();
                        let _ = feed.update(cx, |feed, cx| {
                            feed.close_menu(cx);
                            cx.emit(FeedEvent::Member(member, action));
                        });
                    }) as MenuRun,
                )
            },
        ));
        let popup = popup(entries, window, cx);
        self._subscriptions.push(
            cx.subscribe(&popup, |this, _, _: &DismissEvent, cx| {
                this.close_menu(cx)
            }),
        );
        popup.focus_handle(cx).focus(window, cx);
        self.member_menu = Some((popup, position));
        cx.notify();
    }

    pub(crate) fn has_dialog(&self) -> bool {
        self.confirm.is_some()
    }

    fn message_ids(&self) -> Vec<MessageId> {
        let chat = self.chat.as_ref();
        let Some(place) = chat.and_then(|c| self.places.get(c)) else {
            return Vec::new();
        };
        place
            .rows
            .iter()
            .filter_map(|row| match row {
                FeedRow::Message(bubble) => Some(bubble.id.clone()),
                _ => None,
            })
            .collect()
    }

    /// Moves the keyboard cursor one message up or down. The first
    /// step starts at the newest message.
    pub(crate) fn step(&mut self, up: bool, cx: &mut Context<Self>) {
        let ids = self.message_ids();
        let Some(last) = ids.len().checked_sub(1) else {
            return;
        };
        let at = self
            .cursor
            .as_ref()
            .and_then(|id| ids.iter().position(|other| other == id));
        let next = match (at, up) {
            (None, _) => last,
            (Some(at), true) => at.saturating_sub(1),
            (Some(at), false) => (at + 1).min(last),
        };
        let id = ids[next].clone();
        self.scroll_to(&id, cx);
        self.cursor = Some(id);
        cx.notify();
    }

    fn scroll_to(&mut self, id: &MessageId, cx: &mut Context<Self>) {
        let chat = self.chat.as_ref();
        let Some(place) = chat.and_then(|c| self.places.get(c)) else {
            return;
        };
        let index = place.rows.iter().position(
            |row| matches!(row, FeedRow::Message(b) if &b.id == id),
        );
        if let Some(index) = index {
            self.jumping = true;
            place.scroller.update(cx, |scroller, cx| {
                scroller.scroll_to_item(index, cx);
            });
        }
    }

    /// Opens the menu of the message at the keyboard cursor.
    pub(crate) fn open_cursor_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chat = self.chat.as_ref();
        let place = chat.and_then(|c| self.places.get(c));
        let bubble = place.and_then(|place| {
            place.rows.iter().find_map(|row| match row {
                FeedRow::Message(b)
                    if Some(&b.id) == self.cursor.as_ref() =>
                {
                    Some(b.clone())
                }
                _ => None,
            })
        });
        if let Some(bubble) = bubble {
            // under the message: the bubble at the cursor keeps its
            // place at each frame.
            let at = self
                .cursor_bounds
                .get()
                .map_or(point(px(48.), px(96.)), |b| b.bottom_left());
            self.open_menu(bubble, at, window, cx);
        }
    }

    /// The menu items of the message with the open menu.
    pub(crate) fn menu_actions(&self, cx: &App) -> Vec<MessageAction> {
        let state = &self.bridge.read(cx).session.state;
        match (&self.menu, state.active_chat_of(self.view)) {
            (Some((bubble, _)), Some(chat)) => {
                message_actions(chat, bubble)
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn choose(
        &mut self,
        action: MessageAction,
        cx: &mut Context<Self>,
    ) {
        self.popup = None;
        let Some((bubble, _)) = self.menu.take() else {
            return;
        };
        match action {
            MessageAction::Copy => cx.write_to_clipboard(
                ClipboardItem::new_string(bubble.text),
            ),
            MessageAction::DeleteForAll => self.confirm = Some(bubble.id),
        }
        cx.notify();
    }

    pub(crate) fn confirm_delete(
        &mut self,
        yes: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.confirm.take() {
            if yes {
                perform_in(
                    &self.bridge,
                    self.view,
                    Action::DeleteMessage(id),
                    cx,
                );
            }
        }
        cx.notify();
    }

    fn menu_element(
        &self,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        let (popup, position) = match (&self.menu, &self.member_menu) {
            (_, Some((popup, at))) => (popup.clone(), at),
            (Some((_, at)), None) => (self.popup.clone()?, at),
            (None, None) => return None,
        };
        if crate::mobile::is_phone(cx) {
            return Some(super::phone_context_layer(popup, window, cx));
        }
        let menu =
            anchored().position(*position).snap_to_window().child(popup);
        Some(deferred(menu).into_any_element())
    }

    fn confirm_element(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.confirm.as_ref()?;
        let muted = cx.theme().muted_foreground;
        let saved = crate::mobile::is_phone(cx)
            && self
                .bridge
                .read(cx)
                .session
                .state
                .active_chat_of(self.view)
                .is_some_and(|chat| chat.saved);
        let (title, explanation, label) = delete_message_copy(saved);
        let card = sheet(title, cx)
            .debug_selector(|| "message-delete-sheet".into())
            .child(div().text_sm().text_color(muted).child(explanation))
            .child(
                buttons(cx)
                    .child(
                        super::form_button("keep", cx)
                            .label("Cancel")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.confirm_delete(false, cx)
                            })),
                    )
                    .child(
                        super::form_button("delete", cx)
                            .danger()
                            .label(label)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.confirm_delete(true, cx)
                            })),
                    ),
            );
        Some(if crate::mobile::is_phone(cx) {
            super::window_layer(card, window, cx)
        } else {
            layer(card, cx).into_any_element()
        })
    }

    /// The list state changed. A change that the feed made itself (a
    /// jump, a new message) hides the date; any other is a hand scroll.
    fn list_changed(&mut self, cx: &mut Context<Self>) {
        // the Newest button of the list jumps to the end and follows
        // the tail: a jump, not a hand scroll.
        let following = self
            .chat
            .as_ref()
            .and_then(|c| self.places.get(c))
            .is_some_and(|p| p.scroller.read(cx).is_following_tail());
        if std::mem::take(&mut self.jumping) || following {
            self.pill = None;
            cx.notify();
        } else {
            self.hand_scrolled(cx);
        }
    }

    /// A scroll by hand: the pill shows the date of the top row and goes
    /// `DATE_PILL` after the last scroll.
    fn hand_scrolled(&mut self, cx: &mut Context<Self>) {
        let chat = self.chat.as_ref();
        let Some(place) = chat.and_then(|c| self.places.get(c)) else {
            return;
        };
        let top = place.scroller.read(cx).logical_scroll_top().item_ix;
        self.pill = top_date(&place.rows, top);
        self.pill_fading = false;
        self.pill_count += 1;
        let count = self.pill_count;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DATE_PILL).await;
            let _ = this.update(cx, |feed, cx| {
                if feed.pill_count == count {
                    feed.pill_fading = true;
                    cx.notify();
                }
            });
            cx.background_executor().timer(PILL_FADE).await;
            let _ = this.update(cx, |feed, cx| {
                if feed.pill_count == count {
                    feed.pill = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn pill_element(&self, cx: &App) -> Option<AnyElement> {
        let date = self.pill.as_ref()?;
        let t = theme::text_tokens(cx);
        let pill = div()
            .debug_selector(|| "date-pill".into())
            .px(t.space[2])
            .py_0p5()
            .rounded_full()
            .bg(cx.theme().muted)
            .text_size(t.text_small)
            .text_color(theme::muted_text(cx))
            .shadow_sm()
            .child(date.clone());
        let pill = if self.pill_fading {
            pill.with_animation(
                ("date-pill", self.pill_count),
                Animation::new(PILL_FADE),
                |pill, delta| pill.opacity(1. - delta),
            )
            .into_any_element()
        } else {
            pill.into_any_element()
        };
        Some(
            div()
                .absolute()
                .top(t.space[1])
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(pill)
                .into_any_element(),
        )
    }

    pub(crate) fn cover_native(
        &mut self,
        covered: bool,
        cx: &mut Context<Self>,
    ) {
        self.native_covered = covered;
        cx.notify();
    }

    pub(crate) fn read_after_native(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scrolled(window, cx);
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
        let view = self.view;
        let reading =
            bottom && window.is_window_active() && !self.native_covered;
        self.bridge.update(cx, |bridge, _| {
            if let Some(state) = bridge.session.state.view_mut_of(view) {
                state.at_bottom = bottom;
                state.reading = reading;
            }
        });
        if reading {
            perform_quiet_in(
                &self.bridge,
                self.view,
                Action::MarkRead,
                cx,
            );
        }
    }
}

fn status(status: Status) -> Option<Icon> {
    match status {
        Status::None | Status::Pending | Status::Failed => None,
        Status::Clock => Some(Icon::Clock),
        Status::One => Some(Icon::Check),
        Status::Two => Some(Icon::CheckCheck),
    }
}

fn bubble(
    bubble: &Bubble,
    marks: &Marks,
    feed: &WeakEntity<Feed>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let t = theme::text_tokens(cx);
    let (background, color) = if bubble.outgoing {
        (theme::bubble_out(cx), theme.primary_foreground)
    } else {
        (theme::bubble_in(cx), theme.secondary_foreground)
    };
    let mut body = div()
        .debug_selector(|| {
            if bubble.status == Status::Pending {
                "send-preview-bubble".into()
            } else {
                format!("bubble-{}", bubble.id)
            }
        })
        .max_w(t.bubble_width)
        .min_w_0()
        .px(t.space[2])
        .py(t.space[1] * 0.75)
        .rounded(t.radius_bubble)
        .text_size(t.text_body)
        .bg(background)
        .text_color(color)
        .flex()
        .flex_col();
    if let Some(sender) =
        bubble.sender.as_ref().filter(|_| bubble.first_of_group)
    {
        // one line for both names, each with an ellipsis. the hint gives
        // way first; it keeps some letters, and the mark of a name that
        // another member uses is first in it.
        let mut name = div()
            .flex()
            .items_end()
            .gap_x_1()
            .text_size(t.text_sender)
            .text_color(theme.link)
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(
                div()
                    .debug_selector(|| {
                        format!("sender-name-{}", bubble.id)
                    })
                    .min_w_0()
                    .truncate()
                    .child(sender.clone()),
            );
        // a click on the name of a known member opens its menu.
        if let Some(member) = bubble.member.clone() {
            if crate::mobile::is_phone(cx) {
                let (senders, id, source) = (
                    marks.senders.clone(),
                    member.clone(),
                    bubble.id.clone(),
                );
                name = name.relative().child(
                    canvas(
                        |bounds, window, _| {
                            window.insert_hitbox(
                                bounds,
                                gpui::HitboxBehavior::Normal,
                            )
                        },
                        move |_, hitbox, _, _| {
                            let mut names = senders.borrow_mut();
                            names.retain(|(_, msg, _)| msg != &source);
                            names.push((
                                id.clone(),
                                source.clone(),
                                hitbox,
                            ));
                        },
                    )
                    .absolute()
                    .inset_0(),
                );
            }
            let feed = feed.clone();
            name = name
                .debug_selector(|| format!("sender-{}", bubble.id))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    move |event, window, cx| {
                        cx.stop_propagation();
                        let member = member.clone();
                        let _ = feed.update(cx, |feed, cx| {
                            feed.open_member_menu(
                                member,
                                event.position,
                                window,
                                cx,
                            )
                        });
                    },
                );
        }
        if let Some(hint) = &bubble.hint {
            let long = match hint {
                super::NameHint::You => false,
                super::NameHint::Own { name, .. } => {
                    name.chars().count() > 8
                }
            };
            name = name.child(
                super::name_hint(hint, t.text_sender, cx)
                    .truncate()
                    .flex_shrink(1e6)
                    .when(long, |hint| hint.min_w(t.text_small * 6.))
                    .debug_selector(|| {
                        format!("sender-hint-{}", bubble.id)
                    }),
            );
        }
        body = body.child(name);
    }
    // min_w_0 lets the text wrap when the chat is narrower than the
    // bubble: a flex item is never smaller than its text by default.
    let match_ranges = marks.hits.get(&bubble.id);
    let displayed = match match_ranges {
        Some(highlights) if !bubble.deleted => {
            gpui::StyledText::new(bubble.text.clone())
                .with_highlights(highlights.clone())
                .into_any_element()
        }
        _ => bubble.text.clone().into_any_element(),
    };
    let mut text = div()
        .debug_selector(|| format!("bubble-text-{}", bubble.id))
        .flex_1()
        .min_w_0()
        .child(displayed);
    if bubble.deleted {
        text = text.italic().opacity(0.7);
    }
    let at_cursor = marks.cursor.as_ref() == Some(&bubble.id);
    let mut details = div()
        .debug_selector(|| format!("bubble-details-{}", bubble.id))
        .flex_none()
        .flex()
        .items_end()
        .gap_2()
        .child(
            div()
                .flex_none()
                .text_size(t.text_small)
                .opacity(0.7)
                .child(bubble.time.clone()),
        );
    if bubble.status == Status::Failed {
        details = details.child(
            div()
                .id(gpui::SharedString::from(format!(
                    "send-error-{}",
                    bubble.id
                )))
                .debug_selector(|| "message-send-failed".into())
                .aria_label("Send failed")
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .size(px(16.).max(t.text_small * 1.25))
                .bg(theme.danger)
                .text_color(theme.background)
                .text_size(t.text_small)
                .child("!"),
        );
    } else if let Some(mark) = status(bubble.status) {
        details = details.child(
            div()
                .flex_none()
                .opacity(0.8)
                .child(theme::icon(mark).size(t.text_small)),
        );
    }
    let large = cx
        .try_global::<crate::mobile::TextSizes>()
        .is_some_and(|sizes| sizes.accessibility);
    body = if large {
        body.child(text.flex_none()).child(details.justify_end())
    } else {
        body.child(
            div()
                .flex()
                .items_end()
                .flex_wrap()
                .gap_x_2()
                .min_w_0()
                .child(text.flex_none().max_w_full())
                .child(details.ml_auto()),
        )
    };
    if at_cursor
        && marks.keyboard_focus
        && !(crate::mobile::is_phone(cx) && match_ranges.is_some())
    {
        body = body.border_2().border_color(theme.ring);
    } else if marks.current.as_ref() == Some(&bubble.id) {
        body = body.border_2().border_color(theme.warning);
    } else if match_ranges.is_some() {
        body = body.border_1().border_color(theme.warning.opacity(0.6));
    }
    if at_cursor {
        let place = marks.cursor_bounds.clone();
        body = body.relative().child(
            canvas(
                move |bounds, _, _| place.set(Some(bounds)),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        );
    }
    if crate::mobile::is_phone(cx) && !bubble.deleted {
        let painted = marks.painted.clone();
        let shown = bubble.clone();
        body = body.relative().child(
            canvas(
                |bounds, window, _| {
                    window.insert_hitbox(
                        bounds,
                        gpui::HitboxBehavior::Normal,
                    )
                },
                move |_, hitbox, _, _| {
                    let mut painted = painted.borrow_mut();
                    painted.retain(|(b, _)| b.id != shown.id);
                    painted.push((shown.clone(), hitbox));
                },
            )
            .absolute()
            .inset_0(),
        );
    }
    let (pressed, id) = (feed.clone(), bubble.id.clone());
    body = body.on_mouse_down(MouseButton::Left, move |_, _, cx| {
        let id = id.clone();
        let _ = pressed.update(cx, |feed, cx| {
            feed.cursor = Some(id);
            cx.notify();
        });
    });
    if crate::mobile::is_phone(cx)
        && !bubble.deleted
        && !cfg!(target_os = "ios")
    {
        let (target, shown) = (feed.clone(), bubble.clone());
        body = body.relative().child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let (target, shown) = (target.clone(), shown.clone());
                    window.on_mouse_event(
                        move |event: &gpui::LongPressEvent,
                              phase,
                              window,
                              cx| {
                            if phase.bubble()
                                && event.phase == gpui::TouchPhase::Started
                                && bounds.contains(&event.position)
                                && !window.default_prevented()
                            {
                                window.dismiss_virtual_keyboard();
                                window.prevent_default();
                                cx.stop_propagation();
                                let shown = shown.clone();
                                let _ = target.update(cx, |feed, cx| {
                                    feed.open_menu(
                                        shown,
                                        event.position,
                                        window,
                                        cx,
                                    )
                                });
                            }
                        },
                    );
                },
            )
            .absolute()
            .inset_0(),
        );
    }

    let (feed, shown) = (feed.clone(), bubble.clone());
    body = body.on_mouse_down(
        MouseButton::Right,
        move |event, window, cx| {
            let shown = shown.clone();
            let _ = feed.update(cx, |feed, cx| {
                feed.open_menu(shown, event.position, window, cx)
            });
        },
    );
    let gap = if bubble.first_of_group { t.space[1] } else { px(1.) };
    let row = div().group("bubble").w_full().flex().px_4().pt(gap);
    let row = if bubble.outgoing { row.justify_end() } else { row };
    let lane = div().flex().min_w_0().max_w(relative(0.85));
    let lane = if bubble.outgoing { lane.justify_end() } else { lane };
    row.child(lane.child(body)).into_any_element()
}

fn day_row(date: &str, cx: &App) -> AnyElement {
    let t = theme::text_tokens(cx);
    div()
        .w_full()
        .py(t.space[1])
        .flex()
        .justify_center()
        .child(
            div()
                .px(t.space[2])
                .py_0p5()
                .rounded_full()
                .bg(cx.theme().muted)
                .text_size(t.text_small)
                .text_color(theme::muted_text(cx))
                .child(date.to_owned()),
        )
        .into_any_element()
}

// a group change: grey text in the center, as a date row but with no
// pill.
fn event_row(text: &str, cx: &App) -> AnyElement {
    let t = theme::text_tokens(cx);
    div()
        .w_full()
        .py(t.space[1])
        .px_4()
        .flex()
        .justify_center()
        .text_size(t.text_small)
        .text_color(theme::muted_text(cx))
        .child(text.to_owned())
        .into_any_element()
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

fn row(
    rows: &[FeedRow],
    index: usize,
    marks: &Marks,
    feed: &WeakEntity<Feed>,
    cx: &App,
) -> AnyElement {
    match rows.get(index) {
        Some(FeedRow::Message(b)) => bubble(b, marks, feed, cx),
        Some(FeedRow::NewMessages) => new_messages(cx),
        Some(FeedRow::Day(date)) => day_row(date, cx),
        Some(FeedRow::Event(text)) => event_row(text, cx),
        None => div().into_any_element(),
    }
}

// The "not verified" and "identity changed" banners open the
// verification sheet on a click.
fn banner_row(
    banner: Banner,
    bridge: &Entity<Bridge>,
    view: ViewId,
    cx: &App,
) -> AnyElement {
    if let Banner::Ask(index, bar) = banner {
        return ask_row(index, bar, bridge, view, cx);
    }
    let theme = cx.theme();
    let color =
        if banner.is_error() { theme.danger } else { theme.warning };
    // the yellow of a warning is hard to read on its own tint
    let ink = if banner.is_error() { color } else { theme.foreground };
    let text = match banner {
        Banner::RequestCode(code) => {
            format!("{} {}", banner.text(), request_symbols(&code))
        }
        Banner::Return => {
            let state = &bridge.read(cx).session.state;
            let chat = state.active_chat_of(view);
            let line = chat.and_then(im_app::recovery::return_line);
            line.unwrap_or_default()
        }
        _ => banner.text().to_owned(),
    };
    let row = div()
        .when(banner == Banner::Return, |row| {
            row.debug_selector(|| "return-line".into())
        })
        .px_4()
        .py_1()
        .text_sm()
        .bg(color.opacity(0.15))
        .text_color(ink)
        .child(text);
    if !matches!(banner, Banner::Unverified | Banner::KeyChanged) {
        return row.into_any_element();
    }
    let bridge = bridge.clone();
    row.cursor_pointer()
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            perform_in(&bridge, view, Action::ShowVerify(None), cx)
        })
        .into_any_element()
}

// The bar of an ask: the text and its buttons. The buttons name the
// ask by its ID, so that a new ask cannot take the answer.
fn ask_row(
    index: usize,
    bar: AskBar,
    bridge: &Entity<Bridge>,
    view: ViewId,
    cx: &App,
) -> AnyElement {
    let state = &bridge.read(cx).session.state;
    let Some(chat) = state.active_chat_of(view) else {
        return div().into_any_element();
    };
    let Some(ask) = chat.asks.get(index) else {
        return div().into_any_element();
    };
    let (text, id) = (ask_line(chat, index, bar), ask.id.clone());
    let theme = cx.theme();
    let color = theme.warning;
    let button = |name: &'static str,
                  label: &'static str,
                  make: Box<dyn Fn() -> Action>| {
        let bridge = bridge.clone();
        super::form_button(name, cx).small().label(label).on_click(
            move |_, _, cx| perform_in(&bridge, view, make(), cx),
        )
    };
    let answer = |id: im_wire::Token, accept: bool| {
        Box::new(move || Action::AnswerAskOf(id.clone(), accept))
            as Box<dyn Fn() -> Action>
    };
    let mut row = div()
        .id(format!("ask-bar-{index}"))
        .flex()
        // In a narrow window the reason and the buttons go under the text.
        .flex_wrap()
        .items_center()
        .gap_2()
        .px_4()
        .py_1()
        .text_sm()
        .bg(color.opacity(0.15))
        .text_color(color)
        .child(
            div()
                .debug_selector(|| "ask-text".into())
                .flex_1()
                .min_w(px(180.))
                .child(text),
        );
    match bar {
        AskBar::Asked | AskBar::Offered => {
            let no = if bar == AskBar::Asked { "Refuse" } else { "No" };
            let registered =
                chat_registered(&state.snapshot.gateways, chat);
            let asked = bar == AskBar::Asked;
            let off = ask_block(asked, registered)
                .map(str::to_owned)
                .or_else(|| {
                    asked.then(|| {
                        im_app::text::accept_problem(&state.snapshot, chat)
                    })?
                });
            let accept =
                button("ask-accept", "Accept", answer(id.clone(), true));
            row = row
                .children(off.clone().map(|reason| {
                    div()
                        .debug_selector(|| "ask-reason".into())
                        .max_w_full()
                        .text_xs()
                        .child(reason)
                }))
                .child(
                    div()
                        .debug_selector(|| "ask-buttons".into())
                        .flex()
                        .flex_none()
                        .gap_2()
                        .child(accept.disabled(off.is_some()))
                        .child(button(
                            "ask-refuse",
                            no,
                            answer(id, false),
                        )),
                );
        }
        AskBar::Waiting => {
            let cancel = Box::new(move || Action::CancelAskOf(id.clone()))
                as Box<dyn Fn() -> Action>;
            row = row.child(button("ask-cancel", "Cancel", cancel));
        }
        AskBar::Unusable => {}
    }
    row.into_any_element()
}

impl Render for Feed {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.painted.borrow_mut().clear();
        self.painted_senders.borrow_mut().clear();
        let focused = self.focus.is_focused(window);
        let mut column = div()
            .debug_selector(|| "message-feed".into())
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .track_focus(&self.focus)
            .key_context("Feed")
            .when(crate::mobile::is_phone(cx), |column| {
                column.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        if !this.has_menu() && !this.has_dialog() {
                            cx.emit(FeedEvent::DismissKeyboard);
                        }
                    }),
                )
            });
        for banner in &self.banners {
            if *banner != Banner::ReadOnly {
                column = column.child(banner_row(
                    *banner,
                    &self.bridge,
                    self.view,
                    cx,
                ));
            }
        }
        let place = self.chat.as_ref().and_then(|c| self.places.get(c));
        let Some(place) = place else {
            let bridge = self.bridge.clone();
            let view = self.view;
            let new_profile = is_new_profile(
                &self.bridge.read(cx).session.state.snapshot,
            );
            return column.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .items_center()
                    .justify_center()
                    .text_color(cx.theme().muted_foreground)
                    .child("No chat yet")
                    .when(new_profile, |column| {
                        column.child(
                            super::form_button("link-other-device", cx)
                                .label("Link to my other device")
                                .on_click(move |_, _, cx| {
                                    perform_in(
                                        &bridge,
                                        view,
                                        Action::ShowDevices,
                                        cx,
                                    )
                                }),
                        )
                    }),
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
        let mut marks = self.marks(cx);
        marks.painted = self.painted.clone();
        marks.senders = self.painted_senders.clone();
        marks.keyboard_focus = crate::mobile::focus_visible(window, cx);
        if focused {
            marks.cursor = self.cursor.clone();
            marks.cursor_bounds = self.cursor_bounds.clone();
        }
        let marks = Rc::new(marks);
        let feed = cx.weak_entity();
        let list = MessageScroller::new(
            gpui::SharedString::from(format!("feed-{id}")),
            place.scroller.clone(),
            move |index, _, cx| row(&rows, index, &marks, &feed, cx),
        )
        .with_jump_button_label("Newest")
        // the list puts 32 px under each row; the rows set their own
        // gap (`bubble`, `day_row`), so the list adds none.
        .with_row_style(gpui::StyleRefinement::default().pb(px(0.)));
        let list = if crate::mobile::is_phone(cx) {
            let foreground = cx.theme().foreground;
            list.with_jump_button_renderer(move |button| {
                button
                    .debug_selector(|| "phone-jump-to-latest".into())
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .icon(
                        theme::icon(Icon::ArrowDown)
                            .text_color(foreground),
                    )
                    .accessibility_label("Newest")
            })
        } else {
            list
        };
        let pill = self.pill_element(cx);
        column = column.child(
            div().relative().flex_1().min_h_0().child(list).children(pill),
        );
        if let Some(menu) = self.menu_element(window, cx) {
            column = column.child(menu);
        }
        if let Some(confirm) = self.confirm_element(window, cx) {
            column = column.child(confirm);
        }
        column
    }
}

#[cfg(test)]
mod tests {
    use super::Feed;
    use crate::bridge::Bridge;
    use crate::model::feed::FeedRow;
    use crate::model::fixtures::{chat, gateway, message};
    use crate::model::menu::MessageAction;
    use gpui::{point, px, size, AppContext, TestAppContext};
    use im_app::view::ViewId;
    use im_app::worker::Event;
    use im_core::client::Snapshot;

    #[gpui::test]
    fn an_ask_bar_keeps_its_text_readable_in_a_narrow_window(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let mut alpha = chat("a", "Alpha");
        alpha.gateway = "box".into();
        alpha.asks = vec![im_core::client::AskView {
            id: im_wire::Fixed([1; 32]),
            from: im_core::group::MemberId(im_wire::Fixed([2; 32])),
            to: im_core::group::MemberId(im_wire::Fixed([3; 32])),
            from_name: "bob".into(),
            to_name: "me".into(),
            pin: None,
            end: None,
            mine: false,
            offer: false,
            made_at: 0,
        }];
        bridge.session.state.apply(Event::Ready(Snapshot {
            has_self: true,
            has_access: true,
            chats: vec![alpha],
            own_label: String::new(),
            server: String::new(),
            gateways: vec![im_core::client::GatewayView {
                invite_balance: Some((0, 1_800_000_000)),
                ..gateway(1, "box")
            }],
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            transfers: Vec::new(),
            history: None,
        }));
        bridge
            .session
            .perform(im_app::action::Action::SelectChat("a".into()));
        let bridge = cx.new(|_| bridge);
        let (_, cx) = cx.add_window_view(|window, cx| {
            Feed::new(bridge, ViewId::MAIN, window, cx)
        });
        for width in [280., 360., 900., 1200.] {
            cx.simulate_resize(size(px(width), px(600.)));
            cx.run_until_parked();
            let bounds = |name: &'static str, cx: &mut _| {
                gpui::VisualTestContext::debug_bounds(cx, name)
                    .unwrap_or_else(|| panic!("no {name} at {width}"))
            };
            let text = bounds("ask-text", cx);
            let reason = bounds("ask-reason", cx);
            let buttons = bounds("ask-buttons", cx);
            assert!(text.size.width >= px(180.), "{width}: {text:?}");
            assert!(text.size.height < px(60.), "{width}: {text:?}");
            for part in [text, reason, buttons] {
                assert!(part.right() <= px(width), "{width}: {part:?}");
            }
            assert!(!text.intersects(&reason), "{width}");
            assert!(!text.intersects(&buttons), "{width}");
            assert!(!reason.intersects(&buttons), "{width}");
            if width == 1200. {
                assert!(
                    buttons.top() < text.bottom(),
                    "{text:?} {reason:?} {buttons:?}"
                );
            }
        }
    }

    #[gpui::test]
    fn delete_for_all_waits_for_the_confirmation(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let mut alpha = chat("a", "Alpha");
        alpha.messages = vec![message("m1", "hi", true)];
        bridge.session.state.apply(Event::Ready(Snapshot {
            has_self: true,
            has_access: true,
            chats: vec![alpha],
            own_label: String::new(),
            server: String::new(),
            gateways: Vec::new(),
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            transfers: Vec::new(),
            history: None,
        }));
        bridge
            .session
            .perform(im_app::action::Action::SelectChat("a".into()));
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (feed, cx) = cx.add_window_view(|window, cx| {
            Feed::new(shared, ViewId::MAIN, window, cx)
        });
        let performed = |cx: &mut gpui::VisualTestContext| {
            bridge.read_with(cx, |bridge, _| bridge.performed.clone())
        };
        cx.update(|window, cx| {
            feed.update(cx, |feed, cx| {
                let chat = feed.chat.clone().unwrap();
                let rows = feed.places[&chat].rows.clone();
                let Some(bubble) = rows.iter().find_map(|row| match row {
                    FeedRow::Message(bubble) => Some(bubble.clone()),
                    _ => None,
                }) else {
                    panic!("no bubble");
                };
                feed.open_menu(bubble, point(px(1.), px(1.)), window, cx);
                assert_eq!(
                    feed.menu_actions(cx),
                    [MessageAction::Copy, MessageAction::DeleteForAll]
                );
                feed.choose(MessageAction::DeleteForAll, cx);
                assert!(feed.menu.is_none());
                assert_eq!(feed.confirm.as_deref(), Some("m1"));
            })
        });
        assert!(performed(cx).is_empty());
        feed.update(cx, |feed, cx| feed.confirm_delete(true, cx));
        assert_eq!(performed(cx), ["DeleteMessage m1"]);
        feed.read_with(cx, |feed, _| assert!(feed.confirm.is_none()));
    }

    #[gpui::test]
    fn cancel_keeps_the_message(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let mut alpha = chat("a", "Alpha");
        alpha.messages = vec![message("m1", "hi", true)];
        bridge.session.state.apply(Event::Ready(Snapshot {
            has_self: true,
            has_access: true,
            chats: vec![alpha],
            own_label: String::new(),
            server: String::new(),
            gateways: Vec::new(),
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            transfers: Vec::new(),
            history: None,
        }));
        bridge
            .session
            .perform(im_app::action::Action::SelectChat("a".into()));
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (feed, cx) = cx.add_window_view(|window, cx| {
            Feed::new(shared, ViewId::MAIN, window, cx)
        });
        feed.update(cx, |feed, cx| {
            feed.confirm = Some("m1".into());
            feed.confirm_delete(false, cx);
        });
        let performed =
            bridge.read_with(cx, |bridge, _| bridge.performed.clone());
        assert!(performed.is_empty());
    }

    fn feed_with<'a>(
        cx: &'a mut TestAppContext,
        dir: &tempfile::TempDir,
        messages: Vec<im_core::client::MessageView>,
    ) -> (gpui::Entity<Feed>, &'a mut gpui::VisualTestContext) {
        cx.update(gpui_component::init);
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let mut alpha = chat("a", "Alpha");
        alpha.messages = messages;
        bridge.session.state.apply(Event::Ready(Snapshot {
            has_self: true,
            has_access: true,
            chats: vec![alpha],
            own_label: String::new(),
            server: String::new(),
            gateways: Vec::new(),
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            transfers: Vec::new(),
            history: None,
        }));
        bridge
            .session
            .perform(im_app::action::Action::SelectChat("a".into()));
        let bridge = cx.new(|_| bridge);
        let (feed, cx) = cx.add_window_view(move |window, cx| {
            Feed::new(bridge, ViewId::MAIN, window, cx)
        });
        cx.simulate_resize(gpui::size(px(700.), px(500.)));
        cx.run_until_parked();
        (feed, cx)
    }

    #[gpui::test]
    fn native_member_menu_sender_tap_uses_current_name(
        cx: &mut TestAppContext,
    ) {
        let shown = std::rc::Rc::new(std::cell::Cell::new(0u64));
        let capture = shown.clone();
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::NativeMemberPresenter(
                std::rc::Rc::new(move |token| capture.set(token)),
            ));
        });
        let dir = tempfile::tempdir().unwrap();
        let (feed, cx) =
            feed_with(cx, &dir, vec![message("m1", "hello", false)]);
        let peer = crate::model::fixtures::member(2, "Amy");
        let bridge = feed.read_with(cx, |f, _| f.bridge.clone());
        feed.update(cx, |f, _| f.seen = None);
        bridge.update(cx, |b, cx| {
            let c = &mut b.session.state.snapshot.chats[0];
            c.kind = im_core::group::GroupKind::Group;
            c.messages[0].sender = Some("Amy".into());
            c.messages[0].sender_id = Some(peer.id.clone());
            c.members.push(peer);
            cx.notify();
        });
        cx.run_until_parked();
        let at = cx.debug_bounds("sender-m1").unwrap().center();
        cx.simulate_mouse_down(
            at,
            gpui::MouseButton::Left,
            Default::default(),
        );
        assert_ne!(shown.get(), 0);
        assert!(feed.read_with(cx, |f, _| f.member_menu.is_none()));
        bridge.update(cx, |b, cx| {
            b.session.state.snapshot.chats[0].members.clear();
            cx.notify();
        });
        cx.update(|window, cx| {
            feed.update(cx, |f, cx| {
                assert!(!f.native_member_action(shown.get(), 1, cx));
                assert!(f
                    .native_member_snapshot(shown.get(), window, cx)
                    .is_none());
            })
        });
    }

    #[gpui::test]
    fn native_message_menu_targets_visible_text_and_confirms_delete(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let dir = tempfile::tempdir().unwrap();
        let (feed, cx) =
            feed_with(cx, &dir, vec![message("m1", "hello 🌍", true)]);
        let bounds = cx.debug_bounds("bubble-m1").unwrap();
        let selected = cx.update(|window, cx| {
            feed.update(cx, |feed, cx| {
                assert!(feed
                    .native_prepare(point(px(0.), px(0.)), window, cx,)
                    .is_none());
                feed.native_prepare(bounds.center(), window, cx).unwrap()
            })
        });
        assert_eq!(selected.text, "hello 🌍");
        assert!(selected.can_delete);
        feed.update(cx, |feed, cx| {
            assert!(feed.native_action(selected.token, 2, cx));
            assert_eq!(feed.confirm.as_deref(), Some("m1"));
            assert!(feed.bridge.read(cx).performed.is_empty());
            assert!(!feed.native_action(selected.token, 2, cx));
            feed.confirm_delete(true, cx);
            assert_eq!(
                feed.bridge.read(cx).performed,
                ["DeleteMessage m1"]
            );
        });
    }

    #[gpui::test]
    fn native_saved_message_menu_uses_saved_identity_not_display_name(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let dir = tempfile::tempdir().unwrap();
        let (feed, cx) =
            feed_with(cx, &dir, vec![message("m1", "Note", true)]);
        let bridge = feed.read_with(cx, |feed, _| feed.bridge.clone());
        for (saved, expected) in [(true, 4), (false, 0)] {
            bridge.update(cx, |b, cx| {
                let chat = &mut b.session.state.snapshot.chats[0];
                chat.saved = saved;
                chat.label = "Saved messages".into();
                cx.notify();
            });
            cx.run_until_parked();
            let at = cx.debug_bounds("bubble-m1").unwrap().center();
            cx.update(|window, cx| {
                feed.update(cx, |feed, cx| {
                    let selected =
                        feed.native_prepare(at, window, cx).unwrap();
                    assert_eq!(selected.kind, expected);
                    assert!(selected.can_delete);
                    assert!(feed.native_action(selected.token, 0, cx));
                })
            });
        }
    }

    #[gpui::test]
    fn native_message_menu_rechecks_permission_and_chat(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let dir = tempfile::tempdir().unwrap();
        let (feed, cx) =
            feed_with(cx, &dir, vec![message("m1", "keep", true)]);
        let at = cx.debug_bounds("bubble-m1").unwrap().center();
        let token = cx.update(|window, cx| {
            feed.update(cx, |feed, cx| {
                feed.native_prepare(at, window, cx).unwrap().token
            })
        });
        feed.update(cx, |feed, cx| {
            let bridge = feed.bridge.clone();
            bridge.update(cx, |b, _| {
                b.session.state.snapshot.chats[0].messages[0].can_delete =
                    false;
            });
            assert!(!feed.native_action(token, 2, cx));
            assert!(feed.confirm.is_none());
            assert!(feed.bridge.read(cx).performed.is_empty());
        });
        let token = cx.update(|window, cx| {
            feed.update(cx, |feed, cx| {
                feed.native_prepare(at, window, cx).unwrap().token
            })
        });
        feed.update(cx, |feed, cx| {
            let bridge = feed.bridge.clone();
            bridge.update(cx, |b, _| {
                b.session.state.snapshot.chats.push(chat("b", "Beta"));
                b.session.perform(im_app::action::Action::SelectChat(
                    "b".into(),
                ));
            });
            assert!(!feed.native_valid(token, cx));
            assert!(feed.native_action(token, 0, cx));
            assert!(feed.native_menu.is_none());
            let bridge = feed.bridge.clone();
            bridge.update(cx, |b, _| {
                b.session.perform(im_app::action::Action::SelectChat(
                    "a".into(),
                ));
            });
            assert!(!feed.native_action(token, 1, cx));
        });
    }

    #[gpui::test]
    fn native_message_menu_copies_once_and_rejects_removed_message(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let dir = tempfile::tempdir().unwrap();
        let (feed, cx) =
            feed_with(cx, &dir, vec![message("m1", "hello 🌍", false)]);
        let at = cx.debug_bounds("bubble-m1").unwrap().center();
        let token = cx.update(|window, cx| {
            feed.update(cx, |feed, cx| {
                feed.native_prepare(at, window, cx).unwrap().token
            })
        });
        feed.update(cx, |feed, cx| {
            assert!(feed.native_action(token, 1, cx));
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().as_deref(),
                Some("hello 🌍")
            );
            assert!(!feed.native_action(token, 1, cx));
        });
        let token = cx.update(|window, cx| {
            feed.update(cx, |feed, cx| {
                feed.native_prepare(at, window, cx).unwrap().token
            })
        });
        feed.update(cx, |feed, cx| {
            let bridge = feed.bridge.clone();
            bridge.update(cx, |b, _| {
                b.session.state.snapshot.chats[0].messages.clear();
            });
            assert!(!feed.native_valid(token, cx));
            assert!(!feed.native_action(token, 1, cx));
        });
    }

    #[gpui::test]
    fn phone_message_ring_follows_keyboard_and_touch(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let dir = tempfile::tempdir().unwrap();
        let (feed, cx) =
            feed_with(cx, &dir, vec![message("m1", "short", false)]);
        let plain = cx.debug_bounds("bubble-m1").unwrap();
        cx.update(|window, cx| {
            feed.update(cx, |feed, cx| {
                feed.step(true, cx);
                feed.focus.focus(window, cx);
            });
        });
        cx.run_until_parked();
        assert_eq!(
            cx.debug_bounds("bubble-m1").unwrap().size,
            plain.size,
            "pointer focus has no message border"
        );
        cx.simulate_keystrokes("up");
        cx.run_until_parked();
        let keyboard = cx.debug_bounds("bubble-m1").unwrap();
        assert!(
            keyboard.size.width > plain.size.width,
            "keyboard focus draws the existing two-point border"
        );
        for phase in [gpui::TouchPhase::Started, gpui::TouchPhase::Ended] {
            cx.simulate_event(gpui::TouchEvent {
                id: gpui::TouchId(56),
                phase,
                position: keyboard.center(),
                ..Default::default()
            });
        }
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("bubble-m1").unwrap().size, plain.size);
        let drawn = cx.debug_bounds("bubble-m1").unwrap();
        assert_eq!(
            feed.read_with(cx, |f, _| f.cursor_bounds.get()),
            Some(drawn),
            "hidden ring still tracks keyboard menu geometry"
        );
    }

    #[gpui::test]
    fn phone_deleted_update_removes_bubble_without_dropping_tombstone(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let dir = tempfile::tempdir().unwrap();
        let (feed, cx) =
            feed_with(cx, &dir, vec![message("m1", "gone", true)]);
        assert!(cx.debug_bounds("bubble-m1").is_some());
        let bridge = feed.read_with(cx, |feed, _| feed.bridge.clone());
        bridge.update(cx, |bridge, cx| {
            let mut snapshot = bridge.session.state.snapshot.clone();
            snapshot.chats[0].messages[0].deleted = true;
            bridge.session.state.apply(Event::Update(snapshot, true));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("bubble-m1").is_none());
        assert!(
            feed.read_with(cx, |feed, _| feed.message_ids().is_empty())
        );
        bridge.read_with(cx, |bridge, _| {
            let messages =
                &bridge.session.state.snapshot.chats[0].messages;
            assert_eq!(messages.len(), 1);
            assert!(messages[0].deleted);
        });
    }

    #[gpui::test]
    fn a_deleted_message_opens_no_menu(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let mut gone = message("m1", "", true);
        gone.deleted = true;
        let (feed, cx) = feed_with(cx, &dir, vec![gone]);
        let at = cx.debug_bounds("bubble-m1").expect("bubble").center();
        cx.simulate_mouse_down(
            at,
            gpui::MouseButton::Right,
            Default::default(),
        );
        cx.run_until_parked();
        assert!(feed.read_with(cx, |feed, _| feed.menu.is_none()));
    }

    #[gpui::test]
    fn a_click_on_a_message_moves_the_cursor(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let both =
            vec![message("m1", "one", false), message("m2", "two", true)];
        let (feed, cx) = feed_with(cx, &dir, both);
        feed.update(cx, |feed, cx| feed.step(true, cx));
        let cursor = |cx: &mut gpui::VisualTestContext| {
            feed.read_with(cx, |feed, _| feed.cursor.clone())
        };
        assert_eq!(cursor(cx).as_deref(), Some("m2"));
        let at = cx.debug_bounds("bubble-m1").expect("bubble").center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert_eq!(cursor(cx).as_deref(), Some("m1"));
    }

    #[gpui::test]
    fn the_keyboard_menu_opens_at_the_message(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let both =
            vec![message("m1", "one", false), message("m2", "two", true)];
        let (feed, cx) = feed_with(cx, &dir, both);
        // the keys move the cursor only while the feed has the focus.
        cx.update(|window, cx| {
            let focus = feed.read(cx).focus.clone();
            focus.focus(window, cx);
        });
        feed.update(cx, |feed, cx| feed.step(true, cx));
        cx.run_until_parked();
        let bubble = cx.debug_bounds("bubble-m2").expect("bubble");
        cx.update(|window, cx| {
            feed.update(cx, |feed, cx| feed.open_cursor_menu(window, cx))
        });
        let at =
            feed.read_with(cx, |feed, _| feed.menu.as_ref().map(|m| m.1));
        let at = at.expect("the menu is open");
        assert!(
            at.y >= bubble.top() && at.y <= bubble.bottom() + px(8.),
            "menu at {at:?}, bubble {bubble:?}"
        );
        assert!(
            at.x >= bubble.left() - px(8.)
                && at.x <= bubble.right() + px(8.)
        );
    }

    // 60 messages over two days, so that the feed scrolls.
    fn long_feed(
        cx: &mut TestAppContext,
    ) -> (
        gpui::Entity<Bridge>,
        gpui::Entity<Feed>,
        &mut gpui::VisualTestContext,
    ) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        std::mem::forget(dir);
        let mut alpha = chat("a", "Alpha");
        alpha.messages = (0..60)
            .map(|n| {
                let mut m = message(&format!("m{n}"), "text", n % 2 == 0);
                m.timestamp = 1_700_000_000 + n * 3_000;
                m
            })
            .collect();
        bridge.session.state.apply(Event::Ready(Snapshot {
            has_self: true,
            has_access: true,
            chats: vec![alpha],
            own_label: String::new(),
            server: String::new(),
            gateways: Vec::new(),
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            transfers: Vec::new(),
            history: None,
        }));
        bridge
            .session
            .perform(im_app::action::Action::SelectChat("a".into()));
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (feed, cx) = cx.add_window_view(|window, cx| {
            Feed::new(shared, ViewId::MAIN, window, cx)
        });
        cx.simulate_resize(gpui::size(px(500.), px(400.)));
        cx.run_until_parked();
        (bridge, feed, cx)
    }

    fn wheel(cx: &mut gpui::VisualTestContext) {
        cx.simulate_mouse_move(
            point(px(250.), px(200.)),
            None,
            Default::default(),
        );
        cx.simulate_event(gpui::ScrollEvent {
            position: point(px(250.), px(200.)),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(300.))),
            ..Default::default()
        });
        cx.run_until_parked();
    }

    fn pill(
        feed: &gpui::Entity<Feed>,
        cx: &mut gpui::VisualTestContext,
    ) -> Option<String> {
        feed.read_with(cx, |feed, _| feed.pill.clone())
    }

    #[gpui::test]
    fn a_hand_scroll_shows_the_date(cx: &mut TestAppContext) {
        let (_, feed, cx) = long_feed(cx);
        assert_eq!(pill(&feed, cx), None, "an open shows no date");
        wheel(cx);
        let shown = pill(&feed, cx).expect("a date");
        assert_eq!(shown.len(), "2023-11-14".len(), "{shown}");
        assert!(cx.debug_bounds("date-pill").is_some());
    }

    #[gpui::test]
    fn the_date_goes_after_two_seconds(cx: &mut TestAppContext) {
        let (_, feed, cx) = long_feed(cx);
        wheel(cx);
        assert!(pill(&feed, cx).is_some());
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        assert!(pill(&feed, cx).is_some(), "still there after 1 s");
        cx.executor().advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
        assert_eq!(pill(&feed, cx), None);
        assert!(cx.debug_bounds("date-pill").is_none());
    }

    #[gpui::test]
    fn a_search_jump_shows_no_date(cx: &mut TestAppContext) {
        let (bridge, feed, cx) = long_feed(cx);
        wheel(cx);
        assert!(pill(&feed, cx).is_some());
        bridge.update(cx, |b, cx| {
            b.session
                .perform(im_app::action::Action::Search("text".into()));
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(pill(&feed, cx), None);
    }

    #[gpui::test]
    fn phone_newest_jumps_without_dismissing_the_keyboard(
        cx: &mut TestAppContext,
    ) {
        use std::cell::Cell;
        use std::rc::Rc;

        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (_, feed, cx) = long_feed(cx);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        let dismissals = Rc::new(Cell::new(0));
        let seen = dismissals.clone();
        let _subscription = cx.update(|_, cx| {
            cx.subscribe(&feed, move |_, event, _| {
                if matches!(event, super::FeedEvent::DismissKeyboard) {
                    seen.set(seen.get() + 1);
                }
            })
        });
        wheel(cx);
        let scroller = feed.read_with(cx, |feed, _| {
            feed.places[feed.chat.as_ref().unwrap()].scroller.clone()
        });
        assert!(!scroller
            .read_with(cx, |scroller, _| scroller.is_following_tail()));
        let arrow = cx.debug_bounds("phone-jump-to-latest").unwrap();
        cx.simulate_click(arrow.center(), Default::default());
        cx.run_until_parked();
        assert!(scroller
            .read_with(cx, |scroller, _| scroller.is_following_tail()));
        assert_eq!(dismissals.get(), 0);
    }

    #[gpui::test]
    fn the_newest_button_shows_no_date(cx: &mut TestAppContext) {
        let (_, feed, cx) = long_feed(cx);
        wheel(cx);
        cx.executor().advance_clock(std::time::Duration::from_secs(3));
        cx.run_until_parked();
        assert_eq!(pill(&feed, cx), None);
        // the Newest button of the list calls scroll_to_end.
        feed.update(cx, |feed, cx| {
            let chat = feed.chat.clone().unwrap();
            let scroller = feed.places[&chat].scroller.clone();
            scroller.update(cx, |s, cx| s.scroll_to_end(cx));
        });
        cx.run_until_parked();
        assert_eq!(pill(&feed, cx), None);
    }

    #[gpui::test]
    fn bubbles_stand_close(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let mut alpha = chat("a", "Alpha");
        let mut one = message("m1", "one", false);
        one.timestamp = 1_700_000_000;
        let mut two = message("m2", "two", false);
        two.timestamp = 1_700_000_010;
        let mut three = message("m3", "three", true);
        three.timestamp = 1_700_000_020;
        alpha.messages = vec![one, two, three];
        bridge.session.state.apply(Event::Ready(Snapshot {
            has_self: true,
            has_access: true,
            chats: vec![alpha],
            own_label: String::new(),
            server: String::new(),
            gateways: Vec::new(),
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            transfers: Vec::new(),
            history: None,
        }));
        bridge
            .session
            .perform(im_app::action::Action::SelectChat("a".into()));
        let bridge = cx.new(|_| bridge);
        let (_feed, cx) = cx.add_window_view(|window, cx| {
            Feed::new(bridge, ViewId::MAIN, window, cx)
        });
        cx.run_until_parked();
        let at = |cx: &mut gpui::VisualTestContext, id: &'static str| {
            cx.debug_bounds(id).expect(id)
        };
        let one = at(cx, "bubble-m1");
        let two = at(cx, "bubble-m2");
        let three = at(cx, "bubble-m3");
        // one sender in a row: nearly no gap; another sender: a small one.
        assert!(two.top() - one.bottom() <= px(2.), "{one:?} {two:?}");
        assert!(three.top() - two.bottom() <= px(8.), "{two:?} {three:?}");
    }
    #[gpui::test]
    fn an_own_name_is_smaller_than_the_shown_name(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (feed, cx) =
            feed_with(cx, &dir, vec![message("m1", "hello", false)]);
        let bridge = feed.read_with(cx, |f, _| f.bridge.clone());
        let mut width = |clash: bool| {
            feed.update(cx, |f, _| f.seen = None);
            bridge.update(cx, |b, cx| {
                let c = &mut b.session.state.snapshot.chats[0];
                c.kind = im_core::group::GroupKind::Group;
                c.messages[0].sender = Some("Zaphod".into());
                c.messages[0].sender_own_name = Some("Zaphox".into());
                c.messages[0].sender_clash = clash;
                cx.notify();
            });
            cx.run_until_parked();
            let hint = cx.debug_bounds("sender-hint-m1").unwrap();
            let name = cx.debug_bounds("sender-name-m1").unwrap();
            assert!(hint.left() >= name.right(), "{name:?} {hint:?}");
            assert!(hint.size.height < name.size.height);
            hint.size.width
        };
        // the sign of a clash takes place: it is not only a color
        assert!(width(true) > width(false));
    }

    #[gpui::test]
    fn long_names_take_one_line_of_the_bubble(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let dir = tempfile::tempdir().unwrap();
        let (feed, cx) =
            feed_with(cx, &dir, vec![message("m1", "hello", false)]);
        let bridge = feed.read_with(cx, |f, _| f.bridge.clone());
        cx.simulate_resize(gpui::size(px(390.), px(640.)));
        let full = "Василий Ромуальдович Щекочихин-Крествоздвиженский";
        let one_word = "я".repeat(64);
        let mut show = |shown: &str, own: &str| {
            feed.update(cx, |f, _| f.seen = None);
            bridge.update(cx, |b, cx| {
                let c = &mut b.session.state.snapshot.chats[0];
                c.kind = im_core::group::GroupKind::Group;
                c.messages[0].sender = Some(shown.into());
                c.messages[0].sender_own_name = Some(own.into());
                c.messages[0].sender_clash = true;
                cx.notify();
            });
            cx.run_until_parked();
            let bubble = cx.debug_bounds("bubble-m1").unwrap();
            let name = cx.debug_bounds("sender-name-m1").unwrap();
            let hint = cx.debug_bounds("sender-hint-m1").unwrap();
            let text = cx.debug_bounds("bubble-text-m1").unwrap();
            assert!(hint.right() <= bubble.right(), "{hint:?} {bubble:?}");
            assert!(hint.left() >= name.right(), "{name:?} {hint:?}");
            assert!(name.bottom() <= text.top(), "{name:?} {text:?}");
            (name.size, hint.size)
        };
        let (short, small) = show("Вася", "Зафод");
        for own in [full, one_word.as_str()] {
            // a short shown name stays whole
            let (name, hint) = show("Вася", own);
            assert_eq!((name, hint.height), (short, small.height));
            // two long names: each keeps a part
            let (name, hint) = show(full, own);
            assert_eq!(name.height, short.height);
            assert_eq!(hint.height, small.height);
            assert!(name.width > hint.width && hint.width > px(60.));
        }
    }

    #[gpui::test]
    fn a_fitting_word_does_not_wrap_to_make_room_for_the_time(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::TextSizes {
                body: px(22.),
                footnote: px(17.),
                subheadline: px(19.),
                headline: px(22.),
                accessibility: false,
            });
        });
        let dir = tempfile::tempdir().unwrap();
        let (_feed, cx) = feed_with(
            cx,
            &dir,
            vec![
                message("short", "Hi", true),
                message("word", "синхронизируется", true),
                message("paragraph", "или\nсинхронизируется", true),
            ],
        );
        cx.simulate_resize(gpui::size(px(390.), px(640.)));
        cx.run_until_parked();
        let short = cx.debug_bounds("bubble-text-short").unwrap();
        let word = cx.debug_bounds("bubble-text-word").unwrap();
        assert_eq!(
            word.size.height, short.size.height,
            "a word that fits must keep one line: word={word:?}, short={short:?}, bubble={:?}, time={:?}",
            cx.debug_bounds("bubble-word"),
            cx.debug_bounds("bubble-details-word")
        );
        let paragraph = cx.debug_bounds("bubble-text-paragraph").unwrap();
        assert_eq!(paragraph.size.height, short.size.height * 2.);
        let short_time = cx.debug_bounds("bubble-details-short").unwrap();
        assert_eq!(short_time.bottom(), short.bottom());
        let time = cx.debug_bounds("bubble-details-word").unwrap();
        assert!(
            time.top() >= word.bottom() || time.left() >= word.right(),
            "the time must not overlap the text"
        );
    }
    #[gpui::test]
    fn a_sender_name_keeps_short_message_text_at_the_left(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
        });
        let dir = tempfile::tempdir().unwrap();
        let mut incoming = message("incoming", "Hi", false);
        incoming.sender = Some("A sufficiently long sender name".into());
        let (_feed, cx) = feed_with(cx, &dir, vec![incoming]);
        let text = cx.debug_bounds("bubble-text-incoming").unwrap();
        let body = cx.debug_bounds("bubble-incoming").unwrap();
        assert!(
            text.left() - body.left() < px(20.),
            "text must align under its sender: {text:?} {body:?}"
        );
    }
}
