//! The main window when the profile is open: the chat list on the
//! left, the open chat on the right.
use super::composer::ComposerView;
use super::feed::Feed;
use super::sidebar::{Selected, Sidebar};
use crate::bridge::Bridge;
use gpui::{
    actions, div, App, AppContext, Context, Entity, InteractiveElement,
    IntoElement, KeyBinding, ParentElement, Render, Styled, Subscription,
    Window,
};
use gpui_component::ActiveTheme;
use im_core::group::GroupKind;

actions!(im_gui, [FocusSearch]);

/// The key bindings of the main window.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("cmd-k", FocusSearch, None)]);
}

pub struct ChatScreen {
    bridge: Entity<Bridge>,
    pub(crate) sidebar: Entity<Sidebar>,
    pub(crate) feed: Entity<Feed>,
    pub(crate) composer: Entity<ComposerView>,
    _subscriptions: Vec<Subscription>,
}

impl ChatScreen {
    pub fn new(
        bridge: Entity<Bridge>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let sidebar =
            cx.new(|cx| Sidebar::new(bridge.clone(), window, cx));
        let feed = cx.new(|cx| Feed::new(bridge.clone(), window, cx));
        let composer =
            cx.new(|cx| ComposerView::new(bridge.clone(), window, cx));
        let subscriptions = vec![
            cx.observe(&bridge, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &sidebar,
                window,
                |this, _, _: &Selected, window, cx| {
                    this.focus_composer(window, cx)
                },
            ),
        ];
        let screen = Self {
            bridge,
            sidebar,
            feed,
            composer,
            _subscriptions: subscriptions,
        };
        screen.focus_composer(window, cx);
        screen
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
        let search = self.sidebar.read(cx).search.clone();
        search.update(cx, |search, cx| search.focus(window, cx));
    }

    fn title(&self, cx: &App) -> String {
        let state = &self.bridge.read(cx).session.state;
        let Some(chat) = state.active_chat() else {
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
}

impl Render for ChatScreen {
    fn render(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let (background, border) = (theme.background, theme.border);
        let title = self.title(cx);
        div()
            .size_full()
            .flex()
            .bg(background)
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.focus_search(window, cx)
            }))
            .child(self.sidebar.clone())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px_4()
                            .py_2()
                            .border_b_1()
                            .border_color(border)
                            .truncate()
                            .child(title),
                    )
                    .child(self.feed.clone())
                    .child(self.composer.clone()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::ChatScreen;
    use crate::bridge::Bridge;
    use gpui::{AppContext, ClipboardItem, TestAppContext};
    use im_app::worker::Event;
    use im_core::client::{ChatView, Setup, Snapshot, Verification};
    use im_core::group::{GroupKind, Rights};

    fn chat(setup: Setup) -> ChatView {
        ChatView {
            id: "a".into(),
            label: "Alpha".into(),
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

    // A chat with a pending setup refuses a send with a notice, so the
    // notice shows that the composer performed `Action::Send`.
    fn open(
        cx: &mut TestAppContext,
        dir: &tempfile::TempDir,
    ) -> gpui::Entity<Bridge> {
        cx.update(|cx| {
            gpui_component::init(cx);
            super::bind_keys(cx);
        });
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        bridge.session.state.apply(Event::Ready(Snapshot {
            chats: vec![chat(Setup::Pending)],
            own_label: String::new(),
            server: String::new(),
        }));
        cx.new(|_| bridge)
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

    #[gpui::test]
    fn enter_in_the_composer_performs_send(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        let shared = bridge.clone();
        let (screen, cx) = cx.add_window_view(|window, cx| {
            ChatScreen::new(shared, window, cx)
        });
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
        let (screen, cx) = cx.add_window_view(|window, cx| {
            ChatScreen::new(bridge, window, cx)
        });
        cx.run_until_parked();
        let code = "│ im1:abc\n│ def │".to_owned();
        cx.write_to_clipboard(ClipboardItem::new_string(code));
        cx.simulate_keystrokes("cmd-v");
        cx.run_until_parked();
        screen.read_with(cx, |screen, cx| {
            let composer = screen.composer.read(cx);
            assert_eq!(composer.input.read(cx).value().as_ref(), "");
            assert_eq!(composer.model.text.as_str(), "");
            let code = composer.invitation.as_ref().map(|c| c.as_str());
            assert_eq!(code, Some("im1:abcdef"));
        });
    }

    #[gpui::test]
    fn up_in_an_empty_composer_shows_the_sent_text(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = open(cx, &dir);
        let (screen, cx) = cx.add_window_view(|window, cx| {
            ChatScreen::new(bridge, window, cx)
        });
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
        let (screen, cx) = cx.add_window_view(|window, cx| {
            ChatScreen::new(bridge, window, cx)
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("cmd-k");
        cx.update(|window, cx| {
            let search = screen.read(cx).sidebar.read(cx).search.clone();
            assert!(search.focus_handle(cx).is_focused(window));
        });
    }
}
