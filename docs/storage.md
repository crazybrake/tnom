# first-chat storage contract

## status

part of the M0 design approved by the owner on 2026-10-30. SQLCipher and
the key-wrapper algorithms are approved choices. the combined OpenMLS
and application persistence boundary still needs executable evidence.

## profile files and key wrapper

a profile uses generic names `vault.db` and `key.bin`. its directory mode
is 0700 and file modes are 0600. reject unsafe paths and symbolic links
for private profile outputs instead of following them to another file.

`key.bin` version 1 is exactly 96 bytes:

- eight ASCII bytes `IMKEY001`.
- 16 random salt bytes.
- 24 random XChaCha20-Poly1305 nonce bytes.
- 48 authenticated ciphertext bytes: the random 32-byte database key and
  a 16-byte authentication tag.

derive the 32-byte wrapping key with Argon2id version 0x13, 65536 KiB of
memory, three iterations, and one lane. version 1 fixes these parameters;
it does not read arbitrary cost values from an untrusted file.
authenticated associated data is the eight-byte magic plus the salt.

accept 12 through 1024 UTF-8 password bytes for creating a profile. unlock
uses the same upper bound. passwords are entered through a masked UI and
never read from process arguments, environment variables, or a plain file.
do not normalize or trim password bytes.

validate wrapper size and magic before password derivation. wrong password
and changed wrapper authentication fail before opening the database.
report a generic unlock failure without revealing password-derived data.
zero wrapping keys, password buffers, and unwrapped database key buffers
when their use ends, using a library that prevents optimized-away wipes.

create a profile in a private staging directory. write and sync the
wrapper, create the keyed database and schema, sync durable outputs, then
rename the completed directory into place and sync its parent. startup
must not treat an incomplete staged profile as an initialized identity.
never overwrite an existing profile during creation or failed unlock.

the first version has no password-reset or key-recovery service. a lost
password can mean loss of the profile. encrypted backup design is later
work and must not be implied by the presence of server ciphertext.

## database requirements

set the raw SQLCipher key before reading or creating schema. verify a
nonempty cipher version and authenticated schema access. plain SQLite
must fail closed rather than produce a usable application profile.

use a build with memory-only temporary stores, and set `temp_store` to
memory. use `synchronous=FULL`, foreign keys, encrypted rollback or WAL
journals, disabled extension loading, and SQLCipher memory clearing.
the native build and runtime settings are part of executable evidence.

schema queries, trace callbacks, error strings, and diagnostic logs must
not emit decrypted values. generic wrapper fields, file sizes, and journal
headers are not a promise to hide profile existence or access patterns.

the exact OpenMLS table schemas belong to its pinned storage provider.
run its migrations before normal operations. never copy its records into
a second independently committed database as a substitute for one shared
transaction.

## client records

application tables, all inside the encrypted database, represent:

- profile identity: the stable public key and its stored signer reference.
  the private signer uses the provider's encrypted key storage.
- service settings: endpoint, pinned certificate, enrollment state,
  queue ID, and the private read/manage capability.
- invitations: invitation ID, KeyPackage reference, write grant, expiry,
  setup state, accepted setup ID, and accepted payload hash.
- contacts and chats: pinned peer keys, queue write credentials, group ID,
  setup status, creator identity, and current blocked reason if any.
- verification: exact local and remote key snapshots, code format
  version, local comparison result, and time.
- history and drafts: authenticated message ID, group, peer, text,
  direction, timestamp, and delivery state; drafts are encrypted here.
- outbox: immutable envelope ID and ciphertext, destination, message or
  setup relation, submission state, and retry schedule.
- inbox: envelope hash, processing or pending status, authenticated
  message ID if known, durable ACK intent, and bounded rejection reason.

use a unique authenticated message ID within each group for visible
history. a duplicate envelope must not create another record or repeat
a setup transition. do not trust a service envelope ID as the message's
authenticated identity.

## server records

the encrypted server store contains its TLS private key and certificate,
enrollment hash and limits, queues and read-capability hashes, grant IDs,
write-capability hashes, expiry, pending envelope bytes, and tombstones.

capability checks happen before mutable queue operations. failed checks
must not reveal another queue's existence or contents. enrollment cannot
fetch a queue, acknowledge it, or create grants for it.

perform put and tombstone changes in one server transaction before
acceptance. ACK removes pending data while retaining the payload hash
until its original expiry. cleanup is bounded and cannot remove a newer
entry because a reused ID carried different bytes.

unlock the server profile through a masked operator prompt. the initial
TLS key is generated locally and never exported as a plaintext PEM file.
only public certificate information can be shown in ordinary diagnostics.
enrollment data must be shared explicitly through a private setup view,
never mixed into routine server logs.

## atomic client operations

serialize state-changing operations per profile. each operation uses one
database connection and one transaction. the OpenMLS provider borrows
that connection while application repositories use the same transaction.

for outgoing text:

1. load the group and check setup, identity policy, and input bounds.
2. create the real MLS ciphertext, advancing its stored sending state.
3. insert history and the immutable outbox envelope.
4. commit all writes before notifying the UI or submitting to the server.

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
trusted MLS state. ACK of rejected transport data follows that record,
not an application success receipt.

when any operation fails, roll back and discard every mutated in-memory
group from that attempt. reopen or reload durable state before retrying.
never return a newly created ciphertext if its ratchet state did not
commit. do not ACK a message whose accepted state exists only in memory.

## crash proof requirements

the foundation experiment must use two real OpenMLS participants. its
observations include decryption after reload, not just SQL row counts.

inject termination in a child process after MLS writes and after
application writes but before commit. reopen from a new process and prove
the old group state and application state remain together. then repeat
with termination after commit and prove both new states survived.

also inject an ordinary transaction error and attempt another operation
after recovery. this must expose accidental reuse of mutated in-memory
group state. marker scans cover live journals and configured temporary
paths, as well as the closed profile directory.

evidence must distinguish a process kill from a simulated returned error.
it must not claim power-loss durability solely from a clean shutdown or
an ordinary rollback test. host storage behavior remains a named limit.

## deployment boundary

the owner requires no plaintext sensitive data on disk. application file
tests cover only application-managed outputs. protected OS swap, dumps,
hibernation, terminal recording, backups, and volume access also matter.

the observed macOS host has FileVault and encrypted swap. verify the
Linux guest and test environment separately. do not claim arbitrary
deployments satisfy the complete requirement based on those observations.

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
