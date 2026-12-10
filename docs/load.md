# load tests: results

## status

results of the load tests of release 0.1 (2026-12-05), made with
`tnom-load` ([tools/load/README.md](../tools/load/README.md)) at commit
`5964d53` on branch `feat/load-tests`. the design is
[the load test design](superpowers/specs/2026-12-05-load-tests-design.md).
each bottleneck below has a backlog item in [backlog.md](backlog.md),
section "load test findings".

## machine

Apple M1, 8 cores, 16 GiB, macOS 26.7.3, SSD; `tnomd` and all clients on
one machine over 127.0.0.1; release build; `caffeinate -is` on power.

## run 1: 100 real clients with crashes

`tnom-load run1 --people 100 --minutes 20 --seed 1`: 100 full clients
(vault, MLS, the `im-app` worker), each in its own process; direct chats, 4
groups of 10, 2 groups of 50; each person sends a text each 10 to 30 s,
with bursts each 5 minutes.

crashes on the way: `tnomd` stopped with SIGKILL two times (restart after
10 s); 10 clients stopped with SIGKILL; the network of 20 people cut for 60
s. the timetable put 5 of the client kills 0 to 50 ms after a planned send,
but only 1 of these 5 clients wrote a "sent" line in the 200 ms before its
kill: the kills tested a send in the worker one time, not five times.

**verdict: pass.** each of 6471 texts reached each member once and in order
(79 115 receipts); each vault and the server database pass
`integrity_check`; no text of the run is in a log; each client quit in
time.

| number | value |
| --- | --- |
| setup of 100 people and their chats | 276 s (25 waits on the log rate, 44 reconnects) |
| texts a second, all people | 5.4 |
| send to receipt, outside crash windows | median 756 ms, p99 2.5 s, max 3.6 s |
| send to receipt, all, with crash delays | median 771 ms, p99 30.3 s, max 63.8 s |
| `tnomd` CPU (100 = one core) | mean 69 (0.7 core), peak 100 (one core) |
| `tnomd` resident memory | peak 84 MiB, mean 33 MiB |
| a client, resident memory (3 sampled clients) | peak 79 to 80 MiB, mean 18 MiB |
| server database, WAL | 9.3 MiB, 4.0 MiB |
| refusals | 25 `Quota` on `append`, all in the setup |
| a client restart to its first new line | 1.1 to 2.6 s |
| a `tnomd` restart to the first receipt of the last client | 36.8 s and 41.1 s |

the CPU numbers of run 1 and run 2 are the `%cpu` of `ps`, sampled each
second. on macOS this is a decaying average, so a short peak shows low. the
tool now reads the CPU time of each second from `proc_pidinfo`; the next
runs give these numbers.

## run 2: the capacity of the server

`tnom-load run2`: a protocol driver (no MLS, no vault) opens one TLS
connection with a `watch` for each simulated person, and 256 connections
for appends; records of 1 KiB, one in ten of 16 KiB; steps of 60 s. the
append time is from the request to its answer on one connection. an append
that started over 100 ms after its planned time is "late". a step with over
1 % late appends, or under 99 % of the plan sent, is a "pool limit" and
does not count: the pool of append connections fell behind the plan. each
append connection waits for its answer, so a slow server also makes a pool
limit, not only a small pool.

### 1000 connections

| appends a second | append median | append p99 | wake p99 | `tnomd` CPU mean | result |
| ---: | ---: | ---: | ---: | ---: | --- |
| 20 | 3.1 ms | 99 ms | 841 ms | 10 | ok |
| 50 | 7.1 ms | 147 ms | 1.2 s | 34 | ok |
| 100 | 2.5 s | 20.6 s | 15.4 s | 95 | over; pool limit; 36 appends and 71 fetches with no answer |
| 50, with long requests | 3.4 s | 24.3 s | 25.8 s | 95 | over; pool limit; 18 appends and 52 fetches with no answer |

at 100 appends a second the server still completed 99.4 appends a second,
at a mean of 95 % of one core, but the append p99 was 20.6 s. so "about 50
appends a second" is a limit of the latency with 256 appends in flight, not
a limit of the throughput. the size of the pool changes the latency: two
short runs of 10 to 15 s at 200 appends a second, made while the tool was
built, gave an append p99 of 3.2 s with 256 append connections, and of 228
ms with 8 (the run with 8 fell behind the plan: 192.9 sent a second). so
most of the append time under load is probably a wait in the queue for the
one lock of the service, not the work of one append. to measure: the time
in the lock and the time in the queue of each append.

the long-request step does not show the effect of a long request. it came
after the overloaded step of 100 a second and a fill of 60 s, and the
server was still saturated: `tnomd` at 94.9 % of one core (34.2 % in the
plain step of 50 a second), and the appends with no long read running
("other") had a median of 4.1 s and a p99 of 12.3 s. in 60 s the loop read
35 pages of the log of 15 MiB and did not end. that a long request holds
the lock and delays the other requests is a hypothesis to measure, not a
finding. at 10 000 connections (below), the appends during full reads had a
p99 of 85 ms.

### 10 000 connections

all 10 000 connections opened (setup 18.5 s).

| appends a second | append median | append p99 | wake p99 | result |
| ---: | ---: | ---: | ---: | --- |
| 10 | 4.1 ms | 1.9 s | 7.7 s | over (the first step, right after 10 000 `watch` requests) |
| 10, with long requests | 8.7 ms | 85 ms | 83 ms | ok |

the only step that was over is the first one. it started right after the 10
000 `watch` requests, with no warm-up step, so its p99 is probably work of
the start, not of the appends: the next step at the same rate, with long
reads, was ok. in that step 41 full reads of the log of 15 MiB had a median
of 1270 ms and a max of 3763 ms, and the appends during them had a p99 of
85 ms. the run stops at the first step that is over, so the limit of the
server with 10 000 connections was not measured. the CPU and memory samples
of this run are zero: the sampler of the tool failed with 10 000 open
connections (`ps` did not start). the tool now reads the numbers with no
child process.

a second run with the new sampler (same steps, same result: the first step
of 10 a second over with an append p99 of 2.2 s, the step with long reads
ok with a p99 of 108 ms) gave the numbers of the server with 10 000
connections: `tnomd` used 224 MiB of resident memory at most (154 MiB in
the second step), and a mean CPU of 0.35 core in the first step and 1.0
core in the step with long reads (from `proc_pidinfo`, not comparable with
the `ps` numbers of run 1). the driver used 228 MiB.

## measurements

group welcome and commit size (join by a one-time code, in-process
fixture):

| members | commit (bytes) | welcome (bytes) |
| ---: | ---: | ---: |
| 2 | 1118 | 1262 |
| 10 | 2321 | 3578 |
| 50 | 7871 | 14 274 |
| 200 | 28 495 | 54 018 |
| 343 | 48 127 | 91 842 |
| 344 | 48 264 | 92 106 |
| 491 | 68 405 | not sent |

the commit grows about 137 bytes and the welcome about 264 bytes for each
member. a join by code stops at 344 members: the welcome of the 345th is
over `MAX_ANSWER` (92 160), the group gets `GroupTooLarge`, and the joiner
stays waiting. any add stops at 491 members: the welcome is over
`MAX_ENVELOPE` (131 072). `MAX_MEMBERS` (1000) cannot be reached.

group welcome and commit size with more devices for each member (each
member links its own devices before the join, and each add of a device is a
commit of the member; 2026-12-10, release build):
`MEASURE_DEVICES=D MEASURE_MAX=40 cargo test -q --release -p im-evidence --test measure welcome_sizes -- --ignored --nocapture`.

| devices of a member | members | leaves | commit (bytes) | welcome (bytes) |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 20 | 20 | 3726 | 6286 |
| 1 | 40 | 40 | 6501 | 11 634 |
| 2 | 20 | 38 | 5239 | 13 231 |
| 2 | 40 | 78 | 9654 | 26 207 |
| 5 | 20 | 92 | 9702 | 33 881 |
| 5 | 40 | 192 | 19 039 | 69 709 |

with 5 devices, each member adds about 1791 bytes to the welcome (about 358
for each leaf) and 467 to the commit. the cost of a leaf grows when the
members commit (a device add, a rename): each commit fills the parent nodes
of its path in the tree, and the welcome carries them. with 1 device and
only adds by the owner (the table above) a leaf costs about 267 bytes; with
the commits of the members it is near 358.

for 300 members with 5 devices (1492 leaves) the fit gives a welcome of
about 535 KB (about 715 KB in base64) and a commit of about 140 KB. even
300 members with one device each, with the commits of the members, give a
welcome of about 108 KB, over `MAX_ANSWER` (92 160).

the same run with the tree out of each welcome (`MEASURE_TREE_APART=1`, a
test switch that sends each tree apart; 5 devices; 2026-12-10, release
build). the tree goes as sealed parts in a transfer log (protocol.md, "the
tree of a large group"):

| members | leaves | commit (bytes) | welcome (bytes) | tree part (bytes) | add time |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 10 | 42 | 5017 | 1357 | 14 733 | 64 ms |
| 20 | 92 | 9702 | 1907 | 32 133 | 117 ms |
| 40 | 192 | 19 039 | 3007 | 66 861 | 281 ms |

the welcome with no tree grows about 11 bytes for each leaf, and the tree
about 348. for 300 members with 5 devices (1492 leaves) that gives a
welcome of about 17 KB, far under `MAX_ANSWER` (184 320), and a tree of
about 520 KB in 3 parts. the commit (about 140 KB) fits a record
(`MAX_ENVELOPE`, 262 144). a group over 300 members, or an add whose commit
or welcome does not fit, is refused before its commit with "This group is
full".

a large profile (100 chats of 10 000 empty texts): `Client::open` with the
vault takes 2.0 s; the process holds 775 MiB after the open and 955 MiB
after the first snapshot. the 775 MiB include 279 MiB that the build of the
profile left in the same process, so the open itself adds about 500 MiB.

## bottlenecks

1. the server is the limit, in one process: with 1000 watching connections,
   50 appends a second have a p99 of 147 ms, and 100 a second have a p99 of
   20.6 s, while the server still completes 99.4 a second. this is a limit
   of the latency with 256 appends in flight; the time is probably a wait
   in the queue for the one lock. with 100 real people at 5.4 texts a
   second, `tnomd` used a mean of 0.7 core, with peaks at one core. the
   limit with 10 000 connections was not measured. causes to measure, in
   order: the one lock of the service, `stored_total()` (a full scan on
   each append and quota check), the work of each append for each waiting
   `watch` and the fetches that follow, and one fsync for each append.
2. a long request (a full read of a large log, the statistics write)
   probably holds the lock and delays the other requests under load. run 2
   did not show it: to measure with a server that is not saturated.
3. a server restart: the last client receives again after about 40 s. most
   of it is the measure: it waits for the first text that reaches each
   client after the restart, and each person sends each 10 to 30 s. a
   client that knows the server polls each second while its watcher waits,
   and hears news within a second
   (`a_server_back_after_eight_seconds_delivers_within_seven`; a run of it
   with the server down 20 s gave 133 ms). a client that started while the
   server was down waited up to 60 s; the pauses now stop at 5 s, with a
   random part, and it reaches the server within 6 s
   (`a_worker_that_starts_with_the_server_down_reaches_it_within_seven`).
4. a group that grows fast reaches the rate of its log (300 records a
   minute): each join makes records of each member.
5. groups stopped at 344 members by code and 491 by any add, not at 1000;
   the joiner past 344 was not told. fixed: a group has at most 300
   members, the tree of a large welcome goes apart in a transfer log, and
   an add that does not fit is refused before its commit with "This group
   is full" for the joiner and the group (see the sizes above).
6. a large profile takes about 1 GiB of memory and 2 s to open.
7. the median time from a send to a receipt is 0.76 s on one machine. the
   cause is not measured: the append median at low rates is 3 to 7 ms, so
   the time is more likely in the `watch` and fetch path or in the client.

## what this means for release 0.1

release 0.1 (the owner and a few friends) is far under each limit, and run
1 found no loss, no copy, and no damage under crashes. the numbers above
are for the releases with thousands of people. the fixes for 0.1 are done:
the group limit and its line (5), the reconnect pauses (3), and
`tnomd --setup` with no terminal. the server work of bottleneck 1, and the
measurement of bottleneck 2, come first, before more servers (each profile
can already use more than one server, one chat on one server).
