# removal fixes and server statistics, implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** no stuck state of a removal stays silent, and `stats.json`
answers the questions of an operator.

**Architecture:** part 1 changes the self log and group rotation paths of
`im-core` and adds two profile notices through `Snapshot` and `im-app`.
part 2 adds two daily counters (server schema step 2) and totals by
`count(*)` queries in `Service::stats`, and writes dates and labels.

**Tech Stack:** Rust, `im-core`, `im-app`, `im-server` (SQLCipher), tests
in `im-evidence`.

**Spec:** [design](../specs/2026-12-05-removal-fixes-and-stats-design.md)

## Global Constraints

- branch `feat/removal-fixes-stats`, from `master`.
- no wire change, no change of `im-wire`.
- client state: new fields `#[serde(default)]`, no vault schema step.
- server: schema step 2 (`SERVER_SCHEMA` = 2), tested on the stored
  samples.
- exact texts:
  - self log problem: "This device cannot write to the log of your devices.
    Another device may have taken it. Remove the devices that you do not
    trust."
  - lost removal race: "The removal of NAME did not go through. Try again."
  - `tnomd --stats` labels: "records (messages, receipts, group events)",
    "chat logs (chats, own device logs, saved messages)".
- the self log problem shows after 3 passes in a row with an `Unauthorized`
  self log append and no newer tokens; one good append clears it.
- the statistics have no number about a person.
- tests: one by name while you write; before a commit the tests of the task
  and the unit tests of each changed module (AGENTS.md, "tests").
- markdown: Simplified Technical English, `rumdl` with line length 75.

## Review Focus

1. a group change that gets `Unavailable` on both rotate requests must not
   be lost (task 1 test `a_busy_server_keeps_a_group_rotation`).
2. an own `Tokens` record must never leave the outbox before it is in the
   log, also after a final refusal (task 2 test
   `a_refused_tokens_record_goes_again`).
3. the self log notice must not show for one passing `Unauthorized` (a
   rotation by another device that the next read fixes) (task 3 test
   `one_refusal_shows_no_self_log_problem`).
4. an old `stats.json` (with `day`) must still print (task 5 test
   `an_old_stats_file_reads`).
5. the server database of a release sample opens after step 2 (task 4 test
   in `samples.rs`).

## files

- `crates/im-core/src/client/group.rs` (`rotate`), `client/devices.rs`
  (`rotate_self`, `unauthorized`), `client/transfer.rs` (`flush_self`,
  `sent_self_event`, `lost`, `advance`), `client/state.rs` (`OwnDevices`),
  `client.rs` (`Snapshot`, test hooks).
- `crates/im-app/src/state.rs` (the two notices).
- `crates/im-server/src/schema.rs` (step 2), `access.rs` (`Counter`),
  `lib.rs` (`stats`, the counts of new logs and appends), `stats.rs` (form
  and print).
- tests: `crates/im-evidence/tests/devices.rs`,
  `crates/im-evidence/tests/groups.rs`, `crates/im-app/tests/state.rs`,
  unit tests in `im-server` (`stats.rs`, `schema.rs`),
  `crates/im-evidence/tests/samples.rs`.

---

### Task 1: a group rotation drops only on `Unauthorized`

**Files:** `crates/im-core/src/client/group.rs` (`rotate`),
`crates/im-core/src/client/devices.rs` (`unauthorized`, make it
`pub(super)`), `crates/im-core/src/client.rs` (test hook), test in
`crates/im-evidence/tests/groups.rs`.

**Interfaces:**

- Produces: test hook
  `Client::refuse_next_rotate(&mut self, code: im_wire::Code, count: u8)`:
  the next `count` `RotateTokens` requests of this client get
  `ServiceError(code)` without a call to the service. task 2 adds
  `refuse_next_self_append` beside it.

- [ ] **Step 1: test** `a_busy_server_keeps_a_group_rotation`: an owner
      removes a member (a rotation);
      `refuse_next_rotate(Code::Unavailable, 2)`; sync once: the change is
      still pending (`Problem::Changed` is not set) ; sync again: the
      rotation is done, the removed member's old write token is refused on
      `Append`.
- [ ] **Step 2: run, expect FAIL** (the change is dropped).
- [ ] **Step 3: implement**: `refused` only when both errors are
  `unauthorized`; any other error returns for a retry.
- [ ] **Step 4: run** the test, `cargo test -q -p im-core --lib group`, the
      groups tests with `rotat` or `remov` in the name.
- [ ] **Step 5: commit**
      `fix: a group rotation drops only on unauthorized`.

### Task 2: an own tokens record is never dropped

**Files:** `crates/im-core/src/client/transfer.rs` (`flush_self`,
`sent_self_event`), `crates/im-core/src/client.rs` (test hook), test in
`crates/im-evidence/tests/devices.rs`.

**Interfaces:**

- Produces: test hook
  `Client::refuse_next_self_append(&mut self, code: im_wire::Code)`: the
  next self log append of this client gets `ServiceError(code)` with no
  call to the service.

- [ ] **Step 1: test** `a_refused_tokens_record_goes_again`: three own
      devices; the phone removes the laptop; before the phone's flush,
      `refuse_next_self_append(Code::Invalid)`; settle; the first device
      and the phone end with equal `self_tokens()`, different from the old
      ones.
- [ ] **Step 2: run, expect FAIL** (the first device keeps the old tokens).
- [ ] **Step 3: implement**: a final refusal of an own `SelfApp::Tokens`
  keeps the event at the head of the outbox and stops this flush (it is
  sealed again at the next pass); other events keep today's rule.
- [ ] **Step 4: run** the test, `cargo test -q -p im-core --lib transfer`,
      the devices tests with `token` or `remov` in the name.
- [ ] **Step 5: commit** `fix: an own tokens record is never dropped`.

### Task 3: the two profile notices

**Files:** `crates/im-core/src/client/state.rs` (`OwnDevices`:
`self_refusals: u8`, `removal_lost: Option<String>`), `client/transfer.rs`
(`flush_self`), `client/devices.rs` (`rotate_self`), `client.rs`
(`Snapshot`), `crates/im-app/src/state.rs`; tests in
`crates/im-evidence/tests/devices.rs` and `crates/im-app/tests/state.rs`.

**Interfaces:**

- Consumes: `refuse_next_self_append` (task 2).
- Produces: `Snapshot::self_log_closed: bool` and
  `Snapshot::removal_lost: Option<String>` (the name of the device);
  `Client::clear_removal_lost(&mut self) -> Result<()>` that the app calls
  after it showed the notice.

- [ ] **Step 1: tests**
  - devices: `three_refusals_show_the_self_log_problem`: a device gets
    `Unauthorized` on 3 self appends in 3 passes (hook three times, one per
    pass) with no newer tokens: `self_log_closed` is true; then one good
    append: false.
  - devices: `one_refusal_shows_no_self_log_problem`: one `Unauthorized`,
    then good appends: `self_log_closed` stays false.
  - devices: `a_lost_removal_race_shows_its_name`: as
    `two_removals_at_the_same_time_end_with_one`; the device whose removal
    was dropped has `removal_lost == Some(name)` of the device it tried to
    remove; after `clear_removal_lost`, `None`.
  - im-app: `the_self_log_notice_shows` and
    `the_lost_removal_notice_shows`: a snapshot with the field set shows
    the exact text of the global constraints (NAME filled); the removal
    notice shows once.
- [ ] **Step 2: run, expect FAIL**.
- [ ] **Step 3: implement**: `flush_self` counts a pass that ends on an
  `Unauthorized` self append with no kept newer tokens
  (`self_refusals`, at most 3), and resets it on a good append;
  `self_log_closed` is `self_refusals >= 3`. `rotate_self` sets
  `removal_lost` to the name of the device when both manage tokens are
  refused. `im-app` shows each notice as it shows the removed notice.
- [ ] **Step 4: run** the tests,
      `cargo test -q -p im-app --test state notice`,
      `cargo test -q -p im-core --lib transfer`,
      `cargo build -q -p im-tui -p im-gui`.
- [ ] **Step 5: commit**
      `feat: a notice when the self log stays closed or a removal is lost`.

### Task 4: lost chats and stale transfers

**Files:** `crates/im-core/src/client/transfer.rs` (`lost`, the failed
return in `welcomed`, `advance`), tests in
`crates/im-evidence/tests/devices.rs` and unit tests in `transfer.rs`.

- [ ] **Step 1: tests**
  - unit: `a_chat_lost_for_good_drops_its_erases`: a state with a lost chat
    on the primary and one `Purpose::Erase` of it in the outbox: after
    `lost`, the outbox has no item of that chat. the same chat on a device
    that is not the primary keeps the erase.
  - unit: `a_failed_return_drops_the_erases`: a return whose join fails
    drops the erases of that chat.
  - devices: `the_primary_drops_transfers_of_a_removed_device`: the primary
    holds a transfer to the laptop (`hold_returns` or a held link), the
    phone removes the laptop; settle; the primary has no transfer to the
    laptop (transfer views in the snapshot).
- [ ] **Step 2: run, expect FAIL**.
- [ ] **Step 3: implement**: a chat lost for good (lost on the primary, or
      a failed join at a return) drops each outbox item of the chat, erases
      too; `advance` drops each `Transfer` whose device is not in
      `own.devices`.
- [ ] **Step 4: run** the tests, `cargo test -q -p im-core --lib transfer`,
      the devices tests with `lost` in the name.
- [ ] **Step 5: commit**
      `fix: a chat lost for good and a removed device leave no work behind`.

### Task 5: server statistics

**Files:** `crates/im-server/src/schema.rs` (step 2),
`crates/im-server/src/access.rs` (`Counter::NewLogs`, `Counter::Appends`),
`crates/im-server/src/lib.rs` (count a new log and each appended record;
`stats` totals), `crates/im-server/src/stats.rs`; tests in `stats.rs`,
`schema.rs`, `crates/im-server/tests/` (the file that tests `stats`, find
it with `rg -n 'fn .*stats' crates/im-server`),
`crates/im-evidence/tests/samples.rs`.

**Interfaces:**

- Produces: `DayRow { date: String, .., new_logs: u64, appends: u64 }`
  (`date` as `YYYY-MM-DD`; `#[serde(alias)]` or a custom read keeps an old
  file with `day` readable);
  `Stats { .., chat_logs, transfer_logs, stored_records, active_logs_7d, active_logs_30d }`
  (new fields `#[serde(default)]`).

- [ ] **Step 1: tests**
  - `stats.rs` unit: `an_old_stats_file_reads` (a JSON with `"day": 20789`
    reads as date `2026-12-02`); `the_print_has_labels` (the labels of the
    global constraints and a date).
  - `schema.rs` unit: a database at version 1 migrates to 2 and has the
    columns `new_logs` and `appends` in `daily`.
  - server test: `stats_count_logs_records_and_activity`: make 2 chat logs
    and 1 transfer log, append 3 records, then `stats()`: `chat_logs` 2,
    `transfer_logs` 1, `stored_records` 3, today's `new_logs` 3, `appends`
    3, `active_logs_7d` 3 (or the number the `touched` rule gives; state it
    in the test).
  - samples: the server database of each sample opens at version 2 and gets
    the columns (extend `each_sample_opens_and_syncs` or add a test).
- [ ] **Step 2: run, expect FAIL**.
- [ ] **Step 3: implement** step 2
      (`ALTER TABLE daily ADD COLUMN ... DEFAULT 0`, also for a new
      database), the counters in the same transaction as the log create and
      the append, the totals by `count(*)` queries (`kind` for chat or
      transfer, `touched` for activity), the date form and the labels in
      the print.
- [ ] **Step 4: run** `cargo test -q -p im-server --lib`, the server test
  file, `cargo test -q -p im-evidence --test samples`.
- [ ] **Step 5: commit**
      `feat: server statistics with dates, traffic, and log totals`.

### Task 6: documents

- [ ] README.md: the statistics section (fields, the new example of
      `tnomd --stats`), the removal paragraph of "current status" (the two
      notices); docs/storage.md: server schema step 2; docs/features.md:
      the new tests; docs/architecture.md if the self sync changed;
      docs/backlog.md: remove the done items of "device removal residuals,
      stage 2 follow-ups" (group `rotate`, own tokens refused for good, the
      two silent states, erases of a lost chat, stale transfers) and the
      wrong item about the test hooks; docs/superpowers/README.md: the row
      of this stage.
- [ ] format each file with `rumdl`; commit
      `docs: removal fixes and server statistics`.

### Stage end

- [ ] `caffeinate -i cargo test -q --workspace 2>&1 | tail -n 30`,
      `cargo fmt --all --check`, clippy (the known `composer.rs` failure
      aside).
- [ ] final review of the branch.
