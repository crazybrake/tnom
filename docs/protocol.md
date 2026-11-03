# chat protocol contract

## status

version 2. it replaces the first-chat queues and grants with one log for
each chat and one identity for each chat. see
[ADR 0004](adr/0004-identity-and-log-for-each-chat.md). there is no
compatibility with version 1, its profiles, or its codes.

## encoding and limits

all integer lengths in binary encodings are unsigned big-endian values.
all timestamps are Unix seconds. obtain random identifiers and secrets
from the operating system random source.

each service frame is a four-byte length followed by one UTF-8 JSON
object. the length excludes its own four bytes. reject zero-length frames
and lengths above 262144 bytes before reading or allocating the body.
requests and responses have `version: 2`. the server refuses any other
version with `invalid`.

use strict schemas: reject unknown fields, duplicate fields, wrong types,
and trailing data. binary JSON fields use base64url without padding, in
the canonical form.

limits are:

- maximum encoded frame: 262144 bytes.
- maximum record: 131072 bytes before base64 encoding.
- maximum message text: 32768 bytes of valid UTF-8.
- maximum join request: 8192 bytes.
- maximum fetch batch: 32 records or join requests.
- record retention: 14 days. each log keeps at most 64 MiB of payload,
  and the oldest records go first.
- each join box: at most 64 open requests.
- maximum concurrent service connections: 64; request timeout: 10 seconds.

## operations

the server stores SHA-256 hashes of tokens and never the tokens. log and
box IDs and all tokens are random 32-byte values.

| operation | access | reply |
| --- | --- | --- |
| `check_enrollment` | enrollment token | `done` |
| `create_log` | enrollment token | `log` with the log ID |
| `append` | write token | `appended` with the sequence number |
| `fetch` | read token | `records` and the oldest number |
| `create_join_box` | enrollment, manage token | box ID, write token |
| `post_join` | box write token | `posted` with the request number |
| `fetch_joins` | manage token of the box log | open requests |
| `close_join_box` | manage token of the box log | `done` |

- `create_log` takes the three token hashes and the start epoch.
- `append` with `commit_epoch` is a commit. the server accepts it only
  when the value equals the current epoch of the log, then adds one. any
  other value gets `stale_epoch`. a record with no `commit_epoch` is an
  ordinary record.
- `post_join` to a closed box gets `closed`. a request above the limit
  gets `invalid`, and a full box gets `quota`.
- the server knows no members, names, or links between logs.

## contact code

the text is `im:` and the canonical base64url form of:

1. the magic `IMCON001`.
2. the expiry, 8 bytes. a code lives 24 hours.
3. the server pin, the join box ID, and the box write token, 32 bytes
   each.
4. the join secret, 32 bytes.
5. the endpoint length, 2 bytes, and the UTF-8 endpoint, 1 to 1024 bytes.

reject a code that is not canonical, has trailing data, or is expired.

## direct chat setup

1. the creator makes a new identity, an MLS group with only this member,
   a log, and a join box. the group context holds the extension
   `im.group.v1` (type `0xF0A1`) with the log ID and the read and write
   tokens. the creator keeps the manage token.
2. the joiner makes a new identity, an MLS key package that lists the
   extension type, and a reply log.
3. the joiner posts the join request to the box. the request is JSON with
   the key package and the reply log, sealed with XChaCha20-Poly1305. the
   key is SHA-256 over `im-join-request-v1`, one zero byte, and the join
   secret. a random 24-byte nonce comes first.
4. the creator opens the first valid request, adds the key package, and
   appends the commit with `commit_epoch: 0`. it saves the pending commit
   and the welcome before the append, so that a stop repeats only the
   missing steps.
5. the creator appends the welcome to the reply log and closes the box.
6. the joiner reads the welcome, joins, and reads the log ID and tokens
   from the group state.

a second request is not added, because the box is closed and the chat is
ready. a joiner that gets `closed` reports that the code was used.

## messages and receipts

- application data is JSON inside MLS application messages. a text has a
  random 16-byte message ID, the text, and a timestamp. a receipt names
  the message ID.
- each client reads its chat log in order from its cursor. it skips its
  own records by number, because MLS cannot decrypt own messages. a record
  that does not decrypt is skipped and does not stop later records.
- a text is stored once by message ID, and the receiver sends a receipt.
- the cursor, history, and outbox change in one vault transaction.
- if the oldest record on the server is newer than the cursor plus one,
  the chat gets the problem `retention expired`.

## identity verification contract

the code is SHA-256 over:

1. the ASCII domain `im-peer-verification-v1` and one zero byte.
2. the lexicographically smaller 32-byte signature key of the chat.
3. the lexicographically larger 32-byte signature key of the chat.

display all 64 lowercase hexadecimal characters in groups of four. each
chat has its own keys, so each chat has its own code. save the exact
compared key pair with the verified status. a confirmation must name the
displayed code; a changed code rejects it.

## group state contract

the credential of each member is a `BasicCredential` that holds the
signature key of that chat. only the creator commits in a direct chat.
an authenticated key replacement blocks the chat and needs a new contact
code and a new comparison. a log number never authorizes a membership
decision.

## links and references

- [project](../PROJECT.md)
- [groups design][groups]
- [ADR 0004](adr/0004-identity-and-log-for-each-chat.md)
- [storage contract](storage.md)
- [threat model](threat-model.md)
- [MLS specification](https://www.rfc-editor.org/rfc/rfc9420)

[groups]: superpowers/specs/2026-11-03-groups-design.md
