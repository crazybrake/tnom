//! Secondary windows: one chat each. A chat shows in one window at
//! most, so a second open of the same chat makes its window active.
use super::shell::Shell;
use crate::bridge::Bridge;
use gpui::{
    px, size, AnyWindowHandle, App, AppContext, Bounds, Entity, Global,
    WindowBounds, WindowOptions,
};
use im_app::action::Action;
use im_app::state::Notice;
use im_app::text::clean_text;
use im_app::view::ViewId;
use im_core::client::ChatId;
use std::collections::HashMap;

/// The open secondary windows and their views, by chat.
#[derive(Default)]
pub struct ChatWindows(pub HashMap<ChatId, (AnyWindowHandle, ViewId)>);

impl Global for ChatWindows {}

/// The number of open secondary windows.
pub fn count(cx: &App) -> usize {
    cx.try_global::<ChatWindows>().map_or(0, |w| w.0.len())
}

/// Opens `chat` in its own window, or makes its window active.
pub fn open_chat_window(
    bridge: &Entity<Bridge>,
    chat: ChatId,
    cx: &mut App,
) {
    let known = cx.default_global::<ChatWindows>().0.get(&chat).copied();
    if let Some((handle, _)) = known {
        let shown =
            handle.update(cx, |_, window, _| window.activate_window());
        if shown.is_ok() {
            return;
        }
        cx.global_mut::<ChatWindows>().0.remove(&chat);
    }
    let state = &bridge.read(cx).session.state;
    let Some(found) = state.snapshot.chats.iter().find(|c| c.id == chat)
    else {
        return;
    };
    let title = clean_text(&found.label);
    let view = bridge.update(cx, |bridge, _| {
        let view = bridge.session.state.add_view(false);
        bridge.session.perform_in(view, Action::SelectChat(chat.clone()));
        view
    });
    let bounds = Bounds::centered(None, size(px(480.), px(640.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(360.), px(480.))),
        titlebar: Some(chat_titlebar(title)),
        ..Default::default()
    };
    let shared = bridge.clone();
    let opened = cx.open_window(options, move |window, cx| {
        let shell =
            cx.new(|cx| Shell::new(shared, view, true, window, cx));
        cx.new(|cx| gpui_component::Root::new(shell, window, cx))
    });
    match opened {
        Ok(handle) => {
            let handle: AnyWindowHandle = handle.into();
            cx.global_mut::<ChatWindows>().0.insert(chat, (handle, view));
        }
        Err(_) => {
            bridge.update(cx, |b, _| b.session.state.remove_view(view));
            tracing::warn!("the chat window could not open");
        }
    }
}

/// The chat header shows the title, so the title bar is transparent
/// and draws no second title; the Window menu still lists the title.
pub fn chat_titlebar(title: String) -> gpui::TitlebarOptions {
    gpui::TitlebarOptions {
        title: Some(title.into()),
        appears_transparent: true,
        traffic_light_position: Some(gpui::point(px(12.), px(20.))),
    }
}

/// The left space of the header for the window buttons of macOS.
pub const TRAFFIC_LIGHTS: f32 = 76.0;

/// A secondary window closes: its view goes away.
pub fn window_closed(bridge: &Entity<Bridge>, view: ViewId, cx: &mut App) {
    if let Some(windows) = cx.try_global::<ChatWindows>() {
        let chat = windows
            .0
            .iter()
            .find(|(_, (_, v))| *v == view)
            .map(|(chat, _)| chat.clone());
        if let Some(chat) = chat {
            cx.global_mut::<ChatWindows>().0.remove(&chat);
        }
    }
    bridge.update(cx, |bridge, cx| {
        bridge.session.state.remove_view(view);
        cx.notify();
    });
}

/// The chat of a secondary window is gone: a toast in the main window
/// says so.
pub fn chat_gone(bridge: &Entity<Bridge>, cx: &mut App) {
    bridge.update(cx, |bridge, cx| {
        bridge.session.state.notice = Some(Notice {
            text: "The chat is gone, so its window closed".to_owned(),
            error: false,
            hint: None,
            in_sheet: false,
        });
        cx.notify();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::chat;
    use gpui::TestAppContext;
    use im_app::worker::Event;
    use im_core::client::Snapshot;

    fn snapshot(ids: &[&str]) -> Snapshot {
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
            chats: ids.iter().map(|id| chat(id, id)).collect(),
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
        }
    }

    fn setup(
        cx: &mut TestAppContext,
        dir: &tempfile::TempDir,
    ) -> Entity<Bridge> {
        cx.update(|cx| {
            gpui_component::init(cx);
            super::super::bind_keys(cx);
        });
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        bridge.session.state.apply(Event::Ready(snapshot(&["a", "b"])));
        bridge.session.perform(Action::SelectChat("b".into()));
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        cx.add_window(|window, cx| {
            Shell::new(shared, ViewId::MAIN, false, window, cx)
        });
        cx.run_until_parked();
        bridge
    }

    fn active(
        bridge: &Entity<Bridge>,
        view: ViewId,
        cx: &TestAppContext,
    ) -> Option<String> {
        bridge.read_with(cx, |b, _| {
            b.session.state.view_of(view).and_then(|v| v.active.clone())
        })
    }

    fn view_of(chat: &str, cx: &TestAppContext) -> ViewId {
        cx.read(|cx| cx.global::<ChatWindows>().0[chat].1)
    }

    #[gpui::test]
    fn open_in_new_window_moves_the_chat(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = setup(cx, &dir);
        cx.update(|cx| open_chat_window(&bridge, "b".into(), cx));
        cx.run_until_parked();
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);
        assert_eq!(active(&bridge, ViewId::MAIN, cx), None);
        let view = view_of("b", cx);
        assert_eq!(active(&bridge, view, cx).as_deref(), Some("b"));
    }

    #[gpui::test]
    fn a_second_open_activates_the_same_window(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = setup(cx, &dir);
        cx.update(|cx| open_chat_window(&bridge, "a".into(), cx));
        cx.update(|cx| open_chat_window(&bridge, "a".into(), cx));
        cx.run_until_parked();
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);
        assert_eq!(cx.update(|cx| count(cx)), 1);
    }

    #[gpui::test]
    fn a_gone_chat_closes_its_window_and_shows_a_toast(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = setup(cx, &dir);
        cx.update(|cx| open_chat_window(&bridge, "a".into(), cx));
        cx.run_until_parked();
        let view = view_of("a", cx);
        bridge.update(cx, |b, cx| {
            b.session.state.apply(Event::Update(snapshot(&["b"]), true));
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(cx.update(|cx| cx.windows().len()), 1);
        assert_eq!(cx.update(|cx| count(cx)), 0);
        let gone = bridge
            .read_with(cx, |b, _| b.session.state.view_of(view).is_none());
        assert!(gone);
        let notice = bridge.read_with(cx, |b, _| {
            b.session.state.notice.as_ref().map(|n| n.text.clone())
        });
        assert_eq!(
            notice.as_deref(),
            Some("The chat is gone, so its window closed")
        );
    }

    #[gpui::test]
    fn a_locked_session_covers_each_window(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = setup(cx, &dir);
        cx.update(|cx| open_chat_window(&bridge, "a".into(), cx));
        cx.run_until_parked();
        bridge.update(cx, |b, cx| {
            b.session.state.phase =
                im_app::state::Phase::Locked { first: false };
            cx.notify();
        });
        cx.run_until_parked();
        let covered = cx.update(|cx| {
            cx.windows().iter().all(|w| {
                w.update(cx, |root, _, cx| {
                    let root = root.downcast::<gpui_component::Root>();
                    root.map_or(true, |root| {
                        let view = root.read(cx).view().clone();
                        view.downcast::<Shell>().map_or(true, |shell| {
                            shell.read(cx).covered(cx)
                        })
                    })
                })
                .unwrap_or(true)
            })
        });
        assert!(covered);
    }

    #[gpui::test]
    fn selecting_a_chat_of_another_window_activates_that_window(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = setup(cx, &dir);
        cx.update(|cx| {
            let shared = bridge.clone();
            cx.set_global(super::super::OpenWindow(std::rc::Rc::new(
                move |chat, cx| open_chat_window(&shared, chat, cx),
            )));
        });
        cx.update(|cx| open_chat_window(&bridge, "a".into(), cx));
        cx.run_until_parked();
        let view = view_of("a", cx);
        let main = cx.update(|cx| cx.windows()[0]);
        main.update(cx, |root, window, cx| {
            let shell = root.downcast::<Shell>().unwrap();
            shell.update(cx, |shell, cx| {
                shell.open_chat("a".into(), window, cx)
            });
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(active(&bridge, view, cx).as_deref(), Some("a"));
        assert_eq!(
            active(&bridge, ViewId::MAIN, cx).as_deref(),
            Some("b")
        );
    }

    #[gpui::test]
    fn a_window_writes_the_scroll_state_of_its_own_view(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let bridge = setup(cx, &dir);
        bridge.update(cx, |b, _| {
            b.session.state.view_mut().at_bottom = false;
        });
        cx.update(|cx| open_chat_window(&bridge, "a".into(), cx));
        cx.run_until_parked();
        let main =
            bridge.read_with(cx, |b, _| b.session.state.view().at_bottom);
        assert!(!main);
    }

    #[test]
    fn a_chat_window_draws_no_second_title() {
        let bar = chat_titlebar("Bob".into());
        assert!(bar.appears_transparent);
        assert_eq!(bar.title.as_deref(), Some("Bob"));
    }
}
