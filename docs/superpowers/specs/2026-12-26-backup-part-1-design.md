# backup part 1: the archive and the history

## status

detailed design of part 1 of the
[profile backup](2026-12-25-profile-backup-design.md), 2026-12-26.
implemented on `feat/backup-1` in the terminal, macOS, and iPhone clients,
reviewed; not merged, and the live check is open. the plan:
[backup part 1](../plans/2026-12-26-backup-part-1.md).

## goal

a person who lost all own devices reads the old chats again on a new
device, with a file and 24 words, and with no server. this part does not
return the person into the chats.

## the recovery key

- 32 random bytes, shown as 24 English words (the BIP 39 list and its
  checksum) and as a QR code of the same words. the list goes into the
  source tree, so there is no new dependency.
- only the primary device makes it, because it also protects the roots in
  part 2. another device says on which device to do it.
- the words show one time. the person then types three of them, at random
  places. the key starts to work only after this check. a cancel drops it.
- three values come from the key `R`, each with SHA-256 over a label and
  `R`:
  - `archive key`: label `tnom-backup-archive-v1`.
  - `roots key`: label `tnom-backup-roots-v1`. part 1 stores it and does
    not use it. without it, part 2 would have to ask for the words again.
  - `key ID`: label `tnom-backup-id-v1`, the first 8 bytes. it tells "other
    words" from "a damaged file".
- the vault keeps these three values and never `R` or the words.
- the archive key and the key ID go to the other own devices in the self
  group; each of them has the history already. the roots key stays on the
  primary.
- the primary is lost and another own device lives: that device goes on
  with the archives, as it has the archive key. after it removed the lost
  primary it is the primary, and it can make a recovery key.
- a new recovery key replaces the old one, and the device writes a new
  archive at once. the old files stay and open with the old words only; the
  client says so.

## the archive

- the name is `tnom-YYYY-MM-DD-KEYID.tnombackup`. a second file of one day
  gets `-2` before the extension.
- it starts with a header in clear: 8 bytes `TNOMBKUP`, the version (`u16`,
  1), the key ID (8 bytes), and a random salt (32 bytes). integers are big
  endian.
- the file key is SHA-256 over `tnom-backup-file-v1`, the archive key, and
  the salt.
- records follow: a length (`u32`, at most 1 MiB) and a part sealed with
  XChaCha20-Poly1305. the associated data is the label
  `tnom-backup-part-v1`, the SHA-256 of the header, and the number of the
  part. so a part cannot move in the file or to another file.
- part 0 is the manifest: the time, the name of the device, and the number
  of chats. then each chat has a part of its own with its group ID, kind,
  shown name, title, member names (local names, own names, aliases), and
  verified marks, followed by the parts of its history in the form of the
  [history move](2026-11-28-devices-3c-history-design.md). so many large
  groups do not reach the limit of one record. the last part has a `last`
  mark, so a cut file is found.
- the archive also holds the chats that came from an earlier restore. else
  the first archive after a restore would lose them.
- it never holds: a root, a leaf key, MLS state, a token (also not the
  delete token of a record), a server address, a draft, or a deleted
  message.
- a reader ignores a field that it does not know and refuses a version
  above its own with "update tnom".

## when it is written

- each client that runs writes one when the last archive of this device is
  7 days old, into the folder that the person chose. the work runs in its
  own thread on a snapshot of the state.
- iOS has no such folder. it reminds once a week and opens the share sheet.
  it does not remind when another own device wrote an archive in the last 7
  days.
- a write goes to a temporary file in the same folder, then `fsync`, a read
  of the whole file with the key, and a rename. after that the device
  removes its own older files of this key ID and keeps two. it never
  removes a file that it did not write.
- a folder that is not there is a problem that Settings shows. the client
  does not make the folder, as it can be a disk that is not connected.

## the restore

- the first start gets one more way: "Restore from a backup". the person
  picks the file and enters the words. it needs no server.
- the client first opens each part, and only then writes to the vault, in
  one transaction. a wrong word, other words, a damaged file, and a newer
  file give different messages.
- the restored chats are records of their own in the vault (`restored/`),
  not chats of the client state. the client state needs a server and MLS
  groups, and a restored chat has neither.
- the chats show in the list with the mark "read only". search and copy
  work; there is no composer. the person can remove one.
- the setup of a server, a voucher, a link, or a code then goes on as in a
  new profile, and the restored chats stay.
- when a chat with the same group ID gets ready in the profile (a link to a
  device that lives, or part 2), its restored entries move into it, and the
  restored chat goes. saved messages move into the saved chat in the same
  way.
- the restore does not take the old recovery key. the client offers a new
  one after the first chat, as in each profile.

## limits to tell the person

- a message deleted later stays in each archive made before.
- who has the file and the words reads the whole history.
- a removed own device knows the archive key. after the removal the client
  offers a new recovery key.
- restored chats stay on the device that restored them; a device linked
  later does not get them.
- a text above the limit of a part is in the archive as a short note, as in
  the history move.

## links and references

- [main design of the backup](2026-12-25-profile-backup-design.md)
- [storage contract](../../storage.md)
- [threat model](../../threat-model.md)
