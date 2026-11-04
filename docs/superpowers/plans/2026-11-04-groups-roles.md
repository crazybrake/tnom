# groups with roles implementation plan

> for agentic workers: use superpowers:subagent-driven-development or
> superpowers:executing-plans for these tasks. use checkbox steps to track
> implementation and verification.

**goal:** groups of up to 1000 members with roles and rights, one-time and
reusable invitations, approval, leaving, removal with token rotation,
local member names, and verification codes as emoji, words, or
hexadecimal.

**architecture:** a group is an MLS group with the extension
`im.group.v2` that holds the roles, rights, and invitations. each client
checks each commit against a pure rule checker before it merges it, so the
server is never a group authority. the first valid commit of an epoch in
the log wins. managers get the manage token through HPKE records sealed to
their leaf keys.

**tech stack:** Rust, OpenMLS 0.9.2 (`commit_builder`, `leave_group`,
HPKE through the provider crypto), SQLCipher, ratatui.

**spec:** `docs/superpowers/specs/2026-11-03-groups-design.md`, phase 2.

## global constraints

- the rules of `AGENTS.md`: 75-character lines, short comments, simple
  English, the commit message format.
- each task ends with `cargo fmt --all --check`,
  `cargo clippy --locked --workspace --all-targets -- -D warnings`, and
  `cargo test --locked --workspace`, all passing.
- groups have at most 1000 members.
- roles: `owner`, `admin`, `member`, `reader`. rights: `send`, `invite`,
  `remove`, `delete`, `grant`, `edit`.
- default rights: owner all; admin `send`, `invite`, `remove`, `delete`,
  `edit`; member `send`; reader none. only admin rights are configurable,
  and member `invite` comes from the group setting `members_invite`.
- a group has exactly one owner. only the owner gives the owner role, and
  the old owner becomes admin in the same commit.
- a member with `grant` cannot give a right that it does not have, and
  cannot change the owner.
- the owner cannot leave while other members are in the group.
- every member can leave with no right.
- a direct chat has no roles, no invitations, and no commands for them.
- the manage token goes only to members with `invite`, `remove`, or
  `delete`, or to all members with `send` when `members_invite` is on.
- in a group, the write token goes only to members with `send`. a reader
  has the read token only. a direct chat keeps the write token in the
  group state, because both members send.
- the server allows each log at most 300 appends and 16 MiB of records in
  one minute. above that, `append` gets `quota`, and the client keeps the
  record for the next sync.
- the verification display shows the first 128 bits as 22 symbols from a
  fixed list of 64 emoji, each with one English word.
- no plaintext leaves the vault. names and titles never go to the server.
- no compatibility with earlier group state formats.

## decisions this plan adds

- the server no longer enforces one commit for each epoch. with that
  rule, any member, a reader too, could block all group changes with one
  junk commit. clients take the first commit of an epoch that passes MLS
  and the rule checker. the field `commit_epoch` and the code
  `stale_epoch` are removed. task 13 changes the spec.
- the author of a commit merges it only when its own record is the first
  valid commit of the epoch in the log. if another valid commit comes
  first, it drops its pending commit and reports "the group changed; try
  again".
- roles are keyed by `MemberId`, the signature key of the chat, not by the
  leaf index. a leaf index changes when members leave.
- each client gives each other member of a group a random local name of
  two words from the 64-word list, unique in that group. `/role`,
  `/remove`, and `/verify` select members by it. `/name`, `/alias`, and
  `/title` stay in phase 3.
- a reusable link has default `uses=50` and `days=7`, with limits of 1000
  uses and 30 days. a one-time invitation lives 24 hours.
- a member who is removed while it holds the manage token can rotate the
  tokens before the committer does and so block the log. the threat model
  records this limit; the remedy is a new group.
- a member with `send` can still fill the log, more slowly because of the
  rate limit. the threat model records this; the remedy is removal. a
  reader cannot, because it has no write token.

## review focus

each line has a test in the named task.

1. two managers approve the same request at the same time: the person is
   added once, and no manager is stuck (task 7).
2. a reader sends a text, and a member without `grant` commits a role
   change: honest clients ignore both, and later valid commits still work
   (tasks 8 and 9).
3. the owner tries to leave while others stay: refused with a reason; the
   last member can leave (task 8).
4. a removed member, or a member that becomes a reader: cannot append
   after the rotation, and the group goes on (task 8).
5. a link that is used up, expired, or revoked: a join fails with a clear
   reason, and nobody is added (task 7).

---

### task 1: protocol: no server epoch rule, token rotation

**files:**

- modify: `crates/im-wire/src/lib.rs`, `crates/im-server/src/lib.rs`,
  `crates/im-net/src/mailbox.rs`, `crates/im-core/src/client/sync.rs`
- test: `crates/im-wire/tests/frames.rs`, `crates/im-server/tests/logs.rs`

**interfaces:**

- removes `Append.commit_epoch`, `Code::StaleEpoch`, the server column
  `epoch`, and `CreateLog.epoch`.
- produces `Operation::RotateTokens { log: LogId, manage: Token,
  read_hash: Hash, write_hash: Hash, manage_hash: Hash }` with reply
  `Reply::Done`. `kind()` is `"rotate_tokens"`.
- produces the append rate limit of the global constraints: a count and
  a byte sum of the appends of each log in the last 60 seconds.
- the direct chat setup no longer uses `stored_commit`: a resent commit is
  a duplicate record that receivers skip.

- [ ] **step 1: change the tests first**

  remove `one_commit_for_each_epoch`. add:
  - `rotate_tokens_replaces_all_three_hashes`: old read, write, and manage
    tokens get `unauthorized`; new ones work.
  - `rotate_tokens_needs_the_manage_token`.
  - `two_commits_for_one_epoch_are_both_stored`.
  - `append_rate_is_limited_for_each_log`: append 301 is `quota`, and a
    second log is not affected; after 60 seconds on the test clock,
    appends work again.
  - `append_bytes_are_limited_for_each_log`: 16 MiB in one minute, then
    `quota`.
  - in `crates/im-evidence/tests/direct_chat.rs`,
    `a_rate_limited_message_is_sent_later`: the message stays `Queued`
    and arrives after the limit.
  - in `frames.rs`, `RotateTokens` in `each_operation_round_trips_exactly`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

- [ ] **step 4: run the workspace tests and the direct chat tests**

- [ ] **step 5: commit**

### task 2: group state version 2

**files:**

- modify: `crates/im-core/src/group/extension.rs`
- test: `crates/im-core/tests/group_state.rs`

**interfaces:**

- produces:

  ```rust
  pub const EXTENSION_TYPE: u16 = 0xF0A2; // im.group.v2
  pub enum Role { Owner, Admin, Member, Reader }
  pub struct Rights(pub u8);
  impl Rights {
      pub const SEND: u8 = 1; pub const INVITE: u8 = 2;
      pub const REMOVE: u8 = 4; pub const DELETE: u8 = 8;
      pub const GRANT: u8 = 16; pub const EDIT: u8 = 32;
      pub fn has(self, right: u8) -> bool;
      pub fn contains(self, other: Rights) -> bool;
  }
  pub enum InviteKind { Once, Link }
  pub struct InviteRecord { pub id: Token, pub kind: InviteKind,
      pub uses_left: u32, pub expires_at: u64, pub approval: bool,
      pub join_box: LogId, pub creator: MemberId }
  pub struct GroupState { pub version: u16, pub kind: GroupKind,
      pub log: LogId, pub read: Token, pub write: Option<Token>,
      pub title: String, pub admin_rights: Rights,
      pub members_invite: bool,
      pub roles: BTreeMap<MemberId, Role>,
      pub invites: Vec<InviteRecord> }
  impl GroupState {
      pub fn direct(log: LogId, read: Token, write: Token) -> Self;
      pub fn group(log: LogId, read: Token, write: Token,
          title: &str, owner: MemberId) -> Result<Self>;
      pub fn rights_of(&self, member: &MemberId) -> Rights;
      pub fn holds_manage(&self, member: &MemberId) -> bool;
      pub fn owner(&self) -> Option<&MemberId>;
  }
  ```

  `MemberId` gets `Ord`. a title has 1 to 64 bytes with no character for
  which `unsafe_display_char` is true. `write` is `Some` only for a
  direct chat; a group sends it in access records (task 6).

- [ ] **step 1: write the failing tests**

  - `default_rights_follow_the_role_table`: one assert for each role and
    right.
  - `members_invite_gives_invite_to_members_only`.
  - `holds_manage_follows_invite_remove_and_delete`.
  - `a_new_group_has_one_owner_and_a_valid_title`; an empty title, a title
    of 65 bytes, and `"a\u{202e}b"` fail.
  - `state_round_trips_through_the_extension`.
  - `a_direct_state_has_no_roles_and_no_invites`.
  - `a_group_state_holds_no_write_token`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 3: the rule checker

**files:**

- create: `crates/im-core/src/group/rules.rs`
- test: `crates/im-core/tests/group_rules.rs`

**interfaces:**

- produces:

  ```rust
  pub struct Change<'a> { pub old: &'a GroupState,
      pub new: &'a GroupState, pub committer: &'a MemberId,
      pub added: &'a [MemberId], pub removed: &'a [MemberId],
      pub leaving: &'a [MemberId], pub now: u64 }
  pub enum RuleError { NotMember, Missing(u8), Owner, Grant,
      Invitation, Fixed, Direct, Size }
  pub fn check(change: &Change) -> Result<(), RuleError>;
  ```

  `leaving` holds members whose own remove proposal is in the commit.
- the rules, in this order:
  1. the committer is in `old.roles`, or `old` is a direct chat with one
     member and the committer is that member.
  2. `version`, `kind`, and `log` do not change (`Fixed`).
  3. a direct chat: only the one add of setup; nothing else (`Direct`).
  4. `added` needs `invite`. each added member has role `member` in
     `new`. the sum of `uses_left` drops by at least `added.len()`, and
     no invitation of `old` with `uses_left == 0` or past `now` remains.
  5. `removed` needs `remove`, and never holds the owner.
  6. `leaving` needs no right. the owner may leave only when it is the
     last member.
  7. `new.roles` keys equal `old.roles` keys plus `added`, minus
     `removed` and `leaving`.
  8. any other role change needs `grant`. the new role of a member must
     not have a right that the committer lacks. only the owner gives
     `owner`, and then the old owner becomes `admin` in the same commit.
     the result has one owner (`Owner`).
  9. a change of `admin_rights` needs `grant` and must not add a right
     that the committer lacks (`Grant`).
  10. a new or removed invitation needs `invite`; a new invitation has
      the committer as creator, `uses_left` of 1 for `once` and 1 to 1000
      for `link`, and an expiry within 30 days (`Invitation`).
  11. a change of `title` or `members_invite` needs `edit`.
  12. a change of `read` needs `remove` or `invite`. a group state has no
      `write` token, and a direct chat state cannot change it.
  13. `new.roles` has at most 1000 entries (`Size`).

- [ ] **step 1: write the failing tests as a table**

  one row for each rule, with a passing and a failing case. include:
  `reader_cannot_change_a_role`, `admin_cannot_give_owner`,
  `owner_transfer_makes_the_old_owner_admin`,
  `grant_cannot_add_a_missing_right`, `owner_cannot_leave_with_others`,
  `last_member_can_leave`, `leaving_needs_no_right`,
  `an_add_must_use_an_invitation`, `a_used_up_invitation_must_go`, and
  `a_group_cannot_grow_above_1000`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement `check`**

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 4: verification symbols

**files:**

- create: `crates/im-core/src/identity/symbols.rs` (move `identity.rs` to
  `identity/mod.rs`)
- test: `crates/im-core/tests/symbols.rs`

**interfaces:**

- produces:

  ```rust
  pub const SYMBOLS: [(&str, &str); 64]; // (emoji, word)
  pub fn verification_symbols(local: &[u8; 32], peer: &[u8; 32])
      -> Result<[usize; 22]>;
  ```

  the value is the same SHA-256 as `verification_code`. its first 16
  bytes give 22 groups of 6 bits, most significant bit first; the last
  group has the 2 remaining bits and 4 zero bits.
- each emoji is one Unicode scalar with East Asian width 2, and no two
  words are equal. the words are lowercase ASCII of 3 to 8 letters.

- [ ] **step 1: write the failing tests**

  - `symbols_are_64_distinct_wide_emoji_and_words`.
  - `symbols_are_stable_for_a_known_pair`: fixed keys give fixed indexes.
  - `symbols_are_the_same_on_both_sides`.
  - `the_first_index_is_the_top_six_bits`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 5: invitation codes for groups

**files:**

- modify: `crates/im-core/src/group/contact.rs`
- test: `crates/im-core/tests/contact.rs`

**interfaces:**

- produces: `ContactCode` gets `pub kind: GroupKind` and
  `pub title: Option<String>`. the magic becomes `IMINV003`. after the
  endpoint, a group code holds the title sealed with XChaCha20-Poly1305:
  the key is SHA-256 over `"im-invite-title-v1\0"` and the secret, and a
  24-byte nonce comes first. a direct code has no title.
- `ContactCode::decode` refuses a group code with no title and a direct
  code with one.

- [ ] **step 1: write the failing tests**

  - `a_group_code_carries_its_title`.
  - `a_title_is_not_readable_in_the_code`: the base64 text and its bytes
    do not hold the title.
  - `a_changed_title_ciphertext_fails`.
  - keep the current contact code tests.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 6: MLS for groups

**files:**

- modify: `crates/im-core/src/chat_crypto.rs`
- test: the unit tests in `chat_crypto.rs`

**interfaces:**

- produces:

  ```rust
  pub(crate) struct Plan { pub adds: Vec<KeyPackage>,
      pub removes: Vec<MemberId>, pub state: Option<GroupState> }
  pub(crate) fn commit(conn: &Connection, gid: &[u8],
      signer: &SignatureKeyPair, plan: Plan)
      -> Result<(Vec<u8>, Option<Vec<u8>>)>; // commit, welcome
  pub(crate) fn leave(conn: &Connection, gid: &[u8],
      signer: &SignatureKeyPair) -> Result<Vec<u8>>;
  pub(crate) fn commit_proposals(conn: &Connection, gid: &[u8],
      signer: &SignatureKeyPair) -> Result<Option<Vec<u8>>>;
  pub(crate) enum Opened { Text(Vec<u8>, MemberId),
      Commit(CommitInfo), Leaving(MemberId), Nothing }
  pub(crate) struct CommitInfo { pub committer: MemberId,
      pub added: Vec<MemberId>, pub removed: Vec<MemberId>,
      pub leaving: Vec<MemberId>, pub new_state: GroupState }
  pub(crate) fn open_group(conn: &Connection, gid: &[u8],
      ciphertext: &[u8], now: u64) -> Result<Opened>;
  pub(crate) fn join_group(conn: &Connection, welcome: &[u8],
      own: &MemberId) -> Result<(Vec<u8>, GroupState)>;
  pub(crate) fn seal_to_member(conn: &Connection, gid: &[u8],
      to: &MemberId, plaintext: &[u8]) -> Result<Vec<u8>>;
  pub(crate) fn open_from_group(conn: &Connection, gid: &[u8],
      signer: &SignatureKeyPair, sealed: &[u8]) -> Result<Vec<u8>>;
  ```

- `commit` uses `commit_builder` with adds, removals, and group context
  extensions in one commit, and leaves it pending.
- `open_group` runs `rules::check` on a staged commit with the state
  before it. a commit that fails the rules is not merged; the result is
  an error, and the group stays in its epoch. a valid commit is merged.
- `open_group` stores only remove proposals that remove their own sender
  (`Leaving`). it refuses each other proposal.
- `seal_to_member` uses HPKE to the leaf encryption key of the member,
  with the info `"im-access-v1"`. an access record holds the write token
  for a member with `send` and the manage token for a member that
  `holds_manage`.
- the direct chat functions of phase 1 stay for direct chats.

- [ ] **step 1: write the failing tests with three vaults**

  - `a_group_of_three_exchanges_text`.
  - `a_commit_that_breaks_a_rule_is_not_merged`: a member without
    `grant` changes a role; the other members stay in their epoch, and a
    later valid commit works.
  - `a_leave_proposal_is_committed_by_another_member`.
  - `a_removed_member_cannot_read_the_next_text`.
  - `a_record_sealed_to_one_member_opens_only_for_it`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 7: create a group, invite, join, and approve

**files:**

- create: `crates/im-core/src/client/group.rs`
- modify: `crates/im-core/src/client.rs`,
  `crates/im-core/src/client/state.rs`,
  `crates/im-core/src/client/sync.rs`
- test: `crates/im-evidence/tests/groups.rs`

**interfaces:**

- produces, on `Client`:

  ```rust
  pub fn create_group(&mut self, title: &str) -> Result<ChatId>;
  pub fn create_invite(&mut self, id: ChatId, options: InviteOptions)
      -> Result<String>;
  pub fn revoke_invite(&mut self, id: ChatId, number: usize)
      -> Result<()>;
  pub fn approve(&mut self, id: ChatId, number: usize) -> Result<()>;
  pub fn reject(&mut self, id: ChatId, number: usize) -> Result<()>;
  pub struct InviteOptions { pub kind: InviteKind, pub uses: u32,
      pub days: u32, pub approval: bool }
  ```

  `join` accepts group codes too. `JoinProblem::Expired` covers a used
  up or expired link with the text "This invitation is used up or
  expired".
- stored: `Chat` gets `kind: GroupKind`, `requests: Vec<JoinRequestView>`,
  `pending_commit: Option<PendingCommit>`, and `names:
  BTreeMap<MemberId, String>`.
- a manager reads the join box of each invitation in `sync`. without
  approval, it adds a valid request at once. with approval, it keeps the
  request in `requests` and shows "N requests". it keeps a request only
  while its invitation exists.
- after an add, the committer appends an access record for the new
  member: the write token when the role has `send`, and the manage token
  when the member `holds_manage`.
- a commit is appended, then merged only when the client reads its own
  record as the first valid commit of the epoch. otherwise the client
  drops it and records the notice "The group changed; try again".

- [ ] **step 1: write the failing tests**

  - `create_a_group_and_join_by_a_one_time_code`.
  - `a_link_adds_several_people_until_used_up` (review focus 5): with
    `uses: 2`, the third join gets `JoinProblem::Expired`.
  - `a_revoked_link_adds_nobody`.
  - `an_approval_link_waits_for_a_manager`: nothing is added before
    `approve`; `reject` drops the request.
  - `two_managers_approve_the_same_request_once` (review focus 1):
    both approve before syncing; the person is added once, and both
    managers can commit again later.
  - `a_member_cannot_invite_unless_members_invite_is_on`.
  - `a_new_member_can_send_only_after_its_access_record`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 8: roles, removal, rotation, and leaving

**files:**

- modify: `crates/im-core/src/client/group.rs`,
  `crates/im-core/src/client/sync.rs`
- test: `crates/im-evidence/tests/groups.rs`

**interfaces:**

- produces, on `Client`:

  ```rust
  pub fn set_role(&mut self, id: ChatId, member: &MemberId, role: Role)
      -> Result<()>;
  pub fn set_admin_rights(&mut self, id: ChatId, rights: Rights)
      -> Result<()>;
  pub fn set_members_invite(&mut self, id: ChatId, on: bool)
      -> Result<()>;
  pub fn remove_member(&mut self, id: ChatId, member: &MemberId)
      -> Result<()>;
  pub fn leave(&mut self, id: ChatId) -> Result<()>;
  ```

  `GroupProblem` with texts: `NotAllowed` "You do not have this right",
  `OwnerMustStay` "Give the owner role to another member first",
  `Changed` "The group changed; try again".
- removal: one commit removes the member and puts a new read token in
  the state. after its own merge, the committer calls `RotateTokens` with
  new write and manage tokens, then appends an access record for each
  remaining member with `send` or the manage token.
- a role change to `reader` rotates the tokens in the same way as a
  removal, so the reader loses its write token. the other members with
  `send` get the new write token in access records.
- a change of rights that changes who holds the manage token also sends
  access records.
- leave: append the own remove proposal, then delete the group on this
  device. any member that reads the proposal commits it.

- [ ] **step 1: write the failing tests**

  - `owner_gives_admin_and_admin_invites`.
  - `a_member_without_grant_cannot_change_roles` (review focus 2): the
    client refuses; a forged commit through a test hook is ignored by
    the others, and a later valid commit works.
  - `owner_transfer_keeps_one_owner`.
  - `owner_cannot_leave_while_others_stay` (review focus 3), and
    `the_last_member_can_leave`.
  - `a_removed_member_is_locked_out` (review focus 4): it cannot read new
    text, its append gets `unauthorized` after rotation, and the others
    go on.
  - `a_new_admin_gets_the_manage_token` and can approve a request.
  - `a_reader_has_no_write_token` (review focus 4): after the change to
    `reader`, its append gets `unauthorized`, and the others can send.
  - `a_leaving_member_is_committed_out`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 9: group messages, names, and views

**files:**

- modify: `crates/im-core/src/client.rs`,
  `crates/im-core/src/client/sync.rs`
- test: `crates/im-evidence/tests/groups.rs`

**interfaces:**

- produces: `ChatView` gets `kind: ChatKind` (`Direct` or `Group`),
  `title: String`, `role: Option<Role>`, `members: Vec<MemberView>`,
  `requests: Vec<String>` (local names of requests), and
  `invites: Vec<InviteView>`. `MessageView` gets `sender: Option<String>`
  (the local name, or `None` for own messages).
  `MemberView { name: String, role: Role, verified: bool, own: bool,
  code: String }`.
- a group text needs `send` from its sender; others are ignored.
- group texts get no receipts. own group texts stop at
  `ServerAccepted`.
- local names: two words from `SYMBOLS` joined by `-`, random and unique
  in the chat, given at first sight and kept in the vault.
- `Client::verify_member(id, member, code)` marks one member.

- [ ] **step 1: write the failing tests**

  - `a_reader_text_is_not_shown` (review focus 2).
  - `group_texts_get_no_receipts`.
  - `local_names_are_unique_and_stable_across_reopen`.
  - `local_names_differ_between_clients` (names are local).
  - `members_view_lists_roles_and_own_entry`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 10: commands and application state

**files:**

- modify: `crates/im-app/src/{action,commands,state,worker}.rs`
- test: `crates/im-app/tests/{commands,state}.rs`

**interfaces:**

- new registry entries, with these summaries:

  | name | args | summary | availability |
  | --- | --- | --- | --- |
  | `group` | `NAME` | create a group | always |
  | `invite` | none | create a one-time code for this group | group |
  | `link` | `[uses=N] [days=N] [approve]` | reusable link | group |
  | `invites` | none | show the invitations | group |
  | `revoke` | `N` | revoke an invitation | group |
  | `requests` | none | show join requests | group |
  | `approve` | `N` | add a join request | group |
  | `reject` | `N` | drop a join request | group |
  | `members` | none | show members and roles | group |
  | `role` | `MEMBER ROLE` | change a role | group |
  | `rights` | `+RIGHT -RIGHT` | change admin rights | group |
  | `remove` | `MEMBER` | remove a member | group |
  | `leave` | none | leave this group | group |

  `verify` takes an optional `MEMBER` in a group. `Availability` gets
  `InGroup`. suggestions hide a command when the own role lacks its right.
- `MEMBER` is a local name or a unique prefix of one. an ambiguous value
  selects nobody and gives "More than one member has this name".
- `Panel` gets `Members`, `Requests`, and `Invites`.

- [ ] **step 1: write the failing tests**

  - each new command parses to its action, and bad arguments give usage:
    `/link uses=0`, `/link days=31`, `/rights +fly`.
  - `member_names_resolve_by_unique_prefix`.
  - `group_commands_are_hidden_in_a_direct_chat`.
  - `a_reader_sees_no_send_suggestion_and_send_is_refused`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 11: screen

**files:**

- modify: `crates/im-tui/src/view/{frame,feed,panels}.rs`,
  `crates/im-tui/src/app.rs`, `crates/im-tui/src/keys.rs`,
  `crates/im-tui/src/terminal.rs`
- test: `crates/im-tui/tests/{screen,keys}.rs`

**interfaces:**

- top line of a group: `title · N members · role`, and `N requests` for a
  manager with open requests.
- feed rows of a group show the local name of the sender; a verified
  member has `✓` after the name.
- a reader sees the line `read only` in place of the composer.
- panels: members (name, role, `✓`, and `you`), requests (number and
  name), invitations (number, kind, uses left, expiry, approval).
- verification panel: `View { Emoji, Words, Hex }`. emoji rows of 6 with
  no words; words rows of 6; the full hexadecimal code. `h` cycles. the
  start view is `Words` when `TERM=linux` or the locale has no UTF-8.
  `--check-terminal` reports `verification: emoji` or
  `verification: words`.

- [ ] **step 1: write the failing tests**

  - `group_top_line_shows_title_count_and_role`.
  - `group_rows_show_the_sender_name`.
  - `a_reader_sees_read_only`.
  - `verification_cycles_emoji_words_hex`, with 22 emoji, then 22 words,
    then 64 hexadecimal characters.
  - `emoji_rows_never_cross_the_width` at width 40.
  - `members_panel_marks_own_entry_and_roles`.

- [ ] **step 2: run and see the failure**

- [ ] **step 3: implement**

- [ ] **step 4: run the tests and see them pass**

- [ ] **step 5: commit**

### task 12: real terminal proof with three clients

**files:**

- modify: `scripts/prove_first_chat.py`

- [ ] **step 1: add the group scenario**

  alice runs `/group team`, then `/link approve`. bob, carol, and dave
  join with `/join`. alice approves all three. alice gives bob `admin`
  with `/role`.
  bob removes carol with `/remove`. carol's next text does not reach the
  others. alice makes dave a reader through `/role`, and dave's text is
  not shown. alice leaves after giving bob `owner`. named checks:
  `group_link_with_approval`, `group_role_change`,
  `group_removal_locks_out`, `group_reader_cannot_send`,
  `group_owner_transfer_and_leave`, `verification_views_cycle`.

- [ ] **step 2: keep the disk and log scans**

  the scans also look for the group title, local names, and the codes.

- [ ] **step 3: run on macOS and in the Linux container**

  expected: all Rust tests pass, and the last line is
  `PASS first_chat_complete`.

- [ ] **step 4: commit**

### task 13: documents

**files:**

- modify: `docs/protocol.md`, `docs/threat-model.md`, `docs/storage.md`,
  `README.md`, `AGENTS.md`, the spec

- [ ] **step 1: write the documents**

  - the protocol: `im.group.v2`, the rule list of task 3, commit order by
    the log, `RotateTokens`, the append rate limit, access records, group
    codes, verification symbols, and the 64-entry list.
  - the spec: the server keeps no epoch rule; roles keyed by `MemberId`;
    local names move to phase 2.
  - the threat model: rights depend on honest clients; a reader has no
    write token; a member with `send` can fill the log at the rate limit;
    a removed manager can block the log before rotation; a person cannot
    be blocked for all time.
  - the README: the group commands and the verification views.

- [ ] **step 2: check**

  run `markdownlint` on each changed file (`AGENTS.md` with
  `--disable MD025`) and the 75-character check.

- [ ] **step 3: commit**

## links and references

- [groups design][spec]
- [groups foundation plan](2026-11-03-groups-foundation.md)
- [protocol](../../protocol.md)

[spec]: ../specs/2026-11-03-groups-design.md
