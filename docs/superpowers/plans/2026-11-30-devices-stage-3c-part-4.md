# devices stage 3c, part 4: saved messages

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** the person writes notes to self in a chat "Saved messages", and
each own device shows the same notes.

**Architecture:** "Saved messages" is a local chat of each device
(`Chat::saved`), with no log, no peer, and no MLS group of its own. a note
goes to the other own devices as a self event `note`, and the delete of a
note as a self event `note_deleted`. the history of the chat is stored as
the history of each chat (part 1) and moves to a new own device with the
history of the other chats (part 3), under the group ID of the self group.

**Tech Stack:** Rust, the self group events of `transfer.rs`, the history
of part 1, the move of part 3.

**Spec:**
[`docs/superpowers/specs/2026-11-28-devices-3c-history-design.md`](../specs/2026-11-28-devices-3c-history-design.md),
"part 4", "screens".

## Global Constraints

- branch `feat/devices-3c`. the owner merges and pushes; commit only.
- source lines at most 75 characters; a comment block at most 3 lines (10
  before a function); [coding style](../../rules/code.md).
- the chat name is "Saved messages"; it is first in the chat list of the
  terminal and the GUI; it has no peer, no verification, no member Info, no
  invitation, and no unread count (each note is the own text).
- a profile with no self group makes it at the first note
  (`Client::create_self`), as the link does today.
- a note is at most `MAX_TEXT`, as a chat text.
- each task updates the agent documentation of what it adds: the table of
  [`AGENTS.md`](../../../AGENTS.md),
  [`docs/code-map.md`](../../code-map.md),
  [`docs/features.md`](../../features.md).

## Review Focus

1. a device that is offline longer than the life of the self log (14 days)
   misses notes; "Get older messages" brings them (task 2,
   `get_older_messages_brings_missed_notes`).
2. a note that two devices write at one time: both show on both, in the
   order of the self log (task 1, `notes_of_two_devices_show_on_both`).
3. a note sent with no network: it waits in the self outbox and goes later,
   as a chat text (task 1, `a_note_waits_for_the_network`).
4. a sync pass with no note writes no state (task 1, `sync_cost.rs`
   `a_quiet_pass_decodes_and_writes_no_state`).
5. "Saved messages" never goes into a chat offer, a `data` record, or a
   peer view (task 1, `the_saved_chat_is_not_offered`).

---

### Task 1: the saved chat and its notes

**Files:**

- Create: `crates/im-core/src/client/saved.rs`
- Modify: `crates/im-core/src/client/state.rs` (`Chat::saved: bool`,
  `#[serde(default)]`)
- Modify: `crates/im-core/src/client/transfer.rs` (`SelfApp::Note`,
  `SelfApp::NoteDeleted`, `accepts`: `from != own`, `receive`)
- Modify: `crates/im-core/src/client.rs` (`mod saved`; `send_text` and the
  delete go to `saved.rs` for the saved chat; the snapshot puts the saved
  chat first, with the label "Saved messages")
- Modify: `crates/im-core/src/client/delete.rs` (the delete of a note)
- Modify: `docs/protocol.md`, `docs/storage.md`, `docs/code-map.md`,
  `AGENTS.md`
- Test: `crates/im-evidence/tests/saved.rs` (new); unit tests in `saved.rs`

**Interfaces:**

- Produces:
  - `SelfApp::Note { version: u16, id: String, text: String, at: u64 }`,
    `SelfApp::NoteDeleted { version: u16, id: String }`.
  - `pub fn Client::saved_chat(&mut self) -> Result<ChatId>`: the saved
    chat; it makes the self group first when the profile has none.
  - `pub(super) fn ensure_saved(state: &mut State) -> bool`: adds the saved
    chat when the profile has a self group and no saved chat; true when it
    changed the state. it runs at the load of the self group
    (`create_self`, the join of a link) and in the sync pass before the
    self events.
  - a note is an outgoing `History` entry with `delivery: Queued`, then
    `ServerAccepted` when its event is appended; a note from another own
    device is an outgoing entry too (the person wrote it).
  - `ChatView::saved: bool` (each `ChatView` literal in tests gets
    `saved: false`).

- [ ] **Step 1: Write the failing tests** in `saved.rs` (im-evidence):

```rust
#[test]
fn a_note_shows_on_the_other_device() {}

#[test]
fn notes_of_two_devices_show_on_both() {
    // alice and phone each send a note before a sync: both show both, in
    // the same order
}

#[test]
fn a_deleted_note_goes_on_both() {}

#[test]
fn the_saved_chat_is_first_and_has_no_peer() {
    // snapshot.chats[0].saved, label "Saved messages", unread 0, no
    // members, verification code empty
}

#[test]
fn a_profile_with_no_self_group_makes_it_at_the_first_note() {}

#[test]
fn a_note_waits_for_the_network() {
    // the server is down at the send (fault); a later sync sends it
}

#[test]
fn the_saved_chat_is_not_offered() {
    // a link of a new device: the phone has one saved chat (its own),
    // and no offer of it; no data record names it
}
```

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-evidence --test saved`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests.** `--test saved`, `--test devices_sync`,
      `--test devices`, `--test sync_cost`, `--test chat_view`, and the
      crates with `ChatView` literals (`im-app`, `im-gui --lib`, `im-tui`).
      Expected: PASS.
- [ ] **Step 5: Docs:** `docs/protocol.md` (`note`, `note_deleted`),
      `docs/storage.md` (`Chat::saved`), code-map, `AGENTS.md`.
- [ ] **Step 6: Commit** `feat: saved messages on each own device`.

### Task 2: saved messages move with the history

**Files:**

- Modify: `crates/im-core/src/client/history_move.rs` (`chat_list` and
  `chat_for` map the group ID of the self group to the saved chat)
- Test: `crates/im-evidence/tests/saved.rs`, `history_move.rs`

**Interfaces:**

- Consumes: `Chat::saved` (task 1).
- Produces: the saved chat moves under the group ID of the self group
  (`own.gid`); a device puts the entries into its saved chat.
- [ ] **Step 1: Write the failing tests:**

```rust
#[test]
fn a_new_device_gets_the_saved_messages() {
    // alice writes 20 notes before the link; the phone shows them
}

#[test]
fn get_older_messages_brings_missed_notes() {
    // the phone misses notes (the self log keeps them no more: a hook
    // drops them from the phone); "Get older messages" brings them, with
    // no note twice
}
```

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-evidence --test saved`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests.** `--test saved`, `--test history_move`.
      Expected: PASS.
- [ ] **Step 5: Commit** `feat: saved messages move to a new own device`.

### Task 3: the screens

**Files:**

- Modify: `crates/im-app/src/commands.rs` (`/saved`), `action.rs`
  (`Action::OpenSaved`), `worker.rs` (`Command::OpenSaved`: `saved_chat`,
  then the event that opens the chat), `state.rs`
- Modify: `crates/im-gui/src/views/...` (the saved chat row: no Info of
  members, no invitation actions), `crates/im-tui/src/view/...` (the same)
- Modify: `README.md` (usage), `docs/features.md`, `docs/release.md`
  (scenario 9: the auto mark of saved messages)
- Test: `im-app/tests/commands.rs` (`/saved`), a GUI view test (the saved
  row has no Info action), a terminal test (the header of the saved chat)

**Interfaces:**

- Consumes: `ChatView::saved`, `Client::saved_chat` (task 1).
- [ ] **Step 1: Write the failing tests:** `saved_opens_the_saved_chat`
      (`im-app`), `the_saved_chat_has_no_member_info` (GUI),
      `the_saved_chat_header_has_no_peer` (terminal).
- [ ] **Step 2: Run them to see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests** of each changed crate. Expected: PASS.
- [ ] **Step 5: Docs:** `README.md`, `docs/features.md`, `docs/release.md`.
- [ ] **Step 6: Commit** `feat: the screens of saved messages`.

### the end of part 4 and of stage 3c

- [ ] the full workspace one time, clippy, fmt; the final review of part 4;
      update `docs/superpowers/README.md` (stage 3c done).
