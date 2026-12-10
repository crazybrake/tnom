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
   member (up to `MAX_DEVICES`). README.md says so with no condition.
2. a welcome that is too large for its record carries no tree: the tree
   goes to the joiner as an encrypted object on the server.
3. an add that the group cannot take (the member limit, or a commit over
   `MAX_ENVELOPE`) stops before the commit goes out. the joiner gets a
   clear refusal, and the person who adds sees why.
4. after a restart of `tnomd`, each client receives again within a few
   seconds (target: under 10 s from the moment the server listens).
5. `tnomd --setup` with no terminal says what it made, and the server does
   not end with "Server failed".

## non-goals

- the throughput of the server: the one lock of `QueueService`, the fsync
  of each append, `stored_total()`, the work of `watch`. they stay in the
  [backlog](../../backlog.md), "load test findings".
- a smaller commit: the commit grows with each leaf (about 93 bytes),
  probably because the adds blank the paths of the tree; updates of the
  paths can fix it later.
- one leaf for each person instead of one for each device.
- the test harness items (a warm-up step, the time of a client kill), and
  the memory of a large profile.

## anti-goals

- a joiner that waits with no end. today a welcome over `MAX_ANSWER` is
  found after the commit merged (`client/group.rs`, `GroupTooLarge`): the
  joiner is a leaf of the tree, but gets no welcome.
- a tree on the server that the server can read: the tree holds the
  credential of each device, so it tells who is in the group.
- frames of megabytes: the memory of the server is `--max-connections`
  times `MAX_FRAME`.

## constraints

- release 0.1 is not out: no released client or server holds the old
  welcome form or the old frame limits, so a change needs no version step.
  the server and all clients (terminal, macOS, iOS) change at one time; the
  owner updates the server first.
- the server reads a whole frame into memory: the worst case is
  `--max-connections` times `MAX_FRAME`.
- the stored samples of `samples/0.1.0-pre` must still open.
- groups that exist now were made with `use_ratchet_tree_extension(true)`
  in their stored MLS configuration.

## the numbers

measured on 2026-12-10 ([load.md](../../load.md), "measurements"): a leaf
costs about 358 bytes in the welcome once the members commit, and a commit
grows about 93 bytes for each leaf. for 300 members with 5 devices (1492
leaves): a welcome of about 535 KB with the tree, a commit of about 140 KB.
with no tree, the welcome holds the group secrets and the group info with
the group extension (about 137 bytes for each member): about 45 KB.

## approaches

- A. frames of 2 MiB, so that a welcome with the tree fits: rejected, the
  worst memory of the server is 20 GiB at 10 000 connections, and each add
  sends half a megabyte in one record.
- B. a limit of 300 members and of about 450 devices, with the frames of
  this design: works, but README.md needs two numbers, and a person with
  more devices meets a limit that has no reason for the person.
- C. the tree out of the welcome when the welcome is too large, as an
  encrypted object on the server: picked. MLS lets the joiner take the tree
  from any source, because the joiner checks it against the tree hash in
  the signed group info. a member gets only the small welcome; the tree is
  data that the joiner needs once.

## design

### 1. limits

| limit | now | new |
| --- | --- | --- |
| `MAX_ENVELOPE` | 128 KiB | 256 KiB (the commit of 300 x 5) |
| `MAX_FRAME` | 256 KiB | 512 KiB |
| `MAX_ANSWER` | 90 KiB | 180 KiB (its frame in base64 fits `MAX_ENVELOPE`, as now) |
| `MAX_MEMBERS` (one constant in `group/rules.rs`) | 1000 | 300 |

### 2. the tree out of the welcome

the committer makes the welcome with no ratchet tree extension. if the
welcome with the tree fits its record (`MAX_ANSWER` for a join box answer,
`MAX_ENVELOPE` for a log record or a self group record), the welcome goes
as today, with the tree in it: a small group needs no object (builder's
call: make the welcome twice, or the tree size from the export, to decide).

else:

- at the merge of its own commit, the committer exports the tree of the new
  epoch (`export_ratchet_tree`) and keeps it with the welcome until the
  welcome goes out.
- it encrypts the tree with a new random key of 32 bytes (XChaCha20-
  Poly1305, as the parts of a history move, `history_move.rs` `seal_part`)
  and appends it in parts to a new transfer log on the server of the group
  (`LogKind::Transfer`, `objects.rs`: no record dropped, 7 days of life).
- the welcome record gets a new form (a new magic): the sequence and the
  chain point as today, the transfer log, its read token, the key, the
  count of parts, the SHA-256 of the encrypted parts, then the welcome. the
  welcome record is encrypted as today, so only the joiner reads the key.
- the joiner reads the parts, checks the hash, decrypts, and gives the tree
  to `into_staged_welcome`; openmls checks it against the tree hash of the
  signed group info. a tree that fails any check ends the join with a
  problem, as a bad welcome does.
- each join path uses it: a join by a code, an approval, an invitation, an
  add of an own device to a group (the self group record).
- a server with no `transfer-v1`: a welcome too large for its record is
  refused as in part 3.
- the groups that exist now: their stored join configuration asks for the
  tree in the welcome. the builder sets the configuration of a loaded group
  to the new one (openmls `set_configuration`), or shows why it is not
  needed.

### 3. the check before the commit

each add of a person and each add of a device checks, before the commit
goes to the log:

- the member count after the add is at most 300;
- the commit fits `MAX_ENVELOPE`; the welcome with no tree fits its record.

if a check fails, the commit does not go out: the pending MLS commit is
cleared, and the group state does not change. then:

- the joiner by a code gets an answer that refuses, with the reason "the
  group is full". the joiner sees a problem with that text, not a wait.
- the member who adds sees "the group is full", in the terminal and the
  GUI.
- `Problem::GroupTooLarge` after the commit stays only as a guard.

the refusal gets a reason field with a default, so a refusal with no reason
reads as a plain refusal.

### 4. reconnect after a server restart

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

### 5. `tnomd --setup` with no terminal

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
reason, the welcome with the tree on the server),
[storage.md](../../storage.md) and [threat-model.md](../../threat-model.md)
(the encrypted tree object), [features.md](../../features.md),
[load.md](../../load.md) (the new measurements), and the
[backlog](../../backlog.md) (remove the done items of "load test
findings").

## tests

- `measure.rs` `welcome_sizes` (ignored, run by hand) with 2 and 5 devices
  for each member: the welcome with no tree, and the size of the tree.
- unit tests of the frame limits in `im-wire`; the group rules: 301 members
  are refused.
- `chat_crypto` tests: a join with the tree from outside the welcome; a
  changed tree is refused.
- end-to-end tests in `im-evidence`: a join by a code with the tree on the
  server (a test hook makes each welcome take the object path); the same
  for an own device; a broken or missing tree object ends the join with a
  problem; a full group refuses a joiner by a code, and the tree of the
  group does not change.
- a test of the reconnect: a stop of about 8 s and a restart give a receipt
  within 7 s.
- a test of `tnomd --setup` with no terminal: the text on standard error,
  no secret in the output.

## left to the builder

the form of the new welcome record, the size of a tree part, how the size
check decides between the two welcome forms, and how the joiner reads the
transfer log (with the read token, on the gateway of the group).
