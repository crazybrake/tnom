# load tests, implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** a tool `tnom-load` that runs about 100 real clients with crashes
against `tnomd` and checks that nothing is lost, and a protocol driver that
finds the ceiling of `tnomd` with 1000 and 10 000 connections; then the
runs and their report.

**Architecture:** a new workspace crate `tools/load` (binary `tnom-load`,
`publish = false`). `run1` starts `tnomd` and a raw TCP relay, makes
profiles and chats in process (`setup`), starts one `client` process per
person (the `im-app` worker with no screen), kills and cuts on a timetable,
then checks each profile. `run2` starts `tnomd` and drives the wire
protocol directly with no MLS.

**Tech Stack:** Rust, `im-core`, `im-app` (worker channels), `im-wire`,
`im-net` (TLS connector), `im-token`, `im-server` (`tnomd` binary), `rand`
with a fixed seed, `serde_json` lines.

**Spec:** [design](../specs/2026-12-05-load-tests-design.md), with its
section "decisions after the builder check".

## Global Constraints

- the tool uses the client code as `tnom` does: no shortcut and no new test
  API in `im-core` or `im-app` for the tool.
- `tnomd` runs with its normal code; only flags change: access settings
  raised, `--max-connections 11000`, `--public-endpoint` set to the relay.
- the rate limit of a log (300 a minute) stays.
- each text of run 1 is `p{person}-c{chat}-n{n}`.
- a text counts as sent when it is in the history of its sender at the end;
  each such text must be in the history of each other member exactly once
  and in counter order for each sender and chat.
- the runs need release builds; each long run starts with `caffeinate -i`
  and checks the disk first.
- `cargo test` of the workspace must stay as fast as today: each test of
  the tool that starts processes or runs longer than a few seconds is
  `#[ignore]`.
- markdown: Simplified Technical English, `rumdl` with line length 75.

## Review Focus

1. a client killed during a vault write opens again (no damaged vault); if
   it cannot, that is a finding, not a tool error (task 5 short run).
2. the relay cut must close the live connections, not only refuse new ones,
   else the cut tests nothing (task 1 test
   `a_cut_closes_live_connections`).
3. the check must not pass when a profile cannot be opened or read: an
   unreadable profile is a fail (task 4 test
   `an_unreadable_profile_fails`).
4. the driver must count each refusal by its code, never drop it (task 6
   test `refusals_are_counted_by_code`).
5. a timer or a wait in the tool must use a deadline, not a fixed sleep for
   a state (coding style, "waits and locks").

## files

- Create: `tools/load/Cargo.toml`, `tools/load/src/main.rs` (subcommands),
  `tools/load/src/server.rs` (start and stop `tnomd`, vouchers),
  `tools/load/src/relay.rs`, `tools/load/src/setup.rs`,
  `tools/load/src/client.rs`, `tools/load/src/check.rs`,
  `tools/load/src/run1.rs`, `tools/load/src/sample.rs` (CPU, memory, file
  sizes), `tools/load/src/run2.rs`, `tools/load/src/report.rs`,
  `tools/load/README.md`.
- Modify: `Cargo.toml` (workspace member), `docs/code-map.md`,
  `docs/features.md`, `docs/backlog.md`, `docs/superpowers/README.md`.
- Create at the end: `docs/load.md` (the report).
- Measurements: an ignored test file `crates/im-evidence/tests/measure.rs`.

---

### Task 1: the crate, `tnomd` control, and the relay

**Files:** `Cargo.toml`, `tools/load/Cargo.toml`, `src/main.rs`,
`src/server.rs`, `src/relay.rs`.

**Interfaces:**

- Produces:
  `server::Tnomd::start(dir: &Path, listen: SocketAddr, public: SocketAddr, flags: &[String]) -> Result<Tnomd>`
  (a child process of the release `tnomd`, found next to the tool binary or
  by `TNOMD_BIN`; waits for its listen line with a deadline);
  `Tnomd::kill(&mut self)` (SIGKILL), `Tnomd::stop(&mut self)` (SIGTERM,
  wait), `Tnomd::restart(&mut self)`,
  `Tnomd::vouchers(&self, n: u32) -> Result<Vec<String>>`,
  `Tnomd::pin(&self) -> Result<String>`, `Tnomd::pid(&self) -> u32`.
- Produces:
  `relay::Relay::start(listen: SocketAddr, to: SocketAddr) -> Result<Relay>`,
  `Relay::cut(&self, clients: &[usize], for_: Duration)` where a client is
  known by the local port range or by a tag that the client sends first —
  the builder picks one way and documents it; `Relay::stop(self)`.

- [ ] **Step 1: tests** in `relay.rs`: `bytes_pass_both_ways` (an echo
      server behind the relay), `a_cut_closes_live_connections` (a live
      connection is closed at the cut and a new one is refused until the
      end of the cut, then accepted). In `server.rs`, an ignored test
      `tnomd_starts_and_gives_vouchers`.
- [ ] **Step 2: run, expect FAIL.**
- [ ] **Step 3: implement.** the relay copies bytes with no parse (TLS
  passes through). the password of the test server comes from a file
  that `start` writes (find how `server_process.rs` passes it).
- [ ] **Step 4: run** `cargo test -q -p tnom-load` and the ignored test
  with `-- --ignored tnomd_starts`.
- [ ] **Step 5: commit**
      `feat: the load tool, tnomd control, and the relay`.

### Task 2: `setup`, the people and the chats of run 1

**Files:** `src/setup.rs`, `src/main.rs`.

**Interfaces:**

- Consumes: `Tnomd`, `Relay` (task 1).
- Produces: `setup::Plan::new(people: usize, seed: u64) -> Plan` (who is in
  which chat: direct chats, 4 groups of 10, 2 groups of 50 for 100 people,
  scaled down for fewer);
  `setup::make(plan: &Plan, dir: &Path, vouchers: &[String]) -> Result<Manifest>`;
  `Manifest` (JSON in `dir`: for each person the profile path, the
  password, and the chat ids with their members) with
  `Manifest::load(dir) -> Result<Manifest>`.

- [ ] **Step 1: tests**: unit `the_plan_is_the_same_for_a_seed` and
      `each_group_has_its_size`; ignored `setup_makes_five_people` (5
      people with a real `tnomd` and relay: each profile opens, each chat
      has its members).
- [ ] **Step 2: run, expect FAIL.**
- [ ] **Step 3: implement** with `Client::initialize`, `redeem`, direct
      chats and `create_group`/`create_invite`/`join` as the tests of
      `im-evidence` do (see `group_of` in
      `crates/im-evidence/tests/groups.rs` and the direct chat helpers in
      `tests/common/mod.rs`), with syncs between the steps; close each
      profile at the end.
- [ ] **Step 4: run** the unit tests and the ignored test.
- [ ] **Step 5: commit**
      `feat: setup of the people and chats of a load run`.

### Task 3: `client`, one person with no screen

**Files:** `src/client.rs`, `src/main.rs`.

**Interfaces:**

- Consumes: `Manifest` (task 2); the worker of `im-app`
  (`im_app::worker::spawn`, `Command::Unlock`, `Command::Send(ChatId, ..)`,
  its events).
- Produces: `tnom-load client --dir D --person N --seed S --until T`: opens
  the profile, sends texts on the schedule (one each 10 to 30 s; in a burst
  window, each 2 s for the people the seed picks), and writes JSON lines to
  `D/p{N}.jsonl`: `{"sent": text, "chat": id, "at": ms}` when the worker
  accepts a send, `{"got": text, "chat": id, "from": member, "at": ms}` for
  each new incoming text it sees in a snapshot. SIGTERM stops sends and
  quits the worker within its bounded quit. schedule times come from the
  seed and the start time, so a restarted client goes on with the same
  counter (it reads its last `n` from its own history at start).

- [ ] **Step 1: tests**: unit `the_schedule_is_the_same_for_a_seed`,
      `a_burst_sends_each_two_seconds`,
      `a_restart_goes_on_with_the_counter` (from a made-up history);
      ignored `two_clients_exchange_texts` (setup of 2 people, 2 client
      processes for 30 s, each sees the texts of the other).
- [ ] **Step 2: run, expect FAIL.**
- [ ] **Step 3: implement.**
- [ ] **Step 4: run** the unit tests and the ignored test.
- [ ] **Step 5: commit** `feat: a load client with no screen`.

### Task 4: the check

**Files:** `src/check.rs`.

**Interfaces:**

- Consumes: `Manifest`.
- Produces: `check::Histories` (for each person and chat: own sent texts
  and received texts with their author),
  `check::read(manifest) -> Result<Histories>` (opens each profile with the
  client API, reads each chat history, closes),
  `check::verify(manifest, &Histories) -> Verdict` where
  `Verdict { lost: Vec<..>, doubled: Vec<..>, out_of_order: Vec<..>, unreadable: Vec<usize>, queued: Vec<..> }`
  and `Verdict::passed()`. `check::integrity(dir) -> Result<Vec<String>>`
  runs `PRAGMA integrity_check` on each vault and on the server database
  (through the vault open, as the samples test does) and lists each one
  that is not `ok`.
  `check::no_text_in_logs(dir, &Histories) -> Vec<PathBuf>`.

- [ ] **Step 1: tests** (unit, made-up histories): `a_lost_text_fails`,
  `a_doubled_text_fails`, `a_text_out_of_order_fails`,
  `a_clean_run_passes`, `an_unreadable_profile_fails`,
  `a_queued_text_at_the_end_fails`.
- [ ] **Step 2: run, expect FAIL.**
- [ ] **Step 3: implement.** the hash chains of the groups: compare what
      the client API exposes (if a chain head is visible in a snapshot or a
      test-free API, compare it; if not, write in the report that this
      check is not possible with the public API, do not add an API).
- [ ] **Step 4: run** `cargo test -q -p tnom-load check`.
- [ ] **Step 5: commit** `feat: the check of a load run`.

### Task 5: `run1`, the timetable of crashes and the numbers

**Files:** `src/run1.rs`, `src/sample.rs`, `src/report.rs`, `src/main.rs`.

**Interfaces:**

- Consumes: tasks 1-4.
- Produces: `tnom-load run1 --people N --minutes M --seed S --dir D`
  (defaults 100, 20, 1). the timetable: two `tnomd` kills (restart after 10
  s), 10 client kills at random times (restart after 5 to 30 s), one cut of
  20 clients for 60 s; then 2 minutes with no new texts, SIGTERM to each
  client, stop `tnomd`, the check. `sample::Sampler` reads CPU and resident
  memory of `tnomd` and of three clients each second
  (`ps -o rss=,%cpu= -p PID`), and the size of the server database and WAL.
  `report::run1(..) -> String` (markdown: verdict, latency median/p99/max
  from the JSON lines, texts a second, CPU and memory peaks and means,
  database and WAL size, refusals seen in the server log by code, the time
  from each restart to the first good pass). the run writes `D/report.md`
  and exits 0 on pass, 1 on fail.

- [ ] **Step 1: tests**: unit `latency_is_from_send_to_each_receipt`
  (made-up lines), `the_timetable_is_the_same_for_a_seed`; ignored
  `a_short_run1_passes` (5 people, 2 minutes, one crash of each kind,
  the timetable scaled).
- [ ] **Step 2: run, expect FAIL.**
- [ ] **Step 3: implement.**
- [ ] **Step 4: run** the unit tests and
      `caffeinate -i cargo test --release -q -p tnom-load -- --ignored a_short_run1`.
- [ ] **Step 5: commit** `feat: run 1 of the load tool`.

### Task 6: `run2`, the protocol driver

**Files:** `src/run2.rs`, `src/main.rs`.

**Interfaces:**

- Consumes: `Tnomd` (task 1), `report` (task 5); `im-wire` frames and
  operations (`CreateLog`, `Append`, `Watch`, `Redeem`, `Issue`),
  `im-token` for blinded tokens, the TLS connector of `im-net`.
- Produces:
  `tnom-load run2 --connections C --steps 50,100,200,500,1000,2000 --seconds 60 --dir D`.
  it makes logs for each simulated person and shared logs for groups of 10,
  100, 1000 senders; holds a `watch` on each connection; appends random
  records (1 KiB, and 16 KiB for one in ten) at the rate of each step;
  stops after the step whose append p99 is over 1 s or whose refusals are
  over 1 %. one extra step runs a fetch of a full log and the stats write
  to show the wait behind the lock. numbers per step: append time and
  `watch` wake time (median, p99), refusals by code, CPU and memory of
  `tnomd` and of the driver, the database and WAL size, open connections; a
  step whose driver uses 80 % of a thread or lags 100 ms is marked "driver
  limit". writes `D/report.md`.

- [ ] **Step 1: tests**: unit `refusals_are_counted_by_code`,
      `the_stop_rule_stops_at_p99_or_refusals`,
      `a_driver_limit_step_is_marked`; ignored `a_short_run2` (10
      connections, one step of 10 s).
- [ ] **Step 2: run, expect FAIL.**
- [ ] **Step 3: implement** on tokio (the driver may use async; it is not
  the client core).
- [ ] **Step 4: run** the unit tests and the ignored test in release.
- [ ] **Step 5: commit** `feat: run 2, a protocol driver for the server`.

### Task 7: measurements

**Files:** `crates/im-evidence/tests/measure.rs`.

- [ ] **Step 1:** ignored test `welcome_sizes` (groups of 2, 10, 50, 200,
  1000 members with the in-process fixture: the size of the welcome of
  one more member and the time to make it; prints a table).
- [ ] **Step 2:** ignored test `start_of_a_large_profile` (100 chats of 10
      000 messages each, made with the fixture; the time to open the
      profile and its resident memory; prints the numbers). if the setup of
      this size takes over 30 minutes, scale to 100 chats of 1000 and say
      so.
- [ ] **Step 3: run** each in release with `--ignored`, keep the printed
  numbers in the task report.
- [ ] **Step 4: commit**
      `test: welcome sizes and the start of a large profile`.

### Task 8: documents of the tool

- [ ] `tools/load/README.md` (how to build and run each subcommand, the
      `ulimit -n` step, the disk check); `docs/code-map.md` (the new
      crate); `docs/features.md` (the tool and its tests);
      `docs/superpowers/README.md` (the row of this stage). format with
      `rumdl`; commit `docs: the load tool`.

### Task 9: the runs and the report (controller, not a subagent)

- [ ] build release; check the disk; raise `ulimit -n`.
- [ ] run 1 with 100 people (or the largest that fits, per the design).
- [ ] run 2 with 1000, then 10 000 connections.
- [ ] the measurements of task 7.
- [ ] write `docs/load.md` (machine, commit, each run, each step), a
      backlog item for each bottleneck with its numbers, replace the
      backlog items "load and memory measurements" and "end-to-end load and
      crash tests with 1000 and 10 000 people"; tell the owner the verdict
      of run 1 and the bottlenecks; commit.
