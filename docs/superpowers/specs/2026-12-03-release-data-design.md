# release data: schema versions, stored samples, no backup text

## status

design for release 0.1, scenarios 12, 13, and 14 of
[release.md](../../release.md). branch `feat/release-data`. the removal of
a device is a separate design.

## intent

after 0.1 goes out, the owner's friends update when they like, and skip
versions. each new version must open the data of each earlier 0.1.x
version: the server database and each profile. an older client must keep
working with a newer server, and a new feature asks for an update of the
client instead of breaking it. a person learns at the first start that a
profile has no backup. today nothing checks any of this: there is no schema
version and no sample of released data.

## goals

- a schema version of the server database and of a profile, with an ordered
  list of steps from each earlier version to the current one.
- stored samples of each release: a server database, profiles, and the
  request frames of a client, made by the real code and kept in the repo.
- tests that each build opens each stored sample, migrates it, and works
  with it: the profiles open and sync with the sample server, and the
  server answers each stored frame.
- data made by a newer version is refused with a clear error and is not
  changed.
- scenario 13: the first start in `tnom-gui`, `tnom`, and the iOS app, and
  README.md, say that a profile has no backup.
- scenario 14: a written rule of protocol changes, and the test on the
  stored frames.

## non-goals

- a backup of a profile (backlog "a backup of a profile and its restore").
- a downgrade: an older version never opens data of a newer one.
- samples of versions before 0.1.0: the first sample is made at the release
  of 0.1.0 (and once now, from the current code, as `samples/0.1.0-pre`, so
  that the tests run from the start).
- old release binaries in tests.

## anti-goals

- a step that changes data and then fails half way: each migration runs in
  one transaction, and a failed one leaves the data as it was.
- a sample that the tests never open, or tests that pass on an empty sample
  directory.
- secrets of real people in the repo: samples use test passwords and test
  keys only.

## constraints

- the server and a profile both live in a `Vault` (SQLCipher,
  `crates/im-core/src/vault.rs`): the server tables are in the vault of the
  server; a profile has `im_records` and the MLS storage of OpenMLS.
- the client state is one JSON record (`client-state-v2`, `State::load` in
  `crates/im-core/src/client/state.rs`); new fields come with
  `#[serde(default)]`, and old forms are fixed at load (for example
  `close_old_joins`).
- the MLS tables are made by `run_migrations` of the OpenMLS storage only
  in `Vault::create`, not at open.
- the protocol has `PROTOCOL_VERSION` 4, `MIN_VERSION` 4, named features in
  `hello`, and the code `upgrade` ([protocol.md](../../protocol.md)).
- the release covers 0.1.x; the rule "each version opens the data of each
  earlier 0.1.x version" is in [release.md](../../release.md).

## approaches

1. **picked: samples made by the real code.** a generator (an ignored test
   in `im-evidence`) runs a scripted scenario through the real code and
   writes `samples/<version>/`. each build opens each stored sample. it
   checks the real forms of the data; the cost is binary files in the repo
   (some hundred KiB for each release) and one step at each release.
2. hand-made samples (tables and JSON written by hand): cheap, but they are
   not what the code writes after real use, so they check the wrong thing.
3. old release binaries run against new ones: the fullest check, but heavy
   (macOS builds, long runs) and not part of the normal tests.

## design

### schema versions

- the server: `PRAGMA user_version` of its vault is the schema version.
  `QueueService::new` reads it, runs each step from that version to
  `SERVER_SCHEMA` in order, in one transaction, and writes the new number.
  the checks of today ("add the column when it is missing") become step 1,
  from a database with no version (0). a version above `SERVER_SCHEMA`:
  `tnomd` refuses to start with "the database was made by a newer version
  of tnomd" and exit code of a bad configuration; nothing is written.
- a profile: a record `schema` in `im_records` holds the version.
  `Vault::open` (or the first load of the client) runs the steps from it to
  `PROFILE_SCHEMA` in one transaction. step 1 runs the OpenMLS storage
  migrations at open too (they are idempotent), so a new version of the
  `openmls` crate can add its tables. a version above `PROFILE_SCHEMA`: the
  profile does not open, with the problem "made by a newer version"; the
  screens show it as a reason, as other unlock failures.
- `#[serde(default)]` stays the way to add a field to the client state. a
  step is needed only for a change that defaults cannot make (a rename, a
  split, a new table, a changed meaning).
- each step has a test that runs it on the sample of the version before.

### stored samples

- `samples/<version>/` holds:
  - `server/`: the vault of a `tnomd` (vault files and its TLS record),
    with a test password;
  - `profiles/alice`, `profiles/bob`, `profiles/alice-2` (a linked device):
    vaults with a test password;
  - `frames.json`: each request that the clients sent while the scenario
    ran, as JSON, with the reply kind that the server gave;
  - `README.md`: the version, the commit, the date, the passwords, and how
    it was made.
- the scenario: alice and bob start by vouchers, make a direct chat and a
  group with a third person, send texts and a deleted text, verify each
  other, set names and aliases, save notes; alice links a second device,
  and the history moves to it. so each kind of record of today is in the
  sample.
- the generator: an ignored test in `crates/im-evidence/tests/samples.rs`
  (`make_samples`, run with `--ignored` and an environment variable for the
  output directory). it uses the in-process server of the tests and records
  the frames at the mailbox.
- the check, in the same test file, for each directory under `samples/`:
  copy it to a temporary directory; open the server vault with the current
  `QueueService` (the migration runs); open each profile with the current
  `Client` against that server; check the chats, the texts, the names, and
  the saved notes; run a sync pass of each profile; send a new text from
  alice to bob and read it. send each stored frame to the server and check
  that the reply kind matches the stored one and is never `invalid`. the
  test fails when `samples/` has no directory.
- the release steps in [release.md](../../release.md): run the generator on
  the release commit, commit `samples/<version>/`, and run the tests.

### data of a newer version

- the server and a profile with a schema version above the build: refused,
  unchanged, with the texts above. a test makes a sample copy with a higher
  version number and checks the refusal and that the files did not change.

### scenario 13: no backup

- the first start screens say, in one line near the password: "There is no
  backup. If you lose all your devices, this profile and its chats are
  gone." (`tnom-gui` and iOS: `crates/im-gui/src/views/onboarding.rs`;
  `tnom`: its first start view in `crates/im-tui/src/view/`). README.md
  says the same in the status and the usage.

### scenario 14: protocol rules

- [protocol.md](../../protocol.md) gets the rules: an operation and a reply
  of a released version keep their form and meaning; a new field is
  optional with a default; a new operation comes with a named feature in
  `hello`, and a client uses it only when the server names it; a server
  answers an operation it does not know with `invalid`, never by closing;
  `MIN_VERSION` goes up only in a new release with the code `upgrade`, and
  the release notes say so.
- the stored frames check the server side of the rule; the client side (a
  new client with an older server) is the feature check of each new
  operation, as `watch-v1` and `transfer-v1` do today.

## documents

[release.md](../../release.md) (the release steps, the auto marks of
scenarios 12 to 14), [protocol.md](../../protocol.md) (the rules),
[storage.md](../../storage.md) (the schema versions and steps), README.md
(no backup; the samples), [architecture.md](../../architecture.md) (the
start of `tnomd` and of a profile runs the steps),
[features.md](../../features.md), [code-map.md](../../code-map.md),
AGENTS.md.

## decisions after the builder check

- the stored frames are checked for their form, not replayed for their
  result: each frame must parse as a current `Request`, serialize back to
  the same JSON, and get a reply from `handle_frame` (not a closed
  connection). a replay of a spent token or an expired key would give
  another reply on a correct server, so the result of each operation is
  checked by the profiles that sync with the sample server instead. the
  test pins the clock of the sample server to the time of the sample
  (`advance_server_clock`), so that the sample does not expire in a year.
- one function `migrate` of the server runs first in `QueueService::new`,
  before any other table work, and covers the access tables too
  (`access::create_tables`). a database with no version is version 0; step
  1 is the work of today (the `CREATE TABLE IF NOT EXISTS` of each table,
  the column checks, `DROP COLUMN epoch`, the drop of the old
  `token_keys`), and then the version is 1. the running databases of today
  are version 0 and become 1 at the next start. samples made by the new
  code are version 1.
- a server today closes the connection when the head of a frame parses but
  the operation does not (an operation it does not know): `handle_frame`
  returns an error. this is fixed in this stage: it answers `invalid` with
  the request ID of the head, and a test sends an unknown operation and a
  known one after it on the same connection.
- a sample `key.bin` is copied with mode 0600 before it opens (git keeps no
  file mode, and the vault refuses an unsafe key mode).

## left to the builder

- the names of the constants and of the step functions.
- the exact form of `frames.json`.
- where the frames are recorded (a wrapping mailbox in the test).
- how large the scenario is, within "each kind of record of today".
