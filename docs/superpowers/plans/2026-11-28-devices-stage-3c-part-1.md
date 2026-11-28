# devices stage 3c, part 1: the history out of the state record

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** the history of each chat lives in records of its own in the
vault, so that a long history does not fill the profile and does not count
in a sync pass.

**Architecture:** `Chat::messages` becomes `Messages`: a shared list (an
`Arc`) that a change copies once, and that remembers the list of its last
save. a save of the state writes the state JSON with no messages, and for
each chat only the chunks of 256 entries that changed. a load of a state
with no cached value reads the chunks; an older state with the messages
inside moves them out at its next save.

**Tech Stack:** Rust, serde JSON, SQLCipher vault (`im_records`), the
decoded-record cache of `vault.rs`.

**Spec:**
[`docs/superpowers/specs/2026-11-28-devices-3c-history-design.md`](../specs/2026-11-28-devices-3c-history-design.md),
"part 1".

## Global Constraints

- branch `feat/devices-3c`. the owner merges; do not push.
- source lines at most 75 characters; a comment block at most 3 lines (10
  before a function); [coding style](../../rules/code.md).
- the snapshot for the screens keeps its form (`ChatView::messages`), so no
  view crate changes.
- each chunk holds at most `HISTORY_CHUNK = 256` entries, under the key
  `history/<chat id>/<chunk number>` in `im_records`.
- the state record holds no `messages` after its next save; `MAX_STATE` (16
  MiB) applies to the state without the history.
- an older state (messages inside the state JSON) loads, and its next save
  moves the messages out in the same transaction.
- a quiet sync pass still decodes and writes no state
  (`a_quiet_pass_decodes_and_writes_no_state`).
- each task updates the agent documentation of what it adds: the table of
  [`AGENTS.md`](../../../AGENTS.md),
  [`docs/code-map.md`](../../code-map.md),
  [`docs/features.md`](../../features.md), and
  [`docs/storage.md`](../../storage.md).

## Review Focus

1. a change of one old entry (a delivery mark, a delete) in a long chat:
   only its chunk is written (task 3,
   `a_change_of_an_old_entry_writes_its_chunk`).
2. a crash between the write of the chunks and of the state: both are in
   one vault transaction, so a restart sees the old or the new form, never
   a mix (task 3, `a_failed_save_keeps_the_old_history`).
3. a chat that is deleted: its chunks go too, and no old text stays in the
   vault (task 3, `a_deleted_chat_leaves_no_history`).
4. a history that shrinks (the deletion of the last entries): the chunks
   past the end go (task 3, `a_shorter_history_removes_its_last_chunks`).
5. a save in which the state JSON did not change but the history did: the
   cache must take the new history (task 2,
   `a_put_with_the_same_bytes_keeps_the_new_value`).

---

### Task 1: the shared list of history entries

**Files:**

- Create: `crates/im-core/src/client/history.rs`
- Modify: `crates/im-core/src/client/state.rs` (`History`: derive
  `PartialEq`; `Chat::messages: Messages`)
- Modify: `crates/im-core/src/client.rs` (`mod history`)
- Modify: `docs/code-map.md`, `AGENTS.md` (the new module)
- Test: unit tests in `history.rs`; the unit tests of `state.rs`

**Interfaces:**

- Produces, in `history.rs`:
  - `pub(super) const HISTORY_CHUNK: usize = 256;`
  - `#[derive(Clone, Default)] pub(super) struct Messages { entries: Arc<Vec<History>>, saved: Arc<Vec<History>> }`,
    with `Deref<Target = Vec<History>>` and `DerefMut` (`Arc::make_mut`),
    and `Deserialize` from a plain list (the older state).
  - `Messages::loaded(entries: Vec<History>) -> Self`: `saved` is the same
    `Arc`, so the list is unchanged.
  - `Messages::is_changed(&self) -> bool`: not
    `Arc::ptr_eq(entries, saved)`.
  - `Messages::changed_chunks(&self) -> Vec<usize>`: the chunk numbers
    whose entries differ from `saved` (compare slices), and each chunk that
    `saved` has and `entries` has not.
  - `Messages::chunk(&self, number: usize) -> &[History]`,
    `Messages::chunk_count(&self) -> usize`.
  - `Messages::mark_saved(&mut self)`: `saved = entries.clone()` (the
    `Arc`).
- `Chat::messages` keeps `#[serde(default)]` in this task (still in the
  state JSON); task 3 changes that.
- [ ] **Step 1: Write the failing tests** in `history.rs`:

```rust
#[test]
fn a_clone_shares_the_entries() {
    // loaded(1000 entries); clone; Arc::ptr_eq on both `entries`
}

#[test]
fn a_read_marks_nothing() {
    // loaded(..); iter, len, last, index: is_changed() == false
}

#[test]
fn a_change_marks_the_list_and_keeps_the_clone() {
    // let a = loaded(3); let mut b = a.clone(); b.push(entry);
    // b.is_changed(); !a.is_changed(); a.len() == 3
}

#[test]
fn changed_chunks_name_only_the_changed_chunk() {
    // loaded(600 entries): chunks 0, 1, 2; change entry 300 -> [1];
    // push one more -> [1, 2]; truncate to 200 -> [0, 1, 2]
}

#[test]
fn mark_saved_clears_the_change() {}

#[test]
fn an_old_inline_list_reads_as_changed() {
    // serde_json::from_value::<Messages>(json!([entry])) -> is_changed()
}
```

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-core --lib history`. Expected: FAIL (no module).
- [ ] **Step 3: Implement** `Messages` and change `Chat::messages` to it.
      The call sites that use `messages` as a `Vec` keep working through
      `Deref`/`DerefMut`; fix only those that do not compile.
- [ ] **Step 4: Run the tests.** `cargo test -q -p im-core --lib history`,
      `cargo test -q -p im-core --lib state`,
      `cargo test -q -p im-evidence --test chat_view`. Expected: PASS.
- [ ] **Step 5: Docs:** the module in `docs/code-map.md` and in the table
      of `AGENTS.md` ("history of a chat").
- [ ] **Step 6: Commit** `feat: the history of a chat is a shared list`.

### Task 2: the vault cache takes a value with the same bytes

**Files:**

- Modify: `crates/im-core/src/vault.rs` (`cached_put`, a new
  `cached_get_with`)
- Test: unit tests in `vault.rs`

**Interfaces:**

- Produces:
  - `cached_put`: a value with the same bytes as the current one is not
    written again, but it is staged as the new cached value (today it is
    skipped, and the cache keeps the old value).
  - `pub fn cached_get_with<T>(conn: &Connection, key: &str, fill: impl FnOnce(&Connection, &mut T) -> Result<()>) -> Result<Option<T>>`:
    as `cached_get`, but on a miss it runs `fill` on the decoded value
    before the cache keeps it.

- [ ] **Step 1: Write the failing tests** in `vault.rs`:

```rust
#[test]
fn a_put_with_the_same_bytes_keeps_the_new_value() {
    // a value type whose JSON skips one field; put v1 (field 1), then
    // put v2 with the same JSON (field 2); after the commit,
    // cached_get returns field 2, and the record was written one time.
}

#[test]
fn cached_get_with_fills_only_on_a_miss() {
    // fill counts its calls: two reads -> one call
}
```

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-core --lib vault`. Expected: FAIL.
- [ ] **Step 3: Implement** both.
- [ ] **Step 4: Run the tests.** `cargo test -q -p im-core --lib vault`,
      `cargo test -q -p im-evidence --test sync_cost`. Expected: PASS.
- [ ] **Step 5: Commit** `fix: the vault cache takes a value with the same
      bytes`.

### Task 3: the history in records of its own

**Files:**

- Modify: `crates/im-core/src/client/history.rs` (`load`, `store`,
  `forget`)
- Modify: `crates/im-core/src/client/state.rs` (`State::load` with
  `cached_get_with`, `State::save`; `Chat::messages` with
  `#[serde(default, skip_serializing)]`)
- Modify: `docs/storage.md` (the history records, the chunk, the move of an
  older state)
- Test: `crates/im-evidence/tests/history_store.rs` (new),
  `crates/im-evidence/tests/sync_cost.rs`

**Interfaces:**

- Consumes: `Messages` (task 1), `cached_get_with`, the new `cached_put`
  (task 2).
- Produces, in `history.rs`:
  - `pub(super) fn load(conn: &Connection, chat: &str) -> Result<Vec<History>>`:
    the chunks `0..` until the first missing one.
  - `pub(super) fn store(conn: &Connection, chat: &str, messages: &Messages) -> Result<()>`:
    writes each changed chunk (`record_put`), and deletes the chunks from
    `chunk_count()` to the old count.
  - `pub(super) fn forget(conn: &Connection, chat: &str) -> Result<()>`:
    deletes each chunk of the chat.
- `State::load`: on a cache miss, for each chat with an empty `messages`,
  `messages = Messages::loaded(history::load(..)?)`; a chat whose state
  JSON still had messages keeps them as changed.
- `State::save`: for each chat with `messages.is_changed()`,
  `history::store`; for each chat of the state before the save (the cached
  value) that is not in this state, `history::forget`; then the state JSON
  with no messages; the staged value has `mark_saved` on each chat. all in
  the transaction of the caller.
- [ ] **Step 1: Write the failing tests** in
      `crates/im-evidence/tests/history_store.rs`, on a real vault (the
      `Fixture` of `common`) and a direct chat of alice and bob:

```rust
#[test]
fn the_history_is_out_of_the_state_record() -> Result<()> {
    // 300 texts; the stored state JSON (test hook state_json) has no
    // "messages"; a reopen of alice shows the 300 texts in order.
}

#[test]
fn an_old_state_with_inline_history_moves_it_out() -> Result<()> {
    // a test hook writes the state JSON with messages inside (the old
    // form) and drops the chunks; reopen: the texts show; one send;
    // the state JSON has no "messages", the chunks hold all texts.
}

#[test]
fn a_long_history_does_not_fill_the_profile() -> Result<()> {
    // 600 texts of 32 KiB (about 19 MiB, over MAX_STATE): each send
    // works, and a reopen shows them.
}

#[test]
fn a_change_of_an_old_entry_writes_its_chunk() -> Result<()> {
    // 600 texts; delete text 10 (delete.rs); the writes of the keys
    // history/<id>/0..2 (record_io) are 1, 0, 0.
}

#[test]
fn a_shorter_history_removes_its_last_chunks() -> Result<()> {}

#[test]
fn a_deleted_chat_leaves_no_history() -> Result<()> {
    // delete the chat: no key history/<id>/ stays (test hook).
}

#[test]
fn a_failed_save_keeps_the_old_history() -> Result<()> {
    // a transaction that saves the state with a new entry, then fails:
    // a reopen shows the old history, and the cache too.
}
```

in `sync_cost.rs`: `a_new_message_writes_one_chunk` (a chat with 600
entries gets one text: one chunk write, the state written once).

- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-evidence --test history_store`. Expected: FAIL.
- [ ] **Step 3: Implement** `load`, `store`, `forget`, the load and the
      save of `State`, and the test hooks that the tests name
      (`#[cfg(feature = "test-hooks")]`).
- [ ] **Step 4: Run the tests.** `cargo test -q -p im-evidence --test
      history_store`, `--test sync_cost`, `--test direct_chat`, `--test
      groups`, `--test devices_sync`, and `cargo test -q -p im-core --lib
      state`. Expected: PASS; the quiet pass still counts 0.
- [ ] **Step 5: Docs:** `docs/storage.md` (the history records, the chunk
      of 256 entries, the move of an older state, `MAX_STATE` without the
      history), `docs/features.md` (the files and the tests).
- [ ] **Step 6: Commit** `feat: the history of a chat in records of its
      own`.

### the end of part 1

- [ ] the state form is shared by each crate: the full workspace one time,
      `caffeinate -i cargo test -q --workspace 2>&1 | tail -n 30`, then
      `cargo clippy --locked --workspace --all-targets -- -D warnings` and
      `cargo fmt --all --check`.
- [ ] remove the item "the history of each chat in a table of its own" from
      `docs/backlog.md`; update `docs/superpowers/README.md`.
- [ ] the final review of part 1; residual findings go to
      `docs/backlog.md`.
