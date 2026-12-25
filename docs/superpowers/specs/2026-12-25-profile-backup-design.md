# backup and restore of a profile

## status

draft of 2026-12-25. the decisions below are made; the open points need an
answer before a plan. no code exists. it is in the scope of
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

1. recovery key: made at the setup of a profile or later, shown one time,
   and checked by typing a part of it. two separate keys come from it, one
   for the archive and one for the copy of the roots.
2. copy of the roots: encrypted, on the server of the self group, renewed
   when a root is added. it never goes into the archive.
3. archive: a file that the person keeps. a new file does not need the
   words again: the device keeps the archive key in its vault.
4. restore: the new device reads the archive, gets the copy of the roots,
   and asks each chat to take it in. the request has a link signed by the
   root. the join also removes the lost leaves of the person.
5. waiting time: the server gives the copy of the roots only after a delay
   (for example 48 hours) from the request. each live own device shows the
   request at once and can refuse it. this is the protection when the
   archive and the key are stolen together while the person still has a
   device.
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

## open points

- who commits the join when no own leaf is left: a peer that checks the
  link, or an external commit of the new device. a direct chat waits for
  the other person in the first case.
- how the new device finds the self group and the chat logs, and which
  tokens the copy needs for it.
- how it gets server access again (a voucher, or a right in the copy).
- what happens when the server of the self group is gone.
- the form and the version of the archive: each later client must read it.
- where the archive goes on iOS and macOS, how often, and the reminder.
- the length of the waiting time.
- files and pictures, when they come.

## links and references

- [backlog entry](../../backlog.md#a-backup-of-a-profile-and-its-restore)
- [model: chats, people, devices](../../model.md)
- [multi-device design](2026-11-10-multi-device-design.md)
- [device removal design](2026-12-03-device-removal-design.md)
- [threat model](../../threat-model.md)
