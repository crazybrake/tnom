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
10 s); 10 clients stopped with SIGKILL (5 of them at a send); the network
of 20 people cut for 60 s.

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
| `tnomd` CPU (100 = one core) | mean 69, peak 100 |
| `tnomd` resident memory | peak 84 MiB, mean 33 MiB |
| one client, resident memory | peak 79 MiB, mean 18 MiB |
| server database, WAL | 9.3 MiB, 4.0 MiB |
| refusals | 25 `Quota` on `append`, all in the setup |
| a client restart to its first new line | 1.1 to 2.6 s |
| a `tnomd` restart to the first receipt of the last client | 36.8 s and 41.1 s |

## run 2: the capacity of the server

`tnom-load run2`: a protocol driver (no MLS, no vault) opens one TLS
connection with a `watch` for each simulated person, and 256 connections
for appends; records of 1 KiB, one in ten of 16 KiB; steps of 60 s. the
append time is from the request to its answer on one connection; the
driver's own queue is counted apart ("late"), and a step whose driver fell
behind does not count ("pool limit").

### 1000 connections

| appends a second | append median | append p99 | wake p99 | `tnomd` CPU mean | result |
| ---: | ---: | ---: | ---: | ---: | --- |
| 20 | 3.1 ms | 99 ms | 841 ms | 10 | ok |
| 50 | 7.1 ms | 147 ms | 1.2 s | 34 | ok |
| 100 | 2.5 s | 20.6 s | 15.4 s | 95 | over; pool limit; 36 appends and 71 fetches with no answer |
| 50, with long requests | 3.4 s | 24.3 s | 25.8 s | 95 | over |

the long-request step: a loop reads one log of 15 MiB page by page while
the appends go on. in 60 s it read 35 pages and did not end; the appends
during it had a p99 of 24 s, because each request waits for the one lock of
the service.

### 10 000 connections

all 10 000 connections opened (setup 18.5 s).

| appends a second | append median | append p99 | wake p99 | result |
| ---: | ---: | ---: | ---: | --- |
| 10 | 4.1 ms | 1.9 s | 7.7 s | over (the first step, right after 10 000 `watch` requests) |
| 10, with long requests | 8.7 ms | 85 ms | 83 ms | ok; a full read of 15 MiB took 0.4 s |

the run stops at the first step that is over, so higher rates with 10 000
connections were not measured. the CPU and memory samples of this run are
zero: the sampler of the tool failed with 10 000 connections (a tool
defect, in the backlog).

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

a large profile (100 chats of 10 000 empty texts): `Client::open` with the
vault takes 2.0 s; the process holds 775 MiB after the open and 955 MiB
after the first snapshot.

## bottlenecks

1. the server is the ceiling, in one process: about 50 appends a second
   with 1000 watching connections, and less with 10 000; one core is busy
   at 5.4 texts a second of 100 real people. causes to check, in order: the
   one lock of the service, `stored_total()` (a full scan on each append
   and quota check), the work of each append for each waiting `watch` and
   the fetches that follow, and one fsync for each append.
2. a long request (a full read of a large log, the statistics write) holds
   the lock and delays each other request by seconds under load.
3. a server restart: the last client receives again after about 40 s (the
   pause of a watcher that reconnects grows to 60 s).
4. a group that grows fast reaches the rate of its log (300 records a
   minute): each join makes records of each member.
5. groups stop at 344 members by code and 491 by any add, not at 1000; the
   joiner past 344 is not told.
6. a large profile takes about 1 GiB of memory and 2 s to open.
7. the median time from a send to a receipt is 0.76 s on one machine,
   mostly server time.

## what this means for release 0.1

release 0.1 (the owner and a few friends) is far under each limit, and run
1 found no loss, no copy, and no damage under crashes. the numbers above
are for the releases with thousands of people: the server work of
bottlenecks 1 and 2 comes first, before more servers (each profile can
already use more than one server, one chat on one server).
