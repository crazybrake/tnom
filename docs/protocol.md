# first-chat protocol contract

## status

part of the M0 design approved by the owner on 2026-10-30. it defines
testable formats and transitions for the first chat. executable
interoperability evidence must still be produced.

## encoding and limits

all integer lengths in binary encodings are unsigned big-endian values.
all timestamps are Unix seconds. obtain random identifiers and secrets
from the operating system random source.

each service frame is a four-byte length followed by one UTF-8 JSON
object. the length excludes its own four bytes. reject zero-length frames
and lengths above 262144 bytes before reading or allocating the body.
accept only protocol version 1 and a single matching response per request.

use strict schemas: reject unknown fields, duplicate fields, wrong types,
trailing data, and nesting beyond the decoder's fixed bound. binary JSON
fields use base64url without padding. require a canonical base64 encoding.
cryptographic signatures never cover an arbitrary JSON serialization.

requests have `version`, `request_id`, and a tagged `operation`. responses
have `version`, `request_id`, and exactly one tagged result or error.
request IDs are unsigned 64-bit values scoped to the connection. a
connection carries one outstanding request at a time in the first version.

limits are:

- maximum encoded frame: 262144 bytes.
- maximum opaque envelope: 131072 bytes before base64 encoding.
- maximum message text: 32768 bytes of valid UTF-8.
- maximum invitation input: 65536 ASCII bytes, including its prefix.
- maximum invitation KeyPackage: 16384 bytes of exact MLS TLS encoding.
- maximum service endpoint in an invitation: 1024 UTF-8 bytes.
- maximum fetch batch: 32 envelopes.
- maximum pending queue entries: 1000; maximum retention: seven days.
- maximum concurrent service connections: 64; request timeout: 10 seconds.

network timeouts are absolute budgets, not renewed per socket call.
connection attempts, DNS waiting, and the TLS handshake share a client
connection budget. request writes and the complete response share one
request budget. the server starts a new budget for each request and its
response. client synchronization also applies one outer network budget
and bounded post work so draft, send, and quit commands can run.

reject messages whose encoded inner payload exceeds the envelope limit,
even when their text fits the text limit. malformed input errors must
never echo the rejected body, secrets, or decrypted data.

## queue capabilities

queue IDs are 16 random bytes. read/manage capabilities, write grants,
enrollment credentials, and envelope IDs are each 32 random bytes.
grant IDs are 16 random bytes and identify revocable grant records.

the server stores hashes of capabilities and enrollment secrets. it keeps
these records inside its encrypted database. raw capabilities travel only
inside authenticated TLS connections and encrypted client storage.

enrollment allows bounded queue creation. it does not give read, ACK, or
manage rights to any existing queue. a read/manage capability belongs to
one queue. a write grant authorizes put into one queue and has an expiry.
revoking one grant does not change other grants or queue read rights.

the service operations are:

- `create_queue(enrollment)`: return a new queue ID and read/manage
  capability. reject queue creation after the configured enrollment quota.
- `create_grant(queue, read, expires_at)`: return a grant ID and write
  secret. expiry cannot exceed the server's configured retention policy.
- `revoke_grant(queue, read, grant_id)`: revoke that queue's grant.
- `put(queue, write, envelope_id, payload)`: persist the bounded opaque
  payload before returning accepted. reject a revoked or expired grant.
- `fetch(queue, read, limit, after_position)`: return up to 32 pending
  entries after that position, with
  envelope ID, delivery position, stored time, and opaque payload.
- `ack(queue, read, envelope_id)`: remove the pending entry idempotently.
  ACK does not assert peer decryption or a human reading the message.

`after_position` is an optional unsigned cursor, defaulting to zero.
reject values above the signed 64-bit database position range. clients
advance through nonempty pages and return to zero after an empty page.
this lets a required commit pass a full page of future-epoch messages
without ACKing or dropping those messages. the cursor is transport state,
not an authenticated group order or authority decision.

for an honest server, repeated put of the same queue, envelope ID, and
payload is idempotent. reuse with different payload bytes returns conflict.
retain an envelope hash tombstone until its original retention deadline,
including after ACK, so a lost put response cannot recreate an ACKed item.

the queue owner can ACK only that queue. an unknown envelope ID is an
idempotent no-op. all rejected writes and permission checks must leave
durable queue contents unchanged.

## one-time invitation format

the text is `im1:` followed by base64url of the binary invitation without
padding. the signature is standard Ed25519 over the complete unsigned
binary part, in this exact order:

1. eight ASCII bytes `IMINV001`.
2. invitation ID: 32 bytes.
3. issued time and expiry: two unsigned 64-bit integers.
4. inviter identity public key: 32 bytes.
5. endpoint length: unsigned 16-bit integer, then endpoint UTF-8 bytes.
6. TLS server certificate SHA-256 pin: 32 bytes.
7. inviter queue ID: 16 bytes.
8. inviter-issued write grant secret: 32 bytes.
9. KeyPackage length: unsigned 32-bit integer, then its MLS TLS bytes.
10. Ed25519 signature: 64 bytes, excluded from the signed portion.

the fixed fields and lengths must consume all decoded bytes. reject
trailing bytes, invalid time ranges, oversized fields, the wrong suite,
and an invalid KeyPackage or invitation signature. validate the MLS
credential identity and signature key against the inviter public key.

the default invitation lifetime is 24 hours and cannot exceed its
KeyPackage lifetime or the write grant expiry. allow at most five minutes
of future clock skew for the issued time; never extend an expired invite
because of the skew allowance.

an invitation is self-authenticated by the identity key it contains.
real-world identity still needs independent comparison. sharing this
bearer invitation before use can let another person win the first use.

## direct group and setup exchange

Bob imports Alice's invitation and creates the two-member MLS group.
Bob is the creator and commit authority. use a random 32-byte group ID,
the standard selected suite, and the ratchet tree extension for Welcome.

Bob validates Alice's KeyPackage and pinned inviter key before adding her.
he creates a grant on his own queue for Alice. save the group, contact
setup record, and outgoing setup envelope atomically before put.

the service payload for setup is a bounded wrapper containing the exact
Welcome bytes and an MLS-encrypted application control message. the
wrapper's type tag is only a parsing hint, not an authorization statement.

the encrypted control message contains version, kind `setup`, a random
32-byte setup ID, invitation ID, creator identity, return queue ID, and
return write grant with its expiry. service endpoint and TLS pin are the
same configured service in the first-chat scope. no return credential is
visible as a plaintext wrapper field.

Alice stages the Welcome using her outstanding KeyPackage, validates its
exact two-member roster and identity bindings, joins, and decrypts the
control message. the invitation ID, creator identity, and sender must
match that authenticated group and pending invitation record.

in one transaction, Alice stores the group, pins Bob as an unverified
contact, consumes the invitation, saves return delivery data, and queues
an MLS-encrypted `setup_accepted` control message bound to the setup ID.
only then can she ACK the service entry and submit the acceptance.

Bob shows setup as pending until a valid acceptance from Alice arrives.
he does not submit user text before acceptance. both users may type drafts
while setup is pending. reception and retries do not ask for extra contact
approval.

exact repeats of an accepted setup use its durable setup ID and payload
hash to return the existing chat and resend the existing acceptance
envelope. they must not consume a second KeyPackage, reset verification,
or create another group. changed setup content cannot use that shortcut.

## application messages and receipts

the MLS application payload is a bounded strict JSON object containing
`version`, `kind`, and `message_id`. message IDs are 32 random bytes.

the supported kinds are `setup`, `setup_accepted`, `text`, and `receipt`.
`text` also carries UTF-8 `text` and a sender timestamp. timestamps are
display data, not trusted ordering or replay protection. `receipt` carries
the acknowledged message ID. MLS supplies authenticated group and sender
context; no server-provided display name can override it.

accept receipts only from the intended peer in the same authenticated
group and only for that peer's outstanding message. receiving a receipt
never triggers another receipt. a service put response sets only the
server-accepted state.

outgoing text states are composed, encrypted and durable, server accepted,
and peer received. retry the same durable ciphertext and envelope ID.
never recreate an MLS ciphertext merely because put timed out.

incoming processing records authenticated message IDs before ACK. a
duplicate has no second visible history entry or duplicate semantic
effect. resend an already queued receipt when needed, without inventing
an acknowledgement of content that has never been durably accepted.

if setup or a required epoch is not available, keep the bounded ciphertext
pending and do not acknowledge it as processed. apply it only after the
required authenticated group state exists. expose retention and pending
limits instead of allowing an unbounded backlog.

invalid input may be recorded as a durable rejection with its payload
hash and a non-secret reason. only after that record is durable may an
ACK discard it from the transport queue. a rejection must never create
history, a receipt, consumed invitation state, or trusted identity state.

## identity verification contract

the proposed code is SHA-256 over these bytes:

1. the ASCII domain `im-peer-verification-v1` and one zero byte.
2. the lexicographically smaller 32-byte identity public key.
3. the lexicographically larger 32-byte identity public key.

reject equal or malformed keys. display all 64 lowercase hexadecimal
characters, grouped in fours. the grouping does not change the value.
save the exact compared key pair and display version with local verified
status; never save only a Boolean next to a user-controlled name.

manual confirmation must name the displayed key snapshot. if the current
snapshot differs, reject that confirmation and show the current value.
verification on one device is a local action, not a server-authorized
property. ordinary MLS epoch updates do not change this identity code.

the owner-approved M0 policy permits sending before comparison while
clearly showing unverified status. an authenticated identity replacement
blocks the old chat and requires a new invitation and comparison.

## group state contract

validate every staged member's credential and signing key against pinned
identity policy before merging. only the creator can commit a membership
or credential change in this version. authenticate and authorize a change
before recording it as an identity replacement attempt.

reject in-place replacement, preserve the old group, and record a blocked
key-change event in a separate transaction. an invalid unauthenticated
packet cannot make a contact permanently blocked. adopting a new identity
requires a new invitation and independent verification of the new chat.

creator-offline operation, pending proposals, epoch gaps, and conflict
handling follow the reviewed design. a queue position never authorizes
a membership decision or resolves a fork.

## evidence needed

the implementation must prove byte limits, exact parsing, canonical
invitation signatures, setup idempotency, queue permission separation,
authenticated receipt transitions, and snapshot-bound verification.

the independent-process TUI runner must compare real generated codes in
memory. it must not mark verification through a hidden test-only API.
keep private payloads, passwords, and terminal captures out of reports.

## links and references

- [project](../PROJECT.md)
- [first-chat design][first-chat-design]
- [storage contract](storage.md)
- [threat model](threat-model.md)
- [MLS specification](https://www.rfc-editor.org/rfc/rfc9420)

[first-chat-design]:
  superpowers/specs/2026-10-30-first-chat-design.md
