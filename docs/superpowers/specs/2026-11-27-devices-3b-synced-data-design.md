# devices stage 3b: synced data

## status

design for release 0.1, stage 3b of the
[multi-device design](2026-11-10-multi-device-design.md). branch
`feat/devices-3b`. stage 3c (saved messages and history) comes after it.

## intent

a person with two or more linked devices sees the same own data on each
device. today each device keeps this data for itself, so a name that the
person gives to a peer on the laptop does not show on the second device,
and a chat that the person read on one device shows unread on the other.

the linked devices are one person. so the own data may leave a device, but
only to the other own devices, inside the self group.

## goals

each change on one own device reaches the other own devices:

- own names for peers: `aliases` of a chat (names that the person gives to
  members).
- own names of chats: `label` of a chat (not the group `title`, which the
  members share through MLS).
- verified marks: `verified` of a direct chat and `checked` of a group (the
  members whose code the person compared).
- read markers: the place in a chat up to which the person read.

a device that joins later (a new link) gets the current data of each chat
that it receives.

## non-goals

- `last_chat`: each device keeps its own. a change of the open chat on one
  device does not change the open chat on another device.
- drafts, settings (`code_warning`), and `gui.json`: they stay on their
  device.
- history and saved messages: stage 3c.
- a sync of data between different persons: the data goes only to own
  devices.

## anti-goals

- a second screen that changes by itself when the person works on the first
  one (an open chat, a scroll place).
- a read marker that moves back: a chat that the person read must not show
  unread again because of an old record.
- a verified mark for a key that this device does not see: a mark is good
  only for the exact pair of keys that the person compared.
- a self record for each message that the person reads.

## constraints

- the server drops old records of a log. a device that joins later does not
  see the old self records, so it needs a snapshot.
- an older device (stage 3a) in the self group skips a self record of an
  unknown kind (`transfer::receive`). so a mix of versions works: the old
  device does not get the data and does not break.
- each device has its own history, which starts at its join (until 3c). a
  number of a message in the local history is not the same message on
  another device. today the read marker is such a number (`read_count`).
- the rules of [coding style](../../rules/code.md), "waits and locks": the
  UI thread does not wait for the self group.

## approaches

1. events in the self group log, and a snapshot for a new device. each
   change is one small self record; the order of the log decides between
   two changes. a new device gets the data of a chat in the offer of that
   chat. **picked.** it is light for the frequent read markers and makes no
   MLS commit, so two devices never race for an epoch.
2. the data in the self group context (`im.self.v1`), as the device list.
   the state is always full, and a new device gets it with the welcome. but
   each change is an MLS commit, and the commits of two devices conflict on
   the epoch. a commit for each read is too heavy.
3. names and marks in the context, read markers in the log. two ways to
   sync for one kind of data; more code and no clear gain over 1.

## design

### the record

a new self event `data` (`SelfApp::Data`, `version: 1`) carries changes of
one chat:

- `gid`: the group ID of the chat.
- `aliases`: a list of `(member, name or null)`. null removes the alias.
- `label`: present means a change: a name, or null to remove it.
- `verified`: present means a change: `{own, peer, at}`, or null to remove
  it.
- `checked`: a list of `(member, at or null)`. null removes the mark.
- `read`: the log `seq` up to which the person read.

each field is optional; a record holds only what changed. the byte form
goes into [protocol.md](../../protocol.md), next to the other self events.

### send

- a change by the person (`set_alias`, the label setter, `verify`,
  `verify_member`) saves the change on this device at once and puts a
  `data` record into the self outbox in the same transaction. the self
  outbox goes out as today (`flush_self`).
- a read marker does not go for each `mark_read`. the device sends one
  `data` record with `read` for a chat when the marker grew and the person
  did nothing in that chat for 3 seconds, or when the person opens another
  chat, or when the client closes. the timer is in the worker, not in the
  UI thread.
- a profile with no other own device sends no `data` record.

### receive

- a device skips its own records, as for the other self events.
- the order: today `devices.rs` gives `transfer::receive` the bytes and the
  sender of a self record but not its `seq`. 3b passes the `seq` too, and
  the device keeps, for each key, the `seq` of the record that set it.
- names, labels, and marks: for each key (chat, field, member), the record
  that is later in the self log wins. the order of the log comes from the
  server, so no clock of a device decides.
- a read marker only grows: the device takes the larger of its own marker
  and the received `read`.
- a `verified` mark applies only when its `own` and `peer` are the current
  keys of the chat on this device. `own` is the root of the chat
  (`chat.own`), which is the same on each own device, not the leaf of the
  device (`chat.leaf`). a `checked` mark applies only when the member (its
  `MemberId`, which is its key) is in the group on this device. else the
  device drops the mark: the key changed, and the person must compare
  again.
- a record for a chat that this device does not have yet is kept until the
  chat comes (3a brings it), then applied. a record for a deleted chat is
  dropped.

### the read marker

`read_count` (a number in the local history) changes to `read_seq`: the log
`seq` of the last incoming record that the person read; 0 means that the
person read nothing in the chat. `first_unread` and `unread` count the
incoming messages that are no event line and have a `seq` larger than
`read_seq`. each such message has a `seq` (`sync.rs` sets it at receive);
an event line with no `seq` (`PeerLeft`) is not counted, as today.

the load of an older state computes `read_seq` from `read_count`, so that
the unread counts do not change at the update:

- `Some(n)`: the largest `seq` of the incoming messages among the first `n`
  of the history, or 0 when there is none.
- `None` (today it means "all read"): the largest `seq` of the incoming
  messages of the chat, or 0.

### the snapshot

`ChatOffer` already carries `label`. it gets the other data of the chat:
`aliases`, `verified`, `checked`, and `read_seq`. the new device applies
them with the same checks as a received record. an older device reads an
offer with the new fields, because the fields are optional.

### the first sync after the update

the devices that are linked before 3b can have different data. after the
update, each device sends one `data` record for each chat with the values
that it has: the set aliases, label, and marks, and its read marker. this
record never removes a value, so the first sync of one device does not
erase the data of another. a conflict of two names takes the later record,
as above.

### threat model

[threat-model.md](../../threat-model.md) changes:

- the own names of peers and of chats, the verified marks, and the read
  markers leave the device, but only inside the self group, encrypted to
  the own leaves. the rule "a local alias never leaves this device" goes
  away: the doc comments of `set_alias` (`names.rs`) and of `aliases`
  (`state.rs`), and `storage.md`.
- the server sees the size and the time of each self record. a read marker
  tells the server that the person used the client at that time, to the
  delay of the timer (3 seconds). the server already sees the time of each
  sent message and each sync, so the new leak is small; the document names
  it.
- a stolen linked device that is not removed yet gets the data too. it
  reads the chats anyway, so the risk does not grow.
- a received verified mark does not make a key trusted: it applies only to
  the same pair of keys that this device sees.

### screens

no new screen. the terminal and the GUI show the data as it comes: a name,
a label, a verified mark, and the unread count change at the next sync.

### tests

in `crates/im-evidence/tests/devices_sync.rs`, two linked devices of one
person and a peer:

- an alias and a label set on D1 show on D2; a removal reaches D2.
- a verify on D1 shows on D2; a mark for an old key of the peer is dropped
  on D2.
- a group `checked` mark on D1 shows on D2.
- a read on D1 clears the unread count on D2; an older `read` does not move
  the marker of D2 back.
- two names for one peer, set on D1 and D2 before a sync: both devices end
  with the name of the later record.
- a new device D3 gets the data in the offer of each chat.
- the first sync after the update keeps the data of both devices.
- a `data` record for a chat that comes later is applied when the chat
  comes.
- many reads in a row on D1 make one `data` record.

unit tests in `transfer.rs` (the round trip of `data`, a record of an
unknown version) and in `state.rs` (the load of `read_count` into
`read_seq`).

## left to the builder

- the names of the new fields in the state and in the record, and where the
  record that waits for its chat is kept.
- how the worker keeps the 3 second timer of a read marker.
- the order of the plan tasks and the test names.
