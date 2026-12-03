# release data: schema versions and samples, implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** each build opens the data of each earlier 0.1.x version, refuses
newer data, keeps older clients working, and tells a new person that a
profile has no backup.

**Architecture:** a schema version with ordered steps for the server
(`PRAGMA user_version`) and for a profile (a record `schema`); stored
samples made by the real code under `samples/<version>/`, opened by each
build in `im-evidence`; a server that answers an unknown operation with
`invalid`.

**Tech Stack:** Rust, SQLCipher through `Vault`, the in-process fixture of
`im-evidence`.

**Spec:**
[`docs/superpowers/specs/2026-12-03-release-data-design.md`](../specs/2026-12-03-release-data-design.md),
with "decisions after the builder check".

## Global Constraints

- branch `feat/release-data`; commit only; the owner merges and pushes.
- source lines at most 75 characters; [coding style](../../rules/code.md).
- `SERVER_SCHEMA = 1`, `PROFILE_SCHEMA = 1`; a database or a profile with
  no version is version 0, and step 1 takes it to 1.
- each migration runs in one transaction; a failed step changes nothing.
- newer data: refused, not changed. texts: `tnomd`: "The database was made
  by a newer version of tnomd" (exit code of a bad configuration); a
  client: "This profile was made by a newer version of tnom. Update the
  app."
- the no-backup text: "There is no backup. If you lose all your devices,
  this profile and its chats are gone."
- samples use test passwords and test keys only.
- each task updates the agent documents of what it adds (AGENTS.md table,
  code-map, features, architecture, model, storage).

## Review Focus

1. a step that fails half way: the database keeps version 0 and its old
   tables (task 2, `a_failing_step_changes_nothing`).
2. `tnomd` started twice on the same database: the second start changes
   nothing (task 2, `migrate_twice_is_a_no_op`).
3. a profile opened read-only (a second process) is not migrated and still
   opens (task 3, `a_read_only_open_does_not_migrate`).
4. an unknown operation and then a known one on the same connection: both
   get replies (task 1,
   `an_unknown_operation_gets_invalid_and_the_connection_stays`).
5. a sample whose `key.bin` lost its file mode in git still opens (task 4,
   the copy sets 0600; `each_sample_opens_and_syncs`).

---

### Task 1: an unknown operation gets `invalid`

**Files:**

- Modify: `crates/im-server/src/lib.rs` (`handle_frame`),
  `crates/im-server/src/net.rs` (`parse`)
- Modify: `docs/protocol.md` (the rules of protocol changes)
- Modify: `docs/model.md` (`Plan::remove_leaves` exists: the crypto layer
  can remove one leaf; no client operation uses it yet)
- Test: `crates/im-server/tests/net.rs`, a unit test in `lib.rs`

**Interfaces:**

- Produces: a frame whose head parses but whose operation does not gets
  `Response { request_id: head.request_id, outcome: Error(Invalid) }`.

- [ ] **Step 1: Write the failing tests:**
      `handle_frame_answers_an_unknown_operation` (lib unit: a frame
      `{"version":4,"request_id":7,"operation":{"kind":"no_such"}}` gives
      `Error(Invalid)` with `request_id` 7) and
      `an_unknown_operation_gets_invalid_and_the_connection_stays`
      (`tests/net.rs`: over one raw TLS channel, the unknown frame, then a
      `hello`; both replies come, the second is `Hello`).
- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-server --lib handle_frame_answers`;
      `cargo test -q -p im-server --test net an_unknown`.
- [ ] **Step 3: Implement** in both parse paths.
- [ ] **Step 4: Run** `--test net`, `--lib`.
- [ ] **Step 5: Docs:** the rules in `docs/protocol.md` (spec, "scenario
      14"); the fix of `docs/model.md`.
- [ ] **Step 6: Commit** `fix: the server answers an unknown operation`.

### Task 2: the schema version of the server

**Files:**

- Create: `crates/im-server/src/schema.rs`
- Modify: `crates/im-server/src/lib.rs` (`QueueService::new` calls
  `schema::migrate` first; the column checks move to step 1),
  `crates/im-server/src/access.rs` (`create_tables` runs inside step 1),
  `crates/im-server/src/main.rs` (the newer database: exit and text)
- Test: `crates/im-server/tests/schema.rs`, unit tests in `schema.rs`,
  `tests/server_process.rs`

**Interfaces:**

- Produces: `pub const SERVER_SCHEMA: u32 = 1;`
  `pub fn migrate(conn: &Connection) -> Result<()>`;
  `pub struct NewerDatabase;` (an error type, `Display` with the text of
  the constraints).
- [ ] **Step 1: Write the failing tests:**
      `a_new_database_gets_the_current_version` (`user_version` = 1 after
      `QueueService::new`); `a_database_with_no_version_steps_to_one` (a
      vault with the tables of today made by hand, with `logs.epoch` and no
      `records.digest`, version 0: after `new`, version 1, the columns as
      today, its rows kept); `a_newer_database_is_refused_and_unchanged`
      (version 2: `new` fails with `NewerDatabase`, the bytes of the vault
      file are the same); `migrate_twice_is_a_no_op`;
      `a_failing_step_changes_nothing` (unit: `migrate_with(conn, steps)`
      with a second step that fails: version and tables as before);
      `a_newer_database_stops_tnomd` (`server_process.rs`: the exit code of
      a bad configuration and the text on stderr).
- [ ] **Step 2: Run them to see them fail.**
- [ ] **Step 3: Implement** `migrate` as `migrate_with(conn, &STEPS)`: read
      `user_version`; refuse a higher one; run each step after it in one
      transaction; write the new version in the same transaction.
- [ ] **Step 4: Run** `--test schema`, `--lib`, `--test server_process`,
      `--test logs`, `--test access`, `--test transfer`.
- [ ] **Step 5: Docs:** `docs/storage.md` (the version and the steps),
      `docs/architecture.md` (the start of `tnomd`), code-map.
- [ ] **Step 6: Commit** `feat: a schema version of the server database`.

### Task 3: the schema version of a profile

**Files:**

- Modify: `crates/im-core/src/vault.rs` (the steps at a writable open),
  `crates/im-app/src/worker.rs` (`UnlockFailure::Newer`), the unlock texts
  of `crates/im-gui` and `crates/im-tui`
- Test: unit tests in `vault.rs`, `worker.rs`

**Interfaces:**

- Produces: `pub const PROFILE_SCHEMA: u32 = 1;` in `vault.rs`;
  `pub struct NewerProfile;` (an error type); `UnlockFailure::Newer`.
- [ ] **Step 1: Write the failing tests:**
      `a_profile_with_no_version_steps_to_one` (a profile of today: after
      `Vault::open`, the record `schema` is 1);
      `a_newer_profile_is_refused_and_unchanged` (`schema` 2: `open` fails
      with `NewerProfile`; the file bytes are the same);
      `a_read_only_open_does_not_migrate` (`open_read_only` of a version 0
      profile opens and leaves no `schema` record);
      `unlock_of_a_newer_profile_reports_newer` (worker: the unlock gives
      `UnlockFailure::Newer`).
- [ ] **Step 2: Run them to see them fail.**
- [ ] **Step 3: Implement:** step 1 runs the OpenMLS storage migrations
      (idempotent) and writes `schema` = 1; the read of the version and the
      steps after the migrations run in one transaction. a read-only open
      refuses a newer profile and runs no step.
- [ ] **Step 4: Run** `cargo test -q -p im-core --lib vault`,
      `-p im-app --lib`, `-p im-evidence --test profile`.
- [ ] **Step 5: Docs:** `docs/storage.md`, `docs/architecture.md`.
- [ ] **Step 6: Commit** `feat: a schema version of a profile`.

### Task 4: stored samples and their checks

**Files:**

- Create: `crates/im-evidence/tests/samples.rs`, `samples/0.1.0-pre/` (made
  by the generator)
- Modify: `crates/im-evidence/tests/common/mod.rs` (a recording mailbox, a
  server vault at a known path)
- Modify: `docs/release.md` (the release step; the auto marks of 12, 14),
  README.md
- Test: `crates/im-evidence/tests/samples.rs`

**Interfaces:**

- Consumes: `SERVER_SCHEMA`, `PROFILE_SCHEMA` (tasks 2, 3).
- Produces:
  `samples/<version>/{server/, profiles/alice, profiles/bob, profiles/alice-2, frames.json, README.md}`.
- [ ] **Step 1: Write the tests:** `make_samples` (ignored; writes to the
      directory in `TNOM_SAMPLES_OUT`; the scenario of the spec);
      `samples_exist` (at least one directory under `samples/`);
      `each_sample_opens_and_syncs` (copy each sample to a temporary
      directory, set 0600 on each `key.bin`, pin the server clock to the
      time in its README, open the server and each profile, check the
      chats, the texts, the names, and the saved notes, run a pass of each,
      and a new text from alice reaches bob);
      `each_stored_frame_parses_and_gets_a_reply` (each frame parses as a
      `Request`, serializes back to the same JSON, and `handle_frame`
      answers it).
- [ ] **Step 2: Run** `samples_exist` and see it fail (no sample yet).
- [ ] **Step 3: Implement** the recording mailbox and the generator; run
      `TNOM_SAMPLES_OUT=samples/0.1.0-pre cargo test -q -p im-evidence
      --test samples make_samples -- --ignored`; check the size (at most 2
      MiB) and that no secret of a real person is in it.
- [ ] **Step 4: Run** `--test samples`.
- [ ] **Step 5: Docs:** `docs/release.md` (the step: run the generator on
      the release commit, commit the directory, run the tests), README.md,
      features, code-map, AGENTS.md table.
- [ ] **Step 6: Commit** `test: stored samples of release data`.

### Task 5: the first start says there is no backup

**Files:**

- Modify: `crates/im-gui/src/views/onboarding.rs` (the password hint),
  `crates/im-tui/src/setup.rs` (its first start text), README.md,
  `docs/release.md` (scenario 13)
- Test: unit tests in `onboarding.rs` and `setup.rs`

- [ ] **Step 1: Write the failing tests:**
      `the_first_start_says_there_is_no_backup` in each crate: the first
      start text contains the line of the constraints.
- [ ] **Step 2: Run them to see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the two tests and `-p im-gui --lib onboarding`,
      `-p im-tui --lib setup`.
- [ ] **Step 5: Commit** `feat: the first start says there is no backup`.

### the end

- [ ] the full workspace, clippy, fmt; the final review; the plan table in
      `docs/superpowers/README.md`.
