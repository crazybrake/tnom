# device lifecycle and verifiable state

## status

draft for owner review, 2026-12-03. the owner requested a draft after a
comparison of Keybase architecture with tnom. the proposals below are not
accepted decisions or an implementation plan. merging this draft does not
accept its proposals; acceptance needs an explicit status update after
discussion.

this record proposes a direction for later work. it does not change the
scope or the scenario marks of [release 0.1](../release.md). device removal
and profile backup remain outside that release. it does not replace
[ADR 0004](0004-identity-and-log-for-each-chat.md).

## context

Keybase separates device and identity management from the applications that
use it. its signed histories, device revocation, recovery mechanisms, and
separate application keys are useful reference points. its public identity
directory and team key hierarchy are not a template for an anonymous MLS
messenger.

tnom already has a shared Rust core, MLS for direct chats and groups,
signed device bindings, a self group, transfer of chats and history, and
synchronization of own data. these are existing mechanisms, not new work
proposed by this record. see the [feature map](../features.md#devices) and
the [model](../model.md).

the main gaps are a complete device removal flow, primary handover, and a
recovery policy. the clients also check chat history and compare signed
token-key lists of gateways, but those checks have stated limits.
encryption does not by itself prove that a server supplied complete or
consistent state.

## proposed decision

### preserve the privacy and protocol boundaries

keep an independent member identity and credential for each chat, as
required by ADR 0004. a shared internal service must not expose a common
person or device identifier across chats. no mandatory public identity
directory, social proof, or globally visible device chain is proposed.

keep MLS as the messaging key protocol. do not replace it with persistent
per-user or per-team encryption keys to simplify history access. forward
secrecy and post-compromise security depend on key updates, secret
deletion, endpoint state, and the recovery policy, not only on the choice
of MLS.

keep independently deployable gateways and the separation of transport from
application logic. Tor remains a separate transport work item. this record
does not select I2P or add a transport to the roadmap. encryption and
separate chat identities do not hide network addresses, timing, or traffic
correlation.

### complete device removal before extending recovery

provide a complete operation to remove an own device, including a device
that will never connect again. use the existing membership rules and crypto
operations where they fit; do not remove the whole person when only one
device must go.

the operation must cover the self group, each affected chat, and the server
credentials known to the removed device. determine which read, write, and
manage tokens need rotation. keep durable progress so that a restart or an
unavailable gateway does not turn partial removal into a reported success.

provide an explicit primary handover. distinguish removal of an ordinary
device from loss or compromise of the primary and its authority keys.
define how remaining devices recover that authority, and whether peer
action or verification is needed. removing one MLS leaf alone is not a
complete policy for compromised authority keys.

a removed device can retain plaintext, history, and keys it already
obtained. the promise concerns future access after the required changes
take effect. the interface must show pending work and the point at which
removal is complete.

### make device security history verifiable and useful

show a history of device authorization, removal, and primary handover on
own devices, with the author, device, and available time information. a
displayed time is not independent trusted time.

first assess what the authenticated MLS commits and self log already prove.
add a separate signed chain only if it closes a specific gap that those
mechanisms cannot close. keep the history inside the own-device boundary;
do not publish a global chain or reuse a chat identity across groups.

notify own devices when a device is linked and offer a path to Devices.
keep this distinct from repeated device events in every chat. the
[device-event backlog item](../backlog.md#device-events-in-each-chat)
remains a proposal whose exact view behavior needs discussion.

a valid signature proves authorization by a key; it does not prove the
owner's intent when an unlocked device was misused. a signed history also
does not prove freshness or completeness without a comparison point. state
these limits in the design and the interface.

### separate history restore, identity recovery, and live access

treat these as three separate capabilities:

- archive restore makes old messages and own data readable.
- identity recovery establishes which former identity, if any, a restored
  device may claim.
- live access admits that device to current chats and obtains usable
  gateway credentials.

follow the
[backup backlog item](../backlog.md#a-backup-of-a-profile-and-its-restore):
restore an archive read-only first, then use a surviving own device or an
explicit peer-assisted flow to regain live access. do not resume a stale
MLS snapshot as current state or silently restore a revoked device's
access.

use an independently encrypted, versioned archive with an explicit key and
password policy. a long-lived archive preserves old plaintext even after
MLS secrets are deleted. document that exposure and the retention policy. a
paper key is a candidate recovery authority, not an accepted format or a
reason to derive every application key from one permanent secret.

define identity continuity, renewed verification, rollback handling, and
the authority of a stolen archive before implementing recovery. possession
of an archive must not silently override a later revocation.

### strengthen existing consistency checks before a global directory

build on the
[chat hash chain](../protocol.md#hash-chain-and-history-checks) and the
[gateway key checks](../features.md#key-consistency-client). distinguish
chat-history consistency, gateway token-key consistency, and own-device
authorization; one mechanism does not prove all three.

address the known limits in the
[threat model](../threat-model.md#t3-server-replay-epoch-gap-or-fork) and
[gateway split-key model](../threat-model.md#a3-a-hostile-operator-splits-the-token-key):
chat claims outside the retained window, incomplete history, and different
key lists issued with increasing counters.

consider a verifiable sequence of gateway key changes and comparison of
checkpoints between clients. decide the attack, observation path, and
privacy cost before selecting a chain, Merkle tree, witness, or gossip
protocol. an isolated client cannot detect every split view, and clients
cannot force a server to deliver data.

### keep application keys and storage lifecycles separate

keep file ciphertext outside the message log, as already proposed in
[files and pictures](../backlog.md#files-and-pictures). a file has its own
random encryption key; its reference and decryption material travel inside
an encrypted chat record.

for future key derivation, use established mechanisms with explicit purpose
and version labels. document key owners, recipients, lifetime, rotation,
and recovery for messages, files, archives, and any future signatures. the
current code already uses purpose labels; this proposal is not a finding
that domain separation is absent.

reuse the core and authorization rules without adding a universal
persistent encryption key. do not add KBFS, encrypted Git, standalone
document signing, or a desktop daemon as part of this direction. a new
service needs a concrete use case and its own design.

## alternatives

1. adopt a Keybase-style global identity platform. this would offer common
   discovery and recovery across applications, but would conflict with
   per-chat unlinkability and add services beyond the messenger's present
   needs. not recommended.
2. complete and strengthen the existing MLS and per-chat model. this reuses
   the core and keeps the privacy boundary, but requires explicit work on
   partial removal, recovery authority, and consistency limits. recommended
   for discussion.
3. add only a Devices removal button and keep the rest implicit. this is
   smaller, but can report success while a lost device retains access in
   some chats or can exercise authority that was not revoked. not
   recommended as the security contract.

## consequences

if accepted, this direction gives device removal and recovery a clear
security contract without introducing a public user identity. the work can
use existing core boundaries instead of starting a new platform.

it also adds state that must survive crashes: removal progress, primary
handover, security history, and any consistency checkpoints. these need
storage versions, mixed-client rules, and bounded resource use. new records
must preserve the compatibility contract of release 0.1.

recovery improves availability but creates another long-lived secret and
another route to old plaintext. signed histories improve accountability but
do not stop a compromised authorized endpoint or guarantee server
availability.

## suggested order and open decisions

the suggested order after the existing release commitments is:

1. device removal, credential rotation, and primary handover.
2. own-device security history and notices, reusing authenticated state.
3. archive restore and identity recovery.
4. stronger gateway consistency checks.
5. file exchange with independent keys and storage.

this order is a recommendation, not an approved schedule. security history
can be designed with removal where the same state is needed. protocol and
storage changes need a feature design and plan before implementation.

the owner discussion must settle:

- who can remove a device or take over from a lost primary, especially
  after authority-key compromise.
- which access must stop at each step, how partial removal is shown, and
  how obsolete clients are handled.
- whether existing MLS and self-log evidence is sufficient for device
  history, and what extra checkpoint is needed.
- whether recovery preserves former chat identities, requires new peer
  verification, or offers separate flows for each case.
- what a stolen archive or recovery key authorizes after a later
  revocation.
- which split-view attack deserves the next consistency mechanism and who
  can compare its checkpoints without linking chats.

the existing backlog items remain the task source. this draft does not mark
them done, accept their unresolved choices, or change the priority of
current release work.

## verification requirements for later designs

the following are proposed acceptance scenarios, not results of tests run
for this draft:

- an offline removed device cannot decrypt future traffic or use superseded
  credentials after removal completes; already obtained data remains
  readable.
- removal resumes after a crash and across unavailable gateways, without a
  false completion claim.
- primary handover and the lost-primary path have explicit authorization
  checks and tests for stale or conflicting requests.
- a new-device notice reaches own devices; a forged or replayed
  authorization cannot create an accepted device.
- archive restore cannot roll live MLS state back, undo a later revocation,
  or silently reinstate old server credentials.
- each proposed consistency mechanism has an adversarial split-view test
  and a test of its documented detection limits.
- observable keys, identifiers, and security-history records do not
  introduce a cross-chat identity.

## links and references

- [per-chat identity decision](0004-identity-and-log-for-each-chat.md)
- [model of chats, people, and devices](../model.md)
- [runtime architecture](../architecture.md)
- [feature map](../features.md)
- [storage contract](../storage.md)
- [threat model](../threat-model.md)
- [backlog](../backlog.md)
- [release 0.1](../release.md)
- [Keybase signature chains and server trust](https://book.keybase.io/docs/server)
- [Keybase team and application keys](https://book.keybase.io/docs/teams/crypto)
- [MLS, RFC 9420](https://www.rfc-editor.org/rfc/rfc9420.html)
- [HKDF, RFC 5869](https://www.rfc-editor.org/rfc/rfc5869.html)
