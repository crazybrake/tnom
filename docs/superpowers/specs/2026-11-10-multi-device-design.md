# more devices for one person

## status and scope

the owner approved this design in conversation on 2026-11-10. it replaces
the idea in `docs/backlog.md`, section "more devices for one account", and
answers open question 7 of `PROJECT.md`.

goal: a person uses up to 5 devices at the same time. each device gets the
messages of each chat and can send in each chat.

out of scope:

- old history: a new device sees only the records after its join.
- a copied profile: each device has its own profile and password.
- key transparency: the project has one self-hosted server and no outside
  auditor of a key log.
- a safe change of a stolen root: see section 7, scenario C.

## 1. model

- there is no account. each chat has its own key of the person: the root.
  the root is the current `MemberId`, the signature key of the first leaf
  of the person in that chat. chats stay unlinkable by key.
- each device is its own MLS leaf in each chat, with its own signature key
  for each chat. two devices never share a leaf, because they would use the
  same key generation in one epoch.
- the devices of a person are the only members of a hidden MLS group: the
  self group. it carries the device list, events between the devices,
  synced own data, and the root backup. it is a normal log on the server of
  the profile. no message of a chat goes through it.
- the primary device holds the roots of all chats. the device that creates
  a chat or accepts an invitation makes the root of that chat, sends it to
  the primary through the self group, and erases its copy when the primary
  confirms.
- the root backup is in the self group context, encrypted with a recovery
  key. so the loss of the primary does not break the chats.

terms: D1 is the primary, D2 is a new device.

## 2. threats

the threat model gets these entries. section 7 and the rules below give the
controls.

- m1: a stranger links a device with a seen or caught link code. control:
  one use, 10 minutes, SAS on both screens, approval on D1. a seen code
  also names a reply log and its read token, so it gives the ciphertext of
  the reply only: the reply is also sealed (HPKE) to a one-time key of D2,
  so the code gives no tokens and no enrollment secret.
- m2: a member or the server shows a foreign leaf as a device of a person.
  control: the root signature in `im.device.v1`.
- m3: the verification code ignores new devices. control: the code covers
  the roots; a new device gives a system line.
- m4: a short access to an unlocked device adds a hidden device. control:
  the profile password for a link, the device list, system lines.
- m5: a lost device reads until its removal. control: any own device
  removes it; no peer must be online.
- m6: a removed device keeps the log tokens. control: a manager rotates the
  write and manage tokens.
- m7: the server links the chats of a person by the join times. control:
  joins with pauses; an explicit limit.
- m8: peers see the number of devices. a fixed property of the model.
- m9: two own devices commit at the same time. control: the current commit
  order (`t3`).
- m10: an old client rejects or misreads device leaves. control: the `caps`
  signal and the required capabilities.

## 3. recovery key

- 128 random bits, shown one time as 24 words, written on paper. a password
  that a person makes is not safe here: each device of the self group gets
  the backup and can try passwords offline.
- D1 makes the key at the first link and asks for two of its words.
- a lost key is changed on D1 after the profile password: D1 encrypts the
  roots again and commits the new backup.

## 4. link a device

first link, when there is no self group:

1. D1 asks for the profile password.
2. D1 makes the self group. the recovery key and the backup come in stage
   4. D1 makes the self group at its first `/device link`, not at the first
   start.

each link:

1. D1 asks for the profile password and shows a QR code and the text code
`im:` with the magic `IMLNK002`: the server pin, a join box ID, the box
write token, a link secret, the ID and read token of a reply log that D1
made for D2, the endpoint, and an expiry of 10 minutes. a code is used
one time.
2. D2 reads the code, takes a device name, and posts a sealed request with
a self group key package and the name. D2 needs no server enrollment: a
new profile can start from the code (`initialize_from_link`).
3. both devices show a short code from the link secret and the keys of both
   devices. the person confirms the match on D1. if the person rejects it,
   a waiting D2 can try again with a new code.
4. D1 commits D2 into the self group and sends the reply in the reply log.
the reply holds the self log with its tokens, the enrollment secret of
D1, and the welcome, sealed with HPKE to a one-time key of D2 (in its
request and in the SAS) and then with the link secret. D2 keeps the
enrollment secret as its own. a D2 that gets no reply stays a profile
with no enrollment ("This device is not linked. Use a new link code.").
5. D2 makes a new signature key for each chat and sends the leaf key
through the self group.
6. D1 signs the binding of that leaf with the root and sends the link.
7. D2 sends a key package for the leaf. the link needs the leaf key before
the key package, so a chat needs one more exchange than steps 5 and 6 of
the first plan showed.
8. for each chat, D1 commits the Add. the commits come one by one with a
   random pause of 5 to 60 seconds (`m7`). the self Welcome event carries
   the current tokens of the chat, because the offer can hold rotated ones.

`/device join` needs a profile with no chats and no self group: a device is
a new profile on the same server. a chat made after the link gets no
transfer until stage 3. D2 shows no chat that waits; D1 shows the state of
each chat in the devices view.

a link without D1: any device of the self group asks for the recovery key,
opens the backup, and becomes the primary.

## 5. binding of a leaf to a person

- the leaf extension `im.device.v1` (type `0xF0A4`) holds the root (32
  bytes) and the root signature over SHA-256 of the ASCII domain
  `im-device-link-v1`, one zero byte, the MLS group ID, and the signature
  key of the leaf. the group ID stops a copy into another chat. the
  credential stays a `BasicCredential` with the leaf key.
- a leaf without the extension is a new person, as now. the root leaf needs
  no binding, so the chats that exist do not change.
- accept a leaf with the extension only when the signature is valid, the
  root is a person of the group, and a leaf of the same root made the
  commit. else reject the commit and do not merge it.
- roles in `im.group.v2` stay keyed by the root. `rules.rs` maps the sender
  leaf to its root before each check. a device has no rights of its own.
- any person with a write token may add and remove its own leaves with a
  valid binding. the leaves of others need the current rights. in a direct
  chat this rule is the only commit that the joiner may make.
- a reader of a group has no write token, so it cannot append a commit or a
  caps record. a reader keeps one leaf in the group; its other devices do
  not join that group and show "read only on the device NAME". when the
  reader becomes a writer, its devices join. a reader may still remove its
  own leaf by a leave proposal, as now.
- a direct chat has exactly 2 persons, not 2 leaves.
- the sender of a message is its root: the feed shows all devices of Alice
  as Alice. a text from an own device shows as an own text ("you") from
  stage 2, in a direct chat and in a group.
- an access record goes to each leaf of a person, sealed to the leaf key,
  from stage 2. D2 gets the log tokens of each chat (and a manage token, if
  D1 has it) in the offer event; later rotations reach D2 by access
  records.
- a message is delivered when one device of the peer got it. a receipt from
  an own device is not a delivery; it moves the read marker.
- all devices of a person put the same own name from the self group in
  `im.member.v1`. a peer takes the name from any leaf of the root.
- the peer sees "device 2", not the device name.

## 6. verification and limits

- the verification code keeps its formula over the two roots. the verified
  status stays when a device joins. a change of the device set gives a
  system line. Info shows the number of devices of each member and the date
  of the last change.
- at most 5 leaves for one root (`RuleError::Devices`) and 5 leaves in the
  self group; D1 makes no link code at the limit.
- at most 5000 leaves in a group, checked in `im-core`, where the MLS tree
  is parsed, so a foreign client cannot send a larger tree.
  `MAX_MEMBERS = 1000` stays and counts persons.

## 7. removal, loss, and theft

a locked device with an unknown password is a lost device: the vault keys
are in SQLCipher. the screen asks "lost" or "maybe unlocked or the password
is known".

scenario A, remove a device that is not the primary:

1. any own device commits the Remove in the self group.
2. the same device removes the leaf in each chat. the queue is in the vault
   and goes on after a stop. no peer must be online; the leak lasts until
   the own device has gone through all chats.
3. the client of a manager (the creator of a direct chat) sees the removal
   and rotates the write and manage tokens, as in `docs/protocol.md`,
   section "removal, demotion, and leaving". until then the removed device
   can append records that nobody can decrypt, at the rate limit (`d3`).

the device list wins: each own device compares the self group list with the
leaves of its roots in each chat. it removes a leaf of an own root that is
not in the list and shows "a foreign device was found". so a stolen device
cannot keep a leaf that it added before its removal.

scenario B, the primary is lost:

1. another device asks for the recovery key, opens the backup, and becomes
the primary.
2. it removes the leaves of the old primary in the self group and in each
chat.
3. the roots do not change, so the verified status stays.

scenario C, the primary is stolen and maybe unlocked:

- the thief has the roots. no in-band change of a root is safe, because the
  thief can make the same change.
- an own device removes all leaves of the root in each chat in one commit.
  with no leaf, the root cannot commit in that chat. peers see "Alice
  reported a stolen device and left".
- the person joins again as a new person: a new contact code or an
  invitation, and a new comparison.
- limit: if the thief first removes the leaves of the other devices, the
  thief stays. peers must be warned outside the program.
- the same applies to a stolen device that holds roots not yet sent to the
  primary.

## 8. self group

- context extension `im.self.v1` (type `0xF0A5`): the device list with
  names, the limit, and the root backup. the context, not the log, holds
  them, because the server drops old records.
- events: in stage 2 `offer`, `leaf`, `link`, `package`, and `welcome`,
  each with `kind` and `version: 1`; the byte forms are in
  `docs/protocol.md`. later stages add a root for the primary, its
  confirmation, a deleted chat, and a removed device.
- the link reply carries the self log tokens, the enrollment secret of D1,
  and the welcome, sealed with HPKE to the one-time key of the new device
  and with the link secret, so neither the server nor a holder of the code
  sees them.
- synced data: own names for peers, chat names, read markers, `last_chat`.
- the delete of a chat or a leave is an act of the person: one commit
  removes all own leaves and sends `left`. the other devices get the event
  and delete the chat.
- when the server of the self group is down, sync stops and the chats keep
  working.
- the self group is also the "saved messages" chat of the person. a `text`
  record shows in that chat; the feed does not show the event records,
  which have other kinds. each device keeps its own history in the vault.
- history transfer: MLS does not let a new leaf read old epochs, so after a
  new device joins, an old device sends the history of the notes and of
  each chat into the self group, in `history` records of at most the record
  limit. the new device puts them in its vault with their first dates. a
  log keeps at most 64 MiB, so a larger history goes as its last part, and
  the new device shows "older messages were not moved". the transfer waits
  in the queue while the old device is offline.
- a stolen device that is not removed yet gets the history too. it reads
  all new messages anyway, and the link needs the SAS, so the risk grows
  little; `docs/threat-model.md` names it in stage 6.
- the client makes the self group with one leaf, before a second device
  exists, so the saved messages work from the first day. a new device then
  joins the group that exists.

## 9. compatibility and migration

- an updated client sends one caps record to each chat, in the `App`
  format: `{"kind":"caps","version":1,"caps":["devices-v1"]}`. an old
  client skips it, as it skips `left`.
- D1 adds a device to a chat only when each person of the chat sent the
  signal. else D1 shows "Bob uses an old version; the device joins after
  the update" and keeps the chat in the queue.
- a reader sends no caps record. for a reader, the client reads the
  capabilities of its leaf in the MLS tree: `0xF0A4` there is the same
  signal. stage 2 changes `devices_ready` to this rule.
- the commit that adds the first device to a chat adds `0xF0A4` to
  `RequiredCapabilities`. then MLS refuses the key package of an old
  client, and the inviter sees a clear error.
- a leaf made before the update lists no `0xF0A4`, so MLS refuses the first
  device add. stage 2 allows a capabilities-only update of the own leaf
  (same signature key, same link, new capabilities) in both rule sets. a
  client sends it next to its caps record when its leaf lacks `0xF0A4`, and
  `devices_ready` reads the leaf capabilities of all leaves. a reader who
  joined before the update blocks devices in that group until it becomes a
  writer or joins again.
- the chats that exist do not change: the root is the current `MemberId`,
  and the primary is the device that holds the profile.
- a vault migration adds tables: devices and the self group, the roots on
  this device, and the queues of adds, removals, and root transfers.

## 10. stages

each stage has its own plan, its own tests, and a working state.

1. binding and rules in `im-core`: `im.device.v1`, root mapping in
   `rules.rs`, own leaves, the limits, the `caps` signal. test: two devices
   of one person added by hand to a direct chat and a group.
2. self group and link: `IMLNK002`, SAS, welcome, D2 into all chats with
   pauses. terminal commands `/devices`, `/device link`,
   `/device join CODE NAME`, `/device confirm`, `/device reject`; the group
   `/link` stays. the pause is random, 5 to 60 seconds. each incoming group
   record computes only the root of its sender for application and proposal
   messages, or reads roots from a cache per epoch: today `leaf_roots`
   checks each link of the tree for each record.
3. sync through the self group, in three plans (owner decision 2026-11-12):
   - 3a: a new chat or an accepted invitation on any device reaches all own
     devices; root transfer; chat deletion and leave as an act of the
     person.
   - 3b: synced data: own names for peers, chat names, verified marks, read
     markers, `last_chat`.
   - 3c: saved messages and history transfer.

   in 3a, a device that is not the primary and made a chat adds the primary
   to that chat itself, because only a member can commit the add. the
   primary then brings the other devices, as in stage 2. after the primary
   confirms, that device changes the signature key of its own leaf to a new
   key bound to the root, in one update commit, and then erases the root. a
   person stays in a chat while any leaf of its root is there, so the root
   leaf can go.
4. removal and recovery: scenarios A, B, C, the device list check, the
recovery key, token rotation by a manager.
5. GUI: devices screen, QR, SAS, recovery key, system lines.
6. documents: `docs/protocol.md`, `docs/threat-model.md` (`m1` to `m10`),
   `docs/storage.md`, `docs/features.md`, `README.md`; close the backlog
   item. a check with separate program instances: a device profile next to
   alice in `tools/gui-stand` and a test with a real server in
   `crates/im-evidence/tests/`. a copy of a profile directory is not a new
   device: it has the same leaf key.

## testing

- `im-core` unit tests: binding signature, a binding from another group, a
  leaf of a foreign root, the limits, own leaves by a reader, a joiner
  commit in a direct chat.
- `crates/im-evidence/tests/`: alice with two devices and bob; a message
  from each device reaches bob and the other device; removal of a device
  and token rotation; loss of the primary with the recovery key; an old
  client blocks the add.
- terminal proof for link and removal, as `scripts/prove_first_chat.py`.

## links and references

- [backlog](../../backlog.md), section "more devices for one account"
- [protocol](../../protocol.md)
- [threat model](../../threat-model.md)
- [storage](../../storage.md)
- [project](../../../PROJECT.md), open questions 7 and 8
- RFC 9420, the MLS protocol
