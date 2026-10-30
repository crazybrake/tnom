# first private chat design

## status and review scope

proposed for owner review. this document covers the first three steps of
the requested plan: complete the design, prove the storage foundation,
and deliver the first direct chat through two ncurses clients and a server.

existing accepted decisions in `PROJECT.md` and ADRs remain in force.
new choices below are the assistant's proposals, not prior owner approval.
no implementation starts until the owner approves the M0 design outcome.
the supporting threat model maps trust boundaries to required evidence.
the draft protocol and storage contracts fix formats and transitions.

the review must settle these proposed defaults:

- allow a first chat before manual key comparison, with a visible
  unverified status. stop new application sends after a valid identity key
  replacement is detected; require a new independent comparison.
- one device per identity. the group creator controls membership and
  produces group commits in sequence. no owner failover in the first PoC.
- use SQLCipher for client and server stores, subject to the foundation
  tests below. use manual password unlock on both sides.
- allow the service to see standard MLS header metadata, including group
  identifiers, epochs, and wire message types. do not add a second message
  encryption layer just to hide these headers in the first PoC.
- require OS disk and swap protection for the complete disk requirement.
  tests of application files do not by themselves prove protection of OS
  dumps, hibernation images, or terminal session recordings.

## intent and boundaries

deliver an actual encrypted text conversation between separate client
processes over a conventional TLS server. the same Rust core will support
the later macOS and iPhone interfaces. Tor is a later transport adapter.

the server must never receive plaintext messages, private identity keys,
or MLS group secrets. it sees network addresses, access timing, queue
identifiers, envelope sizes, and queue relationships. standard MLS headers
can expose group IDs, epochs, message types, and KeyPackage references.
the shared incoming queue can link contacts. queue linkage was accepted;
the explicit MLS header allowance above still needs owner approval.

the first-chat step includes profile creation, password unlock, a chat
list, one-time invitations, a direct chat, encrypted history, and manual
key verification. use an MLS group with two members from the start.

general group UI and member add/remove scenarios remain step five of the
overall plan. their authority and ordering rules are designed here so
that the first chat does not require a different cryptographic model.

advanced delivery fault campaigns remain step four. the first chat must
still persist outbox data before submission and incoming state before
acknowledgement; later work does not excuse unsafe initial writes.

no calls, files, mobile background execution, Tor implementation, public
directory, account federation, or multi-device identity sharing is built
under this three-step goal.

## approaches considered

- build separate core and server components before the terminal client:
  isolates component tests but delays proof of the complete user flow.
- build vertical slices: prove storage first, then deliver a direct chat
  across the real UI, core, and service. integration limits become visible
  before extending the feature set.

the second approach was recommended in the discussion. the owner's goal
to complete the first three proposed steps is the execution scope.

## components and ownership

use a small Rust workspace with these actual boundaries:

- `im-core`: identities, invitations, MLS, encrypted local storage,
  conversation state, verification, and the logical mailbox interface.
- `im-wire`: bounded versioned queue requests and responses. it carries
  opaque ciphertext, not chat names or message text.
- `im-net`: a byte-stream connector, a TLS implementation, framing, and
  an implementation of the logical mailbox interface. future Tor support
  replaces only the connector and endpoint adapter.
- `im-server`: the server binary and queue service, encrypted persistent
  state, limits, and operator setup.
- `im-tui`: the ncurses binary, input handling, views, and application
  commands. all cryptographic and persistent operations use the core.

keep modules focused. no socket, DNS, or ncurses types appear in the
identity, chat, or MLS domain operations. a per-profile worker owns the
client store and serializes state changes. the UI never blocks while
polling the service or deriving the storage unlock key.

## encrypted profiles and unlock

each profile directory contains an encrypted database and a small key
wrapper file. create directories with mode 0700 and files with mode 0600.
use generic file names that do not contain user or chat names.

generate a random 256-bit database key. wrap it using an established
authenticated encryption implementation and a password-derived key.
proposed algorithms are Argon2id and XChaCha20-Poly1305 from maintained
Rust implementations. the implementation plan pins the format version,
KDF parameters, salts, nonce sizes, and associated data before coding.

the wrapper contains only format information, public KDF parameters,
random salt and nonce, and the encrypted database key. never store a
plaintext password or database key, or pass passwords through arguments
or environment variables. use a masked terminal prompt.

SQLCipher uses the unwrapped random key. verify `cipher_version` before
schema access. fail closed if SQLCipher is absent; never create a plain
SQLite database as a fallback. disable file-based temporary stores and
extension loading. use encrypted journals, `synchronous=FULL`, and foreign
key checks. persist all private profile settings in the encrypted store.

client keys, names, drafts, messages, invitations, verification records,
inbox/outbox state, and MLS tables share that database. server TLS keys,
enrollment credentials, queue permissions, and ciphertext queues use a
separate password-unlocked encrypted server profile.

do not log secrets, message text, invitation text, profile contents, or
raw terminal sessions. wipe password and unwrapped key buffers when their
use ends. disable process core dumps. memory locking is an additional
measure with explicit error handling, not a complete disk guarantee.

the deployment requirements must cover encrypted volumes and swap, crash
dumps, hibernation, and terminal recording. report these separately from
the tested application file boundary. do not call an unchecked deployment
fully compliant with the owner's no-plaintext-on-disk requirement.

## MLS and atomic state

use the published OpenMLS release and its compatible SQLite provider.
research found `openmls_sqlite_storage 0.3.0` uses `rusqlite 0.37` and
requires Rust 1.91 or later. confirm the full dependency graph with Cargo
before locking it. unify SQLCipher features on that same rusqlite version.

use the standard MLS suite with X25519, AES-128-GCM, SHA-256, and Ed25519.
no custom cryptographic primitives or new MLS wire protocol are allowed.

run each state-changing MLS operation inside one database transaction,
using a provider borrowing the same connection as application writes.
load the group for that operation, store application records and outbox
envelopes, then commit before returning events or sending network data.

on failure, roll back and discard the mutated in-memory MLS object.
reload from durable state before retrying. never reuse a group object
whose storage transaction failed. an incoming acknowledgement is queued
only after ciphertext handling, MLS changes, and history are committed.

the storage experiment must use real MLS operations, not a stand-in table
with an MLS-like name. verify normal reload, rollback, process termination
before commit, and restoration after a completed commit.

## identity and verification

use one stable Ed25519 identity key per profile. bind every MLS credential
and signing key to that identity. verify the binding before accepting a
Welcome, a new member, or a credential update. a BasicCredential name
alone is not sufficient. the service cannot authorize identity changes.

the proposed first version uses the stable identity signing key directly
for MLS credentials. rotation of that identity needs a new independent
verification; normal epoch encryption-key updates do not change identity.

the first chat does not support in-place identity rotation. a key change
is associated with an existing contact only when an authenticated MLS
update for that pinned member proposes a replacement credential or
signing key. validate its authentication under the existing group and
identity policy before treating it as a replacement attempt.

do not merge such a change. save a blocked key-change event separately
from MLS state and keep the old verification binding. the owner must use
a new invitation and a new independently verified chat to adopt the new
identity. the old chat stays blocked. unsigned server assertions, an
arbitrary public key, and an unverified display name cannot change or
permanently block a contact's trusted identity.

derive the shared verification display from the ordered pair of identity
public keys, a fixed format version, and domain separation. use a full
SHA-256 value displayed as groups of hexadecimal characters. do not
truncate it to a short emoji code without a reviewed SAS protocol.

each user compares the value in person or through another trusted
channel, then marks the exact key pair as verified locally. confirming an
old display after keys change must fail. the service cannot mark a peer
verified, and neither can a transport handshake.

proposed states are unverified, verified, and identity key changed. show
text and ASCII symbols as well as optional colors. first-use sending is
allowed with an unverified status; a valid replacement of a pinned key
stops new application sends pending independent verification.

an invalid packet does not itself replace a contact key or create a
trusted successor. reconnects and a later switch to Tor do not reset a
verified identity when its authenticated key is unchanged.

## invitation and first-chat setup

the first demonstration uses one configured service. initial profile
setup accepts its endpoint, TLS certificate pin, and an enrollment
credential from the operator. enrollment can create a bounded queue; it
cannot read any existing queue. there is no global user account.

each queue has a private read/manage capability and separately revocable
write grants. create one grant per contact invitation, not one shared
write secret for every contact. the owner can revoke a grant without
changing the read capability or other contacts' grants.

Alice creates and stores a fresh MLS KeyPackage and an invitation record.
the invitation binds a random invitation ID, expiry, Alice's identity,
the KeyPackage, service endpoint and TLS pin, and a scoped write grant.
sign a versioned canonical encoding. invitation data is displayed in the
UI for explicit sharing, never written to a plaintext export or log.

Bob imports the invitation, validates its bounds, expiry, signature,
KeyPackage, and identity binding, then creates the direct MLS group and
adds Alice. Bob sends the Welcome and his authenticated return delivery
information to Alice's queue. exact serialization and authenticated
context are pinned in the implementation plan.

Alice accepts only a Welcome bound to an outstanding invitation and its
KeyPackage. she pins Bob's identity and records the used invitation in
the same transaction as joining the group. repeated setup from that peer
is idempotent. a second identity cannot reuse a completed invitation.

Bob retains a durable setup outbox until acceptance is known. invalid
server data cannot consume an invitation in Alice's durable state.
invitation creation and import express consent; no second contact approval
is added. failed and expired setup has a visible status and can be retried
without creating a second chat.

return delivery credentials and application setup fields must be inside
MLS-encrypted control content sent with or after the Welcome. do not put
these fields beside the MLS ciphertext in plaintext service metadata.

## group authority and ordering

the creator is the only membership administrator and commit producer in
the first version. members may submit authenticated proposals. the creator
serializes them, validates their authorization, and emits one next-epoch
commit at a time. all recipients enforce the same creator policy locally.

when the creator is offline, existing members can exchange messages in
the current epoch; membership changes and commits wait. creator loss has
no automatic failover: establish a new group and invite members again.
this limitation must be explicit in the full group stage.

an epoch gap waits for required commits. a conflicting authenticated
commit or fork stops processing for that group and reports the conflict;
do not elect a branch based on server order. a serialized local actor
prevents two local operations from racing the same group state.

## service, transport, and delivery

use a versioned length-prefixed request protocol over TLS. JSON is the
proposed initial encoding; cryptographic objects keep their standard MLS
encoding. signatures cover defined canonical fields, never arbitrary JSON.

cap frames at 256 KiB, opaque envelopes at 128 KiB, and message text at
32 KiB of UTF-8. reject bounds before allocation where possible. use
10-second request timeouts, a bounded connection count, and bounded UI
event channels. retain envelopes for at most seven days and at most
1000 pending envelopes per queue. report expiry or quota failures.

logical operations are create queue, create or revoke a write grant,
put, fetch, and acknowledge. use request IDs for matching responses and
authenticated inner message IDs for client deduplication. the server
assigns delivery positions, not trusted application order.

the sender saves MLS ciphertext and submission state before put. the
receiver saves messages and MLS state before acknowledge. only an MLS
authenticated receipt can mark a message received by the peer; server
acceptance is shown separately. display every message once after retries.

persist receiver capabilities only in the owner's store. the server
checks operation permissions and never returns read or manage access to
a writer.
queue credentials are not client identity credentials.

## terminal behavior

use actual ncurses on Linux and macOS, through a maintained binding that
is verified by the build. do not replace the TUI with a command prompt or
an ANSI-only mock. support UTF-8 text, resize events, and safe exit.

the UI has profile setup/unlock, a chat list, invitation create/import,
a conversation view with history and composition, and a verification
view. show connection state, setup progress, verification state, and
message delivery state as separate concepts.

do not expose keys or invitations in normal diagnostic output. errors
must not include decrypted records or secret request fields. disable
plaintext exports in the first version. save drafts only in the vault.

## evidence and completion criteria

step one is complete only after design review, resolved blocking review
questions, owner approval, and a committed design plus implementation plan.

step two requires a committed reproducible experiment with real MLS and
SQLCipher. provide successful group reload and decryption, wrong-password
rejection, database and journal marker scans, injected rollback, and
child-process crash checks. prove both application and MLS changes survive
or disappear together at the tested transaction boundaries.

step three requires a real service and two independent ncurses processes.
the evidence runner must drive profile setup, invitation creation/import,
chat selection, bidirectional messages, history after restart, and manual
verification. include negative tests for replaced keys, wrong write
permissions, modified ciphertext, replayed setup, and duplicate display.

run native macOS tests and actual Linux tests in a local container or VM.
a compile check alone does not prove Linux runtime behavior. native UI
tests use PTYs and actual ncurses. test output records only sanitized
assertions, versions, commands, and results; keep passwords, invitations,
private keys, message contents, and terminal captures out of evidence
files.

the final report maps each requirement to its test and result, states
environment limits, and lists commits. do not substitute a library test
or an in-process mock for the independent-client scenario.

commit each completed design and development stage with the repository's
required message format. leave later plan steps separate and explicit.

## builder choices and open checks

the implementation plan must specify exact Rust and dependency versions,
SQL schemas and TUI keys, and use the protocol and storage contracts for
key wrappers, invitation formats, transitions, and setup acknowledgements.
minor module names and test utility layout remain builder choices.

dependency compatibility is provisional until the foundation experiment.
if it fails, revise and review the integration design; do not bypass
encrypted storage or MLS to obtain a passing demo.

## links and references

- [threat model](../../threat-model.md)
- [protocol contract](../../protocol.md)
- [storage contract](../../storage.md)
- [project](../../../PROJECT.md)
- [queue ADR](../../adr/0001-single-client-inbox.md)
- [invitation ADR](../../adr/0002-one-time-contact-invitations.md)
- [SQLCipher design](https://www.zetetic.net/sqlcipher/design/)
- [MLS credentials](https://www.rfc-editor.org/rfc/rfc9420#section-5.3)
- [OpenMLS SQLite provider][mls-store]
- [OpenMLS credential validation][mls-credentials]

[mls-store]: https://docs.rs/openmls_sqlite_storage/0.3.0
[mls-credentials]:
  https://book.openmls.tech/user_manual/credential_validation.html
