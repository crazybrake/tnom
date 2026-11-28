# devices stage 3c, part 3: the move of the history to an own device

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** an own device that has the moved line in its chats gets the whole
older history of each chat from the primary, through a transfer log of the
server, also when the primary goes offline after the upload.

**Architecture:** the history of a chat becomes a list of shared entries,
so that a change copies pointers, not texts. a device that lacks the older
history asks the primary once (self event `history_ask`). the primary makes
a transfer log, sends the key and the tokens to that device in a self event
`history`, and uploads the history of each chat in parts encrypted with
XChaCha20-Poly1305. the device downloads the parts when it is ready, puts
the entries before its own first entry of each chat, skips each entry that
it has, and deletes the log at the end.

**Tech Stack:** Rust, `chacha20poly1305` (already in `im-core`), serde JSON
self events, the transfer log of part 2.

**Spec:**
[`docs/superpowers/specs/2026-11-28-devices-3c-history-design.md`](../specs/2026-11-28-devices-3c-history-design.md),
"part 3", "screens", "threat model".

## Global Constraints

- branch `feat/devices-3c`. the owner merges; do not push.
- source lines at most 75 characters; a comment block at most 3 lines (10
  before a function); [coding style](../../rules/code.md).
- the primary sends the history; no merge of several old devices.
- what moves: each entry of a chat that is not deleted (texts and event
  lines) with its `seq`, time, sender, and delivery state; not the local
  lines (`GroupEvent::MovedHere`, `GroupEvent::Newer`), not deleted
  entries, not the chats that the person deleted.
- a part is at most 120 KiB of plain JSON; the key is 32 random bytes; each
  part is `nonce (24 bytes) || ciphertext`, with the associated data
  `b"tnom-history-v1" || part number (u64, big endian)`.
- the key and the tokens of the transfer log go only in the sealed self
  event `history`; the server sees ciphertext only.
- the transfer uses the feature `transfer-v1` of the self gateway; a server
  with no such feature gives no transfer, and the moved line stays.
- the transfer runs in the sync pass of the worker, at most 32 parts in one
  pass, so that a pass stays short; a `Quota` ends the pass of the transfer
  and it goes on at the next pass ("waits and locks").
- texts of the screens: "Older messages are coming from DEVICE", "Older
  messages could not be moved", the action "Get older messages".
- a quiet sync pass still decodes and writes no state
  (`a_quiet_pass_decodes_and_writes_no_state`).
- each task updates the agent documentation of what it adds: the table of
  [`AGENTS.md`](../../../AGENTS.md),
  [`docs/code-map.md`](../../code-map.md),
  [`docs/features.md`](../../features.md).

## Review Focus

1. a lost reply of an append of a part: the server has the part twice; the
   device applies a part number once (task 4,
   `a_part_that_comes_twice_is_applied_once`).
2. a message that the device got itself and that the history also has: it
   shows once (task 4, `a_message_on_both_devices_shows_once`).
3. a restart of either device in the middle of a transfer: it goes on from
   the saved place (task 3, `an_upload_goes_on_after_a_restart`; task 4,
   `a_download_goes_on_after_a_restart`).
4. a chat that the person deletes on the new device while its history
   comes: its parts are dropped (task 4,
   `a_part_of_a_deleted_chat_is_dropped`).
5. the server refuses a part for good (an expired log): the device shows
   the failed line, and "Get older messages" works again (task 4,
   `get_older_messages_after_a_failure_moves_them`).

---

### Task 1: a shared entry

**Files:**

- Modify: `crates/im-core/src/client/history.rs` (`Messages` holds
  `Arc<Vec<Arc<History>>>`; `changed_chunks` compares pointers)
- Modify: each place that changes an entry or pushes one (`group.rs`,
  `sync.rs`, `state.rs`, `client.rs`, `delete.rs`, `sync/own_device.rs`;
  found with `rg -n 'messages' crates/im-core/src`)
- Modify: `docs/backlog.md` (remove the first item of "devices stage 3c
  part 1 follow-ups"; keep the lazy load as a new item)
- Test: unit tests in `history.rs`; `history_store.rs`, `sync_cost.rs`

**Interfaces:**

- Produces: `Messages: Deref<Target = Vec<Arc<History>>>` and `DerefMut`;
  `Messages::push(&mut self, entry: History)` (wraps it in an `Arc`);
  `Messages::entry_mut(&mut self, at: usize) -> &mut History`
  (`Arc::make_mut` of that entry). a read keeps working through `Deref` of
  the `Arc`. the stored chunk form stays a JSON list of entries.

- [ ] **Step 1: Write the failing tests** in `history.rs`:

```rust
#[test]
fn a_change_of_one_entry_copies_no_other_entry() {
    // loaded(1000); clone b; b.entry_mut(500).text = "x";
    // for each i != 500: Arc::ptr_eq(&a[i], &b[i])
}

#[test]
fn the_stored_chunk_form_is_unchanged() {
    // the JSON of chunk(0) is a list of entry objects, as before
}
```

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-core --lib history`. Expected: FAIL.
- [ ] **Step 3: Implement**, and change the call sites that no longer
      compile (`entry_mut` for a change, `push` for a new entry).
- [ ] **Step 4: Run the tests.** `cargo test -q -p im-core --lib history`,
      `cargo test -q -p im-evidence --test history_store`, `--test
      sync_cost`, `--test direct_chat`, `--test groups`. Expected: PASS.
- [ ] **Step 5: Commit** `perf: a change of a chat copies no text`.

### Task 2: the transfer log in the client

**Files:**

- Modify: `crates/im-core/src/client/tokens.rs` (`create_log` takes a
  `LogKind`)
- Create: `crates/im-core/src/client/history_move.rs` (the transfer: this
  task adds the log helpers and the part crypto)
- Modify: `crates/im-core/src/client.rs` (`mod history_move`)
- Modify: `docs/code-map.md`, `AGENTS.md`
- Test: unit tests in `history_move.rs`

**Interfaces:**

- Produces, in `history_move.rs`:
  - `pub(super) const PART_BYTES: usize = 120 * 1024;`
  - `pub(super) fn seal_part(key: &[u8; 32], number: u64, plain: &[u8]) -> Result<Vec<u8>>`
    and
    `pub(super) fn open_part(key: &[u8; 32], number: u64, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>>`.
  - `#[derive(Serialize, Deserialize)] pub(super) struct Part { gid: Blob, entries: Vec<History>, #[serde(default)] last: bool }`
    (`last`: the last part of the whole transfer).
  - `Client::transfer_log(&mut self, gateway: GatewayId) -> Result<Option<(LogRef, Token)>>`:
    none when the server of the gateway does not name `transfer-v1`; else
    `create_log` with `LogKind::Transfer` (the manage token for the
    delete).
- `create_log(gateway, kind: LogKind)`; each caller of today passes
  `LogKind::Chat`, and the frame then has no `log_kind` (task 1 of part 2
  sends `kind: None` for `Chat`).
- [ ] **Step 1: Write the failing tests** in `history_move.rs`:

```rust
#[test]
fn a_part_opens_with_its_key_and_number() {}

#[test]
fn a_part_does_not_open_with_another_number_or_key() {}

#[test]
fn a_full_part_fits_a_record() {
    // seal_part of PART_BYTES of plain JSON: len <= im_wire::MAX_ENVELOPE
}
```

in `im-evidence/tests/history_move.rs` (new):
`a_transfer_log_is_made_on_a_server_with_the_feature` (the log exists: an
append with its write token is `Appended`).

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-core --lib history_move`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests.** The unit tests,
      `cargo test -q -p im-evidence --test history_move`, and
      `cargo test -q -p im-evidence --test gateways`. Expected: PASS.
- [ ] **Step 5: Commit** `feat: a transfer log and its parts in the
      client`.

### Task 3: the primary sends the history

**Files:**

- Modify: `crates/im-core/src/client/history_move.rs` (the ask, the upload)
- Modify: `crates/im-core/src/client/transfer.rs` (`SelfApp::HistoryAsk`,
  `SelfApp::History`, `accepts`, `receive`)
- Modify: `crates/im-core/src/client/state.rs` (`OwnDevices::history_out`)
- Modify: `crates/im-core/src/client/sync.rs` (the upload step in the pass,
  before `flush_self`)
- Modify: `docs/protocol.md` (the two self events and the parts)
- Test: `crates/im-evidence/tests/history_move.rs`; unit tests in
  `history_move.rs`

**Interfaces:**

- Consumes: `transfer_log`, `seal_part`, `Part`, `PART_BYTES` (task 2).
- Produces:
  - `SelfApp::HistoryAsk { version: u16 }` from any device to the primary
    (`accepts`: `own == primary && from != own`).
  - `SelfApp::History { version: u16, to: MemberId, log: LogRef, manage: Token, key: Secret, chats: Vec<(Blob, u32)> }`
    from the primary (`accepts`: `from == primary && to == own`); `chats`
    is each moved chat with its count of entries.
  - `pub(super) struct HistoryOut { to: MemberId, log: LogRef, manage: Token, key: Secret, chats: Vec<Blob>, chat: usize, entry: usize, part: u64, sent: bool }`
    in `OwnDevices::history_out` (`#[serde(default)]`): `chat` and `entry`
    are the next entry to send, `part` the next part number (from 1),
    `sent` the `history` event.
  - `pub(super) fn Client::upload_history(&mut self) -> Result<()>`: for
    each `HistoryOut`, up to 32 parts in one pass; each part saves its
    place in the same transaction as the reply of its append; `Quota` ends
    the pass; at the end the `HistoryOut` goes.
- the primary answers an ask only when it has the feature; else the ask
  waits in `OwnDevices::history_asks` and goes at a later pass.
- [ ] **Step 1: Write the failing tests** in `history_move.rs` (two linked
      devices; the hook `push_history` of part 1; the history of alice
      before the link):

```rust
#[test]
fn an_ask_makes_one_transfer() {
    // phone asks; alice syncs: history_out has one entry, the self
    // outbox has one History event to the phone
}

#[test]
fn the_parts_hold_each_entry_in_order() {
    // 700 entries in one chat: the parts, opened with the key, list them
    // oldest first, with no local line, and the last part says `last`
}

#[test]
fn an_upload_goes_on_after_a_restart() {
    // stop after 2 parts (a hook), reopen alice, sync: the rest goes,
    // and no part number repeats
}

#[test]
fn a_full_transfer_log_waits() {
    // the server room of transfers is small: a pass ends at Quota, and a
    // later pass (more room) goes on
}
```

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-evidence --test history_move`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests.** `--test history_move`, `--test
      devices_sync`, `--test sync_cost`, and `cargo test -q -p im-core
      --lib transfer`. Expected: PASS.
- [ ] **Step 5: Docs:** `docs/protocol.md`: `history_ask`, `history`, the
      part form, the associated data, the limits.
- [ ] **Step 6: Commit** `feat: the primary sends the history to an own
      device`.

### Task 4: the device takes the history

**Files:**

- Modify: `crates/im-core/src/client/history_move.rs` (the ask, the
  download, the merge, the end)
- Modify: `crates/im-core/src/client/state.rs` (`OwnDevices::history_in`,
  `OwnDevices::history_asked`; `GroupEvent::MoveFailed`)
- Modify: `crates/im-core/src/client/sync.rs` (the download step)
- Modify: `crates/im-core/src/client/group.rs` (`delete_chat` drops the
  chat from `history_in`)
- Modify: `docs/storage.md` (the new state fields)
- Test: `crates/im-evidence/tests/history_move.rs`; unit tests in
  `history_move.rs`

**Interfaces:**

- Consumes: `SelfApp::History`, `open_part`, `Part` (tasks 2, 3).
- Produces:
  - `pub(super) struct HistoryIn { from: MemberId, log: LogRef, manage: Token, key: Secret, cursor: u64, next: u64, chats: Vec<Blob>, failed: bool }`
    in `OwnDevices::history_in`.
  - `OwnDevices::history_asked: bool` (`#[serde(default)]`): this device
    asked once. a device with a moved line in a chat, no `history_in`, and
    `history_asked == false` queues `HistoryAsk` at a pass with no pending
    arrival.
  - `pub(super) fn Client::download_history(&mut self) -> Result<()>`:
    fetches after `cursor`, skips a part with a number under `next`, opens
    each part, and merges it: the entries go before the first own entry of
    the chat, in their order; an entry whose `id` or `seq` the chat has is
    skipped. a part for a chat that is not here is dropped. the last part
    removes the moved line of each chat of the transfer, deletes the log
    (`delete_log`), and drops the `HistoryIn`.
  - a part that does not open, or a log that is gone (`Unauthorized`):
    `failed = true`, the moved line of each chat becomes
    `GroupEvent::MoveFailed`, and the log is not used again.
  - `pub fn Client::ask_history(&mut self) -> Result<()>`: "Get older
    messages": drops a failed `HistoryIn` and queues a new `HistoryAsk`.
- [ ] **Step 1: Write the failing tests** in `history_move.rs`:

```rust
#[test]
fn a_new_device_gets_the_whole_history_of_a_direct_chat() {}

#[test]
fn a_new_device_gets_the_whole_history_of_a_group() {}

#[test]
fn a_history_over_a_chat_log_moves() {
    // the server log limit is 1 MiB (set_log_limit); 3 MiB of history
    // moves whole
}

#[test]
fn the_old_device_can_go_offline_after_the_upload() {
    // alice uploads all, then no more syncs of alice; the phone gets it
}

#[test]
fn a_message_on_both_devices_shows_once() {}

#[test]
fn a_part_that_comes_twice_is_applied_once() {
    // Fault::LoseAppendReply on one part append
}

#[test]
fn a_download_goes_on_after_a_restart() {}

#[test]
fn a_part_of_a_deleted_chat_is_dropped() {}

#[test]
fn an_expired_transfer_shows_the_failed_line() {
    // advance_server_clock(8 days) before the phone syncs
}

#[test]
fn get_older_messages_after_a_failure_moves_them() {}

#[test]
fn a_device_of_before_asks_once_after_the_update() {
    // history_asked false on a linked phone with a moved line: one ask,
    // then none at later passes
}

#[test]
fn the_server_sees_no_text() {
    // no text of the history is in any record that the server stored
}
```

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-evidence --test history_move`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests.** `--test history_move`, `--test
      devices_sync`, `--test devices`, `--test sync_cost`, `--test
      history_store`. Expected: PASS.
- [ ] **Step 5: Docs:** `docs/storage.md` (`history_out`, `history_in`,
      `history_asked`), `docs/features.md`.
- [ ] **Step 6: Commit** `feat: an own device takes the history of each
      chat`.

### Task 5: the screens

**Files:**

- Modify: `crates/im-core/src/client.rs` (the snapshot: the text of the
  moved line while a transfer comes, the failed line, `Snapshot::history`
  with the state for the Devices window)
- Modify: `crates/im-core/src/client/names.rs` (the line texts)
- Modify: `crates/im-app/src/worker.rs` and `commands.rs` (a command
  `AskHistory`), `crates/im-tui/src/...` (`/device history`),
  `crates/im-gui/src/views/devices.rs` ("Get older messages")
- Modify: `README.md` (usage), `docs/features.md`
- Test: `names.rs` unit tests; `im-app` tests of the command; a GUI view
  test in `devices.rs`; a terminal command test

**Interfaces:**

- Consumes: `ask_history`, `HistoryIn` (task 4).
- Produces: line texts "Older messages are coming from DEVICE" (DEVICE is
  the name of the primary in the device list), "Older messages could not be
  moved"; `Command::AskHistory`; `/device history`.
- [ ] **Step 1: Write the failing tests:**
      `the_coming_line_names_the_device`, `the_failed_line_has_its_text`
      (`names.rs`), `ask_history_command_asks` (`im-app`),
      `the_devices_window_offers_older_messages_after_a_failure` (GUI),
      `device_history_command_asks` (terminal).
- [ ] **Step 2: Run them to see them fail.** each crate by its test name.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests** of each changed crate by the names above,
      and `cargo test -q -p im-app`, `cargo test -q -p im-tui --test
      screen`. Expected: PASS.
- [ ] **Step 5: Docs:** `README.md` (the command and the action),
      `docs/features.md`.
- [ ] **Step 6: Commit** `feat: the screens of the moved history`.

### the end of part 3

- [ ] `docs/threat-model.md`: the transfer (the server sees the size and
      the time; a stolen linked device gets the whole history; the key only
      in the self group); `docs/release.md` scenario 9: the auto mark of
      the history part from `history_move.rs`, with the commit.
- [ ] the full workspace one time, clippy, fmt; the final review of part 3.
