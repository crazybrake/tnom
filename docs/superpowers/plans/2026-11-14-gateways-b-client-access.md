# gateways stage B: client access implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** the client redeems a voucher, keeps a token stock on each
gateway, pays for new logs with tokens, checks the token keys of each
gateway against its peers, and keeps a profile with several gateways, each
chat on one of them.

**Architecture:** the profile state (`client/state.rs`) replaces the one
`connection` and `enrollment` with a list of gateways. a new router
(`client/gateways.rs`) opens one mailbox for each gateway on demand through
a `Connector` that the caller gives. new modules `client/tokens.rs` (stock,
issue, pay, exchange, redeem) and `client/keycheck.rs` (key consistency)
hold the access logic. the enrollment path stays as a fallback until stage
E.

**Tech Stack:** Rust, `im-token` (VOPRF, RFC 9497), `im-wire`, openmls,
SQLCipher vault, serde.

**Spec:** `docs/superpowers/specs/2026-11-13-gateways-access-design.md`
(parent `2026-11-13-gateways-design.md`); server side done in
`docs/superpowers/plans/2026-11-13-gateways-a-server-access.md`.

**Owner decision 2026-11-14:** the full form of several gateways in this
stage: one connection for each gateway, chats on any gateway, a contact
code or a voucher of another gateway is accepted.

## global constraints

- the server operations of stage A are fixed: `TokenKeys`, `Redeem`,
  `Issue`, `Exchange`, `DeleteLog`, and `token: Option<AccessToken>` in
  `CreateLog` and `CreateJoinBox`. this stage changes the server in two
  places only: `VoucherCode` moves to `im-wire` (task 1), and
  `Reply::TokenKeys` gets a signed key list and the batch size (task 4).
- the gateway signs its list of token keys (owner decision 2026-11-14): the
  signature key is the TLS key of the gateway, the list has a counter, and
  the list carries the certificate, so that SHA-256 of the certificate is
  the pin. a client takes a token key only from a list with a good
  signature. a peer cannot make such a list, so a peer cannot stop a
  gateway with a lie.
- the batch size is a setting of the gateway (default 50, the most 500).
  the client takes it from `Reply::TokenKeys`, never from a constant.
  refill when the chat stock of a gateway falls under 10. an invite token
  stock is not filled in this stage (stage C spends them).
- one registration for each profile on each gateway; the registration
  secret is a random 32-byte `Token`.
- a token is never on two devices: a linked device gets the registration
  secret, never tokens, and issues its own stock.
- a token stays in the stock until the server answers. success, `Conflict`,
  `Expired`, and `Unauthorized` remove it; a network error or `Unavailable`
  keeps it. the server is the guard of one use.
- the current key of a kind is the listed key of that kind with the
  greatest `starts_at`. the client clock never decides if a token is valid.
- the self group and the saved messages are on the first gateway of the
  profile (the lowest `GatewayId`).
- the chat list shows no gateway mark; `ChatView.gateway` (the shown name)
  is for the Info of a chat; the connection state is per gateway.
- a key ID is the full SHA-256 of the public key (`KeyId`); the client
  refuses a key whose public key does not hash to its ID.
- the enrollment path stays: a gateway with a registration pays with
  tokens; a gateway with an enrollment secret and no registration pays with
  the enrollment. `ims1:` stays until stage E.
- helper logs (the reply log of a join, the reply log of a link) cost one
  chat token in this stage and get no refund; stage C makes them a free
  kind.
- the GUI and terminal screens of access are stage E. this stage gives the
  core API, the `Snapshot` fields, and the worker plumbing; the first-start
  form of `im` takes an `imv1:` code next to `ims1:`.
- documents (AGENTS.md, rule 4): each task updates, in its own commit,
  `docs/features.md` and each matching document (`docs/protocol.md` for a
  wire or record form, `docs/storage.md` for a stored form,
  `docs/threat-model.md` for a control or a limit). each program parameter
  has its default and an example in `README.md` and the matching document.
  task 10 does the status and the last sweep.
- lines at most 75 characters, Simplified Technical English; each task ends
  with the tests of the crates it touches; the last task runs the full
  workspace under `caffeinate -i`.

## review focus

- a token that a lost reply may have spent: the retry sends the same token,
  gets `Conflict`, drops it, and pays with the next one; one chat is made
  on this device. task 5 test `a_lost_create_reply_does_not_spend_twice`.
- a gateway that refuses each batch with `Quota`: the new chat fails with
  `Problem::ChatLimit` and the profile changes nothing. task 5 test
  `an_empty_budget_stops_new_chats_with_a_clear_problem`.
- a voucher used twice (by another person first): `RedeemProblem::Used`,
  and no registration is saved. task 6 test
  `a_used_voucher_leaves_no_registration`.
- two signed key lists of one gateway with one counter and other keys (one
  from the gateway, one from a peer): the client stops spending tokens of
  that gateway and shows `GatewayProblem::KeySplit`; other gateways keep
  working; a list with a bad signature from a peer changes nothing. task 7
  tests `a_split_key_halts_only_its_gateway` and
  `a_told_list_with_a_bad_signature_is_ignored`.
- one gateway down: chats on the other gateways sync and send; one sync
  pass tries a dead gateway once, not once for each chat. task 3 test
  `one_gateway_down_leaves_the_others_working`.

---

### Task 1: gateways in the profile state

**Files:**
- Create: `crates/im-core/src/client/gateway.rs`
- Modify: `crates/im-core/src/client/state.rs` (`State`, `Chat`,
  `State::load`), `crates/im-core/src/client.rs` and `client/*.rs` (uses of
  `state.connection` and `state.enrollment()`), `crates/im-wire/src/lib.rs`
  (new `voucher` module), `crates/im-server/src/voucher.rs` (re-export
  only), `docs/storage.md`, `docs/features.md`
- Test: unit tests in `gateway.rs`

**Interfaces:**
- Produces in `gateway.rs`:
  - `pub type GatewayId = u32;`
  - `pub(super) struct Gateway { id: GatewayId, connection: ConnectionInfo, name: String, registration: Option<Token>, enrollment: Option<Token>, chat: Vec<AccessToken>, batch: u32, keys: Vec<SeenKey>, halted: Option<Halt> }`
    (serde, `deny_unknown_fields`, a serde default for each field after
    `name`; `chat` is the chat token stock; `batch` defaults to 50).
  - `pub(super) struct SeenKey { kind: TokenKind, id: KeyId, public: PublicKey, starts_at: u64, ends_at: u64 }`
    (a key of the checked list of the gateway).
  - `pub enum GatewayProblem { KeySplit, BadKey }` (serde) with
    `description()`: "This server showed you a different token key; new
    chats on it are stopped" and "This server sent a damaged token key".
  - `pub(super) struct Halt { problem: GatewayProblem, chat: Option<String> }`
    (`chat`: the ID of the chat whose record showed the other key; none
    when the gateway itself showed it).
  - `impl Gateway { fn enrollment(&self) -> Result<&Token> }` (the typed
    error of today's `State::enrollment`).
  - `impl State { fn gateway(&self, id) -> Result<&Gateway>; fn gateway_mut(&mut self, id) -> Result<&mut Gateway>; fn first_gateway(&self) -> Result<&Gateway>; fn gateway_by_pin(&self, pin: &Token) -> Option<GatewayId>; fn add_gateway(&mut self, connection: ConnectionInfo) -> GatewayId }`
    (`add_gateway` returns the existing ID for a known pin; a new ID is the
    highest plus 1; the shown name is the host part of the endpoint).
- `State` loses `connection` and `enrollment` as stored fields and gets
  `gateways: Vec<Gateway>`. `State::load` reads a v2 state (with
  `connection` and `enrollment`) into one gateway with ID 0; the next save
  writes the new form. keep the key `client-state-v2`; an old field is
  `#[serde(default, skip_serializing)]`.
- `Chat` gets `#[serde(default)] gateway: GatewayId` (0 for old chats) and
  `#[serde(default)] paid: bool` (the log was paid with a token; task 9
  uses it).
- `Client::connection(vault)` returns the first gateway.
- `im_wire::voucher::{VoucherCode, VOUCHER_PREFIX}`: the code of
  `crates/im-server/src/voucher.rs`, moved with its tests; `im-server` uses
  it from `im-wire`.
- behavior does not change in this task: each chat is on gateway 0 and each
  request still uses the one mailbox.

- [ ] **Step 1: write the failing tests** in `gateway.rs`:

```rust
#[test] fn a_v2_state_loads_into_one_gateway()
// a v2 JSON with connection and enrollment: gateways.len() == 1,
// id 0, the same endpoint, pin and enrollment; each chat gateway 0;
// the saved JSON has `gateways` and no `connection`.
#[test] fn a_known_pin_finds_its_gateway()
// add_gateway twice with one pin: one entry, the same ID.
#[test] fn a_new_gateway_gets_the_next_id()
#[test] fn the_first_gateway_has_the_lowest_id()
```

- [ ] **Step 2:** `cargo test -q -p im-core gateway`; they fail.
- [ ] **Step 3:** implement; change each use of `state.connection` to the
      gateway of the chat (or the first gateway where no chat is known yet:
      new contacts, the self group). `state.enrollment()` becomes
      `state.gateway(id)?.enrollment()`.
- [ ] **Step 4:** describe the stored form in `docs/storage.md` and the
      feature in `docs/features.md`.
- [ ] **Step 5:**
      `cargo test -q -p im-wire -p im-server -p im-core -p im-evidence 2>&1 | tail -n 30`;
      all pass. commit `feat: keep a list of gateways in the profile`.

### Task 2: one mailbox for each gateway

a refactor: the behavior with one gateway stays the same, and the tests
that exist are its proof.

**Files:**
- Create: `crates/im-core/src/client/gateways.rs`
- Modify: `crates/im-core/src/client.rs` (`Client`, `open`, `initialize`,
  `initialize_from_link`), every `self.mailbox` call site in `client.rs`,
  `client/*.rs`, `client/sync/*.rs`, `crates/im-app/src/worker.rs`
  (`LazyMailbox` behind the connector), each caller of `Client::open` and
  `Client::initialize` in the workspace, `docs/features.md`
- Test: unit tests in `gateways.rs`

**Interfaces:**
- Consumes: task 1 `GatewayId`, `State::gateway`, `Chat.gateway`.
- Produces:
  - `pub trait Connector: Send { fn connect(&mut self, connection: &ConnectionInfo) -> Result<Box<dyn Mailbox>>; }`
    and a blanket impl for
    `FnMut(&ConnectionInfo) -> Result<Box<dyn Mailbox>> + Send`.
  - `pub(super) struct Mailboxes` with
    `fn get(&mut self, state: &State, id: GatewayId) -> Result<&mut dyn Mailbox>`
    (connects on first use, keeps the mailbox) and
    `fn set_deadline(&mut self, Option<Instant>)` (to each open mailbox,
    and to each later one).
  - `Client::open(vault, connector: Box<dyn Connector>)`,
    `Client::initialize(vault, connector, connection, enrollment)`,
    `Client::initialize_from_link(vault, connector, code, name)`.
  - `pub fn single(mailbox: Box<dyn Mailbox>) -> Box<dyn Connector>`: for a
    caller with one mailbox (the tests). it gives that mailbox to the first
    `connect`; each later `connect` gets the error "gateway unavailable".
  - each request of a chat goes to `Mailboxes::get(state, chat.gateway)`;
    the self group, the link, and the reply logs of a link go to the first
    gateway.
  - the worker passes a closure that makes one `LazyMailbox` for each
    `ConnectionInfo`.

- [ ] **Step 1: write the failing tests** in `gateways.rs`:

```rust
#[test] fn a_gateway_connects_once_and_keeps_its_mailbox()
// two get() for one ID: the connector ran once.
#[test] fn each_gateway_gets_its_own_mailbox()
// two gateways: the connector saw both ConnectionInfo values, and a
// request to ID 1 reaches the second mailbox only.
#[test] fn a_deadline_reaches_open_and_later_mailboxes()
#[test] fn single_gives_its_mailbox_once()
```

- [ ] **Step 2:** `cargo test -q -p im-core gateways`; they fail.
- [ ] **Step 3:** implement and move each call site.
- [ ] **Step 4:**
      `cargo test -q -p im-core -p im-app -p im-tui -p im-gui -p im-evidence 2>&1 | tail -n 30`;
      all pass, with no change of a test assertion. commit
      `refactor: route requests through a mailbox for each gateway`.

### Task 3: chats on several gateways

**Files:**
- Modify: `crates/im-core/src/client.rs` (`join`, `create_contact`,
  `Snapshot`, `ChatView`, `Problem`, `JoinProblem`),
  `crates/im-core/src/client/{group,join,sync}.rs`,
  `crates/im-evidence/tests/common/mod.rs` (a connector of several
  in-process services), `docs/features.md`
- Test: `crates/im-evidence/tests/gateways.rs` (new)

**Interfaces:**
- Consumes: task 1 `add_gateway`, `gateway_by_pin`; task 2 `Mailboxes`,
  `Connector`.
- Produces:
  - `sync()` works gateway by gateway in effect: a gateway whose connect or
    request failed with a network error or `Unavailable` is skipped for the
    rest of that pass. `Client` keeps the last such error of each gateway
    in memory (`status: BTreeMap<GatewayId, Problem>`, cleared by a pass
    with no error there). `sync()` still returns the first error.
  - `Snapshot.gateways: Vec<GatewayView>`;
    `pub struct GatewayView { id: GatewayId, name: String, endpoint: String, registered: bool, chat_tokens: usize, problem: Option<Problem>, halted: Option<GatewayProblem>, halted_chat: Option<ChatId> }`.
    `Snapshot.server` stays (the first gateway). `ChatView.gateway: String`
    (the shown name).
  - `join(code)`: a contact code of an unknown pin adds a gateway (no
    registration, no enrollment) instead of `JoinProblem::OtherService`;
    the chat and its reply log are on the gateway of the code. with no way
    to pay there, the join fails with `Problem::NoAccess` ("You have no
    access to this server; ask for an invitation") and adds no chat; the
    gateway entry stays. `JoinProblem::OtherService` is removed.
  - `create_contact()` and `create_group(..)` keep their signatures and use
    the first gateway.
    `pub fn create_contact_on(&mut self, gateway: GatewayId) -> Result<String>`
    makes a contact on a named gateway (the screens of stage E choose it).
  - test support: `Shared::second()` or a like helper gives a second
    in-process service with its own pin, and the test connector maps each
    pin to its service.

- [ ] **Step 1: write the failing tests** in `gateways.rs` (two in-process
      services with two pins, each with an enrollment secret; the test puts
      the enrollment of B in the state with `edit_state`):

```rust
#[test] fn a_chat_on_the_second_gateway_works()
// alice and bob on gateway A; bob also on B; bob makes a contact
// with create_contact_on(B); alice (B enrollment set by the test
// after a first refused join) joins it: the chat is on B, texts go
// both ways; no request of it reached A.
#[test] fn one_gateway_down_leaves_the_others_working()
// B returns Unavailable on each request: sync() returns the error;
// the chat on A still sends and receives; GatewayView of B has
// problem Some(Unavailable), of A None; with 3 chats on B one pass
// sends at most one request to B.
#[test] fn a_code_of_an_unknown_gateway_with_no_access_adds_no_chat()
// Problem::NoAccess; chats unchanged; gateways.len() == 2.
#[test] fn a_reopened_profile_keeps_each_chat_on_its_gateway()
```

- [ ] **Step 2:** `cargo test -q -p im-evidence --test gateways`; they
      fail.
- [ ] **Step 3:** implement. a group join uses the gateway of its code.
- [ ] **Step 4:**
      `cargo test -q -p im-core -p im-app -p im-evidence 2>&1 | tail -n 30`;
      all pass. commit `feat: keep chats on several gateways`.

### Task 4: the gateway signs its key list

**Files:**
- Create: `crates/im-wire/src/keylist.rs`
- Modify: `crates/im-wire/src/lib.rs` (`Reply::TokenKeys`, the module),
  `crates/im-wire/Cargo.toml`, `crates/im-server/src/access.rs`
  (`token_keys`, a table), `crates/im-server/src/lib.rs`
  (`Service::set_identity`), `crates/im-server/src/main.rs` (the running
  server gives its identity to the service),
  `crates/im-evidence/tests/common/mod.rs` (an identity for the in-process
  service), `docs/protocol.md`, `docs/storage.md`, `docs/standards.md`,
  `docs/features.md`
- Test: unit tests in `keylist.rs`; `crates/im-server/tests/access.rs`

**Interfaces:**
- Produces in `im_wire::keylist` (re-exported from `im_wire`):
  - `pub struct ListedKey { pub kind: TokenKind, pub id: KeyId, pub starts_at: u64, pub ends_at: u64 }`
    and
    `pub struct SignedKeyList { pub counter: u64, pub keys: Vec<ListedKey>, pub certificate: Blob, pub signature: Blob }`
    (serde, `deny_unknown_fields`, `Clone`, `Debug`, `PartialEq`).
    `pub const MAX_LISTED_KEYS: usize = 8;`.
  - `pub fn key_list_message(pin: &Token, counter: u64, keys: &[ListedKey]) -> Vec<u8>`:
    the tag `b"im token key list v1\0"`, the pin (32 bytes), the counter
    (`u64` big-endian), the count of keys (`u8`), then for each key in list
    order: the kind (`u8`: 0 chat, 1 invite), the ID (32 bytes),
    `starts_at` and `ends_at` (`u64` big-endian).
  - `impl SignedKeyList { pub fn verify(&self, pin: &Token) -> Result<(), KeyListError>; pub fn same_keys(&self, other: &Self) -> bool; }`
    and `pub enum KeyListError { Form, Pin, Signature }`. `verify`: more
    than 8 keys, or keys that are not in strictly rising order of (kind,
    `starts_at`), is `Form` (one order, so that equal sets are equal
    lists); SHA-256 of `certificate` must be the pin, else `Pin`; the
    signature over `key_list_message` must verify with the public key of
    the certificate: ECDSA P-256 with SHA-256, the signature in ASN.1 DER
    (the form of a TLS 1.3 `CertificateVerify` with
    `ecdsa_secp256r1_sha256`), checked with `rustls-webpki`
    (`EndEntityCert::verify_signature`); each other failure, and each other
    key type, is `Signature`.
  - wire:
    `Reply::TokenKeys { list: SignedKeyList, publics: Vec<PublicKey>, batch: u32 }`;
    `publics[i]` is the public key of `list.keys[i]`; `batch` is
    `settings.batch_size`. the struct `TokenKey` leaves the wire.
- Produces in `im-server`:
  - `pub fn sign_key_list(certificate: &[u8], private_key: &[u8], counter: u64, keys: Vec<ListedKey>) -> Result<SignedKeyList>`
    (the key is PKCS#8 DER; the rustls ring provider signs with the scheme
    `ECDSA_NISTP256_SHA256`; another key type is an error).
  - `Service::set_identity(&mut self, certificate: Vec<u8>, private_key: Zeroizing<Vec<u8>>) -> Result<()>`.
    `imd` calls it with its TLS certificate and key when it starts the
    service.
  - a table
    `key_list(id INTEGER PRIMARY KEY CHECK (id = 1), counter INTEGER NOT NULL, keys BLOB NOT NULL, signature BLOB NOT NULL)`.
    `token_keys` makes the list of today (each key that still verifies), in
    the order of `verify`. if the list is not the stored one, the counter
    goes up by 1 (the first is 1), the server signs and stores it, in the
    transaction of the request. the reply holds the stored list. so a
    turnover, a rotation, and an old key that leaves the list each make a
    new counter, and the counter never goes down.
  - `TokenKeys` on a service with no identity gets `Code::Unavailable`.
- test support in `im-evidence`: the in-process service gets an identity
  from `rcgen`; `connection().pin` is SHA-256 of that certificate;
  `Shared::sign_key_list(&self, counter: u64, keys: Vec<ListedKey>) -> SignedKeyList`
  signs with it (task 7 makes a second list with it).

- [ ] **Step 1: write the failing tests**:

```rust
// keylist.rs (the test makes an identity with rcgen, a dev
// dependency, and signs as the server does)
#[test] fn a_signed_list_verifies_with_its_pin()
#[test] fn a_list_of_another_certificate_is_refused()   // Pin
#[test] fn a_changed_key_or_counter_breaks_the_signature()
#[test] fn keys_out_of_order_are_refused()              // Form
#[test] fn more_than_eight_keys_are_refused()           // Form
#[test] fn the_message_has_the_fixed_form()
// one chat key: the bytes are the tag, the pin, the counter, 1, 0,
// the ID, and the two times; the length is 21 + 32 + 8 + 1 + 49.
// im-server tests/access.rs
#[test] fn token_keys_come_in_a_signed_list()
// verify(pin) passes; each public hashes to its ID; batch is the
// setting.
#[test] fn the_counter_stays_while_the_keys_stay()
// two requests: the same counter and the same signature.
#[test] fn a_turnover_and_a_rotation_raise_the_counter()
#[test] fn token_keys_need_an_identity()                // Unavailable
```

- [ ] **Step 2:** `cargo test -q -p im-wire -p im-server`; they fail.
- [ ] **Step 3:** implement. take the version of `rustls-webpki` that the
      workspace has already (`cargo tree -i rustls-webpki`).
- [ ] **Step 4:** documents: `docs/protocol.md` (the reply and the signed
      message, byte by byte), `docs/storage.md` (the table),
      `docs/standards.md` (ECDSA P-256, FIPS 186-5; the TLS key signs a
      second kind of message, and the tag keeps it apart from a TLS
      signature), `docs/features.md`.
- [ ] **Step 5:**
      `cargo test -q -p im-wire -p im-server -p im-core -p im-evidence 2>&1 | tail -n 30`;
      all pass. commit `feat: sign the token key list of the gateway`.

### Task 4a: a failed first link resumes setup

a bug fix that the owner added on 2026-11-14 (found on the iPhone by the
session of the iOS client). `Client::initialize_from_link` saves the state
before the first `PostJoin`. when that request fails, the state stays,
`Client::connection` returns its connection, and the worker opens an empty
client in place of the setup form. the branch `feat/ios-client` (worktree
`gwt/ios-client`, not ours to edit) has the same fix on the old form of the
state; the test names here are the same, so that the branches meet with no
surprise.

**Files:**
- Modify: `crates/im-core/src/client.rs` (`Client::connection`),
  `docs/storage.md`, `docs/features.md`, `docs/backlog.md`
- Test: `crates/im-evidence/tests/devices.rs`

**Interfaces:**
- Produces: `Client::connection(vault) -> Result<Option<ConnectionInfo>>`
  returns `None` for no state, as today, and also for the state that a
  failed first link leaves: the first gateway has no enrollment and no
  registration, `own` is none, and `chats` and `outbox` are empty. a link
  that waits for the primary (`own` is set) and a done link keep their
  connection. with `None` the worker shows the setup form (the path that
  exists), and `Client::initialize_from_link` on the same vault and
  password works again; no data is deleted.

- [ ] **Step 1: write the failing tests** in `devices.rs`:

```rust
#[test] fn a_failed_first_link_resumes_setup_instead_of_an_empty_client()
// Fault::PostUnavailable in the first link: initialize_from_link
// fails. the vault opens again and Client::connection is None. with
// no fault, initialize_from_link on the same vault works; the primary
// sees the request and its SAS, confirms; the phone has 2 devices.
#[test] fn a_waiting_link_keeps_its_connection_after_reopen()
#[test] fn a_profile_with_only_a_registration_keeps_its_connection()
// edit_state: gateway 0 with a registration and no enrollment, own
// none, no chats: Client::connection is Some.
```

- [ ] **Step 2:** `cargo test -q -p im-evidence --test devices`; the first
      test fails at the `None` assertion.
- [ ] **Step 3:** implement.
- [ ] **Step 4:** documents: `docs/storage.md` (the state of a failed first
      link and how the client reads it), `docs/features.md` (the rule and
      its tests), `docs/backlog.md` (the item "a failed first link" keeps
      only what is still open).
- [ ] **Step 5:**
      `cargo test -q -p im-core -p im-app -p im-evidence 2>&1 | tail -n 30`;
      all pass. commit `fix: resume setup after a failed first link`.

### Task 5: token stock and paid logs

**Files:**
- Create: `crates/im-core/src/client/tokens.rs`
- Modify: `crates/im-core/src/client.rs` (`create_log`, `Problem`), call
  sites of `create_log` and `CreateJoinBox` in `client.rs`,
  `client/{group,join,devices}.rs`, `crates/im-core/src/client/gateway.rs`
  (`Gateway.list`), `docs/protocol.md`, `docs/storage.md`,
  `docs/features.md`
- Test: unit tests in `tokens.rs`; `crates/im-evidence/tests/access.rs`
  (new)

**Interfaces:**
- Consumes: task 1 `Gateway`, `SeenKey`; task 2 `Mailboxes::get`; task 4
  `Reply::TokenKeys`, `SignedKeyList::verify`.
- Produces:
  - `Gateway.list: Option<SignedKeyList>` (serde default): the last checked
    list of the gateway.
  - `pub(super) enum Pay { Token(AccessToken), Enrollment(Token) }`.
  - `impl Client { pub(super) fn pay(&mut self, gateway: GatewayId) -> Result<Pay>; pub(super) fn settle(&mut self, gateway: GatewayId, pay: &Pay, result: &Result<Reply>) -> Result<bool>; pub(super) fn refill(&mut self, gateway: GatewayId) -> Result<()>; pub(super) fn refresh_keys(&mut self, gateway: GatewayId) -> Result<()> }`.
  - `fn create_log(&mut self, gateway: GatewayId) -> Result<(LogRef, Token, bool)>`
    on `Client` (the `bool`: paid with a token) in place of the free
    function; it runs `pay`, the request, `settle`, and one more round when
    `settle` says so. a log paid by a token sends `CreateJoinBox` with no
    enrollment and no token; the chat gets `paid = true`.
  - new `Problem::ChatLimit` ("Chat limit of this server reached") and
    `Problem::NoAccess` (the text of task 3, if task 3 did not add it).
- rules:
  - `pay`: with a registration: `refill` when the stock is under 10, then
    give the first token of the stock (it stays in the stock). with no
    registration: the enrollment; with neither: `Problem::NoAccess`. a
    halted gateway (task 7) gives no token.
  - `settle`: success removes the token; `Conflict` and `Unauthorized`
    remove it and return `true` (pay again); `Expired` removes it, runs
    `refresh_keys`, and returns `true`; a network error or `Unavailable`
    keeps it and returns `false`. `create_log` pays again at most 3 times.
  - `refresh_keys`: `TokenKeys`; `list.verify` with the pin of the gateway
    must pass, `publics` must have one key for each listed key, and each
    one must hash to its `id` (else the error `Problem::Invalid`; task 7
    makes it a halt); save the list, the keys and `batch` on the gateway;
    drop each stock token of a key that is not listed; send the tokens of
    listed keys that are not current in `Exchange` requests of at most
    `batch` tokens and put the new ones in the stock.
  - `refresh_keys` runs before the first `Issue` of a gateway in a process,
    after `Expired`, and in `sync()` when the client clock (`now()`) is
    past `ends_at` of the current chat key that the gateway entry holds (at
    most once in one pass).
  - `refill`: `blind` `batch` times, `Issue { kind: Chat }`,
    `finalize_batch` with the public key of the `key` in the reply; a `key`
    that is not the current chat key of the saved list is refused (after
    one `refresh_keys`). on `Quota` the count halves (to 1) and the issue
    is tried again; when 1 is refused the gateway is dry: no more `Issue`
    for it in this process (`Client.dry: BTreeSet<GatewayId>`), and `pay`
    with an empty stock gives `Problem::ChatLimit`. `Quota` with tokens
    left in the stock is no error.
  - the blind states stay in memory only; a lost `Issue` reply loses that
    batch (the server counts it; the owner accepted lost places, spec
    decision 13).

- [ ] **Step 1: write the failing tests**. the test makes the registration
      itself: `add_voucher()` on the service, one `Redeem` request with its
      own secret and one blinded element, then `edit_state` puts the secret
      in `registration` of gateway 0 and removes `enrollment`.

```rust
#[test] fn a_registered_gateway_pays_a_new_chat_with_a_token()
// create_contact: CreateLog carries token and no enrollment,
// CreateJoinBox carries neither; the stock is 49.
#[test] fn a_lost_create_reply_does_not_spend_twice()
// Fault::LoseCreateLogReply once: create_contact fails and the stock
// is 50; the retry sends the same token, gets Conflict, pays with the
// next one; one chat in the profile; the stock is 48.
#[test] fn an_empty_budget_stops_new_chats_with_a_clear_problem()
// chat_budget 1 (used by the redeem): Problem::ChatLimit; chats and
// stock unchanged; a second create_contact sends no Issue.
#[test] fn the_rest_of_a_budget_is_used_with_smaller_batches()
// chat_budget 31: 30 left; the stock is 25 after the first refill.
#[test] fn the_client_uses_the_batch_size_of_the_gateway()
// batch_size 20: the first Issue has 20 blinded elements.
#[test] fn the_stock_refills_under_ten()
// the stock cut to 9 with edit_state: the next chat issues a batch.
#[test] fn tokens_of_an_old_key_are_exchanged()
// server and client clocks one period on: sync() exchanges; the
// stock keeps its count, each token has the new key ID.
#[test] fn tokens_of_a_rotated_key_are_dropped_and_issued_again()
// rotate_token_keys(): create_contact gets Expired, drops the dead
// tokens, issues a batch, and makes the chat.
#[test] fn a_key_that_does_not_hash_to_its_id_is_refused()
#[test] fn a_list_with_a_bad_signature_is_refused()
// both: Problem::Invalid, no Issue is sent, the stock is unchanged.
#[test] fn a_gateway_with_only_enrollment_still_works()
```

- [ ] **Step 2:** `cargo test -q -p im-evidence --test access`; they fail.
- [ ] **Step 3:** implement; add `Fault::LoseCreateLogReply` and a mailbox
      that changes a `TokenKeys` reply to the common test module.
- [ ] **Step 4:** documents: `docs/protocol.md` (how the client pays and
      what it checks in a key list), `docs/storage.md` (the stock and the
      list), `docs/features.md`.
- [ ] **Step 5:**
      `cargo test -q -p im-core -p im-evidence 2>&1 | tail -n 30`; all
      pass. commit `feat: pay for new logs with tokens`.

### Task 6: redeem a voucher

**Files:**
- Modify: `crates/im-core/src/client/tokens.rs`,
  `crates/im-core/src/client.rs`, `crates/im-core/src/client/devices.rs`
  (`create_self`), `crates/im-app/src/worker.rs` (`Start::Voucher`,
  `Command::Redeem`), `crates/im-tui/src/setup.rs` (first start takes
  `imv1:`), `README.md` (first start with a voucher, an example),
  `docs/features.md`
- Test: `crates/im-evidence/tests/access.rs`, `crates/im-tui/src/setup.rs`
  unit test

**Interfaces:**
- Consumes: task 5 `refresh_keys`, `create_log`;
  `im_wire::voucher::VoucherCode`.
- Produces:
  - `Client::redeem(&mut self, code: &str) -> Result<GatewayId>`: decode
    the code, find or add the gateway by pin, refuse a second registration
    on one gateway (`RedeemProblem::Registered`), `refresh_keys`, make the
    secret, blind `batch` elements (one more when the gateway is the first
    one and the profile has no self group), `Redeem`, finalize, then save
    the registration and the stock in one transaction. no registration is
    saved before the reply. then, in the case of the one more token, make
    the self group; a failure of that step does not fail the redeem.
  - `Client::initialize_with_voucher(vault, connector: Box<dyn Connector>, code: &str) -> Result<Self>`:
    a new profile whose first gateway comes from the voucher. a refused
    redeem saves no state, as a refused `initialize` today.
  - `pub enum RedeemProblem { Invalid, Used, Full, Registered }` with
    texts: "This code is damaged; ask for a new code", "This code was used;
    ask for another", "This server takes no new people today; try again
    tomorrow", "You already have access to this server". a text that does
    not decode and `Unauthorized` map to `Invalid`, `Conflict` to `Used`,
    `Quota` to `Full`.
  - `im_app::worker::Start::Voucher(VoucherInput { code: Zeroizing<String> })`;
    `Command::Redeem { code: Zeroizing<String> }` for a later redeem (the
    screens in stage E).
  - the first-start form of `im` (`setup.rs`) takes an `imv1:` code as it
    takes `ims1:`; it needs no enrollment.
  - test support: `Shared::voucher_client(name)` makes a profile from a new
    voucher.

- [ ] **Step 1: write the failing tests**:

```rust
#[test] fn a_voucher_makes_a_profile_that_can_chat()
// initialize_with_voucher, create_contact, the peer (also from a
// voucher) joins; texts go; GatewayView.registered is true; no
// request carries an enrollment.
#[test] fn a_used_voucher_leaves_no_registration()
// a second profile redeems the same code: RedeemProblem::Used; its
// gateway has registration None and an empty stock.
#[test] fn a_full_day_shows_try_again_tomorrow()
// daily_registrations 1: RedeemProblem::Full; the next day it works
// with the same code.
#[test] fn the_self_group_costs_no_chat_token_of_the_batch()
// after initialize_with_voucher: the self group is there and the
// stock is 50.
#[test] fn a_second_redeem_on_one_gateway_is_refused()
// RedeemProblem::Registered, and the second voucher is not spent.
#[test] fn an_enrolled_profile_gets_a_registration_by_a_voucher()
// a profile from ims1: redeems: new logs carry a token from then.
```
  and in `setup.rs`: `a_voucher_code_finishes_the_first_start_form`.

- [ ] **Step 2:** run `cargo test -q -p im-evidence --test access` and
  `cargo test -q -p im-tui setup`; they fail.
- [ ] **Step 3:** implement.
- [ ] **Step 4:** documents: `README.md` (how a person starts with an
  `imv1:` code, with an example), `docs/features.md`.
- [ ] **Step 5:**
      `cargo test -q -p im-core -p im-app -p im-tui -p im-gui -p im-evidence 2>&1 | tail -n 30`;
      all pass. commit `feat: redeem a voucher of a gateway`.

### Task 7: key consistency

**Files:**
- Create: `crates/im-core/src/client/keycheck.rs`
- Modify: `crates/im-core/src/client/gateway.rs` (`Gateway.told`,
  `Halt.lists`), `crates/im-core/src/client/state.rs` (`App::Keys`,
  `Chat.keys_sent`), `crates/im-core/src/client/sync.rs` and
  `client/group.rs` (send and receive),
  `crates/im-core/src/client/tokens.rs` (`refresh_keys`, `pay`),
  `crates/im-core/src/client.rs` (`resume_gateway`),
  `crates/im-app/src/worker.rs` (`Command::ResumeGateway`),
  `docs/protocol.md`, `docs/storage.md`, `docs/threat-model.md` (a3),
  `docs/backlog.md`, `docs/features.md`
- Test: unit tests in `keycheck.rs`; `crates/im-evidence/tests/access.rs`

**Interfaces:**
- Consumes: task 1 `Halt`, `GatewayProblem`; task 3 `GatewayView.halted`;
  task 4 `SignedKeyList`, `verify`, `same_keys`, `Shared::sign_key_list`;
  task 5 `refresh_keys`, `pay`, `Gateway.list`.
- Produces:
  - `Gateway.told: Option<SignedKeyList>` (serde default): the list with
    the highest counter that a peer told and the gateway did not show yet.
    `Halt.lists: Vec<SignedKeyList>` (serde default): the two lists that do
    not agree; they are the proof.
  - `pub(super) fn check_list(gateway: &mut Gateway, list: SignedKeyList, publics: &[PublicKey]) -> Result<(), GatewayProblem>`,
    for a list from the gateway itself:
    1. `verify` with the pin fails, or `publics` does not have one key for
       each listed key that hashes to its `id`: `BadKey`.
    2. the held `gateway.list` has a higher counter, or the same counter
       and not the same keys: `KeySplit`.
    3. `gateway.told` has a higher counter, or the same counter and not the
       same keys: `KeySplit`.
    4. else the list becomes `gateway.list`, `gateway.keys` gets its keys
       with the public keys, and a `told` that is not newer goes.
  - `pub(super) fn check_told(gateway: &mut Gateway, list: SignedKeyList) -> Result<bool, GatewayProblem>`,
    for a list from a peer (`true`: read the list of the gateway soon):
    1. `verify` with the pin fails: `Ok(false)`, nothing changes. a peer
       cannot make such a list, and a bad one says nothing of the gateway.
    2. the same counter as `gateway.list`: the same keys are `Ok(false)`,
       other keys are `KeySplit`.
    3. a lower counter than `gateway.list`: `Ok(false)` (an old list).
    4. a higher counter, or no held list: the same counter as the held
       `told` with other keys is `KeySplit`; a higher counter than the held
       `told` (or no `told`) replaces it; `Ok(true)`.
  - a `KeySplit` or a `BadKey` sets
    `gateway.halted = Some(Halt { problem, chat, lists })` (`chat` for a
    list from a peer) and changes no held list. a halted gateway: `pay`
    gives `Problem::NoAccess` in place of a token (an enrollment of that
    gateway still pays), `refill` and the exchange stop. reads, sends, and
    other gateways go on.
  - `refresh_keys` uses `check_list`. a `true` of `check_told` makes
    `sync()` run `refresh_keys` for that gateway, at most once in one pass.
  - `App::Keys { version: 1, list: SignedKeyList }`: a client with a
    registration on the gateway of a chat sends its held list in each ready
    chat there (a direct chat, and a group in which it can write), once for
    each counter: `Chat.keys_sent: u64` (serde default 0) is the counter of
    the last record. it is sealed and queued like `App::Caps`. a receiver
    with a registration on the gateway of the chat runs `check_told`;
    another receiver ignores the record. an old client ignores the unknown
    kind (the `Err(_)` arm of `receive`).
  - `Client::resume_gateway(&mut self, id: GatewayId) -> Result<()>`:
    removes the halt, `list`, and `told`; the next `refresh_keys` takes the
    list of the gateway as the new base. it is the way out after a gateway
    came back from a backup (its counter went down).
    `Command::ResumeGateway { id }` in the worker.
  - `Reply::Issued`, `Reply::Registered`, and `Reply::Refunded` with a
    `key` that is not the current chat key of `gateway.list` are refused.
- documents: `docs/threat-model.md` a3 gets the control as built and its
  limits: a person with no peer on the gateway cannot compare; an operator
  that makes a new list (a higher counter) for each person in turn keeps
  two persons on different keys, which shows as key changes with no
  turnover and is not found by the client; a gateway that comes back from a
  backup looks like a split. `docs/backlog.md` gets the follow-ups: a way
  to export the two lists of a split as a proof; a rule against key changes
  before the end of a period; the screen of a halted gateway (stage E).

- [ ] **Step 1: write the failing tests**:

```rust
// keycheck.rs (the test signs lists with its own rcgen identity)
#[test] fn a_first_list_is_taken()
#[test] fn a_list_with_a_bad_signature_is_a_bad_key()
#[test] fn a_public_key_that_does_not_hash_to_its_id_is_a_bad_key()
#[test] fn one_counter_with_other_keys_is_a_split()
#[test] fn a_lower_counter_from_the_gateway_is_a_split()
#[test] fn a_higher_counter_replaces_the_list()
#[test] fn a_told_list_with_one_counter_and_other_keys_is_a_split()
#[test] fn a_told_list_with_a_higher_counter_waits_for_the_gateway()
// told is kept and the result is true. then, from the gateway: the
// same list: no problem, told is none; a lower counter: KeySplit;
// the same counter with other keys: KeySplit.
#[test] fn an_older_told_list_is_ignored()
#[test] fn a_told_list_with_a_bad_signature_is_ignored()
// no halt, no told, Ok(false).
#[test] fn a_split_keeps_both_lists()
// access.rs
#[test] fn peers_tell_their_list_in_the_chat()
// after a chat of two voucher profiles: keys_sent of each side is
// the counter of the list, and no gateway is halted.
#[test] fn a_split_key_halts_only_its_gateway()
// bob's mailbox for A gives, in each TokenKeys reply, a list with
// the same counter and another invite key ID, signed by the test
// with the identity of A: after a text from alice and a sync, bob's
// gateway A is halted with KeySplit, halted_chat is that chat, and
// the halt holds two lists; create_contact on A fails with
// NoAccess; texts in the chat still go; a chat on gateway B works.
#[test] fn a_person_can_resume_a_halted_gateway()
// resume_gateway: no halt, create_contact works again.
#[test] fn a_turnover_makes_a_new_keys_record()
// the server clock one period on: alice refreshes and tells the new
// list; bob reads the list of the gateway in his next sync and has
// the same counter; nobody is halted.
```

- [ ] **Step 2:** run the tests; they fail.
- [ ] **Step 3:** implement. the test of task 5 for a bad key (`access.rs`)
      now expects a halt with `BadKey`.
- [ ] **Step 4:** the documents above; `docs/protocol.md` gets `App::Keys`,
      `docs/storage.md` the new fields.
- [ ] **Step 5:**
      `cargo test -q -p im-core -p im-app -p im-evidence 2>&1 | tail -n 30`;
      all pass. commit
      `feat: compare the key list of a gateway with peers`.

### Task 8: gateways on linked devices

**Files:**
- Modify: `crates/im-core/src/group/link_code.rs` (`LinkReply`, the
  prefix), `crates/im-core/src/client/devices.rs`,
  `crates/im-core/src/client/transfer.rs` (`ChatOffer`, `SelfApp`),
  `docs/protocol.md`, `docs/features.md`
- Test: `crates/im-evidence/tests/devices.rs`,
  `crates/im-evidence/tests/devices_sync.rs`, unit tests in `link_code.rs`

**Interfaces:**
- Consumes: task 1 `Gateway`, `add_gateway`; task 5 `refill`; task 6
  `redeem`.
- Produces:
  - `LinkReply { log, gateways: Vec<GatewayGrant>, welcome }` where
    `pub struct GatewayGrant { endpoint: String, pin: Token, name: String, registration: Option<Token>, enrollment: Option<Token> }`
    (serde, `deny_unknown_fields`, no `Debug`); the first entry is the
    first gateway. the plaintext is the log tokens, a `u32` big-endian
    length and the JSON of the grants (at most 64 KiB), then the welcome.
    the link code prefix goes from `IMLNK002` to `IMLNK003`; a code with an
    older prefix is refused with `UnsupportedCode`, as `IMLNK001` today. no
    token goes in the reply.
  - `SelfApp::Gateway { version: 1, grant: GatewayGrant }`: a device that
    redeems, or that adds a gateway, tells the other devices; they add the
    gateway, and set its registration or enrollment when they have none. a
    device never replaces a registration that it holds.
  - `ChatOffer.gateway: Option<ConnectionInfo>` (serde default; none means
    the first gateway). the new device finds the gateway by pin or adds it.
  - a linked device issues its own stock at its first need.

- [ ] **Step 1: write the failing tests**:

```rust
#[test] fn a_link_reply_carries_the_gateways()     // link_code.rs
#[test] fn an_imlnk002_code_is_refused_as_unsupported()
#[test] fn a_linked_device_pays_with_its_own_tokens()
// D1 from a voucher links D2: D2 has the registration and an empty
// stock; D2 makes a contact: it issues a batch; the stock of D1 is
// unchanged; no token is in both stocks.
#[test] fn a_chat_on_the_second_gateway_moves_to_a_new_device()
// D2 reads and writes the chat through gateway B.
#[test] fn a_redeem_on_one_device_reaches_the_other()
// D1 redeems a voucher of gateway B after the link: after a sync D2
// has gateway B with the same registration.
```

- [ ] **Step 2:** run; they fail. **Step 3:** implement.
- [ ] **Step 4:** documents: `docs/protocol.md` (`IMLNK003`, the link
  reply, `SelfApp::Gateway`, the offer), `docs/features.md`.
- [ ] **Step 5:**
      `cargo test -q -p im-core -p im-evidence 2>&1 | tail -n 30`; all
      pass. commit `feat: give the gateways of a profile to its devices`.

### Task 9: delete a chat and get the place back

**Files:**
- Modify: `crates/im-core/src/client/group.rs` (`leave`, `leave_direct`,
  `delete_and_tell`), `crates/im-core/src/client/tokens.rs`,
  `docs/features.md`, `docs/protocol.md`
- Test: `crates/im-evidence/tests/access.rs`

**Interfaces:**
- Consumes: task 1 `Chat.paid`; task 5 stock, `refresh_keys`.
- Produces: `fn refund(&mut self, chat: &Chat) -> Result<bool>` in
  `tokens.rs`: `DeleteLog` with the manage token and one blinded element;
  the finalized token goes to the stock of the gateway of the chat. it runs
  on the device where the person deletes the chat, and only when the chat
  is `paid`, this device holds its manage token, the gateway has a
  registration, and nobody else reads the log: a direct chat still in
  `Stage::Creating` or with `Problem::PeerLeft`, or a group with no other
  member. in other cases the log lives on and no place returns (spec). a
  device that learns of the delete from another own device sends no
  `DeleteLog`. a failed refund does not stop the delete of the chat on this
  device.

- [ ] **Step 1: write the failing tests**:

```rust
#[test] fn deleting_an_unused_contact_gives_the_token_back()
// create_contact, then leave: the stock is back at its count; the
// log is gone on the server (Fetch with its read token:
// Unauthorized).
#[test] fn deleting_a_chat_after_the_peer_left_refunds()
#[test] fn leaving_a_live_group_keeps_the_log_and_refunds_nothing()
#[test] fn a_chat_paid_by_enrollment_is_deleted_with_no_refund()
// no DeleteLog request is sent.
#[test] fn a_failed_refund_still_deletes_the_chat()
```

- [ ] **Step 2:** run; they fail. **Step 3:** implement.
- [ ] **Step 4:** documents: `docs/features.md`, `docs/protocol.md` (when
      the client sends `DeleteLog`).
- [ ] **Step 5:**
      `cargo test -q -p im-core -p im-evidence 2>&1 | tail -n 30`; all
      pass. commit `feat: return the place of a deleted chat`.

### Task 10: status, last sweep, and the full run

**Files:**
- Modify: `README.md` (current status), `docs/features.md`,
  `docs/protocol.md`, `docs/storage.md`, `docs/threat-model.md`,
  `docs/backlog.md`

- [ ] **Step 1:** `README.md`, section "current status": stage B is done;
      what a person can do now and what waits for stages C to E.
- [ ] **Step 2:** read each document that tasks 1 to 9 changed against the
      code; correct what does not agree. each claim has its code.
- [ ] **Step 3:** `docs/backlog.md`: remove the done stage B items of
      "gateways stage A follow-ups"; add "gateways stage B follow-ups":
      helper logs cost a token until stage C; a lost `Redeem` reply wastes
      the voucher until stage C; the items of task 7 that are still open.
- [ ] **Step 4:** `awk 'length > 75'` on each changed document prints
  nothing; links resolve.
- [ ] **Step 5:**
      `caffeinate -i cargo test -q --workspace 2>&1 | tail -n 30`; 0
      failed. `cargo fmt --check` and
      `cargo clippy --workspace --all-targets` add no new finding in the
      touched crates.
- [ ] **Step 6:** commit `docs: describe the client side of access`.
