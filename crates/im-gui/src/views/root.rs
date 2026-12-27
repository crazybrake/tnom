mod participant;

use super::composer::NativeComposerEvent;
use super::onboarding::{self, Fields};
use super::shell::Shell;
use crate::bridge::Bridge;
use crate::model::settings::GuiSettings;
use crate::model::unlock::{Screen, Step, UnlockFlow};
use crate::platform::Platform;
use gpui::{
    div, App, AppContext, Context, Entity, Hsla, IntoElement,
    ParentElement, Pixels, Point, Render, Styled, Subscription, Window,
};
use gpui_component::input::InputEvent;
use gpui_component::ActiveTheme;
use im_app::state::Phase;
use im_app::view::ViewId;
use im_app::worker::UnlockFailure;
use std::path::PathBuf;
use std::sync::Arc;
use zeroize::Zeroizing;

// The phase without its data, to see a change.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Seen {
    Locked,
    NeedsSetup,
    Open,
    Stopped,
}

fn seen(phase: &Phase) -> Seen {
    match phase {
        Phase::Locked { .. } => Seen::Locked,
        Phase::NeedsSetup => Seen::NeedsSetup,
        Phase::Open | Phase::Reading => Seen::Open,
        Phase::Stopped => Seen::Stopped,
    }
}

/// The window content. It shares the app-level bridge, redraws when
/// the bridge notifies, and shows the unlock screens until the profile
/// is open.
pub struct Root {
    bridge: Entity<Bridge>,
    platform: Arc<dyn Platform>,
    profile: PathBuf,
    pub(crate) flow: UnlockFlow,
    pub(crate) fields: Fields,
    pending_url: Option<Zeroizing<String>>,
    failures: u32,
    phase: Seen,
    /// The chat screen, made when the profile opens.
    chats: Option<Entity<Shell>>,
    participant: Option<participant::NativeParticipant>,
    pending_settings_source: Option<(u64, bool, u64)>,
    /// The screen whose text field got the focus, so that each screen
    /// focuses its field one time and a click elsewhere stays.
    focused: Option<Screen>,
    _subscriptions: Vec<Subscription>,
}

impl Root {
    fn phone_native_covered(&self, cx: &App) -> bool {
        self.participant.is_some()
            || self.bridge.read(cx).native_settings_visible
    }

    pub fn phone_settings_context(
        &self,
        cx: &App,
    ) -> im_app::native_settings::codec::UiContext {
        let settings = self.flow.settings();
        im_app::native_settings::codec::UiContext {
            version: super::about::version_text(),
            palette: super::appearance::PALETTE
                .map(|(name, color)| (name.to_owned(), color))
                .to_vec(),
            tor_hint: super::tor::TOR_HINT.to_owned(),
            theme: match super::phone_theme::choice(cx) {
                crate::model::settings::ThemePreference::System => 0,
                crate::model::settings::ThemePreference::Light => 1,
                crate::model::settings::ThemePreference::Dark => 2,
            },
            biometrics: settings.touch_id,
            ..Default::default()
        }
    }

    /// The bar about the backups opened Settings; one time.
    pub fn phone_take_backup_request(
        &self,
        cx: &mut Context<Self>,
    ) -> bool {
        self.bridge.update(cx, |bridge, _| {
            std::mem::take(&mut bridge.backup_requested)
        })
    }

    pub fn phone_settings_connection_requested(&self, cx: &App) -> bool {
        matches!(
            self.bridge.read(cx).session.state.view().panel,
            im_app::state::Panel::Status
        )
    }

    pub fn phone_settings_pending_source(
        &mut self,
        cx: &mut Context<Self>,
    ) -> u64 {
        if !cx.has_global::<crate::mobile::NativeSettings>()
            || !self.header_menus_allowed(cx)
            || !matches!(
                self.bridge.read(cx).session.state.view().panel,
                im_app::state::Panel::Devices
                    | im_app::state::Panel::Status
            )
        {
            self.pending_settings_source = None;
            return 0;
        }
        let generation = self.bridge.read(cx).session.state.generation();
        let connection = self.phone_settings_connection_requested(cx);
        if let Some((old, old_connection, token)) =
            self.pending_settings_source
        {
            if old == generation && old_connection == connection {
                return token;
            }
        }
        let token = crate::mobile::native_menu_token();
        self.pending_settings_source =
            Some((generation, connection, token));
        token
    }

    pub fn phone_settings_begin(
        &mut self,
        source: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.header_menus_allowed(cx) {
            return false;
        }
        let pending = self.phone_settings_pending_source(cx);
        if pending != 0 && pending == source {
            self.bridge.update(cx, |bridge, _| {
                bridge.session.perform(im_app::action::Action::ClosePanel)
            });
            self.pending_settings_source = None;
        } else {
            let Some(shell) = self.chats.as_ref() else {
                return false;
            };
            if !shell.update(cx, |shell, cx| {
                shell.take_settings_source(source, window, cx)
            }) {
                return false;
            }
        }
        self.bridge.update(cx, |bridge, cx| {
            bridge.native_settings_visible = true;
            bridge.session.set_interface_active(false);
            cx.notify();
        });
        true
    }

    pub fn phone_settings_end(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(shell) = &self.chats {
            shell.update(cx, |shell, cx| shell.focus_default(window, cx));
        }
        cx.notify();
    }

    /// Synthetic servers for a disposable visual probe, with no vault.
    #[cfg(feature = "ui-probe")]
    pub fn probe_servers(bridge: &mut Bridge) {
        bridge.session.state.phase = Phase::Open;
        bridge.session.state.snapshot.has_self = true;
        bridge.session.state.snapshot.has_access = true;
        bridge.session.state.snapshot.gateways = [
            (1, "Chat-only server", false),
            (7, "Invited server", true),
            (9, "Another server", true),
        ]
        .into_iter()
        .map(|(id, name, can_create)| im_core::client::GatewayView {
            confirmed: true,
            key: im_core::client::ServerKey([id as u8; 32]),
            alias: None,
            remove_problem: None,
            id,
            name: name.into(),
            endpoint: format!("{}7.onion:7443", "a".repeat(55)),
            registered: can_create,
            can_create,
            chat_tokens: 0,
            problem: None,
            halted: None,
            halted_chat: None,
            invite_balance: Some((2, 0)),
            invite_delayed: false,
            self_group: id == 1,
        })
        .collect();
    }

    /// Navigation control for the isolated simulator visual probe only.
    #[cfg(feature = "ui-probe")]
    pub fn probe_navigation(
        &mut self,
        target: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(shell) = self.chats.clone() else { return false };
        let chat = self
            .bridge
            .read(cx)
            .session
            .state
            .snapshot
            .chats
            .iter()
            .find(|chat| !chat.saved)
            .map(|chat| chat.id.clone());
        shell.update(cx, |shell, cx| {
            match target {
                0 => shell.back(cx),
                1 => {
                    let Some(chat) = chat else { return false };
                    shell.open_chat(chat, window, cx);
                }
                2 => shell.show_info(window, cx),
                3 => shell
                    .new_chat
                    .update(cx, |n, cx| n.new_group(window, cx)),
                _ => {}
            }
            true
        })
    }
    /// The surface that continues under the system bars on iOS.
    pub fn phone_background(&self, window: &Window, cx: &App) -> Hsla {
        let theme = cx.theme();
        let Some(shell) = self.chats.as_ref() else {
            return theme.background;
        };
        if self.phase != Seen::Open || self.flow.shows() {
            return theme.background;
        }
        let shell = shell.read(cx);
        let state = &self.bridge.read(cx).session.state;
        let (chat, background) = if shell.layout(window, cx).chat {
            (
                state.view_in(ViewId::MAIN).active.as_deref(),
                theme.background,
            )
        } else {
            (None, theme.sidebar)
        };
        super::appearance::surface(&state.appearance, chat, background, cx)
    }

    pub fn new(
        bridge: Entity<Bridge>,
        platform: Arc<dyn Platform>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        bridge.update(cx, |bridge, _| {
            bridge.platform = Some(platform.clone());
        });
        let state = &bridge.read(cx).session.state;
        let profile = state.path.clone();
        let failures = state.startup_failures;
        let phase = seen(&state.phase);
        let first = matches!(state.phase, Phase::Locked { first: true });
        let settings = GuiSettings::load(&profile);
        // a window that opens again starts where the session is.
        let (mut flow, step) = match phase {
            Seen::Open => (UnlockFlow::done(&settings), Step::None),
            Seen::Locked => UnlockFlow::new(first, &settings),
            Seen::NeedsSetup | Seen::Stopped => {
                let (flow, _) = UnlockFlow::new(true, &settings);
                (flow, Step::None)
            }
        };
        match phase {
            Seen::NeedsSetup => flow.needs_setup(),
            Seen::Stopped => flow.stopped(),
            Seen::Locked | Seen::Open => {}
        }
        super::phone_theme::initialize(settings.theme, window, cx);
        let fields = Fields::new(window, cx);
        let mut subscriptions =
            vec![cx.observe(&bridge, |root, _, cx| root.sync(cx))];
        subscriptions.push(cx.subscribe_in(
            &fields.tor_line,
            window,
            |root, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    super::tor::add_line(
                        &root.bridge,
                        ViewId::MAIN,
                        &root.fields.tor_line,
                        window,
                        cx,
                    );
                }
            },
        ));
        for field in
            [&fields.main, &fields.name, &fields.words, &fields.enrollment]
        {
            subscriptions.push(cx.subscribe_in(
                field,
                window,
                |root, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => {
                        root.submit(window, cx)
                    }
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ));
        }
        let mut root = Self {
            bridge,
            platform,
            profile,
            flow,
            fields,
            failures,
            phase,
            pending_url: None,
            chats: None,
            participant: None,
            pending_settings_source: None,
            focused: None,
            _subscriptions: subscriptions,
        };
        root.run(step, cx);
        root
    }

    /// Keep a system-camera code in memory until its form can open.
    pub fn phone_open_url(
        &mut self,
        text: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if text.len() > 4096
            || !text.starts_with("tnom:")
            || !text[5..].bytes().all(|b| {
                b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
            })
            || im_wire::envelope::open(text).is_none()
        {
            return false;
        }
        self.pending_url = Some(Zeroizing::new(text.to_owned()));
        cx.notify();
        true
    }

    /// Preserve a locked-profile handoff across native screen teardown.
    pub fn phone_take_pending_url(&mut self) -> Option<Zeroizing<String>> {
        self.pending_url.take()
    }

    fn deliver_url(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending_url.is_none() || self.phone_native_covered(cx) {
            return;
        }
        if self.phase == Seen::Open && !self.flow.shows() {
            let bridge = self.bridge.clone();
            let shell = self.chats.get_or_insert_with(|| {
                cx.new(|cx| {
                    Shell::new(bridge, ViewId::MAIN, false, window, cx)
                })
            });
            let code = self.pending_url.take();
            shell.update(cx, |s, cx| {
                s.new_chat
                    .update(cx, |n, cx| n.enter_code(code, window, cx))
            });
        } else if matches!(
            self.flow.screen,
            Screen::Welcome | Screen::ServerCode | Screen::LinkCode
        ) {
            let code = self.pending_url.take().unwrap();
            let link = im_wire::envelope::open(&code)
                .is_some_and(|body| body.starts_with(b"IMLNK"));
            self.flow.incoming_code(link);
            self.fields.advanced = false;
            self.fields.main.update(cx, |f, cx| {
                f.set_value(code.as_str(), window, cx)
            });
        }
    }

    /// Query or perform one back step on an open phone screen.
    pub fn phone_back(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        commit: bool,
        offset: f32,
    ) -> bool {
        if self.phase != Seen::Open
            || self.flow.shows()
            || self.phone_native_covered(cx)
        {
            return false;
        }
        self.chats.as_ref().is_some_and(|shell| {
            shell.update(cx, |shell, cx| {
                shell.phone_back(window, cx, commit, offset)
            })
        })
    }

    pub fn phone_composer(
        &self,
        window: &Window,
        cx: &App,
        include_text: bool,
    ) -> Option<super::NativeComposerSnapshot> {
        if self.phase != Seen::Open
            || self.flow.shows()
            || self.phone_native_covered(cx)
        {
            return None;
        }
        let shell = self.chats.as_ref()?.read(cx);
        if !shell.native_message_allowed(window, cx) {
            return None;
        }
        shell.composer.read(cx).native_snapshot(window, cx, include_text)
    }

    pub fn phone_composer_event(
        &mut self,
        event: NativeComposerEvent<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (focused, command) = (event.focused, event.command);
        if self.phase != Seen::Open || self.flow.shows() {
            return false;
        }
        let Some(shell) = self.chats.as_ref() else {
            return false;
        };
        let shell = shell.read(cx);
        let cleanup = !focused && (command == 4 || command == 2);
        if !cleanup
            && (self.phone_native_covered(cx)
                || !shell.native_message_allowed(window, cx))
        {
            return false;
        }
        let composer = shell.composer.clone();
        composer.update(cx, |v, cx| v.native_event(event, window, cx))
    }

    fn header_menus_allowed(&self, cx: &App) -> bool {
        self.phase == Seen::Open
            && !self.flow.shows()
            && !self.phone_native_covered(cx)
            && matches!(
                self.bridge.read(cx).session.state.phase,
                Phase::Open
            )
            && !self.bridge.read(cx).session.is_locking()
    }

    pub fn phone_list_search(
        &self,
        window: &Window,
        cx: &App,
    ) -> Option<(gpui::Bounds<Pixels>, String, bool, gpui::Bounds<Pixels>)>
    {
        if !self.header_menus_allowed(cx) {
            return None;
        }
        let shell = self.chats.as_ref()?.read(cx);
        if !shell.layout(window, cx).list
            || shell
                .layers(window, cx)
                .iter()
                .any(|layer| *layer != crate::model::keys::Layer::Search)
        {
            return None;
        }
        let list = shell.sidebar.read(cx);
        if !list.search_revealed() {
            return None;
        }
        let bounds = list.native_search_bounds.get()?;
        let clip =
            if list.search_open { bounds } else { list.search_viewport() };
        let visible = bounds.intersect(&clip);
        if visible.size.width <= gpui::px(0.)
            || visible.size.height <= gpui::px(0.)
        {
            return None;
        }
        Some((
            bounds,
            list.search.read(cx).value().to_string(),
            list.search_open,
            clip,
        ))
    }

    pub fn phone_list_search_edit(
        &mut self,
        text: &str,
        command: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((_, _, active, _)) = self.phone_list_search(window, cx)
        else {
            return false;
        };
        if !matches!((command, active), (0..=2, true) | (3, false)) {
            return false;
        }
        let list = self.chats.as_ref().unwrap().read(cx).sidebar.clone();
        list.update(cx, |list, cx| match command {
            0 => list.search.update(cx, |search, cx| {
                search.set_value(text, window, cx);
            }),
            1 => list.hide_search(window, cx),
            2 => list.open_first(cx),
            3 => list.show_search(window, cx),
            _ => (),
        });
        true
    }

    pub fn phone_header_colors(&self, cx: &App) -> ([f32; 4], [f32; 4]) {
        let background: gpui::Rgba = cx.theme().primary.into();
        let foreground: gpui::Rgba = cx.theme().primary_foreground.into();
        (
            [background.r, background.g, background.b, background.a],
            [foreground.r, foreground.g, foreground.b, foreground.a],
        )
    }

    pub fn phone_header_menu(
        &mut self,
        slot: u32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<super::PhoneMessageMenu> {
        let shell = self.chats.clone()?;
        if !self.header_menus_allowed(cx) {
            shell.update(cx, |shell, _| shell.clear_header_menus());
            return None;
        }
        shell.update(cx, |shell, cx| {
            shell.header_menu_snapshot(slot, window, cx)
        })
    }

    pub fn phone_header_action(
        &mut self,
        token: u64,
        code: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(shell) = self.chats.clone() else {
            return false;
        };
        if !self.header_menus_allowed(cx) {
            shell.update(cx, |shell, _| shell.clear_header_menus());
            return false;
        }
        shell.update(cx, |shell, cx| {
            shell.header_menu_action(token, code, window, cx)
        })
    }

    pub fn phone_member_menu(
        &self,
        token: u64,
        window: &Window,
        cx: &App,
    ) -> Option<super::PhoneMessageMenu> {
        if self.phase != Seen::Open
            || self.flow.shows()
            || self.phone_native_covered(cx)
        {
            return None;
        }
        let shell = self.chats.as_ref()?.read(cx);
        if shell.native_message_allowed(window, cx) {
            shell.feed.read(cx).native_member_snapshot(token, window, cx)
        } else if shell.native_info_member_allowed(window, cx) {
            shell.info.read(cx).native_member_snapshot(token, window, cx)
        } else {
            None
        }
    }

    fn phone_member_action(
        &mut self,
        token: u64,
        action: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let shell = self.chats.as_ref()?.read(cx);
        let (feed, info) = (shell.feed.clone(), shell.info.clone());
        let in_feed = feed.read(cx).has_native_member_token(token);
        let in_info = info.read(cx).has_native_member_token(token);
        if !in_feed && !in_info {
            return None;
        }
        if action == Some(0) {
            return Some(if in_feed {
                feed.update(cx, |f, cx| {
                    f.native_member_action(token, 0, cx)
                })
            } else {
                info.update(cx, |i, cx| {
                    i.native_member_action(token, 0, window, cx)
                })
            });
        }
        if self.phone_member_menu(token, window, cx).is_none() {
            return Some(false);
        }
        Some(match action {
            None => true,
            Some(code) if in_feed => feed.update(cx, |f, cx| {
                f.native_member_action(token, code, cx)
            }),
            Some(code) => info.update(cx, |i, cx| {
                i.native_member_action(token, code, window, cx)
            }),
        })
    }

    pub fn phone_message_menu(
        &mut self,
        at: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<super::PhoneMessageMenu> {
        if self.phase != Seen::Open
            || self.flow.shows()
            || self.phone_native_covered(cx)
        {
            return None;
        }
        let shell = self.chats.as_ref()?.clone();
        if shell.read(cx).native_info_member_allowed(window, cx) {
            let info = shell.read(cx).info.clone();
            return info.update(cx, |i, cx| {
                i.native_member_prepare(at, window, cx)
            });
        }
        if shell.read(cx).native_chat_allowed(window, cx) {
            return shell.update(cx, |s, cx| {
                s.native_chat_prepare(at, window, cx)
            });
        }
        let shell = shell.read(cx);
        if !shell.native_message_allowed(window, cx) {
            return None;
        }
        let feed = shell.feed.clone();
        feed.update(cx, |feed, cx| feed.native_prepare(at, window, cx))
    }

    pub fn phone_message_menu_action(
        &mut self,
        token: u64,
        action: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.phone_native_covered(cx) && action != Some(0) {
            return false;
        }
        if let Some(result) =
            self.phone_member_action(token, action, window, cx)
        {
            return result;
        }
        if let Some(shell) = self.chats.clone() {
            if shell
                .read(cx)
                .native_chat
                .as_ref()
                .is_some_and(|m| m.0 == token)
            {
                if action != Some(0)
                    && (self.phase != Seen::Open || self.flow.shows())
                {
                    return false;
                }
                return shell.update(cx, |s, cx| {
                    s.native_chat_action(token, action, window, cx)
                });
            }
        }
        if action == Some(0) {
            let feed = self
                .chats
                .as_ref()
                .map(|shell| shell.read(cx).feed.clone());
            return feed.is_some_and(|feed| {
                feed.update(cx, |feed, cx| {
                    feed.native_action(token, 0, cx)
                })
            });
        }
        if self.phase != Seen::Open || self.flow.shows() {
            return false;
        }
        let Some(shell) = self.chats.as_ref() else {
            return false;
        };
        let shell = shell.read(cx);
        if !shell.native_message_allowed(window, cx) {
            return false;
        }
        let feed = shell.feed.clone();
        feed.update(cx, |feed, cx| match action {
            Some(action) => feed.native_action(token, action, cx),
            None => feed.native_valid(token, cx),
        })
    }

    /// A swipe that starts inside the composer belongs to the field.
    pub fn phone_back_touch_allowed(
        &self,
        at: Point<Pixels>,
        window: &Window,
        cx: &App,
    ) -> bool {
        self.phase == Seen::Open
            && !self.flow.shows()
            && self.chats.as_ref().is_some_and(|shell| {
                shell.read(cx).phone_back_touch_allowed(at, window, cx)
            })
    }

    /// Query or reveal search from the header of an open phone screen.
    pub fn phone_pull_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        y: f32,
        upward: bool,
        finish: bool,
    ) -> bool {
        if self.phase != Seen::Open || self.flow.shows() {
            return false;
        }
        self.chats.as_ref().is_some_and(|shell| {
            shell.update(cx, |shell, cx| {
                shell.phone_pull_search(window, cx, y, upward, finish)
            })
        })
    }

    pub fn bridge(&self) -> &Entity<Bridge> {
        &self.bridge
    }

    // R2: each rise of `startup_failures` is one failed unlock; the
    // reason is taken, so that a later failure with no reason is not
    // read as the old one.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let failures = self.failures;
        let (count, failure, phase) =
            self.bridge.update(cx, |bridge, _| {
                let state = &mut bridge.session.state;
                let failure = (state.startup_failures != failures)
                    .then(|| state.unlock_failure.take());
                (state.startup_failures, failure, seen(&state.phase))
            });
        self.failures = count;
        let error = self.bridge.update(cx, |bridge, _| {
            bridge.session.state.restore_error.take()
        });
        if let Some(error) = error {
            self.flow.restore_failed(error);
        }
        if let Some(failure) = failure {
            let failure = failure.unwrap_or(UnlockFailure::Other);
            let step = self.flow.failed(failure);
            self.run(step, cx);
        }
        if phase != self.phase {
            if phase != Seen::Open {
                if let Some(target) = self.participant.take() {
                    self.bridge.update(cx, |bridge, _| {
                        target.dismiss_output(&mut bridge.session.state);
                    });
                }
                if let Some(shell) = &self.chats {
                    let feed = shell.read(cx).feed.clone();
                    feed.update(cx, |feed, cx| {
                        feed.cover_native(false, cx)
                    });
                }
            }
            if crate::mobile::native_composer(cx) && phase != Seen::Open {
                self.chats = None;
            }
            self.phase = phase;
            match phase {
                Seen::Open => {
                    let step = self.flow.opened();
                    self.run(step, cx);
                }
                Seen::NeedsSetup => self.flow.needs_setup(),
                Seen::Stopped => self.flow.stopped(),
                Seen::Locked => {}
            }
        }
        cx.notify();
    }

    /// Runs one step of the flow. The Keychain calls can wait for Touch
    /// ID, so they run on a background task, never on this thread.
    fn run(&mut self, step: Step, cx: &mut Context<Self>) {
        match step {
            Step::None => {}
            Step::Perform(action) => {
                self.bridge.update(cx, |bridge, _| {
                    bridge.session.perform(action);
                });
            }
            Step::ReadKeychain => {
                let platform = self.platform.clone();
                let profile = self.profile.clone();
                let read = cx.background_spawn(async move {
                    platform.read_password(&profile)
                });
                cx.spawn(async move |this, cx| {
                    let result = read.await;
                    let _ = this.update(cx, |root, cx| {
                        let step = root.flow.keychain(result);
                        root.run(step, cx);
                        cx.notify();
                    });
                })
                .detach();
            }
            Step::SaveKeychain => {
                let Some(password) = self.flow.take_password() else {
                    return;
                };
                let platform = self.platform.clone();
                let profile = self.profile.clone();
                let preferences = self.bridge.read(cx).preferences.clone();
                let save = cx.background_spawn(async move {
                    platform
                        .save_password(&profile, &password)
                        .map_err(|_| "Keychain entry not saved")?;
                    if let Some(writer) = preferences {
                        use crate::model::preferences::PreferenceChange;
                        writer
                            .write(PreferenceChange::TouchId(true))?
                            .recv()
                            .unwrap_or(Err("Preference writer stopped"))
                    } else {
                        GuiSettings::update(&profile, |settings| {
                            settings.touch_id = true;
                        })
                        .map_err(|_| "gui.json not saved")
                    }
                });
                cx.spawn(async move |this, cx| {
                    if let Err(reason) = save.await {
                        tracing::warn!(reason);
                        return;
                    }
                    let _ = this.update(cx, |root, cx| {
                        root.flow.keychain_saved();
                        cx.notify();
                    });
                })
                .detach();
            }
            Step::DeleteKeychain => {
                let platform = self.platform.clone();
                let profile = self.profile.clone();
                cx.background_spawn(async move {
                    platform.delete_password(&profile);
                })
                .detach();
            }
            Step::SaveSettings => {
                let flow = self.flow.settings();
                if let Some(writer) =
                    self.bridge.read(cx).preferences.clone()
                {
                    use crate::model::preferences::PreferenceChange;
                    let reply = writer.write(PreferenceChange::Identity {
                        touch_id: flow.touch_id,
                        show_text: flow.show_text,
                    });
                    cx.background_spawn(async move {
                        let saved = reply.and_then(|reply| {
                            reply.recv().unwrap_or(Err(
                                "Preference writer stopped",
                            ))
                        });
                        if let Err(reason) = saved {
                            tracing::warn!(reason);
                        }
                    })
                    .detach();
                } else {
                    let saved = GuiSettings::update(&self.profile, |s| {
                        s.touch_id = flow.touch_id;
                        s.show_text = flow.show_text;
                    });
                    if saved.is_err() {
                        tracing::warn!("gui.json not saved");
                    }
                }
            }
        }
    }

    pub(crate) fn begin(&mut self, cx: &mut Context<Self>) {
        self.flow.begin();
        cx.notify();
    }

    pub(crate) fn submit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fields = &self.fields;
        let step = if self.flow.screen == Screen::ServerCode
            && fields.advanced
        {
            let endpoint = Fields::take(&fields.endpoint, window, cx);
            let pin = Fields::take(&fields.pin, window, cx);
            let enrollment = Fields::take(&fields.enrollment, window, cx);
            self.flow.submit_advanced(&endpoint, &pin, enrollment)
        } else if self.flow.screen == Screen::LinkName {
            let input = Fields::take(&fields.name, window, cx);
            self.flow.submit(input)
        } else if self.flow.screen == Screen::Restore {
            // the words stay: one of them can be wrong
            let input = Fields::peek(&fields.words, cx);
            self.flow.submit(input)
        } else {
            let input = Fields::take(&fields.main, window, cx);
            self.flow.submit(input)
        };
        self.run(step, cx);
        cx.notify();
    }

    /// The server code from the clipboard goes into the masked field.
    pub(crate) fn paste(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = cx.read_from_clipboard().and_then(|i| i.text())
        else {
            return;
        };
        let text = Zeroizing::new(text);
        self.fields.main.update(cx, |state, cx| {
            state.set_value(text.as_str(), window, cx);
        });
        cx.notify();
    }

    pub(crate) fn begin_link(&mut self, cx: &mut Context<Self>) {
        self.flow.begin_link();
        cx.notify();
    }

    pub(crate) fn begin_restore(&mut self, cx: &mut Context<Self>) {
        let step = self.flow.begin_restore();
        self.run(step, cx);
        cx.notify();
    }

    pub(crate) fn choose_backup(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let file = super::backup::choose_path(false, cx).await;
            let _ = this.update(cx, |root, cx| {
                if let Some(file) = file {
                    root.flow.choose_file(file);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn read_restored(&mut self, cx: &mut Context<Self>) {
        let action = im_app::action::Action::ReadRestored;
        super::perform_in(&self.bridge, ViewId::MAIN, action, cx);
    }

    pub(crate) fn link_seen(&mut self, cx: &mut Context<Self>) {
        self.flow.link_seen();
        cx.notify();
    }

    pub(crate) fn toggle_advanced(&mut self, cx: &mut Context<Self>) {
        self.fields.advanced = !self.fields.advanced;
        cx.notify();
    }

    pub(crate) fn accept(&mut self, yes: bool, cx: &mut Context<Self>) {
        let step = self.flow.accept_touch_id(yes);
        self.run(step, cx);
        cx.notify();
    }

    pub(crate) fn retry(&mut self, cx: &mut Context<Self>) {
        let step = self.flow.retry();
        self.run(step, cx);
        cx.notify();
    }
}

impl Render for Root {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.deliver_url(window, cx);
        if !matches!(self.flow.screen, Screen::Restore | Screen::Working)
            && !self.fields.words.read(cx).value().is_empty()
        {
            Fields::take(&self.fields.words, window, cx);
        }
        let open = matches!(self.phase, Seen::Open);
        crate::mobile::password_input(
            (open
                && matches!(
                    self.bridge
                        .read(cx)
                        .session
                        .state
                        .view_in(ViewId::MAIN)
                        .panel,
                    im_app::state::Panel::LinkPassword
                ))
                || (!open
                    && matches!(
                        self.flow.screen,
                        Screen::NewPassword
                            | Screen::Confirm
                            | Screen::Password,
                    )),
        );
        if !open || self.flow.shows() {
            let screen = self.flow.screen;
            let field = matches!(
                screen,
                Screen::ServerCode
                    | Screen::LinkCode
                    | Screen::LinkName
                    | Screen::Restore
                    | Screen::NewPassword
                    | Screen::Confirm
                    | Screen::Password
            );
            if field && self.focused != Some(screen) {
                self.focused = Some(screen);
                let main = if screen == Screen::LinkName {
                    self.fields.name.clone()
                } else if screen == Screen::Restore {
                    self.fields.words.clone()
                } else {
                    self.fields.main.clone()
                };
                cx.defer_in(window, move |_, window, cx| {
                    main.update(cx, |field, cx| field.focus(window, cx));
                });
            } else if !field {
                self.focused = None;
            }
            return onboarding::render(self, cx);
        }
        let bridge = self.bridge.clone();
        let chats = self.chats.get_or_insert_with(|| {
            cx.new(|cx| {
                Shell::new(bridge, ViewId::MAIN, false, window, cx)
            })
        });
        div().size_full().child(chats.clone()).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::Root;
    use crate::bridge::Bridge;
    use crate::model::unlock::Screen;
    use crate::platform::fake::FakePlatform;
    use crate::views::NativeComposerEvent;
    use gpui::{AppContext, TestAppContext};
    use std::sync::Arc;

    #[gpui::test]
    fn startup_tor_line_return_does_not_submit_the_password(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let bridge =
            cx.new(|_| Bridge::new(dir.path().join("p"), false).unwrap());
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(bridge, Arc::new(FakePlatform::new()), window, cx)
        });
        root.update_in(cx, |r, _, cx| {
            r.flow.screen = Screen::Password;
            r.fields.tor_expanded = true;
            cx.notify();
        });
        cx.run_until_parked();
        root.update_in(cx, |r, window, cx| {
            r.fields.tor_line.update(cx, |f, cx| {
                f.set_value("obfs4 192.0.2.1:443", window, cx);
                f.focus(window, cx);
            });
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        root.update_in(cx, |r, _, cx| {
            assert_eq!(r.flow.screen, Screen::Password);
            assert!(r.fields.tor_line.read(cx).value().is_empty());
        });
    }

    #[gpui::test]
    fn the_restore_form_warns_about_the_other_devices(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let bridge =
            cx.new(|_| Bridge::new(dir.path().join("p"), false).unwrap());
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(bridge, Arc::new(FakePlatform::new()), window, cx)
        });
        root.update_in(cx, |r, _, cx| {
            r.flow.screen = Screen::Restore;
            cx.notify();
        });
        cx.run_until_parked();
        let bounds = |cx: &mut gpui::VisualTestContext, name| {
            cx.debug_bounds(name).expect(name)
        };
        let soon = bounds(cx, "restore-soon");
        let others = bounds(cx, "restore-others");
        let words = bounds(cx, "restore-words");
        assert!(soon.bottom() <= others.top());
        assert!(others.bottom() <= words.top(), "before the words");
    }

    #[gpui::test]
    fn phone_url_prefills_setup_without_starting_it(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let bridge =
            cx.new(|_| Bridge::new(dir.path().join("p"), false).unwrap());
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(
                bridge.clone(),
                Arc::new(FakePlatform::new()),
                window,
                cx,
            )
        });
        let code = im_wire::envelope::seal(b"IMTEST00payload").unwrap();
        root.update_in(cx, |r, window, cx| {
            assert!(r.phone_open_url(&code, cx));
            r.deliver_url(window, cx);
            assert_eq!(r.flow.screen, Screen::ServerCode);
            assert_eq!(
                r.fields.main.read(cx).value().as_str(),
                code.as_str()
            );
            assert!(r.pending_url.is_none());
            r.flow.screen = Screen::LinkCode;
            r.fields.advanced = true;
            assert!(r.phone_open_url(&code, cx));
            r.deliver_url(window, cx);
            assert_eq!(r.flow.screen, Screen::ServerCode);
            assert!(!r.fields.advanced);
            let link =
                im_wire::envelope::seal(b"IMLNK002payload").unwrap();
            assert!(r.phone_open_url(&link, cx));
            r.deliver_url(window, cx);
            assert_eq!(r.flow.screen, Screen::LinkCode);
            assert!(matches!(
                r.bridge.read(cx).session.state.phase,
                im_app::state::Phase::Locked { .. }
            ));
        });
    }

    #[gpui::test]
    fn phone_url_waits_for_unlock_and_opens_confirmation(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_component::init);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let dir = tempfile::tempdir().unwrap();
        let bridge =
            cx.new(|_| Bridge::new(dir.path().join("p"), false).unwrap());
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(
                bridge.clone(),
                Arc::new(FakePlatform::new()),
                window,
                cx,
            )
        });
        let code = im_wire::envelope::seal(b"IMTEST00payload").unwrap();
        root.update_in(cx, |r, window, cx| {
            assert!(!r.phone_open_url("https://example.org", cx));
            assert!(!r.phone_open_url("tnom:abc?x=1", cx));
            assert!(!r.phone_open_url("tnom:broken", cx));
            r.flow.screen = Screen::Password;
            assert!(r.phone_open_url(&code, cx));
            r.deliver_url(window, cx);
            assert_eq!(r.flow.screen, Screen::Password);
            assert_eq!(r.pending_url.as_deref(), Some(&*code));
            let pending = r.phone_take_pending_url().unwrap();
            assert!(r.pending_url.is_none());
            assert!(r.phone_open_url(&pending, cx));
        });
        bridge.update(cx, |b, cx| {
            b.session.state = crate::model::fixtures::state(vec![]);
            cx.notify();
        });
        cx.run_until_parked();
        root.update_in(cx, |r, _, cx| r.accept(false, cx));
        cx.run_until_parked();
        root.update_in(cx, |r, _, cx| {
            assert!(r.pending_url.is_none());
            let s = r.chats.as_ref().unwrap().read(cx);
            assert!(s.new_chat.read(cx).joining);
        });
    }

    #[gpui::test]
    fn direct_info_header_opens_native_without_gpui_info(
        cx: &mut TestAppContext,
    ) {
        native_info_header(cx, false);
    }

    #[gpui::test]
    fn group_info_header_opens_native_without_gpui_info(
        cx: &mut TestAppContext,
    ) {
        native_info_header(cx, true);
    }

    fn native_connection_entry(cx: &mut TestAppContext, chat_open: bool) {
        use crate::model::fixtures::{chat, state};
        use im_app::{action::Action, state::Panel};
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::NativeSettings);
            cx.set_reduce_motion(true);
        });
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|_| {
            let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
            b.session.state = state(vec![chat("a", "Ann")]);
            b.session.state.online = None;
            b.session.state.connection_pending = true;
            if chat_open {
                b.session.state.dispatch(Action::SelectChat("a".into()));
            }
            b
        });
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(
                bridge.clone(),
                Arc::new(FakePlatform::new()),
                window,
                cx,
            )
        });
        cx.simulate_resize(gpui::size(gpui::px(390.), gpui::px(700.)));
        cx.run_until_parked();
        if !chat_open {
            root.update(cx, |r, cx| {
                r.chats.as_ref().unwrap().update(cx, |s, cx| s.back(cx));
            });
            cx.run_until_parked();
        }
        let selected = bridge
            .read_with(cx, |b, _| b.session.state.view().active.clone());
        let selector = if chat_open {
            "chat-connection-progress"
        } else {
            "connection-indicator"
        };
        let at = cx.debug_bounds(selector).expect("status label").center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("sync-status-sheet").is_none());
        let source =
            root.update(cx, |r, cx| r.phone_settings_pending_source(cx));
        assert_ne!(source, 0);
        assert!(root.update(cx, |r, cx| r
            .phone_settings_connection_requested(cx)));
        assert!(root.update_in(cx, |r, w, cx| r
            .phone_settings_begin(source, w, cx)));
        assert!(bridge.read_with(cx, |b, _| b.native_settings_visible));
        assert!(bridge.read_with(cx, |b, _| matches!(
            b.session.state.view().panel,
            Panel::None
        )));
        assert_eq!(
            bridge.read_with(cx, |b, _| b
                .session
                .state
                .view()
                .active
                .clone()),
            selected
        );
        assert_eq!(
            root.update(cx, |r, cx| r.phone_settings_pending_source(cx)),
            0
        );
    }

    #[gpui::test]
    fn native_connection_header_opens_from_list(cx: &mut TestAppContext) {
        native_connection_entry(cx, false);
    }

    #[gpui::test]
    fn native_connection_header_opens_from_chat(cx: &mut TestAppContext) {
        native_connection_entry(cx, true);
    }

    #[gpui::test]
    fn native_device_request_has_a_source_without_an_active_chat(
        cx: &mut TestAppContext,
    ) {
        use crate::model::fixtures::state;
        cx.update(gpui_component::init);
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::NativeSettings);
        });
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|_| {
            let mut bridge =
                Bridge::new(dir.path().join("p"), false).unwrap();
            bridge.session.state = state(vec![]);
            bridge.session.state.view_mut().panel =
                im_app::state::Panel::Devices;
            bridge
        });
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(
                bridge.clone(),
                Arc::new(FakePlatform::new()),
                window,
                cx,
            )
        });
        cx.run_until_parked();
        let source = root
            .update(cx, |root, cx| root.phone_settings_pending_source(cx));
        assert_ne!(source, 0);
        bridge.update(cx, |b, _| {
            b.session.state.view_mut().panel =
                im_app::state::Panel::Status;
        });
        let changed =
            root.update(cx, |r, cx| r.phone_settings_pending_source(cx));
        assert_ne!(source, changed);
        assert!(!root.update_in(cx, |r, w, cx| r
            .phone_settings_begin(source, w, cx)));
        bridge.update(cx, |b, _| {
            b.session.state.view_mut().panel =
                im_app::state::Panel::Devices;
        });
        let source =
            root.update(cx, |r, cx| r.phone_settings_pending_source(cx));
        assert!(root.update_in(cx, |root, window, cx| root
            .phone_settings_begin(source, window, cx)));
        assert!(bridge.read_with(cx, |b, _| b.native_settings_visible));
        assert!(bridge.read_with(cx, |b, _| matches!(
            b.session.state.view().panel,
            im_app::state::Panel::None
        )));
        assert_eq!(
            root.update(cx, |root, cx| root
                .phone_settings_pending_source(cx)),
            0
        );
    }

    #[gpui::test]
    fn native_header_menu_root_invalidates_on_lock(
        cx: &mut TestAppContext,
    ) {
        use crate::model::fixtures::{chat, state};
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_reduce_motion(true);
        });
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|_| {
            let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
            b.session.state = state(vec![chat("a", "Ann")]);
            b.session
                .state
                .dispatch(im_app::action::Action::SelectChat("a".into()));
            b
        });
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(
                bridge.clone(),
                Arc::new(FakePlatform::new()),
                window,
                cx,
            )
        });
        cx.simulate_resize(gpui::size(gpui::px(390.), gpui::px(700.)));
        cx.run_until_parked();
        let menu = root.update_in(cx, |r, w, cx| {
            r.phone_header_menu(2, w, cx).unwrap()
        });
        root.update_in(cx, |r, w, cx| {
            let colors = r.phone_header_colors(cx);
            r.chats.as_ref().unwrap().update(cx, |s, _| {
                s.phone_back_offset = gpui::px(80.);
            });
            assert!(r.phone_header_menu(2, w, cx).is_none());
            assert_eq!(r.phone_header_colors(cx), colors);
            r.chats.as_ref().unwrap().update(cx, |s, _| {
                s.phone_back_offset = gpui::px(0.);
            });
            assert_eq!(r.phone_header_colors(cx), colors);
            r.phase = super::Seen::Locked;
            assert!(!r.phone_header_action(menu.token, 1, w, cx));
            assert!(r.phone_header_menu(2, w, cx).is_none());
            r.phase = super::Seen::Open;
            let fresh = r.phone_header_menu(2, w, cx).unwrap();
            assert_ne!(fresh.token, menu.token);
        });
    }

    #[gpui::test]
    fn native_list_search_edits_and_rejects_closed_or_locked_source(
        cx: &mut TestAppContext,
    ) {
        use crate::model::fixtures::{chat, state};
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_reduce_motion(true);
        });
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|_| {
            let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
            b.session.state = state(vec![chat("a", "שלום")]);
            b
        });
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(bridge, Arc::new(FakePlatform::new()), window, cx)
        });
        cx.simulate_resize(gpui::size(gpui::px(390.), gpui::px(700.)));
        cx.run_until_parked();
        root.update(cx, |r, cx| {
            r.chats.as_ref().unwrap().update(cx, |s, cx| s.back(cx));
        });
        cx.run_until_parked();
        root.update_in(cx, |r, w, cx| {
            let list = r.chats.as_ref().unwrap().read(cx).sidebar.clone();
            list.update(cx, |list, cx| {
                list.reveal_search(cx);
                // The real viewport was measured by the first layout.
                list.native_search_bounds.set(Some(gpui::Bounds::new(
                    list.search_viewport().origin,
                    gpui::size(gpui::px(390.), gpui::px(44.)),
                )));
            });
            assert!(!r.phone_list_search(w, cx).unwrap().2);
            assert!(!r.phone_list_search_edit("late", 0, w, cx));
            assert!(!r.phone_list_search_edit("", 2, w, cx));
            assert!(r.phone_list_search_edit("", 3, w, cx));
            assert!(r.phone_list_search(w, cx).unwrap().2);
            assert!(!r.phone_list_search_edit("", 3, w, cx));
            assert!(r.phone_list_search_edit("שלום", 0, w, cx));
            assert_eq!(r.phone_list_search(w, cx).unwrap().1, "שלום");
            r.phase = super::Seen::Locked;
            assert!(!r.phone_list_search_edit("late", 0, w, cx));
            r.phase = super::Seen::Open;
            assert!(r.phone_list_search_edit("", 1, w, cx));
            assert!(r.phone_list_search(w, cx).is_none());
            assert!(!r.phone_list_search_edit("late", 0, w, cx));
        });
    }

    #[gpui::test]
    fn native_group_creation_opens_without_an_active_chat_and_consumes_source(
        cx: &mut TestAppContext,
    ) {
        use crate::model::fixtures::{gateway, state};
        use std::{cell::Cell, rc::Rc};
        cx.update(gpui_component::init);
        let shown = Rc::new(Cell::new(0));
        let source = shown.clone();
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::NativeMemberPresenter(Rc::new(
                move |token| source.set(token),
            )));
        });
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|_| {
            let mut bridge =
                Bridge::new(dir.path().join("p"), false).unwrap();
            bridge.session.state = state(vec![]);
            bridge.session.state.snapshot.gateways =
                vec![gateway(1, "One"), gateway(2, "Two")];
            bridge
        });
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(
                bridge.clone(),
                Arc::new(FakePlatform::new()),
                window,
                cx,
            )
        });
        cx.run_until_parked();
        root.update_in(cx, |root, window, cx| {
            let form =
                root.chats.as_ref().unwrap().read(cx).new_chat.clone();
            form.update(cx, |form, cx| form.new_group(window, cx));
            assert_ne!(shown.get(), 0);
            let token =
                root.phone_participant_open(shown.get(), window, cx);
            assert_ne!(token, 0);
            let data: serde_json::Value = serde_json::from_str(
                &root.phone_participant_snapshot(token, cx).unwrap(),
            )
            .unwrap();
            assert_eq!(
                data["creation"]["servers"].as_array().unwrap().len(),
                2
            );
            assert!(data["creation"]["created"].is_null());
            root.phone_participant_close(token, window, cx);
            assert_eq!(
                root.phone_participant_open(shown.get(), window, cx),
                0
            );
        });
    }

    fn native_info_header(cx: &mut TestAppContext, group: bool) {
        use crate::model::fixtures::{chat, group as team, state};
        use im_app::action::Action;
        use std::{cell::Cell, rc::Rc};
        cx.update(gpui_component::init);
        let shown = Rc::new(Cell::new(0));
        let source = shown.clone();
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_reduce_motion(true);
            cx.set_global(crate::mobile::NativeMemberPresenter(Rc::new(
                move |token| source.set(token),
            )));
        });
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|_| {
            let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
            let selected = if group {
                team("d", "Team", im_core::group::Rights::ALL)
            } else {
                chat("d", "Ann")
            };
            b.session.state = state(vec![selected, chat("other", "Bob")]);
            b.session.state.dispatch(Action::SelectChat("d".into()));
            b
        });
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(
                bridge.clone(),
                Arc::new(FakePlatform::new()),
                window,
                cx,
            )
        });
        cx.simulate_resize(gpui::size(gpui::px(390.), gpui::px(900.)));
        cx.run_until_parked();
        let at = cx.debug_bounds("chat-info-header").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert_ne!(shown.get(), 0);
        root.update_in(cx, |r, window, cx| {
            let token = r.phone_participant_open(shown.get(), window, cx);
            assert_ne!(token, 0);
            let data: serde_json::Value = serde_json::from_str(
                &r.phone_participant_snapshot(token, cx).unwrap(),
            )
            .unwrap();
            if group {
                assert!(data["group_info"].is_object());
            } else {
                assert_eq!(data["direct"], true);
            }
            assert!(
                !r.chats.as_ref().unwrap().read(cx).info.read(cx).open
            );
            r.phone_participant_close(token, window, cx);
            assert_eq!(
                r.phone_participant_open(shown.get(), window, cx),
                0
            );
        });
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        let stale = shown.get();
        bridge.update(cx, |b, cx| {
            b.session.perform(Action::SelectChat("other".into()));
            cx.notify();
        });
        cx.run_until_parked();
        root.update_in(cx, |r, window, cx| {
            assert_eq!(r.phone_participant_open(stale, window, cx), 0)
        });
    }

    /// A forced close leaves no yes for the next plain alert.
    #[gpui::test]
    fn a_closed_participant_screen_ends_its_question(
        cx: &mut TestAppContext,
    ) {
        use crate::model::fixtures::{group, member, state};
        use im_app::action::Action;
        cx.update(gpui_component::init);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|_| {
            let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
            let mut chat = group("g", "Team", im_core::group::Rights::ALL);
            chat.members.push(member(2, "Amy"));
            chat.unproved = Some("Dave".into());
            b.session.state = state(vec![chat]);
            b.session.state.dispatch(Action::SelectChat("g".into()));
            b
        });
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(
                bridge.clone(),
                Arc::new(FakePlatform::new()),
                window,
                cx,
            )
        });
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.simulate_resize(gpui::size(gpui::px(390.), gpui::px(900.)));
        root.update_in(cx, |r, window, cx| {
            r.chats
                .as_ref()
                .unwrap()
                .update(cx, |s, cx| s.show_info(window, cx))
        });
        cx.run_until_parked();
        let at = cx.debug_bounds("member-0").unwrap().center();
        let asked = |cx: &gpui::App| {
            let state = &bridge.read(cx).session.state;
            assert!(!state.action_pending());
            state.removal_question(im_app::view::ViewId::MAIN).is_some()
        };
        root.update_in(cx, |r, window, cx| {
            for _ in 0..2 {
                let source = r.phone_message_menu(at, window, cx).unwrap();
                let token =
                    r.phone_participant_open(source.token, window, cx);
                assert!(r.phone_participant_action(token, 8, "", cx));
                assert!(asked(cx), "the first press asks each time");
                r.phone_participant_close(token, window, cx);
                assert!(!asked(cx));
            }
        });
    }

    #[gpui::test]
    fn participant_screen_info_return_restores_source_focus(
        cx: &mut TestAppContext,
    ) {
        use crate::model::fixtures::{group, member, state};
        use im_app::action::Action;
        use im_core::group::Rights;
        cx.update(gpui_component::init);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|_| {
            let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
            let mut chat = group("g", "Team", Rights::ALL);
            chat.members.push(member(2, "Amy"));
            b.session.state = state(vec![chat]);
            b.session.state.dispatch(Action::SelectChat("g".into()));
            b
        });
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(
                bridge.clone(),
                Arc::new(FakePlatform::new()),
                window,
                cx,
            )
        });
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.simulate_resize(gpui::size(gpui::px(390.), gpui::px(900.)));
        root.update_in(cx, |r, window, cx| {
            r.chats
                .as_ref()
                .unwrap()
                .update(cx, |s, cx| s.show_info(window, cx))
        });
        cx.run_until_parked();
        let at = cx.debug_bounds("member-0").unwrap().center();
        root.update_in(cx, |r, window, cx| {
            let source = r.phone_message_menu(at, window, cx).unwrap();
            let token = r.phone_participant_open(source.token, window, cx);
            assert_ne!(token, 0);
            assert!(r.phone_participant_snapshot(token, cx).is_some());
            assert!(r.phone_message_menu(at, window, cx).is_none());
            assert!(r.phone_participant_action(token, 2, "A", cx));
            r.phone_participant_close(token, window, cx);
            assert!(r.phone_participant_snapshot(token, cx).is_none());
            let shell = r.chats.as_ref().unwrap().read(cx);
            let info = shell.info.read(cx);
            assert!(info.open);
            assert!(info.group.focus.is_focused(window));
        });
        assert!(bridge.read_with(cx, |b, _| b
            .performed
            .iter()
            .any(|a| a == "AliasOf A")));
    }

    #[gpui::test]
    fn participant_screen_sender_return_keeps_draft_and_keyboard(
        cx: &mut TestAppContext,
    ) {
        use crate::model::fixtures::{group, member, message, state};
        use im_app::action::Action;
        use im_core::group::Rights;
        use std::{cell::Cell, rc::Rc};
        cx.update(gpui_component::init);
        let source = Rc::new(Cell::new(0));
        let shown = source.clone();
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::NativeComposer);
            cx.set_global(crate::mobile::NativeMemberPresenter(Rc::new(
                move |token| shown.set(token),
            )));
        });
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|_| {
            let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
            let mut chat = group("g", "Team", Rights::ALL);
            let peer = member(2, "Amy");
            let mut msg = message("1", "Hello", false);
            msg.sender = Some("Amy".into());
            msg.sender_id = Some(peer.id.clone());
            chat.messages.push(msg);
            chat.members.push(peer);
            b.session.state = state(vec![chat]);
            b.session.state.dispatch(Action::SelectChat("g".into()));
            b
        });
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(
                bridge.clone(),
                Arc::new(FakePlatform::new()),
                window,
                cx,
            )
        });
        cx.simulate_resize(gpui::size(gpui::px(390.), gpui::px(900.)));
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        root.update_in(cx, |r, window, cx| {
            let composer =
                r.chats.as_ref().unwrap().read(cx).composer.clone();
            composer.update(cx, |c, cx| {
                assert!(c.native_event(
                    NativeComposerEvent {
                        token: c.native.token,
                        revision: c.native.revision,
                        sequence: 1,
                        text: "keep draft",
                        command: 0,
                        height: 44.,
                        focused: true,
                    },
                    window,
                    cx,
                ));
                assert!(c.native_event(
                    NativeComposerEvent {
                        token: c.native.token,
                        revision: c.native.revision,
                        sequence: 2,
                        text: "keep draft",
                        command: 4,
                        height: 44.,
                        focused: true,
                    },
                    window,
                    cx,
                ));
                assert!(c.native.focused);
            });
        });
        cx.run_until_parked();
        let name = cx.debug_bounds("sender-1").unwrap().center();
        cx.simulate_click(name, Default::default());
        cx.run_until_parked();
        assert_ne!(source.get(), 0);
        let (token, before) = root.update_in(cx, |r, window, cx| {
            let token = r.phone_participant_open(source.get(), window, cx);
            assert_ne!(token, 0);
            assert!(r.phone_composer(window, cx, false).is_none());
            assert!(!r.phone_back(window, cx, true, 0.));
            let c = r.chats.as_ref().unwrap().read(cx).composer.clone();
            (token, c.read(cx).native.focus_request)
        });
        bridge.update(cx, |b, cx| {
            let mut snapshot = b.session.state.snapshot.clone();
            snapshot.chats[0].unread = 1;
            snapshot.chats[0].messages.push(message("2", "New", false));
            b.session
                .state
                .apply(im_app::worker::Event::Update(snapshot, true));
            cx.notify();
        });
        cx.run_until_parked();
        bridge.update(cx, |b, _| {
            // No hidden Feed must have consumed the read opportunity.
            let commands = b.session.state.dispatch(Action::MarkRead);
            assert!(matches!(commands.as_slice(),
                [im_app::worker::Command::MarkRead(id)] if id == "g"));
            let snapshot = b.session.state.snapshot.clone();
            b.session.state.apply(im_app::worker::Event::Read(snapshot));
        });
        root.update_in(cx, |r, window, cx| {
            let c = r.chats.as_ref().unwrap().read(cx).composer.clone();
            r.phone_participant_close(token, window, cx);
            assert_eq!(c.read(cx).native.focus_request, before + 1);
            assert_eq!(c.read(cx).model.text.as_str(), "keep draft");
        });
        bridge.update(cx, |b, _| {
            assert!(b.session.state.dispatch(Action::MarkRead).is_empty());
        });
        assert_eq!(
            bridge.read_with(cx, |b, _| b
                .session
                .state
                .draft("g")
                .to_owned()),
            "keep draft"
        );
    }

    #[gpui::test]
    fn native_member_menu_root_blocks_covered_info_and_keeps_transfer_confirm(
        cx: &mut TestAppContext,
    ) {
        use crate::model::fixtures::{group, member, state};
        use crate::model::members::MemberAction;
        use im_app::{action::Action, view::ViewId};
        use im_core::group::{Rights, Role};
        cx.update(gpui_component::init);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let dir = tempfile::tempdir().unwrap();
        let peer = member(2, "Amy");
        let id = peer.id.clone();
        let bridge = cx.new(|_| {
            let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
            let mut chat = group("g", "Team", Rights::ALL);
            chat.role = Some(Role::Owner);
            chat.members.push(peer);
            b.session.state = state(vec![chat]);
            b.session.state.dispatch(Action::SelectChat("g".into()));
            b
        });
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(
                bridge.clone(),
                Arc::new(FakePlatform::new()),
                window,
                cx,
            )
        });
        cx.simulate_resize(gpui::size(gpui::px(390.), gpui::px(900.)));
        cx.update(|window, cx| {
            root.update(cx, |r, cx| {
                r.chats
                    .as_ref()
                    .unwrap()
                    .update(cx, |s, cx| s.show_info(window, cx));
            })
        });
        cx.executor().advance_clock(std::time::Duration::from_millis(300));
        cx.run_until_parked();
        let at = cx.debug_bounds("member-0").unwrap().center();
        cx.update(|window, cx| {
            root.update(cx, |r, cx| {
                let menu = r.phone_message_menu(at, window, cx).unwrap();
                assert_eq!(menu.kind, 3);
                let info = r.chats.as_ref().unwrap().read(cx).info.clone();
                info.update(cx, |i, cx| {
                    i.choose_member(
                        id.clone(),
                        MemberAction::SetAlias,
                        window,
                        cx,
                    )
                });
                assert!(!r.phone_message_menu_action(
                    menu.token,
                    Some(4),
                    window,
                    cx
                ));
                assert!(r.phone_message_menu_action(
                    menu.token,
                    Some(0),
                    window,
                    cx
                ));
                info.update(cx, |i, cx| i.close_dialog(cx));
            })
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            root.update(cx, |r, cx| {
                let menu = r.phone_message_menu(at, window, cx).unwrap();
                assert!(r.phone_message_menu_action(
                    menu.token,
                    Some(4),
                    window,
                    cx
                ));
                assert!(!bridge
                    .read(cx)
                    .performed
                    .iter()
                    .any(|a| a.starts_with("SetRole")));
                let info = r.chats.as_ref().unwrap().read(cx).info.clone();
                assert!(info.read(cx).has_dialog());
                assert_eq!(
                    bridge
                        .read(cx)
                        .session
                        .state
                        .active_chat_of(ViewId::MAIN)
                        .unwrap()
                        .members[0]
                        .role,
                    Role::Member
                );
            })
        });
    }

    #[gpui::test]
    fn native_input_covered_chat_accepts_cleanup_but_not_send(
        cx: &mut TestAppContext,
    ) {
        use crate::model::fixtures::{chat, state};
        use im_app::action::Action;
        cx.update(gpui_component::init);
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::NativeComposer);
        });
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|_| {
            let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
            b.session.state = state(vec![chat("a", "Alpha")]);
            b.session.state.dispatch(Action::SelectChat("a".into()));
            b
        });
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(
                bridge.clone(),
                Arc::new(FakePlatform::new()),
                window,
                cx,
            )
        });
        cx.simulate_resize(gpui::size(gpui::px(390.), gpui::px(700.)));
        cx.update(|window, cx| {
            root.update(cx, |r, cx| {
                let shell = r.chats.as_ref().unwrap().clone();
                let composer = shell.read(cx).composer.clone();
                let (token, rev) = composer.read_with(cx, |c, _| {
                    (c.native.token, c.native.revision)
                });
                assert!(r.phone_composer_event(
                    NativeComposerEvent {
                        token,
                        revision: rev,
                        sequence: 0,
                        text: "",
                        command: 4,
                        height: 44.,
                        focused: true,
                    },
                    window,
                    cx,
                ));
                shell.update(cx, |s, cx| s.show_info(window, cx));
                assert!(r.phone_composer(window, cx, false).is_none());
                assert!(r.phone_composer_event(
                    NativeComposerEvent {
                        token,
                        revision: rev,
                        sequence: 0,
                        text: "",
                        command: 4,
                        height: 44.,
                        focused: false,
                    },
                    window,
                    cx,
                ));
                assert!(!composer.read(cx).native.focused);
                assert!(!r.phone_composer_event(
                    NativeComposerEvent {
                        token,
                        revision: rev,
                        sequence: 1,
                        text: "bad",
                        command: 1,
                        height: 44.,
                        focused: false,
                    },
                    window,
                    cx,
                ));
                assert!(r.phone_composer_event(
                    NativeComposerEvent {
                        token,
                        revision: rev,
                        sequence: 2,
                        text: "final composition",
                        command: 2,
                        height: 44.,
                        focused: false,
                    },
                    window,
                    cx,
                ));
                assert_eq!(
                    bridge.read(cx).session.state.draft("a"),
                    "final composition"
                );
                bridge.update(cx, |b, _| {
                    b.session.state.phase =
                        im_app::state::Phase::Locked { first: false }
                });
                r.sync(cx);
                assert!(
                    r.chats.is_none(),
                    "lock discards the native document generation"
                );
                assert!(!r.phone_composer_event(
                    NativeComposerEvent {
                        token,
                        revision: rev,
                        sequence: 3,
                        text: "late edit",
                        command: 2,
                        height: 44.,
                        focused: false,
                    },
                    window,
                    cx,
                ));
            });
        });
    }

    /// A profile for the first screen: an empty directory is none.
    fn profile_files(path: &std::path::Path) {
        std::fs::create_dir(path).unwrap();
        std::fs::write(path.join("key.bin"), b"").unwrap();
    }

    #[gpui::test]
    fn biometric_opt_in_is_saved_only_after_keychain_succeeds(
        cx: &mut TestAppContext,
    ) {
        use super::{GuiSettings, Step};
        use crate::platform::{KeychainError, Platform};

        cx.update(gpui_component::init);
        for keychain_works in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("p");
            profile_files(&path);
            let bridge = Bridge::new(path.clone(), false).unwrap();
            let bridge = cx.new(|_| bridge);
            let platform = Arc::new(FakePlatform::new());
            if !keychain_works {
                platform.fail_next_save(KeychainError::Failed);
            }
            let keychain = platform.clone();
            let window = cx.add_window(|window, cx| {
                Root::new(bridge, platform, window, cx)
            });
            window
                .update(cx, |root, _, cx| {
                    root.flow.request_biometrics(true);
                    assert!(matches!(
                        root.flow
                            .submit("test password".to_owned().into()),
                        Step::Perform(_)
                    ));
                    assert!(matches!(root.flow.opened(), Step::None));
                    root.accept(true, cx);
                })
                .unwrap();
            cx.run_until_parked();
            assert_eq!(
                keychain.read_password(&path).is_ok(),
                keychain_works
            );
            assert_eq!(GuiSettings::load(&path).touch_id, keychain_works);
        }
    }

    #[gpui::test]
    fn a_new_profile_shows_the_welcome_screen(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p");
        cx.update(gpui_component::init);
        let bridge = Bridge::new(path, false).unwrap();
        let bridge = cx.new(|_| bridge);
        let platform = Arc::new(FakePlatform::new());
        let window = cx.add_window(|window, cx| {
            Root::new(bridge, platform, window, cx)
        });
        window
            .update(cx, |root, _, cx| {
                assert_eq!(root.flow.screen, Screen::Welcome);
                root.begin(cx);
                assert_eq!(root.flow.screen, Screen::ServerCode);
            })
            .unwrap();
        cx.run_until_parked();
    }

    #[gpui::test]
    fn opening_a_profile_shows_the_progress_of_tor(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(gpui_component::init);
        let bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let bridge = cx.new(|_| bridge);
        let platform = Arc::new(FakePlatform::new());
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(bridge.clone(), platform, window, cx)
        });
        root.update(cx, |root, cx| root.begin(cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("tor-settings").is_none(), "no button");
        assert!(cx.debug_bounds("tor-section").is_none());
        root.update(cx, |root, cx| {
            root.flow.screen = Screen::Working;
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("tor-progress").is_none(), "Tor is off");
        bridge.update(cx, |b, _| {
            b.session.state.tor = im_app::state::TorStatus::Connecting(45)
        });
        root.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert!(cx.debug_bounds("tor-progress").is_some());
    }

    #[gpui::test]
    fn a_cancelled_touch_id_read_shows_the_password_field(
        cx: &mut TestAppContext,
    ) {
        use crate::model::settings::GuiSettings;
        use crate::platform::KeychainError;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p");
        std::fs::create_dir(&path).unwrap();
        let settings = GuiSettings {
            touch_id: true,
            show_text: false,
            ..GuiSettings::default()
        };
        settings.save(&path).unwrap();
        cx.update(gpui_component::init);
        let bridge = Bridge::new(path, false).unwrap();
        let bridge = cx.new(|_| bridge);
        let platform = Arc::new(FakePlatform::new());
        platform.queue_read(Err(KeychainError::Cancelled));
        let window = cx.add_window(|window, cx| {
            Root::new(bridge, platform, window, cx)
        });
        cx.run_until_parked();
        window
            .update(cx, |root, _, _| {
                assert_eq!(root.flow.screen, Screen::Password);
            })
            .unwrap();
    }

    #[gpui::test]
    fn the_password_screen_offers_touch_id_on_the_mac(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p");
        profile_files(&path);
        cx.update(gpui_component::init);
        let bridge = Bridge::new(path, false).unwrap();
        let bridge = cx.new(|_| bridge);
        let platform = Arc::new(FakePlatform::new());
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(bridge, platform, window, cx)
        });
        cx.run_until_parked();
        root.update(cx, |root, _| {
            assert_eq!(root.flow.screen, Screen::Password)
        });
        let at = cx.debug_bounds("enable-biometrics").expect("switch");
        cx.simulate_click(at.center(), Default::default());
        cx.run_until_parked();
        root.update(cx, |root, _| {
            assert!(root.flow.biometrics_requested())
        });
    }

    fn field_focused(
        window: gpui::WindowHandle<Root>,
        cx: &mut TestAppContext,
    ) -> bool {
        use gpui::Focusable;
        window
            .update(cx, |root, window, cx| {
                let field = root.fields.main.clone();
                field.focus_handle(cx).is_focused(window)
            })
            .unwrap()
    }

    #[gpui::test]
    fn the_password_field_has_the_focus(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p");
        profile_files(&path);
        cx.update(gpui_component::init);
        let bridge = Bridge::new(path, false).unwrap();
        let bridge = cx.new(|_| bridge);
        let platform = Arc::new(FakePlatform::new());
        let window = cx.add_window(|window, cx| {
            Root::new(bridge, platform, window, cx)
        });
        cx.run_until_parked();
        let screen =
            window.update(cx, |root, _, _| root.flow.screen).unwrap();
        assert_eq!(screen, Screen::Password);
        assert!(field_focused(window, cx));
    }

    #[gpui::test]
    fn enter_in_the_password_field_unlocks(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p");
        profile_files(&path);
        cx.update(gpui_component::init);
        let bridge = Bridge::new(path, false).unwrap();
        let bridge = cx.new(|_| bridge);
        let platform = Arc::new(FakePlatform::new());
        let window = cx.add_window(|window, cx| {
            Root::new(bridge, platform, window, cx)
        });
        cx.run_until_parked();
        assert!(field_focused(window, cx));
        let mut cx = gpui::VisualTestContext::from_window(*window, cx);
        cx.simulate_input("secret password");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let screen =
            window.update(&mut cx, |root, _, _| root.flow.screen).unwrap();
        assert_eq!(screen, Screen::Working);
    }

    #[gpui::test]
    fn enter_unlocks_after_a_cancelled_touch_id(cx: &mut TestAppContext) {
        use crate::model::settings::GuiSettings;
        use crate::platform::KeychainError;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p");
        std::fs::create_dir(&path).unwrap();
        let settings = GuiSettings {
            touch_id: true,
            show_text: false,
            ..GuiSettings::default()
        };
        settings.save(&path).unwrap();
        cx.update(gpui_component::init);
        let bridge = Bridge::new(path, false).unwrap();
        let bridge = cx.new(|_| bridge);
        let platform = Arc::new(FakePlatform::new());
        platform.queue_read(Err(KeychainError::Cancelled));
        let window = cx.add_window(|window, cx| {
            Root::new(bridge, platform, window, cx)
        });
        cx.run_until_parked();
        let mut cx = gpui::VisualTestContext::from_window(*window, cx);
        cx.simulate_input("secret password");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let screen =
            window.update(&mut cx, |root, _, _| root.flow.screen).unwrap();
        assert_eq!(screen, Screen::Working);
    }

    #[gpui::test]
    fn enter_unlocks_again_after_a_wrong_password(
        cx: &mut TestAppContext,
    ) {
        use im_app::worker::{Event, UnlockFailure};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p");
        std::fs::create_dir(&path).unwrap();
        cx.update(gpui_component::init);
        let bridge = Bridge::new(path, false).unwrap();
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let platform = Arc::new(FakePlatform::new());
        let window = cx.add_window(|window, cx| {
            Root::new(shared, platform, window, cx)
        });
        cx.run_until_parked();
        let mut cx = gpui::VisualTestContext::from_window(*window, cx);
        cx.simulate_input("wrong");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        bridge.update(&mut cx, |bridge, cx| {
            let state = &mut bridge.session.state;
            state.apply(Event::UnlockFailed(UnlockFailure::Password));
            cx.notify();
        });
        cx.run_until_parked();
        let screen =
            window.update(&mut cx, |root, _, _| root.flow.screen).unwrap();
        assert_eq!(screen, Screen::Password);
        cx.simulate_input("secret password");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let screen =
            window.update(&mut cx, |root, _, _| root.flow.screen).unwrap();
        assert_eq!(screen, Screen::Working);
    }

    #[gpui::test]
    fn the_server_code_field_has_the_focus(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(gpui_component::init);
        let bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let bridge = cx.new(|_| bridge);
        let platform = Arc::new(FakePlatform::new());
        let window = cx.add_window(|window, cx| {
            Root::new(bridge, platform, window, cx)
        });
        window.update(cx, |root, _, cx| root.begin(cx)).unwrap();
        cx.run_until_parked();
        assert!(field_focused(window, cx));
    }

    #[gpui::test]
    fn the_first_screen_offers_a_link_to_the_other_device(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(gpui_component::init);
        let bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let bridge = cx.new(|_| bridge);
        let platform = Arc::new(FakePlatform::new());
        let window = cx.add_window(|window, cx| {
            Root::new(bridge, platform, window, cx)
        });
        window
            .update(cx, |root, _, cx| {
                assert_eq!(root.flow.screen, Screen::Welcome);
                root.begin_link(cx);
                assert_eq!(root.flow.screen, Screen::LinkCode);
            })
            .unwrap();
        cx.run_until_parked();
        assert!(field_focused(window, cx));
    }
    #[gpui::test]
    fn native_invitation_opens_without_an_active_chat_and_consumes_source(
        cx: &mut TestAppContext,
    ) {
        use crate::model::fixtures::{gateway, state};
        use std::{cell::Cell, rc::Rc};
        cx.update(gpui_component::init);
        let shown = Rc::new(Cell::new(0));
        let source = shown.clone();
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::NativeMemberPresenter(Rc::new(
                move |token| source.set(token),
            )));
        });
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|_| {
            let mut bridge =
                Bridge::new(dir.path().join("p"), false).unwrap();
            bridge.session.state = state(vec![]);
            bridge.session.state.snapshot.gateways =
                vec![gateway(1, "One"), gateway(2, "Two")];
            bridge
        });
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(
                bridge.clone(),
                Arc::new(FakePlatform::new()),
                window,
                cx,
            )
        });
        cx.run_until_parked();
        root.update_in(cx, |root, window, cx| {
            let form =
                root.chats.as_ref().unwrap().read(cx).new_chat.clone();
            form.update(cx, |form, cx| form.invite(window, cx));
            assert_ne!(shown.get(), 0);
            let token =
                root.phone_participant_open(shown.get(), window, cx);
            assert_ne!(token, 0);
            let data: serde_json::Value = serde_json::from_str(
                &root.phone_participant_snapshot(token, cx).unwrap(),
            )
            .unwrap();
            assert_eq!(
                data["personal_invitation"]["servers"]
                    .as_array()
                    .unwrap()
                    .len(),
                2
            );
            assert!(data["personal_invitation"]["invitation"].is_null());
            root.phone_participant_close(token, window, cx);
            assert_eq!(
                root.phone_participant_open(shown.get(), window, cx),
                0
            );
        });
    }

    #[gpui::test]
    fn native_invitation_failed_handoff_clears_its_source(
        cx: &mut TestAppContext,
    ) {
        use crate::model::fixtures::{gateway, state};
        use std::{cell::Cell, rc::Rc};
        cx.update(gpui_component::init);
        let shown = Rc::new(Cell::new(0));
        let source = shown.clone();
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::NativeMemberPresenter(Rc::new(
                move |token| source.set(token),
            )));
        });
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|_| {
            let mut bridge =
                Bridge::new(dir.path().join("p"), false).unwrap();
            bridge.session.state = state(vec![]);
            bridge.session.state.snapshot.gateways =
                vec![gateway(1, "One"), gateway(2, "Two")];
            bridge
        });
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root::new(
                bridge.clone(),
                Arc::new(FakePlatform::new()),
                window,
                cx,
            )
        });
        cx.run_until_parked();
        root.update_in(cx, |root, window, cx| {
            let form =
                root.chats.as_ref().unwrap().read(cx).new_chat.clone();
            form.update(cx, |form, cx| form.invite(window, cx));
            assert_ne!(shown.get(), 0);
            root.phase = super::Seen::Locked;
            assert_eq!(
                root.phone_participant_open(shown.get(), window, cx),
                0
            );
            assert!(form.read(cx).native_invitation.is_none());
            root.phase = super::Seen::Open;
            assert_eq!(
                root.phone_participant_open(shown.get(), window, cx),
                0
            );
        });
    }
}
