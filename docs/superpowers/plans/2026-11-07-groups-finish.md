# groups finish implementation plan

> for agentic workers: use superpowers:subagent-driven-development or
> superpowers:executing-plans for these tasks. use checkbox steps to track
> implementation and verification.

**goal:** message deletion, own names, aliases, group titles, detection
of a changed or missed group history, input history on Up, message
selection, and the complete terminal proof.

**architecture:** the server gets `DeleteRecord` and keeps a digest of
each deleted record, so that the log has no holes. each client keeps a
hash chain over the log, and each group text carries the chain point
that its author saw. a deletion is an MLS application record that names a
message ID. an own name is a leaf extension that an MLS update commit
changes. input history and message selection live only in the terminal
client.

**tech stack:** Rust, OpenMLS 0.9.2 (`commit_builder` with
`leaf_node_parameters` and `force_self_update`), SQLCipher, ratatui,
crossterm.

**spec:** `docs/superpowers/specs/2026-11-03-groups-design.md`, phase 3.

## global constraints

- the rules of `AGENTS.md`: 75-character lines, short comments, simple
  English, the commit message format.
- each task ends with `cargo fmt --all --check`,
  `cargo clippy --locked --workspace --all-targets -- -D warnings`, and
  `cargo test --locked --workspace`, all passing.
- no plaintext leaves the vault. names, aliases, titles, and message
  texts never go to the server.
- a deletion is accepted from the author of the message, or from a
  member with `delete`. a person who already read a message can keep it.
- the server removes a deleted ciphertext with the record token of its
  author or with the manage token.
- `h(n) = SHA-256(h(n-1) || n || SHA-256(record n))`, with `n` as 8
  big-endian bytes.
- missed history shows "missed group history; join again" and makes the
  group read-only.
- a changed history shows the red line "group history differs between
  members" until a member joins again.
- a member is shown by alias, else by local name. an own name is only a
  grey hint after it, and never selects a member.
- `/title NAME` needs `edit`. `/name` and `/alias` need no right.
- no compatibility with protocol version 2.

## decisions this plan adds

- protocol version 3. `Append` gets `record_hash: Option<Hash>`.
  `Record` becomes `{ seq, stored_at, payload: Option<Blob>, digest:
  Hash }`. a deleted record keeps its row with an empty payload and its
  digest, so that `oldest` and the hash chain do not change.
- `DeleteRecord { log, seq, token }`: the server accepts the manage
  token or the record token of that row. a record that is already
  deleted or trimmed gets `Done`, so that a retry never blocks the
  outbox. a wrong token gets `Unauthorized`.
- a client checks `digest == SHA-256(payload)` for each record with a
  payload. a mismatch counts as a changed history.
- only group texts and deletions carry a chain point
  (`ChainPoint { seq: u64, hash: Hash }`). commits carry none: a server
  that shows different commits makes the MLS states differ, and members
  then cannot read each other.
- a client keeps the last 1024 chain points of each group. a claim older
  than that window, or older than the join point, is not checked. a
  claim with `seq >= record.seq` counts as a changed history.
- the welcome payload becomes `IMW2 || seq || h(seq) || welcome`. the
  joiner starts its chain at that point.
- deletion also works in a direct chat, for own messages only.
- a deleted own message that is still in the outbox leaves the outbox
  and never goes to the server.
- an own name has 1 to 32 bytes, with the character rules of a title.
  the leaf extension `im.member.v1` has type `0xF0A3`. `/name` and
  `/alias` work only in groups.
- an update commit may change only the committer's own leaf: the same
  signature key and credential, a new HPKE key, and the `im.member.v1`
  extension. it needs no right.
- keys: Up and Down in the composer move between rows of a multi-line
  input, then walk the input history. Alt-Up starts message selection.
  Up at the oldest history entry, or Up with no history, also starts
  it, because the Linux text console and some macOS terminals do not
  send Alt-Up.
- in selection: Up and Down move, Delete asks "press Delete again to
  delete; Esc cancels", a second Delete deletes, Esc ends selection, and
  a printable key ends it and goes to the composer.
- input history: in memory only, for each chat, at most 100 entries, no
  repeat of the last entry. it never holds a `/join` code or other text
  for which `is_secret_text` is true.

## review focus

each line has a test in the named task.

1. a person deletes an own message that is still queued: it leaves the
   outbox and the view, and no record goes to the server (task 3).
2. `DeleteRecord` for a record that retention trimmed or that another
   manager deleted: the outbox goes on, and no error stays (tasks 1
   and 3).
3. an incoming own name with control or bidirectional characters, or
   with more than 32 bytes: it shows as no name, and the group goes on
   (task 4).
4. a message selection while new texts arrive or the selected message
   is deleted by another member: the selection follows the message ID,
   and Delete never removes a different message (task 7).
5. input history with a multi-line entry, with a `/join` code, and in
   two chats: rows move first, the code is not recorded, and each chat
   has its own list (task 6).

---

### task 1: protocol and server: record digests and DeleteRecord

**files:**

- modify: `crates/im-wire/src/lib.rs`, `crates/im-server/src/lib.rs`
- test: `crates/im-server/tests/logs.rs`

**interfaces:**

- produces: `PROTOCOL_VERSION = 3`;
  `Operation::Append { log, write, record, record_hash: Option<Hash> }`;
  `Operation::DeleteRecord { log: LogId, seq: u64, token: Token }`
  with reply `Reply::Done`;
  `Record { seq: u64, stored_at: u64, payload: Option<Blob>,
  digest: Hash }`.
- the table `records` gets the columns `record_hash BLOB` and
  `digest BLOB`. an existing database gets them with `ALTER TABLE`.

- [ ] **step 1: write the failing tests**

  - `a_record_carries_the_digest_of_its_payload`.
  - `the_author_deletes_a_record_with_its_record_token`: the fetch then
    has `payload: None` and the same digest and `oldest`.
  - `the_manage_token_deletes_any_record`.
  - `a_wrong_token_cannot_delete`: `Unauthorized`, payload kept.
  - `a_deleted_or_trimmed_record_deletes_again_with_done`
    (review focus 2).
  - `an_old_database_gets_the_new_columns`.

- [ ] **step 2: run and see the failure**

  run: `cargo test -q -p im-server 2>&1 | tail -n 30`

- [ ] **step 3: implement**

  the server computes the digest at append and stores it. a deletion
  sets `payload` to an empty blob and `record_hash` to null. the size
  limits count the empty payload. fix each caller of `Append` and
  `Record` in the workspace so that it builds; the client sends
  `record_hash: None` until task 3.

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 2: hash chain, changed history, and missed group history

**files:**

- modify: `crates/im-core/src/client/state.rs`,
  `crates/im-core/src/client/sync.rs`,
  `crates/im-core/src/client/group.rs`, `crates/im-core/src/client.rs`
- create: `crates/im-core/src/client/chain.rs`
- test: `crates/im-evidence/tests/groups.rs`,
  `crates/im-evidence/tests/common/mod.rs`

**interfaces:**

- produces: in `chain.rs`,
  `pub(super) struct ChainPoint { pub seq: u64, pub hash: Hash }`
  (serde), `pub(super) fn next(previous: &Hash, seq: u64,
  digest: &Hash) -> Hash`, and
  `pub(super) fn check_digest(record: &Record) -> bool`.
- `Chat` gets `chain: Option<ChainPoint>`,
  `chain_points: Vec<ChainPoint>` (at most 1024), and
  `history_differs: bool`, each with `#[serde(default)]`.
- `App::Text` gets `chain: Option<ChainPoint>` with `#[serde(default)]`.
- `Problem::MissedHistory`, with the text "missed group history; join
  again". the group then has `writable = false`.
- `ChatView` gets `history_differs: bool`.
- the test fixture gets `Fixture::client_hiding(name: &str, seq: u64)`,
  a client whose mailbox drops the record `seq` from each fetch reply.

- [ ] **step 1: write the failing tests**

  - `the_chain_matches_a_known_value`: a unit test in `chain.rs` with
    a fixed digest and the expected hash as hex.
  - `members_with_the_same_log_see_no_history_warning`.
  - `a_hidden_record_shows_the_history_warning`: alice, bob, and carol,
    where carol uses `client_hiding`. after the next text from alice,
    carol has `history_differs`, bob does not.
  - `a_record_with_a_wrong_digest_shows_the_history_warning`.
  - `a_new_member_starts_its_chain_at_the_welcome`: no warning after
    the join and the next texts.
  - `missed_group_history_makes_the_group_read_only`: advance the server
    clock past retention, then `send` fails and the view has
    `Problem::MissedHistory`.

- [ ] **step 2: run and see the failure**

  run: `cargo test -q -p im-evidence --test groups 2>&1 | tail -n 30`

- [ ] **step 3: implement**

  `read_log` updates the chain for each record before `receive`, so that
  `merged` writes the welcome with the chain at its own commit. group
  texts carry the own chain point. a received group text compares its
  claim with `chain_points`. a direct chat keeps its present
  `RetentionExpired` behavior.

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 3: message deletion

**files:**

- modify: `crates/im-core/src/client.rs`,
  `crates/im-core/src/client/state.rs`,
  `crates/im-core/src/client/sync.rs`,
  `crates/im-core/src/client/group.rs`
- test: `crates/im-evidence/tests/groups.rs`,
  `crates/im-evidence/tests/direct_chat.rs`

**interfaces:**

- consumes: `Operation::DeleteRecord` (task 1), `ChainPoint` (task 2).
- produces: `App::Delete { version: u16, message_id: Token,
  chain: Option<ChainPoint> }`;
  `Purpose::Erase { seq: u64, token: Token }`, which `flush` sends as
  `DeleteRecord`;
  `Client::delete_message(&mut self, id: ChatId, message: &str)
  -> Result<()>`, where `message` is `MessageView::id`.
- `History` gets `seq: Option<u64>`, `record_token: Option<Token>`, and
  `deleted: bool`. `MessageView` gets `deleted: bool` and
  `can_delete: bool`.
- `GroupProblem::NotAllowed` for a message of another member without
  `delete`.

- [ ] **step 1: write the failing tests**

  - `the_author_deletes_a_group_message`: the text is gone for all
    members, the view shows `deleted`, and the server has no payload.
  - `a_manager_deletes_a_message_of_a_member`.
  - `a_member_without_delete_cannot_delete_another_message`: the call
    fails with `NotAllowed`, and a delete record sent with test hooks
    is ignored by the others.
  - `an_offline_member_never_gets_a_deleted_message`.
  - `a_queued_message_is_deleted_without_a_record` (review focus 1).
  - `a_second_deletion_of_a_deleted_record_does_not_block_the_outbox`
    (review focus 2).
  - in `direct_chat.rs`: `a_peer_deletes_an_own_direct_message` and
    `a_peer_cannot_delete_the_other_peers_message`.
  - search finds no text of a deleted message.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

  each own text appends with the hash of a new record token, and the
  flush keeps its `seq`. a deletion erases the text in the vault with
  `Zeroizing` first, queues `App::Delete`, then queues `Purpose::Erase`
  with the record token, or with the manage token for a message of
  another member. without a known `seq`, it queues no `Erase`.

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 4: own names, aliases, and titles

**files:**

- modify: `crates/im-core/src/group/extension.rs`,
  `crates/im-core/src/group/rules.rs`,
  `crates/im-core/src/chat_crypto/group.rs`,
  `crates/im-core/src/client/group.rs`,
  `crates/im-core/src/client/state.rs`, `crates/im-core/src/client.rs`
- test: `crates/im-core/tests/group_rules.rs`,
  `crates/im-evidence/tests/groups.rs`

**interfaces:**

- produces: `MEMBER_EXTENSION_TYPE: u16 = 0xF0A3`;
  `pub fn valid_own_name(name: &str) -> bool`; `capabilities()` lists
  both extension types.
- `Change` gets `renamed: bool`. a change with only `renamed` is not
  `Empty` and needs no right.
- `Plan` gets `own_name: Option<Option<String>>`. with a value, the
  commit has `force_self_update(true)` and leaf parameters with the
  extension and `capabilities()`.
- `Client::set_own_name(&mut self, id: ChatId, name: Option<&str>)
  -> Result<Vec<String>>`: the result holds the labels of other own
  groups with the same own name.
- `Client::set_alias(&mut self, id: ChatId, member: &MemberId,
  alias: Option<&str>) -> Result<()>`; aliases follow the rules of an
  own name.
- `Client::set_title(&mut self, id: ChatId, title: &str) -> Result<()>`.
- `Chat` gets `own_name: Option<String>` and
  `aliases: Vec<(MemberId, String)>`.
- `MemberView` gets `own_name: Option<String>`, `alias: Option<String>`,
  and `name_clash: bool`. `MessageView` gets
  `sender_own_name: Option<String>` and `sender_clash: bool`;
  `sender` becomes the alias or the local name. `ChatView` gets
  `own_name: Option<String>`.

- [ ] **step 1: write the failing tests**

  - in `group_rules.rs`: `an_update_by_any_member_is_allowed` and
    `an_update_that_changes_the_signature_key_is_refused`.
  - `an_own_name_shows_to_the_others_as_a_hint`.
  - `an_own_name_is_removed_with_none`.
  - `the_same_own_name_in_two_groups_gives_a_warning`.
  - `two_members_with_one_own_name_are_both_marked`.
  - `an_invalid_incoming_own_name_shows_as_no_name`, with a name sent
    through test hooks (review focus 3).
  - `an_alias_stays_local`: bob does not see alice's alias.
  - `a_title_change_needs_edit`.
  - `a_new_member_sees_the_own_names_of_the_others`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

  the receiver reads own names from the leaf extensions of the group
  members after each merge. an invalid own name counts as none.

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 5: commands and application state

**files:**

- modify: `crates/im-app/src/action.rs`,
  `crates/im-app/src/commands.rs`, `crates/im-app/src/state.rs`,
  `crates/im-app/src/worker.rs`, `crates/im-app/src/search.rs`
- test: `crates/im-app/tests/commands.rs`,
  `crates/im-app/tests/state.rs`

**interfaces:**

- consumes: the client calls of tasks 3 and 4.
- produces: `Action::SetName(Option<String>)`,
  `Action::Alias(String, Option<String>)`, `Action::Title(String)`,
  `Action::DeleteMessage(String)`; worker commands of the same names.
- the registry gets `/name [NAME]`, `/alias MEMBER [NAME]`, and
  `/title NAME`, each `Availability::InGroup`. `/title` shows in
  suggestions only with `edit`.
- `AppState::member` matches an alias or a local name, never an own
  name.

- [ ] **step 1: write the failing tests**

  - `name_alias_and_title_parse`, with no value and with a value.
  - `a_member_is_found_by_alias_and_not_by_own_name`.
  - `title_is_hidden_without_edit`.
  - `the_name_warning_is_shown_as_a_notice`.
  - `delete_message_needs_the_right_for_another_message`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 6: input history

**files:**

- create: `crates/im-tui/src/history.rs`
- modify: `crates/im-tui/src/composer.rs`, `crates/im-tui/src/app.rs`,
  `crates/im-tui/src/lib.rs`
- test: `crates/im-tui/src/history.rs` (unit tests),
  `crates/im-tui/tests/composer.rs`

**interfaces:**

- produces: `pub struct InputHistory` with
  `pub fn push(&mut self, text: &str)`,
  `pub fn previous(&mut self, current: &str) -> Option<String>`
  (`None` at the oldest entry),
  `pub fn next(&mut self) -> Option<String>` (the saved current text
  after the newest entry), and `pub fn reset(&mut self)`.
  values are `Zeroizing<String>`.
- `Composer::up` and `Composer::down` return `bool`: false when the
  cursor is already on the first or the last row.
- `UiState` gets `histories: HashMap<Option<ChatId>, InputHistory>`.
- `submit_composer` pushes the text of `Parsed::Text` and `Parsed::Run`,
  except text for which `is_secret_text` is true.

- [ ] **step 1: write the failing tests**

  - `previous_walks_back_and_next_restores_the_draft`.
  - `the_same_entry_twice_is_kept_once`.
  - `history_keeps_at_most_100_entries`.
  - `up_moves_rows_before_history` (review focus 5).
  - `a_join_code_is_not_recorded` (review focus 5).
  - `each_chat_has_its_own_history` (review focus 5).

- [ ] **step 2: run and see the failure**

  run: `cargo test -q -p im-tui 2>&1 | tail -n 30`

- [ ] **step 3: implement**

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 7: message selection and screen

**files:**

- modify: `crates/im-tui/src/keys.rs`, `crates/im-tui/src/app.rs`,
  `crates/im-tui/src/view/` (feed, frame, and composer files)
- test: `crates/im-tui/tests/keys.rs`, `crates/im-tui/tests/screen.rs`

**interfaces:**

- consumes: `Action::DeleteMessage` (task 5), `MessageView::deleted`,
  `can_delete`, `sender_own_name`, `sender_clash` (tasks 3 and 4),
  `ChatView::history_differs` and `own_name`, `InputHistory` (task 6).
- produces: `LocalEdit::StartSelection`, `SelectionMove(i32)`,
  `DeleteSelected`, `EndSelection`; `KeyContext` gets `selecting: bool`.
  `UiState` gets `selection: Option<String>` (a message ID) and
  `confirm_delete: bool`.

- [ ] **step 1: write the failing tests**

  - `alt_up_starts_selection`.
  - `up_with_no_history_starts_selection`.
  - `up_at_the_oldest_entry_starts_selection`.
  - `delete_asks_once_then_deletes`.
  - `esc_ends_selection_and_a_letter_goes_to_the_composer`.
  - `selection_follows_the_message_id_when_texts_arrive`
    (review focus 4).
  - `a_deleted_selected_message_cannot_be_deleted_twice`
    (review focus 4).
  - screen: `a_deleted_message_shows_message_deleted`,
    `an_own_name_is_a_grey_hint_after_the_local_name`,
    `the_bottom_line_shows_the_own_name_or_no_name`,
    `a_changed_history_shows_a_red_line`,
    `missed_history_shows_read_only`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

  the status hint adds `Alt-↑ select`.

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 8: complete terminal proof

**files:**

- modify: `scripts/prove_first_chat.py`

- [ ] **step 1: add the steps to the group scenario**

  in the present `group_proof`: alice sets `/title`, bob sets `/name`,
  carol sets `/alias` for bob, bob sends a text and deletes it with
  Alt-Up and Delete twice, alice deletes a text of carol, and alice
  recalls her last text with Up. named checks: `group_title_changes`,
  `group_own_name_hint`, `group_alias_is_local`,
  `group_author_deletes`, `group_manager_deletes`,
  `input_history_recalls`.

- [ ] **step 2: extend the scans**

  the disk and log scans also look for the own name, the alias, the new
  title, and the deleted texts. a deleted text must not be in the
  server database.

- [ ] **step 3: run on macOS and in the Linux container**

  expected: all Rust tests pass, and the last line is
  `PASS first_chat_complete`.

- [ ] **step 4: commit**

### task 9: documents

**files:**

- modify: `docs/protocol.md`, `docs/threat-model.md`, `docs/storage.md`,
  `README.md`, the spec

- [ ] **step 1: write the documents**

  - the protocol: version 3, `DeleteRecord`, record digests, the hash
    chain, `ChainPoint`, `IMW2`, `App::Delete`, and `im.member.v1`.
  - the spec: the decisions of this plan that change it (commits carry
    no chain point; the Up key; deletion in direct chats).
  - the threat model: deletion cannot remove read text; a changed client
    can ignore a deletion; chain claims outside the window are not
    checked.
  - the README: current status, commands, and keys (Up history, Alt-Up
    selection, Delete).

- [ ] **step 2: check**

  run `markdownlint` on each changed file and the 75-character check.

- [ ] **step 3: commit**

## links and references

- [groups design][spec]
- [groups with roles plan](2026-11-04-groups-roles.md)
- [protocol](../../protocol.md)

[spec]: ../specs/2026-11-03-groups-design.md
