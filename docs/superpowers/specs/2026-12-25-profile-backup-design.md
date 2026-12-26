# backup and restore of a profile

## status

2026-12-26: the main decisions are made. part 1, the archive and the
history only to read, is implemented on `feat/backup-1`, not merged; the
live check is open ([design](2026-12-26-backup-part-1-design.md),
[plan](../plans/2026-12-26-backup-part-1.md)). part 2, the return into the
chats, has no detailed design and no code. both parts are in the scope of
[release 0.1](../../release.md).

## goal

a person who lost all own devices gets back the history and the place in
each chat, as the same person. the peers do not invite the person again.

## decisions

- a restore makes a new device of the same person, not a copy of the old
  one. the old MLS state does not come back: the groups went on, and old
  keys must not open new messages.
- the archive and the recovery key are two things. the archive holds the
  history, the names, the verified marks, the saved messages, and the list
  of chats. it holds no key that can act as the person.
- the recovery key is generated (256 bits, shown as words or a QR code),
  never a password that a person chose. the archive is encrypted with a
  symmetric key only.
- people keep both in one place. the design must stay safe enough in that
  case, and must not depend on a good habit.
- any member of a chat that is online lets the person back in, with no
  action of a person. the new device puts a return request into the chat:
  its key package, the link signed by the root, and the leaves to remove. a
  client checks the signature and commits the add and the removals. in a
  direct chat this is the other person, so the return waits until that
  client is online. each member sees a notice of the return.
  - not an external commit, where the device joins by itself: it needs a
    current group info of each chat on the server after each commit, sealed
    for each person. this is more data, more code, and a new secret to
    keep, for a shorter wait only.
  - not an approval by a person: it waits in each chat, and people approve
    with no check.
- the rule in `rules.rs` gets one more case: a device add by another member
  is allowed when the commit carries a valid return request of that root.
  an old client refuses such a commit, and the group would split. so each
  person of the chat must first send a new capability, as for `devices-v1`.
  this is a reason to have the rule in 0.1: later, each chat waits for the
  last old client.
- the recovery key is offered after the first chat, and "later" is a valid
  answer. the first start does not ask: an empty profile has nothing to
  save, and a person who must pass a step takes a screenshot of the words.
  - after "later", Settings shows that there is no backup, and one more
    reminder comes after about a week. there are no other reminders.
  - the words show one time. the person types two or three of them as a
    check.
  - nobody can see an old key again, only make a new one: else each person
    with an unlocked phone in the hand can take it.
- the archive is a file in a folder that the person chooses, not an object
  on a server: the history must not depend on a server, and a server must
  not hold the full history of each person.
  - macOS writes it on its own once a week while the program runs. it keeps
    the last two files, so that a failed write does not take the good one.
  - iOS reminds the person once a week and opens the share sheet. it does
    not remind when another own device wrote an archive in that time.
  - an old archive loses only the history after it. the return into the
    chats uses the copy of the roots, which is always current.
  - a cloud folder sees the size, the dates, and that the person uses tnom.
- from part 2 on, the archive holds the address and the TLS pin of the
  server of the self group: the copy of the roots is there, and a person
  with only the file and the words must find it. they are encrypted as the
  rest; who opens the file has the history anyway. a file of part 1 has no
  address, because it has no use yet.
  - the client writes a new archive at once after the update to part 2 and
    after a change of this server or its pin, so that a file does not point
    to an old place.
  - the server gives access by a proof made from the recovery key, with no
    voucher.

## parts

1. the archive and the history: the recovery key, the file, and a restore
   that gives the history read-only. it changes no protocol and no server,
   and it is of use alone.
2. the return into the chats: the copy of the roots, the waiting time, the
   return request, and the rule for groups. it changes the protocol, the
   server, and all clients.

both come before 0.1: a chat can use the return only when each person in it
has a client that knows the rule.

## what the current code gives

- the identity of a person is a root key for each chat, not one key for the
  profile ([multi-device design](2026-11-10-multi-device-design.md)). the
  primary device holds the roots.
- a new device of the person is a leaf with a link that the root signed
  (`im.device.v1`). the peers accept it with no new invitation, and the
  verified status stays, because the root does not change.
- so a restore needs the roots. they change with each new chat, so a paper
  key cannot hold them. the multi-device design keeps an encrypted copy of
  the roots in the self group, opened by the recovery key. this copy does
  not exist yet (`DeviceProblem::NoRoots`).
- a device leaf is added only by a leaf of the same root. with all devices
  lost, no such leaf can commit. this rule needs a change.

## proposal

1. recovery key: made after the first chat or later in Settings. two
   separate keys come from it, one for the archive and one for the copy of
   the roots.
2. copy of the roots: encrypted, on the server of the self group, renewed
   when a root is added. it never goes into the archive.
3. archive: a file that the person keeps. a new file does not need the
   words again: the device keeps the archive key in its vault.
4. restore: the new device reads the archive, gets the copy of the roots,
   and asks each chat to take it in. the request has a link signed by the
   root. the join also removes the lost leaves of the person.
5. waiting time: the server gives the copy of the roots only after a delay
   of 48 hours from the request (the first value; a change stays possible).
   each live own device shows the request at once and can refuse it. this
   is the protection when the archive and the key are stolen together while
   the person still has a device.
6. notice: each chat shows that the person came back with a recovery key.
7. a new recovery key makes a new copy of the roots and ends the old one.

## limits to tell the person

- the archive and the recovery key together open the history. the waiting
  time does not protect the history, only the identity.
- with no live device, nobody can refuse a request of a thief.
- a person who saw the roots keeps them: a new recovery key does not take
  them back. a stolen root needs a new identity (scenario C of the
  multi-device design).
- a server that does not keep the waiting time gives the copy at once. it
  cannot open it without the recovery key.
- a message deleted later stays in each archive made before.

## a lost primary with another device alive

- the device that lives removes the lost primary and takes its role, but it
  holds no roots (`DeviceProblem::NoRoots`). the person enters the recovery
  key on it; it opens the copy of the roots and can link devices again.
- a primary with no roots does not make a new recovery key while a copy of
  the roots exists: it asks for the old words first. a new copy with no old
  roots would cut the old chats off.
- with no copy, a new recovery key protects the history and the chats made
  from then on.

## proposed answers

these belong to part 2; the decisions are open.

- the copy of the roots holds, for each chat: the root, the server, the log
  and its tokens. it is renewed when one of them changes. a reader has no
  write token, so its return request needs another way (a join box).
- the self group: a restore makes a new one. the copy names the old one
  only to end it.
- server access: the new device uses the tokens of the copy for the chats
  that exist. for new chats it needs a voucher or an invitation, as now.
- the server of the self group is gone: the restore gives the history only,
  and the person needs new invitations. the client says this at the setup
  of the backup.

## open points

- the decision on each proposed answer above.
- the proof of the recovery key for the server: how the server knows the
  key without a way to link it to the person.
- the form and the version of the archive: each later client must read it.
- the server request that starts, shows, and refuses the waiting time, and
  the limits against many requests.
- a live device that never comes online cannot refuse: what the person sees
  when it comes back after a return.
- files and pictures, when they come.

## links and references

- [backlog entry](../../backlog.md#a-backup-of-a-profile-and-its-restore)
- [model: chats, people, devices](../../model.md)
- [multi-device design](2026-11-10-multi-device-design.md)
- [device removal design](2026-12-03-device-removal-design.md)
- [threat model](../../threat-model.md)
