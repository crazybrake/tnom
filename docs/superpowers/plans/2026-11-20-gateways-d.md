# gateways stage D implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** a join that the approver can judge (a note, a request code, a
refusal), named direct chats with a note for the receiver, and code texts
that do not show their kind.

**Architecture:** D1 changes only client payloads and screens: the note
rides in the sealed `JoinRequest`, the request code is a local hash, and a
refusal is a sealed record sent by the existing `Answer` operation. D2 adds
one code envelope in `im-wire` that each code family (`IMINV`, `IMLNK`,
`IMVCH`) uses, then the direct-chat name and note, then two server bounds.

**Tech Stack:** Rust workspace; openmls; serde_json; XChaCha20-Poly1305
(`chacha20poly1305`); sha2; GPUI (`im-gui`); ratatui (`im-tui`).

**Spec:** `docs/superpowers/specs/2026-11-20-gateways-d-design.md`

## global constraints

- the screen word is `note` (never "says"); the field of each note is empty
  each time, with no default and no prefill.
- a note has the rules of `valid_own_name`
  (`crates/im-core/src/group/extension.rs:224`); an invalid note on receipt
  shows as no note.
- client-to-client JSON: no `deny_unknown_fields`, a `version: u16` field,
  a strict `version == VERSION` check. vault state and server wire types
  keep `deny_unknown_fields`.
- each new vault field is `#[serde(default)]`, so that a profile on disk
  still loads.
- secrets stay in `Zeroizing` buffers.
- markdown: format with `rumdl` (75 columns, see `AGENTS.md` and the global
  rules); `docs/rules/markdown.md` (small letters, last section "links and
  references").
- commits: one-line summary, empty line, a short text, bullets with *why*,
  lines at most 75; end with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- tests (`AGENTS.md`, "tests"): one test by name while you code; before a
  commit the tests of the task and the unit tests of each changed module.
  the full workspace run is only in tasks 5 and 10:
  `caffeinate -i cargo test -q --workspace 2>&1 | tail -n 30`.
- `du -sh target` before tasks 1 and 6; `cargo clean` when it is above 60
  GB.

## review focus

1. a reject on one device after another device of the approver has
   approved: the server takes only the first answer; the second `Answer` is
   refused and the client drops that item with no chat problem (test in
   task 3).
2. a hostile note (control characters, 1000 characters, RTL marks) shows as
   no note, and the request still shows (test in task 2).
3. a pasted code of the old plain form (`im:` + base64 of `IMINV007`...)
   reads as "older version", and the message guard still keeps it out of a
   chat, because an old personal code still carries a live right (test in
   task 7).
4. a code text with spaces or line breaks around it reads; a code with one
   changed character is `Invalid`, never a panic (test in task 6).
5. the request code that the joiner shows before its post is stored equals
   the code that the approver shows (test in task 2).

---

## part D1: the join

### Task 1: versions and unknown fields in client payloads

**Files:**

- Modify: `crates/im-core/src/group/contact.rs:391-446` (`JoinRequest`)
- Modify: the client-to-client types: `App` in
  `crates/im-core/src/client/state.rs:703`, `SelfApp` (same file),
  `LinkRequest`, `LinkReply`, `GatewayGrant` in
  `crates/im-core/src/group/link_code.rs`, the wire structs in
  `crates/im-core/src/group/{extension,device,self_state}.rs`
- Test: `crates/im-core/tests/contact.rs`, unit tests of the changed
  modules

**Interfaces:**

- Produces:
  `JoinRequest { version: u16, key_package: Vec<u8>, note: Option<String> }`
  with `#[serde(default, skip_serializing_if = "Option::is_none")]` on
  `note`; `pub const REQUEST_VERSION: u16 = 1`; `open_request` refuses a
  version other than `REQUEST_VERSION`.

- [ ] **step 1: write the failing tests** in
  `crates/im-core/tests/contact.rs`:
  `a_join_request_with_an_unknown_field_opens` (seal the JSON
  `{"version":1,"key_package":[1],"later":true}` by hand with the same
  cipher, `open_request` is `Ok`, `note` is `None`);
  `a_join_request_of_another_version_is_refused` (`"version":2` gives
  `Err`); `a_join_request_keeps_its_note` (round trip with
  `Some("anna")`).
- [ ] **step 2: run**
      `cargo test -q -p im-core --test contact join_request`; expected:
      compile error or FAIL.
- [ ] **step 3: implement** the `JoinRequest` change. make the callers
      (`client.rs:1164`, `client/join.rs:127`) set
      `version: REQUEST_VERSION, note: None`. a test helper may need
      `pub fn seal_request_bytes(secret, json: &[u8])` under `#[cfg(test)]`
      or a `pub(crate)` path; choose the smallest.
- [ ] **step 4: remove** `deny_unknown_fields` from each type of the file
      list that one client writes and another reads. keep it on the types
      that only the vault stores (`Chat`, `Outgoing`,
      `StoredRequest`, ...). each of these types has a `version` already;
      check that the readers compare it strictly. write one unit test for
      `App`: `an_app_record_with_an_unknown_field_reads` in the test module
      of `state.rs` (or next to the reader of `App`).
- [ ] **step 4b: a record from a newer version** (owner decision of
      2026-11-20). today a chat record of an unknown `kind`, or of a known
      kind with a higher `version`, fails `decode` in `client/sync.rs:1086`
      and is dropped with no trace. make such a record (valid JSON, an
      object with a string `kind`) store one history line
      `GroupEvent::Newer { sender: MemberId }` (`client/state.rs:464`,
      serde default for old vaults), shown by `names::event_line` as "NAME
      sent a message from a newer version; update the app". JSON that is
      not valid stays dropped. tests in
      `crates/im-evidence/tests/groups.rs`:
      `events_a_record_of_an_unknown_kind_gives_a_newer_line` and
      `events_a_text_of_a_higher_version_gives_a_newer_line` (send the raw
      record with a test seam that the module has, or add a
      `#[doc(hidden)] pub fn send_raw_app(&mut self, chat, json: &[u8])` on
      `Client`); also one in `direct_chat.rs` for a direct chat.
- [ ] **step 5: run** `cargo test -q -p im-core --test contact`,
      `cargo test -q -p im-core --lib group:: client::state`, and
      `cargo test -q -p im-evidence --test groups events_`; expected: PASS.
- [ ] **step 6: commit** "core: versions and open fields in client
  payloads".

### Task 2: the note of a joiner and the request code

**Files:**

- Modify: `crates/im-core/src/identity/{symbols,mod}.rs`
- Modify: `crates/im-core/src/client.rs` (`join`, `ChatView`, `ChatView`
  build at `client.rs:1700-1720`)
- Modify: `crates/im-core/src/client/{join,group,state}.rs`
- Test: `crates/im-evidence/tests/groups.rs`,
  `crates/im-core/tests/symbols.rs`

**Interfaces:**

- Consumes: `JoinRequest.note` (task 1).
- Produces:
  - `pub fn request_symbols(group_id: &[u8], signature_key: &[u8]) -> [usize; 12]`
    in `identity/symbols.rs`, exported from `identity`: the first 72 bits
    of SHA-256(`b"im-request-code-v1\0"` ‖ group ID ‖ signature key), 12
    symbols of 6 bits, high bits first.
  - `pub fn join_with_note(&mut self, text: &str, note: Option<&str>) -> Result<ChatId>`
    on `Client`; `join(text)` calls it with `None`. an invalid or empty
    note is an error before any post ("invalid note").
  - `PendingJoin` (state) keeps `note: Option<String>`
    (`#[serde(default)]`), and the sealed request carries it.
  - `StoredRequest` gets `note: Option<String>` (`#[serde(default)]`); the
    approver stores only a valid note.
  - `pub struct RequestView { pub name: String, pub note: Option<String>, pub code: [usize; 12] }`;
    `ChatView.requests: Vec<RequestView>` (was `Vec<String>`).
  - `ChatView.request_code: Option<[usize; 12]>`: set while the own group
    attempt waits (`Stage::PreparingGroupJoin` or
    `Joining { group: true }`), from the own leaf key and the expected
    group ID.

- [ ] **step 1: write the failing tests**: `request_symbols_are_stable` in
      `crates/im-core/tests/symbols.rs` (fixed input, fixed 12 values; two
      group IDs give two codes); in `groups.rs`:
      `join_note_shows_to_the_approver` (bob joins with
      `Some("bob from work")`; alice sees
      `requests[0].note == Some("bob from work")`; after `approve_one`, no
      member view and no `own_name` of bob has the note);
      `join_request_code_is_the_same_on_both_sides` (bob's `request_code`
      before the sync equals alice's `requests[0].code` after it);
      `join_note_that_is_invalid_shows_as_no_note` (a note of 1000
      characters and one with `\u{202e}` sent through the unchecked seal:
      the request shows with `note == None`);
      `join_note_is_refused_locally_when_invalid`.
- [ ] **step 2: run** `cargo test -q -p im-evidence --test groups join_`;
      expected: FAIL (compile).
- [ ] **step 3: implement** the interfaces. the joiner key is the signature
      key of its key package leaf; the approver takes it from
      `package.leaf_node().signature_key()` (as `group.rs:640` does).
      `name_members` and the approve path stay as they are: the note never
      goes into `own_names`.
- [ ] **step 4: fix** each user of `ChatView.requests`
      (`rg -n '\.requests' crates/im-app crates/im-gui crates/im-tui`) to
      use `.name`; the screens come in task 4.
- [ ] **step 5: run** `cargo test -q -p im-evidence --test groups join_`,
      `cargo test -q -p im-core --test symbols`, `cargo test -q -p im-app`;
      expected: PASS.
- [ ] **step 6: commit** "core: a note and a request code in a group join".

### Task 3: the refusal and the end of an attempt

**Files:**

- Modify: `crates/im-core/src/group/contact.rs` (refusal seal)
- Modify: `crates/im-core/src/client/{group,sync,join,state}.rs`,
  `crates/im-core/src/client.rs` (`Problem`)
- Test: `crates/im-evidence/tests/groups.rs`,
  `crates/im-core/tests/contact.rs`

**Interfaces:**

- Produces:
  - `pub fn seal_refusal(secret: &[u8; 32], package: &[u8]) -> Result<Vec<u8>>`
    and
    `pub fn open_refusal(secret: &[u8; 32], bytes: &[u8], package: &[u8]) -> bool`
    in `contact.rs`. the key: SHA-256 of `b"im-join-refusal-v1\0"` ‖ secret
    (the `keyed` helper); the plaintext: JSON
    `{"version":1,"request":HASH}` where HASH is the SHA-256 of the key
    package bytes; a random 24-byte nonce first. `open_refusal` is true
    only for a valid record of version 1 whose hash is the hash of
    `package`.
  - `Purpose::Refusal` in `client/state.rs`.
  - `Problem::RequestRefused` ("Your request to join was refused") and
    `Problem::NoAnswer` ("The invitation ended with no answer") in
    `client.rs`.

- [ ] **step 1: write the failing tests**: in `contact.rs`:
      `a_refusal_opens_only_for_its_request` (another package gives false;
      another secret gives false); in `groups.rs`:
      `join_reject_tells_the_joiner` (bob joins, alice rejects, sync: bob's
      chat has `problem == Some(Problem::RequestRefused)` and is closed;
      the server row has an answer, so a new post of carol is not counted
      as open); `join_wait_over_shows_no_answer` (advance the clock past
      the code expiry: `problem == Some(Problem::NoAnswer)`);
      `join_reject_after_approve_on_another_device_is_quiet` (alice has two
      devices; one approves, the other rejects before it syncs; after the
      syncs bob is a member and alice's chat has no problem).
- [ ] **step 2: run** `cargo test -q -p im-evidence --test groups join_`;
      expected: FAIL.
- [ ] **step 3: implement** `reject` (`group.rs:437`): find the invite
      secret of the request (`invite_secret(&request.invite)`), push an
      `Outgoing { purpose: Purpose::Refusal, payload: sealed, to: Some(request.reply) }`
      (only for a `Target::Answer` reply), then drop the request. the flush
      sends it by the `Target::Answer` path of `sync.rs:125`; on
      `Unauthorized`, `Invalid`, or a used slot it drops the item with no
      problem.
- [ ] **step 4: implement** the joiner side in `await_welcome`
  (`sync.rs:782`): for each record, `open_refusal` with the pending
  secret and package comes first; a true result closes the attempt
  (`close_attempt`) and sets `chat.problem = Some(RequestRefused)`. in
  `end_join` with no problem (the wait is over), set
  `chat.problem = Some(Problem::NoAnswer)` before the close.
- [ ] **step 5: run** the same tests and
      `cargo test -q -p im-core --test contact` and
      `cargo test -q -p im-core --lib client::join`; expected: PASS.
- [ ] **step 6: commit** "core: a refusal answer and a clear end of a
  join".

### Task 4: the screens of D1

**Files:**

- Modify: `crates/im-gui/src/views/{new_chat,info,feed}.rs`,
  `crates/im-gui/src/model/*` (the request rows and the own-name hint)
- Modify: `crates/im-tui/src/view/*`,
  `crates/im-app/src/{commands, state,worker}.rs`
- Modify: `crates/im-core/src/client.rs` (code preview)
- Test: `crates/im-app/tests/{commands,state,views}.rs`, GUI model tests
  next to the changed model files

**Interfaces:**

- Consumes: `RequestView`, `ChatView.request_code`, the problems of task 3.
- Produces:
  - `pub enum CodePreview { Direct { note: Option<String>, access: bool }, Group { title: String } }`
    and
    `pub fn preview_code(text: &str) -> Result<CodePreview, JoinProblem>`
    in `im-core` (no network, no vault); task 8 fills `note`.
  - `Action::Join(Zeroizing<String>, Option<String>)` and
    `Command::Import(Zeroizing<String>, Option<String>)`; the worker calls
    `join_with_note`.
  - terminal: `/join CODE [NOTE]` (the rest of the line after the code is
    the note); `/requests` lists `N. NAME  note: TEXT  code: SYMBOLS`.
  - GUI "Enter a code": under the field a line from `preview_code` ("A
    direct chat" / "Group: TITLE"); for a group a field "Note for the
    approver (optional)", empty each time; Accept sends both.

- [ ] **step 1: write the failing tests**: `commands.rs`:
      `join_takes_a_note_after_the_code`; `state.rs`:
      `requests_list_shows_note_and_code`; `views.rs`:
      `an_own_name_hint_says_note` (the text is `note: anna`, no `says`);
      `a_waiting_join_shows_its_request_code`;
      `a_refused_join_shows_its_line`.
- [ ] **step 2: run** `cargo test -q -p im-app`; expected: FAIL.
- [ ] **step 3: implement** the terminal and shared model parts; replace
      each "says:"
      (`rg -n 'says' crates/im-gui/src crates/im-tui/src crates/im-app/src`)
      with "note:". the request code shows as the symbols of
      `identity::SYMBOLS` in the form that the verification screen uses.
- [ ] **step 4: implement** the GUI parts: the request rows in Info show
  the note and the code; the waiting chat shows "Your request code:
  SYMBOLS"; the problems show as the problem line of the chat.
- [ ] **step 5: run** `cargo test -q -p im-app` and
      `cargo test -q -p im-gui --lib` (the GUI tests of the changed
      models); `cargo build -p im-gui -p im-tui`; expected: PASS.
- [ ] **step 6: commit** "gui, tui: the note, the request code, and the
  refusal on screens".

### Task 5: documents of D1 and the D1 gate

**Files:**

- Modify: `README.md` (current status, `/join CODE [NOTE]`),
  `docs/features.md` ("invitations and admission", "names"),
  `docs/protocol.md` (the `JoinRequest` fields, the version rule of client
  payloads, the request code, the refusal record), `docs/threat-model.md`
  (the note is a claim of the joiner; the refusal: who can make it; the
  server tells a refusal from a welcome by its size), `docs/storage.md`
  (`StoredRequest.note`, `PendingJoin.note`), `docs/backlog.md` (remove
  "group join name and request code", and the refusal part of "a flood of
  requests into a group link")

- [ ] **step 1: write** the document changes; run `rumdl` on each changed
      markdown file.
- [ ] **step 2: run** the full workspace:
  `caffeinate -i cargo test -q --workspace 2>&1 | tail -n 30`;
  expected: 0 failed.
- [ ] **step 3: commit** "docs: stage D1, the join".

## part D2: the codes

### Task 6: the code envelope

**Files:**

- Create: `crates/im-wire/src/envelope.rs`
- Modify: `crates/im-wire/src/lib.rs` (`pub mod envelope;`),
  `crates/im-wire/Cargo.toml` (`chacha20poly1305.workspace = true`)
- Test: unit tests in `envelope.rs`

**Interfaces:**

- Produces (in `im_wire::envelope`):
  - `pub const PREFIX: &str = "im:"`;
    `pub const SIZES: [usize; 4] = [384, 768, 1536, 2944]` (the padded
    plaintext sizes; the largest keeps the text under 4096 characters).
  - `pub fn seal(body: &[u8]) -> Result<Zeroizing<String>>`: body must
    start with an 8-byte magic and fit `SIZES[3] - 2`. the text is `im:` +
    base64url-no-pad(salt(16) ‖ ciphertext); the plaintext is
    `len(body) as u16 BE` ‖ body ‖ zeros up to the smallest size that fits;
    key = SHA-256(`b"im-code-envelope-v1\0"` ‖ salt); nonce = 24 zero bytes
    (one key for each salt); XChaCha20-Poly1305.
  - `pub fn open(text: &str) -> Option<Zeroizing<Vec<u8>>>`: trims the
    text; refuses a non-canonical base64, a plaintext size not in `SIZES`,
    a bad tag, nonzero padding, or a length past the plaintext; returns the
    body.
  - `pub fn plain_magic(text: &str) -> Option<[u8; 8]>`: the magic of an
    old plain code (the first 12 base64 characters after `im:`), for the
    "older version" text and the guard only.

- [ ] **step 1: write the failing tests**: `a_body_round_trips`;
      `two_seals_of_one_body_differ`;
      `bodies_of_close_sizes_give_one_length` (bodies of 170 and 300 bytes
      give texts of equal length); `the_text_has_no_fixed_start` (100 seals
      of one body: the first 4 characters after `im:` differ in most of
      them); `a_changed_character_is_refused` (no panic, `None`);
      `spaces_and_line_breaks_around_a_code_are_read`;
      `a_plain_old_code_gives_its_magic`.
- [ ] **step 2: run** `cargo test -q -p im-wire --lib envelope`; expected:
      FAIL.
- [ ] **step 3: implement** the module.
- [ ] **step 4: run** the same; expected: PASS.
- [ ] **step 5: commit** "wire: one envelope for the codes".

### Task 7: each code family in the envelope

**Files:**

- Modify: `crates/im-core/src/group/contact.rs`,
  `crates/im-core/src/group/link_code.rs`, `crates/im-wire/src/voucher.rs`,
  `crates/im-core/src/codes.rs`, `crates/im-app/src/commands.rs`
  (`secret_kind`), `crates/im-app/src/onboard.rs`,
  `crates/im-tui/src/setup.rs`, `crates/im-gui/src/model/unlock.rs` (only
  where they peek magics)
- Test: `crates/im-core/tests/contact.rs`, unit tests of `link_code.rs` and
  `voucher.rs`, `crates/im-app/tests/commands.rs`

**Interfaces:**

- Consumes: `im_wire::envelope::{seal, open, plain_magic}` (task 6).
- Produces:
  - new magics: `IMINV008` (direct), `IMINV009` (group), `IMINV010` (direct
    with a right), `IMLNK005`, `IMVCH002`. the body layouts stay as today
    after the magic.
  - one table of magics in `crates/im-core/src/codes.rs`:
    `pub const CHAT_MAGICS`, `pub const LINK_MAGICS`; the voucher magic
    stays in `im-wire` (it cannot use `im-core`); `is_chat_code`,
    `is_link_code`, `ContactCode::read`, `LinkCode::decode` use the table.
  - `pub enum CodeFamily { Chat, Link, Voucher }` and
    `pub fn code_family(text: &str) -> Option<CodeFamily>` in `codes.rs`:
    opens the envelope, else reads `plain_magic`; an old plain code also
    gives its family, so that the guard keeps it out of a chat.
  - an old plain code gives `JoinProblem::Unsupported` ("older version"), a
    newer magic inside the envelope gives `JoinProblem::Newer`.
  - `imv1:` vouchers keep their form; `ims1:` is not touched.

- [ ] **step 1: write the failing tests**: in `contact.rs`:
  `a_direct_code_and_a_personal_code_have_one_length` (same endpoint);
  `an_old_plain_personal_code_is_older` (a text built from the
  `IMINV007` layout gives `Unsupported`); in `commands.rs`:
  `an_old_plain_personal_code_is_kept_out_of_a_chat` and
  `an_enveloped_code_is_kept_out_of_a_chat` (each family); in
  `voucher.rs`: `a_voucher_round_trips_in_the_envelope`; in
  `link_code.rs`: `a_link_code_round_trips_in_the_envelope` and
  `an_imlnk009_code_is_from_a_newer_version` updated to the envelope.
- [ ] **step 2: run** `cargo test -q -p im-core --test contact`,
      `cargo test -q -p im-wire --lib voucher`,
      `cargo test -q -p im-core --lib link_code`,
      `cargo test -q -p im-app --test commands`; expected: FAIL.
- [ ] **step 3: implement** the families; delete each local peek of magics
      (`magic_of` in `voucher.rs`, `is_chat_code` heads) in favour of
      `open` and `plain_magic`. `imd --voucher` prints the new form (check
      `crates/im-server/src/main.rs` and its QR output).
- [ ] **step 4: run** the same tests and
      `cargo test -q -p im-server --test server_process` (vouchers by
      `imd`), `cargo test -q -p im-evidence --test devices link` and
      `--test access voucher`; expected: PASS.
- [ ] **step 5: commit** "codes: each family in the envelope".

### Task 8: the name of a new direct chat and its note

**Files:**

- Modify: `crates/im-core/src/client.rs` (`create_contact*`,
  `create_invitation*`, `join`, the "new chat" fallback at `:1659`),
  `crates/im-core/src/client/transfer.rs:246`,
  `crates/im-core/src/group/contact.rs` (`ContactCode.note`)
- Modify: `crates/im-app/src/{commands,state,worker}.rs`,
  `crates/im-gui/src/views/new_chat.rs`, `crates/im-tui/src/*` (help text)
- Test: `crates/im-evidence/tests/{direct_chat,access}.rs`,
  `crates/im-core/tests/contact.rs`, `crates/im-app/tests/*`

**Interfaces:**

- Consumes: the `IMINV008`/`IMINV010` layouts (task 7), `CodePreview` (task
  4).
- Produces:
  - `pub struct NewDirect { pub name: String, pub note: Option<String> }`
    in `im-core` (`client.rs`).
  - `create_contact(&mut self, new: &NewDirect) -> Result<String>`,
    `create_contact_on(&mut self, gateway, new: &NewDirect)`, the same for
    `create_invitation` and `create_invitation_on`. the name has the rules
    of a local label (`valid_title`) and is not empty; the note has the
    rules of `valid_own_name`; the chat of the creator gets `label = name`.
  - `ContactCode.note: Option<String>`: for a direct kind the body ends
    with `note length (u8)` ‖ note (UTF-8); a group code has none.
  - the receiver: `CodePreview::Direct.note`; its new chat gets
    `label = note` when the note is valid, else no label (the random local
    name shows).
  - `Action::Contact(NewDirect)`, `Action::ContactAccess(NewDirect)`,
    `Command::CreateContact(NewDirect)`,
    `Command::CreateInvitation(NewDirect)`.
  - terminal: `/contact [access] NAME [| NOTE]` (a `|` with spaces splits
    the name and the note).
  - GUI: the menu items open a sheet "New chat" with "Chat name, only on
    this device" and "Note for the receiver (optional)", both empty; Create
    is off while the name is empty; then the code sheet of today.
- the "new chat" fallback stays only for chats of old profiles that have no
  label; no new chat gets it.

- [ ] **step 1: write the failing tests**: `direct_chat.rs`:
  `a_new_direct_chat_has_the_name_of_its_creator`;
  `the_receiver_sees_the_note_before_it_joins` (via `preview_code`);
  `the_receiver_chat_is_named_by_the_note`;
  `a_code_with_no_note_gives_a_random_name`; `contact.rs`:
  `a_note_round_trips_in_a_direct_code` and
  `a_note_round_trips_in_a_personal_code`; `commands.rs`:
  `contact_takes_a_name_and_a_note`; `state.rs`: update the three
  `Command::CreateInvitation` matches and the `CreateContact` one.
- [ ] **step 2: run** `cargo test -q -p im-evidence --test direct_chat` and
      `cargo test -q -p im-app`; expected: FAIL.
- [ ] **step 3: implement**; move the test callers with one helper
      (`fn named(name: &str) -> NewDirect`) in
      `crates/im-evidence/tests/ common/mod.rs` and the unit tests of
      `im-app`.
- [ ] **step 4: run** `cargo test -q -p im-evidence --test direct_chat`,
      `--test access`, `--test gateways`, `--test chat_view`,
      `cargo test -q -p im-core --test contact`, `cargo test -q -p im-app`,
      `cargo build -p im-gui -p im-tui`; expected: PASS.
- [ ] **step 5: commit** "chats: a name and a note for a new direct chat".

### Task 9: bounds of answers and suites

**Files:**

- Modify: `crates/im-wire/src/lib.rs:158`,
  `crates/im-wire/src/keylist.rs:107`, `crates/im-core/src/client/ sync.rs`
  (a welcome that is larger than `MAX_ANSWER`)
- Test: `crates/im-server/tests/logs.rs`, unit tests of `keylist.rs`

**Interfaces:**

- Produces: `pub const MAX_ANSWER: usize = 65536`; `KeyListError::Form` for
  a key with an empty suite or a suite over 255 bytes.

- [ ] **step 1: write the failing tests**: `logs.rs`:
  `an_answer_over_the_limit_is_invalid` (65537 bytes gives
  `Code::Invalid`, 65536 bytes is stored); `keylist.rs`:
  `a_key_with_an_empty_suite_is_refused`,
  `a_key_with_a_long_suite_is_refused`.
- [ ] **step 2: run** `cargo test -q -p im-server --test logs answer`,
  `cargo test -q -p im-wire --lib keylist`; expected: FAIL.
- [ ] **step 3: implement**. the client checks a welcome against
  `MAX_ANSWER` before it queues it, and sets `Problem::Invalid` on the
  chat when it is larger (a group that large cannot admit by a link).
- [ ] **step 4: run** the same; expected: PASS.
- [ ] **step 5: commit** "wire: bounds of answers and key suites".

### Task 10: a warning in place of a block for a code in a chat

owner decision of 2026-11-20: a code in the message field is not blocked
any more; it goes out after a clear warning. this closes `BUGS.md` "a group
code cannot be sent to a person in a chat".

**Files:**

- Modify: `crates/im-app/src/{commands,state}.rs`,
  `crates/im-gui/src/model/composer.rs`, `crates/im-gui/src/views/` (the
  composer and a confirm sheet), `crates/im-tui/src/app.rs`
- Modify: `BUGS.md` (remove the entry), `docs/backlog.md` (the guard points
  of "gateways stage C follow-ups")
- Test: `crates/im-app/tests/{commands,state}.rs`, the GUI composer model
  tests, `crates/im-tui/tests/screen.rs`

**Interfaces:**

- Consumes: `code_family`, the guard of task 7 (a word `im:` with at least
  64 base64url characters counts as a code).
- Produces:
  - `SecretKind` gets the kinds `ChatCode` (a contact or group code with no
    right), `RightCode` (a personal invitation, `IMINV010`, or a voucher:
    it gives access to a server), and keeps `LinkCode`.
  - `pub fn code_warning(kind: SecretKind, chat: &str, people: usize) -> Option<&'static str>`-like
    text helper in `im-app` (exact form left to the builder) with these
    texts:
    - `ChatCode`: "This is an invitation code. Send it to CHAT?"
    - `RightCode`: "This code gives access to your server. Anyone in CHAT
      can use it, and it works only once. Send it?" (in a group, CHAT is
      "the N members of CHAT")
  - a device link code stays refused (`LINK_CODE_REFUSED`): it has no use
    for another person (Claude's call).
  - GUI: a paste of a code into the message field no longer opens "Enter a
    code"; the text stays in the field. Send opens a confirm sheet with the
    warning and three buttons: "Send", "Join this code" (opens "Enter a
    code" with the code), "Cancel" (the text stays).
  - terminal: Enter on a line with a code shows the warning as a local line
    and keeps the line in the input; a second Enter on the same unchanged
    text sends it; any edit or Esc clears the confirm. `/join CODE [NOTE]`
    stays as it is.
  - a setting "Warn before a code goes into a chat", on by default (owner,
    2026-11-20). it is kept in the profile (vault state, a serde default of
    true), so the GUI and the terminal of one profile share it:
    `Client::set_code_warning(on: bool)` and `Snapshot.code_warning: bool`.
    GUI: a switch in the settings of the profile; terminal:
    `/set code-warning on|off` (`/set` with no words lists the settings).
    off: a chat code and a right code go out with no warning; a device link
    code stays refused (Claude's call).
  - a code inside a sentence counts too (owner, 2026-11-20): each word of
    the text that starts with `im:` and has at least 64 base64url
    characters is a code for the warning, not only a line that starts with
    `im:`.

- [ ] **Step 1: write the failing tests**: `commands.rs`:
      `a_group_code_is_a_chat_code`, `a_personal_code_is_a_right_code`,
      `a_voucher_is_a_right_code`; `state.rs`:
      `a_code_in_a_chat_waits_for_a_confirm`,
      `a_second_send_of_the_same_code_goes_out`,
      `an_edit_clears_the_confirm`, `a_link_code_is_still_refused`,
      `a_code_inside_a_sentence_asks_first`,
      `with_the_warning_off_a_code_goes_at_once`,
      `the_code_warning_is_on_in_a_new_profile`; GUI composer model:
      `a_pasted_code_stays_in_the_field`, `send_of_a_code_asks_first`; TUI
      screen: `a_code_line_shows_the_warning`.
- [ ] **Step 2: run** `cargo test -q -p im-app`; expected: FAIL.
- [ ] **Step 3: implement** the kinds, the warning, the confirm state in
      `im-app`, then the GUI sheet and the terminal confirm.
- [ ] **Step 4: run** `cargo test -q -p im-app`,
      `cargo test -q -p im-gui --lib composer`, `cargo test -q -p im-tui`,
      `cargo build -p im-gui -p im-tui`; expected: PASS.
- [ ] **Step 5: commit** "app: a warning before a code goes into a chat".

### Task 11: documents of D2 and the stage gate

**Files:**

- Modify: `README.md` (current status: stage D;
  `/contact [access] NAME [| NOTE]`; the code form), `docs/features.md`
  (invitations, codes, vouchers, server), `docs/protocol.md` (the envelope,
  the new magics, `MAX_ANSWER`, the suite bound), `docs/threat-model.md`
  (what the envelope hides and what it does not), `docs/backlog.md` (remove
  the closed items: points 1 and 2 of "the screen of a new invitation
  code", "magic lists", the `MAX_ANSWER` and suite points of "gateways
  stage C follow-ups")

- [ ] **step 1: write** the changes; run `rumdl` on each changed markdown
      file; read the backlog outline (`rg -n '^#' docs/backlog.md`) and
      tell the owner each item that the stage touches.
- [ ] **step 2: run** the full workspace:
  `caffeinate -i cargo test -q --workspace 2>&1 | tail -n 30`;
  expected: 0 failed.
- [ ] **step 3: run** `python3 scripts/prove_first_chat.py` (the terminal
      proof uses the code texts).
- [ ] **step 4: commit** "docs: stage D2, the codes".

## links and references

- the design: `docs/superpowers/specs/2026-11-20-gateways-d-design.md`
- `AGENTS.md`, sections "tests" and "navigation"
- `docs/features.md`, "invitations and admission"
