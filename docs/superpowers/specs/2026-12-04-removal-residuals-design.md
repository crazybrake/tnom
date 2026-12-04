# device removal residuals: the self log tokens, the return of a device

## status

design for release 0.1. it closes two residuals of
[device removal](2026-12-03-device-removal-design.md) (backlog, "device
removal residuals"): the manage token of the self log, and a live own
device that a removal takes from its chats by mistake. the other residuals
of that list stay in the backlog. branch `feat/removal-residuals`, from
`master`.

## intent

a removal must take each power over the profile from the removed device.
today two gaps stay:

1. the manage token of the self log is on the first primary only, and it
   never changes. a stolen primary that the person removes still holds it:
   it can rotate the self log tokens and lock the other devices out of the
   self log, or fill it at the rate limit. a removed device of any kind
   keeps the write token of the self log.
2. a removal takes from each chat each leaf of the own root that no staying
   device named in `SelfApp::Leaves`. a live device that did not tell its
   leaf of a chat before the removal loses that chat, and no code brings it
   back. in a direct chat it cannot even read the commit that removed it.

## goals

- each own device holds the manage token of the self log: a new device gets
  it in its link welcome; the primary gives it to each device that was
  linked before this change.
- a removal of a device rotates the write and the manage tokens of the self
  log, as a removal of a person rotates the tokens of a group. the remover
  rotates them; the staying devices get the new tokens in a self group
  record of the new epoch, which the removed device cannot open.
- each own device records which own device holds which leaf in a chat from
  the transfer records too (`SelfApp::Leaf` and the maker of a chat), not
  only from `SelfApp::Leaves`. a removal then names fewer leaves by
  mistake.
- an own device that a commit takes from a chat, while it is still in the
  self group, asks the primary to bring it back. the primary moves the chat
  to it again, with the transfer that a new device gets. the local history
  of the chat stays.

## non-goals

- the read token of the self log does not change. a new read token cannot
  reach the staying devices through the log that it guards (the same reason
  as for groups). the removed device can still fetch ciphertexts of the
  self log; it cannot open the records of the new epoch.
- a rotation of the tokens of a direct chat (its own residual).
- the recovery key: a primary that took the role from a removed primary
  holds no roots and cannot bring a device back into a chat (its own
  residual).
- a new self log when a stolen device locked the old one (see limits).

## anti-goals

- a stop at any step must not lose the new tokens or leave a staying device
  without them for ever.
- a device that is not in the self group (the removed device) must never
  get the new tokens or be brought back into a chat.
- a return of a device into a chat must not delete or change the local
  history of that chat on that device.

## approaches

self log manage token:

- **chosen: each own device holds the manage token; the remover rotates.**
  it works also when the removed device is the primary, which is the case
  of a stolen phone.
- the primary alone holds it and rotates. rejected: when the primary is the
  removed device, nothing can rotate.
- the server ties the manage token to the members of the self group.
  rejected: the server does not see MLS groups.

the return of a device:

- **chosen: both prevent and repair.** prevent: bindings come also from the
  transfer records, so that a removal names the right leaves in nearly each
  case. repair: a device that lost a chat asks for it, and the primary
  moves it again. the repair covers what the bindings miss: devices of an
  older version, and a race between a new leaf and a removal.
- prevent only. rejected: a race or an older device still loses a chat,
  with no way back.
- repair only. rejected: each removal would cost a full chat move for each
  missed leaf, also in the common case that the bindings can cover.

## the design

### 1. the manage token on each own device

- the link welcome of a new device carries the manage token of the self
  log, next to the read and write tokens that it carries today.
- a new self group record `SelfApp::Tokens { write, manage }` gives the
  current write and manage tokens to each own device. the primary appends
  it once after an update, for the devices that were linked before this
  change (a flag in `OwnDevices`, so that it goes once). a device that
  takes the record sets `OwnDevices::manage` and the write token of the
  self log.
- a device that is not the primary uses the manage token only for the
  rotation of a removal. the link box, its answers, and the delete of the
  log stay with the primary, as today.

### 2. the rotation at a removal

the order is the order of a group removal (`rotate` and `Rotation` in
`client/group.rs`):

1. `remove_device` makes the self group commit, and saves with it a
   rotation: new write and manage tokens, and the old manage token. the
   commit holds no token.
2. the remover sets the new tokens on the server (`RotateTokens`, with the
   same read hash). when the server refuses the old token, it tries the new
   one: a lost reply already set it.
3. the remover appends the commit with the new write token.
4. after the commit merged, the remover appends `SelfApp::Tokens` in the
   new epoch. only the staying devices can open it.

a staying device that appends to the self log between steps 2 and 4 gets a
refusal of its write token. it keeps its records in its outbox and sends
them after it took the new tokens. this is the same rule as a member of a
group after a rotation.

when the server refuses both the old and the new manage token, another
device rotated first. as for groups, the remover drops its commit and waits
for the tokens of the other removal. the two removals at the same time end
with one, as today.

### 3. bindings from the transfer records

- each own device, not only the primary, takes `SelfApp::Leaf` from another
  own device as a binding: that device holds that leaf in that chat. the
  primary also goes on with the transfer, as today.
- a chat that an own device made (`SelfApp::Root`) gives a binding of the
  maker and its leaf in the chat.
- `SelfApp::Leaves` stays the full list of a device: it replaces the
  bindings of that device, as today. a later `Leaf` adds one.

### 4. the return of a device into a chat

- a device sees that it lost a chat when a commit of the chat removes its
  own leaf and the device is still in the self group with its root in the
  chat. in a group the person stays in the roles; in a direct chat the
  commit is a device change of the own root. today a direct chat refuses
  this commit as bad (`open_devices`, `self_removed`); a group merges it,
  and the device can take no part in the new epoch. the builder confirms
  the exact behaviour with a test first.
- the device marks the chat "lost", keeps its history, stops to send in it,
  and appends `SelfApp::Lost { gid }` to the self log. a stop before the
  append sends it at the next sync.
- the primary takes `Lost` from a listed own device for a chat in which the
  primary holds the root, and starts the transfer of that chat to that
  device: the same steps as for a new device (`Offer`, `Leaf`, `Link`,
  `Package`, `Welcome`). a primary with no root of the chat does nothing,
  and the chat stays lost on that device (the recovery key residual).
- the lost device takes the welcome of the chat that it has: it replaces
  the MLS group and the tokens of the chat, and keeps the chat record, its
  history, its own data, and its place in the list. the chat leaves the
  lost state.
- the screens show a lost chat with a short line: "This device was taken
  from this chat. It comes back when your main device is online."
- the return asks for no password: only a device of the self group can send
  `Lost`, and such a device already reads each chat and the self log, so
  the return gives it nothing new. a password would stop the return until
  the person comes to the primary.
- the primary shows a notice when it starts a return, so that the person
  sees each one: "NAME is back in CHAT: a removal took it from the chat by
  mistake." the notice needs no answer. it is a notice of the device, as
  the notice of a removed device (`im-app` state), and shows in `tnom`,
  `tnom-gui`, and iOS.

### 5. the password

the removal asks for the profile password, as today
(`Vault::check_password` in `remove_device`). the rotation of the self log
tokens is a step of the same removal and asks for nothing more. the check
is local: a changed client on a stolen device skips it, and the server
cannot check it. see limits.

## limits

- each own device now holds the manage token. a stolen device that rotates
  the self log tokens before the person removes it locks the other devices
  out of the self log. before this change only a stolen primary could do
  this, and a removal could not take the token from it. now a removal takes
  the token from each removed device, if the person acts first. a self log
  that a removed device took needs a new self log: backlog.
- the read token stays: a removed device sees the times and the sizes of
  the new self log records.

## protocol and storage

- `SelfApp::Tokens` and `SelfApp::Lost` are new records of the self group.
  a device of an older version skips a record that it does not know, so an
  older device works as today: it gets no new tokens, so it cannot append
  to the self log after a rotation; the person updates it. the release
  scope allows this (one feature asks for an update).
- `OwnDevices` gets: the rotation of a removal (as `Chat::rotation`), the
  flag of the sent tokens record, and the lost chats with their state. the
  vault schema gets a step, with a test on the stored samples.
- the link welcome gets the manage token, as an optional field: a welcome
  of an older primary has none.
- no change of the server.

## tests

the builder names the files. each test below is a behaviour:

- a device linked before the change gets the manage token from the primary.
- a removal of a primary by another device rotates the self log tokens; the
  removed primary cannot rotate them and cannot append any more.
- a staying device that was offline during the removal takes the new tokens
  and appends again.
- a stop after each step of the rotation goes on and ends with the new
  tokens on each staying device.
- two removals at the same time end with one removal and one set of tokens.
- a device whose leaf a removal takes by mistake (no `Leaves`) gets the
  chat back, group and direct, with its history.
- a removed device never gets the tokens and is never brought back.
- the primary shows the return notice with the name of the device and the
  chat.
- the bindings from `Leaf` keep the leaf of a device that did not send
  `Leaves`.
- the stored samples of the vault open after the schema step.

## left to the builder

- the names of the new fields and functions.
- how the device detects its removal in a direct chat (the place where
  `open_devices` refuses a commit that removes the own leaf).
- whether the return reuses the chat offer as it is, or needs a field that
  says "replace the group, keep the history".
- the text of the lost line and of the return notice on each screen, within
  the meaning above.

## documents to update

`docs/model.md` (the operations `remove_device`, a new `return to a chat`),
`docs/protocol.md` (the two records, the welcome field), `docs/storage.md`
(the schema step), `docs/threat-model.md` (the new limit),
`docs/architecture.md` if the sync pass changes, `docs/features.md`,
README.md, and the backlog residuals that this closes.
