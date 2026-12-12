# first private chat implementation plan

> for agentic workers: use superpowers:executing-plans for these tasks. use
> checkbox steps to track implementation and verification.

**goal:** prove encrypted MLS persistence and deliver a real direct chat
through two ncurses clients and a TLS queue service.

**architecture:** the approved five-crate workspace separates the core,
wire protocol, transport, server, and terminal interface. a profile worker
serializes core operations; only committed state can produce network or UI
acceptance events.

**tech stack:** Rust 1.99.1 on the observed host; minimum Rust 1.91.
OpenMLS 0.9.2, its Rust crypto and basic-credential providers 0.6, SQLite
provider 0.3, and rusqlite 0.37 with bundled SQLCipher. use Argon2id,
XChaCha20-Poly1305, SHA-256, rustls, serde, and native ncurses bindings.
pin the resolved graph in Cargo.lock; record deviations before use.

**spec:** [approved design][design], [protocol](../../protocol.md), and
[storage](../../storage.md). these documents are the authority.

## global constraints

- use ncurses on Linux and macOS, not an ANSI-only replacement.
- use one stable identity and one incoming queue per client.
- protect all application-managed private persistent data with encryption.
- do not store passwords or raw database keys, or expose them in reports.
- persist real MLS and application changes in the same transaction.
- first-use chat is unverified until independent manual comparison.
- authenticate key changes; do not silently merge a new pinned identity.
- keep source lines at most 75 characters and comment blocks at most three
  lines; function comments may use ten lines as an exception.
- commit each completed task with a summary, description, and why bullets.
- OS persistence and arbitrary deployment guarantees need separate
  evidence.

## review focus

- a failed transaction must not reuse an already-mutated MLS object.
- malformed wrapper costs must not trigger unbounded password derivation.
- stale verification UI must not confirm a newer key snapshot.
- replayed setup must not recreate a chat or consume another KeyPackage.
- peer text must not forge terminal status lines or escape the chat view.

each condition has a behavioral test in the task that owns it below.

## files and common interfaces

create workspace Cargo.toml, Cargo.lock, rustfmt.toml, and .gitignore. keep
Cargo caches and build output out of git. use Rust edition 2021.

the source units are:

- `crates/im-core/src/vault.rs`: protected profile files and transactions.
- `crates/im-core/src/mls.rs`: the borrowing provider and MLS operations.
- `crates/im-core/src/identity.rs`: signer binding and verification values.
- `crates/im-core/src/invite.rs`: exact signed invitation bytes.
- `crates/im-core/src/client.rs`: durable chat and mailbox operations.
- `crates/im-wire/src/lib.rs`: strict bounded request and response types.
- `crates/im-net/src/lib.rs`: stream connector, TLS, and framed requests.
- `crates/im-server/src/lib.rs`: persistent queue permissions and service.
- `crates/im-server/src/main.rs`: masked operator unlock and run command.
- `crates/im-tui/src/main.rs`: actual ncurses interface and profile worker.
- `scripts/prove_first_chat.py`: PTY process evidence without secret logs.
- `tests/linux/Dockerfile`: reproducible local Linux build and run.

use `Result<T>` with errors that contain no decrypted record or secret.
byte-oriented IDs and credentials use strict length-checked encodings. the
core owns a logical `Mailbox` interface. the transport implements it; the
domain never sees TCP, TLS, or ncurses handles.

## task 1: encrypted vault and real MLS transaction proof

**files:** create the workspace, core crate, vault, provider, and identity
modules. add `crates/im-core/tests/foundation.rs` and test support for
child-process termination. record results in `docs/evidence/02-storage.md`.

**interfaces:** produce `Vault::create(path: &Path, password: &[u8])` and
`Vault::open(path: &Path, password: &[u8]) -> Result<Vault>`. produce
`Vault::transaction<T>(operation) -> Result<T>` using one keyed rusqlite
connection. the closure borrows that same connection for the OpenMLS
provider and application SQL. produce stable identity loading and
`verification_code(local: &[u8; 32], peer: &[u8; 32]) -> Result<String>`.

- [x] write a failing test for wrong-password rejection and an encrypted
  real profile. check absent plaintext markers in all profile files.
- [x] run the focused test and retain the expected missing-behavior result.
- [x] implement the exact 96-byte wrapper and keyed database opening from
  the storage contract. reject malformed wrappers before KDF work.
- [x] write real two-participant MLS tests. reload both groups and decrypt
  a new message after reopening their encrypted profiles.
- [x] add transaction rollback tests that fail if a mutated group is
      reused. add child-process termination before and after commit; prove
      application records and working MLS ratchets recover together.
- [x] run `cargo test -p im-core --test foundation`, then `cargo test`.
      require passing normal, rollback, crash, and live-journal marker
      checks.
- [x] record the actual dependency graph, versions, commands, expected
      failures, successful results, and limits. commit this foundation
      task.

the tests may use generated synthetic data. never print raw test passwords,
identity secrets, invitation tokens, or captured private payloads.

## task 2: strict wire protocol and TLS queue service

**files:** create im-wire, im-net, and im-server crates. add wire tests,
`crates/im-server/tests/service.rs`, and encrypted server state storage.

**interfaces:** consume `Vault` from task 1. produce strict `Request` and
`Response` types, `read_frame(reader) -> Result<Request>` and bounded
`write_frame(writer, response) -> Result<()>` without socket assumptions.
produce `QueueService::handle(request: Request) -> Result<Response>` and
`RemoteMailbox::connect(endpoint, certificate_pin) -> Result<Self>`. the
latter implements the core's logical mailbox request interface.

- [x] write failing behavior tests for oversized headers before body read,
  unknown or duplicate fields, and response request-ID mismatches.
- [x] implement protocol version 1, length framing, strict schema parsing,
  and canonical base64url fields with the approved limits.
- [x] write service tests proving a writer cannot fetch, ACK, revoke, or
      manage another queue, and enrollment cannot read existing queues.
- [x] implement encrypted server initialization, capability hashes, scoped
  grants, expiry, quotas, idempotent put, and ACK tombstones.
- [x] write a real TLS test that rejects a wrong certificate pin and checks
      accepted ciphertext survives server-store reopen.
- [x] implement bounded TLS connections and masked server startup. private
      enrollment is shown only in an explicit setup view, never routine
      logs.
- [x] run `cargo test -p im-wire -p im-net -p im-server`, then
      `cargo test`. require real endpoint and durable-state assertions.
      commit the service.

## task 3: complete durable direct-chat core

**files:** implement core invitation and client modules. add
`crates/im-core/tests/direct_chat.rs` and integration tests using the real
TLS service from task 2. avoid a core-to-network dependency cycle.

**interfaces:** consume the vault, borrowing provider, and logical mailbox
trait. produce `Client::create_invitation() -> Result<String>`,
`Client::import_invitation(text: &str) -> Result<ChatId>`,
`Client::sync() -> Result<()>`,
`Client::send(chat: ChatId, text: &str) -> Result<MessageId>`, and
`Client::verify(chat: ChatId, snapshot: &str) -> Result<()>`. produce
immutable UI snapshots without private signing or read keys.

- [x] write failing tests for modified invitation bytes, wrong credential
  bindings, and importing a second identity through a used invitation.
- [x] implement the canonical signed invitation and transactional
  KeyPackage lifecycle from the protocol contract.
- [x] implement Welcome plus encrypted setup control data, one-time
  consumption, return credentials, and authenticated setup acceptance.
- [x] write a replay test: import and deliver setup twice, restart both
  profiles, and assert one chat with the original verification binding.
- [x] implement send, receive, durable outbox, deduplication, draft
      storage, setup progress, receipts, and server-accepted versus
      peer-received states.
- [x] add stale-display verification and key-replacement tests. invalid
      packets must neither set verified nor permanently block a pinned
      contact.
- [x] add basic real-service bidirectional text, restart/history, replay,
  malformed ciphertext, and grant-revocation tests.
- [x] run the direct-chat tests and the whole suite. commit the core slice.

full group UI and the larger delivery fault campaign remain later steps.
this does not permit weakening atomic writes or authentication here.

## task 4: real ncurses UI and independent-process proof

**files:** implement im-tui, PTY runner, Linux Dockerfile, usage docs, and
`docs/evidence/03-first-chat.md`. keep terminal capture in memory only.

**interfaces:** consume the task-3 client commands through one background
profile worker with bounded command and event channels. the UI renders only
immutable snapshots. the worker owns the vault and MLS state.

the TUI keys are `n` for new chat/import, `i` for create invitation, Enter
to open a selected chat or send a composed line, arrows for list selection
and scrolling, `v` for verification, Escape for back, and `q` to quit from
the list. text-entry views treat letters as input, not global shortcuts.
verification confirmation uses the displayed snapshot.

- [x] write a failing PTY scenario that starts an actual server and two
  actual TUI binaries, initializes profiles, shares an invitation in
  memory, selects the chat, and exchanges messages in both directions.
- [x] implement actual ncurses setup/unlock, list, import/export view,
  conversation, composition, verification, resize, and safe exit.
- [x] keep network polling and password derivation off the UI thread.
      sanitize remote control characters and keep status outside message
      text.
- [x] extend PTY evidence to compare both real verification codes and
      confirm through UI keys. restart both clients and prove saved
      history, verification, and one visible copy of each received message.
- [x] add a hostile-text UI test that cannot forge a verified status line.
  validate UTF-8 text, a narrow terminal, and a resize while composing.
- [x] run `cargo fmt --check`, `cargo test`, and the PTY runner natively.
  build and repeat the suite and actual PTY flow inside local Linux.
- [x] scan generated client and server files for independent plaintext
  markers and inspect actual allowed service fields in memory.
- [x] record sanitized results, native ncurses linkage, platform versions,
  and limits. commit the working direct-chat PoC and evidence.

## final review and completion audit

use a fresh code reviewer for the whole implementation against the approved
design, both contracts, threat model, and the five review-focus items. fix
important findings with failing regression tests followed by the focused
test and green whole suite. record any deferred minor items.

step one requires the approved design, this reviewed plan, and commits.
step two requires the real storage proof and its repeatable commands. step
three requires actual independent TUI processes on macOS and Linux, not
screenshots, mocks, or a compile-only result.

the final report maps all three steps to concrete evidence and commits. do
not mark the goal complete while an explicit required proof is missing.

## links and references

- [approved design][design]
- [protocol contract](../../protocol.md)
- [storage contract](../../storage.md)
- [threat model](../../threat-model.md)
- [coding rules](../../rules/code.md)

[design]: ../specs/2026-10-30-first-chat-design.md
