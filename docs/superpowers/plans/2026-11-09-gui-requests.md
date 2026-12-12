# GUI requests implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** five owner requests for `im-gui`: a chat menu with rename, reset,
and leave; Info buttons beside their fields; a member menu and sheet from a
sender name; no focus ring on the composer; a date pill while the feed
scrolls.

**Architecture:** pure model functions in `crates/im-gui/src/model/` decide
the items and texts (unit tests); views in `crates/im-gui/src/views/` draw
them and route actions through the existing `Action`s. Cross-view routes go
through `Shell`, which owns the feed and the Info panel.

**Tech Stack:** Rust, GPUI, `gpui-component` 0.9.0.

**Spec:** `docs/superpowers/specs/2026-11-09-gui-requests-design.md`.

## global constraints

- lines at most 75 characters; Simplified Technical English.
- only `im-gui` changes; no core, protocol, or terminal change.
- each action goes through an existing `Action`: `Rename(String)` (empty
  resets), `Leave { confirmed: true }`, `AliasOf`, `SetRoleOf`,
  `RemoveMember`, `ShowVerify`.
- test one crate: `cargo test -q -p im-gui 2>&1 | tail -n 30`.
- after each UI task, run the GUI stand (`tools/gui-stand/README.md`) and
  read the picture of the change.

## review focus

1. a right click on a chat that is not the open one: Rename, Reset, and
   Leave act on that chat, not on the open one (task 1).
2. two members with the same shown name (an alias equal to another local
   name): the feed opens no menu, never the wrong member (task 3).
3. a sender that left the group: no menu (task 3).
4. a search jump or a new message scrolls the feed: no date pill (task 5).
5. a narrow Info panel: the field shrinks, the button stays whole (task 2).

---

### Task 1: chat menu

**Files:**

- Modify: `crates/im-gui/src/model/chat_menu.rs` (`ChatAction`,
  `chat_menu`)
- Modify: `crates/im-gui/src/views/chat_menu.rs` (`run_chat_action`)
- Modify: `crates/im-gui/src/views/info.rs`,
  `crates/im-gui/src/views/group_info.rs` (rename sheet)

**Interfaces:**

- Produces: `ChatAction::{OpenInNewWindow, Rename, ResetName, Leave}` (no
  `Info`); `MenuItem::Danger(ChatAction)` for the leave item;
  `chat_menu(chat: &ChatView, secondary: bool) -> Vec<MenuItem>`;
  `InfoPanel::ask_rename(&mut self, window, cx)` opens the sheet,
  `InfoPanel::submit_rename(&mut self, cx)`.
- labels: "Open in New Window", "Rename…", "Reset Name", "Leave the Group"
  (group) or "Delete the Chat" (direct).

- [ ] **Step 1: model tests** in `model/chat_menu.rs`:
      `a_ready_direct_chat_menu` →
      `[Action(OpenInNewWindow), Action(Rename), Separator, Danger(Leave)]`;
      `a_renamed_group_adds_reset` (a group with `label != title` gets
      `ResetName` after `Rename`; with `label == title` it does not; a
      direct chat never shows it, because its reset name is only "peer …");
      `a_pending_chat_has_no_new_window`;
      `a_secondary_window_has_no_new_window`;
      `the_leave_label_follows_the_kind`.
- [ ] **Step 2:** run, expect FAIL (no `Rename`).
- [ ] **Step 3:** implement the model; in `run_chat_action`, each action
      first opens that chat (`self.open_chat(chat, window, cx)`), then:
      Rename → `show_info` and `info.ask_rename`; ResetName →
      `perform_in(.., Action::Rename(String::new()))`; Leave → `show_info`
      and `info.ask_leave`. the rename sheet ("Rename the chat") holds one
      `InputState` filled with the shown label; Enter or "Rename" sends
      `Action::Rename(text)`; Esc and "Cancel" close it.
- [ ] **Step 4: gpui tests** in `views/chat_menu.rs` or `shell.rs`:
  `a_menu_rename_opens_the_sheet_and_renames` (performed
  `["Rename Bob"]`), `a_menu_reset_sends_an_empty_rename` (performed
  `["Rename "]`), `a_menu_leave_asks_first` (nothing performed until
  `confirm_leave(true)`), and
  `a_menu_on_another_chat_acts_on_that_chat` (right click on chat "b"
  while "a" is open; Reset → the active chat is "b").
- [ ] **Step 5:** run `cargo test -q -p im-gui`, expect PASS; stand picture
      of the menu.
- [ ] **Step 6: commit** `feat: rename, reset, and leave in the chat menu`.

### Task 2: Info buttons beside their fields

**Files:**

- Modify: `crates/im-gui/src/views/info.rs` (Rename, Set title, Set name),
  `crates/im-gui/src/views/group_info.rs` (the alias sheet)

**Interfaces:**

- Produces: `fn field_row(field: impl IntoElement, button: Button) -> Div`
  in `views/mod.rs`: a flex row, the field `flex_1().min_w_0()`, the button
  `flex_none()`, gap `space[1]`. tasks 1 and 3 use it in their sheets.

- [ ] **Step 1: gpui test** `info_buttons_share_a_row_with_their_field`:
      with `debug_selector`s `name-field`, `rename`, `own-field`,
      `own-name`, the bounds of each button lie inside the vertical span of
      its field, and at a panel width of 260 px each button is fully inside
      the panel.
- [ ] **Step 2:** run, expect FAIL (the button is under the field).
- [ ] **Step 3:** implement `field_row` and use it for each pair.
- [ ] **Step 4:** run, expect PASS; stand picture of the chat Info and the
      group Info.
- [ ] **Step 5: commit** `feat: put the Info buttons beside their fields`.

### Task 3: member menu and sheet from the feed

**Files:**

- Modify: `crates/im-gui/src/model/members.rs` (`MemberAction::More`,
  `sender_member`, `member_header`)
- Modify: `crates/im-gui/src/views/feed.rs` (a click on the sender name;
  `FeedEvent`)
- Modify: `crates/im-gui/src/views/shell.rs` (subscribe to `FeedEvent`)
- Modify: `crates/im-gui/src/views/group_info.rs` (`choose_member` handles
  `More`; the member sheet)

**Interfaces:**

- Consumes: `field_row` (task 2).
- Produces:
  - `sender_member<'a>(chat: &'a ChatView, sender: &str) -> Option<&'a MemberView>`:
    the one member whose alias, else local name, equals `sender`, not the
    own member; `None` when zero or two or more members match.
  - `member_header(member: &MemberView) -> Vec<String>`: the local name;
    the own name with `!` on a clash, as `"own name: X"`; the alias as
    `"alias: X"`; absent parts are left out.
  - `MemberAction::More`, label "More…", last in `member_menu`.
  - `pub enum FeedEvent { Member(MemberId, MemberAction) }`, emitted by
    `Feed`.
  - `InfoPanel.group.sheet_member: Option<MemberId>` and the "Member"
    sheet.

- [ ] **Step 1: model tests** in `model/members.rs`:
  `a_sender_name_finds_its_member`, `an_unclear_sender_name_finds_none`
  (alias of one equals the local name of another),
  `a_former_member_is_not_found`, `the_own_member_is_not_found`,
  `the_header_has_names_and_alias`, `more_is_the_last_item`.
- [ ] **Step 2:** run, expect FAIL.
- [ ] **Step 3:** implement the model. in the feed, the sender name of a
      bubble with a found member gets `cursor_pointer` and an `on_click`
      that opens a popup at the click: the header lines as
      `MenuEntry::Label(String)` (a new variant in `views/mod.rs`, drawn as
      a disabled item), a separator, then `member_menu` items. a choice
      emits `FeedEvent::Member`. `Shell` handles it: `show_info`, then
      `info.choose_member(member, action, window, cx)`. `choose_member`
      maps `More` to `sheet_member = Some(member)`. the sheet shows
      `member_header`, the alias `field_row` (Set; empty removes, as
      `AliasOf(id, None)`), the role with a role popup when the own role
      has `GRANT` (Owner goes through the existing transfer sheet), the
      verification state and Verify (`ShowVerify(Some(name))`), and Remove
      with `REMOVE` (the existing remove sheet). Esc closes it.
- [ ] **Step 4: gpui tests:** `a_sender_name_click_opens_the_menu`,
  `the_own_name_opens_nothing`, `more_opens_the_member_sheet`,
  `the_sheet_sets_an_alias` (performed `AliasOf`).
- [ ] **Step 5:** run, expect PASS; stand picture of the menu and the sheet
      (`cmd-3`, click the first sender).
- [ ] **Step 6: commit** `feat: open a member menu from a sender name`.

### Task 4: composer without a focus ring

**Files:**

- Modify: `crates/im-gui/src/views/composer.rs:276`

- [ ] **Step 1:** `Textarea` in `gpui-component` 0.9.0 has no
  `focus_bordered`; set `.bordered(false)` on the field and draw a
  fixed 1 px border in `theme.input` with the same radius on the
  wrapping `div`, so the field looks the same focused and not.
- [ ] **Step 2:** stand pictures of the composer focused and not; they must
      show the same border. no unit test: GPUI tests do not see paint
      colors.
- [ ] **Step 3: commit** `fix: draw no focus ring on the composer`.

### Task 5: date pill while the feed scrolls

**Files:**

- Modify: `crates/im-gui/src/model/feed.rs` (`top_date`)
- Modify: `crates/im-gui/src/views/feed.rs` (`scrolled`, the pill)

**Interfaces:**

- Produces: `top_date(rows: &[FeedRow], top: usize) -> Option<String>`: the
  text of the nearest `FeedRow::Day` at or before `top`.
- constant `DATE_PILL: Duration = Duration::from_secs(2)`.

- [ ] **Step 1: model tests:** `the_top_date_is_the_day_above`,
  `an_event_or_marker_at_the_top_uses_the_day_above`,
  `no_rows_give_no_date`.
- [ ] **Step 2:** run, expect FAIL.
- [ ] **Step 3:** implement. `Feed` gets `jumping: bool`, set before each
      `scroll_to_item`, `scroll_to_end`, and `reset`, and
      `pill: Option<(String, u64)>` (text, a counter). in `scrolled`, when
      `jumping` is false, set the pill from
      `top_date(rows, scroller.logical_scroll_top().item_ix)`, raise the
      counter, and spawn a 2 s timer that clears the pill only if the
      counter did not change; when `jumping` is true, clear it and set it
      false. draw the pill with the style of `day_row`, absolute at the top
      center, with an opacity animation out over 200 ms.
- [ ] **Step 4: gpui tests:** `a_hand_scroll_shows_the_date`,
  `the_date_goes_after_two_seconds` (advance the test clock by 2 s),
  `a_search_jump_shows_no_date`.
- [ ] **Step 5:** run, expect PASS.
- [ ] **Step 6: commit** `feat: show the date while the feed scrolls`.

### Task 6: documents and full check

**Files:** `docs/evidence/gui-manual-check.md`, `docs/features.md`,
`docs/backlog.md` (remove the done requests), `README.md`.

- [ ] **Step 1:** manual checks: the chat menu on another chat, the member
      menu and sheet, the date pill on a trackpad.
- [ ] **Step 2:** `cargo test -q --workspace` and
      `.cache/pty-venv/bin/python scripts/prove_first_chat.py --probe-burst`
      (the terminal does not change, so the proof only guards).
- [ ] **Step 3:** `markdownlint` on the changed docs gives no output.
- [ ] **Step 4: commit** `docs: describe the GUI requests`.
- [ ] **Step 5:** a fresh reviewer (most capable model) on the range; fix
      the important findings with a failing test first.

## links and references

- [spec](../specs/2026-11-09-gui-requests-design.md)
- [feature map](../../features.md)
