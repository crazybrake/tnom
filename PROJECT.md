# private messenger: architecture and implementation plan

**status:** M0 approved by the owner on 2026-10-30. implement the first
three steps through the linked first-chat design and implementation plan.
the broader architecture remains a roadmap for later milestones.

## 1. vision

build a privacy-oriented messenger in Rust with private 1:1 and group
chats, end-to-end encryption (E2EE), durable asynchronous message delivery,
and a transport-independent architecture.

the first version uses a conventional reachable server to store **only
encrypted message envelopes** and provide asynchronous delivery. client
stages are a terminal application, a macOS GUI, and an iPhone app. Tor
transport is a later, separate stage: place the storage service behind a
Tor v3 onion service and connect clients through Tor. later stages may add
opportunistic direct peer-to-peer synchronization, multiple storage
services, audio calls, and video calls.

no phone number, public user directory, or mandatory global account should
be required by the messaging protocol. privacy is a design objective, **not
a promise of perfect anonymity**: the initial server can still observe IP
addresses, connection times, queue accesses, and traffic patterns.

## 2. agreed decisions

1. **Rust** for protocol, cryptography integration, clients, and server.
2. **separate transport from the start**: no TCP, TLS, Tor, or HTTP
   assumptions in the chat, crypto, synchronization, and storage-domain
   code.
3. **server-assisted store-and-forward first**, rather than pure
   online-only P2P. server has no plaintext or conversation decryption
   keys.
4. **group chats are first-class**. a direct 1:1 conversation can use the
   same group model with two members.
5. **MLS (RFC 9420)** for group key management and message protection;
   evaluate the Rust `openmls` implementation. never invent our own
   cryptographic primitives.
6. **durable delivery with acknowledgements**, retry, deduplication, crash
   recovery, and offline synchronization.
7. **Tor comes later**, with the same logical server API available over a
   Tor onion service. design the transport boundary now and implement Tor
   after the initial client stages, without changing chat or crypto logic.
8. **calls are future work**. reserve architectural separation for call
   signaling, media encryption, and independent pluggable media transports;
   do not implement them in the initial MVP.
9. **platform order:** an interactive terminal client on Linux and
   macOS first, then a macOS GUI, then an iPhone app (iOS). use Rust for
   the shared core. mobile UI integration and background restrictions need
   platform-specific design before the mobile stage.
10. **terminal interaction:** open a chat list with Ctrl-K and `/chats`;
    allow selecting an existing chat or creating a new one; open the
    selected conversation for reading and composing messages. use a
    one-time invitation to start a chat with
    a new contact; its protocol and encoding remain to be designed.
11. **encrypted persistence:** no user data or secrets may be persisted in
    plaintext. this includes history, drafts, contacts, chat metadata,
    identity keys, MLS state, delivery state, and connection settings.
    include logs, temporary files, journals, and backups in the design.
12. **portable client unlock:** use a password to unlock encrypted local
    storage. protect the stored random database key with that password;
    persist neither the password nor the unwrapped database key. do not
    depend on Apple Keychain for key storage. exact algorithms, recovery,
    and system-level persistence requirements still need review.
13. **identity scope:** each chat has its own identity for each member.
    no identity is shared between chats. see ADR 0004, which replaces the
    earlier rule of one identity for each user.
14. **chat logs:** each chat has its own log on the server, with separate
    read, write, and manage tokens. the server sees one network address
    for the logs of one client. see ADR 0004, which replaces the earlier
    rule of one incoming queue for each client.
15. **contact consent:** creating and sharing a one-time invitation gives
    consent to establish a contact. the other user selects a new chat and
    imports the invitation. no second approval is required. possession of
    an invitation alone does not verify the holder's real-world identity.
16. **visible key verification:** every client, including the terminal
    client, must show a contact key verification status and provide a
    cryptographic value users can compare. do not present an encrypted
    connection alone
    as proof that a peer's key was not replaced. the display format,
    verification method, and sending policy still need design.

## 3. non-goals for MVP

- anonymous discovery, public chatrooms, searchable user directory, or
  random matching.
- a custom Tor implementation, custom cryptographic algorithms, or
  proprietary media codecs.
- voice/video calls, attachments, multi-device account sync, push
  notifications, or a polished GUI.
- federation, peer relaying, or automatic transition to direct IP/UDP
  connectivity.
- metadata anonymity from the conventional first-stage server.
- provable delivery to a user who never reconnects.

## 4. trust and threat model

### 4.1 trusted

- each endpoint's local device and protected private keys (unless
  compromised).
- explicitly verified contact identity keys and authorized group membership
  decisions.
- audited/well-maintained cryptographic implementations, subject to
  independent security review.

### 4.2 untrusted

- storage server and server operator: may inspect metadata, withhold,
  replay, reorder, duplicate, or delete ciphertext; may distribute
  malicious public-key directory responses; may go offline.
- network and transport paths, including future Tor relays.
- other group members: they can disclose plaintext they are authorized to
  see.

### 4.3 required properties

- message content is encrypted on the sender's client before entering
  transport/storage.
- the server holds no MLS group secrets, private identity keys, or
  plaintext.
- authenticated group membership and credential verification; defend
  against server-driven key substitution.
- forward secrecy and post-compromise security as supported by MLS
  **subject to correct epoch updates and local state management**.
- the first version uses a stable identity across contacts and does not
  promise pairwise identity unlinkability. queue compartmentalization and
  metadata exposure still require an explicit design.
- confidentiality of local private keys and durable local state; document
  secure backup/recovery limits.
- no hidden switch from anonymous Tor routing to direct IP connections in
  future call modes.

**important caveat:** MLS protects message content and group state but does
not automatically hide group membership, queue linkage, delivery timing, or
metadata from the service. KeyPackage authenticity, welcome distribution,
replay handling, epoch ordering, and credential validation must be designed
explicitly.

## 5. conceptual architecture

```text
terminal client / later GUI
      |
Chat/Application API  ------ Contacts / Invitation / Group Management
      |
MLS crypto adapter  ------- Secure local MLS state/key persistence
      |
Message sync / durable outbox / inbox / ACK
      |
Storage service client API      (logical operations; transport-independent)
      |
Transport interface
      +---- Mock / in-memory (tests)
      +---- TCP + TLS (stage 1)
      +---- Tor onion client (later stage)
      +---- future transports

                     Untrusted Storage Server
                     ------------------------
                     AuthZ / queue permissions
                     Ciphertext envelopes + TTL + quotas
                     Delivery log / cursors / ACK
                     SQLite-backed persistence (MVP)
```

keep distinct abstractions for (a) byte stream/network transport, (b)
remote queue/storage operations, (c) application message/synchronization
protocol, and (d) MLS cryptography. do not build a single catch-all
`Transport` interface that secretly includes all four.

### 5.1 transport contract

propose the smallest asynchronous dial/accept or request-channel interface
needed by the protocol. specify:

- endpoint naming independent of IP address (`Endpoint` as opaque/typed
  address),
- connect, send/receive framed bytes, cancellation, timeouts, and close,
- observable transport errors and reconnect semantics,
- maximum frame size and backpressure,
- test transport for deterministic failures, reorder, delay, disconnection.

for the first stage, implement TLS to a conventional server. Tor-onion
addressing and Arti integration remain an isolated adapter and are **not
required to ship MVP**. avoid leaking remote IP endpoints or DNS concepts
into the core data model.

### 5.2 server protocol (candidate operations)

these are **logical** commands, not finalized wire formats:

- `CREATE_QUEUE`: create an opaque inbound mailbox and distinct read/write
  capabilities.
- `PUT`: append an opaque encrypted envelope to a destination queue, with
  bounded size/TTL and authenticated write authorization.
- `FETCH` / `SUBSCRIBE`: retrieve pending envelopes (paginated/ordered) or
  receive an optional notification of availability.
- `ACK`: confirm durable local storage of a particular envelope; eligible
  for server-side deletion.
- `DELETE_QUEUE` / `ROTATE_CAPABILITY`: manage lifecycle and compromised
  permissions.
- `PUBLISH_KEY_PACKAGE` / `CLAIM_KEY_PACKAGE`: supply MLS KeyPackages for
  invitations, with authenticated identity binding and atomic single-use
  claim where appropriate.

prefer separate queue read and write credentials. the server is allowed to
enforce quotas, authentication of permitted operations, size limits, TTL,
and anti-abuse controls **without knowing plaintext**. define
denial-of-service and open-registration policy before making a public
service.

the first version uses **one incoming queue per client** for all chats.
the client authenticates and processes envelopes before assigning them to
local conversations. the server can correlate traffic addressed to that
queue. separate read and write permissions are required; exact credential
distribution, revocation, and group fan-out remain to be designed. see
[the queue decision](docs/adr/0001-single-client-inbox.md) for alternatives
and consequences.

### 5.3 identity and contacts

- client-generated long-lived authentication credentials, stored securely
  on device.
- contact onboarding uses one-time invitations shared outside the
  messenger. creating and sharing an invitation and importing it express
  consent; do not add a second approval step. the terminal client supports
  importing invitation text through the new-chat action. other encodings
  and identity verification still need design. see
  [the invitation decision](docs/adr/0002-one-time-contact-invitations.md).
- avoid equating an app-level identity key, a server account, a storage
  queue ID, and a Tor onion address.
- design for rotation of transport endpoints without changing the
  authenticated contact identity.
- use one stable identity across contacts for the first version. do not
  require that identity to be exposed to the queue server; the protocol
  must specify which identity information each participant can observe.
- define rules for device loss, identity rotation, blocked contacts, and
  revoked credentials.
- provide a key verification view in the terminal client and later GUIs.
  define what is compared, how users compare it through a trusted method,
  and how a key change affects the displayed status. keep verification
  status in encrypted local storage. define group verification separately;
  checking one contact does not check all members of a group.

### 5.4 chats and MLS

- both 1:1 and multi-member conversations use a first-class `Chat`/MLS
  group abstraction.
- manage group creation, invitation, Welcome delivery, member add/remove,
  group epochs, authenticated commits, and application messages.
- handle concurrent proposals/commits and conflicting epochs. an untrusted
  queue server **cannot be treated as a trustworthy group authority**
  merely because it orders stored messages.
- record necessary ordering and group state locally. decide on an
  application-level ordering/resolution protocol before implementation.
- handle offline members and membership changes: they may need missing
  commits before later-epoch messages can be decrypted.
- avoid reusing KeyPackages improperly; establish proper credential
  verification and lifetime management.
- verify library support and persistence APIs for the selected `openmls`
  release before writing glue code.

### 5.5 delivery semantics and crash safety

states, conceptually:

```text
outgoing: COMPOSED -> ENCRYPTED -> QUEUED_REMOTE -> ACKED_BY_RECIPIENT
incoming: FETCHED -> VERIFIED_AND_DURABLY_SAVED -> ACK_REMOTE
```

clarify which acknowledgement represents server acceptance versus recipient
receipt. server acceptance must **never** be shown as recipient delivery.

- persist ciphertext to the local outbox before attempting network
  submission.
- persist incoming messages and MLS state consistently before ACK.
- on network failure or lost ACK, delivery may repeat; deduplicate using
  authenticated message identifiers and durable records.
- assume at-least-once transport attempts, not magical exactly-once network
  delivery.
- make group epoch changes, MLS storage updates, application records, and
  ACK progression crash-safe; use a serialized actor/operation queue per
  MLS group if necessary.
- avoid inconsistent state when async operations are cancelled halfway
  through.
- use bounded retention and explicit handling for deleted/expired messages
  and unsynchronized clients.

### 5.6 storage

**client:** an encrypted transactional store for contacts, group metadata,
history, drafts, outbox/inbox, deduplication state, delivery status, and
persistent MLS state. SQLCipher is a candidate, not yet an approved library
choice. MLS and application persistence must share a crash-safe transaction
boundary; verify that the selected integration supports this.

unlock the store with a password using a portable design. keep plaintext
keys and user data in memory while unlocked. define behavior on locking,
shutdown, and failed unlock; include protection of temporary stores,
journals, backups, and diagnostic output. document system requirements for
swap, hibernation, crash dumps, and terminal session recording: database
encryption alone cannot enforce the no-plaintext-on-disk requirement.

**server:** an encrypted persistent store for opaque ciphertext envelopes,
queue permissions, cursors, quotas, and TTL. define server unlock and
protection of operational secrets separately from client passwords. do not
log message bodies or secret credentials. logging/metrics must avoid
leaking queue secrets and minimize stable identifying data.

decide how private-state backups work. a server ciphertext archive **cannot
by itself** restore lost MLS secrets. backup encryption keys must remain
under participant control.

## 6. protocol and wire format

- version all frames from day one (`protocol_version`, `message_type`,
  request ID, bounded length).
- prefer a concise format supported by Rust (e.g. CBOR with `serde`), but
  choose only after considering canonical encoding, signature scope, schema
  evolution, unknown fields, and hard size limits.
- explicitly separate transport framing from application payload
  structures.
- AEAD integrity and authenticated sender identity are essential; never
  trust unauthenticated server-provided envelopes.
- specify how group identifiers and MLS metadata are concealed, exposed, or
  correlated by the server; avoid accidental plaintext chat titles or
  usernames.
- do not assume server timestamps, ordering, or delivery receipts are
  trustworthy without defining the trust model.

## 7. proposed Rust workspace (subject to review)

```text
messenger/
  PROJECT.md
  Cargo.toml                  # workspace
  crates/
    domain/                   # chat and delivery types, no I/O
    protocol/                 # versioned wire messages and framing
    identity/                 # contact credentials, invitation model
    crypto-mls/               # OpenMLS adapter; secure state lifecycle
    sync/                     # durable outbox/inbox, ACK, retry, ordering
    transport/                # transport traits + endpoint abstractions
    transport-tcp/            # TCP/TLS implementation
    transport-mock/           # deterministic tests
    storage-api/              # queue operations and client abstraction
    persistence/              # SQLite repositories / migrations
    storage-server/           # untrusted server application
  apps/
    messenger-cli/
    messenger-server/
  tests/
    integration/
    scenarios/
  docs/
    adr/
    threat-model.md
    protocol.md
```

avoid premature crate fragmentation: combine modules if boundaries are not
yet real. use Rust stable and maintainable async crates (Tokio is the
likely runtime). keep application code independent of the exact Tor stack
(`Arti` is the initial candidate for the later Tor stage).

## 8. milestones

### M0: architecture review, no coding

1. review this draft and identify inconsistencies or unnecessarily complex
   abstractions.
2. agree on a precise security/threat model and what metadata the server is
   allowed to learn.
3. specify the agreed stable identity and single-client-queue models;
   decide credential distribution and the group fan-out mechanism.
4. decide how MLS handshake ordering and conflicting commits are resolved
   and how state is persisted atomically.
5. define terminal demo scenarios, protocol schemas, and test criteria;
   write ADRs for major choices.

**gate:** satisfied by explicit owner approval of M0 on 2026-10-30.

### M1: E2EE chat via conventional server

- ncurses clients on Linux and macOS, local persistent identities,
  invitation and verified contact establishment.
- password-unlocked encrypted local storage covering all user data and
  secrets, including persistent MLS state.
- TLS transport and a storage server with opaque ciphertext queues.
- MLS encrypted 1:1 and group messaging, group member add/remove,
  multi-epoch delivery.
- offline clients catch up on reconnection; delivery receipts distinguish
  server-accepted and recipient-received.
- crash-safe local persistence, retries, deduplication, quotas, and TTL.
- deterministic tests plus real end-to-end integration tests with
  independent client processes.

**representative acceptance scenario:** Alice creates a group, adds Bob and
Carol; Carol goes offline; Alice and Bob exchange messages; Carol
reconnects and applies the required MLS updates and messages in order; Bob
is then removed and cannot decrypt messages produced in the new epoch.
restart one or more processes during transfer and drop an ACK to verify no
loss or duplicate display.

### M2: macOS graphical client

- reuse the Rust core for identity, MLS, encrypted persistence, and sync.
- design the graphical interface and core bindings before implementation.
- preserve the terminal client's delivery and storage guarantees.

### M3: iPhone client

- reuse the Rust core and portable encrypted-storage design.
- design iOS bindings, app lifecycle, and background behavior explicitly.
- review offline delivery and lock behavior under mobile OS restrictions.

### M4: Tor onion transport and storage endpoint

- add `transport-tor` (candidate: Arti); host the storage server behind a
  v3 onion service.
- preserve the same storage API, crypto state, and chat protocol.
- ensure no unintentional DNS/direct-network fallback; test reachability,
  reconnection, and leak boundaries.
- re-evaluate performance, mobile feasibility, metadata correlation, and
  operational security.

### M5: optional opportunistic P2P / multi-server

- direct peer sync via onion services when both clients are online.
- optional encrypted store-and-forward at independent servers;
  migration/replication across stores.
- backoff with jitter, offline queues, expiry, and anti-correlation
  safeguards.
- no assumption of timely delivery when peers do not overlap and no mailbox
  is available.

### M6: audio/video calls (separate project phase)

- E2EE call signaling within chat protocol: offer, answer, reject, join,
  leave, end, session expiry.
- independent media engine and media transport (`Tor TCP`, relay-based UDP,
  WebRTC/ICE).
- voice first (e.g. Opus), then video; evaluate latency, jitter, buffering,
  congestion and TCP head-of-line blocking in Tor.
- MLS-authenticated media key establishment / media E2EE; investigate
  SFrame and correct rekeying on membership changes.
- a direct UDP/WebRTC mode may expose IP addresses: **never silently
  downgrade anonymity**; explicit user consent for each less-private mode.
- call signaling needs near-real-time delivery; expired offers must not
  ring hours later.
- mobile background execution, push metadata exposure, and OS restrictions
  require separate design.

## 9. tests required from the beginning

- unit tests for framing, bounds, parsing, permissions, persistence and
  delivery state transitions.
- integration tests with a mock transport that injects disconnects, delays,
  partial writes, duplicate frames, failed ACKs, and reordered arrivals.
- adversarial server tests: forged envelopes, dropped/replayed commits,
  wrong KeyPackages, malicious ordering, deleted ciphertext.
- MLS tests across epoch changes, group membership operations, offline
  members, conflicting commits, and state restore.
- restart/crash tests at every significant durable-state transition; assert
  no false delivery receipts and no duplicate user-visible message.
- end-to-end test with multiple independent client processes and a real
  conventional TLS server; later repeat over Tor.
- verification UI tests must reject false claims of verified peer keys
  based only on server responses or a successful transport connection.

## 10. open questions / design risks

1. what degree of metadata privacy should MVP guarantee, given that the
   stage-1 server sees clients' IP addresses?
2. how are write capabilities distributed and revoked securely for the
   agreed single incoming queue per client?
3. which metadata is exposed by queue access and group fan-out, given the
   accepted shared-queue correlation? is public server access anonymous,
   invite-only, or rate-limited by bearer capabilities?
   a candidate answer, anonymous one-time tokens, is in the
   [backlog](docs/backlog.md).
4. what is the credential model for MLS group membership, and how do
   participants authenticate newly published KeyPackages?
5. what is the exact ordering/concurrency strategy for MLS commits and
   simultaneous membership changes?
6. how are one-time invitations encoded, authenticated, consumed, and
   revoked? how are contact setup, group Welcome messages, and rotated
   queue credentials handled when recipients are offline?
7. how many devices may share a user identity, if any? (MVP can explicitly
   support one device per identity.)
8. how are group history, expiration, local encryption, backup/restore, and
   device loss handled?
9. does the server provide push/long-poll events or only client polling?
   which metadata and timing leaks are acceptable?
10. what happens when the server behaves maliciously, is deleted, or
    refuses to deliver messages? cryptography prevents disclosure, **not**
    censorship or denial of service.
11. which open-source license and dependency-security/update policy should
    the project use?
12. what is the minimum protocol feature set that preserves future support
    for Tor and encrypted media signaling without adding unused complexity
    now?
13. which key verification value and display format should the clients
    use? may users send before the first comparison, and what happens when
    a verified key changes? how is current group membership checked?

## 11. engineering expectations

- prefer simple, explicit, reviewable Rust code and well-scoped traits.
- do not claim "anonymous" or "secure" without specifying the attacker
  model and limitations.
- no embedded decryption keys or secret material in server-side logs, API
  payloads, or source control.
- use widely reviewed standards and libraries; keep cryptographic
  integration isolated, testable, and fuzzable.
- make error handling, shutdown, resource limits, durable writes, and
  migrations explicit.
- record important choices as architecture decision records (ADRs).
- commit each completed design and development stage separately. explain
  why the stage's changes are needed in the commit message, following
  `AGENTS.md`.
- tests are mandatory for protocol and stateful operations.

## 12. first instruction to Codex CLI

> read `PROJECT.md` and treat it as an initial architecture draft, not a
> finalized implementation spec. **do not write code yet.** critically
> review the design, especially MLS group epoch ordering, identity and
> KeyPackage verification, queue authorization/unlinkability, crash-safe
> state transitions, and server metadata visibility. produce a short set of
> proposed ADRs, unresolved decisions, and a narrowly scoped first
> implementation milestone. wait for explicit approval before scaffolding
> or coding.

## 13. links and references

- [first chat design][first-chat-design]
- [first chat implementation plan][first-chat-plan]
- [design evidence](docs/evidence/01-design.md)
- [first-chat threat model](docs/threat-model.md)
- [first-chat protocol](docs/protocol.md)
- [first-chat storage](docs/storage.md)
- [design handoff](docs/handoff.md)
- [single incoming queue per client](docs/adr/0001-single-client-inbox.md)
- [contact invitations](docs/adr/0002-one-time-contact-invitations.md)
- [MLS specification (RFC 9420)](https://www.rfc-editor.org/rfc/rfc9420)
- [OpenMLS implementation](https://github.com/openmls/openmls)
- [Signal safety numbers][signal-keys]

[signal-keys]: https://support.signal.org/hc/en-us/articles/360007060632
[first-chat-design]:
  docs/superpowers/specs/2026-10-30-first-chat-design.md
[first-chat-plan]:
  docs/superpowers/plans/2026-10-30-first-chat.md
