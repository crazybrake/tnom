# tnom-load: load and crash tests for tnomd

`tnom-load` starts a real `tnomd` and drives it. It has two runs. run 1
uses real `tnom` clients with no screen (many people, many chats) and
crashes them on a timetable. run 2 uses a protocol driver that holds
thousands of connections and finds the load at which the server slows down.
both write `report.md` in the run directory.

## build

```sh
cargo build --release -p tnom-load -p im-server
```

the tool finds `tnomd` next to its own binary. to use another build, set
`TNOMD_BIN`:

```sh
TNOMD_BIN=/path/to/tnomd target/release/tnom-load run1 --dir /tmp/run
```

use the release build: a debug build is too slow for a real run.

## before a long run

1. disk: run `df -h .` and `du -sh target`. run 1 writes about 30 MB of
   server log for 100 people and 20 minutes; the profiles and the server
   database are small. `target/` can take tens of GB.
1. open files: run `ulimit -n 20000` in the shell that starts the tool.
   each connection of run 2 is one open file, so 10 000 connections need
   more than 10 000. the tool raises its soft limit as far as the hard
   limit allows. when the limit is too low, the report says "partial run".
1. sleep: start the run under `caffeinate -is` with the Mac on power. a
   sleep stops the clocks and makes the run invalid.

```sh
ulimit -n 20000
caffeinate -is target/release/tnom-load run1 --dir /tmp/load1
```

the directory of a run must be empty or missing. the tool refuses an old
run directory, so that a new report does not overwrite an old one.

## subcommands

### run1

people, chats, and crashes. it starts `tnomd` and two TCP relays (relay A
is open; relay B can be cut), makes the profiles and chats, starts one
`tnom-load client` process for each person, runs the timetable, and then
checks all histories.

```sh
tnom-load run1 --people 100 --minutes 20 --seed 1 --dir /tmp/load1
```

| flag | default | meaning |
| --- | --- | --- |
| `--people` | 100 | number of people |
| `--minutes` | 20 | minutes of sends; 2 quiet minutes come after |
| `--seed` | 1 | seed of the plan, the sends, and the crashes |
| `--dir` | none | directory of the run |

the timetable has kills of `tnomd` (restart after 10 s), kills of half of
the clients at a send (restart after 5 to 30 s), and a cut of relay B for
the people of the cut group (20 of 100). the same seed gives the same plan.
exit code 0 is a pass, 1 a fail. a run fails also when a client skipped a
text (a send that failed 6 times), or when the texts sent are under half of
the texts that the schedules plan: no traffic is not a pass.

### setup

makes the profiles and chats of run 1 with a server that is running. run 1
calls it by itself; call it alone only to prepare a directory.

```sh
tnom-load setup --dir /tmp/people --people 100 --seed 1 \
  --vouchers vouchers-a.txt --cut-vouchers vouchers-b.txt
```

`--vouchers` is the file of vouchers (one for each line) of the people on
relay A. `--cut-vouchers` is the file of the people on relay B. the counts
must match the plan. defaults: `--people 100`, `--seed 1`.

### client

runs one person with no screen until SIGTERM. `run1` starts it; call it by
hand only to debug. the password comes from the manifest in the directory.
the person writes `p{PERSON}.jsonl` with one line for each text that it
sent or got.

```sh
tnom-load client --dir /tmp/people --person 3 --seed 1 \
  --start 1780000000000 --until 1780001200000
```

`--start` and `--until` are UNIX ms. there is no default for them. a
restart with the same values goes on with the rest of the same plan. a
client ends by itself when the process that started it is gone (its parent
pid changes) or 10 minutes after `--until`, so a run that was killed leaves
no client that runs.

### run2

the protocol driver. each connection holds a `watch`; a pool of other
connections appends at the rate of each step. the steps run in order. the
run stops at the first step with an append p99 over 1 s or over 1 % of the
appends refused. then one more step with long requests (a full read of a
large log and the write of `stats.json`) runs at the rate of the last good
step.

```sh
tnom-load run2 --connections 1000 --steps 20,50,100,200 \
  --seconds 60 --dir /tmp/load2
```

| flag | default | meaning |
| --- | --- | --- |
| `--connections` | 1000 | connections with a `watch` |
| `--steps` | 50,100,200,500,1000,2000 | appends a second of each step |
| `--seconds` | 60 | seconds of each step |
| `--appenders` | 256 | connections that append |
| `--threads` | 4 | worker threads of the driver |
| `--dir` | none | directory of the run |

exit code 0 means the run is valid, 1 means it is not. a rate over what the
logs can take (each log takes 280 appends a minute) is not run; the report
says why. with 1000 connections the first steps can already be over the
limit: start with low steps.

### relay

a raw TCP relay, as run 1 uses it. it is for debugging only.

```sh
tnom-load relay --listen 127.0.0.1:7500 --to 127.0.0.1:7443
```

## the reports

### run 1

`report.md` has these parts: the verdict; the check (texts lost, doubled,
out of order, or in no history; `PRAGMA integrity_check` of each vault; no
text of the run in a log); the timetable as it ran; two rows of latency
from a send to each receipt: "all, with crash delays" (a text that waited
for a restart shows the restart time) and "outside crash windows" (the same
without the receipts that a crash, a restart, or the cut touched); the
skipped texts; throughput and the planned texts; CPU and memory of `tnomd`
and of three clients that are never killed, and the errors of the sampler;
the size of the database and WAL; refusals of the server by code and
operation; the recovery time after each restart.

read the first row as the experience of a person during crashes, and the
second row as the speed of the system when it is whole. the CPU is the CPU
time of the process in each second between two samples (100 is one core),
read with `proc_pidinfo` with no child process; "n/a" means no sample.
other systems than macOS have no reader yet: each sample is an error.

### run 2

`report.md` has the settings, the flags of `tnomd`, and a table of steps:
append median, p99, and max; wake time (from the append reply to the
`watch` answer on another connection); refused share; late appends; CPU,
memory, and files of `tnomd` and of the driver. each step has a mark:

- `ok`: the step is within the limits.
- `over`: the append p99 is over 1 s, or over 1 % of the appends are
  refused. this is the limit of the server. the run stops here.
- `pool limit`: the appends fell behind the plan (over 1 % of them started
  over 100 ms late, or under 99 % of the plan was sent). the step does not
  count. each append connection waits for its answer, so the cause is a
  pool that is too small for the rate or a server that answers slowly;
  raise `--appenders` to tell them apart. the append time also depends on
  the size of the pool: a larger pool puts more appends in the server at
  one time.
- `driver limit`: a worker thread of the driver was busy over 80 % of the
  step, or its event loop was late over 100 ms. the driver is the limit,
  not the server. raise `--threads` or run less. the run stops here.
- `invalid: the machine slept`: the clocks jumped. repeat the run.

two lines at the top of the report make a run unfit for capacity numbers:

- `partial run`: fewer connections opened than planned, or the limit of
  open files is lower than the run needs. the server was not loaded as
  planned. raise `ulimit -n` and run again.
- `invalid run`: the machine slept in the run, or the run had an error. the
  numbers are not valid. run it again.

a run that you stop with SIGINT or SIGTERM still writes the report; the
step that was cut stays in it.

## tests

unit tests run with `cargo test -q -p tnom-load`. the ignored tests start a
real `tnomd`; run them in release, one at a time:

```sh
cargo build --release -p tnom-load -p im-server
caffeinate -is cargo test -q --release -p tnom-load --bin tnom-load \
  NAME -- --ignored --nocapture
```

| name | what it shows | time |
| --- | --- | --- |
| `tnomd_starts` | the server starts and stops under the tool | seconds |
| `setup_makes_five_people` | setup of 5 people and 2 relays | 3 s |
| `two_clients_exchange_texts` | two clients, check of the result | 30 s |
| `a_short_run1` | run 1 with 5 people and 2 minutes | 5 min |
| `a_short_run2` | run 2 with 10 connections | 30 s |

two measurements are in
[`measure.rs`](../../crates/im-evidence/tests/measure.rs); they are
ignored, and they print their numbers:

```sh
caffeinate -is cargo test -q --release -p im-evidence --test measure \
  welcome_sizes -- --ignored --nocapture
MEASURE_MAX=200 caffeinate -is cargo test -q --release -p im-evidence \
  --test measure welcome_sizes -- --ignored --nocapture
caffeinate -is cargo test -q --release -p im-evidence --test measure \
  start_of_a_large_profile -- --ignored --nocapture
```

`welcome_sizes` adds members to one group and prints the size of the commit
and of the welcome. `MEASURE_MAX` is the highest number of members; with no
value it goes on until the add fails (at about 491 members, because of the
size limit of an envelope, and it takes 11 minutes).
`start_of_a_large_profile` opens a profile of 100 chats with 10 000 texts
each and prints the open time, the snapshot time, and the memory.

## links and references

- [design of the load tests](../../docs/superpowers/specs/2026-12-05-load-tests-design.md)
- [architecture](../../docs/architecture.md)
- [feature map](../../docs/features.md)
- [code map](../../docs/code-map.md)
