# real MLS and encrypted storage evidence

## result and scope

the native macOS foundation passes 13 behavioral tests: one key-trace test
and 12 foundation tests. the suite includes three parent-driven SIGKILL
scenarios, real OpenMLS groups, and actual
SQLCipher files. the ignored `crash_child` entry is a child-process helper
that the crash tests launch explicitly; it is not a skipped requirement.

Linux runtime and terminal evidence are recorded in the final chat report.
this document covers the native storage foundation at its own stage.

## native commands

the observed environment is Darwin 25.6.0 arm64 with Homebrew Rust 1.99.1.
Cargo used an isolated dependency cache during this run:

```sh
export CARGO_HOME=/private/tmp/im-cargo-home
cargo test --locked -p im-core --test foundation
cargo test --locked
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
```

after the cache was populated, the actual test runs used `--offline`.
Cargo.lock records the full resolved dependency graph. first-time builds
need network access to download that locked graph and a C build toolchain.

## what the tests prove

- `encrypted_profile_reopens_and_rejects_wrong_password`: profile creation
  and correct-password reopening work; a wrong password fails.
- `malformed_wrapper_is_rejected_before_key_derivation`: malformed fixed
  wrapper data is rejected before password-cost processing.
- `private_profile_outputs_reject_symbolic_links`: a linked profile or
  linked wrapper is not treated as an ordinary private output.
- `verification_matches_independent_vector_and_key_pair`: the full shared
  code matches an independent SHA-256 fixture, is symmetric, changes with
  the peer key, and rejects equal keys.
- `identity_survives_encrypted_profile_restart`: the persistent signer
  returns the same public identity after reopening the encrypted store.
- `transaction_rolls_back_application_records`: an injected operation
  error leaves the previously committed application record unchanged.
- `actual_mls_groups_reload_and_decrypt_after_reopen`: two actual MLS
  members are created, stored, reopened, and exchange a decryptable new
  application message using persistent ratchet state and signing keys.
- `real_mls_rollback_reloads_a_working_ratchet`: a failed operation that
  wrote MLS and application state is rolled back; the next operation
  reloads a group that the independent recipient can still decrypt.
  exact in-memory digests of actual OpenMLS group rows must match the
  pre-operation state after rollback and differ during the aborted write.
  the receiving test group rejects skipped generations.
- `live_profile_and_journal_hide_plaintext_markers`: the runtime reports
  SQLCipher and memory temporary storage. a small page cache forces a
  nonempty live WAL; marker scans cover the live transaction, committed
  open profile, and closed profile. opening schema without a key fails.
- `crash_before_commit_restores_old_mls_and_application_state`: a real
  child reaches dirty MLS and application writes, then the parent sends
  SIGKILL. reopening keeps neither uncommitted outbox nor history. a new
  MLS message still decrypts at the other member.
- `crash_after_commit_recovers_mls_and_app`: a real child commits first,
  then is killed. both its application record and queued MLS ciphertext
  survive; the peer decrypts that ciphertext and the next new message.
- `crash_after_mls_only_restores_old_state`: kill after real MLS writes
  but before application records. the recovered MLS row digest exactly
  matches its prior value and no application message appears.
- `key_setup_never_exposes_raw_key_in_sql_trace`: a live SQL trace sees
  ordinary schema SQL, but never the synthetic raw key. the regression
  failed with PRAGMA key setup and passes with the SQLCipher C API.

all crash scenarios scan the killed profile before recovery for the
synthetic plaintext message and large padding markers. raw terminal
captures, private keys, and passwords are not included in this report.

## dependency and integration observations

the resolved versions include OpenMLS 0.9.2, its Rust crypto and basic
credential providers 0.6.0, SQLite provider 0.3.0, rusqlite 0.37.0,
and tls_codec 0.5.0. the application and OpenMLS provider borrow the same
rusqlite connection inside the same transaction.

the experiment found that OpenMLS 0.9.2 uses tls_codec 0.5. the initial
0.4 assumption was removed. the test fixture uses production Welcome
parsing APIs; it does not enable OpenMLS test-only helpers or memory
storage as a substitute for the SQLite provider.

the bundled SQLCipher build selects memory temporary storage by default;
the vault also sets the runtime to memory. SQLCipher and OpenSSL are
bundled through rusqlite's selected feature, not loaded from a plain
system SQLite fallback.

macOS temporary paths may include the system `/var` symlink. the vault
canonicalizes the existing parent path while retaining no-follow checks
on the profile and its private files. the wrong-password and symlink
tests both pass with that platform handling.

## expected failures observed before implementation

- profile creation initially failed with the explicit missing-feature
  stub; the implemented encrypted profile then passed.
- the application rollback test initially failed with the transaction
  missing-feature stub; the real transaction then passed.
- the verification fixture initially failed with the missing-feature
  stub; the exact domain-separated full hash then passed.
- identity restart initially failed with the missing-feature stub; the
  persisted real signer then passed.
- the raw-key trace regression failed against the PRAGMA implementation,
  proving an extra secret-bearing SQL statement existed. key setup now
  passes only a zeroizing key buffer through SQLCipher's C API.
- an intentional skipped-generation mutation made the strengthened
  rollback test fail with a future-generation error. after restoring the
  correct fixture, that test and the full suite passed. the transient
  mutation was not retained in the source tree.

## independent review

a fresh reviewer independently ran the original 11 foundation tests and
identified two important issues: a weak ratchet rollback assertion and
an unwiped extra raw-key SQL string. the fixes above strengthen the proof
and remove the secret SQL path. regression tests, exact state checks,
the extra MLS-only crash checkpoint, and the green suite verify them.

two minor observations are deferred: early validation of a missing
application schema during unlock, and UTF-8 password enforcement at the
vault's byte-oriented API boundary. later callers must still fail safely
on corrupt state and accept password text through a UTF-8 UI.

compiler errors while matching upstream APIs were not counted as
behavioral RED evidence. full local logs remain in the git-ignored plan
workspace; the tests and their commands are the reproducible evidence.

## limits

these SIGKILL tests prove the observed process-crash boundaries, not an
actual power failure. they do not prove hostile whole-profile rollback
detection, password recovery, or arbitrary OS and terminal persistence
protection. the separate host checks reported FileVault and encrypted
swap; application marker scans do not replace deployment requirements.

## links and references

- [approved design][design]
- [implementation plan][plan]
- [storage contract](../storage.md)
- [foundation tests](../../crates/im-core/tests/foundation.rs)
- [real MLS fixtures](../../crates/im-core/tests/common/mod.rs)
- [vault implementation](../../crates/im-core/src/vault.rs)
- [final platform and terminal evidence](03-first-chat.md)

[design]: ../superpowers/specs/2026-10-30-first-chat-design.md
[plan]: ../superpowers/plans/2026-10-30-first-chat.md
