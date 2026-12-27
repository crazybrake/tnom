# storage contract

## status

part of the M0 design approved by the owner on 2026-10-30. SQLCipher and
the key-wrapper algorithms are approved choices. the combined OpenMLS and
application persistence boundary still needs executable evidence.

## profile files and key wrapper

`im-app::Session::lock` clears visible state immediately and queues vault
closure after pending drafts and the last-chat write. the worker drops the
client and any setup vault before sending `Event::Locked`. until that
acknowledgement, the session ignores old events and new user actions. the
same worker can unlock the profile again. this supports the iOS background
lifecycle; an already running operation can finish first. it is not a
guarantee of zeroized GUI or allocator memory.

the opt-in [iOS background mode](ios.md#background-notifications) retains
the unlocked vault in RAM and pauses its network work instead of closing
it. an authentication cover is not a vault lock. process termination loses
this state; no key or password is added to disk. a device-local Boolean
`background-notifications` in NSUserDefaults defaults to false. Enable
changes the support directory and existing files to
NSFileProtectionCompleteUntilFirstUserAuthentication; new files inherit
that protection. Disable restores NSFileProtectionComplete. SQLCipher and
the encrypted key wrapper remain in use. the OS protection change also
covers non-secret GUI preferences and file metadata. every cold start
reconciles the entire tree to the saved mode before creating the session; a
partial failure blocks profile opening and a restart retries it.

a failed first device-link request can leave a connection record without an
enrollment secret or own-device state. if chats and outbox are also empty,
`Client::connection` returns no configured connection. unlock resumes setup
with the same vault and password; it does not discard data or display an
empty connected client. a pending link retains its state and connection. a
retry uses a valid link code from the primary device.

a profile uses generic names `vault.db` and `key.bin`. its directory mode
is 0700 and file modes are 0600. reject unsafe paths and symbolic links for
private profile outputs instead of following them to another file.

a missing path, an empty directory, and a directory that holds only
`profile.lock` are places for a new profile (`profile_exists` in
`im-core/src/vault.rs`). a directory with `key.bin` or `vault.db` is a
profile, also when it is damaged: nothing makes a new one over it. a
directory with only other files is refused (`NotAProfile`), and its files
stay as they are.

`profile.lock` is an empty file in the profile directory. `Vault::open`
takes an exclusive advisory `flock` on it before the password check and
keeps it while the vault is open, so that only one client (`tnom` or
`tnom-gui`) uses a profile at a time. the lock needs a local file system.
`flock` on NFS and some network file systems does not exclude another host,
so keep a profile on a local disk. a process that dies releases the lock.
the app session cancels network waits when it locks, saves queued draft
writes, and acknowledges the lock after dropping the vault. a second client
gets the typed error `ProfileBusy`.

a creation form's selected server and pending result are runtime state.
there is no stored preferred server. the runtime `GatewayView` fields
`can_create` and `self_group` do not change the vault or wire format. each
chat and the self-group log retain their existing stored gateway IDs.

`gui.json` is an optional file of `tnom-gui` in the profile directory. it
is plain text, so it holds only values that say nothing about the chats:
the switches `touch_id` and `show_text`, the list width, and the place and
size of the main window. it holds no password, code, chat ID, or message
text. the chat of the main window at the last close is in the encrypted
client state (`last_chat`), as the drafts are. iOS clears this value on
return to the chat list so the list reopens after unlock. an older
`tnom-gui` wrote that chat ID to `gui.json`; the next start removes it from
the file. the setting `code_warning` (a warning before a code goes into a
chat) is in the encrypted client state too, so the terminal and the GUI of
one profile share it; a state of before the field loads with the default,
`true`. the Tor bridges of a profile (off, Snowflake, or own lines) are the
record `tor/bridges` in the encrypted database; no record means off. the
state of Arti (guards, directory cache) is in `<profile>.tor/state` and
`<profile>.tor/cache`, next to the profile and not encrypted: it holds no
key of the person and no address of a server, but it shows that the profile
uses Tor, and Arti keeps there the descriptors and the identities of the
bridges in use, so an own bridge line (address and `cert=`) is readable
there too, also after `/tor no-bridges`. on iOS, IPtProxy uses the
`transports` subdirectory of the Arti state directory, with inherited iOS
file protection and backup exclusion. transport logging is disabled.
pending system-camera codes stay in zeroized memory, with no pending-code
file. the worker reads the encrypted `gui-appearance-v1` record before
opening the chat screen. the record holds iOS app colors and each chat's
optional overrides. automatic circle palette indices use the same record.
earlier group assignments are kept, and missing chat assignments are filled
when the iOS client loads its colors. these choices stay on this device. a
pending group title change keeps its local preview in the encrypted pending
commit. a client applies that title to the local view until the commit
merges or loses a race.

the read marker of each chat is `read_seq` in the encrypted client state:
the log `seq` of the last incoming text that the person read, and 0 when
the person read nothing. it is a log number and not a place in the local
history, so it means the same message on each own device. a state of before
the field has `read_count` (the number of read history entries; none means
that all is read); the load computes `read_seq` from it, and the next save
writes only `read_seq`.

unread counts and first-unread positions ignore deleted history entries.
deletion keeps the log sequence and does not advance `read_seq`, so the
other texts remain unread until a normal read marker covers them.

`key.bin` version 1 is exactly 96 bytes:

- eight ASCII bytes `IMKEY001`.
- 16 random salt bytes.
- 24 random XChaCha20-Poly1305 nonce bytes.
- 48 authenticated ciphertext bytes: the random 32-byte database key and a
  16-byte authentication tag.

derive the 32-byte wrapping key with Argon2id version 0x13, 65536 KiB of
memory, three iterations, and one lane. version 1 fixes these parameters;
it does not read arbitrary cost values from an untrusted file.
authenticated associated data is the eight-byte magic plus the salt.

accept 12 through 1024 UTF-8 password bytes for creating a profile. unlock
uses the same upper bound. passwords are entered through a masked UI and
never read from process arguments, environment variables, or a plain file.
do not normalize or trim password bytes.

validate wrapper size and magic before password derivation. wrong password
and changed wrapper authentication fail before opening the database. report
a generic unlock failure without revealing password-derived data. zero
wrapping keys, password buffers, and unwrapped database key buffers when
their use ends, using a library that prevents optimized-away wipes.

create a profile in a private staging directory. write and sync the
wrapper, create the keyed database and schema, sync durable outputs, then
rename the completed directory into place and sync its parent. startup must
not treat an incomplete staged profile as an initialized identity. never
overwrite an existing profile during creation or failed unlock.

the first version has no password-reset or key-recovery service. a lost
password can mean loss of the profile. an [archive](#archive-of-a-profile)
gives back the history, and with its copy of the keys the way back into the
chats; server ciphertext is no backup.

the non-secret device-local `gui.json` also stores `theme`: `system`
(default), `light`, or `dark`. for example, `"theme":"dark"` selects the
dark phone palette. an older file without this key selects System. the
setting does not contain message content or identifiers and does not sync
to other devices.

## format version of a vault

each vault (a profile, and the vault of `tnomd`) keeps the version of its
format, its records and its MLS storage, in the record `schema`
(`PROFILE_SCHEMA`, `crates/im-core/src/vault.rs`). a vault of before the
version has no such record: version 0. a new vault gets the current one.

at each open the version is read first: a version above `PROFILE_SCHEMA` is
refused with `NewerProfile` ("This profile was made by a newer version of
tnom. Update the app."), before any write. a writable open then runs the
migrations of the OpenMLS storage (they keep their own history and run in
their own transactions, so they run on each open), and then the steps after
the stored version and the new version in one transaction: a failed step
keeps the old version, and the next open tries again. a read-only open runs
no step. the server tables of `tnomd` have a version of their own (see
"schema version of the server database").

## archive of a profile

status: all clients make a recovery key, write archives, and restore the
history. a file with a copy of the keys also makes a profile that comes
back into its chats by itself, and each client shows that state. on iOS the
share sheet takes the file: the client writes it to a temporary directory
and removes it after the sheet closes or the profile closes.

the vault record `backup` (`client/backup_state.rs`) holds the archive key,
the key ID, on the primary also the key of the roots, the folder, the times
of the last archives, the answer "later", and the names of the files that
this device wrote. it also holds the last sealed
[copy of the keys](#the-copy-of-the-keys), the time when it came to this
device, on the primary a hash of its content, the group IDs of the chats,
and the time when the last new chat came. `replaces` says that the key took
the place of an old one and no file has the new one yet; the first file
turns it into `destroy_old`. `keep_old` says that a key was made with a
loss of chats: the older files can be the only way back to them, so no
later key gives `replaces`, and the page of the backups says to keep the
old files. the mark is also in the copy of the keys, so a restore and the
next primary know it. `old_file` (default: false) says that the profile
came from a file and no file of an own device was written since a chat came
back: the client then asks for a new file, as the old one has old tokens.
the answer "later" to this is in memory only. the record never holds the
recovery key or its words.

a device writes an archive when its last one in the folder is 7 days old,
or when a new copy of the keys came after it and it is at least one hour
old. with no folder, the client reminds the person after 7 days, or when a
new chat came after the last archive of all own devices. the name is
`tnom-YYYY-MM-DD-KEYID.tnombackup`, with `-2` before the extension for a
second file of a day. the file is written under a temporary name
(`.NAME-PID.part`, mode 0600), synced, read back in full, and then renamed.
the device then keeps its last two files of this key and removes its older
ones; it never removes a file that it did not write. it does not make a
folder that is not there. a process that ends by force can leave a `.part`
file.

the recovery key is 32 random bytes `R`, shown as 24 words of the BIP 39
English list (256 bits and 8 bits of their SHA-256, 11 bits for each word).
the keys are SHA-256 over a label and `R`: `tnom-backup-archive-v1` (the
archive key), `tnom-backup-roots-v1` (the copy of the roots), and
`tnom-backup-id-v1` (the first 8 bytes are the key ID, not secret).

an archive has a header in clear, with integers in big endian:

| bytes | value |
| --- | --- |
| 8 | `TNOMBKUP` |
| 2 | the version, 1 |
| 8 | the key ID |
| 32 | a random salt |

the file key is SHA-256 over `tnom-backup-file-v1`, the archive key, and
the salt. then records follow: a length of 4 bytes (at most 1 MiB), a
random nonce of 24 bytes, and the part sealed with XChaCha20-Poly1305. the
associated data is `tnom-backup-part-v1`, the SHA-256 of the header, and
the number of the part from 0 (8 bytes). the first plain byte is 0, or 1
for the last part, which is empty.

each other part is JSON with one key, its kind (`client/backup.rs`,
`ArchivePart`):

- `manifest`, always first: the time, the name of the device, and the
  number of chats.
- `keys`: the sealed copy of the keys, if the device has one of the same
  recovery key.
- `chat`: the group ID, the kind, the shown name, the title, the own member
  and the peer, the local names, own names, and aliases, the `members` of a
  group (default: none; while a group has no proof after a return, also the
  ones that the opened archive had), and the verified marks. each chat has
  a part of its own, so that many large groups fit.
- `history`: a group ID and entries of its chat, the oldest first, about
  120 KiB in one part. an entry too large for a part has a short note in
  place of its text, as in the history move.

outside of the sealed copy, an archive holds no root, no token (the delete
token of an entry goes out), and no server address (also not the line "You
have access to ..."). it holds no leaf key, no MLS state, no draft, and no
deleted message. it also holds the chats of an earlier backup. a reader
skips a field or a kind that it does not know.

### the copy of the keys

the copy (`KeyCopy`, `client/key_copy.rs`) is what a return into the chats
needs. a restore opens it with the words and makes a new profile from it.
its plain form is JSON:

- `servers`: the address, the TLS pin, the name, and the secret of the
  registration, if there is one. the server of the self group is the first.
- `chats`: the group ID, the kind, the place of the server in `servers`,
  the private root key, the log with its read and write tokens, the manage
  token if the person has it (while a group has no proof after a return,
  the one of the opened copy when the chat has none), the peer and the
  creator, and the highest link number of the person (0 when all links have
  version 1; the chat record keeps it as `link_number`, so a look at the
  copy reads no MLS group). saved messages and closed, replaced, and
  departing chats stay out, and so does a chat whose root is not on the
  primary. a lost chat stays in, as a return can bring the person back into
  it. a chat into which a restored client did not come back yet is also in
  it, in each state, so a second loss before the return loses no chat. the
  kept chats (below) follow, with their servers. a chat is in the copy one
  time, and the copy has at most 128 chats, as many as a profile: live ones
  first, then the ones that wait, the kept, and the lost ones.

the sealed form has `id` (the key ID), `at` (the time in seconds), and
`sealed`: a random nonce of 24 bytes and the XChaCha20-Poly1305 ciphertext.
the key is the key of the roots, which comes from the words. the associated
data is `tnom-key-copy-v1`, the key ID, and `at` (8 bytes, big endian).

the primary makes a new copy in a sync pass when the content changed: a new
or an ended chat, new tokens, a new server, a new link number, or a new
recovery key. it sends the copy to the other own devices
([`key_copy`](protocol.md)). a device keeps the one with the highest `at`
and cannot open it. with a new recovery key the old copy goes and the
primary makes a new one at once, so its first file has it. another own
device gets the archive key first; its files have no `keys` part until the
new copy comes.

a device that removed a lost primary is the primary, but it has no key of
the roots and no root of the old chats. it makes no copy and keeps the last
one, which stays in its files. with the words it opens this copy, stores
the roots of the chats that it has, keeps the other chats of the copy, and
makes the next copy itself. a new recovery key is refused while a live chat
has no root here or the device cannot open the copy that it holds (the copy
can have chats that do not live here), or, with the consent of the person,
it replaces the copy with one that has fewer chats.

### the restored chats

the chats of an earlier backup are in the vault under `restored/`
(`client/restore.rs`): `restored/list` has the chats, each with an `id` and
the time `at` of the archive, and `restored/ID/NUMBER` has the entries, 256
in one record. they are not a part of the client state, and the setup of a
new profile accepts them. a restore first reads and checks the whole file
in memory, also the seal of the copy of the keys, and then writes in one
transaction, so a bad file changes nothing. a vault that has a profile is
refused; only a setup that did not finish is replaced. a text that waited
in the outbox shows as failed.

a file with no copy of the keys gives the history only: the setup then asks
for a server, and a second restore replaces the first one. the same is true
for a copy with no server access and no chat. any other copy makes a
profile (`Restore.profile`), also with no chat to come back into, and each
`Client::initialize...` call then refuses the vault. a file with a copy
also writes in the same transaction:

- the client state with the servers of the copy, no chat, and one entry in
  `State.returning` for each chat of the copy;
- each root key in the store of the MLS keys, where the root of a live chat
  is too;
- the `backup` record with the keys of the typed words, the copy, and
  `stale`, because the lost device knew the archive key, and `old_file`;
- for each chat of the copy with no entry in the archive, a row in
  `restored/list` with `empty` (default: false), the label `Chat`, and no
  history. it shows the return, and its removal ends the return. it tells
  nothing about the chat, so the join does not read it, and no archive
  takes it;
- the record `return_guide` with `true`: the guide of the restore opens at
  each start until the person closes it (`Client::close_guide`), and then
  the record is `false`.

### the returns

`State.returning` (default: empty; `Returning` in `client/comeback.rs`) has
one entry for each chat into which the client comes back:

- the chat from the copy: `gid`, `kind`, `root` (the public key),
  `gateway`, `log`, `manage`, `peer`, `creator`, and `number`, the highest
  link number of the person, with the own requests.
- `asks`: each request with its `leaf`, the time `at`, `seq` in the log,
  the bytes `request` until `seq` is known, `over` after a bad answer, and
  `package`, the reference of its key package. the private keys of the
  package stay after a join, for a second answer.
- `state`: `waiting`, `needs_invitation`, or `gone`.
- `cursor`: the last record of the log that was read for an answer.
- `joined`, `own_name`, `rotate`, and `unopened`: the work after the join
  (default: none). `unopened` counts the records that do not open until the
  proof.
- `epoch` and `answer`: the epoch of the join, and the log record of the
  answer (default: 0).
- `maker` and `known`: the person that made the welcome of a group, until
  another member proves the group, and the members in the archive (default:
  none). `rotate` waits while `maker` is there, and so does the end of the
  entry when the person holds the manage token, in the chat or in `manage`.
  a rotation that the server did not take yet keeps the entry too, with its
  `spare`.
- `spare`: other `write` and `manage` tokens, of a false group or of before
  it (default: none), until the log took the ones in `log` or the entry
  ends. `older` says that the ones in `log` are newer; if not, a new copy
  of the keys takes the spare ones.

the entry goes when this work ended. with more than one request it stays
until 14 days after the last one, with the leaf keys of all requests; a
request of more than 14 days goes when a new one is made. while `rotate`
waits, the entry stays with no request. it also goes when the chat closed
(a group with no proof goes to the kept chats first), or when the person
removes the restored chat or joins the group again by an invitation, and
the root key goes with it when no live chat has it. the leaf key of a live
chat stays.

`Chat.replaced` (default: false) marks a chat into which the person came
back on another device. such a chat is also `lost`, its entry in
`State.returning` is gone, and only a new join of this device clears the
mark. `State.replaced_at` (default: none) is the time when this device
first saw such a return in a chat; it stays.

### the kept chats

`State.kept` (default: empty; `Kept` in `client/kept.rs`) has the chats
that no live chat brings into the next copy of the keys:

- a chat that only the opened copy had, or that is lost on this device
  (`take_roots`);
- a group that ended (closed or lost) before it had a proof after a return,
  as the maker of a false group can take the person out of it.

an entry has the fields of a chat in the copy, with `root` as the public
key and `server` as the whole server entry, because the profile may not
have this server; and `maker` and `known` of a return with no proof
(default: none), which `ChatView.unproved` and the archive show. its tokens
are the ones that the log took from the last request, not the ones of the
maker. the private root key is in the store of the MLS keys. an entry goes,
with its root key if nothing else has it, when a chat with the same group
ID lives here with its root, when the person deletes the chat, or when the
person came back into it on another device. a newer entry takes the place
of an older one.

### how the old entries move

a part with a good seal that this version cannot decode is from a later
version: the client asks for an update and restores nothing.

a sync moves the entries of a restored chat into the live chat with the
same group ID when that chat is ready, and restored notes into the saved
chat of the new self group. an entry with a known ID or log seq is skipped,
and the restored records go. this waits while a history move from an own
device runs.

a reader refuses a file with no last part, with data after it, or with a
part that does not open. a file of a version above 1 is not read.

## database requirements

set the raw SQLCipher key before reading or creating schema. verify a
nonempty cipher version and authenticated schema access. plain SQLite must
fail closed rather than produce a usable application profile.

use a build with memory-only temporary stores, and set `temp_store` to
memory. use `synchronous=FULL`, foreign keys, encrypted rollback or WAL
journals, disabled extension loading, and SQLCipher memory clearing. the
native build and runtime settings are part of executable evidence.

schema queries, trace callbacks, error strings, and diagnostic logs must
not emit decrypted values. generic wrapper fields, file sizes, and journal
headers are not a promise to hide profile existence or access patterns.

the exact OpenMLS table schemas belong to its pinned storage provider. run
its migrations before normal operations. never copy its records into a
second independently committed database as a substitute for one shared
transaction.

## client records

the device-local `server-aliases-v1` record maps pinned TLS fingerprints to
aliases. `ServerKey` serializes as 64 hexadecimal characters. the default
is an empty map. names are trimmed, use at most 64 UTF-8 bytes, and follow
the safe group-title rule. blank removes an alias; example: `Friends`.
older `gateway-aliases-v1` entries are resolved through the stored server
pin. the first mutation copies all known aliases into the key map and
removes the old record in the same transaction. no plaintext file is used.

the encrypted `gui-appearance-v1` record also holds `last_group_server`,
default none, as a pinned fingerprint. it is a local UI suggestion and is
not sent through device sync. removing an unused server clears its alias
and remembered choice in the same transaction as the server row. the
existing client-state schema, chat references, and own-device bindings keep
their compatible format; new server actions resolve fingerprints to those
storage references immediately before the operation.

application tables, all inside the encrypted database, represent:

- closed join boxes: a group chat keeps `closed_boxes`, the join boxes of
  ended invitations that the server closed (a reply or a service error), so
  that a sync does not close them again; only the boxes of listed ended
  invitations stay in it. a state of before the field loads with an empty
  list.
- gateways: the servers of the profile, in the key `gateways` of the client
  state. each has an ID (the first is 0), the endpoint, the pinned
  certificate, a shown name (the host of the endpoint), the registration
  secret, the enrollment secret, the stock of chat tokens, the batch size
  (default 50; the client takes 1 to 500 from `token_keys` and refuses
  other values with `Problem::Invalid`), the token keys seen, and the
  reason that new chats are stopped, the last key list that passed the
  checks (`list`), and the list with the highest counter that a peer told
  and the gateway did not show yet (`told`). the reason that new chats are
  stopped (`halted`) holds the problem (`KeySplit` or `BadKey`), the chat
  of the peer (only when a told list found the split), and `lists`: the two
  lists that do not agree. a device that waits for a link has a gateway
  with no secret. the state of an older version has one `connection` and
  one `enrollment`: the load reads them as gateway 0 and the next save
  writes `gateways`.
- the link state: a new device (`LinkJoin` in `own.joining`) holds the
  answer slot (`AnswerRef`: join box, number of the post, 0 until the
  server took it; random read token), the write token of the box, the exact
  sealed request, the leaf of D1, the SAS, the secret, the private key of
  the reply, and the expiry. the read token and the request are saved
  before the first post; a post that was lost is sent again with the same
  bytes and the same hash at the next sync. the open link of D1
  (`LinkOffer`) has no reply log; it keeps only the salt of its code
  envelope (`LinkOffer.salt`, 16 bytes), not the text of the code, so the
  text is made again and is the same each time it is shown (a stored offer
  of a build before the envelope has no salt; see the backlog). its waiting
  request (`LinkWaiting`) holds the number of the request, and the reply
  goes to that slot. a stored offer or join with the reply log fields of
  before stage C does not load as a link: it is dropped at load, so that
  attempt ends, and the rest of the profile opens. a stored pending commit
  with a reply log target sends no welcome and ends.
- an unfinished first link: `Client::initialize_from_link` saves the state
  before its first `PostJoin`. when the server refuses that request (an
  answer with an error code), the call returns the error and the state
  holds gateway 0 with a connection and nothing else: no enrollment, no
  registration, no `own`, no chats, no outbox. when the outcome is not
  known (a lost reply, a broken connection) or the process stops, the
  waiting link stays with its request and read token, and the next start or
  sync posts the same bytes and the same hash and gets the first number.
  `Client::connection` reads the refused state as no profile and returns
  none, so the client shows the setup form, and a new link on the same
  vault and password replaces the state. a waiting link (`own` is set), a
  registration, a chat, or an outbox item keeps the connection. no data is
  deleted.
- a voucher: `Gateway.pending` (default none) is the secret of a `Redeem`
  whose result is not known. it is a secret of the kind of `registration`:
  it is never in a grant, a link reply, or a log, and it has no `Debug`.
  both `Client::initialize_with_voucher` and `Client::redeem` save it, and
  the gateway if it is new, in one transaction before `Redeem` leaves. the
  reply is saved in one transaction: the registration, the keys, the stock,
  and `pending` none. a refusal that shows that the server took nothing
  (`unauthorized`, `quota`, `expired`, or `conflict` with no registration)
  saves `pending` none. a lost reply keeps it. a state of the first start
  that has `pending` and nothing else is no profile (see the rule of
  `Client::connection` above), and the same code resumes it. a state of an
  older build has no `pending` and loads with none.
- invitation rights: `Gateway.invite` (default empty) is the stock of
  `invite` tokens, kept as the stock of chat tokens: a token stays until
  the server answers, and a token of a key that the list lacks leaves.
  `Gateway.rights` (default empty) is a list of rights that `make_right` is
  about to make, made with no answer, or made and not yet given to a
  caller. each entry has the secret, the end, the life that the caller
  asked for, and `stored` (default false: the server answered). it is saved
  before `MakeRight` leaves, so a restart sends the same hash and the same
  token, and a `conflict` of that resend is read as the earlier success. a
  call with another life first settles each entry with no answer, and keeps
  it as `stored`; a stored right is never dropped before its end and goes
  to the next call of its own life, which removes it. there is no second
  spend for a right whose reply was lost. an entry past its end leaves. it
  has the care of `registration`: it is never in a log, and it has no
  `Debug`. the last `Balance` reply is kept in memory only
  (`GatewayView.invite_balance`). a state of an older build has none of
  these fields and loads with them empty. the invite stock and `rights` do
  not move to other devices. `MakingRight.ask` (default none) names the ask
  whose grant waits in the outbox with this right; `make_right` leaves such
  an entry alone, and only the send of that grant removes it. an entry
  whose grant left the outbox with no send loses its `ask` and stays as a
  kept right.
- `asks` of a chat (default empty): the asks for access of this person, the
  asks to this person, and the offers to this person. each has the ID, the
  asker and the asked person (roots), the pin of the gateway (none is the
  gateway of the chat), the time, the end (`granted`, `refused`,
  `cancelled`, `expired`, `left`), the public key of the ask, the leaf of
  the asking device, and `offer`. `mine` holds the private key of an ask of
  this device (`AskSecret`); it is only on the asking device, has no
  `Debug`, zeroizes on drop, and goes when the ask ends or its grant is
  redeemed. `grant` holds a sealed grant that waits for its redeem; it goes
  at the end of its right, at most 14 days after the ask. `seq` (default
  none) is the log number of an own ask record until the device reads that
  record and takes its time as `made_at`. a chat keeps at most 64 asks; the
  oldest ended ones go first, and an own ask with `mine` or a waiting
  `grant` never goes. no device transfer, welcome, or chat offer carries
  the asks. a state of an older build has no `asks` and loads with none.
- `caps` of a chat: the names that each person (root) of the chat gave in
  its caps record, for example `devices-v1` and `access-v1`. a person with
  no record has no entry. it is stored as a list of pairs. a state with the
  older `peer_caps` (a list of persons) loads as `devices-v1` for each
  listed person, so no profile loses its devices state.
- `caps_names` of a chat: the names of the last caps record that this
  client sent to it (default empty). when this build has a name that is not
  in it, the caps record goes again; a state of an older build has none, so
  each of its chats sends caps one more time.
- `keys_sent` of a chat: the counter of the key list that this client told
  the chat last (default 0).
- chats: a local chat ID, the MLS group ID, the own signature key of this
  chat, the peer and creator keys, the log ID with its read and write
  tokens, the manage token of a creator, the cursor, the numbers of own
  records, and the stage: creating, joining, ready, or closed. a chat holds
  the ID of its gateway (0 for an older chat) and whether its log was paid
  with a token. the self group holds the same flag for its log.
- the self group lives on one gateway, stored as `own.gateway` when the
  group is made (a new device stores its first gateway when it starts to
  link). the gateway is chosen then: the lowest `GatewayId` that has a
  registration or an enrollment (`State::self_gateway`). after that it
  never moves, also when a lower gateway gets a registration later
  (`State::home` reads the stored value). an older profile has no field; it
  loads with the first gateway (ID 0), which was the old rule. a profile
  that started from a contact code or a group code has a first gateway with
  no secret, a chat, and no self group (`own` is empty, `unfinished` is
  false because of the chat). the self group is made after a voucher or an
  enrollment gives a gateway access (`Client::ensure_self`, after each
  redeem). a voucher also sets `self_wanted` on its gateway (default false,
  so older profiles load unmarked). `from_code` marks the first gateway of
  a profile that started from a code (default false): with no secret it
  gives the no-access text, not "not linked"; each sync tries to make the
  self group while the mark is set and the group is missing.
- the outbox of the self group can hold a `gateway` event with the
  registration and the enrollment secret of a gateway, and the arrival of
  an offered chat holds the pin and endpoint of its gateway. both stay in
  the encrypted state of the profile until sent or joined.
- `own.waiting_data` holds at most 512 received `data` events, each with
  its self log seq, for chats that are not on this device yet. each self
  sync applies the ones whose chat came; a `left` drops the ones of its
  chat.
- `own.gone_data` holds the group IDs of the last 256 chats that this
  device deleted. a `data` event for one of them is dropped, not kept
  waiting.
- saved messages (stage 3c): a chat with `saved` set is the local chat
  "Saved messages" of this device: no log, no peer, no MLS group. its notes
  are own entries in its history records; a note that waits is a `note`
  event in the self outbox. the chat comes at its first use.
- the move of the history (stage 3c): the primary keeps `own.history_asks`
  (the own devices that asked), `own.history_out` (each upload: the
  transfer log with its tokens, the key of the parts, the chats, the place
  of the next entry, and the next part number), and `own.history_done` (the
  devices that got the history once). a device keeps `own.history_in`: the
  transfer log, its read and manage tokens, the key, the last record read,
  the next part number, the count of entries put into each chat, and
  `failed`. the key and the tokens are secrets of the encrypted state, as
  the other tokens. a moved line that failed is `MoveFailed`, a local line.
- the tree of a large group (`client/tree_object.rs`) lives in vault
  records out of the client state: `tree/out/CHAT` (the tree of the pending
  commit, with the SHA-256 of the commit, so that it goes only with that
  commit), `tree/up/DIGEST` (an upload: the chat, the gateway, the key of
  the parts, their hash and count, the transfer log with its tokens once
  made, the parts sent, and the welcomes it holds back),
  `tree/part/DIGEST/N` (the sealed parts), `tree/in/HASH` (a tree that this
  device read for a welcome; it goes after the join), and
  `tree/held/HASH/GID` (a welcome of a new own device that waits for its
  tree). a stop at any point goes on at the next pass: the upload starts at
  the next part, and a welcome goes only after the last part.
  `own.history_asked` says that the device asked the primary by itself
  once.
- the stock of chat tokens of a gateway is a list of `{key, token}` in the
  state of that gateway. a token is a bearer secret: it is never on two
  devices, so a linked device gets the registration secret and issues its
  own stock. a token leaves the stock when the server answers. the blind
  states of an `issue` stay in memory only: a lost reply loses that batch,
  and the server counts it in the budget. the same holds for `exchange`: a
  lost reply, or a crash after it, loses the new tokens, and the old tokens
  are dropped later with `conflict`. a new chat pays its log before the
  chat is saved, and no pending log is stored, so a crash between the spend
  and the save loses the place; after a refused request the client tries to
  take the log back (best effort; `create_contact` only). a joiner makes no
  log.
- a creating chat also holds its join box, join secret, expiry, request
  cursor, and a pending add with its commit, welcome, and the target of the
  welcome: an answer slot (join box and number), or a reply log in a stored
  form of before stage C. the same type `Target` is in a stored request of
  a group and in the outbox (`to`, which loads a stored `log`).
- a group join attempt has the stage "preparing" until its request is
  sealed, then "joining" with an answer reference (join box, number of the
  post, read token; the number is 0 until the server took the post). it
  holds the expected MLS group ID, the invitation kind, the join box with
  its write token, the invitation secret, the random read token of the
  answer, the key package, the exact sealed request, and whether the post
  is not tried, unknown, or stored, and the optional note of the joiner
  (`PendingJoin.note`). the welcome removes these.
- a group chat also holds the group state of the last merged epoch, waiting
  join requests (`StoredRequest`, with the optional valid `note`; the note
  is removed with the request at the decision), a read cursor for each join
  box, a pending commit with its log number and follow-up records, the join
  boxes to close, a saved token rotation, whether it holds the write token,
  and the added people whose welcome found the answer slot answered
  (`refused_joiners`, removed by the next own commit).
- local names and aliases of group members, and the members whose codes the
  person compared. the generated local names never leave the device. the
  aliases, the compared members, the chat name (`label`), the verified mark
  of a direct chat, and the read marker go to the other own devices in
  `data` events of the self group, and to no one else. `synced` holds, for
  each of these values, the self log seq of the record that set it, or the
  largest number while a local change waits in the self outbox.
- the own names resolved from the latest revision in the group leaves.
  explicit removals suppress stale copies on other own devices. revision
  metadata remains in encrypted MLS state and chat transfer offers; no
  separate plaintext file or vault schema version is added. opening a
  writable profile refreshes this derived cache from available ready-group
  MLS state before the first snapshot, without network work. closed or
  unavailable group state keeps its cache; read-only opens do not rewrite
  it. this repairs hints saved by an older reader.
- the hash chain of the group log with its last 1024 points, and flags for
  a changed history and a missed history.
- signers: the private key of each chat in the encrypted MLS key storage.
- verification: exact local and remote key snapshots, code format version,
  local comparison result, and time.
- history and drafts: authenticated message ID, group, peer, text,
  direction, timestamp, delivery state, the sender of a group text, the log
  number, the record token of an own text, and a deletion flag. a deletion
  erases the text; drafts are encrypted here. a final server refusal drops
  the envelope and marks the message failed in one transaction. a local
  write failure can show an error in the open session. when a direct peer
  leaves, its retained chat also keeps the encrypted draft. the read-only
  UI allows selecting and copying it. reopening the profile keeps the
  draft; no new schema field is needed.
- the history of a chat is not in the state record. it is in records of its
  own, `history/<chat id>/<n>`, each a JSON list of at most 256 entries,
  the oldest first, numbered from 0 with no gap. a save writes only the
  chunks that changed and deletes the chunks past the end; the delete of a
  chat deletes its chunks. the state record and the chunks change in one
  vault transaction. a state of before holds `messages` in each chat; the
  load reads them, and the next save writes them as chunks and the state
  with no `messages`. so `MAX_STATE` (16 MiB) counts the state without the
  history.
- outbox: the chat ID, the sealed record, its purpose, another log for a
  welcome to a joiner, the person that a welcome adds (`joiner`), the
  record token hash of a text, and whether an append or an answer went out.
  a server removal is an outbox item too. the purpose `access_ask` (with
  the ID of the ask, none for an offer) holds an ask, an offer, a refuse,
  or a cancel. the purpose `access_grant` holds the ask, the gateway of the
  right, the asker, and the sealed grant; its record stays empty until the
  gateway holds the right, then it is sealed once and kept. an old outbox
  has neither and loads unchanged.
- input history of the terminal client stays in memory only.

use a unique authenticated message ID within each group for visible
history. a duplicate envelope must not create another record or repeat a
setup transition. do not trust a service envelope ID as the message's
authenticated identity.

## server records

### schema version of the server database

the vault of `tnomd` keeps its schema version in `PRAGMA user_version`
(`SERVER_SCHEMA`, `crates/im-server/src/schema.rs`). a database of before
the version is version 0. at each start, `QueueService::new` runs each step
after the stored version, in order, inside one savepoint, and writes the
new version in it: a failed step changes nothing. step 1 makes each table
of today and the column changes of the stages before it. a version above
`SERVER_SCHEMA`: `tnomd` stops before any work with "The database was made
by a newer version of tnomd" and exit code 78; nothing is written. step 2
adds the columns `new_logs` and `appends` to `daily` (the statistics of
traffic), tested on the stored samples. each release keeps the data of each
earlier 0.1.x release ([release.md](release.md)); a new step comes with a
test on the stored samples.

the encrypted server store contains its TLS private key and certificate,
the enrollment hash, logs with the hashes of their read, write, and manage
tokens, the next number and the last append time of each log, records with
their time, the hash of their record token, and the digest of a deleted
record, join boxes with the hash of their write token, and join requests.
each request holds the hash of the read token of its answer, the answer,
and the time of the answer. a closed box keeps them, also the requests that
have no answer. a sweep removes a row 14 days after its answer, or after
its post when it has no answer. a post of the same bytes with the same
answer hash into the same open box gives the first number and stores no
second row. the server database of version 3 is not kept; no code moves its
join requests. the server keeps no epochs.

each log has a `kind` (0 a chat log, 1 a transfer log) and the time of its
creation, `created`. a database of before transfer logs gets both columns
at its open, with 0, so each old log is a chat log. a transfer log drops no
record: an append over its size (`--transfer-log-bytes`), its byte rate
(`--transfer-rate`), the room of all transfer logs
(`--transfer-total-bytes`), or the total of the server (`--total-bytes`) is
refused. it is not an idle log and has no retention of 14 days; the server
removes it, with its records and any join box, 7 days after `created`, also
when nobody read it, at the start of each request (the index
`logs_kind_created` makes this check cheap). each record of a transfer log
counts its size and 1 KiB more in the limits of the log.

the server store also holds the data of access. `token_keys` keeps the
secret of each token key with its start and end. the key in force turns
over at its end, and an old key verifies tokens for one more period; two
periods after its end a key leaves, with its spent set. `spent` keeps the
spent ID of each used token under the ID of the key that verified it, so
one token spends once. `rights` keeps the hash of each voucher or
invitation right and whether it is used. `registrations` keeps the hash of
the registration secret, its time, the count of chat tokens issued, the
invitation balance and refill time, and `delay_until`: the end of the delay
of a registration from an invitation right (0 for a voucher; a database
from before stage E gets the column with 0). `daily` keeps counters for
each day, with no per-person data. `exchanged` of `daily` counts tokens
that an exchange spent, apart from `spent_chat` and `spent_invite`.
`key_list` has one row (`id` 1): the `counter` of the last signed list of
token keys, its `keys` (JSON, in list order, with no public keys), and its
`signature`. a list with other keys gets the next counter in the
transaction of the request, so the counter never goes down, also after a
failed request or a restart. a stored list that does not verify with the
TLS certificate of today is signed again with the next counter.

the settings are flags of `tnomd`, each with a default: `--chat-budget`
(1000), `--invite-start` (3), `--invite-refill-days` (7), `--invite-max`
(20), `--invite-delay-days` (7), `--daily-registrations` (200),
`--token-batch` (50), and `--token-period-days` (30). example:
`tnomd --chat-budget 500 --token-period-days 14`. the README, section
"access settings of the server", has the table.

`tnomd --rotate-token-keys` (no default, no argument; needs the password;
stop the server first) is the emergency turnover. it sets the start and the
end of each row of `token_keys` to 0. so each old key is `expired` at once
under any `--token-period-days`, also after a restart with a longer period.
the usual cleanup deletes the rows with their spent sets, and the next
request makes a new key of each kind. the command prints one line when it
is done. example: `tnomd --rotate-token-keys`.

the day flags take 1 to 3650 (`--invite-delay-days` 0 to 3650), and
`--token-batch` takes 1 to 500.

the running server writes `stats.json` in the profile folder, next to
`vault.db`, at start and each minute: a temporary file with mode 0600, then
a rename. it is plain JSON, not encrypted, so it holds counts only and no
per-person data. the fields are `written_at` (UTC seconds), `live_logs`,
`chat_logs` (chats, own device logs, and saved messages: the server cannot
tell them apart), `transfer_logs`, `stored_records` (records kept now),
`active_logs_7d` and `active_logs_30d` (logs read or written in the last 7
and 30 days, from `touched`, which moves at most once a day),
`stored_bytes` (record bytes), `total_limit`, and `daily`, a list of the
last 30 days. a row has `date` (`YYYY-MM-DD`; a file of before has `day`,
days from 1970-01-01, and still reads), `registrations`, `issued_chat`,
`issued_invite`, `spent_chat`, `spent_invite`, `exchanged`, `refunds`,
`quota_refusals`, `new_logs` (logs made that day), and `appends` (records
appended that day). `tnomd --stats` prints it with no password, for example
`tnomd --stats -p ~/.local/share/tnomd/default`.

token checks happen before each change. a failed check does not show if
another log or box exists. records leave after 14 days, and the oldest
records leave when a log is above 64 MiB. closing a box removes its open
requests.

unlock the server profile through a masked operator prompt. the initial TLS
key is generated locally and never exported as a plaintext PEM file. only
public certificate information can be shown in ordinary diagnostics.
enrollment data must be shared explicitly through a private setup view,
never mixed into routine server logs.

## atomic client operations

serialize state-changing operations per profile. each operation uses one
database connection and one transaction. the OpenMLS provider borrows that
connection while application repositories use the same transaction.

the client state record (`client-state-v2`) goes through a cache of its
decoded value in memory (`cached_get` and `cached_put` in `vault.rs`). one
process holds a profile (`profile.lock`), and each write of the record goes
through `cached_put`, so the cache holds what the database holds: a write
shows to the later reads of its transaction and becomes the cached value
only at the commit; a rolled-back transaction leaves the cache as it was. a
write with the same bytes as the current value is not written again. the
cache of a profile goes when its vault closes, so no decoded state stays in
memory after a lock.

for outgoing text:

1. load the group and check setup, identity policy, and input bounds.
2. create the real MLS ciphertext, advancing its stored sending state.
3. insert history and the immutable outbox envelope.
4. commit all writes before notifying the UI or submitting to the server.

a new group member with SEND may store a queued text before its write token
arrives. it uses this same transaction and outbox envelope. a restart keeps
the queued text; the flush waits for the access record before appending it.
no new stored field or schema version is needed.

for incoming text:

1. inspect durable deduplication and pending records.
2. load the group and process the real MLS object.
3. validate the authenticated sender, group policy, and application data.
4. store history, new MLS state, durable ACK intent, and receipt outbox
   entries.
5. commit before showing acceptance or sending a transport ACK.

for setup, joining, invitation consumption, pinned contact keys, return
delivery credentials, and acceptance ciphertext share the same boundary.
durable rejected-input records must not consume invitations or modify
trusted MLS state. ACK of rejected transport data follows that record, not
an application success receipt.

a grant of access saves the right (with the ID of the ask) and the grant in
the outbox in one transaction, before `make_right` leaves. the next sync
sends `make_right` again for a right with no answer, seals the grant record
once, and removes the right in the transaction that takes the sent grant
out of the outbox. a restart at any step sends one right and one grant
record. a `make_right` that fails for good removes the grant and the right
in one transaction and opens the ask again.

a group join attempt saves each step before the next network call:

1. the member key, the key package, the read token, and the code data,
   before the request is sealed. a restart goes on with this key and this
   token, never new ones.
2. the sealed request, before the first post.
3. "unknown" before each post, and "stored" after the reply. a retry posts
   the same bytes; the server gives the first number again and stores
   nothing twice. a refused first post deletes the attempt. a closed box
   gives the first number back for the same bytes and the same hash, so a
   retry after a lost reply finds its answer; `closed` for a request that
   is not stored ends the attempt. a stored state of before the answer
   slots (a waiting join with a reply log, no read token) loads and its
   chat is closed at load.
4. the joined MLS group and the ready chat, in one transaction.

when any operation fails, roll back and discard every mutated in-memory
group from that attempt. reopen or reload durable state before retrying.
never return a newly created ciphertext if its ratchet state did not
commit. do not ACK a message whose accepted state exists only in memory.

## crash proof requirements

the foundation experiment must use two real OpenMLS participants. its
observations include decryption after reload, not just SQL row counts.

inject termination in a child process after MLS writes and after
application writes but before commit. reopen from a new process and prove
the old group state and application state remain together. then repeat with
termination after commit and prove both new states survived.

also inject an ordinary transaction error and attempt another operation
after recovery. this must expose accidental reuse of mutated in-memory
group state. marker scans cover live journals and configured temporary
paths, as well as the closed profile directory.

evidence must distinguish a process kill from a simulated returned error.
it must not claim power-loss durability solely from a clean shutdown or an
ordinary rollback test. host storage behavior remains a named limit.

## deployment boundary

the owner requires no plaintext sensitive data on disk. application file
tests cover only application-managed outputs. protected OS swap, dumps,
hibernation, terminal recording, backups, and volume access also matter.

SQLCipher locks its memory with mlock (`cipher_memory_security`). on Linux
the lock stops at the limit `ulimit -l` (often 8 MB). past it, the memory
is not locked and can go to swap; SQLCipher still clears it on release.
SQLCipher writes no log of this: its log is off (build flag
`SQLCIPHER_OMIT_DEFAULT_LOGGING` in `.cargo/config.toml`, and
`PRAGMA cipher_log = off` after each key), because its lines on stderr go
over the screen of the terminal client. a warning in the client is open
work in the backlog.

the observed macOS host has FileVault and encrypted swap. verify the Linux
guest and test environment separately. do not claim arbitrary deployments
satisfy the complete requirement based on those observations.

a restored valid old profile may pass page authentication. detecting
hostile whole-profile rollback needs a separate trusted state or recovery
policy; it is not the same property as transactional crash recovery.

## links and references

- [project](../PROJECT.md)
- [protocol](protocol.md)
- [threat model](threat-model.md)
- [first-chat design][first-chat-design]
- [SQLCipher design](https://www.zetetic.net/sqlcipher/design/)
- [Argon2id API](https://doc.libsodium.org/password_hashing/default_phf)

[first-chat-design]:
  superpowers/specs/2026-10-30-first-chat-design.md
