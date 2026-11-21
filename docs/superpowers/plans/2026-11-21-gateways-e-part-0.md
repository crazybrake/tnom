# Gateways E part 0: defect fixes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** fix the eight defects of part 0 of gateways stage E, so that the
live checks of the owner are not blocked.

**Architecture:** each task is one defect, with a test that shows it first.
most fixes are in the client layer: `im-app` (state, worker, text) and the
GUI views; task 8 adds one core call. no wire type and no stored form
changes.

**Tech Stack:** Rust 1.99.1, GPUI (`gpui-pre` 0.3.11, `gpui-component`
0.9.0), ratatui terminal client.

**Spec:** the defects in [`BUGS.md`](../../../BUGS.md) and the list "part 0
of stage E" in
[`docs/superpowers/README.md`](../README.md#the-next-stages). each task
names its entry of `BUGS.md`; read that entry first.

## Global Constraints

- branch `feat/gateways-e`; one commit for each task; the owner merges.
- language of code comments and texts: English (Simplified Technical
  English); coding style [`docs/rules/code.md`](../../rules/code.md); line
  length 75 (`rustfmt.toml`).
- tests: only the tests that the task names, the unit tests of each module
  that it changes, and each test file that uses the changed code
  (AGENTS.md, "tests"). no full workspace run until the end of part 0.
- each commit that fixes a defect removes its entry from `BUGS.md` and
  updates `docs/features.md` (the tests of the feature) in the same commit.
- markdown: format each changed `.md` file with `rumdl` (see
  `~/.claude/CLAUDE.md`).
- each long run starts with `caffeinate -i`.

## Review Focus

- a profile with one gateway only: task 4 must still show "offline" when
  that one gateway is down, not "online".
- a chat whose gateway is not in `snapshot.gateways` (a code of an unknown
  gateway, before the first sync): the header must not panic and must not
  say "offline"; it falls back to the profile flag.
- a direct chat and a group in the same profile, with two asks in two
  chats: `/access accept` must answer the ask of the active chat, and the
  notice must name the chat of the ask.
- a narrow and low window (360 × 400 px) with the longest code of stage D:
  the Copy button must stay inside the window (task 5).
- a delete on the device only of a group where this person is the owner and
  others stay: the rule `OwnerMustStay` of `leave` must still hold (task
  8).

---

### Task 1: clippy passes with rustc 1.99.1

backlog entry: "access and note follow-ups (2026-11-21)", the clippy item.

**Files:**

- Modify: `crates/im-core/src/client/sync.rs:364` (`give_answer`,
  `too_many_arguments`), `crates/im-core/src/client/adopt.rs:190`
  (`collapsible_match`),
  `crates/im-core/src/chat_crypto/group/tests.rs:1025,1047` (`err_expect`),
  and each further place that the next runs show (`large_enum_variant` of
  `Unlocked` in `crates/im-app/src/worker.rs`, and lints in `im-server`,
  `im-tui`).

- [ ] **Step 1:** run
      `caffeinate -i cargo clippy --locked --workspace --all-targets -- -D warnings 2>&1 | rg -A3 '^error'`.
      clippy stops at the first crate that fails, so repeat after each fix.
- [ ] **Step 2:** fix each lint in the code, not with `allow`. two
      exceptions are allowed, each with a one-line comment that says why:
      `too_many_arguments` when a struct of the arguments makes the code
      less clear, and `large_enum_variant` of `Unlocked` when a `Box` costs
      more than it gives.
- [ ] **Step 3:** run the unit tests of each changed module, for example
      `cargo test -q -p im-core --lib chat_crypto::group`,
      `cargo test -q -p im-app --lib worker`.
- [ ] **Step 4:** run the clippy command of step 1. expected: no output,
      exit 0. run `cargo fmt --all --check`.
- [ ] **Step 5:** remove the clippy item from the backlog; commit
      `fix: clippy passes with rustc 1.99.1`.

### Task 2: the Info of a chat shows only the server of that chat

BUGS.md: "the Info of a chat lists each server of the profile".

**Files:**

- Modify: `crates/im-app/src/text.rs` (add `chat_gateway_line`),
  `crates/im-gui/src/views/info.rs:449-465` (the block "The servers of the
  profile and their invitations left").
- Test: `crates/im-app/tests/views.rs`, `crates/im-gui/src/views/info.rs`
  (module `tests`).

**Interfaces:**

- Produces:
  `pub fn chat_gateway_line(snapshot: &Snapshot, chat: &ChatView) -> Option<(String, String)>`
  in `im_app::text`: the name of the gateway of the chat and its balance
  text, the same pair as one item of `gateway_lines`. none when the gateway
  is not registered or not known. task 6 changes the balance text inside
  it; task 4 uses the same match of the gateway.
- Produces:
  `pub fn chat_gateway<'a>(snapshot: &'a Snapshot, chat: &ChatView) -> Option<&'a GatewayView>`
  in `im_app::text`: the gateway of the chat by
  `gateway.name == chat.gateway`. both later tasks use it, so that the
  match is in one place.

- [ ] **Step 1: write the failing test**
      `the_info_line_is_only_the_gateway_of_the_chat` in
      `crates/im-app/tests/views.rs`: a snapshot with two registered
      gateways "one" (balance `(3, 0)`) and "two" (balance `(1, 0)`) and a
      chat on "two"; assert
      `chat_gateway_line(&shot, &chat) == Some(("two".into(), "invitations: 1".into()))`,
      and `None` for a chat on an unknown gateway "three".
- [ ] **Step 2:** run `cargo test -q -p im-app --test views the_info_line`;
      expected: fails to compile (no function).
- [ ] **Step 3:** implement both functions; the Info panel shows the
      heading "Server of this chat" and the one row; with `None`, no
      heading.
- [ ] **Step 4:** add the GPUI test
      `the_info_shows_only_the_server_of_the_chat` in `info.rs`: two
      gateways, open the Info of the chat on "two", assert that the panel
      text has "two" and has no "one". follow the GPUI tests that are in
      `info.rs` and `group_info.rs`.
- [ ] **Step 5:** run `cargo test -q -p im-app --test views` and
      `cargo test -q -p im-gui --lib views::info`; expected: pass.
- [ ] **Step 6:** remove the BUGS.md entry; commit
      `fix: the Info of a chat shows only its server`.

### Task 3: Enter runs the main action in the GUI fields

BUGS.md: "Enter does not unlock in the GUI login window", "Enter does not
close the status sheet in the GUI", "Enter does not save a new group title
in the GUI".

**Files:**

- Modify: `crates/im-gui/src/views/root.rs:86-98` (subscriptions of the
  fields), `crates/im-gui/src/views/info.rs:80-115` (field `title`) and
  `:506-535` (`status_sheet`), `crates/im-gui/src/views/shell_keys.rs`
  (keys of an open sheet, if the status sheet takes Enter there).
- Test: `crates/im-gui/src/views/root.rs`, `info.rs`, `group_info.rs`
  (modules `tests`).

each test sends a real key event (`cx.simulate_keystrokes(window, "enter")`
or the helper that the tests of `shell_keys.rs` use), not a direct call of
the submit function: the old tests called `submit_title` directly and did
not see the defect.

- [ ] **Step 1: write the failing test**
      `enter_in_the_password_field_unlocks` in `root.rs`: a locked profile,
      type a password into the password field, send Enter; assert that the
      flow sends the unlock (the same result as the click of the main
      button; follow `the_password_field_has_the_focus`).
- [ ] **Step 2:** run
      `cargo test -q -p im-gui --lib views::root::tests::enter_in_the_password_field_unlocks`;
      expected: FAIL. find the cause from the test (the root subscribes to
      `main`, `name`, and `enrollment`; check which field the password
      screen uses, and what `submit` does in that `Screen`); write the
      cause into the commit message.
- [ ] **Step 3:** fix it; the test passes.
- [ ] **Step 4: write the failing test** `enter_saves_the_group_title` in
      `group_info.rs`: type a title, send Enter, expect the action `Title`.
      add the `PressEnter` subscription of `title` in `info.rs` that calls
      `submit_title`, as for `rename_field`.
- [ ] **Step 5: write the failing test** `enter_closes_the_status_sheet` in
      `info.rs` or `shell_keys.rs`: open `Panel::Status`, send Enter,
      expect `Panel::None` (the action `ClosePanel`). bind Enter to
      `ClosePanel` while `Panel::Status` is open, in the place where Esc
      closes a sheet (`shell_keys.rs:372`).
- [ ] **Step 6:** run
      `cargo test -q -p im-gui --lib views::root views::info views::group_info views::shell_keys`;
      expected: pass.
- [ ] **Step 7:** check each other `InputState` of the views for an Enter
      subscription (backlog, "the GUI tests of a field call the submit
      function directly"); write a missing one into the backlog, do not fix
      it here. remove the three BUGS.md entries; commit
      `fix: Enter in the login, status, and group title fields`.

### Task 4: a chat says "offline" only when its own server is down

BUGS.md: "each chat shows "offline" when one server of the profile is
down".

**Files:**

- Modify: `crates/im-app/src/worker.rs:663` (`sync_online`) and its call at
  `:809-811`, `crates/im-app/src/state.rs` (add `chat_online`),
  `crates/im-gui/src/views/header.rs:35`,
  `crates/im-gui/src/model/header.rs:52` (`header_lines`).
- Test: `crates/im-app/src/worker.rs` (module `tests`),
  `crates/im-app/tests/state.rs`, `crates/im-gui/src/model/header.rs`
  (module `tests`).

**Interfaces:**

- Consumes: `im_app::text::chat_gateway` (task 2).
- Produces:
  `fn sync_online(result: &Result<()>, gateways: &[GatewayView]) -> bool`
  (private, worker): true when `result` is ok, or the error is a known
  `Problem`, or at least one gateway has `problem == None`. the worker
  reads the gateways from the snapshot that it makes after the sync; take
  the snapshot before the flag, and send the same snapshot in
  `Event::Update`.
- Produces: `pub fn chat_online(&self, chat: &ChatView) -> Option<bool>` on
  `AppState`: `None` while `self.online` is `None`;
  `Some(gateway.problem.is_none())` when `chat_gateway` finds the gateway;
  else `self.online`.
- Changes: `header_lines(chat: &ChatView, online: Option<bool>)` keeps its
  signature; the caller in `views/header.rs` passes
  `state.chat_online(chat)` in place of `state.online`.

- [ ] **Step 1: write the failing tests** in `worker.rs`:
      `one_gateway_down_is_still_online` (an error that is not a `Problem`,
      two gateways, one with `Some(Problem::Unavailable)` and one with
      `None` → true) and `the_only_gateway_down_is_offline` (one gateway
      with `Some(Problem::Unavailable)` → false).
- [ ] **Step 2: write the failing test**
      `a_chat_is_offline_only_when_its_gateway_is_down` in
      `crates/im-app/tests/state.rs`: `online = Some(true)`, gateway "one"
      down, gateway "two" up; a chat on "one" → `Some(false)`; a chat on
      "two" → `Some(true)`; a chat on unknown "three" → `Some(true)`; with
      `online = None` → `None` for each.
- [ ] **Step 3:** run `cargo test -q -p im-app --lib worker` and
      `cargo test -q -p im-app --test state a_chat_is_offline`; expected:
      fail.
- [ ] **Step 4:** implement; change the GUI caller. the sidebar dot
      (`sidebar.rs:369`) and the terminal mark
      (`im-tui/src/view/frame.rs:133`) keep the profile flag, which now
      means "at least one server works".
- [ ] **Step 5:** the Status sheet and `/status`: each gateway line that
      has a problem ends with ", offline" (in `gateway_lines`,
      `im-app/src/text.rs`); extend `crates/im-app/tests/views.rs` with
      `a_gateway_line_says_offline`.
- [ ] **Step 6:** run `cargo test -q -p im-app --lib worker`,
      `cargo test -q -p im-app --test state`,
      `cargo test -q -p im-app --test views`,
      `cargo test -q -p im-gui --lib model::header`,
      `cargo test -q -p im-tui --test view`; expected: pass.
- [ ] **Step 7:** remove the BUGS.md entry (keep the related note about the
      removal of a server; it is in the backlog); commit
      `fix: offline marks only the chats of a server that is down`.

### Task 5: the QR code of an invitation fits a narrow window

BUGS.md: "the QR code of an invitation goes past the edge of a narrow
window".

**Files:**

- Modify: `crates/im-gui/src/views/new_chat.rs:34` (`MODULE`) and `:727`
  (`qr_code`), the sheet of a new invitation in the same file.
- Test: `crates/im-gui/src/views/new_chat.rs` (module `tests`); a
  screenshot with `tools/gui-stand` for the owner.

**Interfaces:**

- Produces: `pub(super) fn module_size(side: usize, free: f32) -> f32` in
  `new_chat.rs`: the size of one module in px,
  `(free / side as f32).floor()` limited to the range 2.0 to 4.0. the quiet
  zone stays inside `side`.

- [ ] **Step 1: write the failing test** `the_module_fits_the_free_width`:
      `module_size(57, 280.)` is 4.0; `module_size(97, 280.)` is 2.0;
      `module_size(200, 280.)` is 2.0 (the lower limit).
- [ ] **Step 2:** run
      `cargo test -q -p im-gui --lib views::new_chat::tests::the_module_fits`;
      expected: fail to compile.
- [ ] **Step 3:** implement; `qr_code` takes the free width (the sheet
      width 440 px, limited by the window width, minus the padding of the
      sheet). put "Copy" and "Close" above the QR code, or in a footer that
      does not scroll, and let the body of the sheet scroll when the window
      is lower than the sheet.
- [ ] **Step 4: write the GPUI test**
      `the_copy_button_stays_in_a_narrow_window`: a window of 360 × 400 px
      (`MIN_WIDTH`), an invitation code of 560 characters; assert that the
      bounds of the Copy button are inside the window (use `debug_selector`
      and the bounds of the element, as other GPUI tests of the views do).
- [ ] **Step 5:** run `cargo test -q -p im-gui --lib views::new_chat`;
      expected: pass.
- [ ] **Step 6:** make a screenshot of the sheet at 360 px with
      `tools/gui-stand` (`shots`), and write its path into the task report
      for the owner.
- [ ] **Step 7:** remove the BUGS.md entry; commit
      `fix: the invitation QR code and its buttons fit a narrow window`.

### Task 6: plain texts of the invitation balance

BUGS.md: "bob cannot accept the access ask of dave in the terminal" (the
text part), "an invited person gets access but cannot invite, and does not
learn why" (the text part).

the end of the delay of a new member needs a field from the server; that is
not in part 0. this task changes only the texts.

**Files:**

- Modify: `crates/im-app/src/text.rs:68` (`balance_text`), the reason text
  of an off invitation item in `crates/im-gui/src/model/members.rs`
  (`access_invitation`) and the same text in the core
  (`AccessProblem::NoBudget` description), each caller that shows them.
- Test: `crates/im-app/tests/views.rs`,
  `crates/im-gui/src/model/members.rs` (module `tests`).

the exact texts:

- `balance_text(Some((0, next_at)))` with `next_at > 0`:
  `"0 left, next on DATE"`; with `next_at == 0`: `"0 left"`.
- `balance_text(Some((n, _)))` with `n > 0`: `"N left"`.
- the reason of the off item:
  `"No invitations left now; the next one comes on DATE. A new member gets the first one some days after the join."`

- [ ] **Step 1: write the failing test**
      `the_balance_text_says_how_many_are_left` with the four cases above
      (use `crate::time::day` for DATE).
- [ ] **Step 2:** run
      `cargo test -q -p im-app --test views the_balance_text`; expected:
      fail.
- [ ] **Step 3:** implement; fix the old tests that assert "invite from"
      and "invitations: N" (`rg -n 'invite from|invitations: ' crates`).
- [ ] **Step 4:** run `cargo test -q -p im-app --test views`,
      `cargo test -q -p im-gui --lib model::members`,
      `cargo test -q -p im-tui --test view`, and each test file that the
      `rg` of step 3 found.
- [ ] **Step 5:** in BUGS.md, remove the text parts from the two entries
      and keep the rest; commit
      `fix: plain texts of the invitation balance`.

### Task 7: `/access accept` answers the ask that the notice names

BUGS.md: "bob cannot accept the access ask of dave in the terminal".

use superpowers:systematic-debugging. the cause of step 1 of the entry is
not known. a strong lead: `note_asks` (`crates/im-app/src/state.rs:681`)
finds a new ask in each chat of the snapshot, but `answer_ask` (`:461`)
looks only in the active chat. the notice does not name the chat, so a
person in another chat gets "No ask or offer waits for an answer here".

**Files:**

- Modify: `crates/im-app/src/state.rs` (`note_asks`, `answer_ask`).
- Test: `crates/im-app/tests/state.rs`; if the lead is wrong, an end-to-end
  test in `crates/im-evidence/tests/access.rs`.

- [ ] **Step 1: write the failing test**
      `an_ask_in_another_chat_is_named_by_the_notice` in
      `crates/im-app/tests/state.rs`: two chats; an ask of "dave" arrives
      in chat 2 while chat 1 is active; assert that the notice text has the
      label of chat 2, and that `/access accept` in chat 1 answers with a
      text that names chat 2 (not "No ask or offer waits for an answer
      here").
- [ ] **Step 2:** run
      `cargo test -q -p im-app --test state an_ask_in_another_chat`;
      expected: fail. if the test shows that the lead is not the cause,
      stop and write what the test showed into the task report; then repeat
      the owner's steps in `crates/im-evidence/tests/access.rs` (a profile
      from a voucher, a profile from an invitation, an ask in a direct
      chat, `invite_delay` above 0) to find it.
- [ ] **Step 3:** implement: the notice says
      `"{who} asks for access to the server in {chat}"`; `answer_ask` with
      no waiting ask in the active chat, but one in another chat, fails
      with `"The ask is in {chat}; open it to answer"`. the accept of a
      person with no invitation left fails at once with the text of task 6,
      before a command goes to the worker.
- [ ] **Step 4:** run `cargo test -q -p im-app --test state`,
      `cargo test -q -p im-app --test commands`,
      `cargo test -q -p im-tui --test view`.
- [ ] **Step 5:** remove the BUGS.md entry if each part is fixed, else
      leave the open part; commit
      `fix: the access ask notice names its chat`.

### Task 8: delete a chat on this device only when its server is down

BUGS.md: "a chat on a server that is down cannot be deleted". the owner
picked way 2.

**Files:**

- Modify: `crates/im-core/src/client/group.rs` (add `delete_here`, next to
  `leave`), `crates/im-app/src/action.rs` and `state.rs` (the action and
  the question), `crates/im-app/src/worker.rs:496` (the command),
  `crates/im-app/src/commands.rs` (terminal command),
  `crates/im-gui/src/views/group_info.rs:698-720` (the leave dialog).
- Test: `crates/im-evidence/tests/chat_view.rs`,
  `crates/im-evidence/tests/groups.rs`, `crates/im-app/tests/state.rs`,
  `crates/im-app/tests/commands.rs`.

**Interfaces:**

- Produces: `pub fn delete_here(&mut self, id: ChatId) -> Result<()>` on
  `Client`: the same checks as `leave` (`GroupProblem::OwnerMustStay` for
  an owner with others), no append to the gateway of the chat, then
  `delete_and_tell` (it deletes the chat and its keys, queues `left` for
  the own devices, and tries the refund with its error ignored).
- Produces: `Action::DeleteHere` and `Command::DeleteHere(ChatId)`; the
  terminal command `/leave here`.
- Behavior: when `Command::Leave` fails with `Problem::Unavailable` or a
  network error, the state keeps the chat and shows the question
  `"The server of this chat does not answer. Delete the chat on this device only? The other people do not see that you left."`
  with the answers Delete and Cancel (GUI dialog; terminal hint
  `/leave here`).

- [ ] **Step 1: write the failing tests**
      `a_direct_chat_on_a_server_that_is_off_is_deleted_here` in
      `crates/im-evidence/tests/chat_view.rs` and
      `a_group_on_a_server_that_is_off_is_deleted_here` in
      `crates/im-evidence/tests/groups.rs`: stop the server of the chat
      (follow `deleting_a_direct_chat_tells_the_peer` and the server
      helpers of `common`); `leave` fails; `delete_here` succeeds; the chat
      is not in the snapshot after a reopen of the profile.
- [ ] **Step 2: write the failing test**
      `an_owner_with_others_cannot_delete_here`: `delete_here` gives
      `GroupProblem::OwnerMustStay`.
- [ ] **Step 3:** run
      `cargo test -q -p im-evidence --test chat_view deleted_here` and
      `cargo test -q -p im-evidence --test groups deleted_here`; expected:
      fail.
- [ ] **Step 4:** implement `delete_here`.
- [ ] **Step 5: write the failing tests**
      `a_failed_leave_on_a_down_server_offers_the_delete_here` and
      `leave_here_sends_the_delete_here_command` in
      `crates/im-app/tests/state.rs` and `commands.rs`; implement the
      action, the command, and the question; the GUI dialog of
      `group_info.rs` shows the question with Delete and Cancel.
- [ ] **Step 6:** run the tests of steps 1-5,
      `cargo test -q -p im-app --test state`,
      `cargo test -q -p im-app --test commands`,
      `cargo test -q -p im-gui --lib views::group_info`.
- [ ] **Step 7:** update `README.md` (the command `/leave here`) and
      `docs/features.md`; remove the BUGS.md entry; commit
      `feat: delete a chat on this device only when its server is down`.

### Task 9: the end of part 0

- [ ] **Step 1:** run
      `caffeinate -i cargo test -q --workspace 2>&1 | tail -n 30` and the
      clippy and fmt steps of AGENTS.md.
- [ ] **Step 2:** a final review of the branch
      (superpowers:requesting-code-review).
- [ ] **Step 3:** update `docs/release.md` (the marks of scenarios 4, 6,
      10, 11 that the tests changed; the live marks stay for the owner),
      `docs/superpowers/README.md` (part 0 done), and `README.md` if a text
      that a person sees changed.
- [ ] **Step 4:** tell the owner which tests ran, and the live checks that
      are left for each fixed defect.
