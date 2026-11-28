# devices stage 3c, part 2: the transfer log on the server

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `tnomd` keeps a new kind of log, a transfer log, that drops no
record, refuses an append when it is full, has larger limits that the
operator sets, and goes 7 days after its creation.

**Architecture:** `CreateLog` gets an optional `kind`. the server keeps the
kind and the time of creation of each log. a new module `objects.rs` (large
objects) holds the limits and the rules of a transfer log: the append, the
removal after 7 days, and the place of the module (`Operation::Objects`).
the log service routes a transfer log to it. the feature `transfer-v1` in
`hello` tells a client that the server has it.

**Tech Stack:** Rust, `im-wire` serde frames, SQLite in the server vault,
clap flags of `tnomd`.

**Spec:**
[`docs/superpowers/specs/2026-11-28-devices-3c-history-design.md`](../specs/2026-11-28-devices-3c-history-design.md),
"part 2".

## Global Constraints

- branch `feat/devices-3c`. the owner merges; do not push.
- source lines at most 75 characters; a comment block at most 3 lines (10
  before a function); [coding style](../../rules/code.md).
- a normal log keeps each rule of today: 64 MiB, the drop of the oldest
  records, 300 appends and 16 MiB in each minute, 14 days of retention, the
  idle limit.
- a transfer log: no drop of a record; `Quota` when an append would pass
  its limit or the total limit; no limit of 300 appends; a byte rate only;
  removed 7 days after its creation, also when nobody read it; not an idle
  log.
- defaults: `--transfer-log-bytes 2GiB`, `--transfer-rate 64MiB` (in each
  minute), `--total-bytes 8GiB`. a size takes a number with `B`, `KiB`,
  `MiB`, or `GiB`.
- an old client never sends `kind` and never asks `Objects`; the server
  stays compatible with each 0.1.x client. `Reply::Hello` keeps its fields.
- `FEATURES` stays sorted: `answers`, `balance`, `invite_state`,
  `make_right`, `transfer-v1`.
- each program parameter has its default and an example in `README.md` and
  in `docs/protocol.md` (AGENTS.md, rule 4).
- each task updates the agent documentation of what it adds: the table of
  [`AGENTS.md`](../../../AGENTS.md),
  [`docs/code-map.md`](../../code-map.md),
  [`docs/features.md`](../../features.md).

## Review Focus

1. a transfer log on a server that is near its total limit: `Quota`, and
   the normal logs keep their room (task 2,
   `a_full_server_refuses_a_transfer_append`).
2. a server database of before this part: it opens, its logs are chat logs,
   and a chat log of before keeps its idle limit (task 2,
   `an_old_database_opens_with_chat_logs`).
3. a transfer log that nobody reads for 7 days: it goes with its records,
   and a fetch after that gets the error of a missing log (task 2,
   `a_transfer_log_goes_after_seven_days`).
4. a `kind` that a server of before this part does not know: an old server
   refuses `CreateLog` with `kind` as invalid, so a client sends `kind`
   only when `hello` lists `transfer-v1` (task 1,
   `a_create_log_with_no_kind_has_the_old_form`).
5. a size flag with no unit or a wrong unit: the start fails with the exit
   code of usage and a clear message (task 3, `a_size_needs_a_unit`).

---

### Task 1: the wire forms

**Files:**

- Modify: `crates/im-wire/src/lib.rs` (`Operation::CreateLog`, a new
  `LogKind`, `Operation::Objects`, `Reply::Objects`, the operation name)
- Modify: each `Operation::CreateLog { .. }` literal (13 places in
  `crates/`, found with `rg -n 'CreateLog \{' crates`): add `kind: None`
- Modify: `docs/protocol.md` (the operations)
- Test: unit tests in `crates/im-wire/src/lib.rs`

**Interfaces:**

- Produces:
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)] #[serde(rename_all = "snake_case")] pub enum LogKind { Chat, Transfer }`.
  - `Operation::CreateLog { .., #[serde(default, skip_serializing_if = "Option::is_none")] kind: Option<LogKind> }`;
    none is `Chat`.
  - `Operation::Objects {}`, name `objects`;
    `Reply::Objects { #[serde(default, skip_serializing_if = "Option::is_none")] endpoint: Option<String> }`;
    none is the endpoint of the request.

- [ ] **Step 1: Write the failing tests** in `im-wire`:

```rust
#[test]
fn a_create_log_with_no_kind_has_the_old_form() {
    // a CreateLog with kind None serializes with no "kind" key, and the
    // JSON of today (no "kind") reads as kind None
}

#[test]
fn a_transfer_create_log_round_trips() {
    // kind Some(LogKind::Transfer) -> "kind":"transfer" -> back
}

#[test]
fn the_objects_reply_round_trips() {
    // Reply::Objects { endpoint: None } has no "endpoint" key;
    // Some("gw.example.org:7444") round trips
}
```

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-wire --lib kind objects`. Expected: FAIL (no
      `LogKind`).
- [ ] **Step 3: Implement** the forms and add `kind: None` to each literal.
- [ ] **Step 4: Run the tests.** `cargo test -q -p im-wire`, and
      `cargo build -q --workspace --all-targets`. Expected: PASS, the build
      has no error.
- [ ] **Step 5: Docs:** `docs/protocol.md`: `kind` of `CreateLog`, the
      operation `objects`, the feature `transfer-v1`.
- [ ] **Step 6: Commit** `feat: the wire forms of a transfer log`.

### Task 2: the transfer log in the server

**Files:**

- Create: `crates/im-server/src/objects.rs`
- Modify: `crates/im-server/src/lib.rs` (the `logs` columns `kind` and
  `created` with their migration; `CreateLog`, `Append`, `Objects` in
  `dispatch`; `remove_idle_logs` and `evict_for` skip a transfer log;
  `FEATURES`; `pub mod objects`; `QueueService::set_store_settings`)
- Modify: `docs/storage.md` (the server records), `docs/code-map.md`,
  `AGENTS.md`
- Test: `crates/im-server/tests/transfer.rs` (new)

**Interfaces:**

- Consumes: `LogKind`, `Operation::Objects`, `Reply::Objects` (task 1).
- Produces, in `objects.rs`:
  - `pub const TRANSFER_LIFE: u64 = 7 * 24 * 60 * 60;`
  - `#[derive(Clone, Debug)] pub struct StoreSettings { pub transfer_log_bytes: u64, pub transfer_rate_bytes: u64, pub total_bytes: u64, pub endpoint: Option<String> }`
    with `Default` = 2 GiB, 64 MiB, 8 GiB, none.
  - `pub(crate) fn append(conn: &Connection, log: &LogId, record: &Blob, record_hash: Option<&Hash>, now: u64, settings: &StoreSettings) -> Result<Reply>`:
    refuses with `Quota` when the log payload plus the record passes
    `transfer_log_bytes`, when the total passes `total_bytes`, or when the
    bytes of the last minute plus the record pass `transfer_rate_bytes`;
    drops nothing.
  - `pub(crate) fn remove_expired(conn: &Connection, now: u64) -> Result<()>`:
    removes each transfer log (and its records) created more than
    `TRANSFER_LIFE` ago.
- `QueueService::set_store_settings(&mut self, settings: StoreSettings)`;
  `total_bytes` replaces `total_limit` (the test setter `set_total_limit`
  stays and changes it).
- columns: `kind INTEGER NOT NULL DEFAULT 0` (0 chat, 1 transfer) and
  `created INTEGER NOT NULL DEFAULT 0` (0 for a log of before this part).
- [ ] **Step 1: Write the failing tests** in
      `crates/im-server/tests/transfer.rs` (helpers as in `tests/logs.rs`;
      small limits through `set_store_settings`):

```rust
#[test]
fn hello_lists_the_transfer_feature() {}

#[test]
fn a_full_transfer_log_refuses_and_keeps_its_records() {
    // transfer_log_bytes = 3 records; the 4th append gets Quota;
    // fetch after 0 still returns seq 1..=3
}

#[test]
fn a_transfer_log_has_no_append_count_limit() {
    // 400 appends of 10 bytes in one minute: each is Appended
}

#[test]
fn a_transfer_log_keeps_its_byte_rate() {
    // transfer_rate_bytes = 2 records; the 3rd in the same minute gets
    // Quota; one minute later it is Appended
}

#[test]
fn a_transfer_log_keeps_records_past_fourteen_days_of_chat_retention() {
    // append, move the clock 6 days: the record is there
}

#[test]
fn a_transfer_log_goes_after_seven_days() {
    // move the clock 7 days + 1 s, create another log (runs the sweep):
    // a fetch of the transfer log gets the error of a missing log
}

#[test]
fn a_full_server_refuses_a_transfer_append() {
    // total_bytes small: the transfer append gets Quota; an append to a
    // chat log of the same size still works when it fits
}

#[test]
fn a_chat_log_keeps_its_rules() {
    // a create with no kind: 301st append in a minute gets Quota, as in
    // tests/logs.rs
}

#[test]
fn objects_names_the_endpoint() {
    // default: Reply::Objects { endpoint: None }; with a setting:
    // Some(endpoint)
}

#[test]
fn an_old_database_opens_with_chat_logs() {
    // a database whose logs table has no kind and no created column (a
    // test helper drops them): it opens; an old log is a chat log
}
```

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-server --test transfer`. Expected: FAIL.
- [ ] **Step 3: Implement** the module, the columns and their migration
      (the `pragma_table_info` pattern of `QueueService::new`), and the
      routes in `dispatch`. `remove_expired` runs where `remove_idle_logs`
      runs and before a transfer append.
- [ ] **Step 4: Run the tests.** `cargo test -q -p im-server --test
      transfer`, `--test logs`, `--test access`, and
      `cargo test -q -p im-server --lib`. Expected: PASS.
- [ ] **Step 5: Docs:** `docs/storage.md` (the `kind` and `created` of a
      log, the removal after 7 days), `docs/threat-model.md` (a transfer
      log holds ciphertext for up to 7 days; the server sees its size),
      `docs/code-map.md` and `AGENTS.md` (the module of large objects),
      `docs/features.md` (the feature and its tests).
- [ ] **Step 6: Commit** `feat: a transfer log in tnomd`.

### Task 3: the settings of tnomd

**Files:**

- Modify: `crates/im-server/src/main.rs` (a `StoreArgs` next to
  `AccessArgs`; a size parser; `set_store_settings` at start)
- Modify: `README.md` (the table of server flags and an example),
  `docs/protocol.md`, `docs/server-service.md` (an example of the flags)
- Test: unit tests in `crates/im-server/src/main.rs`;
  `crates/im-server/tests/server_process.rs` (one start with the flags)

**Interfaces:**

- Consumes: `StoreSettings`, `set_store_settings` (task 2).
- Produces: flags `--transfer-log-bytes SIZE` (default `2GiB`),
  `--transfer-rate SIZE` (default `64MiB`, in each minute),
  `--total-bytes SIZE` (default `8GiB`), `--objects-endpoint HOST:PORT`
  (default none: the same endpoint).
  `fn parse_size(text: &str) -> Result<u64, String>`: a whole number and
  one of `B`, `KiB`, `MiB`, `GiB`.
- [ ] **Step 1: Write the failing tests** in `main.rs`:

```rust
#[test]
fn a_size_takes_its_unit() {
    // "2GiB" -> 2 << 30; "64MiB" -> 64 << 20; "512KiB"; "10B"
}

#[test]
fn a_size_needs_a_unit() {
    // "2048", "2GB", "", "-1MiB": each is an error
}

#[test]
fn the_store_defaults_are_the_documented_ones() {
    // parse with no flags: 2 GiB, 64 MiB, 8 GiB, no endpoint
}
```

in `server_process.rs`: `the_server_starts_with_store_flags` (start with
`--transfer-log-bytes 1GiB --total-bytes 4GiB`; `hello` lists
`transfer-v1`).

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-server --bin tnomd size`. Expected: FAIL.
- [ ] **Step 3: Implement** the flags, the parser, and the start.
- [ ] **Step 4: Run the tests.** `cargo test -q -p im-server --bin tnomd`,
      `cargo test -q -p im-server --test server_process`. Expected: PASS.
- [ ] **Step 5: Docs:** each new flag with its default and an example in
      `README.md` ("server flags"), in `docs/protocol.md`, and in
      `docs/server-service.md`.
- [ ] **Step 6: Commit** `feat: tnomd settings of the transfer log`.

### the end of part 2

- [ ] the tests of each crate that uses the changed wire form (`im-wire`,
      `im-server`, `im-net`, `im-core` lib, the im-evidence tests of
      gateways and devices); the full workspace runs at the end of stage
      3c, or here if the owner merges part 2 alone.
- [ ] `cargo clippy --locked --workspace --all-targets -- -D warnings`,
      `cargo fmt --all --check`.
- [ ] update `docs/superpowers/README.md`; the final review of part 2.
