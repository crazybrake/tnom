# fixes from the load tests: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** no limit and no failure that the load tests found passes with no
message for a person or the operator; a restart of `tnomd` leaves no client
without news for more than a few seconds.

**Architecture:** a group limit of 300 members; a welcome too large for its
record carries no tree, and the tree goes to the joiner as an encrypted
object in a transfer log (`im-core`); a size check before each add commit;
shorter reconnect pauses (`im-app`); a setup of `tnomd` with no terminal
(`im-server`); then documents and the final run.

**Tech Stack:** Rust workspace, openmls 0.9, SQLite vaults, tokio server.

**Spec:** [design](../specs/2026-12-10-load-fixes-design.md)

**Branch:** `feat/load-fixes`

## Global Constraints

- a group has at most 300 members (`MAX_MEMBERS`), with up to `MAX_DEVICES`
  devices for each member.
- `MAX_ENVELOPE` 256 KiB, `MAX_FRAME` 512 KiB, `MAX_ANSWER` 180 KiB.
- the tree on the server is encrypted; only the joiner gets the key, inside
  the welcome record.
- the frame limits and the welcome form change with no version step:
  release 0.1 is not out. the samples of `samples/0.1.0-pre` must still
  open.
- the top reconnect pause is 5 s, with a random part of up to 20 % of the
  pause.
- the enrollment secret never goes to standard output, standard error, or a
  log.
- documents: English (Simplified Technical English); each changed markdown
  file is formatted with `rumdl` (line length 75), as in AGENTS.md.
- tests: one test by its name while coding; the tests of each task before
  its commit; the full workspace once, in task 8.

## Review Focus

1. the tree object is gone (7 days passed, or the server refused the
   upload) when the joiner reads it: the join ends with a problem, not a
   wait (task 4, `a_missing_tree_ends_the_join_with_a_problem`).
2. the committer stops (process end) after its commit merged and before the
   tree upload ends: after a restart the upload goes on, and the welcome
   goes out after it (task 4, `a_stop_before_the_tree_upload_goes_on`).
3. a join by a code into a full group: the joiner sees "the group is full",
   not a wait; the tree of the group does not change (task 5,
   `a_join_into_a_full_group_is_refused`).
4. a restart of the server while a text waits: the text arrives once, in
   under 10 s after the server listens (task 6,
   `a_server_back_after_eight_seconds_delivers_within_seven`).
5. `tnomd --setup` with no terminal on an existing profile: it changes
   nothing and says so (task 7,
   `setup_with_no_terminal_on_an_existing_profile_changes_nothing`).

---

### Task 1: measure the welcome with more devices (done, `0497395`)

**Files:**

- Modify: `crates/im-evidence/tests/measure.rs` (`welcome_sizes`)
- Modify: `docs/load.md` (section "measurements")

**Interfaces:**

- Produces: the bytes of the welcome and of the commit for each member and
  for each device, in `docs/load.md`. task 2 sets the limits from them.

- [ ] **Step 1: add `MEASURE_DEVICES` to `welcome_sizes`**

  the environment variable gives the devices of each joiner (default 1, at
  most `MAX_DEVICES`). before a joiner joins, link `MEASURE_DEVICES - 1`
  new clients to it with `common::devices::link`; after the join, sync the
  joiner, its devices, and the owner until the group holds each leaf. print
  the leaf count of the group in each row.

- [ ] **Step 2: run it for 1, 2, and 5 devices up to 40 members**

  Run:
  `MEASURE_DEVICES=5 MEASURE_MAX=40 cargo test -q -p im-evidence --test measure welcome_sizes -- --ignored --nocapture`
  (and the same with 1 and 2). Expected: a table for each run; no add
  fails.

- [ ] **Step 3: fit the bytes for each member and each device**

  from the rows, find `a` (bytes for each member) and `b` (bytes for each
  leaf) of the welcome and of the commit, and the welcome of 300 members
  with 5 devices. write a table and the fit in `docs/load.md`,
  "measurements", with the command.

- [ ] **Step 4: commit**

  `git commit` of `measure.rs` and `docs/load.md`: "Measure the welcome of
  groups with more devices".

### Task 2: frame limits and the member limit

**Files:**

- Modify: `crates/im-wire/src/lib.rs` (`MAX_FRAME`, `MAX_ENVELOPE`,
  `MAX_ANSWER`, their unit tests)
- Modify: `crates/im-core/src/group/rules.rs`,
  `crates/im-core/src/group/extension.rs` (`MAX_MEMBERS`)
- Modify: `docs/protocol.md`, `docs/architecture.md` ("limits and where
  they are set"), `README.md` (group limit)
- Test: `im-wire` unit tests, `crates/im-core/src/group/` rules unit tests

**Interfaces:**

- Produces: `pub const MAX_MEMBERS: usize = 300;` in
  `crates/im-core/src/group/rules.rs`, used by `extension.rs` (one
  constant). `MAX_ENVELOPE = 262144`, `MAX_FRAME = 524288`,
  `MAX_ANSWER = 184320`.

- [ ] **Step 1: write the failing tests**

  rules: `a_group_of_301_members_is_refused` (a change to 301 roles gives
  `RuleError::Size`) and `a_group_of_300_members_is_allowed`. `im-wire`:
  update the limit tests to the new values; the existing test that an
  `Answer` frame of `MAX_ANSWER` fits `MAX_ENVELOPE` after base64 stays.

- [ ] **Step 2: run them; the 301 test fails**

  Run: `cargo test -q -p im-core --lib a_group_of_301`. Expected: FAIL.

- [ ] **Step 3: set the constants**

- [ ] **Step 4: run the tests**

  Run: `cargo test -q -p im-wire --lib`,
  `cargo test -q -p im-core --lib rules`,
  `cargo test -q -p im-server --test net`. Expected: PASS.

- [ ] **Step 5: documents**: README.md "groups have up to 300 members" (any
      number of devices; no "1000"); the limits table of
      `docs/architecture.md`; the record limit of `docs/protocol.md`.

- [ ] **Step 6: commit**: "Limit groups to 300 members and raise the frame
  limits".

### Task 3: MLS: a welcome with no tree, a join with a tree from outside

**Files:**

- Modify: `crates/im-core/src/chat_crypto/mod.rs` (the create and join
  configurations with `use_ratchet_tree_extension(true)`)
- Modify: `crates/im-core/src/chat_crypto/group.rs` (`commit`, `Committed`,
  `join_group`)
- Test: `crates/im-core/src/chat_crypto/tests.rs`

**Interfaces:**

- Produces:
  - `Committed { commit, welcome, tree: Option<Vec<u8>>, leaving }`:
    `welcome` holds the tree when the welcome with the tree is at most
    `inline: usize` bytes (a new parameter of `commit`); else `welcome` has
    no tree, and `tree` is the TLS bytes of the exported ratchet tree of
    the new epoch.
  - `pub(crate) fn commit(conn, gid, signer, plan, inline: usize) -> Result<Committed>`.
  - `pub(crate) fn join_group(conn, bytes, tree: Option<&[u8]>, own_leaf, own_root, expected, active) -> Result<(Vec<u8>, GroupState)>`:
    passes the tree to `into_staged_welcome`.
  - a loaded group with the old stored join configuration gets the new one
    (`MlsGroup::set_configuration`) before its next commit.

- [ ] **Step 1: write the failing tests**

  - `a_large_welcome_leaves_the_tree_out`: a group of 3; commit an add with
    `inline` 0; `welcome` has no ratchet tree extension, `tree` is some.
  - `a_join_with_the_tree_from_outside_works`: the joiner calls
    `join_group` with that `tree` and reaches the epoch of the group.
  - `a_changed_tree_is_refused`: one byte of `tree` changed; `join_group`
    fails.
  - `a_small_welcome_keeps_the_tree`: `inline` `usize::MAX`; `tree` is
    none, and `join_group` with no tree works.

- [ ] **Step 2: run them; they do not build or they fail**

  Run: `cargo test -q -p im-core --lib chat_crypto`. Expected: FAIL.

- [ ] **Step 3: implement**: the configurations ask for no tree in the
  welcome; `commit` makes the welcome with the tree first when it fits
  `inline`, else without it (builder's call: make it twice, or estimate
  from the size of the exported tree). each caller of `commit` passes
  `usize::MAX` until task 4.

- [ ] **Step 4: run the tests of `chat_crypto` and of groups**

  Run: `cargo test -q -p im-core --lib chat_crypto`,
  `cargo test -q -p im-evidence --test groups`. Expected: PASS.

- [ ] **Step 5: commit**: "Let a welcome leave the tree out".

### Task 4: the tree as an encrypted object on the server

**Files:**

- Create: `crates/im-core/src/client/tree_object.rs` (seal, parts, upload,
  download of a tree; one module)
- Modify: `crates/im-core/src/client/group.rs` (the welcome send near
  `WELCOME_MAGIC`, `join_from_welcome`),
  `crates/im-core/src/client/ transfer.rs` (the welcome of an own device),
  `crates/im-core/src/client/ state.rs` (`PendingCommit.tree`, the joiner's
  tree download state), `crates/im-core/src/client/sync.rs` (where the
  joiner reads its welcome)
- Modify: `docs/code-map.md` (the new module), `docs/protocol.md`,
  `docs/storage.md`, `docs/threat-model.md`
- Test: `crates/im-evidence/tests/groups.rs`,
  `crates/im-evidence/tests/devices.rs`, unit tests in `tree_object.rs`

**Interfaces:**

- Consumes: `Committed.tree`, `join_group(.., tree, ..)` (task 3);
  `Client::transfer_log`, `history_move::seal_part` and `open_part` as the
  model of the encryption of parts.
- Produces:
  - `const WELCOME_TREE_MAGIC: &[u8; 4] = b"IMW3";` the record: magic, the
    seq (8 bytes), the chain point (32), the transfer log id (32), its read
    token (32), the key (32), the part count (u16), the SHA-256 of the
    encrypted parts in order (32), then the welcome.
  - `pub(super) fn tree_parts(tree: &[u8], key: &[u8; 32]) -> Result<Vec<Vec<u8>>>`
    (parts of at most `MAX_ENVELOPE - 1024` bytes) and
    `pub(super) fn tree_of(parts: &[Vec<u8>], key: &[u8; 32], hash: &Hash) -> Result<Vec<u8>>`.
  - `PendingCommit.tree: Option<TreeUpload>` with the tree, the key, the
    log, its tokens, and the count of parts sent: the upload survives a
    restart.
  - test hook `Client::test_tree_inline(limit: Option<usize>)`
    (thread-local, as `commit_only_first_leave`): the `inline` limit of the
    commits of this thread, so a group of 3 takes the object path.

- [ ] **Step 1: write the failing tests**

  - `tree_object.rs`: `tree_parts_and_tree_of_round_trip` (a tree of 600
    KB); `a_changed_part_is_refused`.
  - `groups.rs` `a_join_by_code_takes_the_tree_from_the_server`: hook
    `Some(0)`; owner and one member; a third joins by a one-time code; all
    three send and read a text; the server holds one transfer log.
  - `groups.rs` `a_missing_tree_ends_the_join_with_a_problem`: hook
    `Some(0)`; the transfer log is removed on the fixture server before the
    joiner reads it; the joiner gets `Problem::Lost` or a new problem with
    a clear text (builder's call), not a wait.
  - `groups.rs` `a_stop_before_the_tree_upload_goes_on`: hook `Some(0)`;
    the owner stops (drop the client) after the commit merged and before
    each part is sent (a test hook as the other stop hooks); the owner
    opens again and syncs; the joiner joins.
  - `devices.rs` `a_new_device_takes_the_group_tree_from_the_server`: hook
    `Some(0)`; a member links a device; the device joins the group and
    sends.

- [ ] **Step 2: run them; each fails**

  Run:
  `cargo test -q -p im-evidence --test groups a_join_by_code_takes_the_tree`
  (and each name). Expected: FAIL.

- [ ] **Step 3: implement the committer side**: the `inline` limit is the
      target record limit of the welcome (`MAX_ANSWER` for an answer,
      `MAX_ENVELOPE` for a log or self group record) minus the head; with a
      `tree`, the committer makes a transfer log on the gateway of the
      group, sends the parts across passes, and sends the `IMW3` welcome
      only after the last part. a gateway with no `transfer-v1` gives
      `GroupProblem::Full` before the commit (task 5 owns that check; here
      it is a plain error until then).

- [ ] **Step 4: implement the joiner side**: on an `IMW3` record, fetch the
      parts with the read token (as `download_some`), check the hash,
      decrypt, and join with the tree. a missing log or a bad part ends the
      join with the problem of step 1.

- [ ] **Step 5: run the tests of step 1, then the files that use the changed
  code**

  Run: the names of step 1; `cargo test -q -p im-core --lib tree_object`;
  `cargo test -q -p im-evidence --test groups`, `--test devices`,
  `--test devices_sync`, `--test gateways`, `--test history_move`.
  Expected: PASS.

- [ ] **Step 6: measure again**: run `welcome_sizes` with
      `MEASURE_DEVICES=5 MEASURE_MAX=40`; record in `docs/load.md` the
      welcome with no tree and the tree size, and the fit for 300 members
      with 5 devices.

- [ ] **Step 7: documents**: the welcome with the tree on the server in
  `docs/protocol.md`; the pending tree upload in `docs/storage.md`; the
  encrypted tree object in `docs/threat-model.md` (the server sees a
  transfer log of a size, not the members); the module in
  `docs/code-map.md`.

- [ ] **Step 8: commit**: "Send a large group tree as an encrypted object".

### Task 5: the check before an add commit

**Files:**

- Modify: `crates/im-core/src/client/group.rs` (`start_commit`, the
  auto-admit pass, `GroupProblem`)
- Modify: `crates/im-core/src/group/contact.rs` (`Refusal`, `seal_refusal`,
  `open_refusal`)
- Modify: `crates/im-core/src/client.rs` (`Problem::GroupFull`),
  `crates/im-core/src/client/sync.rs` (the read of a refusal)
- Modify: `crates/im-core/src/client/devices.rs`,
  `crates/im-core/src/client/transfer.rs` (the callers of `start_commit`
  for a device add)
- Test: `crates/im-evidence/tests/groups.rs`,
  `crates/im-evidence/tests/devices.rs`, contact unit tests

**Interfaces:**

- Consumes: `MAX_MEMBERS` (task 2), the welcome forms (task 4).
- Produces:
  - `GroupProblem::Full`, description "The group is full: it has the most
    members it can take".
  - `Problem::GroupFull`, description "This group is full". a new variant;
    `Problem::GroupTooLarge` stays for stored states.
  - `pub enum RefusalReason { Refused, Full }`;
    `seal_refusal(secret, package, reason: RefusalReason)`;
    `open_refusal(secret, bytes, package) -> Option<RefusalReason>`. the
    reason is a field of `Refusal` with `#[serde(default)]`;
    `REFUSAL_VERSION` stays 1.
  - test hook `Client::test_add_limits(limits: Option<(usize, usize)>)`
    (members, record bytes for the commit), a thread-local.

- [ ] **Step 1: write the failing tests**

  - contact: `a_full_refusal_opens_as_full`,
    `a_refusal_with_no_reason_opens_as_refused`.
  - `groups.rs` `a_join_into_a_full_group_is_refused`: hook (2 members);
    owner and one member; a third joins by a one-time code; the joiner has
    `Problem::GroupFull`, its chat is closed, the group has 2 members, and
    the epoch did not change.
  - `groups.rs` `a_commit_over_its_limit_is_refused_before_it_goes_out`:
    hook (no member limit, a commit limit under the commit of the add); the
    same end state.
  - `groups.rs` `two_joiners_and_one_place_admit_one`: hook (3 members);
    the owner and one member, then two joiners by one code with 2 uses in
    one owner pass; one is in the group, the other has
    `Problem::GroupFull`.
  - `groups.rs` `an_approval_into_a_full_group_says_full`: an approval of a
    waiting request gives `GroupProblem::Full`; the request still waits.
  - `devices.rs` `a_device_add_into_a_full_group_leaves_it_unchanged`: hook
    (a commit limit under the commit of the device add); the link of the
    device ends; the group chat shows `Problem::GroupFull` on the device
    that made the add; the epoch did not change.

- [ ] **Step 2: run them; each fails**

  Run: `cargo test -q -p im-evidence --test groups a_join_into_a_full` (and
  each name). Expected: FAIL.

- [ ] **Step 3: the check in `start_commit`**: before
      `chat_crypto::commit`, more roles than the limit give
      `GroupProblem::Full`; after it, a commit over `MAX_ENVELOPE` (or the
      hook), a treeless welcome over its record, or a `tree` on a gateway
      with no `transfer-v1`: `chat_crypto::clear_pending(conn, &gid)` and
      `GroupProblem::Full`; no `pending_commit` is set.

- [ ] **Step 4: the auto-admit pass**: on `GroupProblem::Full`, try again
      with one request less until the commit fits or none is left; each
      dropped request gets a refusal with `RefusalReason::Full` (the
      outbox, as `reject` does) and leaves `chat.requests`; the owner chat
      gets `Problem::GroupFull`.

- [ ] **Step 5: the joiner**: in `sync.rs`, `Full` sets
  `Problem::GroupFull`, `Refused` sets `Problem::RequestRefused`.

- [ ] **Step 6: the device add**: a `GroupProblem::Full` from the device
      add paths does not stop the other chats of the link: the chat gets
      `Problem::GroupFull` and the add is dropped, as `drop_refused_add`
      does.

- [ ] **Step 7: run the tests of step 1, then the files that use the changed
  code**

  Run: the names of step 1; `cargo test -q -p im-evidence --test groups`,
  `--test devices`, `--test gateways`;
  `cargo test -q -p im-core --lib contact`. Expected: PASS.

- [ ] **Step 8: commit**: "Refuse an add that a group cannot take before
  its commit".

### Task 6: shorter reconnect pauses

**Files:**

- Modify: `crates/im-app/src/watcher.rs` (`MAX_BACKOFF`, `Backoff`,
  `Watchers::lost`)
- Modify: `crates/im-app/src/worker.rs` (the `down` pause)
- Modify: `docs/architecture.md` (the pauses), README.md if it names them
- Test: `crates/im-app/src/watcher.rs`, `crates/im-app/src/worker.rs`
  (unit)

**Interfaces:**

- Produces: `const MAX_BACKOFF: Duration = Duration::from_secs(5);` and
  `fn jitter(pause: Duration) -> Duration` (adds a random part in
  `0..=pause / 5`), used by `Backoff::fail` and `Watchers::lost`.

- [ ] **Step 1: write the failing tests**

  - `watcher.rs`: rename `a_backoff_doubles_up_to_a_minute_and_resets` to
    `a_backoff_doubles_up_to_five_seconds_and_resets`; the pauses without
    jitter are 1, 2, 4, 5, 5; each pause with jitter is in
    `pause..=pause * 6 / 5`.
  - `worker.rs` `a_server_back_after_eight_seconds_delivers_within_seven`:
    as `a_dropped_watch_reconnects_and_gets_the_record`, but the server is
    halted 8 s, and after `served.start()` the record must show within 7 s.

- [ ] **Step 2: run them; both fail**

  Run: `cargo test -q -p im-app --lib a_backoff_doubles` and
  `cargo test -q -p im-app --lib a_server_back_after`. Expected: FAIL
  (pauses up to 60 s; the record after about 8 s more). if the worker test
  passes before the change, find which pause made the 40 s of
  `docs/load.md` and write it in the report.

- [ ] **Step 3: set the pauses**

  `MAX_BACKOFF` to 5 s, `jitter` in `Backoff::fail` and `Watchers::lost`;
  the `down` pause of the worker uses the same `Backoff`.

- [ ] **Step 4: run the tests of `watcher.rs` and `worker.rs`**

  Run: `cargo test -q -p im-app --lib watcher` and
  `cargo test -q -p im-app --lib worker`. Expected: PASS.

- [ ] **Step 5: commit**: "Reconnect within seconds after a server
  restart".

### Task 7: `tnomd --setup` with no terminal

**Files:**

- Modify: `crates/im-server/src/main.rs` (`serve`, `show_secret`)
- Modify: README.md and the server document under `docs/` that describes
  `--setup`
- Test: `crates/im-server/tests/server_process.rs`

**Interfaces:**

- Produces: the text on standard error, exactly:
  `Profile created at PATH. The enrollment secret is not shown: no terminal. Show it with tnomd --show-enrollment on a terminal.`

- [ ] **Step 1: write the failing tests**

  - `setup_with_no_terminal_makes_the_profile_and_serves`: run
    `tnomd --setup -l 127.0.0.1:0 --password-file F` with standard input
    null and no controlling terminal (`setsid` in `pre_exec`); read
    standard output until `Listening:`; standard error holds the text of
    the interfaces; neither output holds the enrollment secret (read it
    after with `--show-enrollment` in a PTY, as the `setup` helper does,
    and check that it is not in the captured output).
  - `setup_with_no_terminal_on_an_existing_profile_changes_nothing`: run it
    twice; the second run makes no new secret (the secret of
    `--show-enrollment` is the same) and does not print the text.

- [ ] **Step 2: run them; the first fails with "Server failed"**

  Run:
  `cargo test -q -p im-server --test server_process setup_with_no_terminal`.

- [ ] **Step 3: show the secret only when a terminal opens**

  in `serve`: if `/dev/tty` does not open, write the text on standard error
  and go on; another error of `show_secret` still fails.

- [ ] **Step 4: run the tests of `server_process.rs`**

  Run: `cargo test -q -p im-server --test server_process`. Expected: PASS.

- [ ] **Step 5: commit**: "Let tnomd --setup run with no terminal".

### Task 8: documents and the final run

**Files:**

- Modify: `docs/features.md` (group limit, refusal reason, reconnect,
  setup, with the test names), `docs/backlog.md` ("load test findings":
  remove the group size item, the restart item, the setup item), the stage
  row in `docs/superpowers/README.md`, `docs/release.md` (step 4 of
  "blockers": done)
- Modify: `docs/load.md` ("what this means for release 0.1": the fixes)

- [ ] **Step 1: write the documents**; format each with `rumdl`.

- [ ] **Step 2: check the code**

  Run: `cargo fmt --all --check` and
  `cargo clippy --locked --workspace --all-targets -- -D warnings`.
  Expected: no output, exit 0.

- [ ] **Step 3: the full workspace**

  Run: `caffeinate -i cargo test -q --workspace 2>&1 | tail -n 30`.
  Expected: each test passes. the samples test
  (`cargo test -q -p im-evidence --test samples`) is part of it.

- [ ] **Step 4: commit**: "Document the fixes from the load tests".
