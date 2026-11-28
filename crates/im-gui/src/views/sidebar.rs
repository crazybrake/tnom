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
use gpui_component::Disableable;
use gpui_component::{
    v_virtual_list, ActiveTheme, VirtualListScrollHandle,
};
use im_app::action::Action;
use im_app::view::ViewId;
use im_core::client::ChatId;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

const TAP_FEEDBACK: Duration = Duration::from_millis(90);
const SCROLL_THUMB_INSET: f32 = 3.;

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
    pub(crate) menu_target: Option<ChatId>,
    tapped: Option<(ChatId, Task<()>)>,
    scroll: VirtualListScrollHandle,
    phone_scroll_bounds: Rc<Cell<Bounds<Pixels>>>,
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
            menu_target: None,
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
            self.tapped = None;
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
        self.rows = Rc::new(rows);
        cx.notify();
    }

    fn open_first(&mut self, cx: &mut Context<Self>) {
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
        self.menu_target = target;
        cx.notify();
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
        let bounds = self.phone_scroll_bounds.get();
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

    fn tap(&mut self, id: ChatId, cx: &mut Context<Self>) {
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

    fn row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let row = &self.rows[index];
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
                        move |_, hitbox, window, _| {
                            let hitbox = hitbox.clone();
                            let (sidebar, chat) =
                                (sidebar.clone(), hold_id.clone());
                            window.on_mouse_event(
                                move |event: &gpui::LongPressEvent,
                                      phase,
                                      window,
                                      cx| {
                                    if phase.bubble()
                                        && event.phase
                                            == gpui::TouchPhase::Started
                                        && hitbox.is_hovered_at(
                                            event.position,
                                            window,
                                        )
                                        && !window.default_prevented()
                                    {
                                        crate::mobile::menu_feedback(cx);
                                        window.prevent_default();
                                        cx.stop_propagation();
                                        let _ =
                                            sidebar.update(cx, |s, cx| {
                                                s.request_menu(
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
                if phone && !matches!(event, gpui::ClickEvent::Keyboard(_))
                {
                    this.tap(id.clone(), cx);
                } else {
                    this.select(id.clone(), cx);
                }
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
        let row = size(px(1.), theme::text_tokens(cx).row_height);
        if self.rows.len() != self.sizes.len()
            || self.sizes.first().is_some_and(|cached| *cached != row)
        {
            self.sizes = Rc::new(vec![row; self.rows.len()]);
        }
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
        let list = if phone {
            ScrollBounce::new("chat-list-bounce", &self.scroll, list)
                .enabled(true)
                .into_any_element()
        } else {
            list.into_any_element()
        };
        let t = theme::text_tokens(cx);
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
            .debug_selector(|| "connection-indicator".into())
            .text_size(t.text_small)
            .text_color(theme::muted_text(cx))
            .child(div().size(px(8.)).rounded_full().bg(dot))
            .child(online)
            .when(!phone, |status| {
                status.cursor_pointer().on_click(cx.listener(
                    |_, _, _, cx| cx.emit(HeaderPressed::Status),
                ))
            });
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
            .child(header)
            .when(!phone || self.search_open, |list| {
                let row = div()
                    .debug_selector(|| "chat-list-search".into())
                    .px(t.space[1])
                    .when(!phone, |row| row.pb(t.space[1]))
                    .flex()
                    .when(phone, |row| row.items_center())
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .child(super::form_input(&self.search, cx)),
                    )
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
                    .min_h_0()
                    .overflow_hidden()
                    .px(t.space[0])
                    .track_focus(&self.focus)
                    .key_context("ChatList")
                    .relative()
                    .child(list)
                    .when(phone, |list| {
                        let scroll = self.scroll.clone();
                        let bounds = self.phone_scroll_bounds.clone();
                        let color = theme.muted_foreground.opacity(0.72);
                        list.child(
                            canvas(
                                move |viewport, _, _| bounds.set(viewport),
                                move |viewport, _, window, _| {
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
                                            fill(thumb, color)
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
