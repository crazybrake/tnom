# TLS queue service evidence

## result

at service commit `ffdab50`, the native workspace passed 51 tests and one
explicit child helper remains ignored at top level. that helper is run by
the foundation crash tests. formatting and clippy with denied warnings also
pass.

these checks prove the queue and TLS building blocks. the later complete
chat and platform results are recorded in the terminal evidence report.

## commands and environment

```sh
export CARGO_HOME=/private/tmp/im-cargo-home
cargo test --offline --workspace
cargo fmt --all --check
cargo clippy --offline --workspace --all-targets -- -D warnings
```

the real localhost TLS tests needed execution outside the sandbox's socket
restriction. the test endpoints bound loopback only. the run used Darwin
arm64 and Rust 1.99.1. Linux runtime proof was pending at that stage; the
final terminal report records the later passing Linux runs.

## protocol checks

the six im-wire checks cover a real framed request roundtrip, rejecting an
oversized header before reading the body, strict unknown and duplicate
fields, canonical fixed-size base64, decoded ciphertext limits, and
redacted credential debug output.

## TLS checks

the twelve im-net tests use actual local TCP and TLS connections. they
cover positive pinned connections, increasing request IDs, wrong pins,
wrong response IDs or versions, unexpected reply kinds, too many fetch
entries, oversized frames, and excessive decoded envelopes.

one adversarial test keeps the expected certificate but signs the TLS
handshake with another private key. the connection is rejected, proving
that a matching pin alone does not bypass handshake signature checks.

production server TLS helpers also pass positive and timeout checks. the
connector remains separate from framing and the logical mailbox API.

## queue checks

the sixteen queue tests use real encrypted SQLCipher profiles and cover:

- write credentials cannot fetch, ACK, create grants, or revoke grants.
- enrollment cannot read a queue, and rights are scoped to their queue.
- grant expiry and revocation prevent new puts.
- repeated put is idempotent; changed bytes with the same ID conflict.
- ACK tombstones prevent a retried put from recreating a removed item.
- pending data and permissions survive reopening the encrypted store.
- byte and entry quotas return bounded errors.
- fetch respects the exact serialized frame budget, including large
  envelopes that would overflow a naive multi-item response.
- stored capabilities are hashes, not their plaintext values.
- expiry cleanup is bounded and does not mutate state on failed auth.
- enrollment rotation takes effect for already-open service instances.

the rotation test first accepted a stale cached credential, then passed
after enrollment hashes were read inside each creation transaction.

## operator interface checks

the server binary adds four checks: help text, explicit setup before first
creation, redaction of invalid arguments, and connection-slot accounting.

the binary uses masked password entry. enrollment is shown only through the
controlling terminal on explicit `--setup`. routine output contains only
the public certificate pin and selected listening address. TLS private DER
remains in the encrypted server vault; no PEM export exists.

full operator startup, restart, and client setup are driven by the later
independent-process terminal evidence runner.

## links and references

- [protocol](../protocol.md)
- [storage evidence](02-storage.md)
- [wire tests](../../crates/im-wire/tests/frames.rs)
- [TLS tests](../../crates/im-net/tests/tls.rs)
- queue tests: `crates/im-server/tests/queue.rs` (removed later)
- [operator tests](../../crates/im-server/tests/server_process.rs)
- [later terminal evidence](03-first-chat.md)
