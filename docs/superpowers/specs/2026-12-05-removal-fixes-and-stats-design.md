# removal fixes and server statistics

## status

design for release 0.1, step 1 of the order in
[release 0.1](../../release.md), "blockers". branch
`feat/removal-fixes-stats`, from `master`. a small change in two parts:
cheap fixes from the backlog of device removal, and statistics of the
server that an operator can read.

## intent

- the removal of a device and the return to a chat must not leave a device
  stuck with no sign: each state that the person cannot leave by waiting
  shows a line that says what to do.
- the statistics of `tnomd` answer the questions of an operator: how many
  chats, how much traffic, how many logs are in use, and how full the
  storage is. today the file has a day number (`"day": 20789`) and only the
  counters of the access tokens.

## goals

part 1, removal fixes (backlog, "device removal residuals, stage 2
follow-ups"):

1. `rotate` in `client/group.rs` drops a group change only when both
   `RotateTokens` requests get `Unauthorized`; any other error is tried
   again at the next pass (as `rotate_self` does).
1. an own `Tokens` record of the self log is never dropped: a final refusal
   that is not `Unauthorized` seals it again at the next pass, so that the
   other own devices get the new tokens. `tokens_unsent` stays set until it
   is in the log.
1. a profile problem when the self log stays closed to this device: after 3
   passes in a row in which a self log append got `Unauthorized` and no
   newer tokens came, the screens show "This device cannot write to the log
   of your devices. Another device may have taken it. Remove the devices
   that you do not trust." it goes away after the first good append.
1. a removal whose rotation lost the race (both manage tokens refused)
   shows "The removal of NAME did not go through. Try again." once, on the
   device that started it.
1. a chat that is lost for good (lost on the primary, or a return whose
   join failed) drops its waiting erases from the outbox, so that they do
   not wait for ever and fill the outbox.
1. the primary drops each `Transfer` of a device that is no longer listed.
1. the backlog item "`cargo build --workspace` builds the test hooks into
   the executables" is wrong and goes: `im-evidence` takes `im-core` with
   `test-hooks` as a dev-dependency, and with resolver 2 a normal build has
   no hooks (`cargo tree --workspace -e normal -i im-core` shows no
   features).

part 2, statistics (`stats.json`, `tnomd --stats`):

1. each daily row has `"date": "2026-12-02"`, not a day number. a file of
   before (with `day`) still reads.
1. new daily counters: `new_logs` (logs made that day) and `appends`
   (records appended that day).
1. new totals:
   - `chat_logs` and `transfer_logs`: live logs by kind. a chat log is a
     chat, the log of the own devices of a profile, or saved messages; the
     server cannot tell them apart.
   - `stored_records`: records kept now.
   - `active_logs_7d`, `active_logs_30d`: logs read or written in the last
     7 and 30 days (from `touched`, which moves at most once a day).
1. `tnomd --stats` names each number for a person, for example "records
   (messages, receipts, group events)", "chat logs (chats, own device logs,
   saved messages)", and shows dates.

## non-goals

- any number about a person: no counts of people, devices, or registrations
  per person. the server has no accounts, and the statistics stay totals.
- a count of messages: the server cannot tell a message from a receipt or a
  group event, so it counts records.
- the security residuals of removal (direct chat tokens, the manage token
  of a removed manager device, the names in a self group commit): step 3 of
  the order, each with its own short design.
- a new self log after a stolen device took it: a later stage.
- a text whose append got no reply, in a chat that became lost, is still
  marked failed (it can be in the log): stays in the backlog.

## approaches

- **chosen: counters in the existing `daily` table, totals by queries at
  each write of the file.** the table and the minute timer exist; two
  columns and a few `count(*)` queries cost nothing.
- totals from a scan of `records` at each write: set aside, a scan of a
  large store each minute costs I/O.
- a metrics endpoint (Prometheus): set aside, a new open port and a new
  dependency for one operator.

## storage

- the server database gets schema step 2 (`SERVER_SCHEMA` 2): two columns
  in `daily`, with a test on the stored samples (`samples.rs`), as
  [storage.md](../../storage.md) asks.
- the client state gets new fields with `#[serde(default)]` for the problem
  counters; no vault schema step.

## tests

the builder names the files. each line is a behaviour:

- a group rotation that gets `Unavailable` twice keeps the change and
  rotates at the next pass.
- an own `Tokens` record refused with a final code goes out again and the
  other devices get the tokens.
- three passes with `Unauthorized` and no newer tokens show the self log
  problem; a good append clears it.
- a lost removal race shows its line once on the remover.
- a chat lost on the primary drops its waiting erases.
- the primary drops the transfers of a removed device.
- the stats file has dates, the new counters and totals, and an old file
  with `day` reads; `tnomd --stats` prints the labels.
- the server sample of before step 2 opens and gets the new columns.

## documents

README.md (the statistics example and fields), docs/storage.md (schema step
2), docs/features.md, docs/backlog.md (the done items go, the wrong item
goes), docs/architecture.md if a sync step changes.
