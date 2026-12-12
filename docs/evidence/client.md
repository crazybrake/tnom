# durable direct-chat core evidence

## scope

the client uses real OpenMLS groups and SQLCipher profiles. every MLS
operation loads a group inside the vault transaction. no group is cached
across operations. outgoing ciphertext is returned only after its ratchet,
history, and immutable outbox commit together.

the tests in im-evidence compose public client APIs with the actual queue
service. the direct tests use an in-process mailbox for precise fault
injection. the separate TLS test uses real sockets and the production
rustls adapter. neither substitutes an in-memory MLS provider.

## commands

```sh
TERM=xterm cargo test --locked -p im-evidence --test direct_chat
TERM=xterm cargo test --locked -p im-evidence --test tls_chat
TERM=xterm cargo test --locked -p im-core --test invites
TERM=xterm cargo test --locked -p im-core --lib chat_crypto
```

the native runs used Homebrew Rust 1.99.1 on Darwin arm64. the dependency
cache was already populated, so the actual commands added `--offline` and
set `CARGO_HOME=/private/tmp/im-cargo-home`. real socket tests required
permission to bind loopback outside the execution sandbox.

## behavioral checks

the direct-chat suite checks:

- one invitation creates one two-member chat, with matching initially
  unverified identity codes and bidirectional Unicode text.
- local comparison, history, and drafts survive encrypted-profile reopen.
- service acceptance is distinct from an authenticated peer receipt.
- replayed setup and ciphertext do not duplicate chats or visible text.
- a consumed invitation cannot add another identity.
- a failed send rolls back the real sending ratchet, history, and draft
  change; a later message remains decryptable by the peer.
- a failed receive neither emits a receipt nor ACKs its service entry;
  retry after removing the storage fault accepts exactly one message.
- an actual authenticated signing-key replacement blocks sending and
  confirmation, preserves the old code, and stays blocked after restart. a
  modified replacement packet cannot block the verified contact.
- the owner retains the ID and capability data needed to revoke an
  invitation grant; a revoked grant cannot finish setup.
- lost put responses retry the same envelope ID and exact ciphertext,
  including after the recipient has already ACKed the service entry.
- a repeated authenticated application ID reuses its original durable
  receipt and creates no second history entry.
- a full page of future-epoch packets does not hide the required creator
  commit. all 32 messages apply after that commit, without early ACK.
- authenticated text that precedes setup acceptance stays pending, survives
  client reopen, and is delivered exactly once after acceptance.
- one failed transport turn makes one post attempt for 20 queued messages,
  then allows the same client to save a draft.
- expired and revoked routes reject new sends, preserve drafts and queued
  history, and expose typed delivery problems after profile reopen.

the real TLS test closes both clients and the encrypted service store while
one message is server accepted and another exists only in a durable client
outbox. reopening with the stored certificate preserves the pin,
verification, history, draft, and both delivery paths. both peers exchange
new messages after this restart. closed application files are scanned for
independent synthetic plaintext markers.

the invitation suite checks the exact signed binary format, canonical
encoding, field limits, time bounds, credential and KeyPackage binding,
invalid signatures, suites, trailing bytes, and password-protected
KeyPackage persistence.

the crypto adapter suite checks real groups, creator authority, exactly two
members, signed replacement commits and proposals, forged changes, future
epochs, bounded out-of-order decryption, and SQL storage errors. a storage
error remains retryable; it is not classified as a disposable invalid
packet.

## observed regressions

the initial four client scenarios failed at explicit missing-feature stubs.
after implementation, all four passed. later failing behavioral tests
exposed three additional issues:

1. grant IDs were discarded after creation, preventing owner revocation.
   they are now saved with the issued grant and inbound contact route.
2. an authenticated duplicate ID with new ciphertext did not retry the
   receipt. a durable hash-to-reply mapping and message-bound receipt
   relation now preserve and retry the original envelope.
3. 32 future-epoch packets hid a later commit behind the first fetch page.
   the bounded optional fetch cursor now visits later pages and wraps after
   an empty page. pending entries remain unacknowledged.

the independent review added setup-order, bounded-work, and expiry/status
regressions. their failures and fixes are recorded in the review report.
each regression was observed failing before its fix and then passing.
compiler and formatting failures are not counted as behavioral failures.

## limits

the test-only sixth workspace crate avoids a production core-to-network
dependency cycle. it does not add a runtime service or protocol role.

the application record is one bounded encrypted JSON value alongside the
actual MLS tables. this preserves transaction atomicity but costs O(n)
record updates and limits the serialized application state to 16 MiB. the
PoC also bounds chats, invitations, pending outbox, and replay records.
write grants expire within seven days; renewal is later work.

these tests prove core and real TLS behavior. actual ncurses processes,
Linux execution, and the final review require their separate evidence.
application marker scans do not prove protection against arbitrary host
swap, dumps, terminal recording, power failure, or hostile old backups.

## links and references

- [direct-chat tests](../../crates/im-evidence/tests/direct_chat.rs)
- [real TLS chat test](../../crates/im-evidence/tests/tls_chat.rs)
- invitation tests: `crates/im-core/tests/invites.rs` (removed later)
- [crypto adapter tests](../../crates/im-core/src/chat_crypto/mod.rs)
- [client API](../../crates/im-core/src/client.rs)
- [protocol](../protocol.md)
- [storage](../storage.md)
- [foundation evidence](02-storage.md)
- [service evidence](service.md)
- [independent review and fixes](review.md)
- [complete terminal and platform proof](03-first-chat.md)
