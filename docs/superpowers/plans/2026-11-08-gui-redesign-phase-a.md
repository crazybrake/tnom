# gui redesign phase A implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** give `im-gui` an adaptive window of one or two panels, full
keyboard control, a chat header with search and `⋯`, a chat menu, more
windows, and theme tokens.

**Architecture:** `im-app` gets a per-window `ViewState` keyed by `ViewId`;
the terminal client uses one view. `im-gui` gets pure models (`layout`,
`keys`, `chat_menu`, `avatar`, feed groups) with unit tests, and the GPUI
views only read these models.

**Tech Stack:** Rust, GPUI (`gpui-pre =0.3.11`), `gpui-component =0.9.0`,
Lucide SVG icons, `libc::localtime_r` for local time.

**Spec:** `docs/superpowers/specs/2026-11-08-gui-redesign-design.md`,
section "phase A design".

## global constraints

- language of code, comments, docs: English (Simplified Technical English),
  see `docs/rules/code.md` and `docs/rules/markdown.md`.
- the name of the new type is `ViewState`, not `ChatView`:
  `im_core::client::ChatView` already exists. task 1 changes the spec text
  to match.
- two panels need `width >= list_width + 380.0` pt and an open chat.
- list width: min 240, max 420, default 300 pt.
- info column at `width >= 1000.0` pt, width 300 pt; else over the feed.
- minimum window size 360 x 480 pt. header height 52 pt.
- with no open chat the list fills the window. there is no "select a chat"
  screen.
- Esc never clears the composer text.
- one chat shows in one window at most.
- the terminal client behavior does not change: all tests of `im-tui`,
  `im-app`, and `scripts/prove_first_chat.py` pass.
- icons: Lucide SVG, ISC license, only the used files, in
  `crates/im-gui/assets/icons/`. the license text goes in
  `crates/im-gui/assets/icons/LICENSE`.
- the GUI has no notifications yet. the spec rule "a click on a
  notification" is out of this plan.
- each commit message follows `AGENTS.md`, section "git".
- test one crate: `cargo test -q -p CRATE 2>&1 | tail -n 30`.

## review focus

1. a chat is deleted or left while a secondary window shows it: the window
   must close and no view may keep a stale `active`. test in task 1
   (`a_gone_chat_leaves_each_view`) and task 9.
1. a window is narrow and a search or a draft is open, then the width grows
   and drops again: the search and the draft must stay. test in task 2
   (`width_changes_keep_the_chat`) and task 7 manual check.
1. Left arrow in a composer with text must move the cursor, never leave the
   chat. test in task 3 (`left_in_text_stays_in_the_composer`).
1. an event that opens a panel (invitation, created group) after the person
   moved to another window: the panel goes to the view that sent the
   action, not to the focused one. test in task 1
   (`an_event_panel_goes_to_the_sender_view`).
1. `gui.json` of the first `im-gui` (only `touch_id`, `show_text`) and a
   saved window place outside all screens: the app must start with defaults
   for the new fields. test in task 7 (`an_old_settings_file_loads`,
   `a_place_off_screen_is_centered`).

---

### Task 1: per-window view state in im-app

**Files:**

- Create: `crates/im-app/src/view.rs`
- Modify: `crates/im-app/src/lib.rs`, `crates/im-app/src/state.rs`,
  `crates/im-app/src/session.rs`
- Modify: `crates/im-tui/src/app.rs`, `crates/im-tui/src/keys.rs`,
  `crates/im-tui/src/view/{frame,feed,panels,mod}.rs`
- Modify: the views `sidebar`, `composer`, `feed`, `search`, `info`,
  `verify`, `new_chat` in `crates/im-gui/src/views/` (only the field paths;
  the GUI still has one view after this task)
- Modify: `docs/superpowers/specs/2026-11-08-gui-redesign-design.md`
  (`ChatView` to `ViewState` in "ChatView in im-app")
- Test: `crates/im-app/tests/views.rs`

**Interfaces:**

- Produces:
  - `pub struct ViewId(pub u32)` with `ViewId::MAIN = ViewId(0)`;
    `Copy, Eq, Ord, Hash, Debug`.
  - `pub struct ViewState { pub active: Option<ChatId>, pub panel: Panel, pub search: Option<Matches>, pub at_bottom: bool, pub new_marker: Option<usize>, pub auto_select: bool, composer_update: Option<Zeroizing<String>>, read_pending: bool }`.
  - on `AppState`: `pub fn view(&self) -> &ViewState` (the view of the
    current dispatch, `MAIN` for the TUI);
    `pub fn view_of(&self, id: ViewId) -> Option<&ViewState>`;
    `pub fn view_mut_of(&mut self, id: ViewId) -> Option<&mut ViewState>`;
    `pub fn add_view(&mut self, auto_select: bool) -> ViewId`;
    `pub fn remove_view(&mut self, id: ViewId)`;
    `pub fn view_showing(&self, chat: &ChatId) -> Option<ViewId>`;
    `pub fn set_auto_select(&mut self, id: ViewId, on: bool)`;
    `pub fn dispatch_in(&mut self, id: ViewId, action: Action) -> Vec<Command>`;
    `pub fn active_chat_of(&self, id: ViewId) -> Option<&ChatView>`;
    `pub fn take_composer_update_of(&mut self, id: ViewId) -> Option<Zeroizing<String>>`;
    `pub fn other_unread_of(&self, id: ViewId) -> Unread`.
  - `dispatch`, `active_chat`, `take_composer_update`, `other_unread` stay
    and act on `ViewId::MAIN`, so the TUI changes only field paths
    (`state.active` to `state.view().active`).
  - on `Session`:
    `pub fn perform_in(&mut self, id: ViewId, action: Action)`.
  - new `Action::Unselect`: the view shows no chat (the GUI list).

- [ ] **Step 1: write the failing tests** in `crates/im-app/tests/views.rs`,
  with the snapshot helpers of `tests/state.rs`:
  - `two_views_have_separate_search`: `Search("a")` in view 1 leaves
    `view_of(MAIN).search` `None`.
  - `a_chat_shows_in_one_view`: `SelectChat(x)` in view 1 while MAIN shows
    `x` gives MAIN `active == None` and view 1 `active == x`.
  - `a_view_without_auto_select_stays_empty`: `add_view(false)`, then a
    snapshot with two chats: `active` stays `None`.
  - `mark_read_uses_the_view`: `MarkRead` in view 1 with
    `at_bottom == false` gives no command, while MAIN at the bottom of
    another chat does not matter.
  - `a_gone_chat_leaves_each_view`: a snapshot without `x` sets `active` of
    the view of `x` to `None` (MAIN with `auto_select` selects the first
    chat, as now).
  - `an_event_panel_goes_to_the_sender_view`: `Contact` in view 1, then
    `Event::Invitation`: view 1 has `Panel::Invitation`, MAIN has
    `Panel::None`.
  - `sent_moves_the_view_of_the_chat_to_the_bottom`: `Event::Sent` for `x`
    sets `at_bottom` and the composer update of the view of `x` only.

- [ ] **Step 2: run, expect fail:**
      `cargo test -q -p im-app --test views 2>&1 | tail -n 30`, errors: no
      `ViewId`, no `add_view`.

- [ ] **Step 3: implement.** move the fields to `ViewState` in `view.rs`.
      `AppState` has `views: BTreeMap<ViewId, ViewState>`,
      `current: ViewId`, and `sender: ViewId` (the view of the last action
      that set `action_pending`; events that select a chat or open a panel
      use it). `select` removes the chat from each other view first.
      `adopt` runs the old "select the first chat" only for views with
      `auto_select`. `remove_view(MAIN)` is a no-op.

- [ ] **Step 4: change the TUI and GUI field paths.** no behavior change.
      change "ChatView in im-app" in the spec to `ViewState`.

- [ ] **Step 5: run:** `cargo test -q -p im-app 2>&1 | tail -n 30`,
  `cargo test -q -p im-tui 2>&1 | tail -n 30`,
  `cargo test -q -p im-gui 2>&1 | tail -n 30`. expect all pass.

- [ ] **Step 6: commit**
      `refactor: keep the state of one window in ViewState`.

### Task 2: layout model

**Files:**

- Create: `crates/im-gui/src/model/layout.rs`
- Modify: `crates/im-gui/src/model/mod.rs`

**Interfaces:**

- Produces:
  - `pub const CHAT_MIN: f32 = 380.0; LIST_MIN: f32 = 240.0; LIST_MAX: f32 = 420.0; LIST_DEFAULT: f32 = 300.0; INFO_COLUMN_AT: f32 = 1000.0; INFO_WIDTH: f32 = 300.0;`
  - `pub enum Narrow { List, Chat }` (the panel of one panel mode).
  - `pub enum Info { Closed, Column, Over }`.
  - `pub struct Layout { pub list: bool, pub chat: bool, pub back: bool, pub info: Info }`
    (`back` is the `‹` in the header).
  - `pub struct Input { pub width: f32, pub list_width: f32, pub has_chat: bool, pub narrow: Narrow, pub info_open: bool, pub secondary: bool }`.
  - `pub fn layout(input: &Input) -> Layout`.
  - `pub fn clamp_list(width: f32) -> f32`.

- [ ] **Step 1: write the failing tests** in the module:
  - `no_chat_shows_only_the_list`: width 1400, `has_chat == false`:
    `list && !chat && !back`.
  - `wide_with_a_chat_shows_two_panels`: width 680, list 300:
    `list && chat && !back`.
  - `narrow_shows_the_narrow_panel`: width 679, `Narrow::Chat`:
    `!list && chat && back`; `Narrow::List`: `list && !chat`.
  - `a_small_list_gives_two_panels_earlier`: width 620, list 240: two
    panels.
  - `info_is_a_column_at_1000`: width 1000: `Info::Column`; 999:
    `Info::Over`.
  - `a_secondary_window_has_no_list`: `secondary == true`, width 1400:
    `!list && chat && !back`.
  - `width_changes_keep_the_chat`: an open chat at 900 then 500 then 900
    gives `chat == true` each time.
  - `clamp_list_keeps_240_to_420`: 100 to 240, 500 to 420.

- [ ] **Step 2: run, expect fail:**
      `cargo test -q -p im-gui layout 2>&1 | tail -n 30`.

- [ ] **Step 3: implement `layout`** as the pure function of the spec.

- [ ] **Step 4: run, expect pass.**

- [ ] **Step 5: commit** `feat: add the layout model of im-gui`.

### Task 3: key model

**Files:**

- Create: `crates/im-gui/src/model/keys.rs`
- Modify: `crates/im-gui/src/model/mod.rs`

**Interfaces:**

- Produces:
  - `pub enum Zone { List, Header, Feed, Composer }`.
  - `pub enum Layer { Menu, Dialog, Search, Selection, InfoOver }` (top
    last in a `&[Layer]`).
  - `pub struct Focus<'a> { pub zone: Zone, pub layers: &'a [Layer], pub composer_empty: bool, pub narrow: bool }`.
  - `pub enum Key { Esc, Left, Right, Up, Down, Home, End, Enter, Tab, ShiftTab, Space, ShiftF10, Letter(char) }`.
  - `pub enum Move { Close(Layer), ToList, FocusList, Open, SelectUp, SelectDown, SelectFirst, SelectLast, NextZone, PreviousZone, MessageUp, MessageDown, MessageMenu, ChatMenu, StartFilter(char), ToComposer, None }`.
  - `pub fn resolve(key: Key, focus: &Focus) -> Move`.
  - `pub fn next_zone(zone: Zone, list_shown: bool) -> Zone` and
    `previous_zone`, order List, Header, Feed, Composer.

- [ ] **Step 1: write the failing tests**, one for each row of the "keys"
  section of the spec:
  - `esc_closes_the_top_layer`: layers `[Search, Menu]`: `Close(Menu)`.
  - `esc_without_layers_goes_to_the_list_when_narrow`: `ToList`; wide:
    `FocusList`.
  - `left_in_text_stays_in_the_composer`: zone Composer,
    `composer_empty == false`: `Move::None`.
  - `left_in_an_empty_composer_goes_back`: narrow: `ToList`.
  - `list_keys`: Up `SelectUp`, Home `SelectFirst`, Enter and Right `Open`,
    `Letter('b')` `StartFilter('b')`.
  - `feed_keys`: Up `MessageUp`, Enter and ShiftF10 `MessageMenu`, Esc
    `ToComposer`.
  - `shift_f10_in_the_header_or_list_opens_the_chat_menu`.
  - `tab_skips_the_list_when_it_is_hidden`.

- [ ] **Step 2: run, expect fail:**
      `cargo test -q -p im-gui keys 2>&1 | tail -n 30`.

- [ ] **Step 3: implement `resolve`.** global keys (`Cmd-K` and the others)
      stay GPUI key bindings in task 8; they do not go through `resolve`.

- [ ] **Step 4: run, expect pass.**

- [ ] **Step 5: commit** `feat: add the key model of im-gui`.

### Task 4: chat menu model

**Files:**

- Create: `crates/im-gui/src/model/chat_menu.rs`
- Modify: `crates/im-gui/src/model/mod.rs`

**Interfaces:**

- Produces:
  - `pub enum ChatAction { OpenInNewWindow, Info }` with
    `fn label(self) -> &'static str` ("Open in New Window", "Info"). phase
    B adds the other items to this enum.
  - `pub enum MenuItem { Action(ChatAction), Separator }`.
  - `pub fn chat_menu(chat: &ChatView, secondary: bool) -> Vec<MenuItem>`.

- [ ] **Step 1: write the failing tests:**
  - `a_main_window_menu_has_new_window_and_info`:
    `[Action( OpenInNewWindow), Separator, Action(Info)]`.
  - `a_secondary_window_has_no_new_window_item`: `[Action(Info)]`.
  - `a_chat_in_setup_has_info_only`: `Setup::Pending` gives
    `[Action(Info)]`.

- [ ] **Step 2: run, expect fail.**

- [ ] **Step 3: implement `chat_menu`.** follow `model/menu.rs`.

- [ ] **Step 4: run, expect pass.**

- [ ] **Step 5: commit** `feat: add the chat menu model of im-gui`.

### Task 5: theme tokens, icons, and avatar colors

**Files:**

- Create: `crates/im-gui/src/views/theme.rs`,
  `crates/im-gui/src/model/avatar.rs`,
  `crates/im-gui/assets/icons/{search,ellipsis,chevron-left,info,x, plus,check,check-check,clock}.svg`,
  `crates/im-gui/assets/icons/LICENSE`
- Modify: `crates/im-gui/src/main.rs` (an `AssetSource` that serves
  `assets/` with `include_bytes!`), each view in `crates/im-gui/src/views/`
  (colors and sizes from `theme` only)

**Interfaces:**

- Produces:
  - `pub struct Tokens { pub space: [Pixels; 5], pub radius_small: Pixels, pub radius_bubble: Pixels, pub header_height: Pixels, pub text_small: Pixels, pub text_body: Pixels, pub text_title: Pixels }`
    and `pub fn tokens() -> &'static Tokens`. colors come from
    `gpui_component::ActiveTheme` plus
    `pub fn bubble_out(cx: &App) -> Hsla`, `bubble_in`, `muted_text`,
    `warning`.
  - `pub fn icon(name: Icon) -> Svg` with
    `pub enum Icon { Search, Ellipsis, Back, Info, Close, Plus, Check, CheckCheck, Clock }`.
  - `pub fn initials(title: &str) -> String` and
    `pub fn color_index( key: &[u8]) -> usize` (0 to 7, from the first byte
    of a SHA-256 of the key) in `model/avatar.rs`.

- [ ] **Step 1: write the failing tests** in `model/avatar.rs`:
  - `initials_take_two_words`: "Team Alpha" gives "TA"; "bob" gives "B"; ""
    gives "?".
  - `initials_skip_unsafe_characters`: a title with a bidi control
    character gives the initials without it (use `unsafe_display_char`).
  - `the_color_comes_from_the_key`: two keys with the same title give their
    own index; the same key gives the same index each time.

- [ ] **Step 2: run, expect fail.**

- [ ] **Step 3: implement `avatar.rs`, `theme.rs`, the asset source, and
      copy the SVG files** from Lucide 0.468.0. change each view to take
      sizes and colors from `theme`.

- [ ] **Step 4: run:** `cargo test -q -p im-gui 2>&1 | tail -n 30`. expect
      pass; `cargo run -q -p im-gui -- --check-fonts` still exits 0.

- [ ] **Step 5: commit**
      `feat: add theme tokens, icons, and avatar colors to im-gui`.

### Task 6: feed groups, date separators, and time

**Files:**

- Create: `crates/im-app/src/time.rs` (move `local_time`, `day`, and
  `clock` from `crates/im-tui/src/view/feed.rs`)
- Modify: `crates/im-app/src/lib.rs`, `crates/im-tui/src/view/feed.rs`,
  `crates/im-gui/src/model/feed.rs`, `crates/im-gui/src/views/feed.rs`

**Interfaces:**

- Produces:
  - `im_app::time::{day(timestamp: u64) -> String, clock(timestamp: u64) -> String}`
    (seconds since the epoch, local time).
  - in `model/feed.rs`: `FeedRow::Day(String)`; `Bubble` gets
    `pub time: String` and `pub first_of_group: bool`.
  - a group is consecutive messages of one sender (`outgoing` and `sender`
    equal) with less than 5 minutes between two messages.

- [ ] **Step 1: write the failing tests** in `model/feed.rs`:
  - `a_new_day_adds_a_separator`: messages at day 1 and day 2 give
    `[Day, Message, Day, Message]`.
  - `one_sender_in_five_minutes_is_one_group`: three messages of Bob at 0,
    60, 120 s: `first_of_group` true, false, false.
  - `a_gap_starts_a_new_group`: 0 and 301 s: both `first_of_group`.
  - `the_new_line_stays_before_its_message`: the marker with a day
    separator gives `[Day, NewMessages, Message]` when the first unread
    starts the day.

- [ ] **Step 2: run, expect fail.**

- [ ] **Step 3: implement.** the view shows the sender name only on
  `first_of_group`, smaller space inside a group, and `time` at the
  bubble end on hover and on keyboard focus.

- [ ] **Step 4: run:** `cargo test -q -p im-app`, `-p im-tui`, `-p im-gui`.
      expect pass.

- [ ] **Step 5: commit**
      `feat: group messages and show days in the im-gui feed`.

### Task 7: window shell with one or two panels

**Files:**

- Create: `crates/im-gui/src/views/shell.rs` (replaces the layout part of
  `chat.rs`: `ChatScreen` becomes the chat panel only)
- Modify: `crates/im-gui/src/views/{chat,root,sidebar,info,mod}.rs`,
  `crates/im-gui/src/model/settings.rs`, `crates/im-gui/src/main.rs`

**Interfaces:**

- Consumes: `layout::layout`, `Session::perform_in`, `ViewId`,
  `Action::Unselect`.
- Produces:
  - `pub struct Shell { view: ViewId, secondary: bool, narrow: Narrow, list_width: f32, info_open: bool, ... }`
    with
    `pub fn new(bridge, view: ViewId, secondary: bool, window, cx) -> Self`.
  - `views::perform_in(bridge, view, action, cx)` next to `perform`.
  - `GuiSettings` gets `pub list_width: Option<f32>`,
    `pub window: Option<WindowPlace>` (`x, y, width, height: f32`),
    `pub last_chat: Option<String>`. `#[serde(default)]` keeps old files
    valid.
  - `pub fn place_on_screen(place: WindowPlace, screens: &[Rect]) -> Option<WindowPlace>`
    in `model/settings.rs`.

- [ ] **Step 1: write the failing tests:**
  - in `model/settings.rs`: `an_old_settings_file_loads` (JSON with only
    `touch_id` and `show_text` gives the new fields `None`);
    `a_place_off_screen_is_centered` (a place outside each screen gives
    `None`).
  - in `views/shell.rs` with `TestAppContext`:
    `a_narrow_window_opens_a_chat_in_place_of_the_list`,
    `back_returns_to_the_list_with_the_chat_selected`,
    `with_no_chat_the_list_fills_the_window`.

- [ ] **Step 2: run, expect fail.**

- [ ] **Step 3: implement `Shell`.** it reads the window width each render
      and asks `layout`. the list border is a drag handle of 4 pt; the drop
      saves `list_width`. the `‹` shows `other_unread_of(view)`.
      `Info::Over` covers the feed with a `‹`. the main window uses
      `GuiSettings.window` and sets the minimum size 360 x 480. the GUI
      calls `set_auto_select(ViewId::MAIN, false)` at start; the TUI keeps
      `true`. after the first snapshot the main view selects
      `GuiSettings.last_chat` if that chat exists; each `SelectChat` in the
      main view saves `last_chat`.

- [ ] **Step 4: run:** `cargo test -q -p im-gui 2>&1 | tail -n 30`.

- [ ] **Step 5: commit** `feat: show one or two panels in im-gui`.

### Task 8: chat header, chat menu, and keyboard control

**Files:**

- Create: `crates/im-gui/src/views/header.rs`,
  `crates/im-gui/src/views/chat_menu.rs`
- Modify: `crates/im-gui/src/views/{shell,chat,sidebar,feed,composer}.rs`

**Interfaces:**

- Consumes: `keys::resolve`, `chat_menu::chat_menu`, `theme::icon`,
  `avatar::{initials, color_index}`.
- Produces: GPUI actions `OpenChatMenu`, `NextChat`, `PreviousChat`,
  `PinnedChat(usize)`, `ShowInfo`, `ShowSettings`, `CloseWindow`, and the
  bindings `cmd-k`, `cmd-1`..`cmd-9`, `ctrl-tab`, `ctrl-shift-tab`,
  `cmd-f`, `cmd-i`, `cmd-,`, `shift-f10`, `cmd-w`. `cmd-,` opens the
  existing status sheet until phase D.

- [ ] **Step 1: write the failing tests** with `TestAppContext`:
  - `the_header_shows_title_and_member_count`.
  - `the_ellipsis_and_a_right_click_open_one_menu`: both give the items of
    `chat_menu`.
  - `esc_closes_the_menu_then_the_search`.
  - `left_in_an_empty_composer_shows_the_list` (narrow window).
  - `ctrl_tab_opens_the_next_chat`.
  - `cmd_1_opens_the_first_chat`.
  - `the_feed_moves_between_messages_with_up_and_down`.

- [ ] **Step 2: run, expect fail.**

- [ ] **Step 3: implement.** the header follows the "chat header" section
      of the spec. the shell keeps the focus zone and the layer stack,
      gives them to `resolve`, and runs the `Move`. a focus ring (2 pt,
      accent color) shows after a key press and hides after a mouse press.

- [ ] **Step 4: run:** `cargo test -q -p im-gui 2>&1 | tail -n 30`.

- [ ] **Step 5: commit**
      `feat: add the chat header, the chat menu, and full keyboard control to im-gui`.

### Task 9: more windows

**Files:**

- Modify: `crates/im-gui/src/main.rs`,
  `crates/im-gui/src/views/{shell, root,toast}.rs`

**Interfaces:**

- Consumes: `AppState::{add_view, remove_view, view_showing}`,
  `ChatAction::OpenInNewWindow`, `Shell::new(.., secondary: true, ..)`.
- Produces: `pub fn open_chat_window(cx: &mut App, chat: ChatId)` in
  `main.rs`; a global `Windows` map from `ChatId` to `WindowHandle`.

- [ ] **Step 1: write the failing tests** with `TestAppContext`:
  - `open_in_new_window_moves_the_chat`: the main shell then has no chat
    and shows the list.
  - `a_second_open_activates_the_same_window`: two calls give one window.
  - `a_gone_chat_closes_its_window_and_shows_a_toast`.
  - `a_locked_session_covers_each_window`: `Phase::Locked` makes the
    secondary shell render the lock cover.
  - `only_the_focused_window_marks_read`.

- [ ] **Step 2: run, expect fail.**

- [ ] **Step 3: implement.** a secondary window is 480 x 640 pt with the
      chat title. its close calls `remove_view`. `MarkRead` goes with
      `perform_in` only from the shell of the active window.

- [ ] **Step 4: run:** `cargo test -q -p im-gui 2>&1 | tail -n 30`.

- [ ] **Step 5: commit** `feat: open a chat in its own im-gui window`.

### Task 10: documents and full check

**Files:**

- Modify: `README.md` ("current status", "start the macOS client", test
  counts), `docs/evidence/gui-manual-check.md`

- [ ] **Step 1: add three manual checks** to
      `docs/evidence/gui-manual-check.md`: a path from start to a sent
      message without a mouse; a width change with an open chat and an open
      search; two windows with two chats.

- [ ] **Step 2: run the full workspace:** `cargo test -q 2>&1 | tail -n 30`
      and `.cache/pty-venv/bin/python scripts/prove_first_chat.py`. expect
      all pass, and write the new counts in `README.md`.

- [ ] **Step 3: update `README.md`:** the window modes, the keys table of
      the GUI, and the windows.

- [ ] **Step 4: run**
      `markdownlint README.md docs/evidence/ gui-manual-check.md`. expect
      no output.

- [ ] **Step 5: commit** `docs: describe the new im-gui window`.

## links and references

- [spec](../specs/2026-11-08-gui-redesign-design.md)
- [first GUI design](../specs/2026-11-07-gui-macos-design.md)
- [Lucide icons](https://lucide.dev/)
