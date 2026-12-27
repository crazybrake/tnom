//! A window when the profile is open. The main window shows the chat
//! list and the open chat, side by side or one at a time, as the
//! layout model says. A secondary window shows one chat.
use super::about::AboutSheet;
use super::backup::KeySheet;
use super::chat_menu::OpenWindow;
use super::comeback::ComebackSheet;
use super::composer::{ComposerView, InvitationPasted};
use super::devices::DevicesSheet;
use super::feed::{Feed, FeedEvent};
use super::header::back_button;
use super::info::{
    delete_here_sheet, status_sheet, InfoPanel, OpenChatAppearance,
};
use super::new_chat::NewChat;
use super::perform_in;
use super::search::{Closed, SearchBar};
use super::sidebar::{
    HeaderPressed, LeaveRequested, MenuRequested, Selected,
    ShownElsewhere, Sidebar,
};
use super::theme;
use super::toast::Toast;
use super::verify::VerifySheet;
use super::windows;
use crate::bridge::Bridge;
use crate::model::keys::Layer;

/// The longest wait at the quit of the app for the worker to stop.
const QUIT_LIMIT: std::time::Duration = std::time::Duration::from_secs(3);
use crate::model::layout::{
    clamp_list, layout, Info, Input, Layout, Narrow, INFO_WIDTH,
    LIST_DEFAULT,
};
use crate::model::settings::{GuiSettings, WindowPlace};
use gpui::{
    div, prelude::FluentBuilder, px, Anchor, Animation, AnimationExt, App,
    AppContext, Context, Entity, FocusHandle, InteractiveElement,
    IntoElement, MouseButton, MouseMoveEvent, ParentElement, Pixels,
    Point, Render, Styled, Subscription, Task, Window,
};
use gpui_component::menu::PopupMenu;
use gpui_component::ActiveTheme;
use im_app::action::Action;
use im_app::state::Phase;
use im_app::view::ViewId;
use im_core::client::ChatId;
use std::path::PathBuf;
use std::time::Duration;

pub use super::shell_keys::bind_keys;

pub(super) const PHONE_NAV_CLOSE: Duration = Duration::from_millis(180);
const CHAT_OPEN: Duration = Duration::from_millis(220);

pub struct Shell {
    bridge: Entity<Bridge>,
    pub(crate) view: ViewId,
    pub(crate) secondary: bool,
    profile: PathBuf,
    pub(crate) narrow: Narrow,
    pub(crate) list_width: f32,
    dragging: bool,
    place: Option<WindowPlace>,
    pub(crate) header_focus: FocusHandle,
    pub(crate) status_focus: FocusHandle,
    /// Takes the keys of the composer while a sheet covers it.
    pub(super) sheet_focus: FocusHandle,
    pub(super) header_menu_bounds:
        std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<Pixels>>>>,
    pub(super) header_menus:
        [Option<super::header_menu::HeaderMenuTarget>; 2],
    /// The open chat menu and its place.
    pub(crate) menu: Option<(Entity<PopupMenu>, Point<Pixels>, Anchor)>,
    /// The chat of the open chat menu.
    pub(crate) menu_chat: Option<ChatId>,
    pub(super) action_forms_watch: Option<Subscription>,
    member_forms_watch: Option<Subscription>,
    pub(super) action_forms:
        Option<(ViewId, Entity<InfoPanel>, Entity<NewChat>)>,
    pub(super) phone_chat_actions_chat: Option<ChatId>,
    pub(super) phone_chat_actions_close: Option<Task<()>>,
    /// The layout of the last frame, for tests.
    pub(crate) last_layout: Option<Layout>,
    pub(super) phone_back_offset: Pixels,
    pub(super) phone_open_timer: Option<Task<()>>,
    pub(super) phone_chat_close: Option<Task<()>>,
    pub(super) phone_info_open: Option<Task<()>>,
    pub(super) phone_info_close: Option<Task<()>>,
    pub(super) native_chat:
        Option<(u64, ChatId, String, gpui::Bounds<Pixels>)>,
    pub(super) native_info: Option<(u64, ChatId)>,
    phone_open_sequence: u64,
    phone_circle_chats: Option<Vec<ChatId>>,
    /// A chat window moves when a person drags its header; the press
    /// place, and true after a drag so that its click does nothing.
    bar_press: Option<Point<Pixels>>,
    bar_moved: bool,
    /// Starts the window move; a no-op in tests, where GPUI has none.
    pub(crate) start_move: fn(&Window),
    pub(crate) sidebar: Entity<Sidebar>,
    pub(crate) feed: Entity<Feed>,
    pub(crate) composer: Entity<ComposerView>,
    pub(crate) new_chat: Entity<NewChat>,
    pub(crate) devices: Entity<DevicesSheet>,
    pub(crate) recovery: Entity<KeySheet>,
    pub(crate) comeback: Entity<ComebackSheet>,
    pub(crate) about: Entity<AboutSheet>,
    pub(crate) search: Entity<SearchBar>,
    pub(crate) info: Entity<InfoPanel>,
    pub(super) chat_appearance: Option<ChatId>,
    chat_settings_close: Option<Task<()>>,
    verify: Entity<VerifySheet>,
    toast: Entity<Toast>,
    pub(crate) subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(
        bridge: Entity<Bridge>,
        view: ViewId,
        secondary: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let phone_circle_chats = crate::mobile::is_phone(cx).then(|| {
            bridge
                .read(cx)
                .session
                .state
                .snapshot
                .chats
                .iter()
                .map(|chat| chat.id.clone())
                .collect()
        });
        let b = || bridge.clone();
        let sidebar = cx.new(|cx| Sidebar::new(b(), view, window, cx));
        let feed = cx.new(|cx| Feed::new(b(), view, window, cx));
        let composer =
            cx.new(|cx| ComposerView::new(b(), view, window, cx));
        let new_chat = cx.new(|cx| NewChat::new(b(), view, window, cx));
        let devices =
            cx.new(|cx| DevicesSheet::new(b(), view, window, cx));
        let recovery = cx.new(|cx| KeySheet::new(b(), view, window, cx));
        let comeback =
            cx.new(|cx| ComebackSheet::new(b(), view, window, cx));
        let about = cx.new(|_| AboutSheet::new());
        let search = cx.new(|cx| SearchBar::new(b(), view, window, cx));
        let info = cx.new(|cx| InfoPanel::new(b(), view, window, cx));
        let verify = cx.new(|cx| VerifySheet::new(b(), view, cx));
        let toast = cx.new(|cx| Toast::new(b(), cx));
        let profile = bridge.read(cx).session.state.path.clone();
        let settings = GuiSettings::load(&profile);
        let subscriptions = vec![
            cx.subscribe_in(
                &feed,
                window,
                |this, _, event: &FeedEvent, window, cx| {
                    let FeedEvent::Member(member, action) = event else {
                        this.dismiss_keyboard(window, cx);
                        return;
                    };
                    let (member, action) = (member.clone(), *action);
                    let phone = crate::mobile::is_phone(cx);
                    let keyboard = this.composer.read(cx).native.focused;
                    if !phone {
                        this.show_info(window, cx);
                    }
                    this.info.update(cx, |info, cx| {
                        info.choose_member(member, action, window, cx)
                    });
                    if phone && this.info.read(cx).has_dialog() {
                        this.watch_member_forms(keyboard, window, cx);
                    }
                    cx.notify();
                },
            ),
            cx.observe_in(&bridge, window, |this, bridge, window, cx| {
                this.check_gone(window, cx);
                let state = &bridge.read(cx).session.state;
                if this.native_info.as_ref().is_some_and(|(_, id)| {
                    state
                        .active_chat_of(this.view)
                        .is_none_or(|c| &c.id != id)
                        || !matches!(state.phase, Phase::Open)
                }) {
                    this.native_info = None;
                }
                let stale_menu = this
                    .phone_chat_actions_chat
                    .as_ref()
                    .is_some_and(|id| {
                        !state.snapshot.chats.iter().any(|c| &c.id == id)
                    });
                let stale_form = this.action_forms.as_ref().is_some_and(
                    |(view, _, _)| state.active_chat_of(*view).is_none(),
                ) && !state.action_pending();
                if stale_menu {
                    this.phone_chat_actions_chat = None;
                    this.phone_chat_actions_close = None;
                    this.sidebar
                        .update(cx, |s, cx| s.set_menu_target(None, cx));
                }
                if stale_form {
                    this.action_forms_watch = None;
                    if let Some((view, _, _)) = this.action_forms.take() {
                        bridge.update(cx, |b, _| {
                            b.session.state.remove_view(view)
                        });
                    }
                    this.focus_default(window, cx);
                }
                if crate::mobile::is_phone(cx)
                    && bridge.update(cx, |bridge, _| {
                        bridge.session.state.take_chat_left(this.view)
                    })
                {
                    this.dismiss_keyboard(window, cx);
                    this.phone_info_open = None;
                    this.finish_info_close(window, cx);
                    this.open_list(window, cx);
                }
                if let Some(known) = &mut this.phone_circle_chats {
                    let chats =
                        &bridge.read(cx).session.state.snapshot.chats;
                    if !known.iter().eq(chats.iter().map(|chat| &chat.id))
                    {
                        *known = chats
                            .iter()
                            .map(|chat| chat.id.clone())
                            .collect();
                        super::perform_quiet_in(
                            &bridge,
                            this.view,
                            Action::LoadAppearance,
                            cx,
                        );
                    }
                    if this.has_chat(cx)
                        && bridge.update(cx, |bridge, _| {
                            bridge
                                .session
                                .state
                                .take_opened_chat(this.view)
                        })
                    {
                        this.opened(window, cx);
                    }
                }
                cx.notify()
            }),
            cx.subscribe_in(
                &sidebar,
                window,
                |this, _, event: &ShownElsewhere, _, cx| {
                    this.activate_window_of(event.0.clone(), cx)
                },
            ),
            cx.subscribe_in(
                &sidebar,
                window,
                |this, _, _: &Selected, window, cx| {
                    this.opened(window, cx)
                },
            ),
            cx.subscribe_in(
                &sidebar,
                window,
                |this, _, event: &LeaveRequested, window, cx| {
                    this.run_chat_action(
                        crate::model::chat_menu::ChatAction::Leave,
                        event.0.clone(),
                        window,
                        cx,
                    );
                },
            ),
            cx.subscribe_in(
                &sidebar,
                window,
                |this, _, event: &MenuRequested, window, cx| {
                    let chat = event.chat.clone();
                    this.open_chat_menu(
                        chat,
                        event.position,
                        Anchor::TopLeft,
                        window,
                        cx,
                    )
                },
            ),
            cx.subscribe_in(
                &sidebar,
                window,
                |this, _, event: &HeaderPressed, window, cx| match event {
                    HeaderPressed::New(at) => {
                        if crate::mobile::is_phone(cx)
                            && (!this.layout(window, cx).list
                                || this.phone_open_timer.is_some()
                                || this.phone_chat_close.is_some())
                        {
                            return;
                        }
                        if crate::mobile::native_header_menus(cx) {
                            this.present_header_menu(1, window, cx);
                            return;
                        }
                        let at = *at;
                        this.new_chat.update(cx, |n, cx| {
                            n.open_menu(at, window, cx)
                        })
                    }
                    HeaderPressed::Status => this.show_status(cx),
                },
            ),
            cx.subscribe_in(
                &info,
                window,
                |this, _, _: &OpenChatAppearance, window, cx| {
                    this.chat_appearance = this
                        .bridge
                        .read(cx)
                        .session
                        .state
                        .view_in(this.view)
                        .active
                        .clone();
                    this.dismiss_keyboard(window, cx);
                    cx.notify();
                },
            ),
            cx.subscribe_in(
                &composer,
                window,
                |this, _, _: &InvitationPasted, window, cx| {
                    this.join_pasted(window, cx)
                },
            ),
            cx.observe(&search, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &search,
                window,
                |this, _, _: &Closed, window, cx| {
                    this.focus_composer(window, cx)
                },
            ),
            cx.observe_window_bounds(window, |this, window, _| {
                let bounds = window.bounds();
                this.place = Some(WindowPlace {
                    x: f32::from(bounds.origin.x),
                    y: f32::from(bounds.origin.y),
                    width: f32::from(bounds.size.width),
                    height: f32::from(bounds.size.height),
                });
            }),
        ];
        let mut subscriptions = subscriptions;
        subscriptions.push(Self::intercept_keys(window, cx));
        subscriptions.push(cx.on_release(|this, cx| {
            if let Some((view, _, _)) = this.action_forms.take() {
                this.bridge
                    .update(cx, |b, _| b.session.state.remove_view(view));
            }
        }));
        let mut shell = Self {
            bridge,
            view,
            secondary,
            profile,
            narrow: Narrow::Chat,
            list_width: clamp_list(
                settings.list_width.unwrap_or(LIST_DEFAULT),
            ),
            dragging: false,
            place: None,
            header_focus: cx.focus_handle(),
            status_focus: cx.focus_handle(),
            sheet_focus: cx.focus_handle(),
            header_menu_bounds: Default::default(),
            header_menus: Default::default(),
            menu: None,
            menu_chat: None,
            action_forms_watch: None,
            member_forms_watch: None,
            action_forms: None,
            phone_chat_actions_chat: None,
            phone_chat_actions_close: None,
            last_layout: None,
            phone_back_offset: px(0.),
            phone_open_timer: None,
            phone_chat_close: None,
            phone_info_open: None,
            phone_info_close: None,
            native_chat: None,
            native_info: None,
            phone_open_sequence: 0,
            phone_circle_chats,
            bar_press: None,
            bar_moved: false,
            start_move: Window::start_window_move,
            sidebar,
            feed,
            composer,
            new_chat,
            devices,
            recovery,
            comeback,
            about,
            search,
            info,
            chat_appearance: None,
            chat_settings_close: None,
            verify,
            toast,
            subscriptions,
        };
        if secondary {
            let (bridge, view) = (shell.bridge.clone(), view);
            window.on_window_should_close(cx, move |_, cx| {
                windows::window_closed(&bridge, view, cx);
                true
            });
        } else {
            let kept = shell
                .bridge
                .read(cx)
                .session
                .state
                .snapshot
                .last_chat
                .clone();
            shell.restore(kept, cx);
            let entity = cx.entity().downgrade();
            window.on_window_should_close(cx, move |_, cx| {
                let _ = entity.update(cx, |shell, _| shell.save_place());
                true
            });
            cx.on_app_quit(|shell, cx| {
                shell.save_place();
                // The drafts and the read markers go before the exit.
                shell
                    .bridge
                    .update(cx, |bridge, _| bridge.stop(QUIT_LIMIT));
                async {}
            })
            .detach();
        }
        shell.focus_default(window, cx);
        shell
    }

    /// The composer when a chat shows, else the list rows.
    pub(crate) fn focus_default(&self, window: &mut Window, cx: &mut App) {
        if self.has_chat(cx) {
            self.focus_composer(window, cx);
        } else if !self.secondary {
            self.focus_list(window, cx);
        }
    }

    // Floating member forms retain the chat as their return destination.
    fn watch_member_forms(
        &mut self,
        keyboard: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.member_forms_watch = Some(cx.observe_in(
            &self.info,
            window,
            move |this, info, window, cx| {
                if info.read(cx).has_dialog() {
                    return;
                }
                this.member_forms_watch = None;
                let panel = &this
                    .bridge
                    .read(cx)
                    .session
                    .state
                    .view_in(this.view)
                    .panel;
                if !info.read(cx).open
                    && matches!(panel, im_app::state::Panel::None)
                {
                    info.update(cx, |info, _| info.refocus = false);
                    window.dismiss_virtual_keyboard();
                    if keyboard {
                        this.focus_composer_keyboard(window, cx);
                    } else {
                        this.focus_default(window, cx);
                    }
                }
                cx.notify();
            },
        ));
    }

    pub(crate) fn bridge(&self) -> &Entity<Bridge> {
        &self.bridge
    }

    /// A press on the header bar of a chat window, which has no title
    /// bar of its own.
    pub(crate) fn press_bar(&mut self, at: Point<Pixels>) {
        if self.secondary {
            self.bar_press = Some(at);
            self.bar_moved = false;
        }
    }

    /// A move of 4 pt or more with the button down moves the window.
    pub(crate) fn move_bar(
        &mut self,
        event: &MouseMoveEvent,
        window: &Window,
    ) {
        let Some(from) = self.bar_press else {
            return;
        };
        if !event.dragging() {
            self.bar_press = None;
            return;
        }
        let step = event.position - from;
        if step.x.abs() + step.y.abs() >= px(4.) {
            self.bar_press = None;
            self.bar_moved = true;
            (self.start_move)(window);
        }
    }

    /// True one time after a drag of the bar: the click of that drag
    /// does nothing.
    pub(crate) fn take_drag(&mut self) -> bool {
        self.bar_press = None;
        std::mem::take(&mut self.bar_moved)
    }

    /// True while the session is not open: the window shows a cover.
    pub(crate) fn covered(&self, cx: &App) -> bool {
        let state = &self.bridge.read(cx).session.state;
        !state.shows_chats()
    }

    // A secondary window whose chat is gone closes, with a toast.
    fn check_gone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.secondary || self.covered(cx) || self.has_chat(cx) {
            return;
        }
        let bridge = self.bridge.clone();
        windows::window_closed(&bridge, self.view, cx);
        windows::chat_gone(&bridge, cx);
        window.remove_window();
    }

    /// Closes this window. A secondary window gives its view back.
    pub(crate) fn close_window(&self, window: &mut Window, cx: &mut App) {
        if crate::mobile::is_phone(cx) {
            return;
        }
        if self.secondary {
            windows::window_closed(&self.bridge, self.view, cx);
        } else {
            self.save_place();
        }
        window.remove_window();
    }

    // The chat shows in another window: that window comes to the front.
    fn activate_window_of(
        &mut self,
        chat: ChatId,
        cx: &mut Context<Self>,
    ) {
        let hook = cx.try_global::<OpenWindow>().map(|h| h.0.clone());
        if let Some(open) = hook {
            open(chat, cx);
        }
    }

    // The main window opens the chat of the last close, if it is there.
    fn restore(&mut self, chat: Option<String>, cx: &mut Context<Self>) {
        let Some(chat) = chat else {
            return;
        };
        let state = &self.bridge.read(cx).session.state;
        let known = state.snapshot.chats.iter().any(|c| c.id == chat);
        let free = state.view_showing(&chat).is_none();
        if known && free && state.view_in(self.view).active.is_none() {
            let view = self.view;
            perform_in(&self.bridge, view, Action::SelectChat(chat), cx);
        }
    }

    pub(crate) fn save_place(&self) {
        if self.secondary {
            return;
        }
        let place = self.place;
        let width = self.list_width;
        let saved = GuiSettings::update(&self.profile, |s| {
            if place.is_some() {
                s.window = place;
            }
            s.list_width = Some(width);
        });
        if saved.is_err() {
            tracing::warn!("gui.json not saved");
        }
    }

    // Saved messages have no members, so no Info.
    fn saved_open(&self, cx: &App) -> bool {
        let state = &self.bridge.read(cx).session.state;
        state.active_chat_of(self.view).is_some_and(|chat| chat.saved)
    }

    pub(crate) fn has_chat(&self, cx: &App) -> bool {
        let state = &self.bridge.read(cx).session.state;
        state.active_chat_of(self.view).is_some()
    }

    pub(crate) fn layout(&self, window: &Window, cx: &App) -> Layout {
        layout(&Input {
            width: if crate::mobile::is_phone(cx) {
                0.
            } else {
                f32::from(window.viewport_size().width)
            },
            list_width: self.list_width,
            has_chat: self.has_chat(cx),
            narrow: self.narrow,
            info_open: self.info.read(cx).open,
            secondary: self.secondary,
        })
    }

    // A chat opened from the list: one panel mode shows the chat.
    fn opened(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.phone_chat_close = None;
        self.phone_back_offset = px(0.);
        if self.narrow == Narrow::List
            && crate::mobile::is_phone(cx)
            && !cx.reduce_motion()
        {
            self.phone_open_sequence += 1;
            self.phone_open_timer = Some(cx.spawn(async |this, cx| {
                cx.background_executor().timer(CHAT_OPEN).await;
                let _ = this.update(cx, |shell, cx| {
                    shell.phone_open_timer = None;
                    cx.notify();
                });
            }));
        }
        self.narrow = Narrow::Chat;
        self.save_phone_screen(true, cx);
        if crate::mobile::is_phone(cx) {
            // List selection can precede the chat becoming visible.
            super::perform_quiet_in(
                &self.bridge,
                self.view,
                Action::MarkRead,
                cx,
            );
        }
        if crate::mobile::is_phone(cx)
            && self.sidebar.read(cx).search_revealed()
        {
            self.sidebar
                .update(cx, |list, cx| list.hide_search(window, cx));
        }
        if window.last_input_was_keyboard() {
            self.focus_composer_keyboard(window, cx);
        } else {
            self.focus_composer(window, cx);
        }
        cx.notify();
    }

    /// Opens `chat` in this window, as a click in the list does.
    pub(crate) fn open_chat(
        &mut self,
        chat: ChatId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &self.bridge.read(cx).session.state;
        if state.view_in(self.view).active.as_ref() == Some(&chat) {
            self.opened(window, cx);
            return;
        }
        if self.secondary {
            return;
        }
        let elsewhere = state.view_showing(&chat).is_some();
        if elsewhere {
            self.activate_window_of(chat, cx);
            return;
        }
        self.sidebar.update(cx, |list, cx| list.select(chat, cx));
        self.opened(window, cx);
    }

    /// One panel mode: show the list in place of the chat.
    pub(crate) fn back(&mut self, cx: &mut Context<Self>) {
        self.phone_open_timer = None;
        self.phone_chat_close = None;
        self.phone_back_offset = px(0.);
        self.narrow = Narrow::List;
        self.save_phone_screen(false, cx);
        cx.notify();
    }

    fn save_phone_screen(&self, chat_visible: bool, cx: &mut App) {
        if crate::mobile::is_phone(cx) && self.view == ViewId::MAIN {
            self.bridge.update(cx, |bridge, _| {
                bridge.session.set_main_chat_visible(chat_visible);
            });
        }
    }

    pub(super) fn close_chat(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.phone_chat_close.is_some() {
            return;
        }
        self.dismiss_keyboard(window, cx);
        if !crate::mobile::is_phone(cx) || cx.reduce_motion() {
            self.open_list(window, cx);
            return;
        }
        self.phone_open_timer = None;
        self.phone_open_sequence += 1;
        self.phone_chat_close =
            Some(cx.spawn_in(window, async |this, cx| {
                cx.background_executor().timer(PHONE_NAV_CLOSE).await;
                let _ = cx.update(|window, cx| {
                    let _ = this.update(cx, |shell, cx| {
                        shell.open_list(window, cx);
                    });
                });
            }));
        cx.notify();
    }

    /// Back to the list, with the focus on the rows.
    pub(crate) fn open_list(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.secondary {
            return;
        }
        self.back(cx);
        self.focus_list(window, cx);
    }

    pub(crate) fn focus_list(&self, window: &mut Window, cx: &mut App) {
        let focus = self.sidebar.read(cx).focus.clone();
        focus.focus(window, cx);
    }

    pub(super) fn dismiss_keyboard(
        &self,
        window: &mut Window,
        cx: &mut App,
    ) {
        if crate::mobile::native_composer(cx) {
            self.composer.update(cx, |composer, cx| {
                composer.native.dismiss_request += 1;
                composer.native.focused = false;
                cx.notify();
            });
        }
        window.dismiss_virtual_keyboard();
    }

    pub(crate) fn focus_composer(
        &self,
        window: &mut Window,
        cx: &mut App,
    ) {
        if crate::mobile::native_composer(cx) {
            let input = self.composer.read(cx).input.clone();
            gpui::Focusable::focus_handle(&input, cx).focus(window, cx);
        } else {
            let input = self.composer.read(cx).input.clone();
            input.update(cx, |input, cx| input.focus(window, cx));
        }
    }

    pub(super) fn focus_composer_keyboard(
        &self,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.focus_composer(window, cx);
        if crate::mobile::native_composer(cx) {
            self.composer.update(cx, |composer, cx| {
                composer.native.focus_request += 1;
                cx.notify();
            });
        }
    }

    pub(crate) fn focus_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.secondary {
            return;
        }
        self.narrow = Narrow::List;
        self.save_phone_screen(false, cx);
        self.sidebar.update(cx, |list, cx| list.show_search(window, cx));
        cx.notify();
    }

    // An invitation pasted into a chat opens the join confirmation.
    fn join_pasted(&mut self, window: &mut Window, cx: &mut App) {
        let code = self
            .composer
            .update(cx, |composer, _| composer.invitation.take());
        self.new_chat.update(cx, |new_chat, cx| {
            new_chat.enter_code(code, window, cx)
        });
    }

    pub(crate) fn find(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.has_chat(cx) {
            return;
        }
        self.search.update(cx, |search, cx| search.show(window, cx));
        if crate::mobile::is_phone(cx) {
            window.request_virtual_keyboard();
        }
    }

    /// Opens the info panel; a second call leaves it open.
    pub(crate) fn show_info(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.has_chat(cx)
            || self.saved_open(cx)
            || self.info.read(cx).open
        {
            return;
        }
        if crate::mobile::is_phone(cx)
            && crate::mobile::native_member_menus(cx)
        {
            let state = &self.bridge.read(cx).session.state;
            if let Some(chat) =
                state.active_chat_of(self.view).filter(|chat| {
                    matches!(
                        chat.kind,
                        im_core::group::GroupKind::Direct
                            | im_core::group::GroupKind::Group
                    )
                })
            {
                let token = crate::mobile::native_menu_token();
                self.native_info = Some((token, chat.id.clone()));
                crate::mobile::present_member_menu(token, cx);
                cx.notify();
                return;
            }
        }
        if crate::mobile::is_phone(cx) && !cx.reduce_motion() {
            self.phone_info_open = Some(cx.spawn(async |this, cx| {
                cx.background_executor().timer(CHAT_OPEN).await;
                let _ = this.update(cx, |shell, cx| {
                    shell.phone_info_open = None;
                    cx.notify();
                });
            }));
        }
        self.info.update(cx, |info, cx| info.toggle(window, cx));
        cx.notify();
    }

    pub(super) fn close_info(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.phone_info_close.is_some() {
            return;
        }
        self.phone_info_open = None;
        if !crate::mobile::is_phone(cx) || cx.reduce_motion() {
            self.finish_info_close(window, cx);
            return;
        }
        self.dismiss_keyboard(window, cx);
        self.phone_info_close =
            Some(cx.spawn_in(window, async |this, cx| {
                cx.background_executor().timer(PHONE_NAV_CLOSE).await;
                let _ = cx.update(|window, cx| {
                    let _ = this.update(cx, |shell, cx| {
                        shell.finish_info_close(window, cx);
                    });
                });
            }));
        cx.notify();
    }

    fn finish_info_close(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.phone_info_close = None;
        self.phone_back_offset = px(0.);
        self.info.update(cx, |info, cx| {
            if info.open {
                info.toggle(window, cx);
            }
        });
        cx.notify();
    }

    pub(super) fn dismiss_chat_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.chat_settings_close.is_some() {
            return;
        }
        self.dismiss_keyboard(window, cx);
        if cx.reduce_motion() {
            self.chat_appearance = None;
        } else {
            self.chat_settings_close =
                Some(super::settings_exit(window, cx, |this, _, cx| {
                    this.chat_settings_close = None;
                    this.chat_appearance = None;
                    cx.notify();
                }));
        }
        cx.notify();
    }

    pub(crate) fn show_devices(&mut self, cx: &mut Context<Self>) {
        let view = self.view;
        perform_in(&self.bridge, view, Action::ShowDevices, cx);
    }

    pub(crate) fn show_status(&mut self, cx: &mut Context<Self>) {
        perform_in(&self.bridge, self.view, Action::Status, cx);
    }

    fn moving_surface(
        kind: usize,
        offset: Pixels,
        background: gpui::Hsla,
        content: impl IntoElement,
        window: &Window,
        cx: &App,
    ) -> gpui::Div {
        let mut surface = div()
            .absolute()
            .top_0()
            .left(offset)
            .size_full()
            .flex()
            .bg(background)
            .occlude();
        if crate::mobile::is_phone(cx) {
            let safe = crate::mobile::content_bounds(window, cx);
            let size = window.viewport_size();
            let selector = if kind == crate::phone_mask::CHAT {
                "phone-chat-mask"
            } else {
                "phone-info-mask"
            };
            surface = surface
                .debug_selector(move || selector.into())
                .top(-safe.origin.y)
                .left(offset - safe.origin.x)
                .w(size.width)
                .h(size.height)
                .pl(safe.origin.x)
                .pt(safe.origin.y)
                .pr(size.width - safe.origin.x - safe.size.width)
                .pb(size.height - safe.origin.y - safe.size.height)
                .overflow_hidden()
                .child(crate::phone_mask::marker(kind));
        }
        surface.child(content)
    }

    fn chat_column(
        &self,
        shown: &Layout,
        info_offset: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let state = &self.bridge.read(cx).session.state;
        let active = state.view_in(self.view).active.as_deref();
        let background = super::appearance::surface(
            &state.appearance,
            active,
            cx.theme().background,
            cx,
        );
        let search = self.search.read(cx);
        let phone_search = crate::mobile::is_phone(cx) && search.open;
        // The code-send confirmation is rendered by the composer itself.
        let phone_dialog = crate::mobile::is_phone(cx)
            && state.view_in(self.view).code_confirm.is_none()
            && self.layers(window, cx).contains(&Layer::Dialog);
        let results = phone_search && search.results;
        let mut column = div()
            .relative()
            .bg(background)
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .when(!phone_search, |column| {
                column.child(self.header(shown, window, cx))
            })
            .child(self.search.clone())
            .when(!results, |column| column.child(self.feed.clone()))
            .when(!phone_search && !phone_dialog, |column| {
                column.child(self.composer.clone())
            });
        if phone_search {
            if let Some(arrows) =
                SearchBar::floating_arrows(&self.search, window, cx)
            {
                column = column.child(arrows);
            }
        }
        if shown.info == Info::Over {
            let back = back_button("info-back", cx)
                .debug_selector(|| "info-back".into())
                .label("Info")
                .on_click(cx.listener(|this, _, window, cx| {
                    if !this.take_drag() {
                        this.close_info(window, cx);
                    }
                }));
            let t = theme::text_tokens(cx);
            // the bar has the height and the inset of the chat header,
            // so that the window buttons of a chat window stay clear.
            let bar = div()
                .h(t.header_height)
                .flex_none()
                .px(t.space[1])
                .when(self.secondary, |bar| {
                    bar.pl(px(windows::TRAFFIC_LIGHTS))
                })
                .flex()
                .items_center()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(
                        |this, event: &gpui::MouseDownEvent, _, _| {
                            this.press_bar(event.position)
                        },
                    ),
                )
                .on_mouse_move(cx.listener(|this, event, window, _| {
                    this.move_bar(event, window)
                }))
                .child(back);
            // occlude: a click on the overlay never reaches the header
            // under it, which would open info again or leave the chat.
            let panel = div()
                .id("info-over")
                .debug_selector(|| "info-over".into())
                .size_full()
                .flex()
                .flex_col()
                .bg(background)
                .child(bar)
                .child(div().flex_1().min_h_0().child(self.info.clone()));
            let panel = Self::moving_surface(
                crate::phone_mask::INFO,
                info_offset,
                background,
                panel,
                window,
                cx,
            );
            let left = if crate::mobile::is_phone(cx) {
                -crate::mobile::content_bounds(window, cx).origin.x
            } else {
                px(0.)
            };
            column = if self.phone_info_close.is_some() {
                let width = window.viewport_size().width;
                column.child(panel.with_animation(
                    "phone-info-close",
                    Animation::new(PHONE_NAV_CLOSE),
                    move |panel, progress| {
                        let progress = 1. - (1. - progress).powi(3);
                        panel.left(
                            left + info_offset
                                + (width - info_offset) * progress,
                        )
                    },
                ))
            } else if self.phone_info_open.is_some() && !cx.reduce_motion()
            {
                let width = window.viewport_size().width;
                column.child(panel.with_animation(
                    "phone-info-open",
                    Animation::new(CHAT_OPEN),
                    move |panel, progress| {
                        panel.left(left + width * (1. - progress).powi(3))
                    },
                ))
            } else {
                column.child(panel)
            };
        }
        column
    }

    fn drag(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.dragging && event.dragging() {
            self.list_width = clamp_list(f32::from(event.position.x));
            cx.notify();
        } else if self.dragging {
            self.drop_border();
        }
    }

    fn drop_border(&mut self) {
        if !self.dragging {
            return;
        }
        self.dragging = false;
        let width = self.list_width;
        let saved = GuiSettings::update(&self.profile, |s| {
            s.list_width = Some(width)
        });
        if saved.is_err() {
            tracing::warn!("gui.json not saved");
        }
    }
}

impl Render for Shell {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if self.secondary && self.covered(cx) {
            let theme = cx.theme();
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme.background)
                .text_color(theme.muted_foreground)
                .child("tnom is locked; unlock it in the main window");
        }
        if crate::mobile::is_phone(cx) && !self.has_chat(cx) {
            self.narrow = Narrow::List;
        }
        let mut shown = self.layout(window, cx);
        // An Info column with no space left closes: as a layer it would
        // hide the chat that the person reads.
        let was_column =
            self.last_layout.is_some_and(|l| l.info == Info::Column);
        if was_column && shown.info == Info::Over {
            self.info.update(cx, |info, cx| info.toggle(window, cx));
            shown = self.layout(window, cx);
        }
        self.last_layout = Some(shown);
        let offset = self.phone_back_offset;
        let opening = shown.back
            && self.phone_open_timer.is_some()
            && !cx.reduce_motion();
        let closing = shown.back
            && self.phone_chat_close.is_some()
            && !cx.reduce_motion();
        let (chat_offset, info_offset) = if offset > px(0.) {
            match self.layers(window, cx).last() {
                Some(Layer::InfoOver) => (px(0.), offset),
                None if shown.back => (offset, px(0.)),
                _ => (px(0.), px(0.)),
            }
        } else {
            (px(0.), px(0.))
        };
        let phone = crate::mobile::is_phone(cx);
        crate::phone_mask::active(
            crate::phone_mask::CHAT,
            phone && (opening || closing || chat_offset > px(0.)),
        );
        crate::phone_mask::active(
            crate::phone_mask::INFO,
            phone
                && shown.info == Info::Over
                && (self.phone_info_open.is_some()
                    || self.phone_info_close.is_some()
                    || info_offset > px(0.)),
        );
        // a closed menu or a chat that moved away leaves no focus, and
        // with no focus no key reaches the window.
        if window.focused(cx).is_none() {
            cx.defer_in(window, |this, window, cx| {
                this.focus_default(window, cx)
            });
        }
        self.guard_composer(window, cx);
        let theme = cx.theme();
        let background = super::appearance::surface(
            &self.bridge.read(cx).session.state.appearance,
            None,
            theme.background,
            cx,
        );
        let chat_background = super::appearance::surface(
            &self.bridge.read(cx).session.state.appearance,
            self.bridge
                .read(cx)
                .session
                .state
                .view_in(self.view)
                .active
                .as_deref(),
            theme.background,
            cx,
        );
        let list_background = super::appearance::surface(
            &self.bridge.read(cx).session.state.appearance,
            None,
            theme.sidebar,
            cx,
        );
        let border = theme.border;
        let mut screen = self
            .key_handlers(div(), cx)
            .relative()
            .size_full()
            .when(
                !phone
                    && (opening
                        || closing
                        || offset > px(0.)
                        || self.phone_info_open.is_some()
                        || self.phone_info_close.is_some()),
                |screen| screen.overflow_hidden(),
            )
            .flex()
            .bg(background)
            .on_mouse_move(
                cx.listener(|this, event, _, cx| this.drag(event, cx)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.drop_border()),
            )
            .child(
                div().absolute().size_0().track_focus(&self.sheet_focus),
            );
        if phone
            && (opening
                || closing
                || offset > px(0.)
                || self.phone_info_open.is_some()
                || self.phone_info_close.is_some())
        {
            let safe = crate::mobile::content_bounds(window, cx);
            let viewport = window.viewport_size();
            let underlay = if opening || closing || chat_offset > px(0.) {
                list_background
            } else {
                chat_background
            };
            screen = screen.child(
                div()
                    .absolute()
                    .left(-safe.origin.x)
                    .top(-safe.origin.y)
                    .w(viewport.width)
                    .h(viewport.height)
                    .bg(underlay),
            );
        }
        if shown.list || opening || closing || chat_offset > px(0.) {
            let list = div()
                .debug_selector(|| "back-preview-list".into())
                .when(phone, |list| list.min_w_0())
                .h_full()
                .child(self.sidebar.clone());
            let list = if shown.chat && shown.list {
                list.w(px(self.list_width)).flex_none()
            } else {
                list.flex_1()
            };
            screen = screen.child(list);
            if shown.chat && shown.list {
                screen = screen.child(
                    div()
                        .id("list-border")
                        .w(px(4.))
                        .h_full()
                        .flex_none()
                        .cursor_col_resize()
                        .border_l_1()
                        .border_color(border)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, _| {
                                this.dragging = true
                            }),
                        ),
                );
            }
        }
        if shown.chat {
            let chat = self.chat_column(&shown, info_offset, window, cx);
            if opening || closing || chat_offset > px(0.) {
                let chat = Self::moving_surface(
                    crate::phone_mask::CHAT,
                    chat_offset,
                    chat_background,
                    chat,
                    window,
                    cx,
                );
                let left = if phone {
                    -crate::mobile::content_bounds(window, cx).origin.x
                } else {
                    px(0.)
                };
                if opening {
                    let width = window.viewport_size().width;
                    screen = screen.child(chat.with_animation(
                        ("phone-open-chat", self.phone_open_sequence),
                        Animation::new(CHAT_OPEN),
                        move |chat, progress| {
                            chat.left(
                                left + width * (1. - progress).powi(3),
                            )
                        },
                    ));
                } else if closing {
                    let width = window.viewport_size().width;
                    screen = screen.child(chat.with_animation(
                        ("phone-close-chat", self.phone_open_sequence),
                        Animation::new(PHONE_NAV_CLOSE),
                        move |chat, progress| {
                            let remaining = (1. - progress).powi(3);
                            chat.left(
                                left + width
                                    - (width - chat_offset) * remaining,
                            )
                        },
                    ));
                } else {
                    screen = screen.child(chat);
                }
            } else {
                screen = screen.child(chat);
            }
        }
        if shown.info == Info::Column {
            screen = screen.child(
                div()
                    .w(px(INFO_WIDTH))
                    .h_full()
                    .flex_none()
                    .child(self.info.clone()),
            );
        } else if shown.info == Info::Closed
            && shown.chat
            && crate::mobile::is_phone(cx)
        {
            screen = screen.child(self.info.clone());
        }
        screen =
            screen.child(self.toast.clone()).child(self.verify.clone());
        if let Some(status) =
            status_sheet(&self.bridge, self.view, window, cx)
        {
            screen = screen.child(status);
        }
        if let Some(ask) = delete_here_sheet(&self.bridge, self.view, cx) {
            screen = screen.child(ask);
        }
        if let Some(menu) = self.chat_menu_element() {
            screen = screen.child(menu);
        }
        if let Some(actions) = self.phone_chat_actions_element(cx) {
            screen = screen.child(actions);
        }
        if let Some(chat) = &self.chat_appearance {
            let dismiss = cx.listener(|this, _, window, cx| {
                this.dismiss_chat_settings(window, cx);
            });
            let settings = self
                .info
                .update(cx, |info, cx| info.chat_settings_controls(cx));
            let appearance = super::appearance::controls(
                &self.bridge,
                self.view,
                Some(chat),
                cx,
            );
            let content = div()
                .flex()
                .flex_col()
                .gap_3()
                .debug_selector(|| "chat-appearance".into())
                .child(settings)
                .child(appearance);
            screen = screen.child(super::settings_layer(
                "Chat settings",
                content,
                self.chat_settings_close.is_some(),
                move |window, cx| dismiss(&(), window, cx),
                cx,
            ));
        }
        if let Some((_, info, codes)) = &self.action_forms {
            screen = screen.child(info.clone()).child(codes.clone());
        }
        screen
            .child(self.new_chat.clone())
            .child(self.devices.clone())
            .child(self.recovery.clone())
            .child(self.comeback.clone())
            .child(self.about.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::Shell;
    use crate::bridge::Bridge;
    use crate::model::chat_menu::ChatAction;
    use crate::model::layout::Narrow;
    use crate::views::NativeComposerEvent;
    use gpui::{px, AppContext, ClipboardItem, TestAppContext};
    use im_app::action::Action;
    use im_app::view::ViewId;
    use im_app::worker::Event;
    use im_core::client::{ChatView, Setup, Snapshot, Verification};
    use im_core::group::{GroupKind, Rights};

    fn chat(id: &str, setup: Setup) -> ChatView {
        ChatView {
            restored: false,
            saved: false,
            id: id.into(),
            label: format!("Chat {id}"),
            setup,
            verification: Verification::Verified,
            verification_code: "1111".into(),
            messages: Vec::new(),
            draft: String::new(),
            problem: None,
            unread: 0,
            first_unread: None,
            kind: GroupKind::Direct,
            members: Vec::new(),
            title: String::new(),
            role: None,
            requests: Vec::new(),
            request_code: None,
            invites: Vec::new(),
            can_create: true,
            asks: Vec::new(),
            peer_access: None,
            return_waits: Vec::new(),
            returning: None,
            unproved: None,
            rights: Rights(0),
            admin_rights: Rights(0),
            history_differs: false,
            own_name: None,
            gateway: String::new(),
        }
    }

    fn bridge(
        cx: &mut TestAppContext,
        dir: &tempfile::TempDir,
        select: bool,
    ) -> gpui::Entity<Bridge> {
        cx.update(|cx| {
            gpui_component::init(cx);
            super::bind_keys(cx);
        });
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        bridge.session.state.apply(Event::Ready(Snapshot {
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            has_self: true,
            has_access: true,
            chats: vec![
                chat("a", Setup::Pending),
                chat("b", Setup::Ready),
            ],
            own_label: String::new(),
            server: String::new(),
            gateways: Vec::new(),
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            transfers: Vec::new(),
            history: None,
        }));
        bridge.session.state.connection_pending = false;
        if select {
            bridge.session.perform(Action::SelectChat("a".into()));
        }
        cx.new(|_| bridge)
    }

    // A chat with a pending setup refuses a send with a notice, so the
    // notice shows that the composer performed `Action::Send`.
    fn open(
        cx: &mut TestAppContext,
        dir: &tempfile::TempDir,
    ) -> gpui::Entity<Bridge> {
        bridge(cx, dir, true)
    }

    fn notice(
        bridge: &gpui::Entity<Bridge>,
        cx: &TestAppContext,
    ) -> String {
        bridge.read_with(cx, |bridge, _| {
            let notice = bridge.session.state.notice.as_ref();
            notice.map(|n| n.text.clone()).unwrap_or_default()
        })
    }

    fn main_shell(
        bridge: gpui::Entity<Bridge>,
        cx: &mut TestAppContext,
    ) -> (gpui::Entity<Shell>, &mut gpui::VisualTestContext) {
        cx.add_window_view(|window, cx| {
            Shell::new(bridge, ViewId::MAIN, false, window, cx)
        })
    }

    #[gpui::test]
    fn phone_private_title_is_centered_without_a_subtitle(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_reduce_motion(true);
        });
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        bridge.update(cx, |b, _| {
            b.session.state.online = Some(true);
            b.session.state.connecting = false;
            b.session.state.snapshot.chats[0].verification =
                im_core::client::Verification::Verified;
            for gateway in &mut b.session.state.snapshot.gateways {
                gateway.confirmed = true;
                gateway.problem = None;
            }
        });
        let (_, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.run_until_parked();
        let title = cx.debug_bounds("chat-header-title").unwrap();
        let header = cx.debug_bounds("chat-header-bar").unwrap();
        assert!((title.center().y - header.center().y).abs() < px(1.));
    }

    #[gpui::test]
    fn phone_saved_chat_has_no_chat_action_menu(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
        });
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        bridge.update(cx, |b, _| {
            b.session.state.snapshot.chats[0].saved = true;
        });
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-more").is_none());
        cx.update(|window, cx| {
            screen.update(cx, |s, cx| {
                s.open_chat_menu(
                    "a".into(),
                    gpui::point(px(10.), px(10.)),
                    gpui::Anchor::TopLeft,
                    window,
                    cx,
                );
                assert!(s.phone_chat_actions_chat.is_none());
            });
        });
    }

    #[gpui::test]
    fn phone_service_connection_fits_narrow_headers_and_recovers(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_reduce_motion(true);
        });
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        bridge.update(cx, |bridge, _| {
            bridge.session.state.online = Some(false);
            bridge.session.state.connecting = false;
        });
        let (shell, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(320.), px(700.)));
        cx.run_until_parked();
        let status = cx.debug_bounds("chat-connection-progress").unwrap();
        let title = cx.debug_bounds("chat-header-title").unwrap();
        let header = cx.debug_bounds("chat-header").unwrap();
        let initial_header = header;
        assert!(cx.debug_bounds("sync-status-details").is_none());
        assert!(title.bottom() <= status.top());
        assert!(
            status.bottom() <= header.bottom(),
            "status={status:?} header={header:?} title={title:?}"
        );
        assert!(status.right() <= header.right());
        assert!(cx.debug_bounds("chat-connection-spinner").is_none());
        bridge.update(cx, |bridge, cx| {
            bridge.session.state.connecting = true;
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-connection-spinner").is_none());
        cx.update(|_, cx| {
            cx.set_reduce_motion(false);
            cx.refresh_windows();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-connection-spinner").is_some());
        assert_eq!(
            cx.debug_bounds("chat-header").unwrap(),
            initial_header
        );
        shell.update(cx, |s, cx| s.back(cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("app-connection-spinner").is_some());
        bridge.update(cx, |bridge, cx| {
            bridge.session.state.connecting = false;
            cx.notify();
        });
        cx.run_until_parked();
        let title = cx.debug_bounds("chat-list-title").unwrap();
        let status = cx.debug_bounds("app-connection-progress").unwrap();
        assert!((title.center().y - status.center().y).abs() < px(1.));
        assert!(title.right() <= status.left());
        let waiting_header = cx.debug_bounds("chat-list-header").unwrap();
        assert!(status.left() >= px(0.));
        assert!(
            status.right() <= px(320.),
            "status={status:?} header={:?} title={:?} plus={:?}",
            cx.debug_bounds("chat-list-header"),
            cx.debug_bounds("chat-list-title"),
            cx.debug_bounds("new-chat")
        );
        assert!(cx.debug_bounds("app-connection-spinner").is_none());
        bridge.update(cx, |bridge, cx| {
            bridge.session.state.connecting = true;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(
            cx.debug_bounds("chat-list-header").unwrap(),
            waiting_header
        );
        cx.update(|_, cx| {
            cx.set_global(crate::mobile::TextSizes {
                body: px(34.),
                footnote: px(30.),
                subheadline: px(34.),
                headline: px(34.),
                accessibility: true,
            });
            cx.refresh_windows();
        });
        cx.run_until_parked();
        let viewport = cx.update(|window, _| window.viewport_size());
        assert_eq!(viewport.width, px(320.));
        let status = cx.debug_bounds("app-connection-progress").unwrap();
        let header = cx.debug_bounds("chat-list-header").unwrap();
        let title = cx.debug_bounds("chat-list-title").unwrap();
        assert!((title.center().y - status.center().y).abs() < px(1.));
        assert!(status.bottom() <= header.bottom());
        assert!(
            status.right() <= px(320.),
            "status={status:?} header={:?} title={:?} plus={:?}",
            cx.debug_bounds("chat-list-header"),
            cx.debug_bounds("chat-list-title"),
            cx.debug_bounds("new-chat")
        );
        bridge.update(cx, |bridge, cx| {
            bridge.session.state.online = Some(true);
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("app-connection-progress").is_none());
        let title = cx.debug_bounds("chat-list-title").unwrap();
        let status = cx.debug_bounds("connection-indicator").unwrap();
        let plus = cx.debug_bounds("new-chat").unwrap();
        assert!((title.center().y - status.center().y).abs() < px(1.));
        assert!(title.right() <= status.left());
        assert!(status.right() <= plus.left());
    }

    #[gpui::test]
    fn phone_tor_connection_is_shown_in_chat_and_list_headers(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_reduce_motion(true);
        });
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        bridge.update(cx, |bridge, _| {
            let state = &mut bridge.session.state;
            let mut gateway = crate::model::fixtures::gateway(1, "tor");
            gateway.endpoint = "example.onion:443".into();
            state.snapshot.gateways = vec![gateway];
            state.snapshot.chats[0].gateway = "tor".into();
            state.tor = im_app::state::TorStatus::Connecting(37);
            state.connecting = true;
        });
        let (shell, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(390.), px(900.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-connection-progress").is_some());
        shell.update(cx, |s, cx| s.back(cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("app-connection-progress").is_some());
        bridge.update(cx, |bridge, cx| {
            bridge.session.state.tor = im_app::state::TorStatus::Ready;
            bridge.session.state.connecting = false;
            bridge.session.state.online = Some(true);
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("app-connection-progress").is_none());
    }

    fn check_feed_tap(
        cx: &mut TestAppContext,
        phone: bool,
        message: bool,
        expected_dismissals: usize,
    ) {
        use super::FeedEvent;
        use gpui::Focusable;
        use std::cell::Cell;
        use std::rc::Rc;

        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        if phone {
            cx.update(|cx| {
                cx.set_global(crate::mobile::Mobile::default())
            });
        }
        if message {
            bridge.update(cx, |bridge, _| {
                bridge.session.state.snapshot.chats[0].messages.push(
                    crate::model::fixtures::message("m1", "hello", true),
                );
            });
        }
        let (screen, cx) = main_shell(bridge.clone(), cx);
        let dismissals = Rc::new(Cell::new(0));
        let seen = dismissals.clone();
        let _events = cx.update(|_, cx| {
            let feed = screen.read_with(cx, |s, _| s.feed.clone());
            cx.subscribe(&feed, move |_, event, _| {
                if matches!(event, FeedEvent::DismissKeyboard) {
                    seen.set(seen.get() + 1);
                }
            })
        });
        cx.simulate_resize(gpui::size(px(393.), px(600.)));
        cx.run_until_parked();
        cx.simulate_input("keep this draft");
        let selector = if message { "bubble-m1" } else { "message-feed" };
        let bounds = cx.debug_bounds(selector).expect("feed target");
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
        assert_eq!(
            dismissals.get(),
            expected_dismissals,
            "keyboard dismissal requests"
        );
        cx.update(|window, cx| {
            let composer = screen.read(cx).composer.read(cx);
            assert!(
                !composer
                    .input
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window),
                "a feed tap leaves the composer"
            );
            assert_eq!(
                bridge.read(cx).session.state.draft("a"),
                "keep this draft"
            );
            screen.update(cx, |screen, cx| {
                screen.focus_composer(window, cx)
            });
        });
        cx.simulate_input(" and continue");
        assert_eq!(
            bridge.read_with(cx, |b, _| {
                b.session.state.draft("a").to_owned()
            }),
            "keep this draft and continue"
        );
    }

    #[gpui::test]
    fn phone_feed_tap_leaves_input_and_keeps_draft(
        cx: &mut TestAppContext,
    ) {
        check_feed_tap(cx, true, false, 1);
    }

    #[gpui::test]
    fn phone_input_ring_follows_keyboard_and_touch(
        cx: &mut TestAppContext,
    ) {
        use gpui::Focusable;
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(844.)));
        cx.run_until_parked();
        cx.update(|window, cx| {
            screen.update(cx, |screen, cx| {
                screen.focus_composer(window, cx);
            });
        });
        let ring = |cx: &mut gpui::VisualTestContext| {
            cx.update(|window, cx| {
                crate::mobile::focus_visible(window, cx)
            })
        };
        assert!(!ring(cx), "initial phone focus must not draw a ring");
        keys(cx, "left");
        assert!(ring(cx), "keyboard navigation shows the input ring");
        cx.simulate_input("keep draft");
        let field = cx.debug_bounds("message-input-frame").unwrap();
        for phase in [gpui::TouchPhase::Started, gpui::TouchPhase::Ended] {
            cx.simulate_event(gpui::TouchEvent {
                id: gpui::TouchId(55),
                phase,
                position: field.center(),
                ..Default::default()
            });
        }
        cx.run_until_parked();
        assert!(
            !ring(cx),
            "touch hides the ring without blurring the input"
        );
        cx.update(|window, cx| {
            let input = screen.read(cx).composer.read(cx).input.clone();
            assert!(input.read(cx).focus_handle(cx).is_focused(window));
            assert_eq!(input.read(cx).value().as_str(), "keep draft");
        });
        keys(cx, "left");
        assert!(ring(cx));
    }

    #[gpui::test]
    fn phone_send_appears_only_for_nonblank_text(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.run_until_parked();
        let empty = cx.debug_bounds("message-input-frame").unwrap();
        assert!(cx.debug_bounds("mobile-send").is_none());
        screen.update_in(cx, |s, window, cx| s.focus_composer(window, cx));
        cx.simulate_input("   ");
        cx.run_until_parked();
        assert!(cx.debug_bounds("mobile-send").is_none());
        cx.simulate_input("hello");
        cx.run_until_parked();
        let field = cx.debug_bounds("message-input-frame").unwrap();
        let send = cx.debug_bounds("mobile-send").unwrap();
        assert_eq!(field.size.height, send.size.height);
        assert_eq!(field.center().y, send.center().y);
        assert_eq!(field.size.height, empty.size.height);
        keys(cx, "cmd-a backspace");
        assert!(cx.debug_bounds("mobile-send").is_none());
    }

    #[gpui::test]
    fn phone_settings_open_from_the_list_and_chat_info(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (shell, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        let click = |cx: &mut gpui::VisualTestContext, name| {
            cx.run_until_parked();
            let at = cx.debug_bounds(name).unwrap().center();
            cx.simulate_click(at, Default::default());
            cx.run_until_parked();
        };
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| shell.show_info(window, cx));
        });
        click(cx, "chat-settings");
        assert!(cx.debug_bounds("chat-appearance").is_some());

        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.chat_appearance = None;
                shell.open_list(window, cx);
            });
        });
        assert!(cx.debug_bounds("app-settings").is_none());
        click(cx, "new-chat");
        click(cx, "actions-settings");
        assert!(cx.debug_bounds("devices-sheet").is_some());
    }

    #[gpui::test]
    fn phone_message_tap_dismisses_once_and_keeps_draft(
        cx: &mut TestAppContext,
    ) {
        check_feed_tap(cx, true, true, 1);
    }

    #[gpui::test]
    fn desktop_feed_tap_does_not_request_keyboard_dismissal(
        cx: &mut TestAppContext,
    ) {
        check_feed_tap(cx, false, false, 0);
    }

    #[gpui::test]
    fn phone_return_inserts_a_line_and_command_return_sends(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (shell, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(393.), px(600.)));
        cx.run_until_parked();
        cx.simulate_input("hello");
        cx.simulate_keystrokes("enter");
        cx.simulate_input("שלום");
        cx.run_until_parked();
        assert_eq!(notice(&bridge, cx), "");
        assert_eq!(
            bridge.read_with(cx, |b, _| {
                b.session.state.draft("a").to_owned()
            }),
            "hello\nשלום"
        );
        cx.update(|window, cx| {
            let focus = shell.read(cx).feed.read(cx).focus.clone();
            focus.focus(window, cx);
        });
        cx.simulate_keystrokes("cmd-enter");
        assert_eq!(notice(&bridge, cx), "");
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| shell.focus_composer(window, cx))
        });
        cx.simulate_keystrokes("cmd-enter");
        cx.run_until_parked();
        assert_eq!(notice(&bridge, cx), "Setup pending; draft kept");
    }

    #[gpui::test]
    fn phone_escape_steps_back_through_info_and_chat(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (shell, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(393.), px(700.)));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.run_until_parked();
        cx.simulate_input("keep this draft");
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| shell.show_info(window, cx));
        });
        cx.run_until_parked();
        let at = cx.debug_bounds("chat-settings").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-appearance").is_some());

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-appearance").is_none());
        assert!(cx.debug_bounds("info-over").is_some());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("info-over").is_none());
        assert!(cx.debug_bounds("message-feed").is_some());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("message-feed").is_none());
        assert!(cx.debug_bounds("new-chat").is_some());
        assert_eq!(
            bridge.read_with(cx, |b, _| {
                b.session.state.draft("a").to_owned()
            }),
            "keep this draft"
        );
    }

    #[gpui::test]
    fn phone_leaving_a_group_closes_info_and_returns_to_the_list(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = group_shell(cx, &dir);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (shell, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(393.), px(700.)));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.run_until_parked();
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| shell.show_info(window, cx));
        });
        cx.run_until_parked();
        assert!(shell.read_with(cx, |shell, cx| shell.info.read(cx).open));
        let leave = cx.debug_bounds("leave").expect("leave button");
        cx.simulate_click(leave.center(), Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("leave-sheet").is_some());
        let confirm =
            cx.debug_bounds("leave-yes").expect("leave confirmation");
        cx.simulate_click(confirm.center(), Default::default());
        cx.run_until_parked();
        assert!(bridge.read_with(cx, |bridge, _| {
            bridge.session.state.leave_pending("g")
        }));
        bridge.update(cx, |bridge, cx| {
            let mut snapshot = bridge.session.state.snapshot.clone();
            snapshot.chats = vec![crate::model::fixtures::group(
                "other",
                "Other",
                im_core::group::Rights::ALL,
            )];
            bridge.session.state.apply(Event::ChatLeft(
                "g".into(),
                "You left the group",
                snapshot,
            ));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(!shell.read_with(cx, |shell, cx| shell.info.read(cx).open));
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.narrow),
            Narrow::List
        );
        assert!(cx.debug_bounds("info-over").is_none());
        assert!(cx.debug_bounds("message-feed").is_none());
        assert!(cx.debug_bounds("new-chat").is_some());
    }

    #[gpui::test]
    fn enter_in_the_composer_performs_send(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.run_until_parked();
        cx.simulate_input("hello");
        cx.simulate_keystrokes("shift-enter");
        cx.simulate_input("there");
        assert_eq!(notice(&bridge, cx), "");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(notice(&bridge, cx), "Setup pending; draft kept");
        let draft = bridge.read_with(cx, |bridge, _| {
            bridge.session.state.draft("a").to_owned()
        });
        assert_eq!(draft, "hello\nthere");
        screen.read_with(cx, |screen, cx| {
            let composer = screen.composer.read(cx);
            assert_eq!(composer.model.text.as_str(), "hello\nthere");
        });
    }

    #[gpui::test]
    fn a_leave_on_a_down_server_asks_to_delete_here(
        cx: &mut TestAppContext,
    ) {
        use im_app::worker::Event;
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        let (_screen, cx) = main_shell(bridge.clone(), cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("delete-here-sheet").is_none());
        bridge.update(cx, |bridge, cx| {
            bridge.session.state.apply(Event::ServerDown("a".into()));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("delete-here-sheet").is_some());
        let at = cx.debug_bounds("delete-here-yes").expect("yes").center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert_eq!(performed(&bridge, cx).last().unwrap(), "DeleteHere");
        assert!(cx.debug_bounds("delete-here-sheet").is_none());
    }

    #[gpui::test]
    fn phone_connection_opens_status_details(cx: &mut TestAppContext) {
        use im_app::state::Panel;
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.update(|window, cx| {
            screen.update(cx, |screen, cx| screen.open_list(window, cx));
        });
        cx.run_until_parked();
        let indicator =
            cx.debug_bounds("connection-indicator").unwrap().center();
        cx.simulate_click(indicator, Default::default());
        cx.run_until_parked();
        assert!(bridge.read_with(cx, |bridge, _| {
            matches!(bridge.session.state.view().panel, Panel::Status)
        }));
    }

    #[gpui::test]
    fn enter_closes_the_status_sheet(cx: &mut TestAppContext) {
        use im_app::state::Panel;
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        let (_screen, cx) = main_shell(bridge.clone(), cx);
        cx.run_until_parked();
        bridge.update(cx, |bridge, cx| {
            bridge.session.perform(Action::Status);
            cx.notify();
        });
        cx.run_until_parked();
        let panel = |cx: &mut gpui::VisualTestContext| {
            bridge.read_with(cx, |bridge, _| {
                let state = &bridge.session.state;
                matches!(state.view_in(ViewId::MAIN).panel, Panel::Status)
            })
        };
        assert!(panel(cx), "the Status sheet is open");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(!panel(cx), "Enter closes the Status sheet");
    }

    #[gpui::test]
    fn a_pasted_code_stays_and_join_this_code_opens_enter_a_code(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        bridge.update(cx, |bridge, _| {
            bridge.session.perform(Action::SelectChat("b".into()))
        });
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.run_until_parked();
        let code = im_wire::voucher::VoucherCode {
            endpoint: "gw.test:7443".into(),
            pin: im_wire::Fixed([1; 32]),
            right: im_wire::Fixed([2; 32]),
        }
        .encode();
        let (head, tail) = code.split_at(30);
        let panel = format!("│ {head}\n│ {tail} │");
        cx.write_to_clipboard(ClipboardItem::new_string(panel.clone()));
        cx.simulate_keystrokes("cmd-v");
        cx.run_until_parked();
        screen.read_with(cx, |screen, cx| {
            let composer = screen.composer.read(cx);
            assert_eq!(composer.input.read(cx).value().as_ref(), panel);
            assert!(!screen.new_chat.read(cx).joining);
        });
        assert!(cx.debug_bounds("code-confirm-sheet").is_none());
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("code-confirm-sheet").is_some());
        assert_eq!(
            performed(&bridge, cx).last().map(|s| &s[..4]),
            Some("Send")
        );
        // Cancel keeps the text and closes the sheet.
        let at = cx.debug_bounds("code-cancel").expect("cancel").center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("code-confirm-sheet").is_none());
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let at = cx.debug_bounds("code-join").expect("join").center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("code-confirm-sheet").is_none());
        screen.read_with(cx, |screen, cx| {
            let composer = screen.composer.read(cx);
            assert_eq!(composer.model.text.as_str(), panel);
            let new_chat = screen.new_chat.read(cx);
            assert!(new_chat.joining);
            let field = new_chat.field.read(cx).value();
            assert_eq!(field.as_ref(), code.as_str());
        });
    }

    #[gpui::test]
    fn esc_closes_the_code_sheet_and_enter_under_it_sends_nothing(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        bridge.update(cx, |bridge, _| {
            bridge.session.perform(Action::SelectChat("b".into()))
        });
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.run_until_parked();
        let code = format!("see tnom:{}", "a".repeat(70));
        cx.simulate_input(&code);
        cx.simulate_keystrokes("enter enter enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("code-confirm-sheet").is_some());
        let sends = |cx: &mut gpui::VisualTestContext| {
            performed(&bridge, cx)
                .iter()
                .filter(|name| name.starts_with("Send "))
                .count()
        };
        assert_eq!(sends(cx), 1);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("code-confirm-sheet").is_none());
        let confirm = bridge.read_with(cx, |bridge, _| {
            bridge.session.state.view().code_confirm.is_some()
        });
        assert!(!confirm);
        cx.update(|window, cx| {
            let composer = screen.read(cx).composer.read(cx);
            assert_eq!(composer.model.text.as_str(), code);
            let input = composer.input.clone();
            assert!(gpui::Focusable::focus_handle(&input, cx)
                .is_focused(window));
        });
        assert_eq!(sends(cx), 1);
    }

    #[gpui::test]
    fn send_in_the_code_sheet_sends_the_code(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        bridge.update(cx, |bridge, _| {
            bridge.session.perform(Action::SelectChat("b".into()))
        });
        let (_screen, cx) = main_shell(bridge.clone(), cx);
        cx.run_until_parked();
        let code = format!("see tnom:{}", "a".repeat(70));
        cx.simulate_input(&code);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let at = cx.debug_bounds("code-send").expect("send").center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("code-confirm-sheet").is_none());
        let confirm = bridge.read_with(cx, |bridge, _| {
            bridge.session.state.view().code_confirm.is_some()
        });
        assert!(!confirm);
        let sends = performed(&bridge, cx)
            .iter()
            .filter(|name| name.starts_with("Send "))
            .count();
        assert_eq!(sends, 2);
    }

    #[gpui::test]
    fn up_in_an_empty_composer_shows_the_sent_text(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        let (screen, cx) = main_shell(bridge, cx);
        cx.run_until_parked();
        cx.simulate_input("hello");
        cx.simulate_keystrokes("enter cmd-a backspace");
        let field = |cx: &mut gpui::VisualTestContext| {
            screen.read_with(cx, |screen, cx| {
                let input = screen.composer.read(cx).input.read(cx);
                input.value().to_string()
            })
        };
        assert_eq!(field(cx), "");
        cx.simulate_keystrokes("up");
        assert_eq!(field(cx), "hello");
        cx.simulate_keystrokes("down");
        assert_eq!(field(cx), "");
    }

    #[gpui::test]
    fn cmd_k_focuses_the_search_field(cx: &mut TestAppContext) {
        use gpui::Focusable;
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        let (screen, cx) = main_shell(bridge, cx);
        cx.run_until_parked();
        cx.simulate_keystrokes("cmd-k");
        cx.update(|window, cx| {
            let search = screen.read(cx).sidebar.read(cx).search.clone();
            assert!(search.focus_handle(cx).is_focused(window));
        });
    }

    #[gpui::test]
    fn cmd_f_searches_and_esc_closes_the_bar(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.run_until_parked();
        cx.simulate_keystrokes("cmd-f");
        let open = |cx: &mut gpui::VisualTestContext| {
            screen.read_with(cx, |s, cx| s.search.read(cx).open)
        };
        assert!(open(cx));
        cx.simulate_input("hi");
        cx.simulate_keystrokes("enter up down escape");
        cx.run_until_parked();
        assert!(!open(cx));
        let performed =
            bridge.read_with(cx, |bridge, _| bridge.performed.clone());
        assert_eq!(performed, ["Search hi", "ClosePanel"]);
    }

    #[gpui::test]
    fn native_message_menu_keeps_pending_and_failed_text_copyable(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        bridge.update(cx, |b, _| {
            b.session.perform(Action::SelectChat("b".into()));
        });
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.run_until_parked();
        cx.simulate_input("keep this draft");
        let send = cx.debug_bounds("mobile-send").unwrap().center();
        cx.simulate_click(send, Default::default());
        cx.run_until_parked();
        let feed = screen.read_with(cx, |s, _| s.feed.clone());
        let at = cx.debug_bounds("send-preview-bubble").unwrap().center();
        let preview = bridge.read_with(cx, |b, _| {
            b.session.state.send_previews("b")[0].message.id.clone()
        });
        for failed in [false, true] {
            if failed {
                bridge.update(cx, |b, cx| {
                    b.session.state.apply(Event::PreviewSendFailed(
                        "b".into(),
                        preview.clone(),
                    ));
                    cx.notify();
                });
                cx.run_until_parked();
            }
            cx.update(|window, cx| {
                feed.update(cx, |f, cx| {
                    let selected = f
                        .native_prepare(at, window, cx)
                        .expect("pending or failed text has a menu");
                    assert!(!selected.can_delete);
                    assert!(f.native_action(selected.token, 1, cx));
                    assert_eq!(
                        cx.read_from_clipboard()
                            .unwrap()
                            .text()
                            .as_deref(),
                        Some("keep this draft")
                    );
                });
            });
        }
    }

    #[gpui::test]
    fn native_message_menu_allows_find_in_feed_but_not_results(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.run_until_parked();
        cx.update(|window, cx| {
            screen.update(cx, |shell, cx| {
                shell.search.update(cx, |search, cx| {
                    search.show(window, cx);
                    search.results = false;
                });
                assert!(shell.native_message_allowed(window, cx));
                shell.search.update(cx, |search, _| {
                    search.results = true;
                });
                assert!(!shell.native_message_allowed(window, cx));
            });
        });
    }

    #[gpui::test]
    fn native_input_chat_entry_keeps_software_keyboard_closed(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::NativeComposer);
        });
        let (screen, cx) = main_shell(bridge, cx);
        cx.run_until_parked();
        assert_eq!(
            screen.read_with(cx, |s, cx| s
                .composer
                .read(cx)
                .native
                .focus_request),
            0
        );
    }

    #[gpui::test]
    fn native_input_keeps_command_bindings_on_its_anchor(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::NativeComposer);
        });
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.simulate_keystrokes("cmd-f");
        cx.run_until_parked();
        assert!(screen.read_with(cx, |s, cx| s.search.read(cx).open));
    }

    #[gpui::test]
    fn native_input_send_flushes_before_preview_and_keeps_newer_draft(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        bridge.update(cx, |b, _| {
            b.session.perform(Action::SelectChat("b".into()));
        });
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::NativeComposer);
        });
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.run_until_parked();
        cx.update(|window, cx| {
            let composer = screen.read(cx).composer.clone();
            composer.update(cx, |c, cx| {
                let (token, rev) = (c.native.token, c.native.revision);
                assert!(c.native_event(
                    NativeComposerEvent {
                        token,
                        revision: rev,
                        sequence: 1,
                        text: "uncorrected",
                        command: 0,
                        height: 44.,
                        focused: true,
                    },
                    window,
                    cx,
                ));
                assert!(!c.native_event(
                    NativeComposerEvent {
                        token,
                        revision: rev,
                        sequence: 1,
                        text: "tnom:SU1MTkswMDQAAAAA",
                        command: 3,
                        height: 44.,
                        focused: true,
                    },
                    window,
                    cx,
                ));
            });
        });
        cx.run_until_parked();
        let send = cx.debug_bounds("mobile-send").unwrap().center();
        cx.simulate_click(send, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("send-preview-bubble").is_none());
        cx.update(|window, cx| {
            let composer = screen.read(cx).composer.clone();
            composer.update(cx, |c, cx| {
                assert_eq!(c.native.send_request, 1);
                let (token, rev) = (c.native.token, c.native.revision);
                assert!(c.native_event(
                    NativeComposerEvent {
                        token,
                        revision: rev,
                        sequence: 2,
                        text: "corrected 🌍",
                        command: 1,
                        height: 44.,
                        focused: true,
                    },
                    window,
                    cx,
                ));
                assert!(c.native_event(
                    NativeComposerEvent {
                        token,
                        revision: rev,
                        sequence: 3,
                        text: "next draft",
                        command: 0,
                        height: 44.,
                        focused: true,
                    },
                    window,
                    cx,
                ));
            });
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("send-preview-bubble").is_some());
        assert_eq!(
            bridge.read_with(cx, |b, _| b
                .session
                .state
                .draft("b")
                .to_owned()),
            "next draft"
        );
    }

    #[gpui::test]
    fn phone_send_shows_a_bubble_before_the_worker_replies(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        bridge.update(cx, |bridge, _| {
            bridge.session.perform(Action::SelectChat("b".into()));
        });
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.run_until_parked();
        cx.simulate_input("Send without waiting");
        let send = cx.debug_bounds("mobile-send").unwrap().center();
        cx.simulate_click(send, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("send-preview-bubble").is_some());
        assert!(cx.debug_bounds("message-send-failed").is_none());
        // Repeat the tap while the first write is still pending, then
        // continue typing before the worker returns.
        cx.simulate_click(send, Default::default());
        cx.simulate_input("Send failure");
        cx.run_until_parked();
        let first = bridge.read_with(cx, |bridge, _| {
            let sends = bridge
                .performed
                .iter()
                .filter(|action| action.starts_with("Send "))
                .count();
            assert_eq!(sends, 1);
            let previews = bridge.session.state.send_previews("b");
            assert_eq!(previews.len(), 1);
            assert_eq!(previews[0].message.text, "Send without waiting");
            previews[0].message.id.clone()
        });
        cx.simulate_click(send, Default::default());
        cx.run_until_parked();
        let second = bridge.read_with(cx, |bridge, _| {
            let previews = bridge.session.state.send_previews("b");
            assert_eq!(previews.len(), 2);
            assert_eq!(previews[1].message.text, "Send failure");
            previews[1].message.id.clone()
        });
        cx.simulate_input("A new draft");
        cx.run_until_parked();
        cx.update(|window, cx| {
            cx.set_reduce_motion(true);
            screen.update(cx, |shell, cx| {
                shell.open_list(window, cx);
                shell.open_chat("a".into(), window, cx);
            });
        });
        cx.run_until_parked();
        assert_eq!(active(&bridge, cx).as_deref(), Some("a"));
        cx.update(|window, cx| {
            screen.update(cx, |shell, cx| {
                shell.open_list(window, cx);
                shell.open_chat("b".into(), window, cx);
            });
        });
        cx.run_until_parked();
        assert_eq!(active(&bridge, cx).as_deref(), Some("b"));
        assert_eq!(
            bridge.read_with(cx, |bridge, _| {
                bridge.session.state.send_previews("b").len()
            }),
            2
        );

        bridge.update(cx, |bridge, cx| {
            let state = &mut bridge.session.state;
            let mut snapshot = state.snapshot.clone();
            snapshot.chats[1].messages.push(
                crate::model::fixtures::message(
                    "m",
                    "Send without waiting",
                    true,
                ),
            );
            state.apply(Event::PreviewSent("b".into(), first, snapshot));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("bubble-m").is_some());
        assert!(cx.debug_bounds("send-preview-bubble").is_some());
        assert!(bridge.read_with(cx, |bridge, _| {
            bridge.session.state.draft("b") == "A new draft"
                && bridge.session.state.send_previews("b").len() == 1
                && bridge.session.state.snapshot.chats[1].messages.len()
                    == 1
        }));
        cx.update(|_, cx| {
            let composer = screen.read(cx).composer.read(cx);
            assert_eq!(
                composer.input.read(cx).value().as_str(),
                "A new draft"
            );
        });

        bridge.update(cx, |bridge, cx| {
            bridge
                .session
                .state
                .apply(Event::PreviewSendFailed("b".into(), second));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("message-send-failed").is_some());
        assert!(bridge.read_with(cx, |bridge, _| {
            bridge.session.state.draft("b") == "A new draft"
                && bridge.session.state.send_previews("b").is_empty()
        }));
    }

    #[gpui::test]
    fn phone_chat_search_updates_live_and_steps_through_hits(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        bridge.update(cx, |b, _| {
            b.session.state.snapshot.chats[0].messages.push(
                crate::model::fixtures::message(
                    "m1",
                    "Find me and find this",
                    false,
                ),
            );
        });
        let (_, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-text-search").is_none());

        let click = |cx: &mut gpui::VisualTestContext, selector| {
            let at = cx.debug_bounds(selector).unwrap().center();
            cx.simulate_click(at, Default::default());
            cx.run_until_parked();
        };
        click(cx, "find-in-chat");
        assert!(cx.debug_bounds("chat-header").is_none());
        let close = cx.debug_bounds("close-chat-search").unwrap();
        assert_eq!(close.right(), px(378.));
        cx.simulate_input("find");
        cx.run_until_parked();
        let current = |cx: &mut gpui::VisualTestContext| {
            bridge.read_with(cx, |b, _| {
                let search =
                    b.session.state.view().search.as_ref().unwrap();
                assert_eq!(search.query, "find");
                assert_eq!(search.hits.len(), 2);
                search.current
            })
        };
        assert_eq!(current(cx), 0);
        let up = cx.debug_bounds("search-up").unwrap().center();
        let down = cx.debug_bounds("search-down").unwrap().center();
        assert_eq!(up.x, down.x);
        assert!(up.y < down.y && down.x > px(300.));
        click(cx, "search-down");
        assert_eq!(current(cx), 1);
        click(cx, "search-up");
        assert_eq!(current(cx), 0);
        click(cx, "search-results");
        assert!(cx.debug_bounds("message-feed").is_none());
        click(cx, "chat-search-hit");
        assert!(cx.debug_bounds("message-feed").is_some());

        click(cx, "close-chat-search");
        assert!(cx.debug_bounds("chat-header").is_some());
        assert!(cx.debug_bounds("chat-text-search").is_none());
        assert!(cx.debug_bounds("message-feed").is_some());
    }

    #[gpui::test]
    fn phone_search_reveal_scrolls_as_first_list_item(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        screen.update(cx, |s, cx| s.back(cx));
        cx.run_until_parked();
        let viewport = cx.debug_bounds("chat-list-viewport").unwrap();
        let first = cx.debug_bounds("chat-row-0").unwrap();
        cx.simulate_mouse_move(first.center(), None, Default::default());
        cx.run_until_parked();
        for (touch_phase, dy) in [
            (gpui::TouchPhase::Started, 0.),
            (gpui::TouchPhase::Moved, 20.),
        ] {
            cx.simulate_event(gpui::ScrollEvent {
                position: first.center(),
                delta: gpui::ScrollDelta::Pixels(gpui::point(
                    px(0.),
                    px(dy),
                )),
                touch_phase,
                ..Default::default()
            });
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        cx.run_until_parked();
        let partial = cx
            .debug_bounds("chat-list-search-reveal")
            .unwrap_or_else(|| {
                panic!(
                    "first {first:?}; now {:?}",
                    cx.debug_bounds("chat-row-0")
                )
            });
        assert!(partial.top() < viewport.top());
        assert!(partial.bottom() > viewport.top());
        let moved = cx.debug_bounds("chat-row-0").unwrap();
        assert!((moved.top() - first.top() - px(20.)).abs() < px(0.5));

        screen.update(cx, |s, cx| {
            s.sidebar.update(cx, |list, cx| list.reveal_search(cx));
        });
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("chat-list-viewport"), Some(viewport));
        let reveal = cx.debug_bounds("chat-list-search-reveal").unwrap();
        assert!(reveal.top() >= viewport.top());
        cx.simulate_event(gpui::ScrollEvent {
            position: viewport.center(),
            delta: gpui::ScrollDelta::Pixels(gpui::point(
                px(0.),
                px(-100.),
            )),
            touch_phase: gpui::TouchPhase::Started,
            ..Default::default()
        });
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("chat-list-viewport"), Some(viewport));
        assert!(cx
            .debug_bounds("chat-list-search-reveal")
            .is_none_or(|row| row.bottom() <= viewport.top()));
        assert!(cx.debug_bounds("chat-list-header").is_some());
    }

    #[gpui::test]
    fn phone_closed_search_stays_hidden_after_viewport_grows(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge, cx);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.update(|window, cx| {
            screen.update(cx, |s, cx| {
                s.back(cx);
                s.sidebar
                    .update(cx, |list, cx| list.show_search(window, cx));
            });
        });
        cx.simulate_resize(gpui::size(px(390.), px(410.)));
        cx.run_until_parked();
        cx.update(|window, cx| {
            screen.update(cx, |s, cx| {
                s.sidebar
                    .update(cx, |list, cx| list.hide_search(window, cx));
            });
        });
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.run_until_parked();
        for _ in 0..3 {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(16));
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let viewport = cx.debug_bounds("chat-list-viewport").unwrap();
        assert!(cx
            .debug_bounds("chat-list-search-reveal")
            .is_none_or(|row| row.bottom() <= viewport.top()));
        screen.read_with(cx, |s, cx| {
            assert!(!s.sidebar.read(cx).search_revealed());
        });
    }

    #[gpui::test]
    fn phone_list_search_activation_and_header_pull_close(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        screen.update(cx, |s, cx| s.back(cx));
        cx.run_until_parked();
        let pull = |cx: &mut gpui::VisualTestContext, finish| {
            let accepted = cx.update(|window, cx| {
                screen.update(cx, |s, cx| {
                    s.phone_pull_search(window, cx, 150., false, finish)
                })
            });
            cx.run_until_parked();
            accepted
        };
        let menu = cx.debug_bounds("new-chat").unwrap();
        assert!(!pull(cx, false));
        assert!(cx.debug_bounds("chat-list-search").is_none());
        screen.update(cx, |s, cx| {
            s.sidebar.update(cx, |list, cx| list.reveal_search(cx));
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-list-search").is_none());
        let reveal = cx.debug_bounds("chat-list-search-reveal").unwrap();
        assert!(reveal.top() >= menu.bottom());
        assert!(cx.debug_bounds("new-chat").is_some());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-list-search-reveal").is_none());
        screen.update(cx, |s, cx| {
            s.sidebar.update(cx, |list, cx| list.reveal_search(cx));
        });
        cx.run_until_parked();
        cx.simulate_click(reveal.center(), Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-list-search").is_some());
        assert!(cx.debug_bounds("new-chat").is_none());
        let close = cx.debug_bounds("close-list-search").unwrap();
        assert_eq!(close.right(), menu.right());
        assert!(close.right() < px(390.));
        assert!(pull(cx, false));
        assert!(cx.debug_bounds("chat-list-search").is_some());
        assert!(pull(cx, true));
        assert!(cx.debug_bounds("chat-list-search").is_none());
        assert!(cx.debug_bounds("new-chat").is_some());
    }

    #[gpui::test]
    fn phone_list_search_title_reveals_without_focus_and_closes(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        let pull = |cx: &mut gpui::VisualTestContext, y, upward| {
            let accepted = cx.update(|window, cx| {
                screen.update(cx, |s, cx| {
                    s.phone_pull_search(window, cx, y, upward, true)
                })
            });
            cx.run_until_parked();
            accepted
        };
        cx.run_until_parked();
        assert!(!pull(cx, 150., false));
        screen.update(cx, |s, cx| s.back(cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-list-search").is_none());
        assert!(!pull(cx, 24., false));
        assert!(!pull(cx, 150., false));
        screen.update(cx, |s, cx| {
            s.sidebar.update(cx, |list, cx| list.reveal_search(cx));
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-list-search").is_none());
        assert!(cx.debug_bounds("chat-list-search-reveal").is_some());
        cx.update(|window, cx| {
            use gpui::Focusable;
            let search = screen.read(cx).sidebar.read(cx).search.clone();
            assert!(!search.focus_handle(cx).is_focused(window));
        });
        assert!(!pull(cx, 66., true));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-list-search").is_none());
        let title = cx.debug_bounds("chat-list-title").unwrap().center();
        cx.simulate_click(title, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-list-search").is_none());
        let reveal = cx.debug_bounds("chat-list-search-reveal").unwrap();
        cx.simulate_click(reveal.center(), Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-list-search").is_some());
        cx.update(|window, cx| {
            let field = screen.read(cx).sidebar.read(cx).search.clone();
            field.update(cx, |state, cx| state.focus(window, cx));
        });
        cx.simulate_input("Chat a");
        cx.run_until_parked();
        assert!(cx.debug_bounds("list-search-count").is_some());
        assert!(cx.debug_bounds("search-up").is_none());
        let close = cx.debug_bounds("close-list-search").unwrap().center();
        cx.simulate_click(close, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-list-search").is_none());
    }

    #[gpui::test]
    fn with_no_chat_the_list_fills_the_window(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(700.)));
        cx.run_until_parked();
        cx.update(|window, cx| {
            let shown = screen.read(cx).layout(window, cx);
            assert!(shown.list && !shown.chat);
        });
    }

    #[gpui::test]
    fn a_narrow_window_opens_a_chat_in_place_of_the_list(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(gpui::px(500.), gpui::px(700.)));
        cx.run_until_parked();
        screen.update(cx, |screen, cx| {
            screen
                .sidebar
                .update(cx, |list, cx| list.select("b".into(), cx))
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let shown = screen.read(cx).layout(window, cx);
            assert!(!shown.list && shown.chat && shown.back);
        });
    }

    #[gpui::test]
    fn phone_list_keeps_new_messages_unread_until_chat_open(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.update(|window, cx| {
            window.activate_window();
            screen.update(cx, |shell, cx| shell.back(cx));
        });
        cx.run_until_parked();
        bridge.update(cx, |bridge, cx| {
            let mut snapshot = bridge.session.state.snapshot.clone();
            let chat = &mut snapshot.chats[0];
            chat.unread = 1;
            chat.first_unread = Some(0);
            chat.messages.push(crate::model::fixtures::message(
                "unopened",
                "new while list is visible",
                false,
            ));
            bridge.session.state.apply(Event::Update(snapshot, true));
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let shell = screen.read(cx);
            assert!(shell.layout(window, cx).list);
            assert!(!shell.layout(window, cx).chat);
        });
        bridge.update(cx, |bridge, cx| {
            bridge.session.set_main_chat_visible(true);
            let commands = bridge.session.state.dispatch(Action::MarkRead);
            assert!(matches!(commands.as_slice(),
                [im_app::worker::Command::MarkRead(id)] if id == "a"));
            bridge.session.set_main_chat_visible(false);
            let snapshot = bridge.session.state.snapshot.clone();
            bridge.session.state.apply(Event::Read(snapshot));
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            screen.update(cx, |shell, cx| {
                shell.open_chat("a".into(), window, cx);
            });
        });
        cx.run_until_parked();
        bridge.update(cx, |bridge, _| {
            assert!(bridge
                .session
                .state
                .dispatch(Action::MarkRead)
                .is_empty());
        });
    }

    struct SafeShell {
        shell: gpui::Entity<Shell>,
    }
    impl gpui::Render for SafeShell {
        fn render(
            &mut self,
            window: &mut gpui::Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            use gpui::{ParentElement, Styled};
            let content = crate::mobile::content_bounds(window, cx);
            gpui::div().size_full().child(
                gpui::div()
                    .absolute()
                    .left(content.origin.x)
                    .top(content.origin.y)
                    .w(content.size.width)
                    .h(content.size.height)
                    .child(self.shell.clone()),
            )
        }
    }
    fn check_swipe_mask_geometry(
        cx: &mut TestAppContext,
        viewport: gpui::Size<gpui::Pixels>,
        insets: crate::model::mobile::Insets,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile { insets }));
        let (fixture, cx) = cx.add_window_view(|window, cx| SafeShell {
            shell: cx.new(|cx| {
                Shell::new(bridge, ViewId::MAIN, false, window, cx)
            }),
        });
        cx.simulate_resize(viewport);
        cx.run_until_parked();
        let before = cx.debug_bounds("message-feed").unwrap();
        let shell = fixture.read_with(cx, |root, _| root.shell.clone());
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                assert!(shell.phone_back(window, cx, false, 80.));
            });
        });
        cx.run_until_parked();
        let mask = cx.debug_bounds("phone-chat-mask").unwrap();
        assert_eq!(mask.origin, gpui::point(px(80.), px(0.)));
        assert_eq!(mask.size, viewport);
        assert_eq!(
            crate::phone_mask::recorded(crate::phone_mask::CHAT),
            Some(mask)
        );
        let after = cx.debug_bounds("message-feed").unwrap();
        assert_eq!(
            after.origin,
            before.origin + gpui::point(px(80.), px(0.))
        );
        assert_eq!(after.size, before.size);
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.phone_back(window, cx, false, 0.);
                shell.show_info(window, cx);
            });
        });
        cx.executor().advance_clock(std::time::Duration::from_millis(300));
        cx.run_until_parked();
        let before = cx.debug_bounds("info-over").unwrap();
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                assert!(shell.phone_back(window, cx, false, 80.));
            });
        });
        cx.run_until_parked();
        let mask = cx.debug_bounds("phone-info-mask").unwrap();
        assert_eq!(mask.origin, gpui::point(px(80.), px(0.)));
        assert_eq!(mask.size, viewport);
        assert_eq!(
            crate::phone_mask::recorded(crate::phone_mask::INFO),
            Some(mask)
        );
        let after = cx.debug_bounds("info-over").unwrap();
        assert_eq!(
            after.origin,
            before.origin + gpui::point(px(80.), px(0.))
        );
        assert_eq!(after.size, before.size);
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.phone_back(window, cx, false, 0.);
            });
        });
        cx.run_until_parked();
        assert!(
            crate::phone_mask::recorded(crate::phone_mask::INFO).is_none()
        );
    }
    #[gpui::test]
    fn phone_swipe_mask_covers_safe_areas_without_moving_content(
        cx: &mut TestAppContext,
    ) {
        check_swipe_mask_geometry(
            cx,
            gpui::size(px(393.), px(852.)),
            crate::model::mobile::Insets {
                top: 59.,
                bottom: 34.,
                ..Default::default()
            },
        );
    }
    #[gpui::test]
    fn phone_swipe_mask_keeps_landscape_safe_areas(
        cx: &mut TestAppContext,
    ) {
        check_swipe_mask_geometry(
            cx,
            gpui::size(px(852.), px(393.)),
            crate::model::mobile::Insets {
                left: 59.,
                right: 59.,
                bottom: 21.,
                ..Default::default()
            },
        );
    }
    #[gpui::test]
    fn phone_swipe_mask_keeps_keyboard_content_height(
        cx: &mut TestAppContext,
    ) {
        check_swipe_mask_geometry(
            cx,
            gpui::size(px(393.), px(852.)),
            crate::model::mobile::Insets {
                top: 59.,
                bottom: 34.,
                keyboard: 320.,
                ..Default::default()
            },
        );
    }

    #[gpui::test]
    fn back_returns_to_the_list_with_the_chat_selected(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(gpui::px(500.), gpui::px(700.)));
        cx.run_until_parked();
        screen.update(cx, |screen, cx| screen.back(cx));
        cx.update(|window, cx| {
            let shell = screen.read(cx);
            assert_eq!(shell.narrow, Narrow::List);
            let shown = shell.layout(window, cx);
            assert!(shown.list && !shown.chat);
        });
        let active = bridge.read_with(cx, |bridge, _| {
            bridge.session.state.view().active.clone()
        });
        assert_eq!(active.as_deref(), Some("a"));
        cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(700.)));
        cx.run_until_parked();
        cx.update(|window, cx| {
            let shown = screen.read(cx).layout(window, cx);
            assert!(shown.list && shown.chat);
        });
    }

    fn keys(cx: &mut gpui::VisualTestContext, keys: &str) {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
    }

    fn active(
        bridge: &gpui::Entity<Bridge>,
        cx: &mut gpui::VisualTestContext,
    ) -> Option<String> {
        bridge.read_with(cx, |bridge, _| {
            bridge.session.state.view().active.clone()
        })
    }

    #[gpui::test]
    fn the_ellipsis_and_a_right_click_open_one_menu(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge, cx);
        cx.run_until_parked();
        cx.update(|window, cx| {
            screen.update(cx, |shell, cx| shell.more(window, cx))
        });
        let chat = |cx: &mut gpui::VisualTestContext| {
            screen.read_with(cx, |shell, _| shell.menu_chat.clone())
        };
        assert_eq!(chat(cx).as_deref(), Some("a"));
        keys(cx, "escape");
        assert_eq!(chat(cx), None);
        screen.update(cx, |shell, cx| {
            shell.sidebar.update(cx, |list, cx| {
                list.request_menu(
                    "b".into(),
                    gpui::point(px(5.), px(5.)),
                    cx,
                )
            })
        });
        cx.run_until_parked();
        assert_eq!(chat(cx).as_deref(), Some("b"));
    }

    #[gpui::test]
    fn esc_closes_the_menu_then_the_search(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge, cx);
        cx.run_until_parked();
        keys(cx, "cmd-f shift-f10");
        let open = |cx: &mut gpui::VisualTestContext| {
            screen.read_with(cx, |s, cx| {
                (s.menu_chat.is_some(), s.search.read(cx).open)
            })
        };
        assert_eq!(open(cx), (true, true));
        keys(cx, "escape");
        assert_eq!(open(cx), (false, true));
        keys(cx, "escape");
        assert_eq!(open(cx), (false, false));
    }

    #[gpui::test]
    fn left_in_an_empty_composer_shows_the_list(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(500.), px(700.)));
        cx.run_until_parked();
        cx.simulate_input("x");
        keys(cx, "left");
        let narrow = |cx: &mut gpui::VisualTestContext| {
            screen.read_with(cx, |s, _| s.narrow)
        };
        assert_eq!(narrow(cx), Narrow::Chat);
        keys(cx, "right backspace left");
        assert_eq!(narrow(cx), Narrow::List);
    }

    #[gpui::test]
    fn ctrl_tab_opens_the_next_chat(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (_screen, cx) = main_shell(bridge.clone(), cx);
        cx.run_until_parked();
        keys(cx, "ctrl-tab");
        assert_eq!(active(&bridge, cx).as_deref(), Some("b"));
        keys(cx, "ctrl-shift-tab");
        assert_eq!(active(&bridge, cx).as_deref(), Some("a"));
    }

    #[gpui::test]
    fn cmd_2_opens_the_second_chat(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        let (_screen, cx) = main_shell(bridge.clone(), cx);
        cx.run_until_parked();
        keys(cx, "cmd-2");
        assert_eq!(active(&bridge, cx).as_deref(), Some("b"));
        keys(cx, "cmd-9");
        assert_eq!(active(&bridge, cx).as_deref(), Some("b"));
    }

    #[gpui::test]
    fn the_feed_moves_between_messages_with_up_and_down(
        cx: &mut TestAppContext,
    ) {
        use crate::model::fixtures::message;
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            gpui_component::init(cx);
            super::bind_keys(cx);
        });
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let mut b = chat("b", Setup::Ready);
        b.messages =
            vec![message("m1", "one", false), message("m2", "two", true)];
        bridge.session.state.apply(Event::Ready(Snapshot {
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            has_self: true,
            has_access: true,
            chats: vec![b],
            own_label: String::new(),
            server: String::new(),
            gateways: Vec::new(),
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            transfers: Vec::new(),
            history: None,
        }));
        bridge.session.perform(Action::SelectChat("b".into()));
        let bridge = cx.new(|_| bridge);
        let (screen, cx) = main_shell(bridge, cx);
        cx.run_until_parked();
        let cursor = |cx: &mut gpui::VisualTestContext| {
            screen.read_with(cx, |s, cx| s.feed.read(cx).cursor.clone())
        };
        keys(cx, "shift-tab up");
        assert_eq!(cursor(cx).as_deref(), Some("m2"));
        keys(cx, "up");
        assert_eq!(cursor(cx).as_deref(), Some("m1"));
        keys(cx, "down");
        assert_eq!(cursor(cx).as_deref(), Some("m2"));
        keys(cx, "escape");
        cx.update(|window, cx| {
            use gpui::Focusable;
            let input = screen.read(cx).composer.read(cx).input.clone();
            assert!(input.focus_handle(cx).is_focused(window));
        });
    }

    #[gpui::test]
    fn the_cursor_skips_events(cx: &mut TestAppContext) {
        use crate::model::fixtures::message;
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            gpui_component::init(cx);
            super::bind_keys(cx);
        });
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let mut b = chat("b", Setup::Ready);
        let mut line = message("e1", "", false);
        line.event = Some("Ann joined".into());
        let mut last = message("e2", "", false);
        last.event = Some("Bob joined".into());
        b.messages = vec![
            message("m1", "one", false),
            line,
            message("m2", "two", true),
            last,
        ];
        bridge.session.state.apply(Event::Ready(Snapshot {
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            has_self: true,
            has_access: true,
            chats: vec![b],
            own_label: String::new(),
            server: String::new(),
            gateways: Vec::new(),
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            transfers: Vec::new(),
            history: None,
        }));
        bridge.session.perform(Action::SelectChat("b".into()));
        let bridge = cx.new(|_| bridge);
        let (screen, cx) = main_shell(bridge, cx);
        cx.run_until_parked();
        let cursor = |cx: &mut gpui::VisualTestContext| {
            screen.read_with(cx, |s, cx| s.feed.read(cx).cursor.clone())
        };
        keys(cx, "shift-tab up");
        assert_eq!(cursor(cx).as_deref(), Some("m2"));
        keys(cx, "up");
        assert_eq!(cursor(cx).as_deref(), Some("m1"));
        keys(cx, "down");
        assert_eq!(cursor(cx).as_deref(), Some("m2"));
        // the last row is an event; the cursor stays on the message.
        keys(cx, "down");
        assert_eq!(cursor(cx).as_deref(), Some("m2"));
        keys(cx, "escape");
        cx.update(|window, cx| {
            use gpui::Focusable;
            let input = screen.read(cx).composer.read(cx).input.clone();
            assert!(input.focus_handle(cx).is_focused(window));
        });
    }

    #[gpui::test]
    fn the_list_opens_a_chat_with_the_keyboard(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (_screen, cx) = main_shell(bridge.clone(), cx);
        cx.run_until_parked();
        keys(cx, "escape down enter");
        assert_eq!(active(&bridge, cx).as_deref(), Some("b"));
    }

    #[gpui::test]
    fn keys_do_nothing_while_the_session_is_covered(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(500.), px(700.)));
        cx.run_until_parked();
        bridge.update(cx, |b, _| {
            b.session.state.phase =
                im_app::state::Phase::Locked { first: false };
        });
        keys(cx, "escape");
        assert_eq!(screen.read_with(cx, |s, _| s.narrow), Narrow::Chat);
    }

    #[gpui::test]
    fn down_with_no_cursor_goes_to_the_first_chat(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        let (_screen, cx) = main_shell(bridge.clone(), cx);
        cx.run_until_parked();
        keys(cx, "down enter");
        assert_eq!(active(&bridge, cx).as_deref(), Some("a"));
    }

    #[gpui::test]
    fn cmd_1_on_the_open_chat_focuses_the_composer(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge, cx);
        cx.run_until_parked();
        keys(cx, "escape cmd-1");
        cx.update(|window, cx| {
            use gpui::Focusable;
            let input = screen.read(cx).composer.read(cx).input.clone();
            assert!(input.focus_handle(cx).is_focused(window));
        });
    }

    #[gpui::test]
    fn the_ellipsis_click_opens_the_menu_under_the_button(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(1000.), px(700.)));
        cx.run_until_parked();
        cx.simulate_click(
            gpui::point(px(974.), px(26.)),
            Default::default(),
        );
        cx.run_until_parked();
        let at = screen.read_with(cx, |s, _| s.menu.as_ref().map(|m| m.1));
        let at = at.expect("the menu is open");
        assert!(at.x > px(900.) && at.y < px(70.), "menu at {at:?}");
    }

    #[gpui::test]
    fn tapping_a_phone_chat_leaves_time_for_row_feedback(
        cx: &mut TestAppContext,
    ) {
        use std::time::Duration;

        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        screen.update(cx, |s, cx| s.back(cx));
        cx.run_until_parked();
        let row = cx.debug_bounds("chat-row-1").expect("second row");
        cx.simulate_click(row.center(), Default::default());
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(40));
        cx.run_until_parked();
        assert!(cx.debug_bounds("message-feed").is_none());
        assert_eq!(active(&bridge, cx).as_deref(), Some("a"));

        cx.executor().advance_clock(Duration::from_millis(80));
        cx.run_until_parked();
        assert_eq!(active(&bridge, cx).as_deref(), Some("b"));
        assert!(cx.debug_bounds("back-preview-list").is_some());
        assert!(cx.debug_bounds("message-feed").is_some());
    }

    #[gpui::test]
    fn first_phone_chat_open_slides_from_the_initial_list(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (_, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("message-feed").is_none());
        let at = cx.debug_bounds("chat-row-0").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        cx.executor().advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
        assert!(cx.debug_bounds("back-preview-list").is_some());
        assert!(cx.debug_bounds("message-feed").unwrap().left() > px(0.));
    }

    #[gpui::test]
    fn opening_a_phone_chat_slides_over_the_list_unless_motion_is_reduced(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        let open = |cx: &mut gpui::VisualTestContext| {
            screen.update(cx, |s, cx| {
                s.sidebar
                    .update(cx, |list, cx| list.select("a".into(), cx));
            });
            cx.run_until_parked();
        };
        screen.update(cx, |s, cx| s.back(cx));
        cx.run_until_parked();
        open(cx);
        assert!(cx.debug_bounds("back-preview-list").is_some());
        assert!(
            cx.debug_bounds("message-feed").unwrap().origin.x > px(0.)
        );

        cx.executor().advance_clock(super::CHAT_OPEN);
        cx.run_until_parked();
        assert!(cx.debug_bounds("back-preview-list").is_none());
        assert_eq!(
            cx.debug_bounds("message-feed").unwrap().origin.x,
            px(0.)
        );

        screen.update(cx, |s, cx| s.back(cx));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        open(cx);
        assert!(cx.debug_bounds("back-preview-list").is_none());
        assert_eq!(
            cx.debug_bounds("message-feed").unwrap().origin.x,
            px(0.)
        );
    }

    #[gpui::test]
    fn phone_back_reveals_the_previous_screen_without_navigating(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge, cx);
        cx.run_until_parked();

        let preview = |cx: &mut gpui::VisualTestContext, offset| {
            cx.update(|window, cx| {
                screen.update(cx, |s, cx| {
                    assert!(s.phone_back(window, cx, false, offset));
                })
            });
            cx.run_until_parked();
        };
        assert!(cx.debug_bounds("back-preview-list").is_none());
        preview(cx, 100.);
        assert!(cx.debug_bounds("back-preview-list").is_some());
        let feed = cx.debug_bounds("message-feed").unwrap();
        assert_eq!(feed.origin.x, px(100.));
        preview(cx, 0.);
        assert!(cx.debug_bounds("back-preview-list").is_none());

        keys(cx, "cmd-i");
        cx.executor().advance_clock(super::CHAT_OPEN);
        cx.run_until_parked();
        let info = cx.debug_bounds("info-over").unwrap();
        preview(cx, 100.);
        let shifted = cx.debug_bounds("info-over").unwrap();
        assert_eq!(shifted.origin.x, info.origin.x + px(100.));
        assert_eq!(shifted.size, info.size);
        assert_eq!(
            cx.debug_bounds("message-feed").unwrap().origin.x,
            px(0.)
        );
        preview(cx, 0.);
        assert_eq!(cx.debug_bounds("info-over").unwrap(), info);
    }

    #[gpui::test]
    fn a_phone_touch_pan_scrolls_the_chat_list(cx: &mut TestAppContext) {
        use gpui::{
            ScrollDelta, ScrollEvent, TouchEvent, TouchId, TouchPhase,
        };
        use std::time::Duration;

        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        bridge.update(cx, |bridge, _| {
            let state = &mut bridge.session.state;
            let mut snapshot = state.snapshot.clone();
            snapshot.chats.extend(
                (0..30).map(|n| chat(&format!("extra-{n}"), Setup::Ready)),
            );
            state.apply(Event::Update(snapshot, true));
        });
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(410.)));
        cx.update(|window, cx| {
            screen.update(cx, |shell, cx| shell.open_list(window, cx));
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-row-8").is_none());
        for (phase, y) in [
            (TouchPhase::Started, 354.),
            (TouchPhase::Moved, 285.),
            (TouchPhase::Moved, 143.),
            (TouchPhase::Moved, 74.),
        ] {
            cx.simulate_event(TouchEvent {
                id: TouchId(1),
                phase,
                position: gpui::point(px(190.), px(y)),
                ..Default::default()
            });
        }
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-row-8").is_some());
        cx.update(|window, cx| {
            assert!(!screen.update(cx, |shell, cx| {
                shell.phone_pull_search(window, cx, 150., false, false)
            }));
        });
        cx.simulate_event(TouchEvent {
            id: TouchId(1),
            phase: TouchPhase::Cancelled,
            position: gpui::point(px(190.), px(74.)),
            ..Default::default()
        });

        let scroll = |cx: &mut gpui::VisualTestContext,
                      dy,
                      touch_phase| {
            cx.simulate_event(ScrollEvent {
                position: gpui::point(px(190.), px(150.)),
                delta: ScrollDelta::Pixels(gpui::point(px(0.), px(dy))),
                touch_phase,
                ..Default::default()
            });
            cx.run_until_parked();
        };
        cx.simulate_event(ScrollEvent {
            position: gpui::point(px(190.), px(150.)),
            delta: ScrollDelta::Lines(gpui::point(0., 500.)),
            ..Default::default()
        });
        cx.run_until_parked();
        let first = cx.debug_bounds("chat-row-0").unwrap().top();
        let start = first + px(1.);
        scroll(cx, 0., TouchPhase::Started);
        scroll(cx, 100., TouchPhase::Moved);
        assert!(cx.debug_bounds("chat-row-0").unwrap().top() > first);
        cx.update(|window, cx| {
            assert!(!screen.update(cx, |shell, cx| {
                shell.phone_pull_search(
                    window,
                    cx,
                    start.into(),
                    false,
                    false,
                )
            }));
        });
        let release = |cx: &mut gpui::VisualTestContext| {
            scroll(cx, 0., TouchPhase::Ended);
            for _ in 0..50 {
                cx.executor().advance_clock(Duration::from_millis(16));
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        release(cx);
        assert_eq!(cx.debug_bounds("chat-row-0").unwrap().top(), first);

        cx.simulate_event(ScrollEvent {
            position: gpui::point(px(190.), px(150.)),
            delta: ScrollDelta::Lines(gpui::point(0., -500.)),
            ..Default::default()
        });
        cx.run_until_parked();
        let last = cx.debug_bounds("chat-row-31").unwrap().bottom();
        scroll(cx, 0., TouchPhase::Started);
        scroll(cx, -100., TouchPhase::Moved);
        assert!(cx.debug_bounds("chat-row-31").unwrap().bottom() < last);
        release(cx);
        assert_eq!(cx.debug_bounds("chat-row-31").unwrap().bottom(), last);
    }

    #[gpui::test]
    fn phone_plus_ignores_a_second_tap_during_group_creation(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        bridge.update(cx, |b, _| {
            b.session.state.snapshot.gateways =
                vec![crate::model::fixtures::gateway(1, "Server")];
        });
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.update(|window, cx| {
            cx.set_reduce_motion(true);
            screen.update(cx, |shell, cx| shell.open_list(window, cx));
        });
        cx.run_until_parked();

        let plus = cx.debug_bounds("new-chat").unwrap().center();
        cx.simulate_click(plus, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("list-actions-sheet").is_some());
        cx.update(|window, cx| {
            screen.update(cx, |shell, cx| {
                shell.new_chat.update(cx, |new, cx| {
                    new.new_group(window, cx);
                });
            });
        });
        cx.run_until_parked();
        cx.simulate_input("Team");
        let create = cx.debug_bounds("group-create").unwrap().center();
        cx.simulate_click(create, Default::default());
        cx.run_until_parked();
        assert!(bridge.read_with(cx, |b, _| b
            .session
            .state
            .group_creation_pending()));
        cx.simulate_click(plus, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("list-actions-sheet").is_none());

        bridge.update(cx, |bridge, cx| {
            bridge
                .session
                .state
                .apply(Event::GroupCreationFailed("Offline"));
            cx.notify();
        });
        cx.run_until_parked();
        cx.simulate_click(plus, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("list-actions-sheet").is_some());
    }

    #[gpui::test]
    fn phone_opens_saved_messages_after_the_worker_reply(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.update(|window, cx| {
            cx.set_reduce_motion(true);
            screen.update(cx, |s, cx| s.open_list(window, cx));
        });
        bridge.update(cx, |b, cx| {
            let state = &mut b.session.state;
            state.dispatch(Action::OpenSaved);
            let mut snapshot = state.snapshot.clone();
            let mut notes =
                crate::model::fixtures::chat("s", "Saved messages");
            notes.saved = true;
            snapshot.chats.push(notes);
            state.apply(Event::Opened("s".into(), snapshot));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("message-feed").is_some());
        assert!(screen.read_with(cx, |s, _| s.narrow == Narrow::Chat));
    }

    #[gpui::test]
    fn phone_opens_the_created_group_once_without_a_toast(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.update(|window, cx| {
            cx.set_reduce_motion(true);
            screen.update(cx, |screen, cx| screen.open_list(window, cx));
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("message-feed").is_none());

        bridge.update(cx, |bridge, cx| {
            let state = &mut bridge.session.state;
            state.dispatch(Action::CreateGroup("Team".into()));
            let mut snapshot = state.snapshot.clone();
            snapshot.chats.push(crate::model::fixtures::group(
                "g",
                "Team",
                im_core::group::Rights::ALL,
            ));
            state.apply(Event::Created("g".into(), snapshot));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("message-feed").is_some());
        assert!(bridge.read_with(cx, |bridge, _| {
            bridge.session.state.view().active.as_deref() == Some("g")
        }));
        assert!(screen.read_with(cx, |screen, cx| {
            screen.toast.read(cx).text.is_none()
        }));

        cx.update(|window, cx| {
            screen.update(cx, |screen, cx| screen.open_list(window, cx));
            bridge.update(cx, |_, cx| cx.notify());
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("message-feed").is_none());
    }

    #[gpui::test]
    fn phone_group_creation_respects_a_chat_tap_in_progress(
        cx: &mut TestAppContext,
    ) {
        use std::time::Duration;

        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.update(|window, cx| {
            cx.set_reduce_motion(true);
            screen.update(cx, |screen, cx| screen.open_list(window, cx));
        });
        cx.run_until_parked();

        let previous = bridge.read_with(cx, |bridge, _| {
            bridge.session.state.view().active.clone()
        });
        bridge.update(cx, |bridge, _| {
            bridge
                .session
                .state
                .dispatch(Action::CreateGroup("Team".into()));
        });
        let row = cx.debug_bounds("chat-row-1").unwrap().center();
        cx.simulate_click(row, Default::default());
        cx.run_until_parked();

        bridge.update(cx, |bridge, cx| {
            let state = &mut bridge.session.state;
            assert!(state.group_creation_pending());
            let mut snapshot = state.snapshot.clone();
            snapshot.chats.push(crate::model::fixtures::group(
                "g",
                "Team",
                im_core::group::Rights::ALL,
            ));
            state.apply(Event::Created("g".into(), snapshot));
            assert_eq!(state.view().active, previous);
            assert!(state
                .snapshot
                .chats
                .iter()
                .any(|chat| chat.id == "g"));
            cx.notify();
        });
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
        assert!(cx.debug_bounds("message-feed").is_some());
        assert_eq!(active(&bridge, cx).as_deref(), Some("b"));
    }

    #[gpui::test]
    fn phone_chat_back_button_slides_over_the_list(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (_, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.run_until_parked();
        cx.simulate_click(
            gpui::point(px(30.), px(26.)),
            Default::default(),
        );
        cx.run_until_parked();
        assert!(cx.debug_bounds("back-preview-list").is_some());
        let start = cx.debug_bounds("message-feed").unwrap().left();
        let half = super::PHONE_NAV_CLOSE / 2;
        cx.executor().advance_clock(half);
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
        });
        cx.run_until_parked();
        let moving = cx.debug_bounds("message-feed").unwrap().left();
        assert!(moving > start && moving < px(390.));
        cx.executor().advance_clock(half);
        cx.run_until_parked();
        assert!(cx.debug_bounds("back-preview-list").is_some());
        assert!(cx.debug_bounds("message-feed").is_none());
    }

    #[gpui::test]
    fn phone_info_slides_in_over_the_chat(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (_, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.run_until_parked();
        let at = cx.debug_bounds("chat-info-header").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("info-over").unwrap().origin.x > px(0.));
        assert_eq!(
            cx.debug_bounds("message-feed").unwrap().origin.x,
            px(0.)
        );
        cx.executor().advance_clock(super::CHAT_OPEN);
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("info-over").unwrap().origin.x, px(0.));
    }

    #[gpui::test]
    fn phone_back_swipe_excludes_the_message_field(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.run_until_parked();
        let field = cx.debug_bounds("message-input-frame").unwrap();
        let feed = cx.debug_bounds("message-feed").unwrap();
        let start = gpui::point(field.left() + px(4.), field.center().y);
        cx.update(|window, cx| {
            let shell = screen.read(cx);
            assert!(!shell.phone_back_touch_allowed(start, window, cx));
            assert!(shell.phone_back_touch_allowed(
                feed.center(),
                window,
                cx,
            ));
        });
    }

    #[gpui::test]
    fn phone_cursor_keys_stay_in_the_message_field(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (_, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.run_until_parked();
        keys(cx, "left");
        assert!(cx.debug_bounds("message-feed").is_some());
        cx.simulate_input("abc");
        keys(cx, "left shift-left");
        cx.simulate_input("X");
        assert_eq!(
            bridge.read_with(cx, |b, _| {
                b.session.state.draft("a").to_owned()
            }),
            "aXc"
        );
    }

    #[gpui::test]
    fn phone_escape_animates_the_chat_back_to_the_list(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.run_until_parked();

        keys(cx, "escape");
        assert!(screen.read_with(cx, |s, _| s.phone_chat_close.is_some()));
        assert!(cx.debug_bounds("message-feed").is_some());
        assert!(cx.debug_bounds("new-chat").is_some());
        cx.executor().advance_clock(super::PHONE_NAV_CLOSE);
        cx.run_until_parked();
        assert!(cx.debug_bounds("message-feed").is_none());
        assert!(cx.debug_bounds("new-chat").is_some());
    }

    #[gpui::test]
    fn phone_info_back_button_finishes_the_swipe_animation(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        keys(cx, "cmd-i");
        cx.executor().advance_clock(super::CHAT_OPEN);
        cx.run_until_parked();
        let at = cx.debug_bounds("info-back").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(screen.read_with(cx, |s, _| s.phone_info_close.is_some()));
        assert!(cx.debug_bounds("info-over").is_some());
        cx.executor().advance_clock(super::PHONE_NAV_CLOSE);
        cx.run_until_parked();
        assert!(cx.debug_bounds("info-over").is_none());
        assert!(cx.debug_bounds("message-feed").is_some());
    }

    #[gpui::test]
    fn phone_edge_back_closes_one_layer_at_a_time(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.update(|_, cx| cx.set_global(crate::mobile::Mobile::default()));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        keys(cx, "cmd-i");
        cx.update(|window, cx| {
            screen.update(cx, |s, cx| {
                s.about.update(cx, |a, cx| a.show(cx));
                assert!(s.phone_back(window, cx, false, 0.));
                assert!(s.about.read(cx).is_open());
                assert!(s.phone_back(window, cx, true, 0.));
                assert!(!s.about.read(cx).is_open());
                assert_eq!(
                    s.layout(window, cx).info,
                    crate::model::layout::Info::Over
                );

                assert!(s.phone_back(window, cx, true, 0.));
                let shown = s.layout(window, cx);
                assert_eq!(shown.info, crate::model::layout::Info::Closed);
                assert!(shown.chat && !shown.list);

                assert!(s.phone_back(window, cx, true, 0.));
                let shown = s.layout(window, cx);
                assert!(shown.list && !shown.chat);
                assert!(!s.phone_back(window, cx, true, 0.));
            });
        });
        let active = bridge
            .read_with(cx, |b, _| b.session.state.view().active.clone());
        assert_eq!(active.as_deref(), Some("a"));
    }

    #[gpui::test]
    fn an_info_column_does_not_cover_the_chat_of_a_narrower_window(
        cx: &mut TestAppContext,
    ) {
        use crate::model::layout::Info;
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge, cx);
        let resize = |width, cx: &mut gpui::VisualTestContext| {
            cx.simulate_resize(gpui::size(px(width), px(700.)));
            cx.run_until_parked();
            screen.read_with(cx, |s, _| s.last_layout.unwrap())
        };
        resize(1200., cx);
        keys(cx, "cmd-i");
        assert_eq!(resize(1200., cx).info, Info::Column);
        let shown = resize(800., cx);
        assert!(shown.chat);
        assert_eq!(shown.info, Info::Closed);
        assert!(cx.debug_bounds("info-over").is_none());
        // the person opens it here: now it is a layer
        keys(cx, "cmd-i");
        assert_eq!(resize(800., cx).info, Info::Over);
        assert_eq!(resize(700., cx).info, Info::Over);
    }

    #[gpui::test]
    fn a_message_in_the_chat_on_screen_shows_no_unread_count(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (_, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(900.), px(700.)));
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        let arrive = |index: usize, cx: &mut gpui::VisualTestContext| {
            bridge.update(cx, |bridge, cx| {
                let mut snapshot = bridge.session.state.snapshot.clone();
                let chat = &mut snapshot.chats[index];
                chat.unread = 1;
                chat.first_unread = Some(chat.messages.len());
                chat.messages.push(crate::model::fixtures::message(
                    "new", "hello", false,
                ));
                bridge.session.state.apply(Event::Update(snapshot, true));
                cx.notify();
            });
            cx.run_until_parked();
        };
        let badge = |cx: &mut gpui::VisualTestContext| {
            cx.debug_bounds("chat-unread-0").is_some()
                || cx.debug_bounds("chat-unread-1").is_some()
        };
        // the worker has not answered the read mark yet
        arrive(0, cx);
        assert!(!badge(cx), "the chat on screen");
        arrive(1, cx);
        assert!(badge(cx), "another chat");
    }

    #[gpui::test]
    fn a_message_for_an_inactive_window_shows_its_unread_count(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (_, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(900.), px(700.)));
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        cx.deactivate_window();
        cx.run_until_parked();
        bridge.update(cx, |bridge, cx| {
            let mut snapshot = bridge.session.state.snapshot.clone();
            let chat = &mut snapshot.chats[0];
            chat.unread = 1;
            chat.first_unread = Some(chat.messages.len());
            chat.messages.push(crate::model::fixtures::message(
                "new", "hello", false,
            ));
            bridge.session.state.apply(Event::Update(snapshot, true));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("chat-unread-0").is_some()
                || cx.debug_bounds("chat-unread-1").is_some()
        );
    }

    #[gpui::test]
    fn the_back_arrow_of_info_closes_it_on_screen(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(500.), px(700.)));
        cx.run_until_parked();
        keys(cx, "cmd-i");
        let shown = |cx: &mut gpui::VisualTestContext| {
            screen.read_with(cx, |s, _| s.last_layout.map(|l| l.info))
        };
        assert_eq!(shown(cx), Some(crate::model::layout::Info::Over));
        cx.simulate_click(
            gpui::point(px(30.), px(22.)),
            Default::default(),
        );
        cx.run_until_parked();
        assert_eq!(shown(cx), Some(crate::model::layout::Info::Closed));
        let chat =
            screen.read_with(cx, |s, _| s.last_layout.map(|l| l.chat));
        assert_eq!(chat, Some(true), "the back arrow keeps the chat");
    }

    #[gpui::test]
    fn a_menu_opened_by_a_right_click_moves_with_arrows(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(1000.), px(700.)));
        cx.run_until_parked();
        let row = gpui::point(px(100.), px(130.));
        cx.simulate_mouse_down(
            row,
            gpui::MouseButton::Right,
            Default::default(),
        );
        cx.simulate_mouse_up(
            row,
            gpui::MouseButton::Right,
            Default::default(),
        );
        cx.run_until_parked();
        let chat = screen.read_with(cx, |s, _| s.menu_chat.clone());
        assert_eq!(chat.as_deref(), Some("a"));
        keys(cx, "down enter");
        assert_eq!(active(&bridge, cx).as_deref(), Some("a"));
        let open = screen.read_with(cx, |s, cx| s.info.read(cx).open);
        assert!(open);
    }

    #[gpui::test]
    fn a_menu_opened_by_the_ellipsis_moves_with_arrows(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        bridge.update(cx, |b, _| {
            b.session.perform(Action::SelectChat("b".into()))
        });
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(1000.), px(700.)));
        cx.run_until_parked();
        cx.simulate_click(
            gpui::point(px(974.), px(26.)),
            Default::default(),
        );
        cx.run_until_parked();
        assert!(screen.read_with(cx, |s, _| s.menu.is_some()));
        keys(cx, "down down enter");
        let open = screen.read_with(cx, |s, cx| s.info.read(cx).open);
        assert!(open, "Down Down Enter should choose Info");
    }

    #[gpui::test]
    fn a_new_snapshot_keeps_the_list_cursor(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        bridge.update(cx, |b, _| {
            b.session.perform(Action::SelectChat("b".into()))
        });
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.run_until_parked();
        keys(cx, "escape up");
        let cursor = |cx: &mut gpui::VisualTestContext| {
            screen.read_with(cx, |s, cx| s.sidebar.read(cx).cursor)
        };
        assert_eq!(cursor(cx), Some(0));
        bridge.update(cx, |b, cx| {
            b.session.state.apply(Event::Update(
                Snapshot {
                    removed: false,
                    self_log_closed: false,
                    removal_lost: None,
                    returning: 0,
                    replaced: false,
                    guide: None,
                    returns: Vec::new(),
                    has_self: true,
                    has_access: true,
                    chats: vec![
                        chat("a", Setup::Pending),
                        chat("b", Setup::Ready),
                    ],
                    own_label: String::new(),
                    server: String::new(),
                    gateways: Vec::new(),
                    last_chat: None,
                    code_warning: true,
                    devices: Vec::new(),
                    link: None,
                    link_sas: None,
                    transfers: Vec::new(),
                    history: None,
                },
                true,
            ));
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(cursor(cx), Some(0));
    }

    fn chat_shell(
        bridge: gpui::Entity<Bridge>,
        cx: &mut TestAppContext,
    ) -> (gpui::Entity<Shell>, &mut gpui::VisualTestContext) {
        let view = bridge.update(cx, |b, _| {
            let view = b.session.state.add_view(false);
            b.session.perform_in(view, Action::SelectChat("b".into()));
            view
        });
        cx.add_window_view(move |window, cx| {
            let mut shell = Shell::new(bridge, view, true, window, cx);
            shell.start_move = |_| {};
            shell
        })
    }

    #[gpui::test]
    fn a_drag_on_the_header_of_a_chat_window_opens_no_info(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        let (screen, cx) = chat_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(480.), px(640.)));
        cx.run_until_parked();
        let from = gpui::point(px(140.), px(26.));
        let to = gpui::point(px(220.), px(40.));
        cx.simulate_mouse_down(
            from,
            gpui::MouseButton::Left,
            Default::default(),
        );
        cx.simulate_event(gpui::MouseMoveEvent {
            position: to,
            pressed_button: Some(gpui::MouseButton::Left),
            modifiers: Default::default(),
        });
        cx.simulate_mouse_up(
            to,
            gpui::MouseButton::Left,
            Default::default(),
        );
        cx.run_until_parked();
        let open = screen.read_with(cx, |s, cx| s.info.read(cx).open);
        assert!(!open, "a drag moves the window and opens nothing");
        cx.simulate_click(from, Default::default());
        cx.run_until_parked();
        let open = screen.read_with(cx, |s, cx| s.info.read(cx).open);
        assert!(open, "a click on the title still opens info");
    }

    #[gpui::test]
    fn the_info_back_arrow_of_a_chat_window_is_clear_of_the_window_buttons(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        let (screen, cx) = chat_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(480.), px(640.)));
        cx.run_until_parked();
        keys(cx, "cmd-i");
        let shown = |cx: &mut gpui::VisualTestContext| {
            screen.read_with(cx, |s, _| s.last_layout.map(|l| l.info))
        };
        assert_eq!(shown(cx), Some(crate::model::layout::Info::Over));
        let back =
            gpui::point(px(super::windows::TRAFFIC_LIGHTS + 24.), px(26.));
        cx.simulate_click(back, Default::default());
        cx.run_until_parked();
        assert_eq!(shown(cx), Some(crate::model::layout::Info::Closed));
    }

    #[gpui::test]
    fn a_long_message_wraps_in_a_narrow_chat(cx: &mut TestAppContext) {
        use crate::model::fixtures::message;
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            gpui_component::init(cx);
            super::bind_keys(cx);
        });
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let mut b = chat("b", Setup::Ready);
        let long = "word ".repeat(60);
        b.messages = vec![message("m1", &long, false)];
        bridge.session.state.apply(Event::Ready(Snapshot {
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            has_self: true,
            has_access: true,
            chats: vec![b],
            own_label: String::new(),
            server: String::new(),
            gateways: Vec::new(),
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            transfers: Vec::new(),
            history: None,
        }));
        bridge.session.perform(Action::SelectChat("b".into()));
        let bridge = cx.new(|_| bridge);
        let (_screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(1000.), px(700.)));
        cx.run_until_parked();
        cx.simulate_resize(gpui::size(px(420.), px(700.)));
        cx.run_until_parked();
        let bounds =
            cx.debug_bounds("bubble-m1").expect("the bubble shows");
        assert!(
            bounds.right() <= px(420.),
            "the bubble ends at {:?} in a 420 pt window",
            bounds.right()
        );
    }

    #[gpui::test]
    fn a_click_on_a_row_opens_that_chat(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(1000.), px(700.)));
        cx.run_until_parked();
        let second = cx.debug_bounds("chat-row-1").expect("row 1");
        cx.simulate_click(second.center(), Default::default());
        cx.run_until_parked();
        assert_eq!(active(&bridge, cx).as_deref(), Some("b"));
        // the list is narrow now, next to the chat: read the rows again.
        let first = cx.debug_bounds("chat-row-0").expect("row 0");
        cx.simulate_click(first.center(), Default::default());
        cx.run_until_parked();
        assert_eq!(active(&bridge, cx).as_deref(), Some("a"));
        let cursor =
            screen.read_with(cx, |s, cx| s.sidebar.read(cx).cursor);
        assert_eq!(cursor, Some(0));
    }

    #[gpui::test]
    fn a_right_click_only_opens_the_menu_at_the_row(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(1000.), px(700.)));
        cx.run_until_parked();
        let before =
            screen.read_with(cx, |s, cx| s.sidebar.read(cx).cursor);
        let row = cx.debug_bounds("chat-row-1").expect("row 1");
        let at = row.center();
        cx.simulate_mouse_down(
            at,
            gpui::MouseButton::Right,
            Default::default(),
        );
        cx.simulate_mouse_up(
            at,
            gpui::MouseButton::Right,
            Default::default(),
        );
        cx.run_until_parked();
        let (chat, menu_at, cursor, ring) =
            screen.read_with(cx, |s, cx| {
                let list = s.sidebar.read(cx);
                (
                    s.menu_chat.clone(),
                    s.menu.as_ref().map(|m| m.1),
                    list.cursor,
                    list.keyboard,
                )
            });
        assert_eq!(chat.as_deref(), Some("b"));
        let menu_at = menu_at.expect("the menu is open");
        assert!(row.contains(&menu_at), "the menu starts in the row");
        assert_eq!(cursor, before, "the cursor stays");
        assert!(!ring, "no ring");
        assert_eq!(active(&bridge, cx).as_deref(), Some("a"));
    }

    #[gpui::test]
    fn the_list_ring_shows_only_after_a_key(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(1000.), px(700.)));
        cx.run_until_parked();
        let ring = |cx: &mut gpui::VisualTestContext| {
            screen.read_with(cx, |s, cx| s.sidebar.read(cx).keyboard)
        };
        let row = cx.debug_bounds("chat-row-1").expect("row 1").center();
        cx.simulate_click(row, Default::default());
        cx.run_until_parked();
        assert!(!ring(cx), "a click shows no ring");
        keys(cx, "escape down");
        assert!(ring(cx), "a key shows the ring");
    }

    #[gpui::test]
    fn a_press_on_a_row_moves_the_ring_at_once(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(1000.), px(700.)));
        cx.run_until_parked();
        let row = cx.debug_bounds("chat-row-1").expect("row 1").center();
        cx.simulate_mouse_down(
            row,
            gpui::MouseButton::Left,
            Default::default(),
        );
        cx.run_until_parked();
        let cursor =
            screen.read_with(cx, |s, cx| s.sidebar.read(cx).cursor);
        assert_eq!(cursor, Some(1), "the ring is on the pressed row");
    }

    #[gpui::test]
    fn the_main_window_opens_the_kept_chat(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            gpui_component::init(cx);
            super::bind_keys(cx);
        });
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        bridge.session.state.apply(Event::Ready(Snapshot {
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            has_self: true,
            has_access: true,
            chats: vec![
                chat("a", Setup::Pending),
                chat("b", Setup::Ready),
            ],
            own_label: String::new(),
            server: String::new(),
            gateways: Vec::new(),
            last_chat: Some("b".into()),
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            transfers: Vec::new(),
            history: None,
        }));
        let bridge = cx.new(|_| bridge);
        let (_screen, cx) = main_shell(bridge.clone(), cx);
        cx.run_until_parked();
        assert_eq!(active(&bridge, cx).as_deref(), Some("b"));
    }

    fn group_shell(
        cx: &mut TestAppContext,
        dir: &tempfile::TempDir,
    ) -> gpui::Entity<Bridge> {
        use crate::model::fixtures::group;
        cx.update(|cx| {
            gpui_component::init(cx);
            super::bind_keys(cx);
        });
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let mut team = group("g", "Team", im_core::group::Rights::ALL);
        team.role = Some(im_core::group::Role::Owner);
        bridge.session.state.apply(Event::Ready(Snapshot {
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            has_self: true,
            has_access: true,
            chats: vec![team],
            own_label: String::new(),
            server: String::new(),
            gateways: Vec::new(),
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            transfers: Vec::new(),
            history: None,
        }));
        bridge.session.perform(Action::SelectChat("g".into()));
        cx.new(|_| bridge)
    }

    #[gpui::test]
    fn left_in_an_info_field_keeps_the_focus(cx: &mut TestAppContext) {
        use gpui::Focusable;
        let dir = tempfile::tempdir().unwrap();
        let bridge = group_shell(cx, &dir);
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(1100.), px(800.)));
        cx.run_until_parked();
        keys(cx, "cmd-i");
        cx.update(|window, cx| {
            let field = screen.read(cx).info.read(cx).title.clone();
            field.update(cx, |f, cx| f.focus(window, cx));
        });
        keys(cx, "left");
        cx.update(|window, cx| {
            let field = screen.read(cx).info.read(cx).title.clone();
            assert!(field.focus_handle(cx).is_focused(window));
        });
    }

    #[gpui::test]
    fn tab_from_the_composer_reaches_the_info(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = group_shell(cx, &dir);
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(1100.), px(800.)));
        cx.run_until_parked();
        keys(cx, "cmd-i");
        cx.update(|window, cx| {
            let input = screen.read(cx).composer.read(cx).input.clone();
            input.update(cx, |f, cx| f.focus(window, cx));
        });
        keys(cx, "tab");
        cx.update(|window, cx| {
            let info = screen.read(cx).info.read(cx);
            assert!(
                info.group.focus.is_focused(window),
                "the member list"
            );
        });
    }

    #[gpui::test]
    fn the_new_menu_opens_at_the_plus(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(1100.), px(700.)));
        cx.run_until_parked();
        let plus = cx.debug_bounds("new-chat").expect("the plus button");
        cx.simulate_click(plus.center(), Default::default());
        cx.run_until_parked();
        let at = screen.read_with(cx, |s, cx| s.new_chat.read(cx).menu_at);
        let at = at.expect("the menu is open");
        assert!(
            (at.x - plus.right()).abs() < px(24.)
                && at.y >= plus.top()
                && at.y <= plus.bottom() + px(8.),
            "menu at {at:?}, plus {plus:?}"
        );
    }

    fn performed(
        bridge: &gpui::Entity<Bridge>,
        cx: &mut gpui::VisualTestContext,
    ) -> Vec<String> {
        bridge.read_with(cx, |b, _| b.performed.clone())
    }

    // chat "b" becomes a group with the title "Team" and a local name.
    fn renamed_group(
        bridge: &gpui::Entity<Bridge>,
        cx: &mut TestAppContext,
    ) {
        bridge.update(cx, |b, _| {
            let chats = &mut b.session.state.snapshot.chats;
            let team = chats.iter_mut().find(|c| c.id == "b").unwrap();
            team.kind = GroupKind::Group;
            team.title = "Team".into();
        });
    }

    #[gpui::test]
    fn a_menu_rename_opens_the_sheet_and_renames(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(1000.), px(700.)));
        cx.run_until_parked();
        keys(cx, "shift-f10 down enter");
        assert!(cx.debug_bounds("rename-sheet").is_some());
        let field = screen.read_with(cx, |s, cx| {
            s.info.read(cx).rename_field.read(cx).value().to_string()
        });
        assert_eq!(field, "Chat a");
        cx.update(|window, cx| {
            screen.update(cx, |s, cx| {
                s.info.update(cx, |info, cx| {
                    info.rename_field
                        .update(cx, |f, cx| f.set_value("Bob", window, cx))
                })
            })
        });
        keys(cx, "enter");
        assert_eq!(performed(&bridge, cx), ["Rename Bob"]);
        assert!(cx.debug_bounds("rename-sheet").is_none());
    }

    #[gpui::test]
    fn a_menu_reset_sends_an_empty_rename(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, false);
        renamed_group(&bridge, cx);
        bridge.update(cx, |b, _| {
            b.session.perform(Action::SelectChat("b".into()))
        });
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.run_until_parked();
        cx.update(|window, cx| {
            screen.update(cx, |s, cx| {
                s.run_chat_action(
                    ChatAction::ResetName,
                    "b".into(),
                    window,
                    cx,
                )
            })
        });
        assert_eq!(performed(&bridge, cx), ["Rename "]);
    }

    #[gpui::test]
    fn a_menu_leave_asks_first(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(1000.), px(700.)));
        cx.run_until_parked();
        // the menu of the pending chat "a": Rename, a line, Delete.
        keys(cx, "shift-f10 down down enter");
        assert!(cx.debug_bounds("leave-sheet").is_some());
        assert!(performed(&bridge, cx).is_empty());
        screen.update(cx, |s, cx| {
            s.info.update(cx, |info, cx| info.confirm_leave(true, cx))
        });
        assert_eq!(performed(&bridge, cx), ["Leave"]);
    }

    #[gpui::test]
    fn a_menu_on_another_chat_acts_on_that_chat(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        renamed_group(&bridge, cx);
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(1000.), px(700.)));
        cx.run_until_parked();
        let row = cx.debug_bounds("chat-row-1").expect("row 1").center();
        cx.simulate_mouse_down(
            row,
            gpui::MouseButton::Right,
            Default::default(),
        );
        cx.simulate_mouse_up(
            row,
            gpui::MouseButton::Right,
            Default::default(),
        );
        cx.run_until_parked();
        assert_eq!(
            screen.read_with(cx, |s, _| s.menu_chat.clone()).as_deref(),
            Some("b")
        );
        // b: Open in New Window, Rename, Reset Name.
        keys(cx, "down down down enter");
        assert_eq!(active(&bridge, cx).as_deref(), Some("b"));
        // the open of "b" performs its own actions first.
        let done = performed(&bridge, cx);
        assert_eq!(done.last().map(String::as_str), Some("Rename "));
    }

    // the open group "g": the own member "me" and "zed"; message 1 is
    // from zed, message 2 from a name that is the own local name.
    fn team_shell<'a>(
        cx: &'a mut TestAppContext,
        dir: &tempfile::TempDir,
    ) -> (
        gpui::Entity<Bridge>,
        gpui::Entity<Shell>,
        &'a mut gpui::VisualTestContext,
    ) {
        use crate::model::fixtures::{group, member, message};
        cx.update(|cx| {
            gpui_component::init(cx);
            super::bind_keys(cx);
        });
        let mut team = group("g", "Team", 63);
        let mut me = member(1, "me");
        me.own = true;
        team.members = vec![me, member(2, "zed")];
        let mut one = message("1", "hello", false);
        one.sender = Some("zed".into());
        one.sender_id = Some(member(2, "zed").id);
        let mut two = message("2", "hi", false);
        two.sender = Some("me".into());
        two.sender_id = Some(member(1, "me").id);
        team.messages = vec![one, two];
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        bridge.session.state.apply(Event::Ready(Snapshot {
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            has_self: true,
            has_access: true,
            chats: vec![team],
            own_label: String::new(),
            server: String::new(),
            gateways: Vec::new(),
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            transfers: Vec::new(),
            history: None,
        }));
        bridge.session.perform(Action::SelectChat("g".into()));
        let bridge = cx.new(|_| bridge);
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(1000.), px(700.)));
        cx.run_until_parked();
        (bridge, screen, cx)
    }

    #[gpui::test]
    fn the_saved_chat_has_no_member_info(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (bridge, screen, cx) = team_shell(cx, &dir);
        let mut notes =
            crate::model::fixtures::chat("s", "Saved messages");
        notes.saved = true;
        let mut snapshot =
            bridge.read_with(cx, |b, _| b.session.state.snapshot.clone());
        snapshot.chats.insert(0, notes);
        bridge.update(cx, |b, cx| {
            b.session.state.apply(Event::Update(snapshot, true));
            b.session.perform(Action::SelectChat("s".into()));
            cx.notify();
        });
        cx.run_until_parked();
        screen.update_in(cx, |s, window, cx| s.show_info(window, cx));
        cx.run_until_parked();
        let open = screen.read_with(cx, |s, cx| s.info.read(cx).open);
        assert!(!open);
    }

    fn zed() -> im_core::group::MemberId {
        im_core::group::MemberId(im_wire::Fixed([2; 32]))
    }

    #[gpui::test]
    fn a_sender_name_click_opens_the_menu(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (_, screen, cx) = team_shell(cx, &dir);
        let name = cx.debug_bounds("sender-1").expect("sender name");
        cx.simulate_click(name.center(), Default::default());
        cx.run_until_parked();
        let open = screen
            .read_with(cx, |s, cx| s.feed.read(cx).member_menu.is_some());
        assert!(open);
    }

    #[gpui::test]
    fn the_own_name_opens_nothing(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (_, _, cx) = team_shell(cx, &dir);
        assert!(cx.debug_bounds("bubble-2").is_some());
        assert!(cx.debug_bounds("sender-2").is_none());
    }

    #[gpui::test]
    fn phone_member_actions_open_over_chat_without_group_info(
        cx: &mut TestAppContext,
    ) {
        use crate::model::members::MemberAction;
        use crate::views::feed::FeedEvent;
        for action in [
            MemberAction::More,
            MemberAction::SetAlias,
            MemberAction::Remove,
            MemberAction::Role(im_core::group::Role::Owner),
            MemberAction::Verify,
        ] {
            let dir = tempfile::tempdir().unwrap();
            let (bridge, screen, cx) = team_shell(cx, &dir);
            cx.update(|_, cx| {
                cx.set_global(crate::mobile::Mobile::default());
                cx.set_reduce_motion(true);
            });
            cx.simulate_resize(gpui::size(px(390.), px(700.)));
            screen.update(cx, |s, cx| {
                s.feed.update(cx, |_, cx| {
                    cx.emit(FeedEvent::Member(zed(), action))
                })
            });
            cx.run_until_parked();
            assert!(
                !screen.read_with(cx, |s, cx| s.info.read(cx).open),
                "{action:?} must not navigate to group Info"
            );
            assert_eq!(active(&bridge, cx).as_deref(), Some("g"));
            if action == MemberAction::More {
                assert!(cx.debug_bounds("member-sheet").is_some());
            } else if action == MemberAction::Verify {
                assert!(cx.debug_bounds("verification-sheet").is_some());
            } else {
                assert!(screen
                    .read_with(cx, |s, cx| s.info.read(cx).has_dialog()));
            }
            keys(cx, "escape");
            assert!(!screen.read_with(cx, |s, cx| s.info.read(cx).open));
            assert!(cx.debug_bounds("member-sheet").is_none());
            keys(cx, "cmd-f");
            assert!(screen.read_with(cx, |s, cx| s.search.read(cx).open));
        }
    }

    #[gpui::test]
    fn phone_member_forms_hide_chat_send_and_keep_the_draft(
        cx: &mut TestAppContext,
    ) {
        use crate::model::members::MemberAction;
        use crate::views::feed::FeedEvent;
        for action in [
            MemberAction::More,
            MemberAction::SetAlias,
            MemberAction::Remove,
            MemberAction::Verify,
        ] {
            let dir = tempfile::tempdir().unwrap();
            let (_, screen, cx) = team_shell(cx, &dir);
            cx.update(|_, cx| {
                cx.set_global(crate::mobile::Mobile::default());
                cx.set_reduce_motion(true);
            });
            cx.simulate_resize(gpui::size(px(390.), px(700.)));
            screen.update_in(cx, |s, window, cx| {
                s.focus_composer(window, cx)
            });
            cx.simulate_input("unsent draft");
            cx.run_until_parked();
            assert!(cx.debug_bounds("mobile-send").is_some());
            screen.update(cx, |s, cx| {
                s.feed.update(cx, |_, cx| {
                    cx.emit(FeedEvent::Member(zed(), action))
                })
            });
            cx.run_until_parked();
            assert!(
                cx.debug_bounds("mobile-send").is_none(),
                "{action:?} must hide chat Send"
            );
            assert!(cx.debug_bounds("message-input-frame").is_none());
            keys(cx, "escape");
            assert!(cx.debug_bounds("mobile-send").is_some());
            assert_eq!(
                screen.read_with(cx, |s, cx| s
                    .composer
                    .read(cx)
                    .model
                    .text
                    .to_string()),
                "unsent draft"
            );
        }
    }

    #[gpui::test]
    fn phone_member_form_restores_only_an_open_native_keyboard(
        cx: &mut TestAppContext,
    ) {
        use crate::views::feed::FeedEvent;
        for keyboard in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let (_, screen, cx) = team_shell(cx, &dir);
            cx.update(|_, cx| {
                cx.set_global(crate::mobile::Mobile::default());
                cx.set_global(crate::mobile::NativeComposer);
            });
            cx.simulate_resize(gpui::size(px(390.), px(700.)));
            screen.update(cx, |s, cx| {
                s.composer.update(cx, |c, _| c.native.focused = keyboard);
                s.feed.update(cx, |_, cx| {
                    cx.emit(FeedEvent::Member(
                        zed(),
                        crate::model::members::MemberAction::More,
                    ))
                });
            });
            cx.run_until_parked();
            let before = screen.read_with(cx, |s, cx| {
                s.composer.read(cx).native.focus_request
            });
            // A button or outside tap notifies the same observer as Esc.
            screen.update(cx, |s, cx| {
                s.info.update(cx, |i, cx| i.close_dialog(cx))
            });
            cx.run_until_parked();
            assert_eq!(
                screen.read_with(cx, |s, cx| s
                    .composer
                    .read(cx)
                    .native
                    .focus_request),
                before + u64::from(keyboard)
            );
            assert!(!screen.read_with(cx, |s, cx| s.info.read(cx).open));
        }
    }

    #[gpui::test]
    fn more_opens_the_member_sheet(cx: &mut TestAppContext) {
        use crate::model::members::MemberAction;
        use crate::views::feed::FeedEvent;
        let dir = tempfile::tempdir().unwrap();
        let (_, screen, cx) = team_shell(cx, &dir);
        screen.update(cx, |s, cx| {
            s.feed.update(cx, |_, cx| {
                cx.emit(FeedEvent::Member(zed(), MemberAction::More))
            })
        });
        cx.run_until_parked();
        let open = screen.read_with(cx, |s, cx| s.info.read(cx).open);
        assert!(open);
        assert!(cx.debug_bounds("member-sheet").is_some());
        keys(cx, "escape");
        assert!(cx.debug_bounds("member-sheet").is_none());
    }

    #[gpui::test]
    fn phone_delete_confirmation_centers_above_a_tall_composer(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (_, screen, cx) = team_shell(cx, &dir);
        cx.update(|_, cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_reduce_motion(true);
        });
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.update(|window, cx| {
            screen.update(cx, |s, cx| {
                let input = s.composer.read(cx).input.clone();
                input.update(cx, |input, cx| {
                    input.set_value("one\ntwo\nthree\nfour", window, cx);
                });
                s.feed.update(cx, |feed, cx| {
                    feed.confirm = Some("2".into());
                    cx.notify();
                });
            });
        });
        cx.run_until_parked();
        let panel = cx.debug_bounds("message-delete-sheet").unwrap();
        assert!((panel.center().x - px(195.)).abs() <= px(1.));
        assert!(
            (panel.center().y - px(350.)).abs() <= px(1.),
            "delete confirmation is not globally centered: {panel:?}"
        );
    }

    #[gpui::test]
    fn phone_member_verification_replaces_the_member_sheet(
        cx: &mut TestAppContext,
    ) {
        member_verification(cx, false);
    }

    #[gpui::test]
    fn phone_verification_stays_above_chat_settings(
        cx: &mut TestAppContext,
    ) {
        member_verification(cx, true);
    }

    fn member_verification(cx: &mut TestAppContext, settings: bool) {
        use crate::model::members::MemberAction;
        let dir = tempfile::tempdir().unwrap();
        let (bridge, screen, cx) = team_shell(cx, &dir);
        cx.update(|_, cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_reduce_motion(true);
        });
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.update(|window, cx| {
            screen.update(cx, |s, cx| {
                s.show_info(window, cx);
                if settings {
                    s.chat_appearance = Some("g".into());
                }
                s.info.update(cx, |info, cx| {
                    info.choose_member(
                        zed(),
                        MemberAction::More,
                        window,
                        cx,
                    );
                });
            });
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("member-sheet").is_some());
        cx.update(|window, cx| {
            screen.read(cx).info.clone().update(cx, |info, cx| {
                info.choose_member(
                    zed(),
                    MemberAction::Verify,
                    window,
                    cx,
                );
            });
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("member-sheet").is_none());
        assert!(bridge.read_with(cx, |b, _| matches!(
            b.session.state.view_in(ViewId::MAIN).panel,
            im_app::state::Panel::Verify { .. }
        )));
        keys(cx, "escape");
        assert!(bridge.read_with(cx, |b, _| matches!(
            b.session.state.view_in(ViewId::MAIN).panel,
            im_app::state::Panel::None
        )));
        assert!(screen.read_with(cx, |s, cx| s.info.read(cx).open));
        assert_eq!(
            screen.read_with(cx, |s, _| s.chat_appearance.is_some()),
            settings,
        );
        cx.update(|window, cx| {
            screen.read(cx).info.clone().update(cx, |info, cx| {
                info.choose_member(
                    zed(),
                    MemberAction::Verify,
                    window,
                    cx,
                );
            });
        });
        cx.run_until_parked();
        let cancel = cx.debug_bounds("verify-cancel").unwrap();
        cx.simulate_click(cancel.center(), Default::default());
        cx.run_until_parked();
        assert!(bridge.read_with(cx, |b, _| matches!(
            b.session.state.view_in(ViewId::MAIN).panel,
            im_app::state::Panel::None
        )));
        assert_eq!(
            screen.read_with(cx, |s, _| s.chat_appearance.is_some()),
            settings,
        );
    }

    #[gpui::test]
    fn the_sheet_sets_an_alias(cx: &mut TestAppContext) {
        use crate::model::members::MemberAction;
        let dir = tempfile::tempdir().unwrap();
        let (bridge, screen, cx) = team_shell(cx, &dir);
        cx.update(|window, cx| {
            screen.update(cx, |s, cx| {
                s.show_info(window, cx);
                s.info.update(cx, |info, cx| {
                    info.choose_member(
                        zed(),
                        MemberAction::More,
                        window,
                        cx,
                    );
                    info.alias.update(cx, |f, cx| {
                        f.set_value("Zee", window, cx)
                    });
                })
            })
        });
        cx.run_until_parked();
        let set = cx.debug_bounds("sheet-alias").expect("Set button");
        cx.simulate_click(set.center(), Default::default());
        cx.run_until_parked();
        let done = performed(&bridge, cx);
        assert_eq!(done.last().map(String::as_str), Some("AliasOf Zee"));
    }

    #[gpui::test]
    fn the_sheet_of_a_gone_member_closes(cx: &mut TestAppContext) {
        use crate::model::members::MemberAction;
        use crate::views::feed::FeedEvent;
        let dir = tempfile::tempdir().unwrap();
        let (bridge, screen, cx) = team_shell(cx, &dir);
        screen.update(cx, |s, cx| {
            s.feed.update(cx, |_, cx| {
                cx.emit(FeedEvent::Member(zed(), MemberAction::More))
            })
        });
        cx.run_until_parked();
        bridge.update(cx, |b, cx| {
            let chats = &mut b.session.state.snapshot.chats;
            chats[0].members.retain(|m| m.id != zed());
            cx.notify();
        });
        cx.run_until_parked();
        let dialog =
            screen.read_with(cx, |s, cx| s.info.read(cx).has_dialog());
        assert!(!dialog, "an invisible sheet holds the keys");
    }

    #[gpui::test]
    fn esc_in_the_chat_search_leaves_the_search(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = bridge(cx, &dir, true);
        let (screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(1000.), px(700.)));
        cx.run_until_parked();
        cx.update(|window, cx| {
            screen.update(cx, |s, cx| {
                s.sidebar.update(cx, |list, cx| {
                    list.start_filter('b', window, cx)
                })
            })
        });
        cx.run_until_parked();
        keys(cx, "escape");
        let text = screen.read_with(cx, |s, cx| {
            s.sidebar.read(cx).search.read(cx).value().to_string()
        });
        assert_eq!(text, "", "the filter is cleared");
        let field_focused = cx.update(|window, cx| {
            use gpui::Focusable;
            let list = screen.read(cx).sidebar.read(cx);
            list.search.read(cx).focus_handle(cx).is_focused(window)
        });
        assert!(!field_focused, "the focus leaves the field");
    }
    #[gpui::test]
    fn phone_status_controls_support_tab_enter_and_focus_return(
        cx: &mut TestAppContext,
    ) {
        use im_app::state::Panel;
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.update(|window, cx| {
            screen.update(cx, |s, cx| s.header_focus.focus(window, cx))
        });
        keys(cx, "tab");
        let header_focused = cx.update(|window, cx| {
            screen.read(cx).status_focus.is_focused(window)
        });
        assert!(header_focused);
        keys(cx, "enter");
        assert!(bridge.read_with(cx, |b, _| matches!(
            b.session.state.view().panel,
            Panel::Status
        )));
        keys(cx, "escape");
        assert!(cx.update(|window, cx| screen
            .read(cx)
            .status_focus
            .is_focused(window)));
        keys(cx, "space");
        assert!(bridge.read_with(cx, |b, _| matches!(
            b.session.state.view().panel,
            Panel::Status
        )));
        keys(cx, "escape");
        keys(cx, "shift-tab");
        assert!(cx.update(|window, cx| screen
            .read(cx)
            .header_focus
            .is_focused(window)));
        cx.update(|window, cx| {
            screen.update(cx, |s, cx| {
                s.open_list(window, cx);
                let focus = s.sidebar.read(cx).focus.clone();
                focus.focus(window, cx);
            })
        });
        keys(cx, "tab");
        assert!(cx.update(|window, cx| screen
            .read(cx)
            .sidebar
            .read(cx)
            .status_focus
            .is_focused(window)));
        keys(cx, "enter");
        assert!(bridge.read_with(cx, |b, _| matches!(
            b.session.state.view().panel,
            Panel::Status
        )));
        keys(cx, "escape");
        assert!(cx.update(|window, cx| screen
            .read(cx)
            .sidebar
            .read(cx)
            .status_focus
            .is_focused(window)));
        keys(cx, "shift-tab");
        assert!(cx.update(|window, cx| screen
            .read(cx)
            .sidebar
            .read(cx)
            .focus
            .is_focused(window)));
    }

    #[gpui::test]
    fn phone_sync_details_open_and_escape_closes(cx: &mut TestAppContext) {
        use im_app::state::Panel;
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
        });
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.simulate_resize(gpui::size(px(390.), px(700.)));
        cx.run_until_parked();
        let details = cx.debug_bounds("chat-connection-progress").unwrap();
        cx.simulate_click(details.center(), Default::default());
        cx.run_until_parked();
        assert!(bridge.read_with(cx, |b, _| {
            matches!(b.session.state.view().panel, Panel::Status)
        }));
        let scroll = cx.debug_bounds("sync-status-scroll").unwrap();
        assert!(scroll.size.width > px(200.), "{scroll:?}");
        assert!(scroll.bottom() <= px(700.), "{scroll:?}");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(bridge.read_with(cx, |b, _| {
            matches!(b.session.state.view().panel, Panel::None)
        }));
        screen.update(cx, |shell, cx| shell.back(cx));
        bridge.update(cx, |bridge, cx| {
            bridge.session.state.snapshot.history =
                Some(im_core::client::HistoryView {
                    from: "Primary".into(),
                    failed: false,
                    gateway: 1,
                    phase: im_core::client::HistoryPhase::Receiving {
                        parts: 2,
                    },
                    waiting_chats: Vec::new(),
                });
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("sync-status-details").is_none());
        assert!(cx.debug_bounds("history-progress").is_some());
        let details = cx.debug_bounds("connection-indicator").unwrap();
        cx.simulate_click(details.center(), Default::default());
        cx.run_until_parked();
        assert!(bridge.read_with(cx, |b, _| matches!(
            b.session.state.view().panel,
            Panel::Status
        )));
    }
    #[gpui::test]
    fn desktop_sync_details_scroll_inside_a_short_window(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        bridge.update(cx, |b, _| {
            b.session.state.snapshot.gateways = (1..=10)
                .map(|id| crate::model::fixtures::gateway(id, "Server"))
                .collect();
            b.session.perform(Action::Status);
        });
        let (_screen, cx) = main_shell(bridge, cx);
        cx.simulate_resize(gpui::size(px(700.), px(350.)));
        cx.run_until_parked();
        let scroll = cx.debug_bounds("sync-status-scroll").unwrap();
        assert!(scroll.top() >= px(0.), "{scroll:?}");
        assert!(scroll.bottom() <= px(350.), "{scroll:?}");
    }
}
