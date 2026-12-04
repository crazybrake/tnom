# device removal: any own device removes another

## status

design for release 0.1, scenario A of section 7 of the
[multi-device design](2026-11-10-multi-device-design.md), and the removal
part of scenario B: any own device removes another, also the primary. the
recovery key of scenario B (a new primary that holds the roots) and a
stolen primary (scenario C) are separate stages. branch
`feat/device-removal`, from `master`.

## intent

a person loses a device, or gives one away, also the primary (a phone, the
device that is lost most often). from any other own device the person
removes it: it leaves the self group and each chat, reads no new message,
cannot append to the logs any more, and its slot of the five is free. the
removed device takes no part, so a device that never comes online again
goes the same way. a primary-only removal is not enough: with the primary
lost, nothing could be removed at all.

## goals

- each own device removes another own device: from the Devices screen of
  `tnom-gui` and iOS, and with `/device remove NAME` in `tnom`.
- the removal asks for the profile password again
  (`Vault::check_password`): a thief with an unlocked device that runs
  `tnom`, but with no password, cannot remove the other devices.
- the remover commits the removal of the leaf in the self group, then the
  removal of the leaf of that device in each chat, one chat at a time. the
  queue is in the vault and goes on after a stop or a failure.
- the write and manage tokens of a chat change when a device goes: a
  manager of the chat (the person itself, or another manager who reads the
  removal) rotates them, as for a removed person.
- when the primary is removed, the remover becomes the primary. it holds no
  roots until scenario B: the chats work, and no new device can be linked;
  the Devices screen says so.
- the other own devices see the new device list. the removed device, at its
  next sync, shows "This device was removed from the profile" and stops its
  sync; its local data stays.

## non-goals

- the recovery key and the copy of the roots (scenario B).
- a stolen primary (scenario C).
- "remove this device and sign out" on the device itself (backlog).
- the "device list wins" check (a device with no root cannot add a leaf).
- taking back data that is on the removed device already.

## anti-goals

- a removal with no password: a stolen unlocked device that removes the
  owner's devices.
- a removal that stops half way and leaves the device in some chats with no
  sign of it: the Devices screen shows the queue until it is done.
- a removal of the wrong device: the confirm step names the device and its
  date of link.
- a profile with no device in the self group: a device cannot remove itself
  by this action, and the last device cannot be removed.

## constraints

- today only the primary commits in the self group
  (`chat_crypto/self_group.rs`, `add_self_device`: "not the primary"; the
  check of a commit: `state.primary` must equal the committer). this stage
  changes that rule for a removal; each own device needs this version to
  accept such a commit, so all own devices are updated together.
- in a chat, the rules already allow the removal of a leaf of the same
  person with no right (`devices` in `rules.rs`), and the crypto layer has
  it (`Plan::remove_leaves`).

## approaches

1. **picked: any own device removes, with the password.** a new self group
   commit (remove a leaf), allowed for each device of the list; the device
   list and, when the primary goes, the primary in the same commit; then
   `Plan::remove_leaves` in each chat and the rotation of `Rotation`. the
   peers need no change.
2. only the primary removes: no change of the self group rule, but with the
   primary lost nothing can be removed. refused.

## design

- core, self group: `remove_self_device(conn, gid, signer, leaf)` in
  `chat_crypto/self_group.rs`. any device of the list may commit it; the
  new state has the list without that leaf, and when that leaf was the
  primary, the committer as the primary. the check of a commit accepts a
  removal of one leaf by another device of the list, and nothing else from
  a device that is not the primary.
- two removals at the same time: the server log orders them; the second is
  on an old epoch and fails; its device reads the first, and its queue
  drops a removal that is done already, or that removed itself.
- core, client: `Client::remove_device(leaf, password)`. it checks the
  password, commits in the self group, then puts a queue
  `removals: Vec<DeviceRemoval>` into `OwnDevices`: for each chat with a
  leaf of that device, the chat and the leaf. each pass takes the queue:
  `Plan::remove_leaves` in that chat; when done, the next. a failure keeps
  the entry for the next pass. `watch_plan` keeps the pass each second
  while the queue is not empty ([model](../../model.md)).
- tokens: when a commit removes a leaf and not its person, a manager of the
  chat rotates write and manage, with the code of `Rotation` that exists.
- the device list: each own device reads the self group commit and shows
  the new list; `DeviceView` gets `removing: bool` while a queue holds that
  device, and `roots: bool` (false on a primary with no roots).
- the removed device: at its next pass it finds itself not in the self
  group, shows the notice, and stops the sync; the profile stays readable.
- screens: Devices shows Remove for each device that is not this one, on
  each device; the confirm names the device and when it was linked, and
  asks for the password. `tnom`: `/device remove NAME` with the same
  confirm. a system line on each own device: "Removed a device: NAME".

## tests

- core (`im-evidence/tests/devices.rs`): a device that is not the primary
  removes another; the primary removes a device; a device removes the
  primary and becomes the primary with no roots, and a new link is refused
  with a reason; the removed device goes from the self group and from each
  chat, reads no new text, and its append is refused after the rotation;
  the slot is free; a wrong password removes nothing; a removal of a device
  that is offline; a queue that stops after one chat goes on after a
  restart; two removals at the same time end with one; a peer manager
  rotates the tokens of a group.
- app and screens: Remove on each device but this one; the confirm with the
  password; the notice on the removed device.

## documents

[model.md](../../model.md) (the operation; the self group rule),
protocol.md (the self group removal; the rotation), threat-model.md (m5:
the leak lasts until the removal and the rotation; the password against a
stolen unlocked device), features.md, README.md, code-map, AGENTS.md.

## left to the builder

- the names of the types and the exact texts of the screens, within the
  texts above.
- the order of the chats in the queue.
