# gateways stage A: server access implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** the gateway issues and checks anonymous VOPRF tokens:
registrations from one-time rights, budgets, a daily ceiling, paid logs, a
delete with a refund, vouchers, and statistics. clients keep working on the
old enrollment path during this stage.

**Architecture:** a new crate `im-token` holds the VOPRF code that the
server and (in stage B) the client share. `im-server` gets new tables,
operations, settings, and two `imd` commands. `im-wire` gets the new
operations and replies. the enrollment path stays until stage E.

**Tech Stack:** Rust, `voprf` (RFC 9497, suite ristretto255-SHA512),
rusqlite/SQLCipher, serde, `im-wire`.

**Spec:** `docs/superpowers/specs/2026-11-13-gateways-access-design.md`
(and its parent `2026-11-13-gateways-design.md`).

## roadmap of the gateways step (one plan for each stage)

- A, this plan: standards and threat documents; the server side of access.
- B: the client side: redeem, token stock split between devices, a profile
  with several gateways, the key consistency check, the move of `CreateLog`
  and `CreateJoinBox` to tokens.
- C: invitations: the access invitation, the group link with no
  registration (free helper logs), "invite me to your server".
- D: the group join name and the request code.
- E: GUI and terminal screens, the removal of the enrollment path and of
  `ims1:`, documents, and a full proof.

## global constraints

- the VOPRF mode and suite: RFC 9497 VOPRF mode, `ristretto255-SHA512`. the
  crate version is pinned with `=`.
- a token is one use: the server keeps a spent set for each token key.
- settings of the gateway, the same for each person (defaults): live chat
  budget 1000; invitation start budget 3, refill 1 each 7 days, maximum 20;
  delay before the first invitation 7 days (registrations from an
  invitation only; a voucher registration has none); new registrations for
  each day 200; batch size 50; token key period 30 days, with one more
  period of validity for old tokens.
- no per-person data in statistics; `stats.json` mode 0600.
- a registration secret is a random 32-byte token; the server keeps its
  SHA-256 only, as it does for log tokens.
- each program parameter (a flag of `imd`, `im`, `im-gui`, a server
  setting) is documented with an example in the `README.md` of the project
  and the matching document under `docs/` (owner rule 2026-11-13), in the
  task that adds it.
- lines at most 75 characters, Simplified Technical English, the rules of
  `AGENTS.md`; each task ends with the tests of the crates it touches, and
  the last task with the full run under `caffeinate -i`.

## review focus

- a spent token or right used again: refused with `Code::Conflict`, and
  nothing changes. task 4 test `a_token_is_spent_once`.
- a token of a key that is out of its validity: refused with
  `Code::Expired`. task 4 test `an_old_key_token_is_refused`.
- a registration at the daily ceiling: refused with `Code::Quota` and a
  counter in statistics; the next day it works. task 5 test
  `the_daily_ceiling_refuses_and_resets`.
- an issue over the budget (chat or invitation): refused with
  `Code::Quota`. task 5 test `a_budget_bounds_the_issue`.
- the refund of a deleted log can happen once only, and a log of another
  person cannot be deleted without its manage token. task 4 test
  `a_delete_refunds_once`.

---

### Task 1: standards and threat documents

**Files:**
- Create: `docs/standards.md`
- Modify: `docs/threat-model.md`, `README.md` (links)

- [ ] **Step 1:** write `docs/standards.md`: for each standard, the choice
      of the project it supports, where in the code it is, and any
      departure from a default with its reason. standards: MLS RFC 9420
      (suite `MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519`), HPKE RFC 9180
      (the link reply), Ed25519 RFC 8032, ChaCha20-Poly1305 RFC 8439,
      AES-GCM (NIST SP 800-38D, in the MLS suite), SHA-256 FIPS 180-4,
      Argon2id RFC 9106 (64 MiB, 3 passes), TLS 1.3 RFC 8446 with pinning
      (rustls), base64url RFC 4648, OPRF/VOPRF RFC 9497, Privacy Pass RFC
      9576 and RFC 9578 (what is used and what is not). read the code for
      each claim; do not claim a standard the code does not follow.
- [ ] **Step 2:** add to `docs/threat-model.md`: a leaked invitation or
  voucher; a hostile registrant (bounded by the budgets and the
  ceiling); a hostile operator that gives one person its own token key
  (found by the key consistency check of stage B) or links chats by one
  TLS connection (open until Tor); the token key turnover.
- [ ] **Step 3:** `awk 'length > 75'` on the changed files prints nothing;
      commit
      `docs: name the standards of the project and the access threats`.

### Task 2: the crate im-token

**Files:**
- Create: `crates/im-token/` (`Cargo.toml`, `src/lib.rs`)
- Modify: `Cargo.toml` (workspace member and `voprf` pin)

**Interfaces:**
- Produces: `pub struct IssuerKey` (secret, made with
  `IssuerKey::generate()`, stored as bytes with `to_bytes`/ `from_bytes`),
  `pub struct KeyId([u8; 32])` (the full SHA-256 of the public key; a
  client checks that a key it gets hashes to the ID it expects),
  `IssuerKey::id(&self) -> KeyId`, `IssuerKey::public(&self) -> PublicKey`.
- client side: `pub fn blind(rng) -> (Blinded, BlindState)`,
  `pub fn finalize(state, evaluated: &Evaluated, proof: &Proof, public: &PublicKey) -> Result<Token>`.
- server side:
  `IssuerKey::evaluate(&self, blinded: &[Blinded], rng) -> (Vec<Evaluated>, Proof)`
  (one batch proof), `IssuerKey::verify(&self, token: &Token) -> bool`.
- `pub struct Token { input: [u8; 32], output: [u8; 64] }` with serde;
  `Token::spent_id(&self) -> [u8; 32]` (SHA-256 of `input`).

- [ ] **Step 1: write the failing tests**

```rust
#[test] fn the_rfc_9497_vectors_hold()
// the VOPRF ristretto255-SHA512 test vectors of RFC 9497 appendix A:
// the evaluated element and the proof match.
#[test] fn a_finalized_token_verifies()
#[test] fn a_token_of_another_key_fails()
#[test] fn a_changed_token_fails()
#[test] fn a_batch_of_50_verifies_with_one_proof()
```

- [ ] **Step 2:** run `cargo test -q -p im-token`; they fail.
- [ ] **Step 3:** implement over `voprf` with the suite above; pin the
  crate with `=`; the key ID rule above (the full hash).
- [ ] **Step 4:** run the tests; they pass. commit
      `feat: add the im-token crate for VOPRF tokens`.

### Task 2b: TLS 1.3 only

owner decision 2026-11-13: the code was never public, so TLS 1.2 goes.

**Files:**
- Modify: `crates/im-net/src/tls.rs` (the client and server configs),
  `crates/im-net/Cargo.toml`, `crates/im-server/Cargo.toml` (no `tls12`
  feature), `docs/standards.md`, `docs/threat-model.md`

- [ ] **Step 1: write the failing test** in the tests of `im-net`:
  `a_tls_1_2_client_is_refused` (a rustls client limited to TLS 1.2
  fails the handshake with the server config) and
  `a_tls_1_2_server_is_refused` (the client config refuses a server
  limited to TLS 1.2; build the 1.2 side in the test with the `tls12`
  feature as a dev-dependency only).
- [ ] **Step 2:** run `cargo test -q -p im-net`; they fail.
- [ ] **Step 3:** use `with_protocol_versions(&[&rustls::version:: TLS13])`
      in both configs; drop `tls12` from the normal features.
- [ ] **Step 4:** `cargo test -q -p im-net -p im-server` and the TLS
  evidence test (`--test tls_chat`); all pass. update the two
  documents. commit `feat: allow TLS 1.3 only`.

### Task 3: server storage and settings

**Files:**
- Modify: `crates/im-server/src/lib.rs` (tables, `Limits`, settings)
- Create: `crates/im-server/src/access.rs` (registrations, rights, token
  keys, spent sets, daily counters)

**Interfaces:**
- Produces tables: `token_keys(id, secret, starts_at, ends_at)`,
  `spent(key_id, spent_id)`, `rights(hash, kind, spent)` (kind: `voucher`
  or `invite`),
  `registrations(hash, created_at, chat_issued, invite_balance, invite_refill_at)`,
  `daily(day, registrations, issued_chat, issued_invite, spent_chat, spent_invite, refunds, quota_refusals)`.
- Produces `pub struct AccessSettings` with the defaults of the global
  constraints, read from the server config (the same place as today's
  limits), and `Service::set_access_settings`.
- the current token key turns over at `ends_at`; a key stays valid for
  verification one more period.

- [ ] **Step 1:** write unit tests in `access.rs`:
      `a_key_turns_over_ at_its_end`,
      `an_old_key_verifies_one_more_period`, `settings_have_ the_defaults`.
- [ ] **Step 2:** run `cargo test -q -p im-server`; they fail.
- [ ] **Step 3:** implement the tables (in the existing schema setup) and
      the helpers.
- [ ] **Step 4:** the tests pass; commit
      `feat: store registrations and token keys on the server`.

### Task 4: operations of access

**Files:**
- Modify: `crates/im-wire/src/lib.rs` (operations, replies),
  `crates/im-server/src/lib.rs` (`dispatch`), `access.rs`
- Test: `crates/im-server/tests/` (a new `access.rs`)

**Interfaces (wire, serde snake_case like today):**
- `TokenKeys {}` ->
  `Reply::TokenKeys { keys: Vec<(KeyId, PublicKey, starts_at, ends_at)> }`.
- `Redeem { right: Token, secret: Token, blinded: Vec<Blinded> }` ->
  `Reply::Registered { evaluated, proof, key: KeyId }`: makes the
  registration with the hash of `secret`, spends the right, returns chat
  tokens of the first batch plus one extra for the self group.
- `Issue { secret: Token, kind: TokenKind, blinded: Vec<Blinded> }` ->
  `Reply::Issued { evaluated, proof, key }`; `TokenKind` is `Chat` or
  `Invite`.
- `CreateLog` and `CreateJoinBox` accept `token: Option<Token>` next to
  `enrollment: Option<Token>`; one of them is required. one chat token pays
  for a log and its join boxes (the box needs the manage token of a log
  made with a token, or the enrollment).
- `DeleteLog { log, manage, blinded: Blinded }` ->
  `Reply::Refunded { evaluated, proof, key }`: deletes the log, its
  records, and its join boxes; one refund.
- `Exchange { tokens: Vec<Token>, blinded: Vec<Blinded> }` ->
  `Reply::Issued`: old-key tokens for new-key tokens, one for one, while
  the old key is valid.
- errors: a used token or right `Conflict`; an out-of-date key `Expired`; a
  bad token `Unauthorized`; over a budget `Quota`.

- [ ] **Step 1: write the failing tests** in
  `crates/im-server/tests/access.rs`:

```rust
#[test] fn a_right_makes_a_registration_once()
#[test] fn a_token_is_spent_once()            // Conflict the 2nd time
#[test] fn an_old_key_token_is_refused()      // Expired after 2 periods
#[test] fn a_log_paid_by_a_token_takes_join_boxes()
#[test] fn a_delete_refunds_once()  // a 2nd DeleteLog: Unauthorized
#[test] fn an_exchange_keeps_the_count()
#[test] fn the_enrollment_path_still_works()
```

- [ ] **Step 2:** run them; they fail.
- [ ] **Step 3:** implement the operations in `access.rs` and `dispatch`.
- [ ] **Step 4:** `cargo test -q -p im-wire -p im-server`; all pass. commit
      `feat: add the access operations of the server`.

### Task 5: budgets, delay, and the daily ceiling

**Files:**
- Modify: `crates/im-server/src/access.rs`
- Test: `crates/im-server/tests/access.rs`

**Interfaces:**
- `Issue { kind: Chat }` adds to `chat_issued`; refused with `Quota` over
  the live chat budget (refunds are outside the count, decision 13 of the
  spec).
- `Issue { kind: Invite }` spends `invite_balance`; the balance starts at
  the start budget, refills 1 each refill period up to the maximum; a
  registration from an `invite` right gets no invitation token before the
  delay.
- `Redeem` over the daily ceiling is refused with `Quota` and counts in
  `daily.quota_refusals`.

- [ ] **Step 1: write the failing tests**:

```rust
#[test] fn a_budget_bounds_the_issue()
#[test] fn an_invited_registration_waits_before_inviting()
#[test] fn a_voucher_registration_invites_at_once()
#[test] fn the_invite_balance_refills_to_its_maximum()
#[test] fn the_daily_ceiling_refuses_and_resets()
```

- [ ] **Step 2:** run; they fail. **Step 3:** implement with the server
      clock (`set_clock`). **Step 4:** they pass; commit
      `feat: bound the issue of tokens and new registrations`.

### Task 6: imd --voucher, statistics, and warnings

**Files:**
- Modify: `crates/im-server/src/main.rs`, `crates/im-server/src/lib.rs`
- Create: `crates/im-server/src/stats.rs`
- Test: `crates/im-server/tests/` (cli and stats tests as the existing ones
  do)

**Interfaces:**
- `imd --voucher N` (needs the vault password, as `--show-enrollment`):
  makes N rights of kind `voucher` and prints N codes. the code format is
  stage C work; in this stage the code is the base64url of the right with
  the endpoint and pin, under a new prefix `imv1:`.
- the running server writes `stats.json` (mode 0600) in its data folder
  each minute: the `daily` rows of the last 30 days and the totals of live
  logs and storage.
- `imd --stats` reads `stats.json` with no password and prints a table.
- `tracing::warn`: the ceiling reached; reached on 3 days in a row; storage
  over 90 % of the total limit.

- [ ] **Step 1: write the failing tests**:
      `voucher_prints_codes_that_ redeem_once`,
      `stats_file_has_mode_0600_and_no_person_data`,
      `stats_command_needs_no_password`, `a_full_ceiling_logs_a_warning`.
- [ ] **Step 2:** run; they fail. **Step 3:** implement. **Step 4:** they
      pass.
- [ ] **Step 5:** update `docs/protocol.md` (the new operations),
  `docs/storage.md` (server tables), `docs/features.md`, and
  `README.md`: each new flag (`--voucher`, `--stats`) and each access
  setting with its default and an example command or config line.
- [ ] **Step 6:** the full run under `caffeinate -i`: 0 failed. commit
  `feat: vouchers and statistics of the gateway`.
