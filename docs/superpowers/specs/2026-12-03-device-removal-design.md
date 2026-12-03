# device removal: remove a device that is not the primary

## status

design for release 0.1, scenario A of section 7 of the
[multi-device design](2026-11-10-multi-device-design.md). the loss of the
primary (scenario B, the recovery key) and a stolen primary (scenario C)
are separate stages. branch `feat/device-removal`, from `master`.

## intent

a person loses a laptop, or gives a device away. from the primary device
the person removes it: the device leaves the self group and each chat, it
can read no new message, it cannot append to the logs any more, and its
slot of the five is free. the removed device takes no part, so a device
that never comes online again goes the same way.

## goals

- the primary removes another own device: from the Devices screen of
  `tnom-gui` and iOS, and with `/device remove NAME` in `tnom`.
- the primary commits the removal of the leaf in the self group, then the
  removal of the leaf of that device in each chat, one chat at a time. the
  queue is in the vault and goes on after a stop or a failure.
- the write and manage tokens of a chat change when a device goes: the
  manager of the chat (the person itself, or another manager who sees the
  removal) rotates them, as for a removed person.
- the other own devices see the new device list. the removed device, at its
  next sync, shows "This device was removed from the profile" and stops its
  sync; its local data stays.

## non-goals

- the removal from a device that is not the primary (the self group rule
  "only the primary commits" stays).
- the loss or theft of the primary (scenarios B and C).
- "remove this device and sign out" on the device itself (backlog).
- the "device list wins" check: a device that is not the primary holds no
  root, so it cannot add a leaf that the list does not know.
- taking back data that is on the removed device already.

## anti-goals

- a removal that stops half way and leaves the device in some chats with no
  sign of it: the queue shows its state on the Devices screen until it is
  done.
- a removal of the wrong device: a confirm step names the device and its
  date of link.
- a removal that a peer refuses: each commit follows the rules that exist
  (`devices` in `rules.rs`: the same root, no right).

## approaches

1. **picked: the primary removes, with the operations that exist.** a new
   self group commit (remove a leaf), `Plan::remove_leaves` in each chat,
   and the rotation of `Rotation`. no protocol change for the peers.
2. any own device removes (as the spec says): needs a change of the self
   group rule, so that a device that is not the primary may commit, and a
   decision on two removals at the same time. more work for no gain while
   the primary is at hand; when the primary is lost, scenario B is needed
   anyway.

## design

- core, self group: `remove_self_device(conn, gid, signer, leaf)` in
  `chat_crypto/self_group.rs`, like `add_self_device`: only the primary;
  the new state has the device list without that leaf.
- core, client: `Client::remove_device(name_or_leaf)`. it commits in the
  self group, then puts a queue `removals: Vec<DeviceRemoval>` into the own
  state (`OwnDevices`): for each chat with a leaf of that device, the chat
  and the leaf. each pass takes the queue: `Plan::remove_leaves` in that
  chat; when done, the next. a failure keeps the entry for the next pass.
  `watch_plan` keeps the pass each second while the queue is not empty
  ([model](../../model.md)).
- tokens: when a commit removes a leaf and not its person, a manager of the
  chat (the person that removes, if it holds manage, or another manager
  when it reads that commit) rotates write and manage, with the code of
  `Rotation` that exists. a member that only reads gets the new tokens as
  today.
- the device list: each own device reads the self group commit and shows
  the new list; `DeviceView` gets `removing: bool` while the queue holds
  that device.
- the removed device: at its next pass it finds itself not in the self
  group, shows the notice, and stops the sync; the profile stays readable.
- screens: Devices shows Remove for each device that is not this one, on
  the primary only; a confirm dialog names the device and when it was
  linked. `tnom`: `/device remove NAME` with the same confirm. a system
  line on each own device: "Removed a device: NAME".

## tests

- core (`im-evidence/tests/devices.rs`): the primary removes a device; it
  goes from the self group and from each chat; it reads no new text of each
  chat; its append is refused after the rotation; the slot is free (a new
  link works); a removal of a device that is offline; a removal that stops
  after one chat goes on after a restart; a peer manager rotates the tokens
  of a group; a device that is not the primary gets `NotPrimary`.
- app and screens: the Remove button only on the primary; the confirm; the
  notice on the removed device.

## documents

[model.md](../../model.md) (the new operation), protocol.md (a device
removal and the rotation), threat-model.md (m5: the leak lasts until the
removal and the rotation), features.md, README.md, code-map, AGENTS.md.

## left to the builder

- the names of the types and the exact texts of the screens, within the
  texts above.
- the order of the chats in the queue.
