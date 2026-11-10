# more devices, stage 1: binding and rules implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task.
> Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `im-core` accepts more leaves of one person in a direct chat
and in a group: the root binding, the rules, the limits, and the
`caps` signal. no link flow and no self group yet.

**Architecture:** a new pure module `group/device.rs` holds the binding
and a leaf-to-root classifier. `rules.rs` checks device changes by
root. `chat_crypto` maps each leaf to its root before it calls the
rules, so roles, rights, and senders stay keyed by the root. tests add
a second device by hand.

**Tech Stack:** Rust, openmls, `ed25519-dalek`, `sha2`, serde.

**Spec:** `docs/superpowers/specs/2026-11-10-multi-device-design.md`,
sections 5, 6, and 9; stage 1 of section 10.

## global constraints

- lines at most 75 characters; comment blocks at most 3 lines.
- Simplified Technical English in code comments and docs.
- `im.device.v1` is leaf extension type `0xF0A4`, version 1.
- link digest: SHA-256 of ASCII `im-device-link-v1`, one zero byte,
  the 32-byte MLS group ID, the 32-byte leaf signature key.
- at most 5 leaves for one root; at most 5000 leaves in a group;
  `MAX_MEMBERS = 1000` stays and counts persons.
- the chats that exist do not change: a leaf with no `im.device.v1` is
  its own root.
- test one crate: `cargo test -q -p im-core 2>&1 | tail -n 30`.

## decisions made in this plan

the spec has them too since 2026-11-10.

- the caps record uses the `App` format of the project:
  `{"kind":"caps","version":1,"caps":["devices-v1"]}`.
- the 5000-leaf limit is checked in `im-core` (the MLS tree is parsed
  there), not in `im-wire`.
- access records go to roots only. stage 2 seals them to each leaf,
  because only then a device can exist outside a test.
- the client drops a direct text from an own device; stage 3 shows it
  as "you".

## review focus

- a leaf whose `im.device.v1` has a bad signature: the whole commit or
  welcome is refused, not only the leaf. task 1 and task 3 tests.
- a link copied from another group onto the same key: refused. task 1.
- a manager removes a person with 3 leaves: all 3 go, the role goes.
  task 3 test `removing_a_person_removes_all_its_leaves`.
- the root leaf of a person goes and a device stays: the person keeps
  its role and its sender name. task 3 test
  `a_device_stays_when_its_root_leaf_goes`.
- a pre-device client (no `0xF0A4` in capabilities) is invited after
  the first device: MLS refuses its key package. task 3 test
  `an_old_key_package_is_refused_after_the_first_device`.

---

### Task 1: binding of a leaf to a root

**Files:**

- Create: `crates/im-core/src/group/device.rs`
- Modify: `crates/im-core/src/group/mod.rs` (add `pub mod device;`)
- Modify: `crates/im-core/src/group/extension.rs:228-272`

**Interfaces:**

- Produces:
  - `pub const DEVICE_EXTENSION_TYPE: u16 = 0xF0A4;`
  - `pub const MAX_DEVICES: usize = 5;`
  - `pub const MAX_LEAVES: usize = 5000;`
  - `pub struct DeviceLink { pub root: MemberId, pub signature:
    Blob }` (serde, with `version: u16` on the wire, 64-byte Ed25519
    signature).
  - `pub fn link_digest(gid: &[u8], leaf: &MemberId) -> [u8; 32]`
  - `pub fn sign_link(root: &SignatureKeyPair, gid: &[u8], leaf:
    &MemberId) -> Result<DeviceLink>`
  - `pub fn verify_link(link: &DeviceLink, gid: &[u8], leaf:
    &MemberId) -> bool`
  - `pub fn root_of(leaf: &LeafNode, gid: &[u8]) ->
    Result<MemberId>`: the leaf key when the leaf has no
    `0xF0A4`; the link root when the link is valid; `Err` when the
    extension does not parse, has another version, or does not
    verify.
  - `extension::member_extensions(name: Option<&str>, link:
    Option<&DeviceLink>) -> Result<Extensions<LeafNode>>` (new
    parameter; existing callers pass `None`).
  - `extension::capabilities()` lists `0xF0A4` too.

- [ ] **Step 1: write the failing tests in `device.rs`**

```rust
#[test]
fn a_link_verifies_for_its_group_and_leaf() // sign, verify: true
#[test]
fn a_link_from_another_group_fails() // gid [1;32] vs [2;32]: false
#[test]
fn a_link_over_another_leaf_fails() // other leaf key: false
#[test]
fn a_leaf_without_a_link_is_its_own_root()
// root_of(leaf) == MemberId(leaf signature key)
#[test]
fn a_leaf_with_a_bad_link_is_an_error()
// flip one signature byte: root_of(..).is_err()
#[test]
fn a_link_of_another_version_is_an_error() // version 2: is_err()
#[test]
fn the_digest_is_fixed()
// gid [0;32], leaf [1;32]: compare with the hex value that
// `printf` + `shasum -a 256` gives for the same bytes.
```

make the leaf for `root_of` with `key_package()` from
`chat_crypto/mod.rs` and `member_extensions`, as the tests of
`chat_crypto` make key packages.

- [ ] **Step 2: run the tests; expect compile errors**

Run: `cargo test -q -p im-core device 2>&1 | tail -n 30`

- [ ] **Step 3: implement the items of the Interfaces block**

sign with the root signer over `link_digest` (Ed25519 over the
32-byte digest, the way `signing_key` in `chat_crypto/group.rs:550`
makes a dalek key). `key_package()` gets an `Extensions<LeafNode>`
parameter so a device key package can carry the link.

- [ ] **Step 4: run the crate tests; expect all pass**

Run: `cargo test -q -p im-core 2>&1 | tail -n 30`

- [ ] **Step 5: commit**

```bash
git commit -am "feat: bind a device leaf to the root of a person"
```

### Task 2: classify leaves and check device rules

**Files:**

- Modify: `crates/im-core/src/group/device.rs`
- Modify: `crates/im-core/src/group/rules.rs:16-135`
- Modify: `crates/im-core/src/client/group.rs:1274` (new fields)

**Interfaces:**

- Consumes: `MAX_DEVICES`, `MAX_LEAVES` from task 1.
- Produces:
  - `pub struct DeviceChange { pub root: MemberId, pub added: bool,
    pub own_proposal: bool }`
  - `pub struct Roster { pub added: Vec<MemberId>, pub removed:
    Vec<MemberId>, pub leaving: Vec<MemberId>, pub devices:
    Vec<DeviceChange>, pub most_devices: usize, pub leaves: usize }`
  - `pub fn classify(before: &BTreeMap<MemberId, MemberId>, after:
    &BTreeMap<MemberId, MemberId>, proposed: &BTreeSet<MemberId>) ->
    Roster`. maps are leaf to root. `proposed` holds the leaves that
    proposed their own removal. a new leaf whose root is its own key
    and is not a root in `before` is a new person in `added`. a new
    leaf with a link is a device add, also when its root is unknown;
    rule 1 then refuses it. a
    root with leaves in `before` and none in `after` is in `leaving`
    when each of its leaves is in `proposed`, else in `removed`. each
    other leaf change is one `DeviceChange`. `most_devices` is the
    largest leaf count of one root in `after`; `leaves` is
    `after.len()`.
  - `Change` gets `devices: &'a [DeviceChange]`, `most_devices:
    usize`, `leaves: usize`. `committer` is the root of the leaf
    that made the commit.
  - `RuleError::Devices`.

rules for each `DeviceChange` (group and direct):

1. `added`: `root == committer`, and the root is a person of the old
   state (in `old.roles` for a group; for a direct chat the crypto
   layer checks it). else `Devices`.
2. not `added`, not `own_proposal`: `root == committer`. else
   `Devices`: nobody removes one foreign leaf; a manager removes the
   whole person.
3. not `added`, `own_proposal`: allowed.
4. `most_devices <= MAX_DEVICES` and `leaves <= MAX_LEAVES`. else
   `Devices`.

a device change needs no right, so a reader may do it. a non-empty
`devices` makes a commit non-empty. `direct()` allows device changes
under the same rules and keeps its other limits.

- [ ] **Step 1: write the failing tests**

in `device.rs`:

```rust
#[test]
fn a_new_root_is_a_new_person() // added == [root], devices empty
#[test]
fn a_new_leaf_of_a_known_root_is_a_device()
// devices == [DeviceChange { root: a, added: true, .. }]
#[test]
fn all_leaves_gone_by_commit_is_a_removal() // removed == [a]
#[test]
fn all_leaves_gone_by_own_proposals_is_leaving() // leaving == [a]
#[test]
fn one_of_two_leaves_gone_is_a_device_change() // removed empty
#[test]
fn counts_are_after_the_commit() // most_devices 3, leaves 4
```

in `rules.rs`:

```rust
#[test]
fn a_reader_adds_an_own_device() // Ok(())
#[test]
fn a_member_cannot_add_a_device_of_another() // Err(Devices)
#[test]
fn nobody_removes_one_foreign_device() // owner: Err(Devices)
#[test]
fn a_device_may_propose_its_own_removal() // Ok(())
#[test]
fn a_sixth_device_is_refused() // most_devices 6: Err(Devices)
#[test]
fn more_than_5000_leaves_are_refused() // Err(Devices)
#[test]
fn a_direct_chat_allows_own_devices() // Ok(())
#[test]
fn a_device_change_is_not_empty() // no other change: Ok(())
```

- [ ] **Step 2: run the tests; expect compile errors**

Run: `cargo test -q -p im-core rules 2>&1 | tail -n 30`

- [ ] **Step 3: implement `classify`, the new fields, and the rules**

`client/group.rs:1274` passes `devices: &[]`, `most_devices: 1`,
`leaves: 0`; it checks role changes only.

- [ ] **Step 4: run the crate tests; expect all pass**

Run: `cargo test -q -p im-core 2>&1 | tail -n 30`

- [ ] **Step 5: commit**

```bash
git commit -am "feat: check device changes by the root of a person"
```

### Task 3: devices in a group

**Files:**

- Modify: `crates/im-core/src/chat_crypto/group.rs` (`commit`,
  `open_group`, `join_group`, `leaving_members`, tests)
- Modify: `crates/im-core/src/group/extension.rs:274-286`
- Modify: `crates/im-core/src/client/group.rs:1087` (new parameter)

**Interfaces:**

- Consumes: `root_of`, `classify`, `Roster`, `Change` from tasks 1, 2.
- Produces:
  - `fn leaf_roots(group: &MlsGroup) -> Result<BTreeMap<MemberId,
    MemberId>>` (private): leaf key to root for each leaf, from
    `group.public_group().leaf(index)`; `Err(invalid())` when one
    `root_of` fails.
  - `Plan` gets `remove_leaves: Vec<MemberId>`: own device leaves to
    remove. `Plan.removes` now names persons; `commit` removes each
    leaf of each named root.
  - `Opened::Text`, `Opened::Leaving`, and `CommitInfo.committer`
    carry the root. `CommitInfo` gets `devices: Vec<DeviceChange>`.
  - `extension::context_extensions(state: &GroupState, devices:
    bool)`: with `true`, `RequiredCapabilities` lists `0xF0A4` too.
    `fn devices_on(group: &MlsGroup) -> bool` (private) reads it.
  - `join_group(conn, bytes, own_leaf: &MemberId, own_root:
    &MemberId, expected, active)`: the local leaf key must be
    `own_leaf`, `root_of(local)` must be `own_root`. the role check
    `Some(&Role::Member)` stays when `own_leaf == own_root`; for a
    device, the root must have any role. the existing caller passes
    its id twice.

behavior:

1. `commit` and `open_group` build the leaf-to-root map before and
   after the change, call `classify`, and pass the result to
   `check`. `before` comes from the group; `after` is `before` minus
   removed leaves plus `root_of` of each added key package leaf.
2. a commit whose `Roster.devices` has an add and whose group has no
   `devices_on` proposes `context_extensions(&new, true)`.
   `open_group` accepts the context extensions only when they equal
   `context_extensions(&new_state, devices)`, where `devices` is the
   old value or `true` for such a commit.
3. a leave proposal of a leaf whose root keeps other leaves removes
   only that leaf; the role stays (`classify` gives `own_proposal`).

- [ ] **Step 1: write the failing tests (extend `Trio` with a helper
  `fn device_of(member: &mut Member, gid: &[u8]) -> Result<Member>`
  that makes a new vault, a new signer, a link signed by the root,
  a key package with the link, commits the add from `member`, and
  joins with the welcome)**

```rust
#[test]
fn a_text_from_a_device_opens_as_its_root()
// bob opens a2 text: Opened::Text(_, from) with from == alice
#[test]
fn a_device_reads_texts_of_others() // a2 opens a bob text
#[test]
fn a_reader_adds_its_own_device() // carol as reader: merged by all
#[test]
fn a_device_with_a_link_to_another_root_is_refused()
// bob commits a package linked to alice: open_group is_err for
// alice and carol, epoch unchanged
#[test]
fn a_bad_link_in_a_welcome_is_refused() // join_group is_err
#[test]
fn removing_a_person_removes_all_its_leaves()
// owner removes alice with a2, a3: three leaves go, role goes
#[test]
fn a_device_removes_another_own_device() // a2 removes a3: merged
#[test]
fn a_device_stays_when_its_root_leaf_goes()
// a2 removes the root leaf of alice; bob opens a2 text from alice;
// alice keeps her role
#[test]
fn a_sixth_device_is_refused_by_its_author()
// commit returns RuleBroken(RuleError::Devices)
#[test]
fn an_old_key_package_is_refused_after_the_first_device()
// a key package with capabilities without 0xF0A4 cannot be added
```

- [ ] **Step 2: run the tests; expect failures**

Run: `cargo test -q -p im-core chat_crypto::group 2>&1 | tail -n 30`

- [ ] **Step 3: implement the behavior above**

- [ ] **Step 4: run the crate tests; expect all pass, the old group
  tests too**

Run: `cargo test -q -p im-core 2>&1 | tail -n 30`

- [ ] **Step 5: commit**

```bash
git commit -am "feat: let a group hold more devices of one person"
```

### Task 4: devices in a direct chat

**Files:**

- Modify: `crates/im-core/src/chat_crypto/mod.rs` (`roster`, `open`,
  new functions, tests)
- Modify: `crates/im-core/src/client/sync.rs:519-540`

**Interfaces:**

- Consumes: `root_of`, `classify`, `check` from tasks 1, 2;
  `leaf_roots` from task 3 (move it to `chat_crypto/mod.rs` as
  `pub(super)`).
- Produces:
  - `roster(roots: &BTreeMap<MemberId, MemberId>, own: &Token, peer:
    &Token) -> Result<()>`: the set of roots is exactly `{own,
    peer}`, `own != peer`, at most `MAX_DEVICES` leaves for each.
  - `open(conn, gid, own, peer, creator, ciphertext) ->
    Result<Option<(Vec<u8>, MemberId)>>`: the text and the root of
    its sender. the sender root is `own` or `peer`. the check of
    leaf 0 becomes: when leaf 0 exists, its root is `creator`. the
    local leaf must have root `own`.
  - a commit is accepted from the creator with only Update
    proposals (as now), or from any leaf when `classify` gives only
    `devices` with the committer root and `check` passes.
  - `pub(crate) fn change_devices(conn: &Connection, gid: &[u8],
    signer: &SignatureKeyPair, own: &Token, peer: &Token, adds:
    &[KeyPackage], removes: &[MemberId]) -> Result<(Vec<u8>,
    Option<Vec<u8>>)>`: a pending commit and a welcome when it adds.
  - `pub(crate) fn join_device(conn: &Connection, bytes: &[u8],
    own_leaf: &Token, own: &Token, peer: &Token) ->
    Result<Vec<u8>>`: joins a direct chat as a device; checks
    `roster` and that the local leaf has root `own`.

- [ ] **Step 1: write the failing tests (helper as in task 3, with
  `change_devices` and `join_device`)**

```rust
#[test]
fn a_creator_device_talks_to_the_peer()
// bob opens a2 text: Some((_, alice)); a2 opens bob text
#[test]
fn the_joiner_adds_its_own_device()
// bob adds b2; alice merges; alice text opens on b2
#[test]
fn a_text_of_an_own_device_names_the_own_root()
// alice opens a2 text: Some((_, alice))
#[test]
fn a_device_linked_to_the_peer_is_refused()
// bob adds a package linked to alice: alice open is_err
#[test]
fn a_third_person_is_refused() // a package with no link: is_err
#[test]
fn a_device_works_after_the_creator_leaf_goes()
// a2 removes the alice root leaf; bob and a2 exchange texts
```

the existing direct tests stay green with no change except the new
return type.

- [ ] **Step 2: run the tests; expect failures**

Run: `cargo test -q -p im-core chat_crypto::tests 2>&1 | tail -n 30`

- [ ] **Step 3: implement the items of the Interfaces block**

`client/sync.rs:519`: on `Some((plaintext, from))` with `from ==
chat.own`, return `Ok(())` (stage 3 shows it).

- [ ] **Step 4: run the crate tests; expect all pass**

Run: `cargo test -q -p im-core 2>&1 | tail -n 30`

- [ ] **Step 5: commit**

```bash
git commit -am "feat: let a direct chat hold more devices"
```

### Task 5: the caps signal

**Files:**

- Modify: `crates/im-core/src/client/state.rs:366-400` (`App`,
  `Chat`)
- Modify: `crates/im-core/src/client/sync.rs:590-620` (receive)
- Modify: `crates/im-core/src/client/group.rs` (send, as `App::Left`
  at line 1231 is sealed)

**Interfaces:**

- Produces:
  - `App::Caps { version: u16, caps: Vec<String> }`; version 1; the
    client knows `"devices-v1"` and ignores other names. at most 16
    names of at most 32 bytes, else the record is skipped.
  - `Chat.caps_sent: bool` and `Chat.peer_caps: BTreeSet<MemberId>`,
    both `#[serde(default)]`.
  - `pub(crate) fn devices_ready(chat: &Chat) -> bool`: true when
    each person of the chat (the peer of a direct chat; each key of
    `group_state.roles` but the own) is in `peer_caps`.
- behavior: when a chat is ready and `caps_sent` is false, the client
  appends one caps record and sets `caps_sent` in the same vault
  transaction. a received caps record from root `from` with
  `"devices-v1"` puts `from` in `peer_caps`.

- [ ] **Step 1: write the failing tests (with the client test helpers
  of `client/sync.rs`)**

```rust
#[test]
fn a_ready_chat_sends_caps_once() // two syncs: one caps record
#[test]
fn caps_from_the_peer_make_devices_ready()
#[test]
fn a_group_is_ready_only_when_each_member_sent_caps()
#[test]
fn an_old_client_skips_caps()
// decode of {"kind":"caps",...} into an App with no Caps variant
// fails, and receive ignores a failed decode (existing Err(_) arm)
#[test]
fn caps_with_too_many_names_are_skipped()
```

- [ ] **Step 2: run the tests; expect failures**

Run: `cargo test -q -p im-core caps 2>&1 | tail -n 30`

- [ ] **Step 3: implement the items of the Interfaces block**

- [ ] **Step 4: run the crate tests; expect all pass**

Run: `cargo test -q -p im-core 2>&1 | tail -n 30`

- [ ] **Step 5: commit**

```bash
git commit -am "feat: tell peers that the client supports devices"
```

### Task 6: protocol and features docs, full check

**Files:**

- Modify: `docs/protocol.md` (new section "devices" before "links
  and references")
- Modify: `docs/features.md` (new feature row or section)

- [ ] **Step 1: write the "devices" section of `docs/protocol.md`**

the leaf extension, the digest, the accept rules of a leaf, the
device rules of a commit, the limits, the caps record, and the
`RequiredCapabilities` change, from the spec sections 5, 6, and 9.
state that the link flow and the self group come in stage 2.

- [ ] **Step 2: add the feature to `docs/features.md` with its files
  and tests**

- [ ] **Step 3: check the docs**

Run: `markdownlint docs/protocol.md docs/features.md && awk
'length>75' docs/protocol.md docs/features.md`
Expected: no output.

- [ ] **Step 4: run the full workspace tests**

Run: `cargo test -q --workspace 2>&1 | tail -n 30`
Expected: all pass.

- [ ] **Step 5: commit**

```bash
git commit -am "docs: describe device leaves in the protocol"
```

## links and references

- [spec](../specs/2026-11-10-multi-device-design.md)
- [protocol](../../protocol.md)
- [features](../../features.md)
