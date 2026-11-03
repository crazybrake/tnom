# groups foundation implementation plan

> for agentic workers: use superpowers:subagent-driven-development or
> superpowers:executing-plans for these tasks. use checkbox steps to track
> implementation and verification.

**goal:** move direct chats to the group model: an identity for each
chat, a log for each chat on the server, join boxes, and a new profile
format.

**architecture:** the server replaces queues and grants with group logs
and join boxes. the client replaces the one identity and the one incoming
queue with an identity and a log for each chat. a direct chat is an MLS
group of two with the extension `im.group.v1`. the creator commits; the
joiner sends a join request and gets a welcome in its reply log.

**tech stack:** Rust, OpenMLS 0.9.2, SQLCipher, rustls, XChaCha20-Poly1305
from the `chacha20poly1305` crate, SHA-256 from `sha2`.

**spec:** `docs/superpowers/specs/2026-11-03-groups-design.md`, phase 1.

## global constraints

- the project rules in `AGENTS.md`: 75-character lines, short comments,
  English with simple wording, and the commit message format.
- each task ends with `cargo fmt --all --check`,
  `cargo clippy --locked --workspace --all-targets -- -D warnings`, and
  `cargo test --locked --workspace`, all passing.
- protocol version becomes 2. a request with version 1 gets `Invalid`.
- the server stores only hashes of tokens: SHA-256 of the token bytes.
- record retention is 14 days, and each log has at most 64 MiB of record
  payload. the oldest records go first.
- each join box: at most 64 open requests, 8 KiB for each request.
- IDs and tokens are random 32-byte values from `random_bytes`.
- the vault is the only client store. no new plaintext file.
- an old profile has the record `client-state-v1`. opening it gives the
  error `OldProfile` with the text "This profile was made by an older
  version; create a new profile".
- the contact code prefix is `im2:`, and its binary magic is `IMCON002`.
  `im1:` gives "This invitation was made by an older version".
- no identity, credential, or signature key is shared between chats.
- the user interface text stays English, and names come from
  `im_core::brand`.

## decisions this plan adds

- `CreateLog` and `CreateJoinBox` keep the server admission rule of today:
  they need the server enrollment token. all clients of one server have
  the same token, so it links nothing. the spec table said "none; rate
  limited", and task 10 corrects the spec.
- a new `CheckEnrollment` operation lets setup check the enrollment token
  with no log.
- the reply box of a joiner is an ordinary log that the joiner creates.
- `ChatId` becomes a random local value. it is not the MLS group ID, so
  a chat has an ID before its group exists.
- the MLS extension type of `im.group.v1` is `0xF0A1`, in the private
  range. each key package and leaf must list it in its capabilities.
- the partial measures against address linking (one connection for each
  log, random read order) go to the phase 3 plan.

## review focus

each line has a test in the named task.

1. a join request that the server stores twice, or that an attacker
   replays, adds the person once (task 6).
2. a contact code that was already used: the joiner gets a clear failure
   and not a chat that waits for all time (task 6).
3. a client that stops after `Append` and before it saves its state sends
   the message again; the peer shows it once (task 7).
4. a record that cannot be decrypted, such as one from an earlier epoch
   beyond the kept keys, does not stop the processing of later records
   (task 7).
5. a profile from the previous version never opens as an empty new
   profile (task 4).

---

### task 1: protocol version 2 types

**files:**

- modify: `crates/im-wire/src/lib.rs`
- test: `crates/im-wire/tests/frames.rs`

**interfaces:**

- produces, in `im_wire`:

  ```rust
  pub type LogId = Fixed<32>;
  pub type Hash = Fixed<32>;
  pub enum Operation {
      CheckEnrollment { enrollment: Token },
      CreateLog { enrollment: Token, read_hash: Hash,
          write_hash: Hash, manage_hash: Hash, epoch: u64 },
      Append { log: LogId, write: Token, record: Blob,
          commit_epoch: Option<u64> },
      Fetch { log: LogId, read: Token, after: u64, limit: u32 },
      CreateJoinBox { enrollment: Token, log: LogId, manage: Token },
      PostJoin { join_box: LogId, write: Token, request: Blob },
      FetchJoins { log: LogId, manage: Token, join_box: LogId,
          after: u64 },
      CloseJoinBox { log: LogId, manage: Token, join_box: LogId },
  }
  pub struct Record { pub seq: u64, pub stored_at: u64,
      pub payload: Blob }
  pub struct JoinEntry { pub number: u64, pub request: Blob }
  pub enum Reply {
      Done,
      Log { log: LogId },
      Appended { seq: u64 },
      Records { records: Vec<Record>, oldest: u64 },
      JoinBox { join_box: LogId, write: Token },
      Posted { number: u64 },
      Joins { requests: Vec<JoinEntry> },
  }
  ```

  `Code` gets `StaleEpoch` and `Closed`. `Operation::kind()` names each
  new variant in snake case. the old variants are removed.
- produces: `MAX_JOIN_REQUEST: usize = 8192`, `MAX_FETCH: u32 = 32`.

- [ ] **step 1: write the failing tests**

  - `version_two_is_required`: a request with `version: 1` fails to
    decode, and `version: 2` decodes.
  - `each_operation_round_trips_exactly`: one value for each variant.
  - `unknown_fields_and_old_operations_are_rejected`: `"op": "put"` and
    an extra field fail.
  - `join_request_above_8192_bytes_is_rejected` by `Blob` validation for
    `PostJoin`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement the types**

  keep the strict decoding rules of `docs/protocol.md`. the server and
  client do not compile after this step; tasks 2 and 5 fix them. so
  commit tasks 1 and 2 together.

- [ ] **step 4: run `cargo test -p im-wire` and see it pass**

### task 2: server logs and join boxes

**files:**

- modify: `crates/im-server/src/lib.rs`, `crates/im-server/src/main.rs`
  (only for the changed `QueueService` name, if any)
- replace: `crates/im-server/tests/queue.rs` with
  `crates/im-server/tests/logs.rs`

**interfaces:**

- consumes: task 1.
- produces: `QueueService::new(vault, enrollment)` and
  `QueueService::handle(request) -> Response` stay. a test helper
  `QueueService::set_clock(fn() -> u64)` exists only with
  `cfg(any(test, feature = "test-clock"))`.

- [ ] **step 1: write the failing tests in `tests/logs.rs`**

  - `create_log_needs_enrollment`
  - `append_and_fetch_keep_order_and_numbers`: seq 1, 2, 3; `after`
    and `limit` work; `oldest` is 1.
  - `wrong_tokens_are_unauthorized` for read, write, and manage.
  - `one_commit_for_each_epoch`: a log made with epoch 0 accepts
    `commit_epoch: Some(0)`, then refuses `Some(0)` with `StaleEpoch`,
    then accepts `Some(1)`. `None` is always accepted.
  - `records_older_than_14_days_are_removed`, with the test clock.
  - `a_log_above_64_mib_drops_the_oldest_records`, and `oldest` moves.
  - `join_box_accepts_requests_until_closed`: after `CloseJoinBox`,
    `PostJoin` gets `Closed`.
  - `join_box_limits`: request 65 gets `Quota`; a request above 8192
    bytes gets `Invalid`.
  - `fetch_joins_needs_the_manage_token_of_its_log`.
  - `tokens_are_stored_only_as_hashes`: scan the vault rows for the raw
    token bytes; none.
  - `version_one_requests_are_invalid`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

  replace the queue tables with `logs` (id, hashes, epoch, bytes),
  `records` (log, seq, stored_at, payload), `join_boxes` (id, log,
  write hash, open), and `join_requests`. run each operation in one vault
  transaction, as now. remove old records when a log is touched.

- [ ] **step 4: run `cargo test -p im-server` and see it pass**

- [ ] **step 5: commit tasks 1 and 2 together**

### task 3: an identity for each chat

**files:**

- create: `crates/im-core/src/group/mod.rs`,
  `crates/im-core/src/group/identity.rs`,
  `crates/im-core/src/group/extension.rs`
- modify: `crates/im-core/src/chat_crypto.rs`,
  `crates/im-core/src/identity.rs`, `crates/im-core/src/lib.rs`

**interfaces:**

- produces, in `im_core::group`:

  ```rust
  pub struct MemberId(pub Token); // the random credential value
  pub fn new_identity(conn: &Connection)
      -> Result<(SignatureKeyPair, CredentialWithKey, MemberId)>;
  pub fn load_signer(conn: &Connection, public: &[u8])
      -> Result<SignatureKeyPair>;
  pub const EXTENSION_TYPE: u16 = 0xF0A1;
  pub enum GroupKind { Direct, Group }
  pub struct GroupState { pub version: u16, pub kind: GroupKind,
      pub read: Token, pub write: Token }
  impl GroupState {
      pub fn to_extension(&self) -> Result<Extension>;
      pub fn from_group(group: &MlsGroup) -> Result<GroupState>;
  }
  ```

- changes `chat_crypto` so that `create`, `join`, `seal`, and `open` take
  the chat signer as a parameter and never call `load_identity`.
  `create` puts `GroupState` in the group context and lists
  `EXTENSION_TYPE` in the capabilities.
- removes `load_identity` and the profile-wide identity records.
  `verification_code(own, peer)` stays and uses `MemberId` values.

- [ ] **step 1: write the failing tests**

  - `each_identity_is_new`: two calls give different keys and member IDs.
  - `a_signer_reopens_from_the_vault`.
  - `group_state_round_trips_through_a_real_group`: create, then
    `from_group` gives the same tokens and kind.
  - `a_key_package_without_the_extension_capability_cannot_join`.
  - adapt the `chat_crypto` unit tests to signers that each test makes.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

  store each signer with `SignatureKeyPair::store` in the MLS storage of
  the vault. the credential is `BasicCredential` with the 32 random bytes
  of the member ID.

- [ ] **step 4: run `cargo test -p im-core --lib` and see it pass**

- [ ] **step 5: commit**

### task 4: profile format 2

**files:**

- modify: `crates/im-core/src/client/state.rs`,
  `crates/im-core/src/client.rs`
- test: `crates/im-evidence/tests/profile.rs`

**interfaces:**

- produces: `STATE = "client-state-v2"`; `ClientProblem` gets
  `OldProfile`, with the text in the global constraints.
- produces the stored types:

  ```rust
  struct State { connection: ConnectionInfo, enrollment: Token,
      chats: Vec<Chat>, outbox: Vec<Outgoing>, processed: Vec<Seen> }
  struct LogRef { log: LogId, read: Token, write: Token }
  enum Stage {
      Creating { join_box: LogId, manage: Token, secret: [u8; 32] },
      Joining { reply: LogRef }, Ready, Closed }
  struct Chat { id: ChatId, group: Option<Vec<u8>>, signer: Vec<u8>,
      own: MemberId, peer: Option<MemberId>, log: Option<LogRef>,
      manage: Option<Token>, cursor: u64, stage: Stage,
      verified: Option<Compared>, candidate: Option<MemberId>,
      messages: Vec<History>, draft: String, label: Option<String>,
      read_count: Option<u64>, problem: Option<Problem> }
  ```

  `ChatView`, `MessageView`, and `Snapshot` keep their fields, so
  `im-app` and `im-tui` do not change in this task.
- changes: `Client::initialize(vault, mailbox, connection, enrollment)`
  calls `CheckEnrollment` and stores the enrollment token. it creates no
  log.

- [ ] **step 1: write the failing tests in `tests/profile.rs`**

  - `a_new_profile_has_no_chats_and_no_server_log`.
  - `setup_with_a_wrong_enrollment_token_fails_and_stores_nothing`.
  - `an_old_profile_gives_old_profile`: write a `client-state-v1`
    record into a new vault, then `Client::open` fails with
    `OldProfile`, and the vault is unchanged.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement the new state and `initialize`**

  remove the queue, grant, and invitation code of the old model from
  `client.rs` and `client/`. the methods that task 6 and task 7 rebuild
  return `Err(anyhow!("not available"))` until then, so the workspace
  builds.

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 5: the contact code and the join request

**files:**

- replace: `crates/im-core/src/invite.rs` with
  `crates/im-core/src/group/contact.rs`
- replace: `crates/im-core/tests/invites.rs` with
  `crates/im-core/tests/contact.rs`

**interfaces:**

- produces:

  ```rust
  pub struct ContactCode { pub endpoint: String, pub pin: Token,
      pub join_box: LogId, pub write: Token, pub secret: [u8; 32],
      pub expires_at: u64 }
  impl ContactCode {
      pub fn encode(&self) -> Result<Zeroizing<String>>;
      pub fn decode(text: &str, now: u64) -> Result<ContactCode>;
  }
  pub struct JoinRequest { pub key_package: Vec<u8>,
      pub reply: LogRef }
  pub fn seal_request(secret: &[u8; 32], request: &JoinRequest)
      -> Result<Vec<u8>>;
  pub fn open_request(secret: &[u8; 32], bytes: &[u8])
      -> Result<JoinRequest>;
  ```

  the code lives 24 hours. the request key is SHA-256 over
  `"im-join-request-v1\0"` and the secret. the request uses
  XChaCha20-Poly1305 with a random 24-byte nonce in front.
  `JoinProblem::Invalid` covers each decode failure; `im1:` gives
  `JoinProblem::OldFormat` with the text in the global constraints.

- [ ] **step 1: write the failing tests**

  - `a_code_round_trips_and_is_canonical`.
  - `changed_truncated_or_padded_codes_fail`.
  - `an_expired_code_fails`.
  - `an_old_code_names_the_old_format`.
  - `a_request_opens_only_with_its_secret`, and a changed byte fails.
  - `a_request_above_8192_bytes_cannot_be_sealed`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 6: create and join a direct chat

**files:**

- modify: `crates/im-core/src/client.rs`,
  `crates/im-core/src/client/processing.rs`
- test: `crates/im-evidence/tests/direct_chat.rs` (rewrite)

**interfaces:**

- consumes: tasks 1 to 5.
- produces: `Client::create_contact(&mut self) -> Result<String>`
  replaces `create_invitation`. `Client::join(&mut self, text: &str)
  -> Result<ChatId>` replaces `import_invitation`. `Client::sync` handles
  the stages `Creating` and `Joining`.
- the flow, for the creator in `sync`:
  1. `FetchJoins` for each `Creating` chat.
  2. open each request with the secret. skip a request that does not
     open, and one with a key package that is already in the group.
  3. add the first valid one with a commit. `Append` it with
     `commit_epoch: Some(0)`.
  4. `Append` the welcome to the reply log of the joiner.
  5. `CloseJoinBox`, and move the chat to `Ready`.
- for the joiner in `sync`: `Fetch` the reply log, join with the
  welcome, read `GroupState` for the log tokens, and move to `Ready`.
- `ChatView.setup` maps `Creating` and `Joining` to `Setup::Pending`,
  `Ready` to `Setup::Ready`, and `Closed` to `Setup::Expired`.

- [ ] **step 1: write the failing tests**

  - `contact_join_sync_gives_two_ready_chats` with the in-process
    service of the current test file.
  - `the_same_request_twice_adds_the_person_once` (review focus 1).
  - `a_used_code_fails_with_a_clear_reason` (review focus 2): a second
    joiner gets `Closed` from `PostJoin`, and `join` returns
    `JoinProblem::Used` with "This invitation was already used".
  - `own_code_is_refused` with `JoinProblem::OwnInvitation`.
  - `each_chat_has_its_own_identity`: two chats of one profile have
    different signer keys and member IDs, and the peer sees different
    member IDs.
  - `verification_codes_match_on_both_sides`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 7: messages on the chat log

**files:**

- modify: `crates/im-core/src/client.rs`,
  `crates/im-core/src/client/processing.rs`,
  `crates/im-core/src/client/state.rs`
- test: `crates/im-evidence/tests/direct_chat.rs`,
  `crates/im-evidence/tests/chat_view.rs`

**interfaces:**

- consumes: task 6.
- produces: `Client::send`, `Client::sync`, `Client::verify`,
  `Client::set_draft`, `Client::rename`, `Client::mark_read`, and
  `Client::snapshot` work as before for direct chats.
- the flow:
  - `send` seals a text with a random 16-byte message ID, saves it in
    the outbox, then `Append`s it. `Appended` sets `ServerAccepted`.
  - `sync` fetches each `Ready` log after the cursor. it skips records
    from the own leaf. it stores each new text once by message ID, and
    sends a receipt for it.
  - a receipt sets `PeerReceived`.
  - the cursor and the processed records change in the same vault
    transaction as the history.

- [ ] **step 1: write the failing tests**

  - `text_and_receipt_go_both_ways_on_the_log`.
  - `a_resent_message_after_a_stop_shows_once` (review focus 3): stop
    the client after `Append` and before its transaction ends, by a
    failing mailbox, then reopen and sync.
  - `a_bad_record_does_not_stop_later_records` (review focus 4): put a
    random blob in the log between two texts.
  - `history_survives_reopen_with_a_cursor`.
  - `missed_records_after_retention_mark_the_chat`: with the server test
    clock, `oldest` is greater than the cursor plus 1, and the chat gets
    the problem `RetentionExpired`.
  - keep the current `chat_view` tests for time, names, unread, and read
    markers.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 8: the client layers use the new core

**files:**

- modify: `crates/im-app/src/worker.rs`, `crates/im-app/src/commands.rs`,
  `crates/im-app/src/state.rs`, `crates/im-net/src/mailbox.rs`,
  `crates/im-tui/src/view/feed.rs`
- test: the current tests of `im-app` and `im-tui`

**interfaces:**

- consumes: task 7.
- produces: the command `/contact` replaces `/invite` in the registry,
  with the summary "create a code for a new direct chat".
  `Command::CreateInvite` becomes `Command::CreateContact`. the worker
  maps `OldProfile`, `JoinProblem::OldFormat`, and `JoinProblem::Used`
  to their texts.

- [ ] **step 1: change the tests first**

  rename `/invite` to `/contact` in the command tests, the screen tests,
  and the key tests. add `old_profile_shows_its_reason` to
  `crates/im-app/tests/state.rs` and `a_used_code_shows_its_reason`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

- [ ] **step 4: run the workspace tests and see them pass**

- [ ] **step 5: commit**

### task 9: TLS tests and the real terminal proof

**files:**

- modify: `crates/im-evidence/tests/tls_chat.rs`,
  `crates/im-net/tests/tls.rs`, `scripts/prove_first_chat.py`

- [ ] **step 1: change the tests to the new operations**

  `tls_chat.rs` runs `create_contact`, `join`, text, and receipts over a
  real TLS socket.

- [ ] **step 2: change the proof**

  replace `/invite` with `/contact`. add the named checks
  `contact_chats_use_separate_identities` (two direct chats of one
  client show different verification codes to the same peer) and
  `old_profile_is_refused` (a vault with `client-state-v1` gives the
  text, and the client exits with code 0 from the form).

- [ ] **step 3: run on macOS and in the Linux container**

  expected: all Rust tests pass, and the last proof line is
  `PASS first_chat_complete`.

- [ ] **step 4: commit**

### task 10: documents

**files:**

- create: `docs/adr/0004-identity-and-log-for-each-chat.md`
- modify: `PROJECT.md` (items 13 and 14), `docs/protocol.md`,
  `docs/storage.md`, `docs/threat-model.md`, `README.md`, `AGENTS.md`
  (the map), the spec (the `CreateLog` access line)

- [ ] **step 1: write the documents**

  - the ADR replaces items 13 and 14, and lists the accepted limit: the
    server sees one network address for the logs of one client.
  - `docs/protocol.md` describes version 2: operations, limits, the
    contact code, the join request, and the flow of task 6.
  - the README names `/contact`, and says that profiles and codes of the
    previous version do not open.

- [ ] **step 2: check**

  run `markdownlint` on each changed file (`AGENTS.md` with
  `--disable MD025`) and the 75-character check.

- [ ] **step 3: commit**

## links and references

- [groups design][spec]
- [console interface plan](2026-10-31-console-ui.md)
- [project overview](../../../PROJECT.md)
- [protocol](../../protocol.md)

[spec]: ../specs/2026-11-03-groups-design.md
