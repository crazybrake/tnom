# fixes from the load tests: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** no limit and no failure that the load tests found passes with no
message for a person or the operator; a restart of `tnomd` leaves no client
without news for more than a few seconds.

**Architecture:** four independent parts: a group limit of 300 members with
larger frame limits and a size check before each add commit (`im-wire`,
`im-core`); shorter reconnect pauses (`im-app`); a setup of `tnomd` with no
terminal (`im-server`); then documents and the final run.

**Tech Stack:** Rust workspace, openmls, SQLite vaults, tokio server.

**Spec:** [design](../specs/2026-12-10-load-fixes-design.md)

**Branch:** `feat/load-fixes`

## Global Constraints

- a group has at most 300 members (`MAX_MEMBERS`), with up to `MAX_DEVICES`
  devices for each member.
- the frame limits change with no version step: release 0.1 is not out. the
  samples of `samples/0.1.0-pre` must still open.
- the top reconnect pause is 5 s, with a random part of up to 20 % of the
  pause.
- the enrollment secret never goes to standard output, standard error, or a
  log.
- documents: English (Simplified Technical English); each changed markdown
  file is formatted with `rumdl` (line length 75), as in AGENTS.md.
- tests: one test by its name while coding; the tests of each task before
  its commit; the full workspace once, in task 6.

## Review Focus

1. a join by a code into a full group: the joiner sees "the group is full",
   not a wait; the tree of the group does not change (task 3,
   `a_join_into_a_full_group_is_refused`).
2. two joiners in one auto-admit pass, and only one fits: the add takes
   none of them past the limit, and each one that does not fit gets a
   refusal (task 3, `two_joiners_and_one_place_admit_one`).
3. the own device of a member links while the group is full by size: the
   link of the other chats goes on, and this chat shows a problem (task 3,
   `a_device_add_over_the_welcome_limit_leaves_the_group_unchanged`).
4. a restart of the server while a text waits: the text arrives once, in
   under 10 s after the server listens (task 4,
   `a_server_back_after_eight_seconds_delivers_within_seven`).
5. `tnomd --setup` with no terminal on an existing profile: it changes
   nothing and says so (task 5,
   `setup_with_no_terminal_on_an_existing_profile_changes_nothing`).

---

### Task 1: measure the welcome with more devices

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
- Test: `crates/im-wire/src/lib.rs` (unit), `crates/im-core/src/group/`
  rules unit tests

**Interfaces:**

- Consumes: the welcome `W` of 300 members with 5 devices (task 1).
- Produces: `pub const MAX_MEMBERS: usize = 300;` in
  `crates/im-core/src/group/rules.rs`, used by `extension.rs` (one
  constant, not two). the new values of the three wire limits.

- [ ] **Step 1: pick the values**

  keep the existing rules between the limits (an `Answer` frame of
  `MAX_ANSWER` in base64 fits its unit test; a record of `MAX_ENVELOPE`
  fits a frame). `MAX_ANSWER` must be at least `1.1 * W` plus the welcome
  head (`WELCOME_MAGIC`, 8 bytes of seq, 32 of chain). round `MAX_ENVELOPE`
  and `MAX_FRAME` up to a power of two. if this gives `MAX_FRAME` above 512
  KiB, stop and ask the owner: the worst memory of the server is
  `--max-connections` times `MAX_FRAME`.

- [ ] **Step 2: write the failing tests**

  in the rules tests: `a_group_of_301_members_is_refused` (a change to 301
  roles gives `RuleError::Size`) and `a_group_of_300_members_is_allowed`.
  in `im-wire`: update the existing limit tests to the new values and add
  `an_answer_of_300_members_with_5_devices_fits` (an `Answer` of `1.1 * W`
  bytes encodes under `MAX_FRAME`).

- [ ] **Step 3: run them; the 301 test and the new wire test fail**

  Run: `cargo test -q -p im-core --lib a_group_of_301` and
  `cargo test -q -p im-wire --lib`. Expected: FAIL.

- [ ] **Step 4: set the constants**

- [ ] **Step 5: run the tests of the step 2 and the server limit tests**

  Run: `cargo test -q -p im-wire --lib`,
  `cargo test -q -p im-core --lib rules`,
  `cargo test -q -p im-server --test net`. Expected: PASS.

- [ ] **Step 6: documents**

  README.md: "groups have up to 300 members" (no "1000"), with any number
  of devices of each member. the limits table in `docs/architecture.md` and
  the record limit in `docs/protocol.md` (now "131072 bytes") take the new
  values.

- [ ] **Step 7: commit**: "Limit groups to 300 members and raise the frame
  limits".

### Task 3: the check before an add commit

**Files:**

- Modify: `crates/im-core/src/client/group.rs` (`start_commit`, the
  auto-admit pass near
  `start_commit(conn, chat, plan, replies, close, false)`, `GroupProblem`)
- Modify: `crates/im-core/src/group/contact.rs` (`Refusal`, `seal_refusal`,
  `open_refusal`)
- Modify: `crates/im-core/src/client.rs` (`Problem::GroupFull`)
- Modify: `crates/im-core/src/client/sync.rs` (the read of a refusal)
- Modify: `crates/im-core/src/client/devices.rs`,
  `crates/im-core/src/client/transfer.rs` (the callers of `start_commit`
  for a device add)
- Modify: `crates/im-tui/src/view/`, `crates/im-gui/src/` only if a new
  problem needs a text there (the texts come from `description`)
- Test: `crates/im-evidence/tests/groups.rs`,
  `crates/im-evidence/tests/devices.rs`, `crates/im-core/src/group/`
  contact unit tests

**Interfaces:**

- Consumes: `MAX_MEMBERS` (task 2), `im_wire::{MAX_ANSWER, MAX_ENVELOPE}`.
- Produces:
  - `GroupProblem::Full`, description "The group is full: it has the most
    members it can take".
  - `Problem::GroupFull`, description "This group is full". a new variant;
    `Problem::GroupTooLarge` stays for stored states.
  - `pub fn seal_refusal(secret: &[u8; 32], package: &[u8], reason: RefusalReason) -> Result<Vec<u8>>`
    and
    `pub fn open_refusal(secret: &[u8; 32], bytes: &[u8], package: &[u8]) -> Option<RefusalReason>`,
    with `pub enum RefusalReason { Refused, Full }`. the reason is a field
    of `Refusal` with `#[serde(default)]`: `REFUSAL_VERSION` stays 1, and a
    refusal with no reason reads as `Refused`.
  - test hook
    `#[cfg(feature = "test-hooks")] pub fn Client::test_add_limits(limits: Option<(usize, usize)>)`
    (members, welcome bytes), a thread-local as `commit_only_first_leave`,
    so that a test fills a group with 3 members.

- [ ] **Step 1: write the failing tests**

  - contact unit tests: `a_full_refusal_opens_as_full`,
    `a_refusal_with_no_reason_opens_as_refused` (JSON with no `reason`).
  - `groups.rs` `a_join_into_a_full_group_is_refused`: hook (2 members, no
    byte limit); owner and one member; a third joins by a one-time code;
    after the syncs the joiner has `Problem::GroupFull`, its chat is
    closed, the owner's group has 2 members, and the epoch of the group did
    not change.
  - `groups.rs` `a_welcome_over_its_limit_is_refused_before_the_commit`:
    hook (no member limit, a welcome limit under the welcome of a third
    member); the same end state as above.
  - `groups.rs` `two_joiners_and_one_place_admit_one`: hook (3 members);
    the owner and one member, then two joiners by one code with 2 uses in
    one owner pass; one is in the group, the other has
    `Problem::GroupFull`.
  - `groups.rs` `an_approval_into_a_full_group_says_full`: an approval by
    the owner of a waiting request gives `GroupProblem::Full`, and the
    request still waits.
  - `devices.rs`
    `a_device_add_over_the_welcome_limit_leaves_the_group_unchanged`: hook
    (a welcome limit under the welcome of the new device); the link of the
    device ends; the group chat of the member shows `Problem::GroupFull` on
    the new device or the old one (the one that made the add), and the
    group epoch did not change.

- [ ] **Step 2: run them; each fails**

  Run: `cargo test -q -p im-evidence --test groups a_join_into_a_full` (and
  each name). Expected: FAIL (the joiner waits, or the epoch moved).

- [ ] **Step 3: the check in `start_commit`**

  before `chat_crypto::commit`: if the plan's state has more roles than the
  member limit, return `GroupProblem::Full`. after it: the welcome record
  is `WELCOME_MAGIC`, 8 bytes, 32 bytes, and the welcome; if it is over
  `MAX_ANSWER` for an `Answer` reply, or over `MAX_ENVELOPE` for a log
  record (a device add through the self group too), call
  `chat_crypto::clear_pending(conn, &gid)` and return `GroupProblem::Full`.
  no `pending_commit` is set then.

- [ ] **Step 4: the auto-admit pass**

  on `GroupProblem::Full`: try again with fewer requests (drop the last
  chosen request until the commit fits or none is left); each dropped
  request gets a refusal with `RefusalReason::Full` in its answer slot (the
  outbox, as `reject` does) and leaves `chat.requests`; the owner chat gets
  `Problem::GroupFull`.

- [ ] **Step 5: the joiner**

  in `sync.rs`, `open_refusal` gives the reason: `Full` sets
  `Problem::GroupFull`, `Refused` sets `Problem::RequestRefused`.

- [ ] **Step 6: the device add**

  a `GroupProblem::Full` from the device add paths (`devices.rs`,
  `transfer.rs`) does not stop the other chats of the link: the chat gets
  `Problem::GroupFull` and the add is dropped, as `drop_refused_add` does.

- [ ] **Step 7: run the tests of step 1, then the files that use the changed
  code**

  Run: the names of step 1, then
  `cargo test -q -p im-evidence --test groups`, `--test devices`,
  `--test gateways`, and `cargo test -q -p im-core --lib contact`.
  Expected: PASS.

- [ ] **Step 8: commit**: "Refuse an add that a group cannot take before
  its commit".

### Task 4: shorter reconnect pauses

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

### Task 5: `tnomd --setup` with no terminal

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

### Task 6: documents and the final run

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
