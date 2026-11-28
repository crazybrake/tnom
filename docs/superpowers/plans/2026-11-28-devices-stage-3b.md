# devices stage 3b: synced data, implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** own names for peers, chat names, verified marks, and read markers
are the same on each linked device of one person.

**Architecture:** a new self group event `data` carries the changes of one
chat. each device keeps, for each synced value, the self log `seq` of the
record that set it, and takes a received value only from a later record. a
read marker is a log `seq` that only grows. a new device gets the data in
the offer of each chat; the devices linked before 3b send their data one
time after the update.

**Tech Stack:** Rust, serde JSON self events, OpenMLS self group, SQLite
vault (`im-core`), worker thread (`im-app`).

**Spec:**
[`docs/superpowers/specs/2026-11-27-devices-3b-synced-data-design.md`](../specs/2026-11-27-devices-3b-synced-data-design.md)

## Global Constraints

- branch `feat/devices-3b`. the owner merges; do not push.
- source lines at most 75 characters; a comment block at most 3 lines (10
  before a function); [coding style](../../rules/code.md).
- the new event has `kind: "data"` and `version: 1` (`EVENT_VERSION`).
- `last_chat`, drafts, `code_warning`, `gui.json`, and the generated local
  names (`GroupState::names`) are not synced.
- a read marker only grows; a received `read` never lowers it.
- the read record goes after 3 seconds with no new read in that chat, at a
  change of the main chat, or at quit; never one record for each read.
- a profile with fewer than 2 own devices queues no `data` record.
- a quiet sync pass still decodes and writes no state:
  `a_quiet_pass_decodes_and_writes_no_state`
  (`im-evidence/tests/sync_cost.rs`) stays green.
- the UI thread does not wait for the self group ("waits and locks").
- each new stored field has `#[serde(default)]`, so that an older state
  loads.
- one `data` record holds at most 16 KiB of JSON; a longer change splits
  its lists into more records.
- docs in the same task as the code they describe; markdown formatted with
  `rumdl` (line length 75), as in
  [markdown rules](../../rules/markdown.md).

## Review Focus

1. a local change that is not sent yet, and a received older record for the
   same value: the local value must stay (task 3,
   `a_local_change_wins_over_an_older_received_one`).
2. an append of a `data` record that the server refuses for good: the value
   must not stay blocked against later received records (task 3,
   `a_dropped_record_frees_its_values`).
3. a person who reads, closes the client at once, and opens the other
   device: the marker must be there (task 4,
   `a_read_before_quit_reaches_the_other_device`).
4. an update with a large group: the first sync of a chat with many aliases
   must not make a record over the limit (task 5,
   `a_large_first_sync_splits_into_records`).
5. a `data` record for a chat that this device deleted: it must not come
   back as a waiting record forever (task 2,
   `a_left_chat_drops_its_waiting_data`).

---

### Task 1: the read marker as a log seq

**Files:**

- Modify: `crates/im-core/src/client/state.rs` (`Chat`: `read_count` near
  line 575, `read_index`, `first_unread`, `unread` near line 1265)
- Modify: `crates/im-core/src/client.rs` (`mark_read` near line 1780)
- Modify: `docs/storage.md` (the client state: `read_seq`)
- Test: unit tests in `crates/im-core/src/client/state.rs`;
  `crates/im-evidence/tests/chat_view.rs`; `crates/im-app/src/worker.rs`
  (`mark_read_command_clears_unread`)

**Interfaces:**

- Produces: `Chat::read_seq: u64` (0: nothing read);
  `Chat::last_incoming_seq(&self) -> u64` (the largest `seq` of an incoming
  message that is no event line, or 0);
  `Chat::mark_read_up_to(&mut self, seq: u64) -> bool` (sets
  `read_seq = max(read_seq, seq)`, true when it grew).

- [ ] **Step 1: Write the failing tests** in `state.rs`:

```rust
#[test]
fn an_old_read_count_loads_as_a_seq() {
    // history: in(seq 3), out(seq 4), in(seq 7), in(seq 9)
    // read_count Some(3) -> read_seq 7; Some(0) -> 0; None -> 9
}

#[test]
fn unread_counts_by_seq() {
    // read_seq 7 over the history above: unread() == 1,
    // first_unread() == Some(3)
}

#[test]
fn an_event_line_with_no_seq_is_never_unread() {
    // a PeerLeft line (seq None) after read_seq: unread() == 0
}

#[test]
fn the_read_marker_does_not_move_back() {
    // read_seq 9; mark_read_up_to(7) returns false, read_seq stays 9
}
```

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-core --lib read_` and the names above. Expected:
      FAIL (no `read_seq`).

- [ ] **Step 3: Implement.** The stored `read_count` stays readable as an
      input only (`#[serde(default, skip_serializing)]`), and a load that
      finds no `read_seq` computes it by the rule of the spec ("the read
      marker"). Use the existing `StoredState` load path or a
      `#[serde(from)]` on `Chat`, whichever keeps `deny_unknown_fields`.
      `mark_read` calls `mark_read_up_to(chat.last_incoming_seq())`.

- [ ] **Step 4: Run the tests.** The four unit tests,
      `cargo test -q -p im-evidence --test chat_view`, and
      `cargo test -q -p im-app --lib mark_read`. Expected: PASS.

- [ ] **Step 5: Commit** `feat: the read marker is a log seq`.

### Task 2: the `data` event and its receive rules

**Files:**

- Create: `crates/im-core/src/client/own_data.rs` (the record, the merge
  rules, the waiting list)
- Modify: `crates/im-core/src/client/transfer.rs` (`SelfApp::Data`,
  `accepts`, `receive` takes the `seq`, `left` drops waiting data)
- Modify: `crates/im-core/src/client/devices.rs` near line 1017 (keep
  `record.seq` with each event and pass it to `receive`)
- Modify: `crates/im-core/src/client/state.rs` (`Chat::synced`,
  `OwnDevices::waiting_data`)
- Modify: `crates/im-core/src/client.rs` (`mod own_data`)
- Modify: `docs/protocol.md` ("self group": the `data` kind),
  `docs/code-map.md` (the new module)
- Test: unit tests in `own_data.rs`; `the_new_events_round_trip` in
  `transfer.rs`

**Interfaces:**

- Produces:
  - `ChatData` (below), each field optional on the wire with
    `#[serde(default, skip_serializing_if = ...)]`.
  - `SelfApp::Data { version: u16, data: ChatData }`; `accepts`:
    `from != own`.
  - `Synced` (below) in `Chat::synced`; the value `PENDING = u64::MAX`
    marks a local change that is not sent yet.
  - `pub(super) fn apply(state: &mut State, seq: u64, data: &ChatData)`:
    the rules of the spec, "receive".
  - `pub(super) fn apply_waiting(state: &mut State)`: applies the waiting
    records whose chat exists now.
  - `pub(super) fn receive(conn, state, bytes, from, seq: u64)` (the new
    parameter).
  - `MAX_WAITING_DATA: usize = 512` (the oldest goes first).

```rust
pub(super) struct ChatData {
    gid: Blob,
    aliases: Vec<(MemberId, Option<String>)>,
    label: Option<Option<String>>,
    verified: Option<Option<Compared>>,
    checked: Vec<(MemberId, Option<u64>)>,
    read: Option<u64>,
}

pub(super) struct Synced {
    label: u64,
    verified: u64,
    aliases: Vec<(MemberId, u64)>,
    checked: Vec<(MemberId, u64)>,
}
```

- [ ] **Step 1: Write the failing unit tests** in `own_data.rs`, each on a
      `State` with one direct chat and one group:

```rust
#[test]
fn a_later_record_wins() {
    // apply(seq 5, label "a"), apply(seq 9, label "b") -> "b";
    // then apply(seq 7, label "c") -> still "b"
}

#[test]
fn a_pending_local_value_is_kept() {
    // synced.label = PENDING; apply(seq 9, label "x") -> label unchanged
}

#[test]
fn a_mark_for_other_keys_is_dropped() {
    // verified {own: chat.own, peer: other} -> chat.verified stays None;
    // {own: chat.own, peer: chat.peer} -> set; a candidate key -> None
}

#[test]
fn a_check_of_a_member_not_in_the_group_is_dropped() {}

#[test]
fn a_null_removes_an_alias() {}

#[test]
fn a_read_only_grows() {
    // read 9 then read 7 -> read_seq 9
}

#[test]
fn data_for_an_unknown_chat_waits() {
    // apply for gid X -> waiting_data.len() == 1; add chat X;
    // apply_waiting -> applied, waiting empty
}

#[test]
fn a_left_chat_drops_its_waiting_data() {}

#[test]
fn the_waiting_list_keeps_the_newest() {
    // MAX_WAITING_DATA + 1 records -> len == MAX, the first one gone
}
```

Add `(data(), "data")` to `the_new_events_round_trip` in `transfer.rs`.

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-core --lib own_data`. Expected: FAIL (no
      module).

- [ ] **Step 3: Implement** the types and `apply` in `own_data.rs`, the
      `SelfApp::Data` arm in `transfer::receive` (it calls
      `own_data::apply`), the `seq` path from `devices.rs`, and a call of
      `apply_waiting` after the event loop in `devices.rs`. `left` removes
      the waiting records of its `gid`.

- [ ] **Step 4: Run the tests.** `cargo test -q -p im-core --lib own_data`,
      `cargo test -q -p im-core --lib transfer`, and
      `cargo test -q -p im-evidence --test devices_sync`. Expected: PASS.

- [ ] **Step 5: Docs:** the `data` kind in `docs/protocol.md` (fields, the
      seq rule, the read rule, the 16 KiB limit); the module in
      `docs/code-map.md`.

- [ ] **Step 6: Commit** `feat: the self event data and its merge rules`.

### Task 3: a change by the person goes to the other devices

**Files:**

- Modify: `crates/im-core/src/client/own_data.rs` (`queue`)
- Modify: `crates/im-core/src/client/names.rs` (`set_alias`, its doc
  comment)
- Modify: `crates/im-core/src/client.rs` (`rename`, `clear_label`,
  `verify`, `verify_member`)
- Modify: `crates/im-core/src/client/transfer.rs` (`flush_self`,
  `drop_self_event`)
- Modify: `crates/im-core/src/client/state.rs` (the doc comment of
  `aliases`)
- Modify: `docs/storage.md` (aliases, labels, and marks go to the own
  devices; `synced`)
- Test: `crates/im-evidence/tests/devices_sync.rs`; unit tests in
  `own_data.rs`

**Interfaces:**

- Consumes: `ChatData`, `Synced`, `PENDING` (task 2).
- Produces:
  `pub(super) fn queue(state: &mut State, chat: usize, data: ChatData)`:
  pushes `SelfApp::Data` into `own.outbox` and sets the keys of `data` to
  `PENDING`, only when the profile has 2 or more devices (the check of
  `queue_left`).
  `pub(super) fn sent(state: &mut State, data: &ChatData, seq: u64)`: sets
  each key that is `PENDING` to `seq`.
  `pub(super) fn dropped(state: &mut State, data: &ChatData)`: sets each
  `PENDING` key of `data` to 0.
- [ ] **Step 1: Write the failing tests** in `devices_sync.rs`, with
      `link`, `contact`, `group_of`, and `settle` from `common::devices`:

```rust
#[test]
fn an_alias_and_a_label_reach_the_other_device() -> Result<()> {
    // alice sets an alias for bob in a group and renames a direct chat;
    // after settle, phone's snapshot shows the alias and the label.
    // alice removes both; after settle, phone shows neither.
}

#[test]
fn a_verify_reaches_the_other_device() -> Result<()> {
    // alice.verify(a_chat, code); settle; phone's chat has
    // Verification::Verified (the code of the snapshot of phone is the
    // same as on alice).
}

#[test]
fn a_group_check_reaches_the_other_device() -> Result<()> {
    // alice.verify_member(group, bob, code); settle; on phone the member
    // view of bob has verified == true.
}

#[test]
fn two_names_end_as_the_later_one() -> Result<()> {
    // alice.rename(a_chat, "from alice"); phone.rename(p_chat,
    // "from phone") before a sync; settle(&mut [alice, phone, ...]);
    // both labels are equal, and equal to the name of the device that
    // appended last (phone, by the settle order).
}

#[test]
fn a_profile_with_one_device_queues_no_data() -> Result<()> {}
```

unit tests in `own_data.rs`:
`a_local_change_wins_over_an_older_received_one` (queue, then apply seq 5
for the same key: kept; then `sent(.., 8)`, apply seq 7: kept; apply seq 9:
taken) and `a_dropped_record_frees_its_values` (queue, `dropped`, apply seq
3: taken).

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-evidence --test devices_sync reach` and the unit
      names. Expected: FAIL.

- [ ] **Step 3: Implement.** Each setter calls `own_data::queue` in its
      vault transaction, after its own change. `flush_self` calls
      `own_data::sent` with the `seq` of `Reply::Appended` for a `Data`
      event, and the final-refusal path calls `own_data::dropped`; both in
      the transaction that drops the event. The doc comments that say an
      alias "never leaves this device" say now that it goes only to the own
      devices.

- [ ] **Step 4: Run the tests.** The new tests,
      `cargo test -q -p im-evidence --test devices_sync`, and
      `cargo test -q -p im-evidence --test groups alias`. Expected: PASS.

- [ ] **Step 5: Commit** `feat: own names and marks go to the own devices`.

### Task 4: read markers go to the other devices

**Files:**

- Modify: `crates/im-core/src/client/own_data.rs` (`queue_reads`)
- Modify: `crates/im-core/src/client/state.rs` (`Chat::read_told`,
  `Chat::read_at`)
- Modify: `crates/im-core/src/client.rs` (`mark_read` sets `read_at`;
  `flush_reads`)
- Modify: `crates/im-core/src/client/sync.rs` (call `queue_reads` before
  `flush_self`, near line 621)
- Modify: `crates/im-app/src/worker.rs` (`Command::LastChat` and
  `Command::Quit` call `flush_reads`)
- Test: `crates/im-evidence/tests/devices_sync.rs`,
  `crates/im-evidence/tests/sync_cost.rs`, `crates/im-app/src/worker.rs`

**Interfaces:**

- Consumes: `Chat::read_seq`, `mark_read_up_to` (task 1); `queue` (task 3).
- Produces: `READ_QUIET: u64 = 3` (seconds).
  `pub(super) fn queue_reads(state: &mut State, now: u64, all: bool) -> bool`:
  for each chat with `read_seq > read_told` and (`all` or
  `now >= read_at + READ_QUIET`), queue
  `ChatData { read: Some(read_seq), .. }` and set `read_told`; true when it
  queued one (only then the caller saves).
  `pub fn Client::flush_reads(&mut self) -> Result<()>`: queues with
  `all = true` and calls `flush_self`.
- [ ] **Step 1: Write the failing tests** in `devices_sync.rs` (the clock
      moves by `advance_clock` of the test hooks):

```rust
#[test]
fn a_read_reaches_the_other_device() -> Result<()> {
    // bob sends 3 texts; settle; both alice and phone show unread 3.
    // alice.mark_read; advance 3 s; settle; phone shows unread 0.
}

#[test]
fn many_reads_make_one_record() -> Result<()> {
    // 5 x (bob sends, settle, alice.mark_read) within 2 s of clock;
    // advance 3 s; settle; the self log of alice got 1 data record
    // (count the self outbox appends with a test hook, or the log size).
}

#[test]
fn an_older_read_does_not_move_the_marker_back() -> Result<()> {
    // phone reads up to seq 9, alice up to seq 7 (sent later);
    // after settle phone still shows unread 0.
}

#[test]
fn a_read_before_quit_reaches_the_other_device() -> Result<()> {
    // alice.mark_read; alice.flush_reads() at once (no clock advance);
    // settle phone only; phone shows unread 0.
}
```

in `worker.rs`: `last_chat_and_quit_send_the_read_marker` (the commands
call `flush_reads`; a fake or a counter of the test hooks).

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-evidence --test devices_sync read`. Expected:
      FAIL.

- [ ] **Step 3: Implement** `queue_reads` and its call in the sync pass
      (save only when it returns true), `flush_reads`, and the worker
      calls. A profile with one device skips `queue_reads` with no state
      write.

- [ ] **Step 4: Run the tests.** The new tests,
      `cargo test -q -p im-evidence --test sync_cost`, and
      `cargo test -q -p im-app --lib worker`. Expected: PASS;
      `a_quiet_pass_decodes_and_writes_no_state` still counts 0.

- [ ] **Step 5: Commit** `feat: read markers go to the own devices`.

### Task 5: the data of a chat for a new device and after the update

**Files:**

- Modify: `crates/im-core/src/client/transfer.rs` (`ChatOffer`: `aliases`,
  `verified`, `checked`, `read_seq`; `chat_offer`; the two places that set
  `chat.label = offer.label`, near lines 859 and 904)
- Modify: `crates/im-core/src/client/own_data.rs` (`first_sync`)
- Modify: `crates/im-core/src/client/state.rs` (`OwnDevices::data_sent`)
- Modify: `crates/im-core/src/client/sync.rs` (call `first_sync`)
- Modify: `docs/protocol.md` (the new fields of `offer`)
- Test: `crates/im-evidence/tests/devices_sync.rs`; unit tests in
  `own_data.rs`

**Interfaces:**

- Consumes: `apply` (task 2), `queue` (task 3).
- Produces: `ChatOffer` fields with
  `#[serde(default, skip_serializing_if = ...)]`, so that an older device
  reads the offer. the new device applies them with the checks of `apply`
  and seq 0. `pub(super) fn first_sync(state: &mut State) -> bool`: when
  `data_sent` is false and the profile has 2 or more devices, queues one
  `ChatData` for each chat with only the set values (no null) and its
  `read_seq`, splits lists over 16 KiB, sets `data_sent`; true when it
  changed the state. a profile that a link made starts with
  `data_sent = true`.
- [ ] **Step 1: Write the failing tests:**

```rust
#[test]
fn a_new_device_gets_the_data_of_each_chat() -> Result<()> {
    // alice: alias in a group, label, verify, read; then link D3;
    // settle; D3 shows the alias, the label, Verified, unread 0.
}

#[test]
fn the_first_sync_keeps_the_data_of_both_devices() -> Result<()> {
    // alice and phone linked; set data_sent = false on both by a test
    // hook; alice has alias A for bob, phone has alias B for carol;
    // settle; both devices show both aliases.
}

#[test]
fn data_for_a_chat_that_comes_later_is_applied() -> Result<()> {
    // phone makes a chat with dave and renames it before the chat
    // reaches alice; settle; alice shows the label.
}
```

unit test in `own_data.rs`: `a_large_first_sync_splits_into_records` (a
group with 200 aliases of 64 bytes: each queued record is at most 16 KiB of
JSON, and the union of their aliases is all 200).

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-evidence --test devices_sync data`. Expected:
      FAIL.

- [ ] **Step 3: Implement** the offer fields, their apply on the new
      device, and `first_sync` in the sync pass (save only when it returns
      true).

- [ ] **Step 4: Run the tests.** The new tests,
      `cargo test -q -p im-evidence --test devices_sync`,
      `cargo test -q -p im-evidence --test devices`, and
      `cargo test -q -p im-evidence --test sync_cost`. Expected: PASS.

- [ ] **Step 5: Commit** `feat: a new device gets the data of each chat`.

### Task 6: documents and the release mark

**Files:**

- Modify: `docs/threat-model.md` (the own data leaves a device only to the
  own devices; the time of a read record; a stolen linked device; a
  received mark makes no key trusted)
- Modify: `docs/features.md` (the feature, its files and tests),
  `README.md` (current status), `docs/release.md` (scenario 8: auto mark
  from the tests of tasks 3 to 5, with the commit),
  `docs/superpowers/README.md` (the plan link and the state)
- Modify: `docs/backlog.md` (a finding out of this stage, if any)
- Test: markdown check only.
- [ ] **Step 1: Write the documents** by the spec, sections "threat model"
      and "screens".
- [ ] **Step 2: Format and check.** `rumdl fmt` with the command of the
      [markdown rules](../../rules/markdown.md), then `rumdl check` on each
      changed file. Expected: no issues.
- [ ] **Step 3: Commit** `docs: synced data of the own devices`.

### the end of the stage

- [ ] the full workspace, one time:
      `caffeinate -i cargo test -q --workspace 2>&1 | tail -n 30`, then
      `cargo clippy --locked --workspace --all-targets -- -D warnings` and
      `cargo fmt --all --check`.
- [ ] the final review of the branch; residual findings go to
      `docs/backlog.md`.
- [ ] the live check of the owner: scenario 8 on two own devices.
