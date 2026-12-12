# first-chat design evidence

## current result

the owner explicitly approved M0 on 2026-10-30. the design, independent
builder check, and self-reviewed implementation plan are complete.
executable evidence is recorded in the implementation reports below.

the first implementation task now has native executable foundation
evidence. the owner installed Rust separately during this work.

## scope and acceptance

the requested goal is the first three proposed steps with evidence:

1. complete the PoC design, including verification, group authority,
   ordering, persistence, and acceptance criteria.
2. prove real OpenMLS and SQLCipher share crash-safe persistent state.
3. deliver and demonstrate two ncurses clients talking through a server.

the design specifies separate proofs for application file encryption,
actual MLS operations, transaction rollback, child-process crash recovery,
independent client processes, and native macOS and Linux execution.

## independent builder check

a fresh Rust and security reviewer read the design, project, and ADRs. the
reviewer was asked which important unanswered questions would prevent an
implementation plan. the reviewer did not edit project files.

the review raised two questions:

- what authenticates a replacement identity key as belonging to an existing
  contact?
- may the service observe standard MLS group IDs, epochs, and message
  types, or is a second encryption layer required?

the revised design answers both. the first chat rejects in-place identity
rotation and reports authenticated replacement attempts for pinned group
members. an arbitrary server assertion cannot change trusted identity. the
draft explicitly proposes allowing standard MLS header metadata. the owner
approved these policy choices as part of M0.

## observed toolchain and host

read-only checks on 2026-10-30 returned:

```text
uname -srm
Darwin 25.6.0 arm64

command -v rustc cargo
/opt/homebrew/bin/rustc
/opt/homebrew/bin/cargo

rustc --version
rustc 1.99.1 (58cf8f9c3 2026-10-13) (Homebrew)

cargo --version
cargo 1.99.1 (5f94df478 2026-08-27) (Homebrew)

docker info --format '{{.OSType}} {{.Architecture}}'
linux aarch64

fdesetup status
FileVault is On.

sysctl vm.swapusage
vm.swapusage: total = 3072.00M  used = 1626.25M
free = 1445.75M  (encrypted)
```

the swap result is wrapped above for readability. it is an observation at
the time of the check, not a fixed deployment value. initial sandboxed host
and Docker queries failed; authorized read-only checks succeeded.

these checks show a usable native compiler and local Linux engine. they do
not prove that the project builds or runs on either platform. those checks
belong to steps two and three.

FileVault and encrypted swap are relevant environment evidence. they do not
prove that all OS dumps, hibernation, terminal recordings, or future
deployment configurations satisfy the disk requirement.

## dependency research

the published OpenMLS SQLite provider source specifies version 0.3.0, Rust
1.91 or later, and rusqlite 0.37. the application must unify its SQLCipher
feature selection with that dependency graph. a Rust compiler version alone
does not establish compatible native libraries.

SQLCipher's design documents encrypted database and journal pages, and the
need to disable other file-based temporary stores. application and MLS
atomicity is an experiment to run, not a conclusion from those docs.

## implementation evidence

- the reviewed protocol and storage contracts define exact invitation and
  wrapper bytes, queue rights, setup acceptance, receipts, verification
  snapshots, and transaction boundaries. the implementation and its
  regressions are recorded in the client evidence.
- the supporting STRIDE analysis maps threats to required behavioral
  proofs. use the evidence reports and executable tests for actual results,
  rather than treating a threat-model requirement as passing evidence.
- owner approval is recorded above; it no longer blocks implementation.
- the self-reviewed implementation plan defines task interfaces, owned
  files, behavioral tests, completion checks, and the final code review.
- executable protocol, server, client, and terminal proofs have separate
  evidence reports linked below.

the foundation is recorded in the storage evidence below. the terminal
report tracks the final cross-platform completion status.

## links and references

- [design][first-chat-design]
- [implementation plan][first-chat-plan]
- [threat model](../threat-model.md)
- [protocol contract](../protocol.md)
- [storage contract](../storage.md)
- [native storage evidence](02-storage.md)
- [service evidence](service.md)
- [client evidence](client.md)
- [terminal evidence](03-first-chat.md)
- [project](../../PROJECT.md)
- [published SQLite provider source][sqlite-provider-source]
- [SQLCipher design](https://www.zetetic.net/sqlcipher/design/)

[first-chat-design]:
  ../superpowers/specs/2026-10-30-first-chat-design.md
[first-chat-plan]:
  ../superpowers/plans/2026-10-30-first-chat.md
[sqlite-provider-source]:
  https://docs.rs/crate/openmls_sqlite_storage/0.3.0/source/Cargo.toml
