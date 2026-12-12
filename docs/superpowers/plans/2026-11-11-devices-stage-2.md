# more devices, stage 2: self group and link implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** a person links a second device (D2) to the first one (D1) with a
one-time code and a short code (SAS). D2 joins all chats of D1 and sends
and reads there. the GUI and the terminal both do it.

**Architecture:** `im-core` gets a link code (`IMLNK001`), a hidden MLS
self group with the device list in `im.self.v1`, and a transfer queue that
adds D2 to each chat one by one, with pauses. `im-app` gets the actions,
commands, and events; `im-gui` gets a devices window; `im-tui` gets the
`/device` commands. stage 1 rules stay; this stage closes the open stage 2
items of the spec (sections 9 and 10).

**Tech Stack:** Rust, openmls, `ed25519-dalek`, `sha2`, `chacha20poly1305`,
serde, the existing GUI stack and `qrcode`.

**Spec:** `docs/superpowers/specs/2026-11-10-multi-device-design.md`,
sections 4, 5, 6, 8, 9; stage 2 of section 10.

## global constraints

- lines at most 75 characters; comment blocks at most 3 lines.
- Simplified Technical English in code comments, docs, and UI text.
- the GUI is the main client; the terminal is a second client of the same
  `im-app` layer. each new action works in both.
- link code: text `im:` + base64url (no pad), magic `IMLNK001`, life 10
  minutes, one use.
- self group context extension `im.self.v1`, type `0xF0A5`, version 1.
- at most 5 devices in the self group (`MAX_DEVICES`); D1 makes no link
  code at the limit.
- a device name: the rules of `valid_own_name`.
- pause between two chat adds on D1: random, 5 to 60 seconds (owner
  decision 2026-11-11). test hooks set it to 0.
- test one crate: `cargo test -q -p CRATE 2>&1 | tail -n 30`.

## decisions made in this plan

the owner made the first three on 2026-11-11; the spec gets them in task
12.

- terminal commands: `/devices`, `/device link`, `/device join CODE NAME`,
  `/device confirm`, `/device reject`. the group `/link` stays.
- a text from an own device shows as an own text ("you") from this stage,
  in a direct chat and in a group. a receipt from an own device is not a
  delivery. (the spec had this in stage 3.)
- the pause is random, 5 to 60 seconds.
- the link of a leaf needs the leaf key before the key package, so the
  transfer has one more exchange than spec section 4 shows: D2 sends the
  leaf key, D1 signs the link, D2 sends the key package.
- D1 makes the self group at its first `/device link`, not at the first
  start. the recovery key and the root backup come in stage 4; saved
  messages and the history transfer in stage 3.
- `/device join` needs a profile with no chats and no self group: a device
  is a new profile on the same server.
- D2 gets the log tokens (and a manage token, if D1 has it) of each chat in
  the offer event. later rotations reach D2 by access records sealed to its
  leaf.
- D2 shows no chat that waits; D1 shows the state of each chat in the
  devices view.

## review focus

- a stranger posts first with a seen code: D1 shows one request with its
  SAS, the box closes, and the post of the real D2 fails with "the code was
  used". task 7 test `a_second_post_to_a_link_box_is_refused`.
- the code expires with no request: D1 closes the box and drops the link
  secret. task 7 test `an_expired_link_closes_its_box`.
- D1 stops in the middle of a transfer: after a new open it goes on from
  the saved queue. task 8 test `a_transfer_goes_on_after_a_restart`.
- the peer commits in the same epoch as the device add of D1: D1 loses the
  race and adds again at the next sync. task 2 test
  `a_lost_own_commit_in_a_direct_chat_is_made_again`.
- a self group event of a primary kind (`offer`, `link`, `welcome`) from
  D2: ignored. task 8 test `only_the_primary_sends_offers`.

---

### Task 1: the sender root per record

**Files:**
- Modify: `crates/im-core/src/chat_crypto/mod.rs` (`open`, `leaf_roots`)
- Modify: `crates/im-core/src/chat_crypto/group.rs` (`open_group`)
- Modify: `crates/im-core/src/group/device.rs` (test counter)
- Test: `crates/im-core/src/chat_crypto/tests.rs`,
  `crates/im-core/src/chat_crypto/group/tests.rs`

**Interfaces:**
- Produces:
  `chat_crypto::sender_root(group: &MlsGroup, sender: &Member) -> Result<MemberId>`;
  `#[cfg(test)] device::root_checks() -> usize`, a thread-local count of
  `root_of` calls.

today each record calls `leaf_roots`, which checks each link of the tree.
the tree of the current epoch was checked when it merged, so an application
message and a proposal need only the root of the sender. a commit still
builds the whole map. a key change of a peer leaf is a `KeyChange` only on
the root leaf of the peer; on a device leaf the new key breaks its link, so
the commit is invalid.

- [ ] **Step 1: write the failing tests**

```rust
#[test]
fn a_text_checks_only_the_link_of_its_sender() // group of 3 persons,
// one with 2 leaves; 10 texts; root_checks() grows by 10, not 40.
#[test]
fn a_direct_text_checks_only_the_link_of_its_sender() // same, direct
#[test]
fn a_new_key_on_a_device_leaf_of_the_peer_is_refused()
// open(...) is Err, and the error is not a KeyChange.
#[test]
fn a_new_key_on_the_root_leaf_of_the_peer_is_a_key_change()
```

- [ ] **Step 2: run them; the count tests and the device key test fail**

Run: `cargo test -q -p im-core sender 2>&1 | tail -n 30`

- [ ] **Step 3: implement `sender_root` and use it for application and
      proposal messages in `open` and `open_group`; keep the full map and
      `roster` for commits. in `open`, the `changed` closure gives a
      `KeyChange` only when the sender leaf key equals the peer root.**

- [ ] **Step 4: run `cargo test -q -p im-core 2>&1 | tail -n 30`; all
      pass**

- [ ] **Step 5: commit** `perf: check only the sender link of a record`

### Task 2: own commits in a direct chat and leaf capabilities

**Files:**
- Modify: `crates/im-core/src/chat_crypto/mod.rs` (`open`, `device_commit`,
  new `update_capabilities`)
- Modify: `crates/im-core/src/chat_crypto/group.rs` (`open_group`, new
  `update_group_capabilities`)
- Modify: `crates/im-core/src/client/sync.rs` (`queue_caps`, direct commit
  append and merge)
- Modify: `crates/im-core/src/client/state.rs` (`devices_ready`)
- Test: `crates/im-core/src/chat_crypto/tests.rs`,
  `crates/im-core/src/chat_crypto/group/tests.rs`,
  `crates/im-evidence/tests/caps.rs`

**Interfaces:**
- Produces:
  `chat_crypto::update_capabilities(conn, gid, signer) -> Result<Vec<u8>>`
  and
  `chat_crypto::group::update_group_capabilities (conn, gid, signer) -> Result<Vec<u8>>`:
  a pending commit with no proposals and an update path whose leaf has the
  same signature key, the same `im.device.v1` and `im.member.v1`, and
  `extension::capabilities()`.
- Produces: `chat_crypto::leaves_ready(conn, gid) -> Result<bool>`: true
  when each leaf lists `0xF0A4` in its capabilities.
- Produces: `Chat::pending_commit` used by direct chats too, with the group
  order rule: an own commit merges only when the client reads it as the
  first valid commit of its epoch (see `append_commit` and `sync_group` in
  `client/group.rs`). task 8 uses it for device adds.
- Changes: `devices_ready(conn, chat) -> Result<bool>` = each other writer
  root sent caps AND `leaves_ready`. a reader counts by its leaf
  capabilities only.

- [ ] **Step 1: write the failing tests**

```rust
#[test]
fn a_capabilities_update_of_the_own_leaf_is_accepted() // both kinds
#[test]
fn a_capabilities_update_that_changes_the_name_is_refused()
#[test]
fn a_capabilities_update_that_drops_the_link_is_refused()
#[test]
fn an_old_leaf_blocks_devices_until_its_update() // leaves_ready
// false with a leaf made with no 0xF0A4, true after the update
#[test]
fn a_lost_own_commit_in_a_direct_chat_is_made_again()
// evidence: alice and bob both update in one epoch; after syncs both
// leaves list 0xF0A4 and the chat still sends texts
#[test]
fn a_reader_with_an_old_leaf_blocks_devices() // evidence, group
```

an old leaf is made in a test with a key package whose capabilities lack
`0xF0A4` (a test helper next to `key_package`).

- [ ] **Step 2: run them; they fail**

- [ ] **Step 3: implement the two update functions and their checks in
      `open` and `open_group` (both rule sets accept a commit with no
      proposals from any person when only the capabilities change).
      `queue_caps` appends the update next to the caps record when the own
      leaf lacks `0xF0A4`. implement `leaves_ready` and the new
      `devices_ready`; remove its `allow(dead_code)`.**

- [ ] **Step 4: run `cargo test -q -p im-core` and
  `cargo test -q -p im-evidence --test caps`; all pass**

- [ ] **Step 5: commit** `feat: update old leaves for devices`

### Task 3: the own leaf of a chat and access records per leaf

**Files:**
- Modify: `crates/im-core/src/client/state.rs` (`Chat`)
- Modify: each `load_signer(conn, &chat.own)` in `crates/im-core/src`
- Modify: `crates/im-core/src/client/group.rs` (`queue_access`,
  `seal_access`, `receive_access`)
- Modify: `crates/im-core/src/chat_crypto/group.rs` (`seal_to_member`)
- Test: `crates/im-core/src/chat_crypto/group/tests.rs`,
  `crates/im-core/src/client/state.rs` tests

**Interfaces:**
- Produces: `Chat.leaf: Option<MemberId>` (`#[serde(default)]`; None means
  that `own` is the own leaf) and `Chat::own_leaf(&self) -> &MemberId`.
  `own` stays the root everywhere else.
- Produces: `Purpose::Access { to }` names a leaf. `queue_access` queues
  one record for each leaf of each target root; `seal_to_member` checks
  that the leaf is in the tree.
- Produces:
  `chat_crypto::group::leaves_of(conn, gid, root: &MemberId) -> Result<Vec<MemberId>>`.

an old client sends access to the root; the root is a leaf too, so old
records still open on the root device.

- [ ] **Step 1: write the failing tests**

```rust
#[test]
fn an_old_chat_loads_with_no_leaf() // leaf == None, own_leaf == own
#[test]
fn access_goes_to_each_leaf_of_a_person() // 2 leaves: 2 records,
// each opens only with its own leaf signer
#[test]
fn a_device_opens_its_access_record() // receive_access with leaf
```

- [ ] **Step 2: run them; they fail**

- [ ] **Step 3: add the field and `own_leaf`; change the signer loads to
      `chat.own_leaf()`; change the access code as above**

- [ ] **Step 4: run `cargo test -q -p im-core`; all pass**

- [ ] **Step 5: commit** `feat: seal access records to each leaf`

### Task 4: own-device records and device lines

**Files:**
- Modify: `crates/im-core/src/client/sync.rs` (`receive`)
- Modify: `crates/im-core/src/client/group.rs` (`receive_group`, `merged`)
- Modify: `crates/im-core/src/client/state.rs` (`GroupEvent`)
- Modify: `crates/im-core/src/client.rs` (`MemberView`, event text)
- Test: `crates/im-core/src/client/sync.rs` tests,
  `crates/im-evidence/tests/devices.rs` (new; the stage 1 hand-made device
  helpers move here from `chat_crypto/tests.rs` only if they are needed
  outside `im-core`; else use `im-core` tests)

**Interfaces:**
- Produces: `GroupEvent::Device { root: MemberId, added: bool }`; the text
  "NAME has a new device" / "NAME removed a device"; for the own root "you
  have a new device" / "you removed a device".
- Produces: `MemberView.devices: usize`.
- an own-device `Text` makes
  `History { outgoing: true, delivery: Delivery::Sent, sender: None, .. }`
  and no receipt; an own `Receipt` changes nothing; an own `Delete` is an
  own delete; an own `Caps` is skipped. a receipt from the peer marks the
  text as now.

- [ ] **Step 1: write the failing tests**

```rust
#[test]
fn a_direct_text_from_an_own_device_shows_as_own()
#[test]
fn a_group_text_from_an_own_device_shows_as_own()
#[test]
fn a_receipt_from_an_own_device_is_not_a_delivery()
#[test]
fn a_new_device_of_the_peer_gives_a_line() // both chat kinds
#[test]
fn info_shows_the_number_of_devices()
```

- [ ] **Step 2: run them; they fail**

- [ ] **Step 3: implement; device changes come from `CommitInfo.devices`
      and, in a direct chat, from the roster of the merged commit**

- [ ] **Step 4: run `cargo test -q -p im-core`; all pass**

- [ ] **Step 5: commit** `feat: show own device texts and device lines`

### Task 5: the link code and the SAS

**Files:**
- Create: `crates/im-core/src/group/link_code.rs`
- Modify: `crates/im-core/src/group/mod.rs`

**Interfaces:**
- Produces:

```rust
pub const LINK_LIFETIME: u64 = 10 * 60;
pub struct LinkCode {
    pub endpoint: String,
    pub pin: Token,
    pub join_box: LogId,
    pub write: Token,
    pub secret: Zeroizing<[u8; 32]>,
    pub expires_at: u64,
    /// The self group leaf of D1; the SAS and the welcome check use it.
    pub primary: MemberId,
}
impl LinkCode {
    pub fn encode(&self) -> Result<Zeroizing<String>>;
    pub fn decode(text: &str, now: u64) -> Result<Self>;
}
pub fn is_link_code(text: &str) -> bool; // magic check, no expiry
pub struct LinkRequest {
    pub key_package: Vec<u8>, // self group key package of D2
    pub name: String,
    pub reply: LogRef,
}
pub fn seal_link_request(secret: &[u8; 32], r: &LinkRequest)
    -> Result<Vec<u8>>;
pub fn open_link_request(secret: &[u8; 32], bytes: &[u8])
    -> Result<LinkRequest>;
/// 6 digits as "123 456".
pub fn sas(secret: &[u8; 32], primary: &MemberId, device: &MemberId)
    -> String;
```

- byte order of the code: magic, expiry (u64 BE), pin, join box, write,
  secret, primary (32 each), endpoint length (u16 BE), endpoint. canonical
  text only, as `ContactCode::read`.
- request cipher: XChaCha20-Poly1305, key SHA-256 of ASCII
  `im-link-request-v1`, one zero byte, the secret. the name must pass
  `valid_own_name`.
- SAS: SHA-256 of ASCII `im-link-sas-v1`, one zero byte, secret, primary
  key, device key; the first 4 bytes as u32 BE, mod 1000000, 6 digits with
  leading zeros.
- `ContactCode::read` gives `UnsupportedCode` for `IMLNK001`, so `/join` of
  a link code shows a clear error.

- [ ] **Step 1: write the failing tests** (in the module)

```rust
#[test] fn a_link_code_round_trips()
#[test] fn a_link_code_has_one_text() // non-canonical base64 fails
#[test] fn an_expired_link_code_fails() // now = expires_at + 1
#[test] fn a_link_request_opens_only_with_its_secret()
#[test] fn a_bad_device_name_is_refused()
#[test] fn the_sas_is_fixed() // fixed inputs give a fixed string
#[test] fn the_sas_changes_with_each_key()
#[test] fn a_contact_code_reader_refuses_a_link_code()
```

- [ ] **Step 2: run them; they fail**
- [ ] **Step 3: implement the module**
- [ ] **Step 4: run `cargo test -q -p im-core link_code`; all pass**
- [ ] **Step 5: commit** `feat: add the device link code`

### Task 6: the self group in MLS

**Files:**
- Create: `crates/im-core/src/group/self_state.rs`
- Create: `crates/im-core/src/chat_crypto/self_group.rs`
- Create: `crates/im-core/src/chat_crypto/self_group/tests.rs`
- Modify: `crates/im-core/src/group/mod.rs`,
  `crates/im-core/src/chat_crypto/mod.rs`

**Interfaces:**
- Produces:

```rust
pub const SELF_EXTENSION_TYPE: u16 = 0xF0A5;
pub struct DeviceEntry { pub leaf: MemberId, pub name: String,
    pub added_at: u64 }
pub struct SelfState { pub devices: Vec<DeviceEntry>,
    pub primary: MemberId }
impl SelfState {
    pub fn validate(&self) -> Result<()>; // 1..=5, unique, names
    pub fn to_extension(&self) -> Result<Extension>;
    pub fn from_extensions(e: &Extensions<GroupContext>)
        -> Result<Self>;
}
// chat_crypto::self_group
pub(crate) fn create_self(conn, signer, credential, state: &SelfState)
    -> Result<Vec<u8>>;
pub(crate) fn add_self_device(conn, gid, signer, package: KeyPackage,
    new: &SelfState) -> Result<(Vec<u8>, Vec<u8>)>; // commit, welcome
pub(crate) fn join_self(conn, welcome: &[u8], own_leaf: &MemberId,
    primary: &MemberId) -> Result<(Vec<u8>, SelfState)>;
pub(crate) enum SelfOpened { Event(Vec<u8>, MemberId),
    Commit(SelfState) }
pub(crate) fn open_self(conn, gid, bytes: &[u8]) -> Result<SelfOpened>;
pub(crate) fn seal_self(conn, gid, signer, plaintext: &[u8])
    -> Result<Vec<u8>>;
```

- the wire form of `im.self.v1` is JSON with `version: 1`, as
  `im.group.v2`. the backup field comes in stage 4.
- rules in `open_self` for this stage: only the primary commits; a commit
  has Add proposals and one GroupContextExtensions proposal; after it the
  device list equals the leaves of the tree, by key. else the commit is
  invalid and does not merge.
- `join_self` refuses a welcome when the `primary` leaf is not a member,
  the own leaf is not in the list, or the list does not equal the tree. a
  self group welcome is never a chat welcome: the `im.group.v2` extension
  must be missing.
- own commits stay pending until the log accepts them, as chats.

- [ ] **Step 1: write the failing tests** (`self_group/tests.rs`)

```rust
#[test] fn a_self_group_starts_with_one_device()
#[test] fn the_primary_adds_a_device_and_it_joins()
#[test] fn a_welcome_with_another_primary_is_refused()
#[test] fn a_sixth_device_is_refused()
#[test] fn a_commit_from_a_device_that_is_not_primary_is_refused()
#[test] fn a_list_that_differs_from_the_tree_is_refused()
#[test] fn an_event_opens_with_its_sender_leaf()
#[test] fn a_chat_welcome_does_not_join_as_a_self_group()
```

- [ ] **Step 2: run them; they fail**
- [ ] **Step 3: implement both modules**
- [ ] **Step 4: run `cargo test -q -p im-core self_group`; all pass**
- [ ] **Step 5: commit** `feat: add the self group of the devices`

### Task 7: the client link flow

**Files:**
- Create: `crates/im-core/src/client/devices.rs`
- Modify: `crates/im-core/src/client.rs` (`mod devices`, `Snapshot`)
- Modify: `crates/im-core/src/client/state.rs` (`State.own`)
- Modify: `crates/im-core/src/client/sync.rs` (`sync` calls `sync_self`
  first)
- Modify: `crates/im-core/src/vault.rs` (`check_password`)
- Test: `crates/im-evidence/tests/devices.rs`

**Interfaces:**
- Consumes: task 5 (`LinkCode`, `LinkRequest`, `sas`), task 6.
- Produces, in `State` (`#[serde(default)]`):

```rust
pub own: Option<OwnDevices>,
pub(super) struct OwnDevices {
    pub gid: Option<Vec<u8>>,   // none while D2 waits for a welcome
    pub leaf: MemberId,
    pub log: Option<LogRef>, pub manage: Option<Token>,
    pub cursor: u64,
    pub devices: Option<SelfState>,
    pub offer: Option<LinkOffer>,     // D1: a code that is open
    pub joining: Option<LinkJoin>,    // D2: reply log, primary, sas
    pub pending: Option<PendingCommit>,
    pub transfer: Vec<Transfer>,      // task 8
}
```

- Produces, public on `Client`:

```rust
pub fn link_device(&mut self, password: &[u8]) -> Result<String>;
pub fn join_device(&mut self, code: &str, name: &str)
    -> Result<String>; // the SAS
pub fn confirm_link(&mut self, accept: bool) -> Result<()>;
```

- Produces in `Snapshot`:
  `devices: Vec<DeviceView { name, this: bool, primary: bool }>`,
  `link: Option<LinkView { code: Option<Zeroizing<String>>, request: Option<(String, String)> /* name, sas */, expires_at: u64 }>`,
  `link_sas: Option<String>` (D2 while it waits).
- Produces: `Vault::check_password(&self, password: &[u8]) -> Result<()>`
  (unwraps `key.bin`; `WrongPassword` on a bad one).
- Produces:
  `DeviceProblem { WrongPassword, Limit, NotEmpty, Used, Expired, OtherService, Busy }`
  with `description()`, as `JoinProblem`.

flow:

1. `link_device`: check the password; make the self group and its log the
   first time (primary = own leaf, one device with the name "device 1");
   make a join box on the self log; save the offer; give the code text. at
   5 devices: `DeviceProblem::Limit`. a second call while an offer is open
   gives the same code.
2. D2 `join_device`: the profile has no chats and no `own`, else
   `NotEmpty`; same server, else `OtherService`; make a self key package
   and a reply log; post the sealed request (`Closed` from the server is
   `Used`); save `joining`; give the SAS.
3. D1 `sync_self`: fetch the box; open the first request that opens; close
   the box; save the request with its SAS. an expired offer closes its box
   and forgets the secret.
4. `confirm_link(true)`: commit the add with the new list (name from the
   request); after the log accepts it, append the welcome to the reply log
   of D2. `confirm_link(false)` drops the request.
5. D2 `sync_self`: read the reply log; `join_self` with the primary of the
   code; save `gid`, `devices`; clear `joining`.

- [ ] **Step 1: write the failing tests** (`im-evidence`)

```rust
#[test] fn a_device_links_with_the_same_sas_on_both()
#[test] fn a_wrong_password_makes_no_code()
#[test] fn a_second_post_to_a_link_box_is_refused()
#[test] fn an_expired_link_closes_its_box() // fixture clock + 601 s
#[test] fn a_rejected_request_adds_no_device()
#[test] fn a_profile_with_chats_cannot_join_as_a_device()
#[test] fn the_sixth_device_gets_no_code()
#[test] fn both_devices_list_two_devices()
```

- [ ] **Step 2: run them; they fail**
- [ ] **Step 3: implement `client/devices.rs` and the snapshot fields**
- [ ] **Step 4: run `cargo test -q -p im-core` and
  `cargo test -q -p im-evidence --test devices`; all pass**
- [ ] **Step 5: commit** `feat: link a device to the self group`

### Task 8: D2 joins the direct chats

**Files:**
- Create: `crates/im-core/src/client/transfer.rs`
- Modify: `crates/im-core/src/client/devices.rs` (event dispatch)
- Modify: `crates/im-core/src/client.rs` (test hook)
- Test: `crates/im-evidence/tests/devices.rs`

**Interfaces:**
- Consumes: task 2 (direct pending commit, `devices_ready`), task 3
  (`Chat.leaf`), task 6 (`seal_self`, `open_self`), task 7.
- Produces: self group events, JSON with `kind` and `version: 1`:

```rust
enum SelfApp {
    Offer { version, to: MemberId, chat: ChatOffer },   // primary
    Leaf { version, gid: Blob, leaf: MemberId },        // device
    Link { version, to: MemberId, gid: Blob, link: DeviceLink },
    Package { version, gid: Blob, package: Blob },      // device
    Welcome { version, to: MemberId, gid: Blob, payload: Blob },
}
struct ChatOffer { gid: Blob, kind: GroupKind, log: LogRef,
    manage: Option<Token>, root: MemberId, peer: Option<MemberId>,
    creator: Option<MemberId>, label: Option<String>,
    own_name: Option<String> }
```

- the key package of D2 carries `own_name` in `im.member.v1`, so all leaves
  of a root show the same name (spec section 5).
- Produces in `Snapshot`:
  `transfers: Vec<TransferView { chat: String, state: TransferState }>`
  with `TransferState = Soon | OldPeer(String) | ReadOnly`; tasks 10 and 11
  show it.

- `Welcome.payload` is the `IMW2` form of `merged` (seq, chain hash,
  welcome), so D2 starts its cursor and chain at the add.
- Produces:
  `Transfer { gid, device: MemberId, step: Step, not_before: u64 }` with
  `Step = Offered | Linked | Committing | Done | Waiting(WaitReason)`,
  `WaitReason = OldPeer | Reader`.
- Produces:
  `#[cfg(feature = "test-hooks")] Client:: set_link_pause(&mut self, max: Duration)`;
  the default pause is random in 5..=60 s after each add.

flow on D1 after D2 joined the self group: an `Offer` for each ready chat;
on `Leaf`, `sign_link` with the root and send `Link`; on `Package`, when
`not_before` passed and `devices_ready`, commit the add (`change_devices`),
and after it merges send `Welcome`. a chat that is not ready stays
`Waiting(OldPeer)` and is tried at each sync. D2: on `Offer` make a signer
(`new_identity`), send `Leaf`; on `Link` make the key package with the link
extension and send `Package`; on `Welcome` call `join_device` and add a
`Chat` with `own = root`, `leaf = Some(leaf)`, the tokens of the offer, and
`Stage::Ready`. events to another `to`, and primary kinds from a leaf that
is not the primary, are skipped.

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn the_new_device_joins_a_direct_chat_and_sends()
// alice D1 + D2, bob: a text from D2 reaches bob and shows as own
// on D1; a text from bob reaches D1 and D2
#[test] fn the_adds_wait_for_the_pause() // pause 60 s, fixture clock
#[test] fn a_peer_with_an_old_client_keeps_the_chat_waiting()
#[test] fn a_transfer_goes_on_after_a_restart()
#[test] fn only_the_primary_sends_offers()
#[test] fn the_verification_code_stays_after_a_device_joins()
```

- [ ] **Step 2: run them; they fail**
- [ ] **Step 3: implement `transfer.rs` and the dispatch**
- [ ] **Step 4: run `cargo test -q -p im-evidence --test devices` and
      `cargo test -q -p im-core`; all pass**
- [ ] **Step 5: commit** `feat: add a new device to direct chats`

### Task 9: D2 joins the groups

**Files:**
- Modify: `crates/im-core/src/client/transfer.rs`
- Modify: `crates/im-core/src/client/group.rs` (`PendingCommit`, `merged`,
  `join_from_welcome`)
- Test: `crates/im-evidence/tests/devices.rs`

**Interfaces:**
- Consumes: task 8.
- Produces: `PendingCommit.device: Option<MemberId>` (serde default): after
  an own device add merges, `merged` sends the `IMW2` payload as a self
  `Welcome` to that device instead of a reply log.
- Produces: `join_from_welcome` takes `own_leaf` and `own_root` (today both
  are `chat.own`).

a group add uses `group::commit` with `Plan { adds: vec![package], .. }`. a
reader of a group gets no offer; its transfer is `Waiting(Reader)` until
the role gives `send`. a group with an old leaf is `Waiting(OldPeer)`.

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn the_new_device_joins_a_group_and_sends()
#[test] fn a_reader_group_waits_and_joins_after_promotion()
#[test] fn a_rotation_reaches_the_new_device() // access per leaf
#[test] fn a_member_removal_removes_both_devices()
```

- [ ] **Step 2: run them; they fail**
- [ ] **Step 3: implement**
- [ ] **Step 4: run `cargo test -q -p im-evidence --test devices` and
      `cargo test -q -p im-core`; all pass**
- [ ] **Step 5: commit** `feat: add a new device to groups`

### Task 10: actions, commands, and events in im-app

**Files:**
- Modify: `crates/im-app/src/action.rs`, `state.rs`, `worker.rs`,
  `commands.rs`
- Test: the tests in the same files

**Interfaces:**
- Consumes: task 7 `Client` methods and `Snapshot` fields.
- Produces `Action`: `ShowDevices`, `StartLink`,
  `LinkPassword( Zeroizing<String>)`,
  `JoinDevice { code: Zeroizing<String>, name: String }`,
  `ConfirmLink(bool)`.
- Produces `Command`: `LinkDevice(Zeroizing<String>)`,
  `JoinDevice(Zeroizing<String>, String)`, `ConfirmLink(bool)`.
- Produces `Event`: `LinkCode(Zeroizing<String>, Snapshot)`,
  `LinkSas(String, Snapshot)`.
- Produces `Panel`: `Devices`, `LinkPassword` (hidden input, as `Enroll`).
- commands: `devices` (Always), `device` with `link`, `join CODE NAME`,
  `confirm`, `reject` (Always). the code is the first word after `join`;
  the rest is the name. `is_secret_text` is true for a `/device join` line,
  so the history keeps no code.
- failure texts (`device_failure_message`): "Wrong password", "You have 5
  devices", "Use a new profile for a new device", "This code was used",
  "This code expired", "This code is for another server".

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn device_join_parses_the_code_and_the_name()
#[test] fn device_join_line_is_secret()
#[test] fn device_link_asks_for_the_password()
#[test] fn device_confirm_sends_confirm_link()
#[test] fn a_wrong_link_password_shows_its_reason()
```

- [ ] **Step 2: run them; they fail**
- [ ] **Step 3: implement**
- [ ] **Step 4: run `cargo test -q -p im-app`; all pass**
- [ ] **Step 5: commit** `feat: add device actions to the app layer`

### Task 11: the devices window in the GUI

**Files:**
- Create: `crates/im-gui/src/views/devices.rs`
- Modify: `crates/im-gui/src/views/{mod,windows}.rs`, the app menu in
  `crates/im-gui/src/platform/macos.rs`
- Modify: `crates/im-gui/src/views/onboarding.rs` (D2 entry)
- Test: tests in `views/devices.rs` with the fake platform

**Interfaces:**
- Consumes: task 10 actions and events, `model/qr.rs`.

the window "Devices", from the app menu item "Devices…":

- the list: name, "this device", "primary".
- button "Link a device": a password field, then the QR code and the text
  code with "Copy", and "expires in N min". the code goes away when the
  window closes or the code expires.
- a request: "NAME wants to link. Compare the code on both screens: 123
  456", buttons "They match" (`ConfirmLink(true)`) and "Cancel"
  (`ConfirmLink(false)`).
- the chat states of a transfer: "joins soon", "waits: PERSON uses an old
  version", "read only on this device".
- onboarding of a new profile gets "Link to my other device": a code field
  (paste) and a name field; then the SAS with "Compare this code with your
  other device".

the GUI check with live data goes to stage 6 (`tools/gui-stand`).

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn the_devices_window_lists_the_devices()
#[test] fn link_a_device_asks_for_the_password_first()
#[test] fn a_request_shows_the_sas_and_two_buttons()
#[test] fn the_code_goes_away_when_the_window_closes()
#[test] fn onboarding_can_link_to_another_device()
```

- [ ] **Step 2: run them; they fail**
- [ ] **Step 3: implement the view**
- [ ] **Step 4: run `cargo test -q -p im-gui 2>&1 | tail -n 30`; all pass.
      a person checks the window by hand (add an item to
      `docs/evidence/gui-manual-check.md`).**
- [ ] **Step 5: commit** `feat: add the devices window`

### Task 12: terminal view, docs, and full run

**Files:**
- Modify: `crates/im-tui/src/view/` (the `Devices` and `LinkPassword`
  panels, the SAS line)
- Modify: `docs/features.md` (section "devices"), `docs/protocol.md` (link
  code, self group events), `README.md` (status, test count), the spec
  (decisions of this plan in sections 4, 5, 8, 10),
  `docs/evidence/gui-manual-check.md`

- [ ] **Step 1: write the failing test**
  `the_devices_panel_shows_the_sas_and_the_commands` in `im-tui`
- [ ] **Step 2: run it; it fails**
- [ ] **Step 3: implement the panels; update the docs**
- [ ] **Step 4: run `cargo test -q --workspace 2>&1 | tail -n 30` and
      `scripts/prove_first_chat.py --probe-burst`; all pass. check the line
      lengths of the changed docs.**
- [ ] **Step 5: commit** `docs: describe the device link`
