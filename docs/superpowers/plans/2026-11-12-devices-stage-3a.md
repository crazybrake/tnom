# more devices, stage 3a: chats from any device implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task.
> Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** each chat of a person reaches all own devices, on whichever
device it starts. a device that is not the primary gives the root of
its new chats to the primary and then erases it. a chat delete or a
leave on one device is the act of the person on all devices.

**Architecture:** the stage 2 transfer queue in `client/transfer.rs`
gets two more sources: a chat that the primary makes after a link,
and a chat that another device makes (the "adopt" flow in a new file
`client/adopt.rs`). four new self group events carry the root, the
key package of the primary, the confirmation, and a leave.
`chat_crypto` gets an update commit that changes the signature key of
the own leaf (`rekey_leaf`, by openmls `self_update_with_new_signer`).

**Tech Stack:** Rust, openmls 0.9.2, `ed25519-dalek`, serde, rusqlite.

**Spec:** `docs/superpowers/specs/2026-11-10-multi-device-design.md`,
sections 1, 5, 8; stage 3a of section 10.

## global constraints

- lines at most 75 characters; comment blocks at most 3 lines.
- Simplified Technical English in code comments, docs, and UI text.
- the GUI is the main client; the terminal is a second client of the
  same `im-app` layer. each visible change works in both.
- self group events: JSON with `kind` and `version: 1`
  (`EVENT_VERSION`); an older build skips an unknown kind.
- at most 5 devices in the self group, 5 leaves per root in a chat.
- the pause between two adds of the primary stays random, 5 to 60 s.
  the add of the primary by the device that made the chat has no
  pause: it is one add, not a series.
- test one crate: `cargo test -q -p CRATE 2>&1 | tail -n 30`.
- `im-evidence` turns on the `test-hooks` feature of `im-core`
  itself; a new hook goes under `#[cfg(feature = "test-hooks")]`.

## decisions made in this plan

the owner approved the split and the first two items on 2026-11-12;
the spec has them in section 10.

- the device that made a chat (the maker) adds the primary to it,
  because only a member can commit an add. the primary signs its own
  link with the root that it got. the primary then brings the other
  devices by the stage 2 flow; it skips the maker.
- after the primary confirms, the maker changes the signature key of
  its own leaf to a new key with a link to the root, in one update
  commit with no proposals, and erases the root after the merge. a
  person stays in the chat while any leaf of its root is there.
- the root goes to the primary inside the self group, so each own
  device can read it. all of them passed the SAS; stage 6 names this
  in `docs/threat-model.md`.
- a chat that the primary makes after a link gets transfers for each
  other device at the next sync, when it is ready.
- leave as a person: the leaving device appends one Remove proposal
  for each own leaf in the chat, then the self event `left`, then
  deletes the chat. a Remove proposal from any leaf of the same root
  counts as an own proposal in the rules. each other own device hides
  the chat at `left`, proposes its own leave in each new epoch while
  its leaf stays, and deletes the chat when its leaf is gone. a
  direct chat: the leaving device sends `App::Left` as now; the other
  devices delete the chat at `left` with no record.
- two stage 2 follow-ups block this stage, so task 1 fixes them: an
  add that the service refuses for good, and a transfer of a closed
  chat.
- names, verified marks, read markers: stage 3b. saved messages and
  history: stage 3c. the D2 chat stays Unverified until 3b.

## review focus

- the primary is offline when the maker makes a chat: the `root`
  event waits in the self outbox, the maker keeps the root and sends
  in the chat. task 5 test `a_root_waits_for_an_offline_primary`.
- the maker deletes the chat before the primary joined: the primary
  drops its arrival and the root, and makes no leaf. task 7 test
  `a_chat_left_before_the_adopt_ends_the_adopt`.
- a peer commits in the same epoch as the rekey: the maker loses the
  race, keeps the root, and makes the rekey again. task 6 test
  `a_lost_rekey_is_made_again`.
- the maker stops after the rekey append and before the merge: after
  a new open the root is still there until the merge. task 6 test
  `a_restart_before_the_rekey_merge_keeps_the_root`.
- a manager commits only a part of the Remove proposals of a leave:
  the other own device proposes again in the next epoch and the
  person is gone at the end. task 7 test
  `a_partial_leave_commit_ends_with_the_person_gone`.

---

### Task 1: transfer queue repairs

**Files:**
- Modify: `crates/im-core/src/client/transfer.rs` (`advance`,
  `commit_add`, `commit_group_add`)
- Modify: `crates/im-core/src/client/group.rs:465-494` (the refusal
  of a pending commit)
- Test: `crates/im-evidence/tests/devices.rs`
- Modify: `docs/backlog.md`, section "devices stage 2 follow-ups"

**Interfaces:**
- Produces: a transfer leaves `Step::Committing` when its commit is
  refused for good; a closed chat (`Stage::Closed` or removed) ends
  its transfers.

- [ ] **Step 1: write the failing tests**

```rust
#[test]
fn a_refused_add_does_not_block_other_transfers() -> Result<()>
// alice has bob and carol chats, links phone; a test hook makes the
// service refuse the first add for good (Code::Forbidden).
// after settle: phone is in the carol chat; the bob transfer is
// not Committing (snapshot.transfers does not list it as Soon).

#[test]
fn a_closed_chat_ends_its_transfer() -> Result<()>
// alice and bob, bob uses an old client (Client::make_old_leaves);
// alice links phone: the chat waits (OldPeer). bob deletes the
// chat; after settle alice's snapshot.transfers is empty.
```

- [ ] **Step 2: run them; both fail**

Run: `cargo test -q -p im-evidence --test
devices refused_add closed_chat 2>&1 | tail -n 30`
Expected: FAIL.

- [ ] **Step 3: implement**

a final refusal (`ServiceError` other than `Unavailable` or `Quota`)
of a device-add pending commit clears `pending_commit` and sets the
transfer to `Step::Done` with `package = None`. in `advance`, retain
only transfers whose chat exists and is not `Stage::Closed`. if no
service code exists for the hook, add
`Client::refuse_next_append(code: Code)` under `test-hooks`.

- [ ] **Step 4: run the tests of the crate; they pass**

Run: `cargo test -q -p im-evidence --test
devices 2>&1 | tail -n 30`

- [ ] **Step 5: remove the two items from the backlog and commit**

```bash
git commit -am "fix: end a transfer of a refused add or a closed chat"
```

### Task 2: new chats of the primary reach the other devices

**Files:**
- Modify: `crates/im-core/src/client/transfer.rs` (`start`,
  `Client::advance_transfers`)
- Modify: `crates/im-core/src/client/state.rs` (`Chat`)
- Create: `crates/im-evidence/tests/common/devices.rs` (move `link`,
  `settle`, `texts`, `events`, `contact`, `group_of`, `only_chat`
  from `devices.rs`)
- Create: `crates/im-evidence/tests/devices_sync.rs`

**Interfaces:**
- Produces: `Chat::maker: Option<MemberId>` (serde default None): the
  self leaf of the own device that made the chat, on the primary
  only. `start(state: &mut State, devices: &[MemberId])` skips a
  device equal to `chat.maker`.
- Produces: `advance_transfers` calls `start` with each device of the
  self list except the primary at each sync, before `advance`.

- [ ] **Step 1: write the failing tests in `devices_sync.rs`**

```rust
#[test]
fn a_chat_made_after_the_link_reaches_the_device() -> Result<()>
// alice links phone, then makes a direct chat with bob. after
// settle: phone has the chat; bob's text shows on alice and phone;
// phone's text shows on bob as incoming and on alice as outgoing.

#[test]
fn a_group_made_after_the_link_reaches_the_device() -> Result<()>
// alice links phone, makes a group, invites bob. after settle:
// phone has the group with 2 persons; texts as above.
```

- [ ] **Step 2: run; both fail**

Run: `cargo test -q -p im-evidence --test
devices_sync 2>&1 | tail -n 30`

- [ ] **Step 3: implement as in the Interfaces block**

`start` already skips a known (gid, device) pair, so a call at each
sync adds only new chats. `advance_transfers` must not return early
when the self list has more than one device.

- [ ] **Step 4: run `devices` and `devices_sync`; all pass**

- [ ] **Step 5: commit**

```bash
git commit -m "feat: bring a chat made after a link to the devices"
```

### Task 3: the self group events of stage 3a

**Files:**
- Modify: `crates/im-core/src/client/transfer.rs` (`SelfApp`,
  `accepts`, `receive`, unit tests)

**Interfaces:**
- Produces, new `SelfApp` variants (serde `snake_case` kinds):
  - `Root { version: u16, chat: Box<ChatOffer>, secret: Blob }`, from
    a device that is not the primary to the primary. `secret` is the
    raw private key of the root signer.
  - `Adopt { version: u16, to: MemberId, gid: Blob, package: Blob }`,
    from the primary to the maker: the key package of the primary for
    the chat, with its own link.
  - `Rooted { version: u16, to: MemberId, gid: Blob }`, from the
    primary to the maker: the primary joined and holds the root.
  - `Left { version: u16, gid: Blob }`, from any own device.
- Produces: `accepts` rules: `Root` only when `own == primary` and
  `from != primary`; `Adopt` and `Rooted` only when `from == primary`,
  `to == own`, `own != primary`; `Left` when `from != own`. `Welcome`
  is also taken by the primary from a non-primary device when it has
  an `Arrival` for that gid with `maker == from` (checked in
  `welcomed`, task 5).
- the `secret` field is `Zeroizing` in memory and never in a log
  line; `Root` is not `Debug`.

- [ ] **Step 1: write the failing unit tests**

```rust
#[test] fn only_the_primary_takes_a_root()
// accepts(Root, from=device, own=primary) true; from=primary false;
// own=device false.
#[test] fn only_the_maker_takes_an_adopt_and_a_confirm()
#[test] fn a_left_from_the_own_leaf_is_skipped()
#[test] fn the_new_events_round_trip()
// serde_json of each variant parses back; "kind" is "root", "adopt",
// "rooted", "left".
```

- [ ] **Step 2: run; they fail**

Run: `cargo test -q -p im-core transfer:: 2>&1 | tail -n 30`

- [ ] **Step 3: implement the variants, `version()`, and `accepts`;
  `receive` maps the new kinds to functions that task 5 and task 7
  write; until then they return `Ok(())`**

- [ ] **Step 4: run; they pass**

- [ ] **Step 5: commit**

```bash
git commit -m "feat: add the root, adopt, rooted, and left events"
```

### Task 4: a new signature key for the own leaf

**Files:**
- Modify: `crates/im-core/src/chat_crypto/mod.rs` (new
  `rekey_leaf`, `is_rekey`, and the check in the commit open path
  next to `capabilities_only`)
- Modify: `crates/im-core/src/chat_crypto/group.rs` (the same check
  for groups)
- Test: unit tests in `crates/im-core/src/chat_crypto/mod.rs`

**Interfaces:**
- Produces: `pub(crate) fn rekey_leaf(conn: &Connection, gid: &[u8],
  signer: &SignatureKeyPair, root: &SignatureKeyPair) ->
  Result<(Vec<u8>, MemberId)>`: makes a new identity (`new_identity`),
  signs its link with `root` (`sign_link`), and stages a commit with
  no proposals and an update path leaf with the new signature key,
  the new credential, the link in `im.device.v1`, and the same other
  extensions and capabilities. returns the commit and the new leaf.
- Produces: `pub(super) fn is_rekey(old: &LeafNode, staged:
  &StagedCommit, gid: &[u8]) -> bool`: no proposals, the path leaf
  has another signature key, and `root_of(path leaf) == root_of(old)`.
- a rekey is accepted from each person in both rule sets; any other
  change of a leaf signature key is refused, as now.

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn a_root_leaf_rekeys_to_a_bound_key_in_a_direct_chat()
// alice and bob; alice rekeys; bob merges; root_of(new leaf) is
// alice's root; bob's roster has 2 persons; a text from the new
// leaf opens on bob with sender = alice's root.
#[test] fn a_root_leaf_rekeys_to_a_bound_key_in_a_group()
#[test] fn a_rekey_to_a_foreign_root_is_refused()
// the link is signed by another key: bob refuses the commit.
#[test] fn a_rekey_with_a_proposal_is_refused()
#[test] fn a_bound_leaf_can_rekey_again()
// the second rekey from a bound leaf to another bound leaf merges.
```

- [ ] **Step 2: run; they fail**

Run: `cargo test -q -p im-core chat_crypto:: 2>&1 | tail -n 30`

- [ ] **Step 3: implement with
  `MlsGroup::self_update_with_new_signer`**

the device change of a rekey is one `DeviceChange` added and one
removed for the same root, so `rules::devices` accepts it with no
change. check that the verification code of a direct chat keeps its
two roots.

- [ ] **Step 4: run the tests of `im-core`; they pass**

Run: `cargo test -q -p im-core 2>&1 | tail -n 30`

- [ ] **Step 5: commit**

```bash
git commit -m "feat: change the signature key of the own leaf"
```

### Task 5: the maker adds the primary (adopt)

**Files:**
- Create: `crates/im-core/src/client/adopt.rs`
- Modify: `crates/im-core/src/client/state.rs` (`OwnDevices`,
  `Arrival`)
- Modify: `crates/im-core/src/client/transfer.rs` (`welcomed`,
  `join_direct`, `join_group_chat`, `commit_add`,
  `commit_group_add` become `pub(super)`)
- Modify: `crates/im-core/src/client/devices.rs` (`sync_self` calls
  `advance_adopts`)
- Test: `crates/im-evidence/tests/devices_sync.rs`

**Interfaces:**
- Consumes: task 3 events; `offer_of`, `commit_add`,
  `commit_group_add`, `join_direct`, `join_group_chat` from
  `transfer.rs`.
- Produces: `OwnDevices::adopts: Vec<Adopt>` (serde default) on the
  maker: `struct Adopt { gid: Vec<u8>, step: AdoptStep, package:
  Option<Blob> }`, `enum AdoptStep { RootSent, Committing, Welcomed,
  Rekeying, Done }`.
- Produces: `Arrival::maker: Option<MemberId>` (serde default): on
  the primary, the self leaf that sent the `Root`.
- Produces: `pub(super) fn queue_roots(state: &mut State)`: on a
  device that is not the primary, for each ready transferable chat
  with `chat.leaf == None` and no `Adopt`, push `Root` (from
  `offer_of` plus the root secret) and an `Adopt` in `RootSent`.
- Produces: on the primary, `rooted_offer(conn, state, from, chat,
  secret)`: stores the root signer in the vault, makes its leaf,
  signs its own link with the root, makes the key package, pushes
  an `Arrival` with `maker = Some(from)` and the event `Adopt`.
- Produces: on the maker, at `Adopt`: the add commit by
  `commit_add` or `commit_group_add`, with no pause; at its merge the
  `Welcome` goes to the primary (the stage 2 `merged` path). on the
  primary, at the join: `Chat::maker = Some(from)`, then `Rooted`.

- [ ] **Step 1: write the failing tests**

```rust
#[test]
fn a_chat_made_on_the_second_device_reaches_the_primary()
    -> Result<()>
// alice links phone; phone makes a contact code, bob joins. after
// settle: alice has the chat; texts of bob, phone, and alice show on
// the other two; alice's and phone's texts are outgoing on both.

#[test]
fn a_group_joined_on_the_second_device_reaches_the_primary()
    -> Result<()>
// bob makes a group and an invitation; phone joins by it. after
// settle: alice has the group; bob sees one person with 2 devices.

#[test]
fn a_third_device_gets_a_chat_of_the_second() -> Result<()>
// alice links phone and tablet; phone makes a chat with bob. after
// settle: tablet has the chat; alice made no offer to phone (the
// maker) for it.

#[test]
fn a_root_waits_for_an_offline_primary() -> Result<()>
// phone makes a chat while alice does not sync; phone and bob
// exchange texts; then alice syncs: she joins and sees new texts.

#[test]
fn a_root_from_the_primary_is_ignored() -> Result<()>
// a forged Root from alice to phone (forge_self_events pattern):
// phone makes no Adopt and keeps the chat as before.
```

- [ ] **Step 2: run; they fail**

Run: `cargo test -q -p im-evidence --test
devices_sync 2>&1 | tail -n 30`

- [ ] **Step 3: implement as in the Interfaces block**

the primary accepts a `Welcome` from a non-primary device only for an
`Arrival` with `maker == Some(from)`. a chat on the maker is busy
while its `Adopt` is `Committing`, as a stage 2 add is.

- [ ] **Step 4: run `devices` and `devices_sync`; all pass**

- [ ] **Step 5: commit**

```bash
git commit -m "feat: a device brings its new chat to the primary"
```

### Task 6: the maker erases the root

**Files:**
- Modify: `crates/im-core/src/client/adopt.rs`
- Modify: `crates/im-core/src/client/sync.rs` and `client/group.rs`
  (merge of the own pending commit: a rekey kind)
- Modify: `crates/im-core/src/group/identity.rs` (new
  `forget_signer`)
- Modify: `crates/im-core/src/client.rs` (test hook)
- Test: `crates/im-evidence/tests/devices_sync.rs`

**Interfaces:**
- Consumes: `rekey_leaf` (task 4); `AdoptStep` (task 5).
- Produces: `pub fn forget_signer(conn: &Connection, member:
  &MemberId) -> Result<()>` (openmls `SignatureKeyPair::delete`).
- Produces: `PendingCommit::rekey: Option<MemberId>` (serde default):
  the new leaf. at the merge: `chat.leaf = Some(new)`,
  `forget_signer(root)`, `Adopt` to `Done`. a lost rekey goes back to
  `Welcomed` and is made again at the next sync.
- Produces: `#[cfg(feature = "test-hooks")] pub fn holds_root(&mut
  self, id: &str) -> Result<bool>` on `Client`: the vault has the
  signer of `chat.own`.

- [ ] **Step 1: write the failing tests**

```rust
#[test]
fn the_maker_erases_the_root_after_the_confirm() -> Result<()>
// after the adopt of task 5: phone.holds_root == false,
// alice.holds_root == true; texts still go both ways for all three.

#[test]
fn a_lost_rekey_is_made_again() -> Result<()>
// bob commits in the same epoch (a rename) before phone's rekey
// lands; after settle phone.holds_root == false.

#[test]
fn a_restart_before_the_rekey_merge_keeps_the_root() -> Result<()>
// phone appends the rekey, is dropped and opened again before its
// echo: holds_root == true; after settle false.

#[test]
fn the_verification_code_stays_after_the_rekey() -> Result<()>
// bob verifies phone's chat before the rekey; after settle it is
// still verified on bob.
```

- [ ] **Step 2: run; they fail**

- [ ] **Step 3: implement as in the Interfaces block**

the rekey starts at `Rooted` and only when the chat has no pending
commit, no candidate, and no rotation, as a stage 2 add.

- [ ] **Step 4: run `im-core`, `devices`, `devices_sync`; all pass**

- [ ] **Step 5: commit**

```bash
git commit -m "feat: the maker of a chat erases its root"
```

### Task 7: leave and delete as an act of the person

**Files:**
- Modify: `crates/im-core/src/client/group.rs` (`leave`,
  `leave_direct`)
- Modify: `crates/im-core/src/chat_crypto/mod.rs` (`leave` becomes
  `leave_all`; the own-proposal set)
- Modify: `crates/im-core/src/group/device.rs` (`classify` comment)
- Modify: `crates/im-core/src/client/adopt.rs` and `transfer.rs`
  (`Left` handler, drop of adopts, arrivals, transfers)
- Modify: `crates/im-core/src/client/state.rs` (`Chat::departing`)
- Test: `crates/im-core/src/chat_crypto/mod.rs` unit tests,
  `crates/im-evidence/tests/devices_sync.rs`

**Interfaces:**
- Produces: `pub(crate) fn leave_all(conn: &Connection, gid: &[u8],
  signer: &SignatureKeyPair) -> Result<Vec<Vec<u8>>>`: one Remove
  proposal for each leaf of the own root, the own leaf last.
- Produces: the `proposed` set that `classify` gets holds each leaf
  whose Remove proposal came from a leaf of the same root.
- Produces: `Chat::departing: bool` (serde default): the chat is
  hidden in the snapshot; at each new epoch the device proposes its
  own leave while its leaf stays; the chat goes when its leaf is
  gone or the chat is closed.
- Produces: at `Left { gid }`: a direct chat is deleted with no
  record; a group chat gets `departing = true`; an `Arrival`, an
  `Adopt`, or a `Transfer` of that gid is dropped; on the primary an
  adopted root that has no chat yet is forgotten.
- the dedupe: the committer of a group takes each Remove of one leaf
  once (check `chat_crypto/group.rs`; add it if openmls does not).

- [ ] **Step 1: write the failing tests**

```rust
// im-core
#[test] fn a_remove_from_a_sibling_leaf_counts_as_own()
// classify with a proposal for leaf B from leaf A of the same root:
// all leaves of the root gone -> roster.leaving, not removed.
#[test] fn a_remove_from_a_foreign_leaf_needs_rights()

// im-evidence
#[test]
fn a_group_leave_on_one_device_leaves_on_all() -> Result<()>
// alice and phone in bob's group; phone leaves. after settle: bob
// sees one "left" line for alice and no device lines; alice has no
// group.

#[test]
fn a_direct_delete_on_one_device_deletes_on_all() -> Result<()>
// alice and phone with bob; alice deletes; bob's chat closes with a
// line; phone has no chat.

#[test]
fn a_partial_leave_commit_ends_with_the_person_gone() -> Result<()>
// a test hook makes bob commit only the first proposal; after
// settle the person is gone and alice and phone have no group.

#[test]
fn a_chat_left_before_the_adopt_ends_the_adopt() -> Result<()>
// phone makes a chat with bob and deletes it before alice syncs;
// after settle alice has no chat and alice.holds_root is false.
```

- [ ] **Step 2: run; they fail**

- [ ] **Step 3: implement as in the Interfaces block**

- [ ] **Step 4: run `im-core`, `devices`, `devices_sync`, `groups`;
  all pass**

- [ ] **Step 5: commit**

```bash
git commit -m "feat: a leave or a delete goes to all own devices"
```

### Task 8: texts, docs, and full run

**Files:**
- Modify: `crates/im-app/src/state.rs` and the leave confirmation
  texts in `crates/im-gui/src/views/` and `crates/im-tui/src/view/`
- Modify: `docs/protocol.md` (section "self group": the four events,
  the adopt order, the rekey; remove "a chat made after the link
  gets no transfer until stage 3"; section "rules of device leaves":
  the rekey and the sibling Remove)
- Modify: `docs/features.md` (section "devices"), `README.md`
  (current status, test count), `docs/backlog.md`
- Test: the tests that check the leave texts

**Interfaces:**
- Produces: the leave and delete confirmation says "on all your
  devices" when the self group has more than one device, in the GUI
  and the terminal (shared text in `im-app`).

- [ ] **Step 1: change the shared text and its tests; run
  `cargo test -q -p im-app` and `-p im-gui` and `-p im-tui`**

- [ ] **Step 2: update the docs; check line lengths and links**

Run: `awk 'length > 75' docs/protocol.md docs/features.md README.md`
Expected: no output.

- [ ] **Step 3: run the full workspace**

Run: `cargo test -q --workspace 2>&1 | tail -n 30`
Expected: 0 failed.

- [ ] **Step 4: commit**

```bash
git commit -m "docs: describe stage 3a of more devices"
```
