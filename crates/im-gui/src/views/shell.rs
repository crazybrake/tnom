//! A window when the profile is open. The main window shows the chat
//! list and the open chat, side by side or one at a time, as the
//! layout model says. A secondary window shows one chat.
use super::composer::{ComposerView, InvitationPasted};
use super::feed::Feed;
use super::info::{status_sheet, InfoPanel};
use super::new_chat::NewChat;
use super::perform_in;
use super::search::{Closed, SearchBar};
use super::sidebar::{HeaderPressed, Selected, Sidebar};
use super::theme::{self, Icon};
use super::toast::Toast;
use super::verify::VerifySheet;
use crate::bridge::Bridge;
use crate::model::layout::{
    clamp_list, layout, Info, Input, Layout, Narrow, INFO_WIDTH,
    LIST_DEFAULT,
};
use crate::model::settings::{GuiSettings, WindowPlace};
use gpui::{
    actions, div, px, App, AppContext, Context, Entity,
    InteractiveElement, IntoElement, KeyBinding, MouseButton,
    MouseMoveEvent, ParentElement, Render, Styled, Subscription, Window,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::ActiveTheme;
use im_app::action::Action;
use im_app::state::Unread;
use im_app::view::ViewId;
use im_core::group::GroupKind;
use std::path::PathBuf;

actions!(im_gui, [FocusSearch, FindInChat]);

/// The key bindings of the chat windows.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-k", FocusSearch, None),
        KeyBinding::new("cmd-f", FindInChat, None),
    ]);
}

pub struct Shell {
    bridge: Entity<Bridge>,
    pub(crate) view: ViewId,
    pub(crate) secondary: bool,
    profile: PathBuf,
    pub(crate) narrow: Narrow,
    pub(crate) list_width: f32,
    dragging: bool,
    place: Option<WindowPlace>,
    pub(crate) sidebar: Entity<Sidebar>,
    pub(crate) feed: Entity<Feed>,
    pub(crate) composer: Entity<ComposerView>,
    pub(crate) new_chat: Entity<NewChat>,
    pub(crate) search: Entity<SearchBar>,
    pub(crate) info: Entity<InfoPanel>,
    verify: Entity<VerifySheet>,
    toast: Entity<Toast>,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(
        bridge: Entity<Bridge>,
        view: ViewId,
        secondary: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let b = || bridge.clone();
        let sidebar = cx.new(|cx| Sidebar::new(b(), view, window, cx));
        let feed = cx.new(|cx| Feed::new(b(), view, window, cx));
        let composer =
            cx.new(|cx| ComposerView::new(b(), view, window, cx));
        let new_chat = cx.new(|cx| NewChat::new(b(), view, window, cx));
        let search = cx.new(|cx| SearchBar::new(b(), view, window, cx));
        let info = cx.new(|cx| InfoPanel::new(b(), view, window, cx));
        let verify = cx.new(|cx| VerifySheet::new(b(), view, cx));
        let toast = cx.new(|cx| Toast::new(b(), cx));
        let profile = bridge.read(cx).session.state.path.clone();
        let settings = GuiSettings::load(&profile);
        let subscriptions = vec![
            cx.observe(&bridge, |_, _, cx| cx.notify()),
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
                |this, _, event: &HeaderPressed, _, cx| match event {
                    HeaderPressed::New => {
                        this.new_chat.update(cx, |n, cx| n.toggle_menu(cx))
                    }
                    HeaderPressed::Status => {
                        let view = this.view;
                        perform_in(&this.bridge, view, Action::Status, cx)
                    }
                },
            ),
            cx.subscribe_in(
                &composer,
                window,
                |this, _, _: &InvitationPasted, window, cx| {
                    this.join_pasted(window, cx)
                },
            ),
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
            sidebar,
            feed,
            composer,
            new_chat,
            search,
            info,
            verify,
            toast,
            _subscriptions: subscriptions,
        };
        if !secondary {
            shell.restore(settings.last_chat, cx);
            let entity = cx.entity().downgrade();
            window.on_window_should_close(cx, move |_, cx| {
                let _ = entity.update(cx, |shell, _| shell.save_place());
                true
            });
            cx.on_app_quit(|shell, _| {
                shell.save_place();
                async {}
            })
            .detach();
        }
        shell.focus_composer(window, cx);
        shell
    }

    // The main window opens the chat of the last close, if it is there.
    fn restore(&mut self, chat: Option<String>, cx: &mut Context<Self>) {
        let Some(chat) = chat else {
            return;
        };
        let state = &self.bridge.read(cx).session.state;
        let known = state.snapshot.chats.iter().any(|c| c.id == chat);
        if known && state.view_in(self.view).active.is_none() {
            let view = self.view;
            perform_in(&self.bridge, view, Action::SelectChat(chat), cx);
        }
    }

    fn save_place(&self) {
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

    fn has_chat(&self, cx: &App) -> bool {
        let state = &self.bridge.read(cx).session.state;
        state.active_chat_of(self.view).is_some()
    }

    pub(crate) fn layout(&self, window: &Window, cx: &App) -> Layout {
        layout(&Input {
            width: f32::from(window.viewport_size().width),
            list_width: self.list_width,
            has_chat: self.has_chat(cx),
            narrow: self.narrow,
            info_open: self.info.read(cx).open,
            secondary: self.secondary,
        })
    }

    // A chat opened from the list: one panel mode shows the chat.
    fn opened(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.narrow = Narrow::Chat;
        if !self.secondary {
            let state = &self.bridge.read(cx).session.state;
            let chat = state.view_in(self.view).active.clone();
            let saved =
                GuiSettings::update(&self.profile, |s| s.last_chat = chat);
            if saved.is_err() {
                tracing::warn!("gui.json not saved");
            }
        }
        self.focus_composer(window, cx);
        cx.notify();
    }

    /// One panel mode: show the list in place of the chat.
    pub(crate) fn back(&mut self, cx: &mut Context<Self>) {
        self.narrow = Narrow::List;
        cx.notify();
    }

    fn focus_composer(&self, window: &mut Window, cx: &mut App) {
        let input = self.composer.read(cx).input.clone();
        input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn focus_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.secondary {
            return;
        }
        self.narrow = Narrow::List;
        let search = self.sidebar.read(cx).search.clone();
        search.update(cx, |search, cx| search.focus(window, cx));
        cx.notify();
    }

    // One join path: a pasted code opens the "Enter a code" sheet.
    fn join_pasted(&mut self, window: &mut Window, cx: &mut App) {
        let code = self
            .composer
            .update(cx, |composer, _| composer.invitation.take());
        self.new_chat.update(cx, |new_chat, cx| {
            new_chat.enter_code(code, window, cx)
        });
    }

    fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_chat(cx) {
            return;
        }
        self.search.update(cx, |search, cx| search.show(window, cx));
    }

    fn title(&self, cx: &App) -> String {
        let state = &self.bridge.read(cx).session.state;
        let Some(chat) = state.active_chat_of(self.view) else {
            return String::new();
        };
        let label = im_app::text::clean_text(&chat.label);
        match chat.kind {
            GroupKind::Group => {
                format!("{label} - {} members", chat.members.len())
            }
            GroupKind::Direct => label,
        }
    }

    fn back_count(&self, cx: &App) -> Option<String> {
        let state = &self.bridge.read(cx).session.state;
        match state.other_unread_of(self.view) {
            Unread::None => None,
            Unread::One { count, .. } => Some(count.max(1).to_string()),
            Unread::Many { count } => Some(count.to_string()),
        }
    }

    fn header(&self, shown: &Layout, cx: &mut Context<Self>) -> gpui::Div {
        let t = theme::tokens();
        let theme = cx.theme();
        let mut bar = div()
            .h(t.header_height)
            .flex_none()
            .px(t.space[2])
            .flex()
            .items_center()
            .gap(t.space[1])
            .border_b_1()
            .border_color(theme.border);
        if shown.back {
            let mut back = Button::new("back")
                .ghost()
                .icon(theme::icon(Icon::Back))
                .tooltip("Chats")
                .on_click(cx.listener(|this, _, _, cx| this.back(cx)));
            if let Some(count) = self.back_count(cx) {
                back = back.label(count);
            }
            bar = bar.child(back);
        }
        bar.child(
            div().flex_1().min_w_0().truncate().child(self.title(cx)),
        )
        .child(
            Button::new("info")
                .ghost()
                .icon(theme::icon(Icon::Info))
                .tooltip("Info")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.info
                        .update(cx, |info, cx| info.toggle(window, cx))
                })),
        )
    }

    fn chat_column(
        &self,
        shown: &Layout,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut column = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(self.header(shown, cx))
            .child(self.search.clone())
            .child(self.feed.clone())
            .child(self.composer.clone());
        if shown.info == Info::Over {
            let background = cx.theme().background;
            let back = Button::new("info-back")
                .ghost()
                .icon(theme::icon(Icon::Back))
                .label("Info")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.info
                        .update(cx, |info, cx| info.toggle(window, cx))
                }));
            column = column.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_col()
                    .bg(background)
                    .child(div().p(theme::tokens().space[1]).child(back))
                    .child(div().flex_1().child(self.info.clone())),
            );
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
        let shown = self.layout(window, cx);
        let theme = cx.theme();
        let (background, border) = (theme.background, theme.border);
        let mut screen = div()
            .relative()
            .size_full()
            .flex()
            .bg(background)
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.focus_search(window, cx)
            }))
            .on_action(cx.listener(|this, _: &FindInChat, window, cx| {
                this.find(window, cx)
            }))
            .on_mouse_move(
                cx.listener(|this, event, _, cx| this.drag(event, cx)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.drop_border()),
            );
        if shown.list {
            let list = div().h_full().child(self.sidebar.clone());
            let list = if shown.chat {
                list.w(px(self.list_width)).flex_none()
            } else {
                list.flex_1()
            };
            screen = screen.child(list);
            if shown.chat {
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
            screen = screen.child(self.chat_column(&shown, cx));
        }
        if shown.info == Info::Column {
            screen = screen.child(
                div()
                    .w(px(INFO_WIDTH))
                    .h_full()
                    .flex_none()
                    .child(self.info.clone()),
            );
        }
        screen =
            screen.child(self.toast.clone()).child(self.verify.clone());
        if let Some(status) = status_sheet(&self.bridge, self.view, cx) {
            screen = screen.child(status);
        }
        screen.child(self.new_chat.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::Shell;
    use crate::bridge::Bridge;
    use crate::model::layout::Narrow;
    use gpui::{AppContext, ClipboardItem, TestAppContext};
    use im_app::action::Action;
    use im_app::view::ViewId;
    use im_app::worker::Event;
    use im_core::client::{ChatView, Setup, Snapshot, Verification};
    use im_core::group::{GroupKind, Rights};

    fn chat(id: &str, setup: Setup) -> ChatView {
        ChatView {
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
            invites: Vec::new(),
            rights: Rights(0),
            admin_rights: Rights(0),
            history_differs: false,
            own_name: None,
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
            chats: vec![
                chat("a", Setup::Pending),
                chat("b", Setup::Ready),
            ],
            own_label: String::new(),
            server: String::new(),
        }));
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
    fn enter_in_the_composer_performs_send(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        let (screen, cx) = main_shell(bridge.clone(), cx);
        cx.run_until_parked();
        cx.simulate_input("hello");
        cx.simulate_keystrokes("shift-enter");
        cx.simulate_input("there");
        assert_eq!(notice(&bridge, cx), "Profile unlocked");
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
    fn a_pasted_invitation_does_not_reach_the_field(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        let (screen, cx) = main_shell(bridge, cx);
        cx.run_until_parked();
        let code = "│ im1:abc\n│ def │".to_owned();
        cx.write_to_clipboard(ClipboardItem::new_string(code));
        cx.simulate_keystrokes("cmd-v");
        cx.run_until_parked();
        screen.read_with(cx, |screen, cx| {
            let composer = screen.composer.read(cx);
            assert_eq!(composer.input.read(cx).value().as_ref(), "");
            assert_eq!(composer.model.text.as_str(), "");
            assert!(composer.invitation.is_none());
            let new_chat = screen.new_chat.read(cx);
            assert!(new_chat.joining);
            let field = new_chat.field.read(cx).value();
            assert_eq!(field.as_ref(), "im1:abcdef");
        });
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
}
