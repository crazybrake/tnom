# fixes from the load tests: design

## intent

the load tests of 2026-12-05 ([load.md](../../load.md)) found no loss, no
copy, and no damage, and release 0.1 (the owner and a few friends) is far
under each limit of throughput. they found limits and failures that a
person or the operator does not see. the goal of this stage: no limit and
no failure that the load tests found passes with no message for a person or
for the operator, and a normal action of the operator (a restart or an
update of `tnomd`) leaves no client without news for more than a few
seconds.

## goals

1. a group has at most 300 members, with any number of devices of each
   member (up to `MAX_DEVICES`). README.md says so.
2. an add that the group cannot take (the member limit, or a welcome over
   the limit of its target) stops before the commit goes out. the joiner
   gets a clear refusal, and the person who adds sees why.
3. after a restart of `tnomd`, each client receives again within a few
   seconds (target: under 10 s from the moment the server listens).
4. `tnomd --setup` with no terminal says what it made, and the server does
   not end with "Server failed".

## non-goals

- the throughput of the server: the one lock of `QueueService`, the fsync
  of each append, `stored_total()`, the work of `watch`. they stay in the
  [backlog](../../backlog.md), "load test findings".
- the tree of a group out of the welcome (a large object): the way to
  groups larger than 300; later.
- a smaller group state in each commit (the member list in the group
  extension).
- the test harness items (a warm-up step, the time of a client kill), and
  the memory of a large profile.

## anti-goals

- a joiner that waits with no end. today a welcome over `MAX_ANSWER` is
  found after the commit merged (`client/group.rs`, `GroupTooLarge`): the
  joiner is a leaf of the tree, but gets no welcome.
- a limit in README.md that is true only for people with one device.

## constraints

- release 0.1 is not out: no released client or server holds the old frame
  limits, so a change of `MAX_FRAME`, `MAX_ENVELOPE`, and `MAX_ANSWER`
  needs no version step. the server and all clients (terminal, macOS, iOS)
  take the new values at one time; a server of the owner with the old
  values refuses the larger frames, so the owner updates the server first.
- the server reads a whole frame into memory: the worst case is
  `--max-connections` times `MAX_FRAME`.
- the stored samples of `samples/0.1.0-pre` must still open (no change of a
  stored form is planned).

## approaches

for the group limit:

- A. a limit of 300 members and an early check of the welcome size; with
  many devices a group fills earlier, with a clear message.
- B. a limit of about 150 members and the early check: the number holds for
  about 3 devices for each member.
- C. the tree out of the welcome, through the large objects of the server:
  300 members with 5 devices each, but a new way to join in the protocol.
- picked: A, with larger frame limits, so that 300 members with 5 devices
  each fit. the change costs little before the release, and C stays open
  for larger groups.

for the restart: a lower top pause of the reconnect (with jitter), not a
signal of the server (a server that is down cannot send one).

for `--setup` with no terminal: go on and say what was made, not stop
before the profile is made: a setup by a script (a container, systemd) must
work, and the client start uses vouchers, not the enrollment secret.

## design

### 1. group size

measure first. extend `welcome_sizes` in
`crates/im-evidence/tests/measure.rs` with groups whose members have 2 and
5 devices, and record the bytes of the welcome and of the commit for each
person and for each device in [load.md](../../load.md). the estimate of the
talk was about 137 bytes for each member (the group extension) and 127 for
each device (a leaf of the tree): 300 members with 5 devices give a welcome
of about 230 KB, about 310 KB in base64.

then set the limits from the numbers, with a margin of at least 10 %:

| limit | now | target (to set from the measure) |
| --- | --- | --- |
| `MAX_ENVELOPE` | 128 KiB | 256 KiB |
| `MAX_ANSWER` | 90 KiB | so that its frame in base64 fits `MAX_FRAME` |
| `MAX_FRAME` | 256 KiB | 512 KiB |
| `MAX_MEMBERS` (`group/rules.rs`, `group/extension.rs`) | 1000 | 300 |

the existing unit test that an `Answer` frame of `MAX_ANSWER` fits
`MAX_ENVELOPE` after base64 stays and follows the new values. one constant
of the member limit is better than two (builder's call where it lives).

### 2. the check before the commit

each add of a person (a join by a code, an approval of an ask, an
invitation) and each add of a device of a member checks, before the commit
goes to the log:

- the member count after the add is at most 300;
- the welcome fits its target: `MAX_ANSWER` for a join box answer,
  `MAX_ENVELOPE` for a log record.

if a check fails, the commit does not go out: the pending MLS commit is
cleared, and the group state does not change. then:

- the joiner by a code gets an answer that refuses, with the reason "the
  group is full". the joiner sees a problem with that text, not a wait.
- the member who adds (the owner, a manager, or an own device that links)
  sees "the group is full: N members" (or the device count, when the
  welcome is the limit), in the terminal and the GUI.
- `Problem::GroupTooLarge` after the commit stays only as a guard, if it
  can still happen; the builder checks whether it can.

the form of the refusal on the wire (a new reason in the answer, or an
existing refusal) is the builder's call; an older client that gets an
unknown reason shows a general refusal.

### 3. reconnect after a server restart

today two pauses double up to 60 s: the watcher of a server (`MAX_BACKOFF`,
`crates/im-app/src/watcher.rs`) and the sync pass of a server that is down
(`down`, `crates/im-app/src/worker.rs`). the run of 2026-12-05 measured
36.8 s and 41.1 s from the restart to the first receipt of the last client.

- first, a test that stops a server for about 10 s, starts it again, and
  measures the time to the next receipt; it shows which pause is the cause.
- then the top pause of both goes down to 5 s, with a random part (jitter)
  of up to 20 % of the pause, so that many clients do not connect again at
  the same moment: at most 6 s of pause and one pass stay under the target
  of 10 s.
- the cost: a client of a server that stays down tries one connection each
  5 s, not each 60 s. a connection try is cheap; iOS in the background has
  its own rules and is out of this stage.

### 4. `tnomd --setup` with no terminal

today the profile, the TLS key, and the enrollment secret are made, then
`show_secret` cannot open `/dev/tty`, and the process ends with "Server
failed".

- with no terminal, `--setup` makes the profile, does not show the secret,
  and writes on standard error: the path of the profile, that the
  enrollment secret is not shown (no terminal), and that
  `tnomd --show-enrollment` on a terminal shows it. then the server starts
  as usual.
- the secret never goes to standard output, standard error, or a log.

## documents

README.md (the group limit, the reconnect, the setup with no terminal),
[architecture.md](../../architecture.md) (the limits table, the pauses),
[protocol.md](../../protocol.md) (the record and frame limits, the refusal
reason), [features.md](../../features.md), [load.md](../../load.md) (the
new measurements), and the [backlog](../../backlog.md) (remove the done
items of "load test findings").

## tests

- `measure.rs` `welcome_sizes` (ignored, run by hand) with 2 and 5 devices
  for each member.
- unit tests of the frame limits in `im-wire`.
- the group rules: 301 members are refused.
- an end-to-end test in `im-evidence`: a join by a code into a full group
  ends with a refusal for the joiner and a message for the owner, and the
  tree of the group does not change. the same for a device add.
- a test of the reconnect: a stop of about 10 s and a restart give a
  receipt within the target.
- a test of `tnomd --setup` with no terminal: exit code, the text on
  standard error, no secret in the output.

## left to the builder

the place of the member limit constant, the form of the refusal on the
wire, the exact values of the limits from the measure, and whether the size
check makes the welcome once or estimates it.
