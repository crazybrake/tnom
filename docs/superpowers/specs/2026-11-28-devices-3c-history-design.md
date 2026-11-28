# devices stage 3c: history and saved messages

## status

design for release 0.1, stage 3c of the
[multi-device design](2026-11-10-multi-device-design.md). branch
`feat/devices-3c`, on top of `feat/devices-3b`. it replaces the "history
transfer" part of section 8 of that design: there the history went through
the self group log, which keeps at most 64 MiB and drops its oldest
records.

## intent

a new own device shows the whole history of each chat, not only the
messages after its link. the person also gets "saved messages": a chat with
only the person, the same on each own device.

today each device has only the messages after its join, and a moved chat
starts with the line "Earlier messages are on your other devices".

## goals

- a new own device gets the whole history of each chat that it receives,
  with no size limit of the history itself.
- the old device can send the history and go offline; the new device takes
  it when it is ready.
- the history of each chat is out of the single state record of the
  profile, so that a long history does not fill the profile.
- saved messages: the person writes notes to self; each own device shows
  them.
- the server work for large objects is a module of its own in `tnomd`, so
  that files and pictures can use it later.

## non-goals

- files and pictures: a later stage. it will use the same server module.
- a separate server process for large objects. `tnomd` holds the module;
  `hello` names where it is, so a later split changes no client.
- a merge of the histories of several old devices. one device sends.
- the history of a chat that the person deleted, and messages that a person
  deleted: they do not move.

## anti-goals

- a transfer that loses messages in silence: the new device shows each chat
  as complete, or says that its history is still coming or failed.
- a message twice in a chat after the transfer.
- a key of the transfer or the text of a message that the server can read.
- a profile that stops working because its history is large.

## constraints

- server limits of a normal log: 64 MiB for each log (the oldest records go
  first), 300 appends and 16 MiB in each minute, 14 days of retention, 8
  GiB in total (`crates/im-server/src/lib.rs`).
- the client state is one encrypted JSON record of at most 16 MiB
  (`MAX_STATE`); today it holds the history of each chat
  (`Chat::messages`). a larger state gives `ProfileFull`.
- a record is at most `MAX_ENVELOPE` (128 KiB) on the wire.
- from release 0.1 each new version keeps the data of the version before it
  ([release](../../release.md), "scope"). the history table comes now,
  before 0.1, so that no later migration of released profiles is needed.
- a new server works with each older client of 0.1.x: the transfer is a new
  feature in `hello`, and an old client never uses it.
- "waits and locks" ([coding style](../../rules/code.md)): the transfer
  runs in the worker, not on the UI thread.
- each part updates the agent documentation with its code: the navigation
  table of [`AGENTS.md`](../../../AGENTS.md) (the history store, the
  transfer, the server module of large objects, saved messages),
  [`docs/code-map.md`](../../code-map.md), and
  [`docs/features.md`](../../features.md).

## approaches

1. the history through the self group log, in windows with acks. no new
   server work, but each own device downloads and decrypts the history of
   the others, and both devices must be online for the whole transfer.
2. a one-time transfer log on the normal server limits, in windows with
   acks. only the new device reads it, but both devices must still be
   online together, and 1 GiB takes about an hour.
3. **picked:** a new kind of log for large objects, a transfer log: the
   server refuses an append when it is full and drops nothing, its limits
   are larger and set by the operator, and it lives a short time. the old
   device uploads the whole history, the new device downloads it when it is
   ready, then deletes the log. the module also serves files later.

a separate service for large objects was considered and set aside for 0.1:
a second process, endpoint, and pin is too much for a small circle on one
host. `hello` names the place of the module, so it can move later.

## design

### part 1: the history out of the state record

- the vault gets a table of history entries: one row for each entry of a
  chat, keyed by the chat and the place of the entry in the chat, with the
  entry (the `History` JSON) encrypted as the other vault data. the state
  record keeps the chat without its `messages`.
- the load of an older state moves the messages of each chat into the table
  in the same transaction, and the next save writes the state with no
  messages. the migration is tested on a stored state of before the change.
- the code that reads and changes `messages` uses the table through one
  module, so that a pass reads only the entries that it needs (the unread
  count and the last entries of a chat, the entry of one log `seq`).
- the snapshot for the screens keeps its form: the same `MessageView` list.
  it may show only the last entries of a chat and load more on scroll; the
  builder decides the window.

### part 2: the transfer log on the server

- `CreateLog` gets an optional `kind`: `chat` (the default, as today) or
  `transfer`. a transfer log needs the feature `transfer-v1` in `hello`,
  and costs one chat token, as each new log.
- a transfer log drops no record. an append over its limit gets `Quota`;
  the sender waits and tries again.
- limits of a transfer log, operator settings of `tnomd` with defaults:
  `--transfer-log-bytes` 2 GiB for each log, and `--transfer-rate` 64 MiB
  in each minute. a transfer log has no limit of 300 appends in each minute
  and no 16 MiB limit of a normal log: the byte rate alone limits it (with
  parts of 120 KiB that is about 550 appends in each minute). a transfer
  log counts in the total limit of the server; the total limit gets its own
  setting, `--total-bytes`, default 8 GiB as today.
- the server removes a transfer log 7 days after its creation, also when
  nobody read it (a hard limit, so that the disk does not fill). the
  retention of 14 days, the drop of old records (`evict_for`), and the idle
  limit of a normal log (`IDLE_LOG`) do not apply to it. a new device that
  comes after the removal gets the failed line, and "Get older messages"
  starts a new transfer.
- the reader deletes the log at the end (`DeleteLog`, exists).
- the code is a module of its own in `im-server` (large objects), with its
  own limits; the log service only routes to it.
- the place of the module: `Reply::Hello` refuses unknown fields
  (`deny_unknown_fields` in `crates/im-wire/src/lib.rs`), so a new field
  there breaks an old client. the server tells the feature `transfer-v1` in
  `features`, and a client that knows it asks a new operation (`Objects`)
  for the endpoint of large objects; none means the same endpoint. an old
  client never asks it. a later split of the module into its own process
  changes only this reply.
- `docs/protocol.md`, `docs/server-service.md`, and `README.md` give each
  new setting with its default and an example.

### part 3: the transfer

- the primary sends the history. it starts when it adds a new device to the
  chats (after the offers of stage 2), and once after the update for each
  own device of before 3c whose chats have the moved line.
- the primary makes a transfer log, and a random 32-byte key. a new self
  event `history` goes to the new device: `to`, the log with its read and
  manage tokens, the key, and the list of chats with the count of entries
  of each. the event is sealed in the self group, as each self event.
- the primary appends parts to the transfer log: each part is a list of
  entries of one chat (`gid` and the `History` entries in order, the oldest
  first), at most 120 KiB, encrypted with XChaCha20-Poly1305 under the key,
  with the part number in the associated data. the last part says that the
  transfer ends.
- what goes: each entry of the chat that is not deleted, text and event
  lines, with its log `seq`, time, sender, and delivery state. the local
  lines of this device (the moved line, newer-version lines) do not go.
- the new device fetches the parts when it is ready, decrypts them, and
  puts each entry before its own first entry of that chat. an entry with a
  `seq` or an ID that the chat already has is skipped, so no message is
  there twice. at the end it removes the moved line and deletes the log.
- the read marker comes from stage 3b, so the moved history shows as read
  up to the marker.
- a part that does not decrypt, or a log that is gone (expired), ends the
  transfer: the chat shows "Older messages could not be moved", and the
  person can ask again from the Devices window ("Get older messages").
- the primary waits on `Quota` and goes on at the next sync. a primary that
  is offline sends later; the new device shows "Older messages are coming
  from DEVICE".

### part 4: saved messages

- the self group is the saved messages chat of the person. a text there is
  a self event `text` with the same fields as a chat text. each own device
  stores it in the history table of a local chat "Saved messages".
- the chat shows at the top of the chat list in the terminal and the GUI,
  with no peer, no verification, and no Info of members. a profile with no
  self group makes it at the first note, as the link does today.
- delete of a note goes to the other own devices (a self event, the record
  token of the note).
- the history transfer carries the saved messages too.

### screens

- the chat list: "Saved messages" first.
- a chat with history on the way: the line "Older messages are coming from
  DEVICE" at the top, then the history in place when it comes.
- a failed transfer: "Older messages could not be moved", and in the
  Devices window "Get older messages".
- the terminal: the same lines; `/saved` opens saved messages.

### threat model

- the server sees the total size of the history of the person and the time
  of the transfer. it reads nothing: the parts are encrypted with a key
  that goes only in the self group.
- a stolen linked device that is not removed yet gets the whole history.
  the link needs the 6-digit compare, so the risk grows little; the
  document names it, as section 8 of the multi-device design says.
- a transfer log is a new place where a large amount of ciphertext lives
  for up to 7 days; the reader deletes it at the end.
- saved messages are visible to each own device and to no one else.

### tests

- part 1: the migration of a stored state with history into the table; a
  pass of a chat with a long history reads only what it needs
  (`sync_cost.rs`); `ProfileFull` does not come from a long history.
- part 2: an append over the limit of a transfer log gets `Quota` and drops
  nothing; a normal log keeps its old rules; the settings and their
  defaults; `hello` names the feature.
- part 3: a new device gets the whole history of a direct chat and of a
  group, in order, with no message twice; a history over 64 MiB moves (with
  a small limit set by a test); the old device goes offline after the
  upload and the new device still gets it; an expired log shows the failed
  line; an own device of before 3c gets the history once after the update.
- part 4: a note on one device shows on the other; a delete of a note goes
  to both; a new device gets the saved messages.

## left to the builder

- the table schema and its index, and the window of entries in a snapshot.
- the form of the parts and of the `history` event, within the limits
  above.
- the names of the new fields, events, and settings, within the forms
  above.
- the order of the plan parts; part 1 comes first.
