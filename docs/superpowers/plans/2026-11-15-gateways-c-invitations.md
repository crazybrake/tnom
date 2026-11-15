# gateways stage C: invitations implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** people bring people: a personal invitation gives access to a
server, a group link or a contact code gives the chat only, a member asks
for access inside a chat, and protocol version 4 can grow after the release
with no break.

**Architecture:** part 0 adds `hello` (a version range and named features)
and one rule for chat features. part 1 moves the reply to a joiner into a
slot of the join box, so a joiner makes no log. part 2 lets a profile live
with no self group. part 3 turns a blind invite token into a one-time
right. part 4 adds four app records for "ask for access". part 5 adds a
contact code with a right. part 6 moves the voucher to `im:`. each part
ends with its GUI and terminal screens.

**Tech Stack:** Rust, `im-wire` (JSON frames), `im-server`
(rusqlite/SQLCipher), `im-core` (openmls, HPKE of openmls as in
`group/link_code.rs`), `im-token` (VOPRF), `im-app`, `im-gui` (GPUI),
`im-tui` (ratatui), `qrcode`.

**Spec:**
`docs/superpowers/specs/2026-11-15-gateways-c-invitations-design.md`
(parents: `2026-11-13-gateways-access-design.md`,
`2026-11-13-gateways-design.md`).

**Branch:** `feat/gateways-c`, from `master` at `c8c8ec9`.

## global constraints

- protocol version 4, no compatibility with version 3 (decision 8). the
  server takes the versions `MIN_VERSION..=PROTOCOL_VERSION`, both 4 in
  this stage.
- feature names of the server (part 0): `answers` (part 1), `make_right`
  and `balance` (part 3). feature names of a chat: `devices-v1` (exists),
  `access-v1` (part 4).
- code magics: contact `IMINV005`, group `IMINV006`, contact with access
  `IMINV007`, link `IMLNK004`, voucher `IMVCH001`. the old magics
  `IMINV003`, `IMINV004`, `IMLNK003` give "This code is from an older
  version; ask for a new code". an unknown magic with a known stem
  (`IMINV`, `IMLNK`, `IMVCH`) and a higher number gives "This code is from
  a newer version; update the app".
- a joiner creates nothing on the server (anti-goal: no free log of any
  kind).
- the gateway counts each budget; the client holds only tokens that the
  gateway issued.
- the right of a personal invitation code lives 24 hours; the right of a
  grant in a chat lives 7 days; `MakeRight` refuses more than 30 days.
- an ask for access goes to one person, ends with a grant, a refuse, a
  cancel, after 7 days, or when the asked person leaves the chat.
- the no-access text: "You have no access to this server. Ask a member for
  access."
- the self group lives on the gateway with the lowest `GatewayId` that has
  a registration or an enrollment.
- a token stays in the stock until the server answers (stage B rules), also
  for invite tokens.
- documents (AGENTS.md rule 4): each task updates in the same commit
  `docs/features.md` and each matching document: `docs/protocol.md` for a
  wire, record, or code form, `docs/storage.md` for a stored form,
  `docs/threat-model.md` for a control or a limit, README.md for a flag or
  a visible behavior. each new flag has its default and an example.
- markdown: lines at most 75 characters, Simplified Technical English,
  format each changed file with `rumdl` (the command of the global
  instructions).
- tests (AGENTS.md "tests"): while coding, one test by its name; before the
  commit of a task, the tests the task adds or changes, the unit tests of
  the changed modules, and the test files that use the changed code. a wire
  change (tasks 1, 3, 8) runs the tests of each crate that uses `im-wire`.
  the full workspace runs once, in task 16, with `caffeinate -i`.
- commit messages: one line, an empty line, a short text, bullets with the
  why; lines at most 75; the attribution line of the session.

## review focus

1. a joiner whose answer comes after its box closed (a one-time code): the
   closed box keeps the answer, and the joiner joins. test in task 3
   `a_closed_box_keeps_its_answer` and task 4
   `a_one_time_code_joiner_reads_its_welcome_after_the_close`.
2. the same post sent twice after a lost reply (same bytes, same
   `answer_hash`) gets the first number; the same bytes with another hash
   get `conflict`. test in task 3 `a_repeated_post_gets_its_first_number`.
3. a member of a group with no access who is promoted to admin: actions
   that make a log stay off and show the no-access text, approvals in an
   existing box work. test in task 6
   `an_admin_with_no_access_approves_but_makes_no_link`.
4. a grant that another member of the group reads: it cannot open it, and a
   grant for an ask that this device did not make is ignored. test in task
   10 `a_grant_opens_only_on_the_asking_device`.
5. a restart between `MakeRight` and the send of the grant: the right is
   not lost and goes out once. test in task 10
   `a_grant_survives_a_restart_before_its_send`.

---

## part 0: a protocol that can grow

### Task 1: version 4, hello, and the upgrade code

**Files:**
- Modify: `crates/im-wire/src/lib.rs` (version, `Operation::Hello`,
  `Reply::Hello`, `Code::Upgrade`, `supported_version`)
- Modify: `crates/im-wire/src/keylist.rs` (`ListedKey.suite`)
- Modify: `crates/im-server/src/lib.rs` (dispatch of `Hello`, the version
  refusal), `crates/im-server/src/access.rs` (the suite in the list)
- Modify: `crates/im-net/src/mailbox.rs` (response version check)
- Modify: `crates/im-core/src/mailbox.rs`, `crates/im-core/src/client.rs`
  (features per gateway, `Problem::Upgrade`)
- Modify: `crates/im-app/src/worker.rs` (problem text)
- Test: `crates/im-wire/src/lib.rs` (unit),
  `crates/im-server/tests/logs.rs`, `crates/im-evidence/tests/gateways.rs`

**Interfaces:**
- Produces: `im_wire::PROTOCOL_VERSION: u16 = 4`,
  `im_wire::MIN_VERSION: u16 = 4`; `Operation::Hello {}`;
  `Reply::Hello { min: u16, max: u16, features: Vec<String> }`;
  `Code::Upgrade`; `im_wire::features::{ANSWERS, MAKE_RIGHT, BALANCE}`
  (`&str` consts `"answers"`, `"make_right"`, `"balance"`);
  `ListedKey.suite: String` (`"ristretto255-SHA512"`, part of the signed
  list message);
  `Mailboxes::features(&mut self, state: &State, gateway: GatewayId) -> Result<&BTreeSet<String>>`
  (one `hello` for each new connection, kept with the connection);
  `Problem::Upgrade` with the text "Update the app to use this server".

- [ ] **Step 1: write the failing tests**

```rust
// im-wire unit
#[test] fn a_request_of_version_3_does_not_parse()
// im-server tests/logs.rs
#[test] fn hello_names_the_range_and_the_features() {
    // Reply::Hello { min: 4, max: 4, features } with
    // features == ["answers", "balance", "make_right"] (sorted)
}
#[test] fn an_old_version_gets_upgrade() {
    // a raw frame with "version": 3 -> error code "upgrade", not
    // "invalid"
}
#[test] fn a_listed_key_names_its_suite()
// im-evidence tests/gateways.rs
#[test] fn a_client_learns_the_features_of_a_gateway()
```

- [ ] **Step 2: run them; expect compile errors or FAIL**

Run: `cargo test -q -p im-server --test logs hello_names` Expected: FAIL
(no `Hello`).

- [ ] **Step 3: implement**

the server reads `version` before the strict parse of the operation: under
`MIN_VERSION` gives `upgrade`, over `PROTOCOL_VERSION` gives `invalid`.
`supported_version` takes the range. the feature list is a const slice in
`im-server`, sorted. the features named here before tasks 3 and 8 exist are
added by those tasks: in this task the list holds no name, and the test
asserts the names that task 8 ends with (mark it `#[ignore]` until task 8,
and remove the mark there). the client sends `hello` at the first request
of a connection and keeps the set until the connection drops.

- [ ] **Step 4: run the tests of each crate that uses `im-wire`**

Run:
`cargo test -q -p im-wire && cargo test -q -p im-server && cargo test -q -p im-net && cargo test -q -p im-evidence --test gateways`
Expected: PASS (the one ignored test).

- [ ] **Step 5: documents and commit**

`docs/protocol.md` "encoding and limits" (version 4, `hello`, `upgrade`,
the rule "a side uses a feature only when the peer named it"), "access
tokens" (`suite`); `docs/features.md`. commit
`feat: protocol version 4 with hello and named features`.

### Task 2: chat features and the newer-code text

**Files:**
- Modify: `crates/im-core/src/client/state.rs` (`Chat.peer_caps` to
  `Chat.caps`, `caps_support`, `devices_ready`)
- Modify: `crates/im-core/src/client/sync.rs` (the caps record of this
  version names `devices-v1` and `access-v1`),
  `crates/im-core/src/client/transfer.rs`,
  `crates/im-core/src/client/group.rs` (uses of `peer_caps`)
- Create: `crates/im-core/src/codes.rs` (the magic check shared by all
  readers)
- Modify: `crates/im-core/src/group/contact.rs`,
  `crates/im-core/src/group/link_code.rs`, `crates/im-core/src/client.rs`
  (`JoinProblem::Newer`)
- Test: unit tests in `state.rs` and `codes.rs`,
  `crates/im-evidence/tests/caps.rs`

**Interfaces:**
- Produces: `Chat.caps: BTreeMap<MemberId, BTreeSet<String>>` (a stored
  form; a stored `peer_caps` set loads as `devices-v1` for each member, by
  `#[serde(alias)]` and a custom deserializer, so no profile loses its
  devices state);
  `state::chat_has(conn: &Connection, chat: &Chat, feature: &str) -> Result<bool>`
  (each other writer named the feature; for `devices-v1` also each leaf
  lists `0xF0A4`, as today);
  `pub(super) const ACCESS_V1: &str = "access-v1"`;
  `codes::check_magic(bytes: &[u8], known: &[&[u8; 8]]) -> Result<(), CodeAge>`
  with `enum CodeAge { Older, Newer, Unknown }`; `JoinProblem::Newer`
  ("This code is from a newer version; update the app") and the text of
  `JoinProblem::Unsupported` becomes "This code is from an older version;
  ask for a new code".

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn stored_peer_caps_load_as_devices()
#[test] fn a_feature_is_on_when_each_writer_named_it()
#[test] fn a_higher_magic_of_a_known_stem_is_newer() {
    // b"IMINV009" -> Newer, b"IMINV003" -> Older, b"XXXXX001" -> Unknown
}
// im-evidence tests/caps.rs
#[test] fn access_needs_the_caps_of_the_peer()
```

- [ ] **Step 2: run; expect FAIL**

Run: `cargo test -q -p im-core --lib stored_peer_caps`

- [ ] **Step 3: implement** `chat_has`, the stored form, and `check_magic`;
      `devices_ready` becomes `chat_has(conn, chat, DEVICES_V1)`. the
      magics of this task stay the old ones; tasks 4, 5, 12, and 14 add the
      new magics to the `known` lists.

- [ ] **Step 4: run** `cargo test -q -p im-core --lib` for `state`,
      `codes`, `contact`, `link_code`, and
      `cargo test -q -p im-evidence --test caps --test devices`. Expected:
      PASS.

- [ ] **Step 5: documents and commit**

`docs/protocol.md` "caps record" (the general rule, `access-v1`), "contact
code" and "link code" (older and newer texts); `docs/storage.md` (`caps`);
`docs/features.md`. commit
`feat: one rule for chat features and a text for newer codes`.

## part 1: the reply to a joiner in the join box

### Task 3: answer slots on the server

**Files:**
- Modify: `crates/im-wire/src/lib.rs` (`PostJoin.answer_hash`,
  `Operation::Answer`, `Operation::FetchAnswer`, `Reply::Answer`)
- Modify: `crates/im-server/src/lib.rs` (table `join_requests`, dispatch,
  retention), feature `answers`
- Test: `crates/im-server/tests/logs.rs`

**Interfaces:**
- Produces: `PostJoin { join_box, write, request, answer_hash: Hash }`;
  `Operation::Answer { log: LogId, manage: Token, join_box: LogId, number: u64, answer: Blob }`
  gives `Reply::Done`;
  `Operation::FetchAnswer { join_box: LogId, number: u64, read: Token }`
  gives `Reply::Answer { answer: Option<Blob> }`. (the spec names them
  `Reply` and `FetchReply`; `Reply` is the name of the reply enum, so the
  operations are `Answer` and `FetchAnswer`.)
- rules: `join_requests` gets `answer_hash BLOB NOT NULL`, `answer BLOB`,
  `answered_at INTEGER`. an answer is at most 131072 bytes and counts in
  the 64 MiB payload of its log (over it: `quota`). a second `Answer` gets
  `conflict`. a wrong `read` gets `unauthorized`. a closed box keeps its
  requests and answers; an answer goes with its log, and 14 days after
  `answered_at`, as records do. a post of the same bytes and the same
  `answer_hash` gets the first number; the same bytes with another hash get
  `conflict`. no migration of old rows: the server database of version 3 is
  not kept (decision 8; say so in README).

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn a_manager_answers_a_request_once()
#[test] fn the_joiner_reads_its_answer_with_its_token() {
    // FetchAnswer before Answer -> Reply::Answer { answer: None }
    // after -> Some(bytes); another read token -> unauthorized
}
#[test] fn a_closed_box_keeps_its_answer()
#[test] fn a_repeated_post_gets_its_first_number()
#[test] fn an_answer_counts_in_the_log_limit()
#[test] fn an_answer_goes_after_fourteen_days()
```

- [ ] **Step 2: run; expect FAIL**

Run: `cargo test -q -p im-server --test logs answer`

- [ ] **Step 3: implement** the columns, the two operations, and the
  feature name `answers`.

- [ ] **Step 4: run the tests of each crate that uses `im-wire`** (as in
      task 1; the client does not send `answer_hash` yet, so `im-core`
      callers of `PostJoin` send a hash of a fresh random token until task
      4).

- [ ] **Step 5: documents and commit**

`docs/protocol.md` "operations" and "direct chat setup";
`docs/threat-model.md` (the answer limit, no free log); `docs/features.md`.
commit `feat: answer slots in the join box`.

### Task 4: direct and group joins read the answer

**Files:**
- Modify: `crates/im-core/src/group/contact.rs` (`JoinRequest` without
  `reply`, magics `IMINV005`/`IMINV006`)
- Modify: `crates/im-core/src/client.rs` (`join`, `post_join`),
  `crates/im-core/src/client/join.rs`, `crates/im-core/src/client/state.rs`
  (`Stage::Joining`, `PendingJoin`, `Outgoing`)
- Modify: `crates/im-core/src/client/sync.rs` (`finish_add`,
  `await_welcome`), `crates/im-core/src/client/group.rs` (the welcome of an
  approved request)
- Test: `crates/im-evidence/tests/direct_chat.rs`,
  `crates/im-evidence/tests/groups.rs`, unit tests in `join.rs`

**Interfaces:**
- Consumes: task 3 operations.
- Produces:
  `group::AnswerRef { join_box: LogId, number: u64, read: Token }` (serde,
  `deny_unknown_fields`);
  `Stage::Joining { answer: AnswerRef, expires_at, group, expected }` (no
  `reply`); `PendingJoin.read: Token` in place of the reply log;
  `Outgoing.to: Target` with
  `enum Target { Log(LogRef), Answer { join_box: LogId, number: u64 } }` (a
  stored form; a stored `log: Some(..)` loads as `Target::Log`);
  `PendingAdd.replies: Vec<Target>`. the creator writes the welcome
  (`IMW2`, same bytes as today) with `Operation::Answer`; the joiner reads
  it with `FetchAnswer`. a refused `Answer` (`conflict`, `unauthorized`) is
  final, as a refused reply log is today. `join` no longer calls
  `create_log` and no longer calls `state.access(gateway)`.

- [ ] **Step 1: write the failing tests**

```rust
// tests/direct_chat.rs
#[test] fn a_joiner_makes_no_log() {
    // shared.count("create_log") is 1 (the creator's chat log) after a
    // full direct join; the joiner's stock of chat tokens is unchanged
}
// tests/groups.rs
#[test] fn a_group_joiner_makes_no_log()
#[test] fn a_one_time_code_joiner_reads_its_welcome_after_the_close()
#[test] fn an_old_contact_code_says_older_version() {
    // a code with IMINV003 -> JoinProblem::Unsupported
}
```

- [ ] **Step 2: run; expect FAIL**

Run:
`cargo test -q -p im-evidence --test direct_chat a_joiner_makes_no_log`

- [ ] **Step 3: implement.** the attempt keeps the read token and the
      number of its post; a post whose result is unknown
      (`Posted::Unknown`) posts the same bytes again and takes the number
      of the reply. the backlog item "a join whose post got no reply keeps
      its reply log" ends: no log is left.

- [ ] **Step 4: run** `cargo test -q -p im-core --lib join` and
      `cargo test -q -p im-evidence --test direct_chat --test groups --test chat_view --test tls_chat`.
      Expected: PASS.

- [ ] **Step 5: documents and commit**

`docs/protocol.md` "contact code" (magics), "direct chat setup",
"invitations and joining" (welcome in the answer); `docs/storage.md`
(`Stage::Joining`, `PendingJoin`, `Outgoing`); `docs/features.md`. commit
`feat: a joiner reads its welcome from the join box`.

### Task 5: the device link reads the answer

**Files:**
- Modify: `crates/im-core/src/group/link_code.rs` (`IMLNK004`, no reply log
  fields)
- Modify: `crates/im-core/src/client/devices.rs`,
  `crates/im-core/src/client/state.rs` (the link state of D1 and D2)
- Test: `crates/im-evidence/tests/devices.rs`, unit tests in `link_code.rs`

**Interfaces:**
- Consumes: `AnswerRef`, `Target` (task 4).
- Produces: `LinkCode` without `reply_log` and `reply_read`; D2 posts with
  `answer_hash` and keeps an `AnswerRef`; D1 writes the link reply (the two
  layers, unchanged) with `Operation::Answer`. a link code no longer costs
  a chat token.

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn a_link_code_makes_no_reply_log() {
    // shared.count("create_log") does not change between link() and the
    // confirm
}
#[test] fn an_old_link_code_says_older_version()
```

- [ ] **Step 2: run; expect FAIL**

Run: `cargo test -q -p im-evidence --test devices a_link_code_makes_no`

- [ ] **Step 3: implement.**

- [ ] **Step 4: run** `cargo test -q -p im-core --lib link_code devices`
      and
      `cargo test -q -p im-evidence --test devices --test devices_sync --test shared_profile`.
      Expected: PASS.

- [ ] **Step 5: documents and commit**

`docs/protocol.md` "link code", "link request and reply";
`docs/storage.md`; `docs/features.md`; remove the backlog item "helper logs
(join and link) cost a chat token" from "gateways stage B follow-ups".
commit `feat: a device link reads its reply from the join box`.

## part 2: a profile with one chat only

### Task 6: no self group, no access

**Files:**
- Modify: `crates/im-core/src/client.rs` (`initialize_from_code`,
  `Snapshot.has_self`), `crates/im-core/src/client/gateway.rs`
  (`self_gateway`), `crates/im-core/src/client/tokens.rs` (`access`),
  `crates/im-core/src/client/devices.rs` (`create_self`, `ensure_self`)
- Modify: `crates/im-core/src/client/state.rs` (`unfinished`)
- Test: `crates/im-evidence/tests/access.rs`,
  `crates/im-evidence/tests/groups.rs`

**Interfaces:**
- Produces:
  `Client::initialize_from_code(vault: Vault, connector: Box<dyn Connector>, code: &str) -> Result<(Self, ChatId)>`
  for a contact code or a group code (refuses a link code and a voucher
  with `JoinProblem::Invalid`): it saves a state with the gateway of the
  code and no secret, then runs `join`;
  `State::self_gateway(&self) -> Option<GatewayId>` (the lowest ID with a
  registration or an enrollment); `create_self` uses it and fails with
  `NoAccess` when it is none;
  `Client::ensure_self(&mut self) -> Result<()>` makes the self group when
  it is missing and a self gateway exists (called after each redeem);
  `pub enum AccessProblem { NoAccess }` with the no-access text of the
  global constraints, returned by each action that makes a log on a gateway
  with no access (new contact, new group, invite or link, link a device,
  saved messages); `Snapshot.has_self: bool`; `ChatView.can_create: bool`
  (the profile has access on the gateway of the chat). `unfinished` stays
  false for a state with a chat.

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn a_profile_starts_from_a_group_link_alone() {
    // initialize_from_code with a link of alice's group; after the
    // approval the group is Ready; snapshot.has_self == false;
    // bob.create_contact() -> AccessProblem::NoAccess
}
#[test] fn a_profile_starts_from_a_contact_code_alone()
#[test] fn an_admin_with_no_access_approves_but_makes_no_link()
#[test] fn a_later_voucher_makes_the_self_group() {
    // bob redeems a voucher of the same gateway -> has_self == true
}
```

- [ ] **Step 2: run; expect FAIL**

Run: `cargo test -q -p im-evidence --test access a_profile_starts_from`

- [ ] **Step 3: implement.**

- [ ] **Step 4: run**
      `cargo test -q -p im-evidence --test access --test groups --test devices --test profile`
      and the unit tests of `gateway`, `tokens`, `devices`. Expected: PASS.

- [ ] **Step 5: documents and commit**

`docs/protocol.md` (contact code: the no-access join), `docs/storage.md`
(the self gateway rule), `docs/threat-model.md`, `docs/features.md`, README
(first start by a code). commit
`feat: a profile with chats only and no self group`.

### Task 7: screens of part 2

**Files:**
- Modify: `crates/im-app/src/worker.rs` (`Start::Code(Zeroizing<String>)`,
  `Start::begin`), `crates/im-app/src/onboard.rs` (`is_chat_code`)
- Modify: `crates/im-tui/src/setup.rs` (the first-start form takes a
  contact or group code)
- Modify: `crates/im-gui/src/views/onboarding.rs`,
  `crates/im-gui/src/model/banners.rs` (`Banner::NoAccess`),
  `crates/im-gui/src/model/chat_menu.rs`,
  `crates/im-gui/src/model/members.rs` (actions off when
  `!chat.can_create`), `crates/im-gui/src/views/devices.rs` (no self group
  text)
- Test: `crates/im-app/tests/commands.rs`, `crates/im-tui/src/setup.rs`
  unit tests, `crates/im-gui/src/model/*` unit tests

**Interfaces:**
- Consumes: `initialize_from_code`, `Snapshot.has_self`,
  `ChatView.can_create`, `AccessProblem` (task 6).
- Produces: `onboard::is_chat_code(text: &str) -> bool`; the GUI and the
  terminal show the no-access text in place of each action that is off; the
  devices view with no self group says "Other devices need access to a
  server. Ask a member for access."

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn the_first_start_takes_a_group_code()     // im-tui setup
#[test] fn a_chat_with_no_access_has_no_invite_action() // gui members
#[test] fn the_no_access_banner_shows_once()        // gui banners
```

- [ ] **Step 2: run; expect FAIL**

- [ ] **Step 3: implement.**

- [ ] **Step 4: run**
      `cargo test -q -p im-app && cargo test -q -p im-tui --lib setup && cargo test -q -p im-gui --lib model`.
      Expected: PASS. then the owner checks on live devices: a new profile
      from a group link (`tools/gui-stand/README.md` for the GUI stand).

- [ ] **Step 5: documents and commit**

README (usage: first start from a code), `docs/features.md`. commit
`feat: screens for a profile with no access`.

## part 3: an invite token becomes a right

### Task 8: MakeRight and Balance on the server

**Files:**
- Modify: `crates/im-wire/src/lib.rs` (`Operation::MakeRight`,
  `Operation::Balance`, `Reply::Balance`)
- Modify: `crates/im-server/src/access.rs` (`rights.expires_at`,
  `make_right`, `balance`, `use_right`), `crates/im-server/src/lib.rs`,
  `crates/im-server/src/stats.rs` (`spent_invite`)
- Test: `crates/im-server/tests/access.rs`

**Interfaces:**
- Produces:
  `Operation::MakeRight { token: AccessToken, right_hash: Hash, expires_at: u64 }`
  gives `Reply::Done`: it verifies and spends one token of kind `invite`
  and stores a right of kind `invite`; `expires_at` more than 30 days after
  now gives `invalid`; a known `right_hash` gives `conflict`.
  `Operation::Balance { secret: Token }` gives
  `Reply::Balance { invite: u32, next_at: u64 }` (the result of `refilled`;
  in the delay, `invite: 0` and `next_at` the end of the delay; at the
  maximum, `next_at: 0`); it changes nothing. `Redeem` of an expired right
  gives `expired`; the server deletes expired unspent rights at its cleanup
  pass. a voucher right has `expires_at` NULL. the feature names
  `make_right` and `balance`; remove the `#[ignore]` of task 1.

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn an_invite_token_makes_a_right_once()
#[test] fn a_right_of_an_invite_registers_with_the_delay()
#[test] fn an_expired_right_is_refused_and_deleted()
#[test] fn a_right_over_thirty_days_is_invalid()
#[test] fn balance_shows_the_refill_and_the_delay() {
    // a voucher registration: Balance -> { invite: 3, next_at: created
    // + 7 days }; an invited registration: { invite: 0, next_at: the end
    // of the delay }
}
#[test] fn balance_changes_nothing()
```

- [ ] **Step 2: run; expect FAIL**

Run: `cargo test -q -p im-server --test access right`

- [ ] **Step 3: implement.**

- [ ] **Step 4: run the tests of each crate that uses `im-wire`.**

- [ ] **Step 5: documents and commit**

`docs/protocol.md` "access tokens"; `docs/threat-model.md` (an invitation
right, its life, the lost budget); `docs/features.md`. commit
`feat: an invite token becomes a one-time right`.

### Task 9: the client makes and redeems a right

**Files:**
- Modify: `crates/im-wire/src/voucher.rs` (`AccessRight`)
- Modify: `crates/im-core/src/client/gateway.rs` (`Gateway.invite`),
  `crates/im-core/src/client/tokens.rs` (`make_right`, `balance`,
  `redeem_right`), `crates/im-core/src/client/keycheck.rs` (the check of
  the key IDs of a right), `crates/im-core/src/client.rs` (`GatewayView`)
- Test: unit tests in `tokens.rs` and `keycheck.rs`,
  `crates/im-evidence/tests/access.rs`

**Interfaces:**
- Produces:
  `im_wire::AccessRight { endpoint: String, pin: Token, right: Token, expires_at: u64, chat_key: KeyId, invite_key: KeyId }`
  with `encode_bytes(&self) -> Vec<u8>` and
  `decode_bytes(&[u8]) -> Option<Self>` (a fixed layout, written in
  `docs/protocol.md`); `Gateway.invite: Vec<AccessToken>`
  (`#[serde(default)]`);
  `Client::make_right(&mut self, gateway: GatewayId, life: u64) -> Result<AccessRight>`
  (issues 1 invite token when the stock is empty, on a separate connection
  from the spend; the right secret is saved in the vault before
  `MakeRight`, so a restart sends the same `right_hash`);
  `Client::balance(&mut self, gateway: GatewayId) -> Result<(u32, u64)>`;
  `Client::redeem_right(&mut self, right: &AccessRight) -> Result<GatewayId>`
  (finds or adds the gateway by the pin, checks the key IDs with the rules
  of the spec part 3, then the stage B redeem with its `pending` secret,
  then `ensure_self`); `GatewayView.invite_balance: Option<(u32, u64)>`
  (the last `Balance` reply, refreshed at most once an hour). constants
  `PERSONAL_LIFE = 24 * 3600` and `GRANT_LIFE = 7 * 24 * 3600` in
  `tokens.rs`.

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn a_right_registers_a_new_profile_on_a_second_gateway()
#[test] fn a_right_with_a_split_key_is_not_redeemed() {
    // the same kind and period with another key ID -> Halt KeySplit, no
    // Redeem request
}
#[test] fn a_newer_key_than_the_right_names_is_not_a_split()
#[test] fn a_restart_before_make_right_sends_the_same_hash()
#[test] fn the_balance_comes_from_the_gateway()
```

- [ ] **Step 2: run; expect FAIL**

Run: `cargo test -q -p im-evidence --test access a_right_registers`

- [ ] **Step 3: implement.**

- [ ] **Step 4: run** the unit tests of `tokens` and `keycheck`, and
  `cargo test -q -p im-evidence --test access --test gateways`.
  Expected: PASS.

- [ ] **Step 5: documents and commit**

`docs/protocol.md` (the right layout), `docs/storage.md` (`Gateway.invite`,
the saved right secret), `docs/features.md`. commit
`feat: the client makes and redeems an invitation right`.

## part 4: ask for access inside a chat

### Task 10: the access records

**Files:**
- Create: `crates/im-core/src/client/asks.rs` (records, sealing, state
  changes)
- Modify: `crates/im-core/src/client/state.rs` (`App` variants,
  `Chat.asks`), `crates/im-core/src/client/sync.rs` (receive),
  `crates/im-core/src/client.rs` (`ChatView.asks`)
- Test: unit tests in `asks.rs`, `crates/im-evidence/tests/access.rs`

**Interfaces:**
- Consumes: `make_right`, `redeem_right`, `GRANT_LIFE` (task 9);
  `chat_has(.., ACCESS_V1)` (task 2).
- Produces:
  `App::AccessAsk { version: u16, id: Token, to: MemberId, pin: Option<Token>, reply_key: Blob }`,
  `App::AccessOffer { version, to: MemberId, pin: Option<Token> }`,
  `App::AccessGrant { version, ask: Token, to: MemberId, sealed: Blob }`,
  `App::AccessRefuse { version, ask: Token, to }`,
  `App::AccessCancel { version, ask: Token }`; `pin: None` is the gateway
  of the chat. the grant is HPKE (the config `REPLY_HPKE` of
  `link_code.rs`) to `reply_key`, info `im-access-grant-v1`, aad the leaf
  of the asking device; the plain text is `AccessRight::encode_bytes`.
  `Chat.asks: Vec<Ask>` with
  `struct Ask { id: Token, from: MemberId, to: MemberId, pin: Option<Token>, made_at: u64, mine: Option<AskSecret>, end: Option<AskEnd> }`,
  `enum AskEnd { Granted, Refused, Cancelled, Expired, Left }`; `AskSecret`
  holds the HPKE private key (zeroized, never logged) and lives only on the
  asking device. the grant to send is kept in the outbox before `MakeRight`
  ends, so a restart sends it once. API on `Client`:
  `ask_access(&mut self, chat: &str, to: &MemberId, pin: Option<Token>) -> Result<()>`,
  `offer_access(&mut self, chat, to, pin)`,
  `answer_ask(&mut self, chat, ask: &Token, accept: bool) -> Result<()>`,
  `cancel_ask(&mut self, chat, ask: &Token) -> Result<()>`. an offer to
  this person shows as an ask to make; an accept of an offer calls
  `ask_access`. a received grant for an own open ask with `mine` calls
  `redeem_right`. a device of the asked person that sees a grant or a
  refuse of another own device ends the ask. an ask to a member who did not
  name `access-v1` is refused at once with `AccessProblem::OldPeer` ("This
  member's app cannot give access yet"). `ChatView.asks: Vec<AskView>`
  (from, to, the shown names, end, mine).

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn a_member_with_no_access_asks_and_gets_access() {
    // bob (group only) asks alice; alice answer_ask(accept); bob syncs
    // -> GatewayView.registered for the group gateway, has_self == true
}
#[test] fn a_grant_opens_only_on_the_asking_device()
#[test] fn a_refused_ask_ends_with_refused()
#[test] fn an_ask_ends_after_seven_days()
#[test] fn an_ask_ends_when_the_asked_person_leaves()
#[test] fn one_ask_gets_one_grant_from_two_devices()
#[test] fn a_grant_survives_a_restart_before_its_send()
#[test] fn an_offer_in_a_direct_chat_names_another_gateway()
```

- [ ] **Step 2: run; expect FAIL**

Run: `cargo test -q -p im-evidence --test access a_member_with_no_access`

- [ ] **Step 3: implement.**

- [ ] **Step 4: run** `cargo test -q -p im-core --lib asks state` and
      `cargo test -q -p im-evidence --test access --test groups --test devices_sync`.
      Expected: PASS.

- [ ] **Step 5: documents and commit**

`docs/protocol.md` (a new section "access asks" next to "caps record"),
`docs/storage.md` (`Chat.asks`), `docs/threat-model.md` (a grant read by
another member, the link of an ask to a registration by time),
`docs/features.md`. commit `feat: ask for access inside a chat`.

### Task 11: screens of parts 3 and 4

**Files:**
- Modify: `crates/im-app/src/worker.rs` (`Command::AskAccess`,
  `OfferAccess`, `AnswerAsk`, `CancelAsk`),
  `crates/im-app/src/commands.rs`, `crates/im-app/src/action.rs`
  (`/access`)
- Modify: `crates/im-gui/src/model/members.rs` (`MemberAction::AskAccess`,
  `MemberAction::OfferAccess`), `crates/im-gui/src/model/banners.rs`
  (`Banner::Ask`), `crates/im-gui/src/views/group_info.rs`,
  `crates/im-gui/src/views/info.rs`, `crates/im-gui/src/views/feed.rs`
- Modify: `crates/im-tui/src/view/panels.rs`
- Test: `crates/im-app/tests/commands.rs`, `crates/im-app/tests/views.rs`,
  `crates/im-gui/src/model/*` unit tests

**Interfaces:**
- Consumes: the API and views of tasks 9 and 10.
- Produces: terminal `/access ask NAME`, `/access offer NAME`,
  `/access accept`, `/access refuse`, `/access cancel` (the open ask of the
  active chat; the help line "ask for access or give it"); `/status` lists
  each gateway with "invitations: N" or "invite from DATE"; GUI: "Ask for
  access" and "Invite to my server" in the member menu (off with the reason
  when the peer has no `access-v1`), the bar "NAME asks for access to the
  server [Accept] [Refuse]", the bar "NAME offers access [Accept] [No]",
  the state "Waiting for NAME" with [Cancel], and the balance in the server
  list of Info.

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn access_ask_parses_a_member_name()      // im-app commands
#[test] fn an_open_ask_shows_a_bar_for_the_asked()  // gui banners
#[test] fn the_member_menu_offers_access_with_a_budget() // gui members
#[test] fn status_shows_the_invitation_balance()  // im-app views
```

- [ ] **Step 2: run; expect FAIL**

- [ ] **Step 3: implement.**

- [ ] **Step 4: run**
      `cargo test -q -p im-app && cargo test -q -p im-gui --lib model && cargo test -q -p im-tui --lib`.
      Expected: PASS. the owner checks on live devices: a member with no
      access asks, gets access, and makes a chat.

- [ ] **Step 5: documents and commit**

README (usage of `/access`), `docs/features.md`. commit
`feat: screens to ask for access and to give it`.

## part 5: a personal invitation code

### Task 12: the contact code with a right

**Files:**
- Modify: `crates/im-core/src/group/contact.rs` (`IMINV007`,
  `ContactCode.right: Option<AccessRight>`)
- Modify: `crates/im-core/src/client.rs` (`create_invitation_on`, `join`,
  `initialize_from_code`)
- Test: `crates/im-evidence/tests/access.rs`, unit tests in `contact.rs`

**Interfaces:**
- Consumes: `make_right` with `PERSONAL_LIFE`, `redeem_right` (task 9).
- Produces:
  `Client::create_invitation_on(&mut self, gateway: GatewayId) -> Result<String>`:
  a direct contact code with a right, one magic `IMINV007`, the expiry of
  the code equal to the expiry of the right. `join` of such a code: with no
  registration on the gateway, it redeems first (a `RedeemProblem` stops
  the join and keeps the code for a retry), then joins; with a
  registration, it joins and does not redeem. `initialize_from_code` takes
  it too and makes the self group.

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn a_new_person_starts_from_a_personal_invitation() {
    // bob: initialize_from_code(alice's IMINV007) -> registered,
    // has_self, the direct chat Ready; alice's balance went down by 1
}
#[test] fn a_registered_person_joins_and_does_not_redeem()
#[test] fn a_used_right_still_gives_the_chat_with_a_text()
#[test] fn a_personal_code_round_trips()   // contact.rs unit
```

- [ ] **Step 2: run; expect FAIL**

Run: `cargo test -q -p im-evidence --test access a_new_person_starts`

- [ ] **Step 3: implement.** for `a_used_right_still_gives_the_chat`: a
  redeem that gets `Used` joins the chat with no access and shows the
  no-access text, because the chat itself needs no access (decision 7).

- [ ] **Step 4: run** `cargo test -q -p im-core --lib contact` and
  `cargo test -q -p im-evidence --test access --test direct_chat`.
  Expected: PASS.

- [ ] **Step 5: documents and commit**

`docs/protocol.md` "contact code" (`IMINV007`), `docs/features.md`. commit
`feat: a personal invitation code with access`.

### Task 13: screens of part 5

**Files:**
- Modify: `crates/im-app/src/worker.rs` (`Command::CreateInvitation`),
  `crates/im-app/src/commands.rs` (`/contact access`)
- Modify: `crates/im-gui/src/views/new_chat.rs` (the choice)
- Modify: `crates/im-tui/src/setup.rs` (the first start takes `IMINV007`,
  already through `is_chat_code`)
- Test: `crates/im-app/tests/commands.rs`, `crates/im-gui/src/model/*`

**Interfaces:**
- Produces: GUI new chat: "Contact code (the chat only)" and "Invitation
  with access (uses 1 of N)", the second off with the reason in the delay
  or at 0; terminal `/contact` (as today) and `/contact access`.

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn contact_access_makes_a_command()
#[test] fn the_access_choice_is_off_at_zero_balance()
```

- [ ] **Step 2: run; expect FAIL**
- [ ] **Step 3: implement.**
- [ ] **Step 4: run**
      `cargo test -q -p im-app && cargo test -q -p im-gui --lib model`.
      Expected: PASS. the owner checks a first start from a personal
      invitation on a live device.
- [ ] **Step 5: documents and commit**

README, `docs/features.md`. commit
`feat: screens for a personal invitation`.

## part 6: the voucher format and the codes

### Task 14: the voucher as an im: code and QR

**Files:**
- Modify: `crates/im-wire/src/voucher.rs` (`IMVCH001`; `imv1:` still
  decodes)
- Modify: `crates/im-server/src/main.rs` (`--qr` for `--voucher`, reuse the
  drawing of `server_code_text`)
- Modify: `crates/im-app/src/onboard.rs` (`is_voucher_code` takes both)
- Test: `crates/im-wire` unit tests,
  `crates/im-server/tests/server_process.rs`,
  `crates/im-server/src/main.rs` unit tests

**Interfaces:**
- Produces: `VoucherCode::encode` gives `im:` and base64url of `IMVCH001`,
  the endpoint length and endpoint, the pin, the right, and the 4-byte
  check (the layout of `imv1:` after the magic); `decode` takes both forms.
  `imd --voucher N --qr` prints each code with its QR, as the server code;
  `--qr` with no `--voucher` is an error; default off.

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn a_voucher_is_an_im_code()
#[test] fn an_old_voucher_still_decodes()
#[test] fn voucher_qr_prints_a_qr_for_each_code()
```

- [ ] **Step 2: run; expect FAIL**
- [ ] **Step 3: implement.**
- [ ] **Step 4: run the tests of each crate that uses `im-wire`.**
- [ ] **Step 5: documents and commit**

README and `docs/protocol.md` (`--qr`, its default and an example);
`docs/features.md`. commit `feat: the voucher becomes an im: code`.

### Task 15: one table of the codes

**Files:**
- Modify: `docs/protocol.md` (a new section "codes"), README (a link)

- [ ] **Step 1:** write the table: the text, the magic, who makes it, what
      it holds, how long it lives, where it is used: `ims1:` (server code),
      `im:`+`IMVCH001` (voucher, `imv1:` until stage E), `IMINV005`,
      `IMINV006`, `IMINV007`, `IMLNK004`.
- [ ] **Step 2:** remove the backlog item "one list of the codes"; format
  with `rumdl`; check links.
- [ ] **Step 3: commit** `docs: one table of the codes`.

### Task 16: status, backlog, and the full run

- [ ] **Step 1:** README "current status": stage C done, what a person can
      do now (invitations, a group link with no access, ask for access);
      the server database of version 3 is not kept.
- [ ] **Step 2:** backlog: remove the done items ("stage C: an invite token
      becomes a right", "stage C: the final voucher format", "who can
      invite" text of "documents for users"), add each finding of the
      stage.
- [ ] **Step 3:** run `cargo fmt --check`, `cargo clippy --workspace -q`,
  then `caffeinate -i cargo test -q --workspace 2>&1 | tail -n 30`.
  Expected: 0 failed.
- [ ] **Step 4: commit** `docs: status of gateways stage C`.

## links and references

- [the stage C design](../specs/2026-11-15-gateways-c-invitations-design.md)
- [the access design](../specs/2026-11-13-gateways-access-design.md)
- [the stage B plan](2026-11-14-gateways-b-client-access.md)
- [protocol](../../protocol.md)
- [backlog](../../backlog.md)
