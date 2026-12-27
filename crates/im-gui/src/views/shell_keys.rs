//! The keys of a chat window. Global keys are GPUI bindings; the other
//! keys go through `model::keys::resolve` with the focus zone and the
//! open layers, before the focused field sees them.
use super::shell::Shell;
use super::sidebar::Cursor;
use crate::model::chats::ordered_chats;
use crate::model::keys::{
    key_of, next_zone, previous_zone, resolve, Focus, Key, Layer, Mods,
    Move, Shown, Zone,
};
use crate::model::layout::Info;
use gpui::{
    actions, point, px, Anchor, App, Context, Div, Focusable,
    InteractiveElement, KeyBinding, Keystroke, Pixels, Point,
    Subscription, Window,
};
use gpui_component::input::MoveLeft;
use im_app::action::Action;
use im_app::state::Panel;

actions!(
    im_gui,
    [
        FocusSearch,
        FindInChat,
        NextChat,
        PreviousChat,
        ShowInfo,
        ShowSettings,
        ShowDevices,
        ShowAbout,
        ShowEmoji,
        CloseWindow,
        Chat1,
        Chat2,
        Chat3,
        Chat4,
        Chat5,
        Chat6,
        Chat7,
        Chat8,
        Chat9
    ]
);

/// The global keys of the chat windows. `cmd` is the primary modifier.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-k", FocusSearch, None),
        KeyBinding::new("cmd-f", FindInChat, None),
        KeyBinding::new("ctrl-tab", NextChat, None),
        KeyBinding::new("ctrl-shift-tab", PreviousChat, None),
        KeyBinding::new("cmd-i", ShowInfo, None),
        KeyBinding::new("cmd-,", ShowSettings, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-1", Chat1, None),
        KeyBinding::new("cmd-2", Chat2, None),
        KeyBinding::new("cmd-3", Chat3, None),
        KeyBinding::new("cmd-4", Chat4, None),
        KeyBinding::new("cmd-5", Chat5, None),
        KeyBinding::new("cmd-6", Chat6, None),
        KeyBinding::new("cmd-7", Chat7, None),
        KeyBinding::new("cmd-8", Chat8, None),
        KeyBinding::new("cmd-9", Chat9, None),
        // the macOS keys of the emoji and symbols palette.
        KeyBinding::new("fn-e", ShowEmoji, None),
        KeyBinding::new("ctrl-cmd-space", ShowEmoji, None),
    ]);
}

// Keys that a text field in the list keeps for itself: the others edit
// the search text.
fn list_field_key(key: Key) -> bool {
    matches!(
        key,
        Key::Up
            | Key::Down
            | Key::Enter
            | Key::Esc
            | Key::Tab
            | Key::ShiftTab
    )
}

impl Shell {
    // The zone of the focus, and true when a text field has it.
    fn zone(&self, window: &Window, cx: &App) -> (Zone, bool) {
        if crate::mobile::native_composer(cx)
            && self.composer.read(cx).native.focused
        {
            return (Zone::Composer, true);
        }
        let sidebar = self.sidebar.read(cx);
        if sidebar.focus.is_focused(window)
            || sidebar.status_focus.is_focused(window)
        {
            (Zone::List, false)
        } else if sidebar
            .search
            .focus_handle(cx)
            .contains_focused(window, cx)
        {
            (Zone::List, true)
        } else if self.header_focus.is_focused(window)
            || self.status_focus.is_focused(window)
        {
            (Zone::Header, false)
        } else if self.feed.read(cx).focus.is_focused(window) {
            (Zone::Feed, false)
        } else if self.info.read(cx).focus.contains_focused(window, cx) {
            (Zone::Info, true)
        } else {
            (Zone::Composer, true)
        }
    }

    /// The sheet only informs, and its one button is Close.
    fn only_informs(&self, cx: &App) -> bool {
        let state = &self.bridge().read(cx).session.state;
        let panel = &state.view_in(self.view).panel;
        matches!(panel, Panel::Status | Panel::ReturnGuide)
    }

    /// While a sheet is open, the composer behind it must get no key, no
    /// paste, and no text of an input method: an Enter would send the
    /// draft. So the focus leaves it, and comes back after the sheet. A
    /// sheet with a field of its own takes the focus by itself. True
    /// when the composer has the focus behind a sheet.
    pub(super) fn guard_composer(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let sheet = self.sheet_open(window, cx);
        let input = self.composer.update(cx, |composer, _| {
            composer.behind_sheet = sheet;
            composer.input.clone()
        });
        let typing = input.focus_handle(cx).is_focused(window);
        let phone = crate::mobile::is_phone(cx);
        // the phone removes the composer from the screen
        let leave = sheet && typing && !phone;
        let back = !sheet && self.sheet_focus.is_focused(window);
        if leave || back {
            cx.defer_in(window, |this, window, cx| {
                let sheet = this.sheet_open(window, cx);
                let input = this.composer.read(cx).input.clone();
                if sheet && input.focus_handle(cx).is_focused(window) {
                    this.sheet_focus.focus(window, cx);
                } else if !sheet && this.sheet_focus.is_focused(window) {
                    this.focus_default(window, cx);
                }
            });
        }
        sheet && typing
    }

    pub(super) fn layers(&self, window: &Window, cx: &App) -> Vec<Layer> {
        let mut layers = Vec::new();
        if self.layout(window, cx).info == Info::Over {
            layers.push(Layer::InfoOver);
        }
        if self.search.read(cx).open
            || (crate::mobile::is_phone(cx)
                && self.layout(window, cx).list
                && self.sidebar.read(cx).search_open)
        {
            layers.push(Layer::Search);
        }
        let state = &self.bridge().read(cx).session.state;
        let panel = !matches!(state.view_in(self.view).panel, Panel::None);
        let feed = self.feed.read(cx);
        let info = self.info.read(cx).has_dialog();
        let code = state.view_in(self.view).code_confirm.is_some();
        let delete_here = state.delete_here.is_some();
        if feed.has_dialog()
            || code
            || delete_here
            || self.new_chat.read(cx).is_open()
            || self.devices.read(cx).is_open()
            || self.about.read(cx).is_open()
            || self.chat_appearance.is_some()
            || panel
            || info
            || self.action_forms.as_ref().is_some_and(|(view, i, n)| {
                i.read(cx).has_dialog()
                    || n.read(cx).is_open()
                    || !matches!(state.view_in(*view).panel, Panel::None)
            })
        {
            layers.push(Layer::Dialog);
        }
        if self.menu.is_some()
            || self.phone_chat_actions_chat.is_some()
            || self.sidebar.read(cx).swipe_open()
            || feed.has_menu()
        {
            layers.push(Layer::Menu);
        }
        layers
    }

    /// Sees each key of this window before the key bindings do, so that
    /// Esc and Left work in a text field too. A handled key stops.
    pub(super) fn intercept_keys(
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        let shell = cx.weak_entity();
        let own = window.window_handle().window_id();
        cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle().window_id() != own {
                return;
            }
            let _ = shell.update(cx, |shell, cx| {
                shell.on_key(&event.keystroke, window, cx)
            });
        })
    }

    fn on_key(
        &mut self,
        stroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = Mods {
            shift: stroke.modifiers.shift,
            control: stroke.modifiers.control,
            alt: stroke.modifiers.alt,
            command: stroke.modifiers.platform,
        };
        // the unlock screen has its own fields and keys.
        if self.covered(cx) {
            return;
        }
        if crate::mobile::is_phone(cx) {
            if stroke.key == "escape" && mods == Mods::default() {
                if self.phone_back(window, cx, true, 0.) {
                    cx.stop_propagation();
                }
                return;
            }
            if stroke.key == "enter"
                && mods == (Mods { command: true, ..Mods::default() })
                && self.layout(window, cx).chat
                && self.layers(window, cx).is_empty()
                && self
                    .composer
                    .read(cx)
                    .input
                    .focus_handle(cx)
                    .is_focused(window)
            {
                cx.stop_propagation();
                self.composer
                    .update(cx, |composer, cx| composer.enter(window, cx));
                return;
            }
        }
        let key = key_of(&stroke.key, mods);
        // Enter presses the one button of a sheet that only informs
        if key == Some(Key::Enter) && self.only_informs(cx) {
            cx.stop_propagation();
            let view = self.view;
            super::perform_in(self.bridge(), view, Action::ClosePanel, cx);
            return;
        }
        // a sheet came after the last frame: its focus comes with the
        // next one. The keys with Cmd belong to the window.
        if self.guard_composer(window, cx)
            && key != Some(Key::Esc)
            && !mods.command
        {
            cx.stop_propagation();
            return;
        }
        let Some(key) = key else {
            return;
        };
        if crate::mobile::is_phone(cx)
            && matches!(
                key,
                Key::Left
                    | Key::Right
                    | Key::Up
                    | Key::Down
                    | Key::Home
                    | Key::End
            )
            && window.focused(cx).is_some_and(|focus| {
                window.is_action_available_in(&MoveLeft, &focus)
            })
        {
            return;
        }
        let (zone, field) = self.zone(window, cx);
        if crate::mobile::is_phone(cx)
            && self.layers(window, cx).is_empty()
        {
            let list_status =
                self.sidebar.read(cx).status_focus.is_focused(window);
            let chat_status = self.status_focus.is_focused(window);
            if matches!(key, Key::Enter | Key::Space)
                && (list_status || chat_status)
            {
                cx.stop_propagation();
                self.show_status(cx);
                return;
            }
            if key == Key::Tab && !field && !list_status && !chat_status {
                if zone == Zone::List {
                    cx.stop_propagation();
                    let focus = self.sidebar.read(cx).status_focus.clone();
                    focus.focus(window, cx);
                    return;
                }
                let state = &self.bridge().read(cx).session.state;
                if zone == Zone::Header
                    && state.active_chat_of(self.view).is_some_and(
                        |chat| {
                            crate::model::header::phone_connection(
                                state,
                                Some(chat),
                            )
                            .is_some()
                        },
                    )
                {
                    cx.stop_propagation();
                    self.status_focus.focus(window, cx);
                    return;
                }
            }
            if key == Key::ShiftTab && (list_status || chat_status) {
                cx.stop_propagation();
                if list_status {
                    let focus = self.sidebar.read(cx).focus.clone();
                    focus.focus(window, cx);
                } else {
                    self.header_focus.focus(window, cx);
                }
                return;
            }
        }
        // inside the info panel Tab goes from field to button; the last
        // one leaves for the next zone through the window order.
        if zone == Zone::Info && matches!(key, Key::Tab | Key::ShiftTab) {
            cx.stop_propagation();
            if key == Key::Tab {
                window.focus_next(cx);
            } else {
                window.focus_prev(cx);
            }
            return;
        }
        // Esc in the chat search leaves the search: the filter goes and
        // the rows take the focus.
        if field && zone == Zone::List && key == Key::Esc {
            cx.stop_propagation();
            self.sidebar
                .update(cx, |list, cx| list.hide_search(window, cx));
            return;
        }
        if field && zone == Zone::List && !list_field_key(key) {
            return;
        }
        if field && zone == Zone::Composer && matches!(key, Key::Letter(_))
        {
            return;
        }
        let layers = self.layers(window, cx);
        let composer_empty = self.composer.read(cx).model.text.is_empty();
        let shown = self.layout(window, cx);
        let focus = Focus {
            zone,
            layers: &layers,
            composer_empty,
            narrow: shown.back || !shown.list,
        };
        let step = resolve(key, &focus);
        if step == Move::None {
            return;
        }
        cx.stop_propagation();
        self.run_move(step, zone, window, cx);
    }

    fn run_move(
        &mut self,
        step: Move,
        zone: Zone,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = self.layout(window, cx);
        match step {
            Move::Close(layer) => self.close_layer(layer, window, cx),
            Move::ToList => self.open_list(window, cx),
            Move::FocusList => {
                if shown.list {
                    self.focus_list(window, cx)
                }
            }
            Move::Open => {
                self.sidebar.update(cx, |list, cx| list.open_cursor(cx))
            }
            Move::SelectUp => self.list_cursor(Cursor::Up, window, cx),
            Move::SelectDown => self.list_cursor(Cursor::Down, window, cx),
            Move::SelectFirst => {
                self.list_cursor(Cursor::First, window, cx)
            }
            Move::SelectLast => self.list_cursor(Cursor::Last, window, cx),
            Move::NextZone | Move::PreviousZone => {
                let zones = Shown {
                    list: shown.list,
                    info: shown.chat && shown.info != Info::Closed,
                };
                let next = if step == Move::NextZone {
                    next_zone(zone, zones)
                } else {
                    previous_zone(zone, zones)
                };
                self.focus_zone(next, shown.chat, window, cx);
            }
            Move::MessageUp => {
                self.feed.update(cx, |f, cx| f.step(true, cx))
            }
            Move::MessageDown => {
                self.feed.update(cx, |f, cx| f.step(false, cx))
            }
            Move::MessageMenu => self
                .feed
                .update(cx, |feed, cx| feed.open_cursor_menu(window, cx)),
            Move::ChatMenu => {
                if zone == Zone::List {
                    let chat = self.sidebar.read(cx).cursor_chat();
                    if let Some(chat) = chat {
                        let at = point(px(40.), px(120.));
                        self.open_chat_menu(
                            chat,
                            at,
                            Anchor::TopLeft,
                            window,
                            cx,
                        );
                    }
                } else {
                    self.more(window, cx);
                }
            }
            Move::StartFilter(letter) => {
                self.sidebar.update(cx, |list, cx| {
                    list.start_filter(letter, window, cx)
                })
            }
            Move::ToComposer => self.focus_composer_keyboard(window, cx),
            Move::None => {}
        }
        cx.notify();
    }

    fn list_cursor(
        &mut self,
        to: Cursor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sidebar.update(cx, |list, cx| list.move_cursor(to, cx));
        let (zone, field) = self.zone(window, cx);
        if zone == Zone::List && !field {
            return;
        }
        self.focus_list(window, cx);
    }

    fn focus_zone(
        &mut self,
        zone: Zone,
        chat: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::mobile::native_composer(cx) && zone != Zone::Composer {
            self.dismiss_keyboard(window, cx);
        }
        match (zone, chat) {
            (Zone::List, _) | (_, false) => self.focus_list(window, cx),
            (Zone::Header, true) => self.header_focus.focus(window, cx),
            (Zone::Feed, true) => {
                let focus = self.feed.read(cx).focus.clone();
                focus.focus(window, cx)
            }
            (Zone::Composer, true) => {
                self.focus_composer_keyboard(window, cx)
            }
            (Zone::Info, true) => {
                let info = self.info.read(cx);
                let focus = if info.is_group(cx) {
                    info.group.focus.clone()
                } else {
                    info.focus.clone()
                };
                focus.focus(window, cx)
            }
        }
    }

    pub(super) fn phone_pull_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        y: f32,
        upward: bool,
        finish: bool,
    ) -> bool {
        if !crate::mobile::is_phone(cx)
            || self.covered(cx)
            || self.phone_open_timer.is_some()
            || self.phone_back_offset > px(0.)
        {
            return false;
        }
        if !self.layout(window, cx).list
            || !self.sidebar.read(cx).search_open
        {
            return false;
        }
        let layers = self.layers(window, cx);
        if upward {
            let top = crate::mobile::content_bounds(window, cx).origin.y;
            let height = super::theme::text_tokens(cx).header_height
                + super::theme::phone_control_height(cx);
            if layers != [Layer::Search]
                || !(top..top + height).contains(&px(y))
            {
                return false;
            }
            if finish {
                self.close_layer(Layer::Search, window, cx);
            }
        } else {
            if (!layers.is_empty() && layers != [Layer::Search])
                || !self.sidebar.read(cx).can_pull_search(px(y))
            {
                return false;
            }
            if finish {
                self.close_layer(Layer::Search, window, cx);
            }
        }
        true
    }

    pub(super) fn native_info_member_allowed(
        &self,
        window: &Window,
        cx: &App,
    ) -> bool {
        crate::mobile::is_phone(cx)
            && !self.covered(cx)
            && self.layout(window, cx).info == Info::Over
            && self.info.read(cx).open
            && !self.info.read(cx).has_dialog()
            && self.layers(window, cx).iter().all(|l| {
                *l == Layer::InfoOver
                    || (*l == Layer::Search
                        && !self.search.read(cx).results)
            })
            && self.phone_back_offset == px(0.)
            && self.phone_open_timer.is_none()
            && self.phone_info_open.is_none()
            && self.phone_info_close.is_none()
            && self.phone_chat_close.is_none()
    }

    pub(super) fn native_info_allowed(
        &self,
        window: &Window,
        cx: &App,
    ) -> bool {
        // The chat-list Info action may still be entering its chat.
        crate::mobile::is_phone(cx)
            && !self.covered(cx)
            && self.layout(window, cx).chat
            && !self.info.read(cx).open
            && self.layers(window, cx).iter().all(|layer| {
                *layer == Layer::Search
                    && self.search.read(cx).open
                    && !self.search.read(cx).results
            })
            && self.phone_back_offset == px(0.)
            && self.phone_info_close.is_none()
            && self.phone_chat_close.is_none()
    }

    pub(super) fn native_message_allowed(
        &self,
        window: &Window,
        cx: &App,
    ) -> bool {
        crate::mobile::is_phone(cx)
            && !self.covered(cx)
            && self.layout(window, cx).chat
            && self.layers(window, cx).iter().all(|layer| {
                *layer == Layer::Search
                    && self.search.read(cx).open
                    && !self.search.read(cx).results
            })
            && self.phone_back_offset == px(0.)
            && self.phone_open_timer.is_none()
            && self.phone_info_open.is_none()
            && self.phone_info_close.is_none()
            && self.phone_chat_close.is_none()
    }

    pub(super) fn phone_back_touch_allowed(
        &self,
        at: Point<Pixels>,
        window: &Window,
        cx: &App,
    ) -> bool {
        !self.layout(window, cx).chat
            || !self.layers(window, cx).is_empty()
            || !self.composer.read(cx).contains_phone_input(at)
    }

    pub(super) fn phone_back(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        commit: bool,
        offset: f32,
    ) -> bool {
        if self.phone_info_close.is_some()
            || self.phone_chat_close.is_some()
        {
            return true;
        }
        if self.phone_back_offset != px(0.) && !commit && offset <= 0. {
            self.phone_back_offset = px(0.);
            cx.notify();
        }
        if !crate::mobile::is_phone(cx) || self.covered(cx) {
            return false;
        }
        let layer =
            self.layers(window, cx).last().copied().or_else(|| {
                (self.layout(window, cx).list
                    && self.sidebar.read(cx).search_revealed())
                .then_some(Layer::Search)
            });
        if layer.is_none() && !self.layout(window, cx).back {
            return false;
        }
        if !commit && offset > 0. {
            let preview = matches!(layer, None | Some(Layer::InfoOver));
            if preview {
                self.phone_open_timer = None;
                self.phone_info_open = None;
                self.phone_back_offset = px(offset);
                cx.notify();
            }
            return preview;
        }
        if commit {
            if layer.is_none() && self.phone_back_offset == px(0.) {
                self.close_chat(window, cx);
                return true;
            }
            if layer != Some(Layer::InfoOver) {
                self.phone_back_offset = px(0.);
            }
            window.dismiss_virtual_keyboard();
            if let Some(layer) = layer {
                self.close_layer(layer, window, cx);
            } else {
                self.open_list(window, cx);
            }
        }
        true
    }

    fn close_layer(
        &mut self,
        layer: Layer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match layer {
            Layer::Menu => {
                if self.menu.is_some() {
                    self.close_chat_menu(cx);
                    self.focus_default(window, cx);
                } else if self.phone_chat_actions_chat.is_some() {
                    self.dismiss_phone_chat_actions(window, cx);
                } else if self.sidebar.read(cx).swipe_open() {
                    self.sidebar.update(cx, |s, cx| s.close_swipe(cx));
                    self.focus_default(window, cx);
                } else {
                    self.feed.update(cx, |feed, cx| feed.close_menu(cx));
                    let focus = self.feed.read(cx).focus.clone();
                    focus.focus(window, cx);
                }
            }
            Layer::Dialog => {
                if matches!(
                    self.bridge()
                        .read(cx)
                        .session
                        .state
                        .view_in(self.view)
                        .panel,
                    Panel::Verify { .. }
                ) {
                    super::perform_in(
                        self.bridge(),
                        self.view,
                        Action::ClosePanel,
                        cx,
                    );
                    return;
                }
                if self.chat_appearance.is_some()
                    && !self.info.read(cx).has_dialog()
                {
                    self.dismiss_chat_settings(window, cx);
                    return;
                }
                let state = &self.bridge().read(cx).session.state;
                if state.delete_here.is_some() {
                    let view = self.view;
                    super::perform_in(
                        self.bridge(),
                        view,
                        Action::CancelDeleteHere,
                        cx,
                    );
                } else if state.view_in(self.view).code_confirm.is_some() {
                    // the text stays in the field, and the field takes
                    // the focus again.
                    self.composer.update(cx, |c, cx| c.cancel_code(cx));
                    self.focus_composer(window, cx);
                } else if self
                    .action_forms
                    .as_ref()
                    .is_some_and(|(_, i, _)| i.read(cx).has_dialog())
                {
                    let info =
                        self.action_forms.as_ref().unwrap().1.clone();
                    info.update(cx, |i, cx| i.close_dialog(cx));
                    window.dismiss_virtual_keyboard();
                    self.focus_default(window, cx);
                } else if self.action_forms.as_ref().is_some_and(
                    |(view, _, n)| {
                        n.read(cx).is_open()
                            || !matches!(
                                self.bridge()
                                    .read(cx)
                                    .session
                                    .state
                                    .view_in(*view)
                                    .panel,
                                Panel::None
                            )
                    },
                ) {
                    let (view, _, codes) =
                        self.action_forms.as_ref().unwrap().clone();
                    codes.update(cx, |n, cx| n.close(window, cx));
                    super::perform_in(
                        self.bridge(),
                        view,
                        Action::ClosePanel,
                        cx,
                    );
                    self.focus_default(window, cx);
                } else if self.info.read(cx).has_dialog() {
                    self.info.update(cx, |info, cx| info.close_dialog(cx));
                } else if self.feed.read(cx).has_dialog() {
                    self.feed.update(cx, |feed, cx| {
                        feed.confirm_delete(false, cx)
                    });
                } else if self.new_chat.read(cx).is_open() {
                    self.new_chat.update(cx, |n, cx| n.close(window, cx));
                } else if self.about.read(cx).is_open() {
                    self.about.update(cx, |a, cx| a.close(cx));
                } else if self.devices.read(cx).is_open() {
                    self.devices.update(cx, |d, cx| d.close(window, cx));
                } else if matches!(
                    self.bridge()
                        .read(cx)
                        .session
                        .state
                        .view_in(self.view)
                        .panel,
                    Panel::Devices
                ) {
                    self.devices.update(cx, |d, cx| {
                        d.dismiss_settings(window, cx)
                    });
                } else {
                    let view = self.view;
                    super::perform_in(
                        self.bridge(),
                        view,
                        Action::ClosePanel,
                        cx,
                    );
                }
            }
            Layer::Search => {
                if crate::mobile::is_phone(cx)
                    && self.layout(window, cx).list
                {
                    self.sidebar.update(cx, |list, cx| {
                        list.hide_search(window, cx)
                    });
                } else {
                    self.search
                        .update(cx, |search, cx| search.close(window, cx));
                }
            }
            Layer::InfoOver => self.close_info(window, cx),
            Layer::Selection => {}
        }
    }

    // A sheet belongs to the chat behind it, so no key changes the chat
    // while one is open.
    fn sheet_open(&self, window: &Window, cx: &App) -> bool {
        self.layers(window, cx).contains(&Layer::Dialog)
    }

    // The chats in list order, and the place of the open one.
    fn step_chat(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sheet_open(window, cx) {
            return;
        }
        let state = &self.bridge().read(cx).session.state;
        let ids: Vec<_> = ordered_chats(state)
            .into_iter()
            .map(|chat| chat.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        let active = state.view_in(self.view).active.clone();
        let at = active.and_then(|id| ids.iter().position(|o| *o == id));
        let count = ids.len();
        let next = match (at, forward) {
            (None, _) => 0,
            (Some(at), true) => (at + 1) % count,
            (Some(at), false) => (at + count - 1) % count,
        };
        self.open_chat(ids[next].clone(), window, cx);
    }

    fn nth_chat(
        &mut self,
        number: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sheet_open(window, cx) {
            return;
        }
        let state = &self.bridge().read(cx).session.state;
        let chat = ordered_chats(state)
            .get(number - 1)
            .map(|chat| chat.id.clone());
        if let Some(chat) = chat {
            self.open_chat(chat, window, cx);
        }
    }

    /// The key handlers of the window root.
    pub(super) fn key_handlers(
        &self,
        root: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        macro_rules! numbered {
            ($root:expr, $($action:ident => $n:expr),*) => {
                $root$(.on_action(cx.listener(
                    |this, _: &$action, window, cx| {
                        this.nth_chat($n, window, cx)
                    },
                )))*
            };
        }
        let root = root
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.focus_search(window, cx)
            }))
            .on_action(cx.listener(|this, _: &FindInChat, window, cx| {
                this.find(window, cx)
            }))
            .on_action(cx.listener(|this, _: &NextChat, window, cx| {
                this.step_chat(true, window, cx)
            }))
            .on_action(cx.listener(
                |this, _: &PreviousChat, window, cx| {
                    this.step_chat(false, window, cx)
                },
            ))
            .on_action(cx.listener(|this, _: &ShowInfo, window, cx| {
                if this.info.read(cx).open {
                    this.close_info(window, cx);
                } else {
                    this.show_info(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ShowSettings, _, cx| {
                this.show_status(cx)
            }))
            .on_action(|_: &ShowEmoji, window, _| {
                window.show_character_palette()
            })
            .on_action(cx.listener(|this, _: &ShowAbout, _, cx| {
                this.about.update(cx, |a, cx| a.show(cx))
            }))
            .on_action(cx.listener(|this, _: &ShowDevices, _, cx| {
                this.show_devices(cx)
            }))
            .on_action(cx.listener(
                |this, _: &CloseWindow, window, cx| {
                    this.close_window(window, cx)
                },
            ));
        numbered!(root, Chat1 => 1, Chat2 => 2, Chat3 => 3, Chat4 => 4,
            Chat5 => 5, Chat6 => 6, Chat7 => 7, Chat8 => 8, Chat9 => 9)
    }
}

#[cfg(test)]
mod emoji_tests {
    use super::{bind_keys, ShowEmoji};
    use gpui::{Keystroke, TestAppContext};

    #[gpui::test]
    fn the_emoji_keys_open_the_palette(cx: &mut TestAppContext) {
        cx.update(|cx| {
            bind_keys(cx);
            for key in ["fn-e", "ctrl-cmd-space"] {
                let input = [Keystroke::parse(key).unwrap()];
                let found = cx.all_bindings_for_input(&input);
                assert!(
                    found
                        .iter()
                        .any(|b| b.action().partial_eq(&ShowEmoji)),
                    "{key}"
                );
            }
        });
    }
}

#[cfg(test)]
mod dialog_tests {
    use crate::bridge::Bridge;
    use crate::model::fixtures::{chat, group, member, state};
    use crate::model::members::MemberAction;
    use crate::views::backup::tests::{change, click, setup};
    use crate::views::shell::Shell;
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use im_app::action::Action;
    use im_app::worker::Event;
    use im_core::client::ReturnState;
    use im_core::group::Rights;

    type Screen<'a> =
        (Entity<Shell>, Entity<Bridge>, &'a mut VisualTestContext);

    // A live chat with a draft; the team has no proof yet.
    fn screen<'a>(id: &str, cx: &'a mut TestAppContext) -> Screen<'a> {
        let (shell, bridge, cx) = setup(cx);
        cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(760.)));
        let mut back = chat("r", "Bob");
        back.restored = true;
        back.returning = Some(ReturnState::Waiting);
        let mut team = group("g", "Team", Rights::ALL);
        team.members.push(member(2, "Amy"));
        team.unproved = Some("Dave".into());
        let chats = vec![chat("a", "Ann"), back, team];
        let mut shot = state(chats).snapshot;
        shot.returning = 1;
        shot.guide = Some(false);
        change(&bridge, cx, |state| {
            state.apply(Event::Update(shot, true));
            state.dispatch(Action::SelectChat(id.into()));
        });
        shell.update_in(cx, |s, window, cx| s.focus_composer(window, cx));
        cx.simulate_input("draft");
        cx.run_until_parked();
        (shell, bridge, cx)
    }

    // Each key goes to the sheet: nothing is sent, and the draft stays.
    fn press(
        id: &str,
        bridge: &Entity<Bridge>,
        cx: &mut VisualTestContext,
    ) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
            "pasted".into(),
        ));
        cx.simulate_input("typed");
        cx.simulate_keystrokes("cmd-v backspace cmd-enter enter");
        cx.run_until_parked();
        bridge.read_with(cx, |b, _| {
            let sent = |name: &String| name.contains("Send");
            assert!(!b.performed.iter().any(sent), "{:?}", b.performed);
            assert_eq!(b.session.state.draft(id), "draft");
        });
    }

    // The field of the chat has the keys again.
    fn writes(
        id: &str,
        bridge: &Entity<Bridge>,
        cx: &mut VisualTestContext,
    ) {
        cx.run_until_parked();
        cx.simulate_input("!");
        cx.run_until_parked();
        let draft = bridge
            .read_with(cx, |b, _| b.session.state.draft(id).to_owned());
        assert_eq!(draft, "draft!");
    }

    #[gpui::test]
    fn enter_closes_the_guide_and_sends_nothing(cx: &mut TestAppContext) {
        let (_, bridge, cx) = screen("a", cx);
        click(cx, "return-status");
        assert!(cx.debug_bounds("return-guide").is_some());
        press("a", &bridge, cx);
        assert!(cx.debug_bounds("return-guide").is_none());
        writes("a", &bridge, cx);
    }

    #[gpui::test]
    fn no_key_changes_the_chat_behind_a_sheet(cx: &mut TestAppContext) {
        let (_, bridge, cx) = screen("a", cx);
        cx.update(|_, cx| super::bind_keys(cx));
        let active = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            bridge.read_with(cx, |b, _| {
                b.session.state.view().active.clone().unwrap()
            })
        };
        click(cx, "return-status");
        for keys in ["cmd-1", "cmd-2", "cmd-3", "ctrl-tab"] {
            cx.simulate_keystrokes(keys);
            assert_eq!(active(cx), "a", "{keys}");
            assert!(cx.debug_bounds("return-guide").is_some(), "{keys}");
        }
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        // the read only chat is the last: it has no field for the keys
        for (keys, id) in [("cmd-3", "g"), ("cmd-1", "a")] {
            cx.simulate_keystrokes(keys);
            assert_eq!(active(cx), id, "{keys}");
        }
        cx.simulate_keystrokes("ctrl-tab");
        assert_eq!(active(cx), "r");
    }

    #[gpui::test]
    fn enter_accepts_no_loss(cx: &mut TestAppContext) {
        let (_, bridge, cx) = screen("a", cx);
        change(&bridge, cx, |state| {
            state.backup.key = true;
            state.backup.without_root = 2;
            state.dispatch(Action::StartRecoveryKey);
        });
        assert!(cx.debug_bounds("key-loss-sheet").is_some());
        press("a", &bridge, cx);
        assert!(cx.debug_bounds("key-loss-sheet").is_some());
        assert!(bridge.read_with(cx, |b, _| b
            .session
            .state
            .key_form
            .is_none()));
        cx.simulate_keystrokes("escape");
        writes("a", &bridge, cx);
    }

    #[gpui::test]
    fn enter_removes_nobody(cx: &mut TestAppContext) {
        let (shell, bridge, cx) = screen("g", cx);
        let info = shell.read_with(cx, |s, _| s.info.clone());
        let id = member(2, "Amy").id;
        info.update_in(cx, |info, window, cx| {
            info.toggle(window, cx);
            info.choose_member(id, MemberAction::Remove, window, cx);
        });
        cx.run_until_parked();
        press("g", &bridge, cx);
        click(cx, "remove-yes");
        press("g", &bridge, cx);
        assert!(cx.debug_bounds("remove-question").is_some());
        // the question shows in its sheet, and at no other place
        assert!(cx.debug_bounds("info-notice").is_none());
        assert!(cx.debug_bounds("composer-error").is_none());
        bridge.read_with(cx, |b, _| {
            assert!(!b.session.state.action_pending());
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("remove-question").is_none());
        assert!(cx.debug_bounds("info-notice").is_none());
        assert!(cx.debug_bounds("composer-error").is_none());
    }

    #[gpui::test]
    fn enter_leaves_no_group(cx: &mut TestAppContext) {
        let (shell, bridge, cx) = screen("g", cx);
        let info = shell.read_with(cx, |s, _| s.info.clone());
        info.update_in(cx, |info, window, cx| {
            info.toggle(window, cx);
            info.leave_open = true;
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("leave-sheet").is_some());
        press("g", &bridge, cx);
        assert!(cx.debug_bounds("leave-sheet").is_some());
    }

    #[gpui::test]
    fn the_field_of_a_sheet_keeps_its_enter(cx: &mut TestAppContext) {
        let (shell, bridge, cx) = screen("a", cx);
        let info = shell.read_with(cx, |s, _| s.info.clone());
        info.update_in(cx, |info, window, cx| info.toggle(window, cx));
        change(&bridge, cx, |state| {
            state.backup.words_needed = true;
            state.dispatch(Action::StartTakeRoots);
        });
        cx.simulate_input("private zoo");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        // the error of the words shows in their sheet only
        assert!(cx.debug_bounds("old-words-error").is_some());
        assert!(cx.debug_bounds("info-notice").is_none());
        assert!(cx.debug_bounds("composer-error").is_none());
        click(cx, "old-words-lost");
        assert!(cx.debug_bounds("key-loss-sheet").is_some());
        assert!(cx.debug_bounds("old-words-error").is_none());
        assert!(cx.debug_bounds("info-notice").is_none());
        click(cx, "key-loss-no");
        assert!(cx.debug_bounds("info-notice").is_none());
        assert!(cx.debug_bounds("composer-error").is_none());
        let draft = bridge
            .read_with(cx, |b, _| b.session.state.draft("a").to_owned());
        assert_eq!(draft, "draft");
    }
}
