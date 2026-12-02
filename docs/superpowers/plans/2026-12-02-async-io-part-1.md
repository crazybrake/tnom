# async I/O part 1: the server on tokio, the clients wait for notices

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** an idle client sends no request but one `watch` a minute, and an
idle `tnomd` uses no CPU, with thousands of connections.

**Architecture:** `tnomd` runs on tokio with a task for each connection. a
new operation `watch` answers when a watched log has news; `QueueService`
only checks, and the wait lives out of its lock (the async layer of
`tnomd`, and a `Condvar` in the test fixture). the client worker runs a
sync pass when a watcher thread says so, after a command, and as a
heartbeat, not each second.

**Tech Stack:** Rust, tokio 1.54, tokio-rustls 0.26 (server only), the
blocking `Mailbox` of `im-core` for the client watcher.

**Spec:**
[`docs/superpowers/specs/2026-12-02-async-io-design.md`](../specs/2026-12-02-async-io-design.md),
with "decisions after the builder check".

## Global Constraints

- branch `feat/async-io`. commit only; the owner merges and pushes.
- source lines at most 75 characters; a comment block at most 3 lines (10
  before a function); [coding style](../../rules/code.md), "waits and
  locks": no lock across an `.await`, no screen thread waits.
- `watch {logs, wait}`: at most `MAX_WATCH_LOGS = 1024` entries, `wait` at
  most `MAX_WATCH_WAIT = 60` s; reply `changed {logs}`; feature `watch-v1`.
- `tnomd` flags: `--max-connections` (default 10000), `--idle-timeout`
  (default 120 s).
- client: a pass on a wake of the watcher, after a command, as a heartbeat
  each `HEARTBEAT = 300` s, and each second for a gateway with no
  `watch-v1`. the watcher backoff is 1 s up to 60 s.
- a server of this stage serves each older client; a client of this stage
  polls an older server as today.
- each task updates the agent documentation of what it adds:
  [`docs/architecture.md`](../../architecture.md) first, the table of
  [`AGENTS.md`](../../../AGENTS.md),
  [`docs/code-map.md`](../../code-map.md), and
  [`docs/features.md`](../../features.md).

## Review Focus

1. a record appended between the check of `watch` and the start of its
   wait: the wait must end at once, not after 60 s (task 3,
   `a_write_between_check_and_wait_wakes`).
2. a client that closes its connection while a `watch` waits: the server
   frees the task and the slot (task 3, `a_closed_watch_frees_its_slot`).
3. a log that cannot move (its pass fails): the watcher does not loop (task
   5, `a_changed_log_that_does_not_move_backs_off`).
4. the worker stops (quit, lock): each watcher thread stops within one
   `watch` (task 5, `the_watchers_stop_with_the_worker`).
5. an idle client with no `watch-v1` server still polls each second (task
   5, `an_old_server_is_polled`).

---

### Task 1: the wire forms of `watch`

**Files:**

- Modify: `crates/im-wire/src/lib.rs` (`WatchLog`, `Operation::Watch`,
  `Reply::Changed`, `MAX_WATCH_LOGS`, `MAX_WATCH_WAIT`, the name `watch`)
- Modify: `docs/protocol.md`
- Test: unit tests in `crates/im-wire/src/lib.rs`

**Interfaces:**

- Produces:
  `pub struct WatchLog { pub log: LogId, pub read: Token, pub after: u64 }`;
  `Operation::Watch { logs: Vec<WatchLog>, wait: u32 }`;
  `Reply::Changed { logs: Vec<LogId> }`; the two constants.
- [ ] **Step 1: Write the failing tests:** `a_watch_round_trips`,
      `a_changed_reply_round_trips` (with no log and with two).
- [ ] **Step 2: Run them to see them fail.** `cargo test -q -p im-wire`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests.** `cargo test -q -p im-wire`; `cargo build
      -q --workspace --all-targets`.
- [ ] **Step 5: Docs:** `docs/protocol.md` (the operation, the reply, the
      limits, the feature).
- [ ] **Step 6: Commit** `feat: the wire forms of watch`.

### Task 2: `QueueService` checks a watch and notes its writes

**Files:**

- Modify: `crates/im-server/src/lib.rs` (`dispatch`: `Watch`; a
  `written: Vec<LogId>` filled at each write; `FEATURES` gets `watch-v1`)
- Modify: `crates/im-server/src/objects.rs` (a transfer append notes its
  log)
- Modify: the feature lists in `tests/logs.rs` and
  `im-evidence/tests/gateways.rs`
- Test: `crates/im-server/tests/watch.rs` (new)

**Interfaces:**

- Produces: `QueueService::take_written(&mut self) -> Vec<LogId>` (the logs
  that the last requests wrote; each `handle` adds to it); `Watch` checks
  each read token (a wrong one: `unauthorized`), the size limits
  (`invalid`), and answers `changed` with each log whose last `seq` is
  after `after`, or that is gone, at once; an empty `changed` means no news
  yet.
- [ ] **Step 1: Write the failing tests** in `tests/watch.rs`:
      `a_watch_names_a_log_with_news`, `a_watch_with_no_news_is_empty`,
      `a_wrong_read_token_is_unauthorized`, `too_many_logs_are_invalid`,
      `an_append_notes_its_log`, `a_join_post_notes_the_log_of_its_box`,
      `hello_lists_watch`.
- [ ] **Step 2: Run them to see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests.** `--test watch`, `--test logs`, `--test
      transfer`, `--test access`, `--lib`.
- [ ] **Step 5: Commit** `feat: the server checks a watch and notes its
      writes`.

### Task 3: `tnomd` on tokio

**Files:**

- Create: `crates/im-server/src/net.rs` (the async listener, the TLS
  accept, a task for each connection, the notifier, the wait of `watch`,
  the limits)
- Modify: `crates/im-server/src/main.rs` (a tokio runtime; `serve` calls
  `net::serve`; signals and stats on tokio; `--max-connections`,
  `--idle-timeout`)
- Modify: `crates/im-server/Cargo.toml`, `Cargo.toml` (tokio with
  `rt-multi-thread`, `net`, `io-util`, `time`, `sync`, `signal`, `macros`;
  tokio-rustls)
- Modify: `docs/architecture.md`, README.md, `docs/server-service.md`,
  `docs/protocol.md`, `docs/threat-model.md`, code-map, AGENTS.md
- Test: `crates/im-server/tests/net.rs` (new), `tests/server_process.rs`

**Interfaces:**

- Produces:
  `pub struct NetSettings { pub max_connections: usize, pub idle_timeout: Duration }`;
  `pub async fn serve(listener: tokio::net::TcpListener, config: Arc<rustls::ServerConfig>, service: QueueService, settings: NetSettings, stop: impl Future<Output = ()>) -> Result<()>`
  in `net.rs`.
- a request runs in `spawn_blocking` under the lock; after it, the task
  fires the notifier of each log of `take_written`. a `watch` with an empty
  `changed` subscribes to its logs, checks again (no lost wake), and waits
  for a notice or `wait`; then it checks again and answers.
- [ ] **Step 1: Write the failing tests** in `tests/net.rs` (an in-process
      server on 127.0.0.1:0, clients through `im_net::RemoteMailbox`):
      `a_request_works_over_the_async_server`,
      `a_watch_wakes_on_an_append_from_another_connection`,
      `a_write_between_check_and_wait_wakes`, `a_watch_ends_at_its_wait`,
      `a_closed_watch_frees_its_slot`,
      `the_connection_limit_refuses_the_next`,
      `an_idle_connection_closes_at_the_idle_timeout`,
      `five_hundred_waiting_watches_run_no_request` (a counter of handled
      requests stays still while they wait).
- [ ] **Step 2: Run them to see them fail.**
- [ ] **Step 3: Implement** `net.rs`, then the runtime in `main.rs`.
- [ ] **Step 4: Run the tests.** `--test net`, `--test server_process`,
      `--test logs`, `--bin tnomd`.
- [ ] **Step 5: Docs:** `docs/architecture.md` ("the server", "limits"),
      the flags in README.md, `docs/protocol.md`, `docs/server-service.md`,
      threat model, code-map, AGENTS.md.
- [ ] **Step 6: Commit** `feat: tnomd on tokio, with watch`.

### Task 4: the test fixture carries `watch`

**Files:**

- Modify: `crates/im-evidence/tests/common/mod.rs` (`Shared`: a write
  counter with a `Condvar`; `Direct` answers `watch` with the wait out of
  the lock)
- Test: `crates/im-evidence/tests/watch.rs` (new)

**Interfaces:**

- Consumes: `Operation::Watch`, `take_written` (tasks 1, 2).
- [ ] **Step 1: Write the failing test:**
      `a_fixture_watch_wakes_on_an_append` (a thread waits on `watch`,
      another client sends a text, the wait ends with the log).
- [ ] **Step 2: Run it to see it fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `--test watch` and `--test direct_chat`.
- [ ] **Step 5: Commit** `test: the fixture answers watch`.

### Task 5: the client waits for notices

**Files:**

- Modify: `crates/im-core/src/client/gateways.rs` and a new
  `crates/im-core/src/client/watch.rs` (`Client::watch_list`,
  `Client::watch_mailbox`)
- Create: `crates/im-app/src/watcher.rs` (the watcher threads)
- Modify: `crates/im-app/src/worker.rs` (event-driven passes)
- Modify: `docs/architecture.md` ("the worker", "one sync pass"),
  README.md, features, code-map, AGENTS.md
- Test: `crates/im-evidence/tests/watch.rs`, unit tests in `watcher.rs`,
  `worker.rs`

**Interfaces:**

- Produces:
  `pub struct WatchTarget { pub gateway: GatewayId, pub logs: Vec<WatchLog> }`;
  `Client::watch_list(&mut self) -> Result<Vec<WatchTarget>>` (only
  gateways that name `watch-v1`);
  `Client::watch_mailbox(&mut self, gateway: GatewayId) -> Result<Box<dyn Mailbox>>`
  (a connection of its own, deadline 70 s);
  `Client::polled_gateways(&mut self) -> Vec<GatewayId>` (those with no
  `watch-v1`).
- `watcher.rs`: `pub(crate) struct Watchers` with
  `update(&mut self, targets: Vec<WatchTarget>, open: impl FnMut(GatewayId) -> Result<Box<dyn Mailbox>>)`,
  `wakes(&self) -> &Receiver<Wake>`, and `stop(self)`.
- [ ] **Step 1: Write the failing tests** in `im-evidence/tests/watch.rs`
      through a worker session: `an_idle_client_sends_no_fetch` (60 s of
      clock, the fixture counts requests: only `watch`),
      `a_text_wakes_the_peer_at_once` (the text shows within one second
      with no sync timer),
      `a_dropped_watch_reconnects_and_gets_the_record`,
      `an_old_server_is_polled`; unit tests in `watcher.rs`:
      `a_changed_log_that_does_not_move_backs_off`,
      `unauthorized_wakes_and_backs_off`,
      `the_watchers_stop_with_the_worker`.
- [ ] **Step 2: Run them to see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests.** `--test watch`, `cargo test -q -p
      im-app`, `--test devices_sync`, `--test sync_cost`.
- [ ] **Step 5: Docs.**
- [ ] **Step 6: Commit** `feat: the clients wait for notices`.

### the end of part 1

- [ ] measure: three idle clients against a release `tnomd`; CPU of `tnomd`
      and requests of each client over 5 minutes, written into
      `docs/architecture.md`.
- [ ] the full workspace, clippy, fmt; the final review; the plan table.
