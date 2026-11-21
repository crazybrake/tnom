# Gateways E main part Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** a moved chat says where its older messages are, a person learns
that a grant gave access and when the first invitation comes, a one-time
group code asks for no note, and `imd` starts as a service.

**Architecture:** two new local event lines in the chat history (core); one
new server operation behind a feature, with a new registration column; a
refusal of a note for an at-once code; new password sources in `imd`. no
existing frame changes.

**Tech Stack:** Rust 1.99.1, rusqlite (server), serde JSON frames
(`im-wire`), GPUI, ratatui.

**Spec:**
[`docs/superpowers/specs/2026-11-21-gateways-e-design.md`](../specs/2026-11-21-gateways-e-design.md)

## Global Constraints

- branch `feat/gateways-e2`; one commit for each task.
- English (Simplified Technical English) in code comments and texts;
  [`docs/rules/code.md`](../../rules/code.md); line length 75.
- no existing wire frame changes; a new operation is used only when the
  gateway names its feature in `hello`. an old client of 0.1.x keeps
  working.
- the server keeps its data: each schema change is an
  `ALTER TABLE ... ADD COLUMN ... NOT NULL DEFAULT` with a check of
  `pragma_table_info`, as for `daily.exchanged` in
  `crates/im-server/src/access.rs`.
- no password in an environment variable of `imd`.
- tests: the tests that a task names, the unit tests of each changed
  module, each test file that uses changed code (AGENTS.md, "tests"); the
  full workspace only in task 7.
- each task updates `docs/features.md` and the matching documents
  (README.md, `docs/protocol.md`, `docs/storage.md`,
  `docs/threat-model.md`) in the same commit; markdown through `rumdl` (see
  `~/.claude/CLAUDE.md`).
- each long run starts with `caffeinate -i`.

## Review Focus

- a chat made on another own device after the link (an arrival with a
  maker) must not get the moved-chat line; a chat that the primary
  transferred must get it once, also after a restart of the device in the
  middle of the adopt.
- a grant that the asking device redeems twice (a retry after a lost reply)
  must give one access line, not two.
- a server from before this stage (no `invite_state` feature): the client
  must not send `InviteState`, and the texts stay as in part 0.
- a registration from a right whose delay ended: `delayed` is false, and
  the texts go back to "N left".
- `--password-file` on a path that is a symlink to a regular file, a
  directory, or a FIFO: only a regular file (after the link) is read; a
  FIFO must not block the start.

---

### Task 1: the moved-chat line (part A)

**Files:**

- Modify: `crates/im-core/src/client/state.rs:487` (`GroupEvent`),
  `crates/im-core/src/client/names.rs:56` (`line`),
  `crates/im-core/src/client/transfer.rs:767-779` (the arrival in the
  adopt).
- Test: `crates/im-evidence/tests/devices_sync.rs`,
  `crates/im-core/src/client/names.rs` (module `tests`).

**Interfaces:**

- Produces: `GroupEvent::MovedHere` (no fields). `line` gives "Earlier
  messages are on your other devices".

- [ ] **Step 1: write the failing tests** in `devices_sync.rs`:
      `a_moved_chat_says_where_its_older_messages_are` (the primary has a
      direct chat and a group before the link; after the link and the
      adopt, the new device shows the line once, as the first row, in
      each); `a_chat_made_on_the_other_device_has_no_moved_line` (follow
      `a_chat_made_on_the_second_device_reaches_the_primary`: no row with
      that text). in `names.rs`: `the_moved_line_has_its_text`.
- [ ] **Step 2:** run
      `caffeinate -i cargo test -q -p im-evidence --test devices_sync moved`
      and `cargo test -q -p im-core --lib names`; expected: fail (no
      variant).
- [ ] **Step 3:** add the variant and its text; in the arrival, when
      `maker.is_none()`, call
      `chat.add_events(vec![GroupEvent::MovedHere], (0, now), 0)` before
      `state.chats.push(chat)`, with `now` from the clock that the module
      uses. the event id must not collide with the ids of later events
      (`event-0-0`); check `add_events` ids and use a distinct id if
      needed.
- [ ] **Step 4:** run the tests of step 2 and
      `cargo test -q -p im-evidence --test devices`, `--test devices_sync`;
      expected: pass.
- [ ] **Step 5:** update `docs/features.md` (devices); remove the backlog
      item "a moved chat says where its older messages are"; commit
      `feat: a moved chat says where its older messages are`.

### Task 2: no note for a one-time group code (part D)

**Files:**

- Modify: `crates/im-core/src/client.rs:218` (`CodePreview`) and `:253`
  (`preview_code`), `:1194` (`join_with_note`);
  `crates/im-app/src/state.rs` (`Action::Join`, `Action::JoinAsk`);
  `crates/im-gui/src/views/new_chat.rs` (the join sheet: `group` from the
  preview); `crates/im-app/src/text.rs` (`preview_line`).
- Test: `crates/im-core/tests/contact.rs`, `crates/im-app/tests/state.rs`,
  `crates/im-gui/src/views/new_chat.rs` (module `tests`),
  `crates/im-evidence/tests/groups.rs`.

**Interfaces:**

- Produces: `CodePreview::Group { title: String, at_once: bool }`;
  `at_once` is true for `InviteKind::Once`. `JoinProblem::NoNoteAtOnce`
  with the text "This code admits you at once; nobody reads a note".

- [ ] **Step 1: write the failing tests**: `contact.rs`
      `a_once_code_previews_at_once` (a once code: `at_once: true`; a link
      code: `false`); `state.rs` `a_note_with_an_at_once_code_is_refused`
      (`Action::Join(once_code, Some(note))` gives no command and the
      notice text; `Action::Join(once_code, None)` gives
      `Command::Import`); `new_chat.rs`
      `the_join_sheet_has_no_note_for_an_at_once_code` (no element with the
      note selector); `groups.rs` `join_with_note_refuses_an_at_once_code`
      (error `NoNoteAtOnce`, `fixture.shared.requests()` unchanged).
- [ ] **Step 2:** run each; expected: fail.
- [ ] **Step 3:** implement; `preview_line` for a group stays "Group:
      TITLE". `JoinProblem::NoNoteAtOnce` maps to its text in
      `action_failure_message`.
- [ ] **Step 4:** run `cargo test -q -p im-core --test contact`,
      `-p im-app --test state`, `-p im-gui --lib views::new_chat`,
      `caffeinate -i cargo test -q -p im-evidence --test groups join`;
      expected: pass.
- [ ] **Step 5:** update `docs/protocol.md` and the stage D design (the
      note is for a link code only), README.md (`/join`),
      `docs/features.md`; remove the BUGS.md entry "the note of a joiner by
      a one-time code is lost"; commit
      `fix: a one-time group code asks for no note`.

### Task 3: the server tells the delay (part C, server)

**Files:**

- Modify: `crates/im-wire/src/lib.rs` (`features`: add
  `INVITE_STATE = "invite_state"`;
  `Operation::InviteState { secret: Token }`;
  `Reply::InviteState { invite: u32, next_at: u64, delayed: bool }`; the
  name of the operation in the match at `:498`),
  `crates/im-server/src/lib.rs:24` (`FEATURES`) and the dispatch next to
  `Operation::Balance` (`:1266`), `crates/im-server/src/access.rs` (schema
  `:140`, migration, `Registration`, `add_registration:399`, the redeem at
  `:755`, new `invite_state`).
- Test: `crates/im-server/src/access.rs` (module `tests`),
  `crates/im-server/tests/access.rs`, `crates/im-wire/src/lib.rs` (round
  trip).

**Interfaces:**

- Produces: column `registrations.delay_until INTEGER NOT NULL DEFAULT 0`;
  `add_registration(conn, hash, now, settings, first_refill, delay_until: u64)`;
  `pub(crate) fn invite_state(conn, settings, now, secret) -> Result<Reply>`:
  `invite` and `next_at` exactly as `balance`,
  `delayed = now < delay_until`.
- the redeem of a right of kind `Invite` writes
  `delay_until = now + invite_delay`; a voucher writes 0.

- [ ] **Step 1: write the failing tests**: `access.rs` unit
      `invite_state_is_delayed_only_after_a_right` (a voucher registration:
      `delayed: false`; a right registration: `true` before
      `now + invite_delay`, `false` after it; `invite` and `next_at` equal
      to `balance`); `an_old_table_gets_delay_until` (make the old
      `registrations` table with no column, run the schema setup, read 0
      for the old row); `tests/access.rs`
      `invite_state_answers_and_is_named_in_hello` (the feature is in
      `hello`; an unknown secret gives `unauthorized`); `im-wire` round
      trip of the new request and reply.
- [ ] **Step 2:** run `cargo test -q -p im-server --lib access`,
      `--test access invite_state`, `cargo test -q -p im-wire`; expected:
      fail.
- [ ] **Step 3:** implement.
- [ ] **Step 4:** run the tests of step 2 and
      `cargo test -q -p im-server --test logs`, `--test server_process`;
      expected: pass.
- [ ] **Step 5:** `docs/protocol.md` (operation, reply, feature, an example
      frame, the delay rule), `docs/storage.md` (the new column),
      `docs/features.md`; commit
      `feat: the server tells the delay of a new member`.

### Task 4: the clients show the delay (part C, client)

**Files:**

- Modify: `crates/im-core/src/client/tokens.rs:1233-1251` (`balance`),
  `crates/im-core/src/client.rs` (`GatewayView`, `gateway_views` at
  `:1754`), `crates/im-app/src/text.rs` (`balance_text`),
  `crates/im-gui/src/model/members.rs` (`access_invitation`),
  `crates/im-app/src/state.rs` (`no_chat_budget`, the reason of an accept),
  each struct literal of `GatewayView` in tests.
- Test: `crates/im-evidence/tests/access.rs`,
  `crates/im-app/tests/views.rs`, `crates/im-gui/src/model/members.rs`
  (module `tests`).

**Interfaces:**

- Consumes: `Operation::InviteState`, `Reply::InviteState`,
  `features::INVITE_STATE` (task 3).
- Produces: the kept balance holds `delayed`;
  `GatewayView.invite_delayed: bool`;
  `balance_text(balance: Option<(u32, u64)>, delayed: bool) -> Option<String>`;
  `Client::balance` returns `(u32, u64)` as today and keeps `delayed`
  beside it.
- texts: `balance_text` in delay: "0 left, you can invite from DATE"; the
  off reason in delay: "A new member can invite from DATE"; the part 0
  sentence "A new member gets the first one some days after the join." goes
  away.

- [ ] **Step 1: write the failing tests**: `access.rs`
      `a_right_registration_reads_its_delay` (a person from a personal
      invitation: `invite_delayed: true`; a voucher person: `false`) and
      `a_gateway_without_invite_state_gets_no_such_request` (a gateway with
      the feature list of before:
      `fixture.shared.count("invite_state") == 0`,
      `invite_delayed: false`); `views.rs`
      `the_balance_text_names_the_delay`; `members.rs`
      `the_off_reason_names_the_delay`.
- [ ] **Step 2:** run; expected: fail.
- [ ] **Step 3:** implement; `balance` sends `InviteState` when
      `need_feature(INVITE_STATE)` passes, else `Balance` with
      `delayed: false`.
- [ ] **Step 4:** run
      `caffeinate -i cargo test -q -p im-evidence --test access`,
      `-p im-app`, `-p im-gui --lib model::members`,
      `-p im-tui --test screen`; expected: pass.
- [ ] **Step 5:** README.md (`/status` texts), `docs/features.md`; in
      BUGS.md remove "an invited person gets access but cannot invite, and
      does not learn why" only after task 5; commit
      `feat: the clients name the delay of a new member`.

### Task 5: the access line (part B)

**Files:**

- Create: `crates/im-core/src/time.rs`.
- Modify: `crates/im-app/src/time.rs`, `crates/im-core/src/client/state.rs`
  (`GroupEvent`), `crates/im-core/src/client/names.rs` (`line`),
  `crates/im-core/src/client/asks.rs:770-790` (the redeem of a grant), the
  ask control: `crates/im-gui/src/model/members.rs` and `banners.rs` (no
  ask for a gateway with a registration), `crates/im-app/src/state.rs`
  (`/access ask` refuses with the `HasAccess` text before a command).
- Test: `crates/im-evidence/tests/access.rs`,
  `crates/im-core/src/client/names.rs`, `crates/im-app/tests/state.rs`,
  `crates/im-gui/src/model/members.rs`.

**Interfaces:**

- Consumes: the kept `delayed` and `next_at` (task 4).
- Produces:
  `GroupEvent::Access { server: String, invite_from: Option<u64> }`. text:
  "You have access to SERVER now" and, with `invite_from`, " You can invite
  from DATE." DATE is the local date `YYYY-MM-DD`: move `local_time` and
  `day` from `crates/im-app/src/time.rs` to a new
  `crates/im-core/src/time.rs` (`pub fn day(timestamp: u64) -> String`),
  and let `im_app::time::day` call it, so both crates show the same date.
  update `docs/code-map.md` for the new module.
- after a good `redeem_right` of a grant: read the balance of that gateway
  once; `invite_from = Some(next_at)` when `delayed`, else `None`; a failed
  read gives `None`. add the event to the chat of the ask once: only on the
  try that changes the ask from open to `Granted`, so a retry after a lost
  reply adds nothing.

- [ ] **Step 1: write the failing tests**: `access.rs`
      `a_redeemed_grant_says_access_now` (one event line with the server
      name; with a delay, the date),
      `a_retried_grant_gives_one_access_line`,
      `a_failed_redeem_gives_no_access_line`; `names.rs`
      `the_access_line_has_its_text`; `state.rs`
      `an_ask_for_a_gateway_with_a_registration_is_refused_at_once`;
      `members.rs` `no_ask_item_for_a_registered_gateway`.
- [ ] **Step 2:** run; expected: fail.
- [ ] **Step 3:** implement.
- [ ] **Step 4:** run
      `caffeinate -i cargo test -q -p im-evidence --test access`,
      `cargo test -q -p im-core --lib names`, `-p im-app --test state`,
      `-p im-gui --lib model`; expected: pass.
- [ ] **Step 5:** `docs/features.md`, README.md (access inside a chat);
      remove the BUGS.md entry "an invited person gets access but cannot
      invite, and does not learn why" and the matching backlog items of
      "access and note follow-ups"; commit
      `feat: a person learns that a grant gave access`.

### Task 6: `imd` under a supervisor (part E)

**Files:**

- Modify: `crates/im-server/src/main.rs:525` (`password`) and the `imd` CLI
  struct (a new `--password-file PATH`; not in `CommonArgs`, which the
  clients share).
- Create: `docs/server-service.md` (a systemd unit with `LoadCredential`, a
  launchd plist with a password file, a Docker example with a secret file).
- Test: `crates/im-server/tests/server_process.rs`,
  `crates/im-server/src/main.rs` (unit tests of the file check).

**Interfaces:**

- Produces: `fn password_source(args, env) -> Source` with
  `enum Source { Fd(i32), File(PathBuf), Credential(PathBuf), Terminal }`,
  in the order fd, `--password-file`, `IMD_PASSWORD_FILE`,
  `$CREDENTIALS_DIRECTORY/imd-password`, terminal;
  `fn read_password_file(path) -> Result<Zeroizing<String>, Exit>`.
- the file check runs on the metadata after the link is followed: a regular
  file, no write right for the group and the others (`mode & 0o022 == 0`);
  a file that the others can read gives a log warning. a FIFO or a
  directory is refused before a read. one trailing `\n` (or `\r\n`) is
  removed.
- the log names the source, never the value. with no terminal and no
  source: an error that names `--password-fd`, `--password-file`,
  `IMD_PASSWORD_FILE`, and `$CREDENTIALS_DIRECTORY/imd-password`. `--setup`
  does not change.

- [ ] **Step 1: write the failing tests**: unit
      `a_writable_file_is_refused`, `a_fifo_is_refused`,
      `a_readable_file_starts_with_a_warning`, `the_first_source_wins`;
      `server_process.rs` `imd_starts_from_a_password_file`,
      `imd_starts_from_imd_password_file`,
      `imd_starts_from_a_systemd_credential`,
      `no_terminal_and_no_source_names_the_sources` (each runs the binary
      with stdin not a terminal, as the tests there do).
- [ ] **Step 2:** run `cargo test -q -p im-server --bin imd`,
      `--test server_process`; expected: fail.
- [ ] **Step 3:** implement.
- [ ] **Step 4:** run the tests of step 2; expected: pass.
- [ ] **Step 5:** README.md (each option and variable with its default and
      an example), `docs/server-service.md`, `docs/threat-model.md` (the
      sources and their risks; no environment value), `docs/code-map.md` if
      a module is added; remove the backlog item "start of the server under
      a supervisor"; commit
      `feat: imd reads its password from a file or a systemd credential`.

### Task 7: the end of the stage

- [ ] **Step 1:**
      `caffeinate -i cargo test -q --workspace 2>&1 | tail -n 30`, then the
      build, fmt, and clippy commands of AGENTS.md.
- [ ] **Step 2:** a final review of the branch
      (superpowers:requesting-code-review).
- [ ] **Step 3:** `docs/release.md` (the auto marks of scenarios 1, 6, 7
      with the commit), `docs/superpowers/README.md` (stage E state),
      README.md "current status".
- [ ] **Step 4:** tell the owner which tests ran and the live checks for
      each part.
