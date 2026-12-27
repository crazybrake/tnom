# backup part 2: the return into the chats

## status

design of part 2 of the
[profile backup](2026-12-25-profile-backup-design.md), 2026-12-26,
accepted. the [plan](../plans/2026-12-26-backup-part-2.md) is in work on
`feat/backup-1`: the sealed copy, the link of version 2, the commit rule,
the work of the member that brings the person back, the restored client,
the old devices with a lost primary, and the screens of the terminal are
implemented. the screens of the Mac and the iPhone are next.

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
- the server does not change. a return uses what a link of a device uses
  today: the log of the chat, a signed leaf, an add, and a welcome. only
  the source of the keys (the file, not a live device) and the committer
  (another member, not an own device) are new.

## the copy of the keys

- the file gets one more part: a sealed copy of what a return needs. it
  holds, for each server: the address, the TLS pin, and the secret of the
  registration, so that the returned person can make chats with no voucher.
  for each chat: the group ID, the kind, the root key, the log, its read
  and write tokens, and the peer of a direct chat.
- the seal is XChaCha20-Poly1305 with the roots key of part 1, which comes
  from the words. a device that writes a file does not need this key.
- only the primary holds the roots, but each own device writes files. so
  the primary seals the copy and sends it to the other own devices in a
  self event; each device keeps it as it is and puts it into its files. it
  cannot open it.
- the primary makes a new copy after a new chat, a chat that ended, a
  change of the tokens, a new server, or a new recovery key.
- a device with a folder writes a new file soon after a new copy (at most
  one each hour), not only each 7 days. the iPhone has no folder: it
  reminds after a new chat, and a chat that is newer than the last file
  does not come back.
- a reader of part 1 skips the new part, and a file of part 1 gives the
  history only.
- the copy also holds the manage token of a log, if the person has it. with
  the read and write tokens only, the loss of the only holder leaves a chat
  whose tokens nobody can change, and the lost phone keeps them. the copy
  already holds the root key, so the seal protects nothing weaker than
  before.
- the copy also holds the creator of a direct chat (the rules of a direct
  chat need it) and the highest link number of the person.
- a primary with no roots key (after a lost primary) must not replace the
  copy with one that has fewer chats. so a new recovery key first asks for
  the old words there; without them the client names how many chats the new
  files cannot bring back.

## the return request

- the restored client writes the request into the log of each chat, with
  the tokens of the copy. it is a new kind of record: a key package for a
  new leaf, with a link that the root signed. it has no name and no text.
- it is not sealed, as the client is not in the group. the server sees one
  public key of that chat, and this key is in no other chat. it also learns
  that one of the members came back.
- a record lives for 14 days, so the client writes it again after 7 days
  with no answer, and at once when an answer does not open. it writes at
  most 3 requests of a chat in 24 hours, so that a bad member cannot start
  an endless exchange.
- the answer is a record in the same log, sealed to the new leaf as an
  access record is today.
- the tokens can be old: a member was removed after the last file, or the
  person was a reader with no write token. then the server refuses the
  request. the chat stays only to read, with "Ask a member for a new
  invitation". this is the price of no change of the server; a return box
  on the server can come later if this happens often.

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
- each member checks this, so one bad member cannot use it. no right of the
  group is needed, only the write token: a reader has none and cannot
  commit.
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
- when the returned person is the only holder of that token, a direct chat
  and a group of two persons change the tokens at once. a larger group does
  it after the first record of a member that did not make the welcome: a
  false group of one bad member must not shut the real members out.
- messages between the last archive and the return stay unreadable. the
  client shows one line for this gap.

## the own devices after the return

- the restored profile makes a new self group on the same server, paid with
  the registration of the copy. it is the primary and has all roots.
- the client takes the words at the restore and sets the same keys, so the
  paper stays good until the person makes a new key.
- an old device that lives sees the return link of its own root in a chat,
  and so it knows of the restore.
- names, aliases, verified marks, and saved messages come from the file.

## a lost primary with another device alive

- the device that lives removes the lost primary, as today, and becomes the
  primary with no roots. it has the sealed copy already: now it asks for
  the 24 words and opens it. it can then link devices.
- a chat that only the copy has stays in each later copy, so a restore of a
  later file comes back into it.
- the chats do not change, as the device is still in each of them.

## what does not come back

- a direct chat whose peer lost all devices too: nobody can let the person
  in.
- a chat where nobody else is, and a chat whose log the server removed
  after 8 weeks with no use.
- a chat on a server that is gone. the other servers do not depend on it.
- a chat whose tokens changed after the last file, and a chat that is newer
  than it. these need a new invitation.
- a profile with no server access (it started from a chat code) comes back
  into its chats, but gets no self group.
- each client says this in the text of the backup setup, in one sentence.

## approaches

- where the keys are:
  - chosen: in the file, sealed with a key from the words. it needs no
    server, also when one server is gone.
  - on the server, found with the words: it is always current, but it needs
    a new kind of storage. its other gain was a waiting time, and there is
    none.
- how the request goes:
  - chosen: the log of the chat, with the tokens of the file. no change of
    the server.
  - a return box on the server for each person and chat: it works also
    after a change of the tokens and for a reader, but it changes the wire,
    the server, and its limits.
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
  the phone is in no chat of the return.
- each old file stays a key to the identity for who has its words, also
  after a new recovery key: the roots do not change. the client says to
  destroy the old files and the old words after a new key.
- the file alone, or the words alone, give nothing.
- a bad member can answer with a false welcome of its own group. the other
  members' records then do not open, and the client asks again. it cannot
  act as the person in the real group.

## order of the work

1. the sealed copy: the content, the self event, the part of the file.
2. the link of version 2, the commit rule, and the caps.
3. the request and its answer: the client that brings a person back.
4. the restore that goes on by itself: servers, new self group, requests,
   joins, and the move of the history.
5. the lost primary with another device alive.
6. the screens of the terminal, macOS, and iPhone clients; documents.

`tnomd` does not change. step 2 changes what members accept, so all writers
of a chat need a new client before it can use the return. a stored state of
today loads with no change.

## tests

- a full loss: two servers, a direct chat and a group, a restore with the
  file and the words, a send in both directions, the old leaves gone, the
  verified mark kept.
- the person was the only owner.
- two members bring the person back at the same time: one commit wins.
- refused: a request of a removed person, an old request sent again, a
  return that leaves an old device in, a return with one more change, a
  wrong root.
- an old client in the group: the request waits.
- the tokens changed after the last file, and a reader: the chat says to
  ask for an invitation, and the other chats come back.
- a file of a device that is not the primary gives the full return.
- a file of part 1 gives the history only; a client of part 1 reads a new
  file.
- no root key, word, or token in a log or an error.

## links and references

- [main design of the backup](2026-12-25-profile-backup-design.md)
- [part 1](2026-12-26-backup-part-1-design.md)
- [model: chats, people, devices](../../model.md)
- [threat model](../../threat-model.md)
