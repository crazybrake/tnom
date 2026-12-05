# load tests: real clients with crashes, and the capacity of the server

## status

design for release 0.1, step 2 of the order in
[release 0.1](../../release.md), "blockers". branch `feat/load-tests`, from
`master`. it replaces the two backlog items "end-to-end load and crash
tests with 1000 and 10 000 people" and "load and memory measurements" with
a smaller run of real clients and a separate run against the server alone.

## intent

release 0.1 is for a few people; later releases are for thousands. before
0.1 we need two answers:

1. under a realistic load and with crashes, does each message arrive once,
   in order, with no damage to a profile or the server database?
2. where is the ceiling of the server for thousands of people, and which
   part of the design makes it (the one lock of the service, the full scan
   of `stored_total` on each append, SQLite, the append rate of a log)?

the first answer decides the release. the second gives numbers and backlog
items for the work after 0.1.

## goals

- run 1, real clients: about 100 people, each a full client of `im-core`
  (vault, MLS, worker, watcher) in its own process, on one `tnomd`. a mix
  of direct chats and groups of 10 and 50 members. a load like real people:
  each person sends a text each 10 to 30 s (random, fixed seed), with short
  bursts. crashes during the run. a pass or a fail.
- run 2, the server alone: a protocol driver opens 1000 and then 10 000
  connections, holds a `watch` on each, and appends records of fixed sizes
  to logs at rates that go up in steps until the p99 time of an append is
  over 1 s, or the server refuses. the result is numbers, not a pass.
- measurements from the backlog: the size of a welcome for groups of 2, 10,
  50, 200, and 1000 members; the start time and memory of a client with
  many chats and long histories.
- a report in `docs/load.md`: the machine, each run, the numbers, and each
  bottleneck with a backlog item.

## non-goals

- 1000 or 10 000 full clients: each holds a vault and MLS state and three
  or more threads; one machine cannot run them, and the server limit shows
  with the driver.
- fixes of the bottlenecks that run 2 finds: they go to the backlog, and
  step 4 of the release order picks the ones that 0.1 needs.
- a run in CI: the runs are manual and take minutes.
- more than one machine, or a network with delay or loss (except the cut in
  run 1).

## anti-goals

- a run 1 that passes with a lost or a doubled message: the check reads
  each profile at the end and compares each sent text with each received
  copy.
- a driver that measures itself: run 2 reports the CPU of the driver too,
  and a step whose driver is at its limit does not count.
- a test that hides a server refusal: each refusal (`quota`, the rate of a
  log, the connection limit) is counted and reported.

## approaches

- **chosen: both runs.** run 1 decides the release with real clients; run 2
  gives the ceiling for thousands, which run 1 cannot reach.
- run 1 only: no answer for thousands.
- run 2 only: no proof that real clients lose nothing under crashes.
- real clients in threads of one process instead of processes: set aside, a
  kill of one client must not kill the others, and a kill in a vault write
  needs a process.

## the design

### the tool

a new crate `tools/load` (`publish = false`, in the workspace), binary
`tnom-load`, with subcommands:

- `setup`: makes the profiles and the chats of run 1, in this process, with
  `im-core`: redeems vouchers of the test server, makes direct chats and
  groups by invitation codes, and closes each profile. a fixed seed picks
  who talks to whom.
- `client`: one person of run 1. it opens a profile, runs the worker of
  `im-app` (as `tnom` does, with no screen), sends texts on its schedule,
  and writes a line for each sent text (chat, text, time) and each received
  text (chat, author, text, time) to its own file.
- `run1`: starts `tnomd`, runs `setup`, starts the `client` processes, does
  the crashes on a timetable, stops each process, and runs the check.
- `run2`: starts `tnomd`, and runs the protocol driver (below).
- `report`: writes the numbers of a run as a markdown table.

each text is unique and readable by the check: `p{person}-c{chat}-n{n}`
with a counter for each sender and chat.

### run 1, real clients

- people: 100 profiles; each in 3 to 6 chats: direct chats, 4 groups of 10,
  and 2 groups of 50. the seed fixes the set.
- server: one `tnomd` process of the release build on 127.0.0.1, with the
  access settings raised for the run (registrations, chat budget); the rate
  limit of a log stays as it is.
- load: 20 minutes. each person sends a text each 10 to 30 s; each 5
  minutes a burst of 30 s in which a tenth of the people send each 2 s.
- a TCP proxy in `run1` sits between the clients and the server, so a cut
  of the network needs no root: it closes the connections of a set of
  clients and refuses new ones for a time.
- crashes, on a timetable with the seed:
  - kill `tnomd` (SIGKILL), start it again after 10 s, two times;
  - kill 10 clients (SIGKILL) at a random time, also during a send (the
    vault write), and start them again after 5 to 30 s;
  - cut the network of 20 clients for 60 s.
- the end: no new texts for 2 minutes, so that each pass ends; then stop
  each client with SIGTERM (the bounded quit), then `tnomd`.
- the check (pass or fail):
  - each text that a profile has as sent (its own history, the source of
    truth; the file of the client is for times only) is in the history of
    each other member of that chat exactly once;
  - for each sender and chat the texts are in the order of their counter;
  - each outbox is empty, and no message stays queued or failed with no
    reason;
  - `PRAGMA integrity_check` is `ok` for each vault and for the server
    database;
  - the hash chains of each group agree on each member;
  - no log line of a client or the server has a text of the run.
- numbers: the time from a send to the receipt at each member (median, p99,
  max), the texts a second, the CPU and the resident memory of `tnomd` and
  of three clients (sampled each second), the database and WAL size, the
  refusals by kind, and the time to recover after each crash (from the
  restart to the first good pass of each client).

### run 2, the capacity of the server

- the driver talks the wire protocol of `im-wire` over TLS, with no MLS and
  no vault. it redeems a few vouchers, gets chat tokens, and makes the logs
  (one log for each simulated person, and some shared logs for groups of
  10, 100, and 1000 senders).
- connections: 1000, then 10 000; each holds a `watch` on its logs; a part
  of them appends.
- records: random bytes of 1 KiB (a text) and 16 KiB (a group event), at
  the sizes that real clients write.
- steps: the total append rate goes up (for example 50, 100, 200, 500,
  1000, 2000 a second), each step 60 s, until the p99 time of an append is
  over 1 s, or the refusals are over 1 %.
- numbers for each step: the time of an append and of the `watch` answer
  (from the append to the wake of a waiting reader on that log: median,
  p99), the refusals by kind, the CPU and memory of `tnomd` and of the
  driver, the database and WAL size, and the open connections.
- one step with a long request: a fetch of a full log and the statistics
  write, to see how long the other requests wait behind the lock.

### measurements

- the welcome size for groups of 2, 10, 50, 200, and 1000 members, and the
  time to make it: an ignored test in `crates/im-evidence/tests/`.
- the start time and memory of a client with 100 chats and 10 000 messages
  in each: an ignored test, or a `tnom-load` subcommand.

### the report

`docs/load.md`: the machine (CPU, memory, disk, OS), the commit, and a
table for each run and each step. each bottleneck gets a backlog item with
its numbers; the existing items "load and memory measurements" and
"end-to-end load and crash tests" are replaced by the report and these
items.

## tests of the tool

- the check of run 1 finds a lost text, a doubled text, and a text out of
  order (unit tests with made-up histories).
- a short run 1 (5 people, 1 minute, one crash of each kind) as an ignored
  test, so that the tool itself can be checked in a few minutes.
- a short run 2 (10 connections, one step) as an ignored test.

## constraints

- the runs need the release build of `tnomd` and of the tool.
- the client side uses the same code as `tnom` (`im-app` worker); no
  shortcut in `im-core` for the test.
- the server runs with its normal code; only the access settings are raised
  by flags.
- the texts of the run are made up; no real profile or server is used.
- the AGENTS.md rules for long runs hold: `caffeinate -i`, and a check of
  the disk before a run.

## decisions after the builder check

- the proxy of run 1 is a raw TCP relay: TLS goes through it, so the pin of
  the server holds. `tnomd` runs with `--public-endpoint` (or its
  environment value) set to the proxy address, so the vouchers, and so each
  profile, name the proxy.
- the client process drives the worker of `im-app` through its channels
  (`worker::spawn`: commands in, events out), as `tnom` does; no screen and
  no new API in `im-core`.
- a text is sent when it is in the history of its sender after the run. a
  kill before the vault write may lose the text from the sender too: that
  is a legal outcome. each text that the sender has must arrive exactly
  once at each other member: the outbox sends it again after a restart.
- the vault of `tnomd` uses WAL with `synchronous=FULL`, so an append that
  the server acknowledged survives a kill of the process. a lost
  acknowledged record is a fail.
- the load of a group log stays under the rate limit of a log (300 a
  minute): a group of 50 sends at most about 2 texts a second in a burst. a
  refusal by rate or `quota` is counted and reported; the client sends the
  text again later, so a refusal must not lose a text.
- run 2 gets its chat tokens from a few registrations with a raised
  `--chat-budget`; `--max-connections` is raised to 11 000. the driver uses
  the frames and types of `im-wire` and the TLS connector of `im-net`.
- the machine is the Mac of the owner; a run raises `ulimit -n`. if 10 000
  connections cannot open on one loopback address, the driver uses more
  (127.0.0.2 and up); if they still cannot open, the report gives the
  number that opened and the reason.
- a step of run 2 counts only while the driver uses less than 80 % of each
  of its threads and its event loop lags less than 100 ms.
- a group has at most 1000 members (`MAX_MEMBERS`); the welcome measurement
  goes up to that cap.
- if 100 clients do not fit the machine (memory, or a pass longer than 10 s
  at rest), run 1 uses the largest number that fits, and the report says
  so.

## left to the builder

- the names of the modules of `tools/load`, and the file form of the client
  lines (JSON lines is a sensible default).
- how `setup` makes the invitations of the groups (the client API that the
  tests of `im-evidence` use).
- the exact steps of run 2 after the first measured step.
- how the check reads a profile (the client API or a read-only open).
