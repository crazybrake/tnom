# async I/O, part 1: the server on tokio, the clients wait for notices

## status

design for release 0.1. branch `feat/async-io`. this is the first stage of
the async work: the server becomes async, and the clients stop to poll. the
client core (`Client`, the vault, MLS) stays synchronous in this stage; a
later stage makes it async. the load tests with 1000 and 10 000 people come
after this stage.

## intent

an idle client must send no request, and an idle server must use no CPU.
today each client sends one `fetch` for each log each second
([architecture.md](../../architecture.md), "one sync pass"): three idle
clients keep `tnomd` at about 2 % of a CPU core, 1000 clients would need
several cores to answer "nothing new", and the server takes at most 64
connections. a new message must still reach an online peer at once, also
over Tor later.

## goals

- `tnomd` runs on tokio: one task for each connection, not one thread;
  thousands of waiting connections cost no CPU.
- a new operation `watch`: the client names its logs with their cursors;
  the server answers when one of them has a new record, or after a wait of
  at most 60 s with no change.
- the clients wait for the answer of `watch` instead of a sync pass each
  second: an idle client sends one `watch` each minute to each server and
  nothing else.
- a new record reaches an online peer as fast as today or faster.
- the connection limit and an idle timeout are settings of `tnomd`.

## non-goals

- an async client core: `Client` stays synchronous on the worker thread. a
  later stage.
- server push of whole records: the answer of `watch` names the logs with
  news; the client fetches them as today.
- Tor itself; the design only keeps what Tor needs (a long connection that
  can die, and a reconnect).
- parallel requests on the server: the requests still run one at a time
  under the lock of `QueueService` (SQLCipher is synchronous).

## anti-goals

- a message that waits for the heartbeat: a record must wake the peer.
- a lost record after a dropped connection.
- a server that a client can tie up: a `watch` holds no lock while it
  waits, and an idle connection closes.

## constraints

- a server of this stage works with each older client of 0.1.x: `watch` is
  a feature (`watch-v1`) in `hello`; an old client polls as today.
- a new client works with an older server: with no `watch-v1` it polls each
  second, as today.
- "waits and locks" ([coding style](../../rules/code.md)): no screen thread
  waits; the server holds no lock across an `.await`.
- tokio 1.54 and tokio-rustls 0.26 (in the cargo cache); the TLS
  configuration and the pinned key check stay as today.

## approaches

1. **picked:** a watcher on a connection of its own. the server answers
   `watch` when a log has news; in the client a watcher thread holds one
   `watch` for each server on a second connection and wakes the worker,
   which runs a sync pass. the core does not change.
2. the worker sends `watch` inside its sync pass and waits for the answer.
   set aside: the commands of the screen wait behind it.
3. the server sends notices without a request on the same connection. set
   aside for now: it needs request IDs and a reader thread in the client
   mailbox, the rework that the async client core stage does; it is the
   natural next form of approach 1.

## design

### the server

- `tnomd` runs a multi-thread tokio runtime. the accept loop, the TLS
  handshake (tokio-rustls with the `ServerConfig` of today), and each
  connection are tasks. the framing stays: a four-byte length and one JSON
  object, at most `MAX_FRAME`.
- a request runs in `spawn_blocking` with the lock of `QueueService`, as
  one transaction, as today. no lock is held across an `.await`.
- `--max-connections N` (default 10000) and `--idle-timeout SECONDS`
  (default 120): a connection with no frame for that time closes; a
  connection with a `watch` that waits is not idle.
- the signals (SIGTERM, SIGINT, SIGHUP, SIGUSR1) and `stats.json` each 60 s
  keep their work, on tokio (signals and an interval); there is no poll of
  50 ms any more.

### the operation `watch`

- `watch {logs, wait}`: `logs` is a list of at most 1024 entries
  `{log, read, after}` (a log ID, its read token, and the last `seq` that
  the client has); `wait` is the most seconds to wait, at most 60.
- the server checks each read token, as `fetch` does; one wrong token makes
  the whole request `unauthorized`. it then answers at once with
  `changed {logs}` when a log has a record after `after` (or a deleted
  record, a new join request, or is gone), else it waits.
- while it waits, a new record in one of the logs (an `append`, a
  `delete_record`, a join post or answer, a removed log) ends the wait, and
  the server answers `changed` with those logs. the end of `wait` gives
  `changed` with no log.
- the wait holds no lock: an in-memory notifier for each log (a tokio
  `Notify` or `broadcast`) is fired by the connection task after a
  successful write to that log.
- `hello` names `watch-v1`. a client sends `watch` only to such a server.

### the client

- a watcher (see "decisions after the builder check"): one thread and one
  connection for each server with `watch-v1`.
- `Client::watch_list() -> Vec<WatchTarget>`: for each such server, its
  endpoint and pin and the logs (each ready chat log and the self log) with
  their read tokens and cursors.
- the worker (`im-app`) runs a sync pass:
  - when the watcher says that a server has news;
  - after a command;
  - as a heartbeat each 300 s;
  - each second for a server with no `watch-v1`, as today. after each pass
    it gives the watcher the new list.
- the watcher sends a new `watch` at once after each answer. a dropped
  connection or an error waits 1, 2, 4 ... up to 60 s and connects again;
  after a reconnect the worker runs one pass, so no record is lost: the
  cursors take each record after them.
- a profile with no server that names `watch-v1` polls as today.

### screens and settings

no new screen. the status of a server stays as today (a down gateway). the
new flags of `tnomd` have their defaults and an example in README.md and in
docs/protocol.md and docs/server-service.md.

### threat model

- the server learns that a client is online for as long as its `watch`
  waits, and that its logs belong to one client: it saw this already from
  the one connection of a sync pass (ADR 0004).
- a `watch` costs the server a task and a little memory, no CPU while it
  waits; `--max-connections` and `--idle-timeout` bound a flood.

### tests

- server: `watch` answers at once for a log with news; waits and answers on
  an append to a watched log from another connection; ends at `wait` with
  no log; refuses a wrong read token; 1024 logs at most; 1000 waiting
  connections at one time take no CPU (the test checks that no request runs
  while they wait) and close at the idle timeout when they stop.
- client: an idle client sends no `fetch` for 60 s (count the requests of
  the fixture server); a text from bob reaches alice within one second of
  its append with no sync timer; a dropped watch connection reconnects and
  the record that came meanwhile arrives; a server with no `watch-v1` is
  polled each second.
- the tests of today pass on the async server.

### documents

`docs/architecture.md` (the server, the connections, the worker, the sync
cycle, the limits), `docs/protocol.md` (`watch`, `changed`, `watch-v1`, the
flags), README.md, `docs/server-service.md`, `docs/threat-model.md`,
`docs/features.md`, `docs/code-map.md`, `AGENTS.md`.

## decisions after the builder check

- the watcher of the client is one thread for each server, not tokio: it
  gets its connection from the `Connector` of `im-core`, as each request
  does, so the test fixture and a later Tor connector work with it. its
  connection has a deadline of 70 s for a `watch` (the 10 s `TIMEOUT` of
  the other requests stays). tokio comes into the client with the async
  client core (part 2). the watcher stops with the worker; a stop waits at
  most one `watch`, and its copies of the read tokens go with it.
- `QueueService` answers `watch` at once: it only checks the logs. the wait
  lives in the connection layer of `tnomd` (async) and in the fixture of
  the tests (a counter of writes with a `Condvar`), so no lock is held
  while a `watch` waits.
- `QueueService` notes each log that a request wrote (an append, a deleted
  record, a join post or answer, an append to a transfer log, a removed
  log); `tnomd` fires the notifier of those logs after the request, out of
  the lock. a drop of old records (trim) is no news.
- after `changed`, the watcher waits for the next list from the worker;
  when the cursors of the changed logs did not move, the next `watch` waits
  the backoff (1 s up to 60 s), so a log that cannot move does not make a
  busy loop. `unauthorized` wakes the worker (a pass refreshes the tokens)
  and waits the backoff too.
- a profile has at most 128 chats and one self log (`MAX_CHATS`), so 1024
  entries of `watch` are never reached; the client refuses a longer list.
- the iOS app gets the watcher through `im-app`; a locked session stops the
  worker and the watcher.
- the server tests with TCP (the connection limit, the idle timeout, 500
  waiting connections) run against the async server in-process in
  `crates/im-server/tests/`, through a real TLS client.

## left to the builder

- the exact runtime layout (worker threads of the server runtime, the
  blocking pool size), within "one request at a time under the lock".
- the form of the notifier, within "no lock across an await".
- the names of the new modules and types.
