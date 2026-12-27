# backup part 2: the return into the chats, implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development or superpowers:executing-plans to
> implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for
> tracking.

**Goal:** a person who lost all own devices takes the backup file and the
24 words and writes again in the old chats as the same person.

**Architecture:** the primary seals a copy of the root keys and the log
tokens with the roots key of part 1, and each own device puts it into its
files. a restored client writes a signed request into the log of each chat;
any member that is online and can write adds the new leaf and removes the
old ones in one commit, by a rule that each member checks, and answers with
a sealed welcome. from there the join of a new own device goes on as today.

**Tech Stack:** Rust, `openmls`, `chacha20poly1305`, serde JSON, SQLite
vault, GPUI, ratatui, UIKit. no new dependency.

**Spec:**
[`2026-12-26-backup-part-2-design.md`](../specs/2026-12-26-backup-part-2-design.md)

## Global Constraints

- branch `feat/backup-1`, or a new `feat/backup-2` from `master` if part 1
  merges first. the owner merges; no push without a request.
- `tnomd`, `im-wire`, and the limits of the server do not change.
- source lines at most 75 characters; [coding style](../../rules/code.md).
- values of the spec: caps name `return-v1`, wait 0 to 10 s, a new request
  after 7 days, one file in an hour, at most 5 devices of a person.
- the words, `R`, a root key, and a token never go into a log, an error
  text, or a type with `Debug`. secrets in memory are in `Zeroizing`.
- each new stored field has `#[serde(default)]`; a stored state of today
  loads with no change. an old own device ignores the new self event.
- device links stay version 1 in a chat until each other writer named
  `return-v1`: an old client refuses a leaf with version 2.
- each task updates the documents of its part in the same commit.

## Additions to the spec

the code showed four gaps. the spec gets these lines in task 1.

1. the copy also holds the **manage token** of a log, if the person has it.
   with the read and write tokens only, the loss of the only holder leaves
   a chat whose tokens nobody can change, and the lost phone keeps them.
   the copy already holds the root key, so the seal protects nothing weaker
   than before.
2. the copy also holds the **creator** of a direct chat (the rules of a
   direct chat need it) and the highest **link number** of the person.
3. a primary with no roots key (after a lost primary) must not replace the
   copy with one that has fewer chats. so a new recovery key first asks for
   the old words there; without them the client names how many chats the
   new files cannot bring back.
4. an answer that does not open gives a new request at once, but at most 3
   requests of a chat in 24 hours, so that a bad member cannot start an
   endless exchange.

## Review Focus

1. a request that is committed at the moment when the client repeats it:
   the second return removes the leaf of the first. the client must stay in
   the chat, not show "restored on another device" (task 5,
   `a_second_request_of_the_same_client_keeps_the_chat`).
2. a stop of the program or of the network at each step of a restore: the
   next start goes on and needs no words (task 5,
   `a_return_goes_on_after_a_stop`).
3. one of two servers is gone: the chats of the other server come back, and
   the client does not wait (task 5, `a_dead_server_stops_no_other_chat`).
4. a large group whose welcome does not fit one record: the tree goes to
   the server as for a device (task 4,
   `a_large_group_brings_a_person_back`).
5. an old own device that lives: it must not put the person back by the
   "lost chat" repair and start a fight of two devices (task 6,
   `an_old_device_does_not_come_back_by_itself`).

---

## Files

| file | work |
| --- | --- |
| `im-core/src/client/key_copy.rs` (new) | the content of the copy, its seal, when a new one is due |
| `im-core/src/group/device.rs`, `rules.rs` | link version 2, the case of a return |
| `im-core/src/chat_crypto/mod.rs`, `group.rs` | the commit of a return in a direct chat and in a group |
| `im-core/src/client/return_record.rs` (new) | the bytes of the request and the answer |
| `im-core/src/client/bring_back.rs` (new) | a member: keeps a request, waits, commits, answers |
| `im-core/src/client/comeback.rs` (new) | the restored client: requests, answers, joins |
| `im-core/src/client/{backup,backup_state,restore,transfer,sync,watch,state}.rs` | the joins with the code of today |
| `im-app`, `im-tui`, `im-gui`, `apps/ios` | the start after a restore, texts, forms |
| `im-evidence/tests/comeback.rs` (new) | all tests across clients |

---

### Task 1: the sealed copy in each file

**Files:**

- Create: `crates/im-core/src/client/key_copy.rs`
- Modify: `client/backup.rs`, `client/backup_state.rs`, `client/restore.rs`
  (`decode`), `client/transfer.rs` (`SelfApp`), `client/sync.rs` (`pass`),
  `docs/storage.md`, `docs/protocol.md`, `docs/code-map.md`, the spec
- Test: unit tests in `key_copy.rs`; `crates/im-evidence/tests/backup.rs`

**Interfaces:**

- Consumes: `BackupKeys { archive, roots, id }`, `Secret32`, `raw_private`,
  `load_signer`, `follow_devices`.
- Produces:
  - `struct KeyCopy { servers: Vec<CopiedServer>, chats: Vec<CopiedChat> }`
  - `struct CopiedServer { endpoint: String, pin: Token, name: String, registration: Option<Token> }`;
    the server of the self group is the first.
  - `struct CopiedChat { gid: Blob, kind: GroupKind, server: u16, root: Secret32, log: LogRef, manage: Option<Token>, peer: Option<MemberId>, creator: Option<MemberId>, number: u64 }`;
    `root` is the private key, `server` is a place in `servers`.
  - `struct SealedCopy { id: [u8; 8], at: u64, sealed: Blob }`
  - `KeyCopy::of(conn: &Connection, state: &State) -> Result<KeyCopy>`
  - `KeyCopy::seal(&self, keys: &BackupKeys, at: u64) -> Result<SealedCopy>`
  - `SealedCopy::open(&self, keys: &BackupKeys) -> Result<KeyCopy, FileError>`
  - `refresh_copy(conn: &Connection, state: &mut State, now: u64) -> Result<()>`
  - `ArchivePart::Keys(SealedCopy)`, JSON name `keys`;
    `SelfApp::KeyCopy { version: u16, copy: SealedCopy }`.
  - `BackupState` fields `copy: Option<SealedCopy>`,
    `copy_of: Option<Hash>`, `chat_at: Option<u64>`.

- [ ] **Step 1:** write the failing unit tests:
  - `a_copy_opens_with_the_words_only`: the keys of the same words open it;
    other words give `FileError::OtherKey`; a changed byte or a changed
    `at` gives `FileError::Damaged`.
  - `a_copy_of_a_full_profile_fits_an_event`: 128 chats and 8 servers with
    the longest names; the JSON of the self event is below `MAX_ENVELOPE`.
- [ ] **Step 2:** write the failing tests in `backup.rs`:
  - `each_own_device_writes_the_copy_of_the_primary`: two devices, a direct
    chat and a group; the file of the second device has a `keys` part that
    opens with the words and holds both chats, both roots, and the
    registration. the second device has no roots key.
  - `a_new_copy_comes_after_a_change`: a new chat, a left chat, a token
    rotation, a second server, and a new recovery key each change the copy;
    a message does not.
  - `a_file_is_due_soon_after_a_new_chat`: `backup_view_at` has `due` false
    59 minutes after the last file and true after 60; with no change it
    stays false until 7 days. with no folder, `remind` is true after a new
    chat.
  - `a_copy_of_an_old_key_goes_into_no_file`: after a new key on the
    primary, a second device that has only the new archive key writes no
    `keys` part until the new copy comes.
  - change `an_archive_holds_no_secret`: the search covers all parts; the
    sealed bytes of `keys` are searched as they are, and nothing is found.
- [ ] **Step 3:** run `cargo test -q -p im-core --lib client::key_copy` and
      `cargo test -q -p im-evidence --test backup`; expect FAIL.
- [ ] **Step 4:** write the module. the seal is XChaCha20-Poly1305 with a
      random nonce before the ciphertext; the associated data is
      `tnom-key-copy-v1`, the key ID, and `at` in 8 bytes. saved messages,
      closed chats, and lost chats stay out.
- [ ] **Step 5:** `refresh_copy` runs in `pass` after `follow_devices`,
      only on the primary with a roots key. `copy_of` is the SHA-256 of the
      copy with no root keys, so a quiet pass loads no signer and writes
      nothing. a new own device gets the copy with the archive key. a
      device keeps the copy with the highest `at`.
- [ ] **Step 6:** run the tests of step 3 and
      `cargo test -q -p im-evidence --test samples --test sync_cost`;
      expect PASS. add the four additions to the spec. commit.

### Task 2: the device link of version 2

**Files:**

- Modify: `crates/im-core/src/group/device.rs`, `client/state.rs`
  (`RETURN_V1`, `OWN_CAPS`), `client/transfer.rs` (both callers of
  `sign_link`), `chat_crypto/mod.rs` (`rekey_leaf`), `docs/protocol.md`
- Test: unit tests in `device.rs`; `crates/im-evidence/tests/caps.rs`

**Interfaces:**

- Produces:
  - `enum LinkKind { Device, Return }`,
    `struct Numbered { number: u64, kind: LinkKind }`
  - `DeviceLink { root, signature, numbered: Option<Numbered> }`; `None` is
    version 1.
  - `sign_numbered(root: &SignatureKeyPair, gid: &[u8], leaf: &MemberId, numbered: Numbered) -> Result<DeviceLink>`;
    `sign_link` stays for version 1.
  - `struct LeafLink { root: MemberId, number: u64, returns: bool }` and
    `link_of(leaf: &LeafNode, gid: &[u8]) -> Result<LeafLink>`; `root_of`
    gives its `root`. a leaf with no link or with version 1 has number 0.
  - `next_number(present: u64, now: u64) -> u64`, the higher of `now` and
    `present + 1`.
  - `const RETURN_V1: &str = "return-v1"`.

- [ ] **Step 1:** write the failing unit tests:
  - `a_numbered_link_reads_back`: number and kind come back from a leaf.
  - `each_signed_field_is_checked`: a change of the number, the kind, the
    group, the leaf, or the version (2 to 1 with the fields removed) is
    refused.
  - `a_link_of_version_1_has_number_zero`.
  - `the_next_number_is_always_higher`: a clock before the last number
    gives the last number plus one; `u64::MAX` gives an error, not an
    overflow.
- [ ] **Step 2:** write the failing test
      `a_chat_with_an_old_client_gets_old_links` in `caps.rs`: with one
      writer that did not name `return-v1`, a linked device has a link of
      version 1; after its caps record the next device has version 2.
- [ ] **Step 3:** run `cargo test -q -p im-core --lib group::device` and
      `cargo test -q -p im-evidence --test caps`; expect FAIL.
- [ ] **Step 4:** write it. the signed bytes are SHA-256 of
      `im-device-link-v2`, a zero byte, the group ID, the leaf key, the
      number in 8 bytes, and one byte for the kind (0 device, 1 return).
      version 1 keeps its bytes. the callers use version 2 when
      `chat_has(conn, chat, RETURN_V1)` is true.
- [ ] **Step 5:** run the tests and
      `cargo test -q -p im-evidence --test devices`; expect PASS. commit.

### Task 3: the commit of a return and its rule

**Files:**

- Modify: `crates/im-core/src/group/device.rs`, `group/rules.rs`,
  `chat_crypto/mod.rs` (`device_commit`, `open_devices`),
  `chat_crypto/group.rs` (`commit`, `open_group`), `docs/model.md`,
  `docs/protocol.md`
- Test: unit tests in `rules.rs`, `chat_crypto/tests.rs`

**Interfaces:**

- Consumes: `LeafLink`, `link_of`.
- Produces:
  - `struct Return { root: MemberId, number: u64, last: u64, staying: usize }`:
    `last` is the highest number of the leaves of the root before the
    commit, `staying` counts its old leaves after it.
  - `Change.returned: Option<&Return>`; `RuleError::Return`.
  - `return_of(before: &BTreeMap<MemberId, LeafLink>, after: &BTreeMap<MemberId, LeafLink>) -> Option<Return>`:
    the one added leaf whose link has the mark `return`.
  - `bring_back(conn: &Connection, gid: &[u8], signer: &SignatureKeyPair, package: KeyPackage, inline: usize) -> Result<Committed>`
    for both kinds of chat.
  - `struct ReplacedByReturn` (an error like `SelfRemoved`, with the new
    leaf): the commit removed the own leaf by a return of the own root.
  - `struct Opened { text: Option<OpenedText>, devices: Vec<DeviceChange>, returned: Option<MemberId> }`
    in place of the tuple of `open_devices`; `CommitInfo` gets
    `returned: Option<MemberId>`.

- [ ] **Step 1:** write the failing tests of the rule. the good case passes for
  a member with no right, in a group and in a direct chat. each of these
  gives an error:
  - `a_return_needs_a_higher_number` (equal and lower)
  - `a_return_leaves_no_old_leaf`
  - `a_return_changes_nothing_else` (title, role, an added person, a
    removed person, a second device leaf, a new name of the committer)
  - `a_removed_person_does_not_return`
  - `a_device_of_another_person_needs_a_return_link`
  - `the_own_root_does_not_return_by_its_own_leaf`
- [ ] **Step 2:** write the failing tests in `chat_crypto/tests.rs`:
  - `a_member_brings_a_person_back`, for a pair and for a group of three
    with two devices of the lost person: all members merge, the new leaf
    reads and writes, an old leaf opens nothing of the new epoch, the role
    of an owner stays.
  - `an_old_request_does_not_work_again`: after the return and a new linked
    device, the first key package is refused by the committer and by a
    member that gets a commit made with no check.
  - `an_old_leaf_learns_of_the_return`: it gets `ReplacedByReturn`, not
    `SelfRemoved`.
- [ ] **Step 3:** run
      `cargo test -q -p im-core --lib -- group::rules chat_crypto`; expect
      FAIL.
- [ ] **Step 4:** write it. in `check`, a change with `returned` takes a
      path of its own before the other rules: committer is another root,
      `number > last`, `staying == 0`, `new == old`, and `devices` holds
      one add and the removals of that root only. in a group the root must
      be in `old.roles`. a direct chat keeps the two persons (`roster`).
      today `open_devices` refuses a commit that removes the own leaf when
      the sender is not the own root; a valid return is the one exception.
      the rule runs before that error in both kinds.
- [ ] **Step 5:** run the tests again, then
      `cargo test -q -p im-evidence --test groups --test devices --test direct_chat`;
      expect PASS. commit.

### Task 4: a member brings the person back

**Files:**

- Create: `crates/im-core/src/client/return_record.rs`,
  `client/bring_back.rs`, `crates/im-evidence/tests/comeback.rs`
- Modify: `client/state.rs`, `client/sync.rs` (`receive`, `pass`),
  `client/group.rs` (`receive_group`), `client/transfer.rs` (`added`),
  `client/tree_object.rs` (`Held`), `client/names.rs`, `client/watch.rs`,
  `docs/protocol.md`, `docs/architecture.md`, `docs/code-map.md`

**Interfaces:**

- Consumes: `bring_back`, `link_of`, `chat_has`, `WelcomeAccess`.
- Produces:
  - a request record: magic `IMRQ`, then the bytes of the key package. an
    answer record: magic `IMRA`, the 32 bytes of the new leaf, then the
    sealed answer.
  - `request_record(package: &KeyPackage) -> Result<Blob>`,
    `read_request(gid: &[u8], payload: &[u8]) -> Option<Request>`,
    `struct Request { package: Blob, leaf: MemberId, root: MemberId, number: u64 }`;
    `read_request` checks the package, its signature, and the link.
  - `struct Answer { welcome: Blob, access: WelcomeAccess, caps: Vec<(MemberId, BTreeSet<String>)> }`,
    `seal_answer(conn: &Connection, gid: &[u8], leaf: &MemberId, answer: &Answer) -> Result<Blob>`,
    `open_answer(conn: &Connection, gid: &[u8], leaf: &MemberId, payload: &[u8]) -> Result<Option<Answer>>`;
    none when the answer is for another leaf.
  - `Chat.returns: Vec<ReturnAsk>`,
    `struct ReturnAsk { request: Request, due_at: u64 }`;
    `PendingCommit.returned: Option<MemberId>`.
  - `Client::bring_back_due(&mut self, id: &str, now: u64) -> Result<()>`
    and the test hook `set_return_wait(Duration)`.
  - `GroupEvent::Returned { root: MemberId }`;
    `ChatView.return_waits: Vec<String>`, the names of the writers with an
    old client.

- [ ] **Step 1:** write the test helper
  `ask_back(fixture, lost: &Client, id: &str) -> Result<LostLeaf>`: it
  takes the root and the tokens from the vault of a client, makes a leaf,
  and appends the request. write the failing tests in `comeback.rs`:
  - `a_peer_brings_the_other_person_back`: the answer opens with the new
    leaf only, the welcome joins, the peer shows one line `Returned` and no
    device lines, and the verified mark stays.
  - `any_member_brings_a_person_back`: a member with no right in a group of
    four; the owner returns as the owner.
  - `two_members_make_one_return`: both waits end before the next sync; one
    commit merges, the other client drops its own and makes no second one.
  - `a_request_waits_for_an_old_client`: a writer without `return-v1`; no
    commit, and `return_waits` names the person; after its caps record the
    return goes on. the caps of the lost person do not count.
  - `a_removed_person_gets_no_answer`, also when the removal comes after
    the request and before the wait ends.
  - `the_last_request_counts`: of two requests in one read, only the one
    with the higher number is used.
  - `a_large_group_brings_a_person_back`: with `set_inline` at a low limit,
    the tree goes to a transfer log and the answer has an `IMW3` welcome.
- [ ] **Step 2:** run `cargo test -q -p im-evidence --test comeback`;
      expect FAIL.
- [ ] **Step 3:** write it. a chat keeps one request of each root, the one
      with the highest number, and only when the number is above the
      present ones. `due_at` is a random time of 0 to 10 s after the read.
      at `due_at` the client reads the log, checks again, and commits as
      the one pending commit of the chat. a request of the own root is
      ignored. a merged return, a removal, or 14 days drop it.
- [ ] **Step 4:** the answer goes out by the outbox after the merge, as
      `transfer::added` does for a device, with the current tokens (the
      manage token only if the person may hold it). `Held` gets a variant
      for an answer whose tree is not uploaded yet; its tree reference uses
      `SELF_SECRET`, as the answer is sealed.
- [ ] **Step 5:** a holder of the manage token starts the same rotation as
      after a removed device. while a request waits for `due_at`,
      `WatchPlan.polled` is true; one that waits for an old client gives no
      poll.
- [ ] **Step 6:** run the tests, then
      `cargo test -q -p im-evidence --test caps --test groups --test watch`
      and
      `cargo test -q -p im-core --lib -- client::tree_object client::watch`;
      expect PASS. commit.

### Task 5: the restored client comes back by itself

**Files:**

- Create: `crates/im-core/src/client/comeback.rs`
- Modify: `client/restore.rs`, `client/state.rs`, `client/transfer.rs`
  (`join_direct`, `join_group_chat` usable from outside), `client/sync.rs`,
  `client/watch.rs`, `client/backup_state.rs`, `docs/architecture.md`,
  `docs/storage.md`, `docs/code-map.md`
- Test: `crates/im-evidence/tests/comeback.rs`, `backup.rs`

**Interfaces:**

- Consumes: `KeyCopy`, `request_record`, `open_answer`, `sign_numbered`,
  `join_restored`.
- Produces:
  - `restore(vault, input, key) -> Result<Restore>`,
    `struct Restore { chats: usize, returning: usize }`. with a copy it
    also writes the state, in the same transaction.
  - `State.returning: Vec<Returning>`;
    `struct Returning { gid: Blob, kind: GroupKind, root: MemberId, gateway: GatewayId, log: LogRef, manage: Option<Token>, peer: Option<MemberId>, creator: Option<MemberId>, number: u64, asks: Vec<Ask>, state: ReturnState }`,
    `struct Ask { leaf: MemberId, at: u64, seq: Option<u64> }`.
  - `enum ReturnState { Waiting, NeedsInvitation, Gone }`;
    `ChatView.returning: Option<ReturnState>`;
    `Client::returning(&self) -> Result<usize>`.
  - `Client::comeback_at(&mut self, now: u64) -> Result<()>`, called in
    `pass` after the chats.
  - `Problem::Replaced` of a chat, set by `ReplacedByReturn` (task 6 shows
    it).

- [ ] **Step 1:** write the helper
  `restored(fixture, file, words) -> Result<Client>` and the failing tests:
  - `a_full_loss_and_a_full_return`: two servers, a direct chat and a
    group; restore, sync all, text in both directions; the old leaves are
    gone, the verified mark, aliases, own name, and old history are in the
    live chats, and one line shows the gap. no voucher and no code is used.
  - `the_file_of_a_second_device_is_enough`.
  - `the_only_owner_returns_and_changes_the_tokens`: the old tokens are
    refused by the server after it.
  - `the_restored_profile_has_a_self_group_and_keys`: it is the primary,
    `backup_keys` has the roots key, a new device links, and `backup_view`
    has `offer` and `stale`.
  - `old_tokens_ask_for_an_invitation`: a rotation after the last file, and
    a reader; both show `NeedsInvitation` and keep the history, and the
    other chats return.
  - `a_dead_server_stops_no_other_chat`, `a_return_goes_on_after_a_stop`
    (after the restore, after the request, and after the answer).
  - `a_request_comes_again_after_a_week`: none at 6 days, one at 7, with a
    higher number, also with a clock that went back.
  - `a_false_answer_is_asked_again`: an answer that does not open, or a
    welcome of a group with another ID, an unknown peer, or without the
    root, joins nothing and gives a new request; the fourth in 24 hours
    does not go out.
  - `a_second_request_of_the_same_client_keeps_the_chat`.
  - `a_file_of_part_1_gives_the_history_only`: with
    `samples/archive-1.tnombackup`; no state is written, and the setup asks
    for a server as today.
  - `a_profile_with_no_registration_returns_with_no_self_group`.
- [ ] **Step 2:** run `cargo test -q -p im-evidence --test comeback`;
      expect FAIL.
- [ ] **Step 3:** write the restore: a vault that already has a state is
      refused before a change. it stores the servers, the roots
      (`keep_signer`), one `Returning` for each chat of the copy, and the
      keys of the typed words with `stale` set. a chat that is only in the
      archive stays as in part 1.
- [ ] **Step 4:** write the requests: a new leaf key, a key package, and a
      link with `Return` and `next_number`. the leaf and `seq` are saved
      before and after the append, so a stop repeats no request that the
      server has. zero write tokens or `Unauthorized` give
      `NeedsInvitation`; a log that the server does not know gives `Gone`;
      other errors are tried in the next pass.
- [ ] **Step 5:** read the log from the `seq` of the first ask, together
      with the ready logs and in the watch. a good answer goes through
      `ChatOffer` (from the copy and the archived names) into `join_direct`
      or `join_group_chat`; then `join_restored` moves the history. the
      keys of the other asks stay for 14 days: a return by one of them
      joins again and is no `Replaced`. a chat in which none of the first 3
      MLS records after the join opens asks again.
- [ ] **Step 6:** the holder of the manage token starts a rotation after
      its return when no other member can hold it. the self group comes
      from `retry_self`.
- [ ] **Step 7:** run the tests, then
      `cargo test -q -p im-evidence --test backup --test devices --test samples --test history_move`
      and `cargo test -q -p im-core --lib -- client::state client::watch`;
      expect PASS. commit.

### Task 6: old devices, and a lost primary

**Files:**

- Modify: `client/bring_back.rs`, `client/transfer.rs` (`lost`,
  `detects_loss`), `client/backup_state.rs`, `client/key_copy.rs`,
  `client/devices.rs`, `docs/model.md`, `docs/threat-model.md`
- Test: `crates/im-evidence/tests/comeback.rs`

**Interfaces:**

- Consumes: `ReplacedByReturn`, `SealedCopy::open`.
- Produces:
  - `State.replaced_at: Option<u64>`;
    `Client::replaced(&self) -> Result<bool>`.
  - `Client::take_roots(&mut self, key: &RecoveryKey) -> Result<Roots>`:
    the primary with no roots opens its copy; gives `Roots { chats, kept }`
    (`kept`: the chats that only a later restore brings back), or
    `FileError::OtherKey`, or `DeviceProblem::NoCopy`.
  - `Client::chats_without_root(&self) -> Result<usize>`;
    `BackupView.words_needed: bool`.
  - `Client::set_recovery_key_with_loss(&mut self, key: &RecoveryKey) -> Result<()>`;
    `set_recovery_key` gives `DeviceProblem::NoRoots` when a root is
    missing.
  - `ChatView.unproved: Option<String>`: this client came back into a
    group, and no known person but the maker of the welcome wrote since;
    the name of the maker. none in a direct chat, and in a group of two
    persons when the archive knows no others.

- [ ] **Step 1:** write the failing tests:
  - `a_group_is_unproved_until_a_second_person_writes`: the name of the
    maker after the return and after a text of the maker, none after a text
    of another known member, and the same after a new start.
  - `an_old_device_shows_the_restore`: both old devices show `Replaced` in
    each chat, `replaced` is true, and a send is refused with a problem,
    not kept as queued.
  - `an_old_device_does_not_come_back_by_itself`: ten syncs of all clients;
    no `Lost` event, no new commit in the logs.
  - `the_words_make_a_living_device_a_full_primary`: the first primary is
    removed by the second device; `words_needed` is true; wrong words give
    `OtherKey` and change nothing; the right words let it link a new device
    that joins each chat.
  - `a_primary_with_no_roots_keeps_the_good_copy`: `refresh_copy` and
    `set_recovery_key` do not replace it; the call with loss makes a copy
    of the chats that have a root.
- [ ] **Step 2:** run `cargo test -q -p im-evidence --test comeback`;
      expect FAIL.
- [ ] **Step 3:** write it. `ReplacedByReturn` goes to `Problem::Replaced`,
      never to `transfer::lost`, and it clears the queue of the chat.
- [ ] **Step 4:** run the tests and
      `cargo test -q -p im-evidence --test devices --test backup`; expect
      PASS. commit.

### Task 7: the worker and the terminal

**Files:**

- Modify: `crates/im-app/src/worker.rs`, `state.rs`, `action.rs`,
  `backup.rs`, `crates/im-tui/src/setup.rs`, `app.rs`, `view/`,
  `docs/usage.md`, `docs/features.md`
- Test: unit tests in `im-app/src/worker.rs`, `im-app/src/state.rs`;
  `im-tui/src/setup.rs` and its screen tests

**Interfaces:**

- Consumes: `Restore`, `ReturnState`, `Client::returning`, `replaced`,
  `take_roots`, `return_waits`.
- Produces: `Command::TakeRoots { key: RecoveryKey }`,
  `Event::RootsTaken(Result<Roots, &'static str>)`,
  `Snapshot.returning: usize`, `Snapshot.replaced: bool`, and the functions
  `return_line(&ChatView) -> Option<String>` and
  `return_status(&Snapshot) -> Option<String>`, so that the three clients
  show the same words.

the guide of a restore, one text for all clients
(`im_app::recovery::RETURN_GUIDE`, a title and its lines):

- where: a short form of two lines on the restore form, before the words;
  the whole guide opens by itself one time after a restore with keys, and
  again from the status "Coming back to 7 chats" and from the backup page
  (terminal: the command `/restore`). it closes with one key or button and
  does not stop the return.
- short form:
  `Your old messages show at once. Then tnom returns to your chats by itself; this can take from minutes to days.`
- title: `What happens now`
  1. `Your old messages are here. You can read them without a network.`
  2. `tnom asks each chat to let you back in. Nobody has to approve it, but one member who can write has to be online. This can take from minutes to days.`
  3. `Until then you can read a chat, but not write in it. You can close tnom; it goes on at the next start.`
  4. `Your other devices leave the chats. Link them again from this one.`
  5. `Messages between the last backup and your return do not come back.`
  6. `In a group, wait until a second member writes before you remove somebody. Then you know that the group is the real one. A device that you link gets the group after that, too.`
  7. `If a chat says "Ask a member for a new invitation", its keys changed after the backup. The old messages stay here. A chat that is newer than the backup is not here.`
  8. `When your chats are back, make a new recovery key and save a new backup. The lost device knows the old key, and the old file cannot bring you back a second time.`
- a file of part 1 (no keys) shows one line in place of the guide:
  `This file has the old messages only. Ask a member of each chat for a new invitation.`

exact texts:

| place | text |
| --- | --- |
| status | `Coming back to 7 chats` (`1 chat`) |
| chat that waits | `Waiting for a member to come online` |
| chat with old tokens | `Ask a member for a new invitation` |
| chat with no log | `This chat is no longer on the server` |
| member's chat, old client | `NAME can come back after OTHER updates tnom` |
| line for the members | `NAME came back with a recovery key. The old devices are removed` |
| line for the gap | `Messages between the last backup and your return are not here` |
| removal in an unproved group | `This group is not confirmed yet. Wait for a message from someone other than NAME, or the others may lose access` (`NAME` let the person in) |
| old device | `This profile was restored on another device` |
| restore form | `All your other devices leave the chats. If one still works, link a new device from it instead` |
| recovery key | `The file and these words together give full access to your chats` |
| after a return, until a new file is written | `Save a new backup now. The old file cannot bring you back a second time` |
| after a new key | `Destroy the old files and the old words` |
| backup setup, limits | `A chat comes back when another member who can write is online; a chat newer than the last file needs a new invitation` |

- [ ] **Step 1:** write the failing tests:
      `a_restore_with_keys_opens_the_client` (no `NeedsSetup` event; the
      snapshot has the count), `a_restore_of_part_1_goes_to_the_setup`,
      `each_return_state_has_its_line`,
      `a_replaced_profile_has_no_composer`,
      `the_guide_opens_once_after_a_restore` (it opens again from the
      status and by `/restore`, not at the next start, and a file of part 1
      shows its line), `a_removal_in_an_unproved_group_asks_first` (the
      first try shows the text and removes nobody; a confirmation removes;
      a proved group shows the form of today), and in the terminal
      `the_restore_form_warns_about_the_other_devices` and
      `the_devices_form_takes_the_old_words`.
- [ ] **Step 2:** run `cargo test -q -p im-app --lib` and
      `cargo test -q -p im-tui`; expect FAIL.
- [ ] **Step 3:** write it. with `Restore.profile` (the file made a
      profile, also one with no chat to come back into) the worker opens
      the client from the same vault and starts the sync; the wait for the
      network does not hold the screen of the history.
- [ ] **Step 4:** run the tests again; expect PASS. commit.

### Task 8: the Mac and the iPhone

**Files:**

- Modify: `crates/im-gui/src/views/onboarding.rs`, `sidebar.rs`, the
  settings and backup views, `crates/im-gui/src/model/header.rs`,
  `apps/ios/rust/src/`, `apps/ios/native/`, `docs/features.md`
- Test: `cargo test -q -p im-gui --lib`, the Rust tests of `apps/ios/rust`,
  the native settings contract tests

**Interfaces:**

- Consumes: all of task 7. no client makes a text of its own.

- [ ] **Step 1:** write the failing tests: `im-gui`:
      `a_returning_chat_shows_its_line`,
      `the_guide_opens_once_after_a_restore`,
      `the_restore_form_warns_about_the_other_devices`,
      `the_words_field_shows_when_roots_are_missing`,
      `a_removal_in_an_unproved_group_asks_first`; the iPhone contract: the
      snapshot carries `returning` and `replaced`, a chat carries its
      return line, the guide comes from the shared text, and the backup
      page takes the old words.
- [ ] **Step 2:** run them; expect FAIL.
- [ ] **Step 3:** write the views in the places where part 1 shows a
      restored chat, the backup page, and the devices page. the iPhone
      reminder after a new chat uses `BackupView.remind`.
- [ ] **Step 4:** run the tests,
      `cargo build --locked -p im-gui -p im-tui`, and `make ios-build`;
      expect PASS. commit.

### Task 9: samples, documents, and the full check

**Files:**

- Create: `samples/archive-1-keys.tnombackup`
- Modify: `crates/im-evidence/tests/samples.rs`, `ABOUT.md`, `README.md`,
  `AGENTS.md` (table), `docs/agent-start.md`, `docs/usage.md`,
  `docs/threat-model.md`, `docs/release.md` (scenario 16),
  `docs/backlog.md`, `docs/superpowers/README.md`, `TESTING.md`

- [ ] **Step 1:** write `the_sample_archive_of_part_2_reads`; make the
      sample with test keys and a test server only, by the command in
      `docs/release.md`. run the test on both samples; expect PASS.
- [ ] **Step 2:** write `no_secret_goes_into_a_log`: a restore and a return
      with the log at level `trace`; the log has none of the words, roots,
      or tokens in raw, base64url, and hex form. a control search finds the
      gateway name.
- [ ] **Step 3:** read each document of the list against the code. the
      threat model gets the section "threats" of the spec. `ABOUT.md` and
      `docs/usage.md` name what does not come back, and that a reader with
      an old client loses the group at a return, because it sends no caps.
- [ ] **Step 4:** run one time: `cargo fmt --all --check`, Clippy as in
      `AGENTS.md`, `caffeinate -i cargo test -q --workspace`, the iPhone
      build, and `scripts/check-md.sh`; expect no failure. commit.
- [ ] **Step 5:** give the owner the live check of scenario 16: two servers
      or one, a direct chat with a second person, a group, a file, a new
      profile from the file and the words, and one member who can write
      online.

## Links and references

- [design of part 2](../specs/2026-12-26-backup-part-2-design.md)
- [plan of part 1](2026-12-26-backup-part-1.md)
- [model: chats, people, devices](../../model.md)
- [stages](../README.md)
