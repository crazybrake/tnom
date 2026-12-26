# backup part 2: the return into the chats

## status

detailed design of part 2 of the
[profile backup](2026-12-25-profile-backup-design.md), 2026-12-26. a draft
for review: no plan and no code.

## goal

a person who lost all own devices takes the backup file and the 24 words,
and writes again in the old chats as the same person. nobody has to invite
the person again, and no person has to approve.

success: scenario 16 of the release goes on past the reading. a new profile
with the file and the words is back in a direct chat and in a group after
one other member came online, and the lost devices are out of both.

## what the person sees

1. `tnom -p new --restore FILE`, a new password, the 24 words. the history
   shows at once, as in part 1.
2. with a network, the client goes on by itself: "Coming back to 7 chats".
   no server code and no voucher is asked.
3. each chat has the line "waiting for a member to come online" until it is
   live. then the old history moves into it and the person can write.
4. the other members see in the chat: "Tony came back with a recovery key.
   The old devices are removed". the verified mark stays, because the
   identity key is the same.
5. an own device that still lives shows "This profile was restored on
   another device" and can only read.
6. the client then offers a new recovery key: a lost phone knows the key of
   the archives.

## decisions

- no waiting time and no approval by an old device. who has the file and
  the words is almost always the owner, and a wait would punish each owner
  for a rare thief.
- the password of the lost profile is not asked and does not help: a
  restore takes the file and the words only. so these two are the whole
  protection. the client says so where the words show.
- the return removes all older devices of the person from each chat. a
  person who still has a device links a new one instead; the restore form
  says it.
- the archive has the address and the TLS pin of the server with the copy
  of the keys.

## the copy of the keys

- the primary keeps on the server of its self group a sealed copy of what a
  return needs. it is not in the file: the file can be a week old, and
  chats and keys change.
- it holds, for each server: the address, the pin, and the secret of the
  registration, so that the returned person can make chats with no voucher.
  for each chat: the group ID, the kind, the root key, the log, the return
  box (below), the return number, and the peer of a direct chat.
- the seal is XChaCha20-Poly1305 with the roots key of part 1, which comes
  from the words. the server sees the size and the time of a write.
- the primary writes it again after a new chat, a chat that ended, a new
  server, a new registration secret, or a new recovery key, and once a week
  with no change.

### the slot on the server

- a new kind of storage, the slot: at most 16 parts of at most 256 KiB,
  replaced as a whole. it is made with the manage token of a paid log, so
  nobody gets free storage: one slot for each self group.
- two tokens. the read token comes from the recovery key (a new label), so
  the words alone find and open the slot. the write token is random and is
  on the primary. the server keeps hashes only.
- the read token can also set a new write token. the restored device does
  this first, so an old device can no longer change the copy. that refusal
  is how an old primary learns of the restore.
- a slot lives for one year after the last write, also when its log is
  gone: a person can find the paper after months. the 14 days of a record
  and the 8 weeks of an idle log are too short.
- a new recovery key makes a new slot, and the client deletes the old one
  after the new one is there.
- new feature name `slot-v1`. with an older server the client says "This
  server keeps no copy: a backup gives only the history".

## the return request

- the log of a chat is not a good place for the request: its tokens change
  when a member goes, and a person with no device does not get the new
  ones. a reader has no write token at all.
- so each person has a return box for each chat: a join box of a new kind.
  a holder of the read token makes it, at most one for each person of the
  chat. its write token does not change with the tokens of the log, and it
  is in the copy.
- a post to it wakes the `watch` of the log, as a join request does. each
  holder of the read token can fetch and answer it. an answer goes only to
  the reader of that post. new feature name `return-v1`.
- the request holds a key package for a new leaf, with a link that the root
  signed. it has no name and no text. the server sees one public key of
  that chat, and this key is in no other chat. it also learns that one of
  the members came back.
- the client posts again after 7 days with no answer, and at once when an
  answer does not open.

### the link of a return

- the device link gets version 2. the root also signs a number and the mark
  `return`.
- the number is the higher of the time in seconds and the last number plus
  one. each later device link of the person carries the number of its time.
- a return is valid only when its number is higher than each number in the
  present leaves of the person. so a member cannot bring back an older
  device with an old request.

## the rule of the commit

one new case in `rules.rs`, for groups and direct chats:

- a member may add a device leaf of another person when the leaf carries a
  valid return link, that person is a member now, and the same commit
  removes all other leaves of that person and changes nothing else.
- each member checks this, so one bad member cannot use it. no right is
  needed: also a reader can bring a person back.
- a person that was removed from the group or left it does not come back.
- the role stays, as it belongs to the root. so an owner comes back as the
  owner.
- a commit of this form goes out only when each other writer named
  `return-v1` in its caps. else the group could split. until then the
  request waits, and the chat shows "waiting for NAME to update".

## who brings the person back

- each client that sees the request waits a random 0 to 10 s, looks again,
  then commits. the server takes the first commit of an epoch; the others
  see the person back and stop.
- the committer answers with the welcome, the current tokens of the log,
  and the caps of the members, sealed to the new leaf.
- the returned client checks that the welcome is for the group that it
  asked for, that its root is a member, and in a direct chat that the peer
  is the known one.
- a holder of the manage token then changes the tokens of the log, as after
  a removal of a device: the lost phone knows the old ones.
- messages between the last archive and the return stay unreadable. the
  client shows one line for this gap.

## the own devices after the return

- the restored profile makes a new self group on the same server, paid with
  the registration of the copy. it is the primary and has all roots.
- the recovery key stays valid, so the paper stays good until the person
  makes a new one. the client takes the words at the restore, so it sets
  the same keys and no second entry is needed.
- names, aliases, verified marks, and saved messages come from the file.

## a lost primary with another device alive

- the device that lives removes the lost primary, as today, and becomes the
  primary with no roots. now it asks for the 24 words, reads the slot, and
  has the roots again. it can then link devices.
- the chats do not change, as the device is still in each of them.

## what does not come back

- a direct chat whose peer lost all devices too: nobody can let the person
  in.
- a chat where nobody else is, and a chat whose log the server removed
  after 8 weeks with no use.
- a chat on a server that is gone. when the server with the slot is gone,
  only the history comes back, and the person needs new invitations.
- a profile with no server access (it started from a chat code) has no self
  group and no slot: its backup gives the history only.
- each client says this in the text of the backup setup, in one sentence.

## approaches

- where the keys are:
  - chosen: a sealed copy on the server. it is current, and the file alone
    or the server alone gives nothing.
  - the keys in the file: no slot is needed, but new chats of the last week
    are lost, and each old file stays a key to the identity.
- how the request goes:
  - chosen: a return box for each person and chat. it works after a change
    of the tokens and for a reader.
  - the log of the chat: no change of the server, but a removal of any
    member after the loss closes the way back.
- who commits:
  - chosen: any member that is online, with a rule that each member checks.
  - an external commit of the new device: no wait, but the server must keep
    the current group info of each chat.

## threats

- a thief with the file and the words becomes the person in each chat at
  once and puts the own devices of the person out. nothing in the system
  stops it. the members see the notice, and the own devices show the
  restore. the person must then tell the members in another way; a stolen
  root needs a new identity.
- a thief with the unlocked lost phone can act until the return. after it
  the phone is in no chat and its write to the slot is refused.
- the server can hide the slot or give an older copy. it cannot open or
  change it. an older copy misses newer chats.
- a bad member can answer with a false welcome of its own group. the other
  members' records then do not open, and the client asks again. it cannot
  act as the person in the real group.

## order of the work

1. the slot: wire, server, storage, and the copy of the primary.
2. the link of version 2, the rule, and the caps.
3. the return box: wire, server, and the client that brings a person back.
4. the restore that goes on by itself: slot, new self group, requests,
   joins, and the move of the history.
5. the lost primary with another device alive.
6. the screens of the terminal, macOS, and iPhone clients; documents.

parts 2 and 3 change what members accept, so all clients of a chat must be
new before it can use the return. a stored state of today loads with no
change; the client makes the boxes and the copy at its next sync.

## tests

- a full loss: two servers, a direct chat and a group, a restore with the
  file and the words, a send in both directions, the old leaves gone, the
  verified mark kept.
- the tokens of the log changed after the loss; the person was a reader;
  the person was the only owner.
- two members bring the person back at the same time: one commit wins.
- refused: a request of a removed person, an old request sent again, a
  return that leaves an old device in, a return with one more change, a
  wrong root.
- an old client in the group: the request waits.
- the slot: a wrong token, a write after a new write token was set, the
  limit of the size, the life after its log went.
- no root key, word, or token in a log or an error.

## links and references

- [main design of the backup](2026-12-25-profile-backup-design.md)
- [part 1](2026-12-26-backup-part-1-design.md)
- [model: chats, people, devices](../../model.md)
- [threat model](../../threat-model.md)
