# device removal residuals, implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** a removal of an own device takes the self log tokens from it, and
a live own device that a removal takes from a chat by mistake gets the chat
back.

**Architecture:** each own device gets the write and manage tokens of the
self log in a new self group record `SelfApp::Tokens`. `remove_device`
saves a rotation next to its commit; the sync rotates the tokens on the
server before it appends the commit, and sends `Tokens` in the new epoch.
bindings come also from `SelfApp::Leaf`; a device that a commit takes from
a chat marks it `Problem::Lost` and sends `SelfApp::Lost`; the primary
moves the chat to it again and keeps a return notice.

**Tech Stack:** Rust, OpenMLS, the `im-core` client, `im-app` state, test
crate `im-evidence`.

**Spec:** [design](../specs/2026-12-04-removal-residuals-design.md)

## Global Constraints

- branch `feat/removal-residuals`, from `master`.
- no change of the server and of the wire types of `im-wire`.
- the read token of the self log does not change.
- each new state field has `#[serde(default)]`; a profile of before opens
  with no schema step (`PROFILE_SCHEMA` stays 1; the samples test shows
  it).
- a record of a newer kind is skipped by an older device: new `SelfApp`
  variants go at the end of the enum.
- the return asks for no password; the removal asks for it, as today.
- the lost text: "This device was taken from this chat. It comes back when
  your main device is online."
- the return notice: "NAME is back in CHAT: a removal took it from the chat
  by mistake."
- tests: run one test by name while you write; before each commit the tests
  that the task adds or changes and the unit tests of each changed module
  (AGENTS.md, "tests"). no full workspace run per task.
- documents: Simplified Technical English, format each changed markdown
  file with `rumdl` (line length 75, see docs/rules/markdown.md).

## Review Focus

1. a stale `Tokens` record in the own outbox, sent after a newer rotation,
   must not give the other devices old tokens: taking a `Tokens` record
   drops each `Tokens` record that waits in the own outbox (task 2 test
   `a_newer_tokens_record_drops_a_waiting_one`).
2. a self log append that the server refuses with `Unauthorized` must not
   drop the record: it waits for the new tokens (task 3 test
   `a_staying_device_appends_after_the_rotation`).
3. a removed device must not get the chat back: the primary takes `Lost`
   only from a device in its current device list (task 6 test
   `a_removed_device_is_not_brought_back`).
4. a non-primary device that has no manage token yet still removes a
   device, with no rotation (task 3 test
   `a_device_with_no_manage_token_removes_with_no_rotation`).
5. a lost chat keeps its messages after the return (task 6 test
   `a_lost_device_gets_the_group_back_with_its_history`).

## decisions of this plan that differ from the design

- the manage token reaches a new device by `SelfApp::Tokens` after the
  link, not in the link reply: the reply has a fixed binary form
  (`group/link_code.rs`), and one record covers both the old and the new
  devices.
- no binding from `SelfApp::Root`: `ChatOffer` has no leaf of the maker,
  and the maker sends `Leaves` after it makes a chat. the repair (task 6)
  covers the rest.
- no vault schema step: the new fields default, as the fields of stages 3b
  and 3c did.

## files

- `crates/im-core/src/client/state.rs`: new fields of `OwnDevices`
  (`rotation`, `tokens_told`, `returned`), `Problem::Lost`.
- `crates/im-core/src/client/transfer.rs`: `SelfApp::Tokens`,
  `SelfApp::Lost`, `accepts`, `receive`, `leaf_made`, `offered`,
  `welcomed`, `flush_self`.
- `crates/im-core/src/client/devices.rs`: `remove_device`, `sync_self`, new
  `rotate_self`, `give_tokens`.
- `crates/im-core/src/chat_crypto/mod.rs` (`open_devices`),
  `crates/im-core/src/chat_crypto/group.rs` (`open_group`): a commit that
  removes the own leaf gives `SelfRemoved`.
- `crates/im-core/src/client/sync.rs` or the caller of the two functions
  above: mark the chat lost.
- `crates/im-core/src/client.rs`: `Snapshot::returns`, test hooks.
- `crates/im-app/src/state.rs`: the return notice.
- tests: `crates/im-evidence/tests/devices.rs`,
  `crates/im-app/tests/state.rs`, unit tests in `transfer.rs`.

---

### Task 1: bindings from the leaf records

**Files:**

- Modify: `crates/im-core/src/client/transfer.rs` (`accepts`, `receive`,
  `leaf_made`)
- Modify: `crates/im-core/src/client.rs` (test hooks)
- Test: `crates/im-evidence/tests/devices.rs`

**Interfaces:**

- Produces: test hook `Client::hold_leaves(&mut self, hold: bool)`
  (`#[cfg(feature = "test-hooks")]`): while set, `tell_leaves` sends
  nothing. used again in tasks 5 and 6.
- Produces: test hook `Client::forget_bindings(&mut self) -> Result<()>`:
  clears `OwnDevices::bindings`. used in tasks 5 and 6.

- [ ] **Step 1: write the failing test**

```rust
#[test]
fn a_leaf_record_keeps_a_device_that_sent_no_leaves() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut bob, _, direct) = fixture.pair()?;
    first.set_link_pause(Duration::ZERO);
    let mut phone = fixture.client("d2")?;
    link(&mut first, &mut phone, &mut [&mut bob], "Phone")?;
    let mut laptop = fixture.client("d3")?;
    laptop.hold_leaves(true);
    link(&mut first, &mut laptop, &mut [&mut phone, &mut bob], "Laptop")?;
    for _ in 0..3 {
        settle(&mut [&mut first, &mut phone, &mut laptop, &mut bob])?;
    }
    assert_eq!(bob.leaf_count(&direct)?, 4);
    let leaf = primary_leaf(&phone)?;
    phone.remove_device(&leaf, PASSWORD)?;
    for _ in 0..4 {
        settle(&mut [&mut phone, &mut first, &mut laptop, &mut bob])?;
    }
    // the first device went; the laptop stays in the direct chat
    assert_eq!(bob.leaf_count(&direct)?, 3);
    Ok(())
}
```

`primary_leaf(client: &Client) -> Result<MemberId>` is the leaf of the
device with `primary == true` in the snapshot (as in
`a_device_removes_the_primary_and_becomes_primary`); write it next to
`leaf_of`, and use it in that test too.

- [ ] **Step 2: run it, expect FAIL** (count 2: the laptop went too)

Run: `cargo test -q -p im-evidence --test devices a_leaf_record_keeps`

- [ ] **Step 3: implement**

in `accepts`, `SelfApp::Leaf` is taken by each device from another own
device (`from != own`); `SelfApp::Package` keeps its rule. in `receive`,
`SelfApp::Leaf` first adds `Binding { device: from, gid, leaf }` (no copy
if the same binding is there), then calls `leaf_made` only when this device
is the primary. `told_leaves` stays the full replace.

- [ ] **Step 4: run the test and `cargo test -q -p im-core --lib transfer`,
  expect PASS**

- [ ] **Step 5: commit**
      `feat: bindings from the leaf records of a transfer`

### Task 2: the tokens record

**Files:**

- Modify: `crates/im-core/src/client/state.rs`
  (`OwnDevices::tokens_told: Vec<MemberId>`, default)
- Modify: `crates/im-core/src/client/transfer.rs` (`SelfApp::Tokens`,
  `accepts`, `receive`)
- Modify: `crates/im-core/src/client/devices.rs` (`give_tokens`, called in
  `sync_self`)
- Modify: `crates/im-core/src/client.rs` (test hook)
- Test: `crates/im-evidence/tests/devices.rs`, unit test in `transfer.rs`

**Interfaces:**

- Produces:
  `SelfApp::Tokens { version: u16, write: Token, manage: Token }`, the last
  variant of the enum.
- Produces: `fn give_tokens(state: &mut State)` in `devices.rs`: on the
  primary with `manage` set, when a listed device other than itself is not
  in `tokens_told`, push one `Tokens` with the current write and manage
  tokens and set `tokens_told` to the listed devices.
- Produces:
  `fn took_tokens(state: &mut State, write: Token, manage: Token)` in
  `transfer.rs`: sets `own.log.write` and `own.manage`, and removes each
  `SelfApp::Tokens` from `own.outbox`.
- Produces: test hook
  `Client::self_tokens(&mut self) -> Result<(LogId, Token, Option<Token>)>`:
  the self log, its write token, the manage token.

- [ ] **Step 1: write the failing tests**

```rust
#[test]
fn each_device_gets_the_manage_token_of_the_self_log() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    settle(&mut [&mut first, &mut phone, &mut laptop])?;
    let (_, write, manage) = first.self_tokens()?;
    assert!(manage.is_some());
    for device in [&mut phone, &mut laptop] {
        assert_eq!(device.self_tokens()?.1, write);
        assert_eq!(device.self_tokens()?.2, manage);
    }
    Ok(())
}
```

unit test in `transfer.rs` `a_newer_tokens_record_drops_a_waiting_one`: a
state with one `Tokens` in `own.outbox`; `took_tokens` with other tokens;
assert the outbox has no `Tokens` and `own.manage` is the new one.

- [ ] **Step 2: run them, expect FAIL**

- [ ] **Step 3: implement** the variant, `accepts` (`from != own`), the
  `receive` arm (`took_tokens`), `give_tokens` in `sync_self` after the
  self log read.

- [ ] **Step 4: run both tests, the `devices` tests `a_device_links_*`, and
      `cargo test -q -p im-core --lib transfer`, expect PASS**

- [ ] **Step 5: commit** `feat: each own device holds the self log tokens`

### Task 3: the rotation at a removal

**Files:**

- Modify: `crates/im-core/src/client/state.rs`
  (`OwnDevices::rotation: Option<Rotation>`, default)
- Modify: `crates/im-core/src/client/devices.rs` (`remove_device`,
  `sync_self`, new `rotate_self`)
- Modify: `crates/im-core/src/client/transfer.rs` (`flush_self`)
- Modify: `crates/im-core/src/client.rs` (test hook)
- Test: `crates/im-evidence/tests/devices.rs`

**Interfaces:**

- Consumes: `SelfApp::Tokens`, `took_tokens`, `self_tokens` (task 2);
  `Rotation` and the two-step rule of `rotate` in `client/group.rs`.
- Produces: `fn rotate_self(&mut self) -> Result<()>` in `devices.rs`.
- Produces: test hook
  `Client::stop_after_self_rotation(&mut self, stop: bool)`: `sync_self`
  returns an error right after `rotate_self`.

- [ ] **Step 1: write the failing tests**

- `a_removal_rotates_the_self_log_tokens`: three devices; keep
  `first.self_tokens()`; the phone removes the first device (the primary);
  settle four times; an `Append` with the kept write token (`old_append`)
  and a `RotateTokens` with the kept manage token both get
  `ServiceError(Code::Unauthorized)`; phone and laptop have equal
  `self_tokens()` and they differ from the kept ones.
- `a_staying_device_appends_after_the_rotation`: three devices; the phone
  removes the first device while the laptop does not sync; the laptop then
  saves a note (as in `saved.rs` tests) before its first sync, and settles;
  the phone sees the note.
- `a_rotation_goes_on_after_a_restart`: the phone removes the first device
  with `stop_after_self_rotation(true)`; `phone.sync()` fails; reopen `d2`;
  settle; same checks as the first test.
- `a_device_with_no_manage_token_removes_with_no_rotation`: link the
  laptop, remove its manage token with a test hook before its first
  `Tokens` (or hold the primary's `give_tokens`); the laptop removes the
  phone; the removal ends (the phone sees `removed`), and the self log
  tokens did not change.
- keep `two_removals_at_the_same_time_end_with_one` and add: the two
  staying devices end with equal `self_tokens()`.

- [ ] **Step 2: run them, expect FAIL**

- [ ] **Step 3: implement**

- `remove_device`: when `own.manage` is set, save
  `own.rotation = Some(Rotation { write: token()?, manage: token()?, old_manage })`
  in the same transaction as the commit.
- `rotate_self`, called in `sync_self` before `append_self_commit`, only
  while `own.pending` has no `seq`: `RotateTokens` with the old manage
  token, then with the new one, as `rotate` in `group.rs` (same read hash).
  on success: set `own.log.write`, `own.manage`, clear `own.rotation`, push
  `SelfApp::Tokens` with the new tokens (it is sealed after the commit
  merged: `flush_self` waits for the pending commit). when both are
  refused: clear the MLS pending commit, `pending`, `rotation`, `removing`,
  and `sweep`, as a refused append does today.
- `flush_self`: `Code::Unauthorized` keeps the event and stops the flush
  (the tokens come later); other final refusals drop it, as today.

- [ ] **Step 4: run the new tests and each `devices` test whose name has
  `remov`, expect PASS**

- [ ] **Step 5: commit** `feat: a removal rotates the self log tokens`

### Task 4: a device sees that a commit took it from a chat

**Files:**

- Modify: `crates/im-core/src/chat_crypto/mod.rs` (`open_devices`, a new
  error type `SelfRemoved`)
- Modify: `crates/im-core/src/chat_crypto/group.rs` (`open_group`: check
  `staged.self_removed()` before the merge)
- Modify: `crates/im-core/src/client/state.rs` (`Problem::Lost` and its
  text)
- Modify: the caller that handles the errors of these two functions in
  `crates/im-core/src/client/` (find it with
  `rg -n 'open_devices|open_group' crates/im-core/src/client`)
- Modify: `crates/im-core/src/client/transfer.rs`
  (`SelfApp::Lost { version: u16, gid: Blob }`, after `Tokens`)
- Test: `crates/im-evidence/tests/devices.rs`

**Interfaces:**

- Produces: `pub(crate) struct SelfRemoved;` (an error, as `PendingEpoch`
  is) from `open_devices` and `open_group` when the commit removes the own
  leaf. the group stays in its epoch: no merge.
- Produces: `Problem::Lost`, last variant; its text is the lost text of the
  global constraints. a lost chat sends nothing and commits nothing.
- Produces: `SelfApp::Lost`, pushed once per lost chat.

- [ ] **Step 1: write a test that shows today's behaviour first**

`a_device_taken_from_a_chat_marks_it_lost`: `chats_and_devices`; the laptop
holds its leaves before the link (task 1 hook) and the phone calls
`forget_bindings` before it removes the first device; settle four times;
the laptop's direct chat with bob and its group show
`problem == Some(Problem::Lost)`, and their messages are still there. run
it once before the code change and write in the task report what the laptop
showed (the design asks the builder to confirm the behaviour of a group).

- [ ] **Step 2: implement** the error, the check in both functions, and in
      the caller: when the own device is in `own.devices`, set
      `Problem::Lost`, stop the send of this chat, and push
      `SelfApp::Lost`; when it is not (a removed device), keep the
      behaviour of today.

- [ ] **Step 3: run the test and
      `cargo test -q -p im-core --lib chat_crypto`, expect PASS**

- [ ] **Step 4: commit**
      `feat: a device sees that a removal took it from a chat`

### Task 5: the return into the chat

**Files:**

- Modify: `crates/im-core/src/client/transfer.rs` (`accepts`, `receive`,
  `offered`, `welcomed`)
- Modify: `crates/im-core/src/client/state.rs`
  (`OwnDevices::returned: Vec<Returned>`, default;
  `struct Returned { device: MemberId, gid: Vec<u8>, at: u64 }`)
- Test: `crates/im-evidence/tests/devices.rs`

**Interfaces:**

- Consumes: `SelfApp::Lost`, `Problem::Lost` (task 4), `Transfer`,
  `Step::Waiting`.
- Produces: `OwnDevices::returned`, at most 20 entries, the oldest go
  first. task 6 shows them.

- [ ] **Step 1: write the failing tests**

- `a_lost_device_gets_the_group_back_with_its_history`: as the task 4 test,
  plus a message in the group before the removal; after settle (six
  rounds), the laptop's group has no problem, has the old message, and the
  laptop sends a new message that bob reads.
- `a_lost_device_gets_the_direct_chat_back_with_its_history`: the same for
  the direct chat with bob.
- `a_removed_device_is_not_brought_back`: the phone removes the laptop;
  settle; the first device has no `Transfer` and no `Returned` for the
  laptop (a test hook `Client::returned_count(&mut self) -> Result<usize>`
  and the transfer views in the snapshot).

- [ ] **Step 2: run them, expect FAIL**

- [ ] **Step 3: implement**

- `accepts`: `SelfApp::Lost` only on the primary, from another device.
- `receive`, `Lost`: when `from` is in `own.devices` and this device holds
  the root of the chat (`load_signer(conn, &chat.own)` works): remove the
  old `Transfer` of this chat and device, push a new one as `start` does,
  and push a `Returned` with the current time. else do nothing.
- `offered`: a chat that exists with `Problem::Lost` takes the offer, as a
  new chat does.
- `welcomed`: for a chat that exists with `Problem::Lost`, delete its old
  MLS group from the store first (the gid is the same), join, and move into
  the old chat record the new group fields (leaf, log tokens, manage, group
  state); keep its messages, own data, and place; clear the problem. add no
  moved line.

- [ ] **Step 4: run the three tests, the `devices` tests with `joins` and
      `transfer` in the name, and
      `cargo test -q -p im-core --lib transfer`, expect PASS**

- [ ] **Step 5: commit**
      `feat: the primary brings a lost device back into a chat`

### Task 6: the return notice

**Files:**

- Modify: `crates/im-core/src/client.rs`
  (`Snapshot::returns: Vec<ReturnView>`,
  `pub struct ReturnView { pub device: String, pub chat: String, pub at: u64 }`)
- Modify: `crates/im-app/src/state.rs` (show each new return once)
- Test: `crates/im-app/tests/state.rs`, and one line in the task 5 group
  test

**Interfaces:**

- Consumes: `OwnDevices::returned` (task 5).
- Produces: the notice text of the global constraints, with the device name
  and the chat label. `tnom` and `tnom-gui` show it as they show the
  removed notice; iOS takes it at its next merge of `master`.

- [ ] **Step 1: write the failing tests**

- im-app: `the_return_notice_shows`: a snapshot with one
  `ReturnView { device: "Laptop", chat: "Team", at: 5 }`; the main notice
  contains "Laptop is back in Team"; a second update with the same entry
  shows no new notice.
- in `a_lost_device_gets_the_group_back_with_its_history`: the first
  device's snapshot `returns` has one entry with the device "Laptop".

- [ ] **Step 2: run them, expect FAIL**

- [ ] **Step 3: implement** `ReturnView` from `returned` (the device name
  from the device list, the chat label); in `im-app`, keep the largest
  `at` seen and show a notice for each newer entry.

- [ ] **Step 4: run the two tests and
      `cargo test -q -p im-app --test state remov`, expect PASS**

- [ ] **Step 5: commit** `feat: a notice of each return into a chat`

### Task 7: documents

**Files:** `docs/model.md`, `docs/protocol.md`, `docs/threat-model.md`,
`docs/architecture.md`, `docs/features.md`, `README.md`, `docs/backlog.md`,
`docs/superpowers/README.md`, `docs/release.md` only if a scenario mark
changes.

- [ ] **Step 1:** model.md: the row of `remove_device` (the rotation, no
      more "does not come back"), a new row "return to a chat";
      protocol.md: `SelfApp::Tokens`, `SelfApp::Lost`; threat-model.md:
      each own device holds the self log manage token, and the race of a
      stolen device; architecture.md: the `rotate_self` and `give_tokens`
      steps of the self sync; features.md: the new tests under "devices";
      README.md: the removal paragraph of "current status" (the self log
      rotates; a lost chat comes back); backlog: remove the two closed
      residuals, add "a self log that a removed device took needs a new
      self log" and "a binding from `SelfApp::Root`"; plans README: the row
      of this stage.
- [ ] **Step 2:** format each file with `rumdl`, check links with `rg`.
- [ ] **Step 3: commit** `docs: device removal residuals`

### Stage end

- [ ] `caffeinate -i cargo test -q --workspace 2>&1 | tail -n 30`, then
  `cargo clippy --locked --workspace --all-targets -- -D warnings` and
  `cargo fmt --all --check`.
- [ ] `cargo test -q -p im-evidence --test samples` (the old profile opens
      with the new fields).
- [ ] final review of the branch; the owner merges.
