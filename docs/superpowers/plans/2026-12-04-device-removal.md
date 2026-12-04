# device removal, implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** any own device removes another own device, also the primary,
after the profile password: from the self group, from each chat, with a
token rotation.

**Architecture:** a self group commit with one Remove, allowed for each
device of the list; a queue of chat removals in `OwnDevices` that each pass
takes (`Plan::remove_leaves`); the rotation of `Rotation` when a person
loses a leaf; actions and screens in `im-app`, `im-gui`, `im-tui`.

**Tech Stack:** Rust, OpenMLS, the in-process fixture of `im-evidence`.

**Spec:**
[`docs/superpowers/specs/2026-12-03-device-removal-design.md`](../specs/2026-12-03-device-removal-design.md).

## Global Constraints

- branch `feat/device-removal`; commit only; the owner merges and pushes.
- source lines at most 75 characters; [coding style](../../rules/code.md).
- the removal needs the profile password (`Vault::check_password`); a wrong
  one removes nothing.
- a device cannot remove itself by this action; the last device cannot go.
- a self group commit from a device that is not the primary holds exactly
  one Remove of a leaf that is not its own, and one new device list; no
  Add. when the removed leaf is the primary, the committer is the new
  primary.
- texts: "This device was removed from the profile"; "Removed a device:
  NAME"; a primary with no roots: "This device cannot link a new one: the
  roots of the chats were on the removed primary".
- [docs/model.md](../../model.md) is updated with the operation.

## Review Focus

1. two own devices remove each other at the same time: one wins, the other
   device ends removed, and no queue loops (task 2,
   `two_removals_at_the_same_time_end_with_one`).
2. the removed device comes online later and sends a self event or a text:
   the others ignore it, and its appends are refused after the rotation
   (task 3, `a_removed_device_cannot_append`).
3. a removal queue whose chat was left or deleted meanwhile: the entry
   goes, the queue goes on (task 2, `a_removal_skips_a_chat_that_is_gone`).
4. a removal of the primary: the new primary refuses a link with the reason
   and its chats still work (task 2,
   `a_device_removes_the_primary_and_becomes_primary`).
5. a wrong password: nothing changes, no commit is sent (task 2,
   `a_wrong_password_removes_nothing`).

---

### Task 1: the self group removal

**Files:**

- Modify: `crates/im-core/src/chat_crypto/self_group.rs`
  (`remove_self_device`, `open_self`)
- Test: unit tests in `self_group.rs`

**Interfaces:**

- Produces:
  `pub(crate) fn remove_self_device(conn: &Connection, gid: &[u8], signer: &SignatureKeyPair, leaf: &MemberId) -> Result<Vec<u8>>`
  (the commit bytes; the commit is pending until the log takes it, as
  `add_self_device`).
- [ ] **Step 1: Write the failing tests:**
      `a_device_removes_another_in_the_self_group`,
      `the_removal_of_the_primary_makes_the_remover_primary`,
      `a_device_cannot_remove_itself`, `a_removal_with_an_add_is_refused`
      (a crafted commit with a Remove and an Add from a device that is not
      the primary: `open_self` gives `invalid`).
- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-core --lib self_group`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -q -p im-core --lib self_group`.
- [ ] **Step 5: Commit** `feat: any own device commits a removal in the
      self group`.

### Task 2: `Client::remove_device` and its queue

**Files:**

- Modify: `crates/im-core/src/client/devices.rs` (`remove_device`,
  `DeviceView`), `crates/im-core/src/client/state.rs` (`OwnDevices`:
  `removals`), `crates/im-core/src/client/sync/own_device.rs` (the self
  commit, the removed device), `crates/im-core/src/client/watch.rs`
  (`busy`), the pass in `sync.rs`
- Test: `crates/im-evidence/tests/devices.rs`

**Interfaces:**

- Consumes: `remove_self_device` (task 1).
- Produces:
  `pub fn remove_device(&mut self, leaf: &MemberId, password: &[u8]) -> Result<()>`;
  `DeviceProblem::WrongPassword`, `DeviceProblem::RemoveSelf`,
  `DeviceProblem::NoRoots`;
  `DeviceView { removing: bool, leaf: MemberId, .. }`;
  `Snapshot::removed: bool` (this device was removed).
- [ ] **Step 1: Write the failing tests:**
      `a_device_removes_another_device`, `the_primary_removes_a_device`,
      `a_device_removes_the_primary_and_becomes_primary`,
      `the_removed_device_reads_no_new_text`,
      `a_removed_slot_takes_a_new_link`,
      `a_wrong_password_removes_nothing`, `an_offline_device_is_removed`,
      `a_removal_goes_on_after_a_restart`,
      `a_removal_skips_a_chat_that_is_gone`,
      `two_removals_at_the_same_time_end_with_one`,
      `the_removed_device_sees_it`.
- [ ] **Step 2: Run them to see them fail.**
      `cargo test -q -p im-evidence --test devices remove`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `--test devices`, `--test devices_sync`,
      `--test watch`.
- [ ] **Step 5: Docs:** model.md, protocol.md (the self group removal).
- [ ] **Step 6: Commit** `feat: any own device removes another`.

### Task 3: the tokens change when a device goes

**Files:**

- Modify: `crates/im-core/src/client/group.rs` (the rotation when a member
  loses a leaf)
- Test: `crates/im-evidence/tests/devices.rs`

**Interfaces:**

- Consumes: the chat removals of task 2.
- [ ] **Step 1: Write the failing tests:** `a_removed_device_cannot_append`
      (after the removal and one pass of the manager, an append with the
      old write token is unauthorized),
      `a_peer_manager_rotates_after_a_device_removal` (a group whose
      manager is another person).
- [ ] **Step 2: Run them to see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `--test devices`, `--test groups`.
- [ ] **Step 5: Docs:** threat-model.md (m5).
- [ ] **Step 6: Commit** `feat: the tokens change when a device goes`.

### Task 4: the action and the screens

**Files:**

- Modify: `crates/im-app/src/action.rs`, `crates/im-app/src/worker.rs`
  (`Command::RemoveDevice`), `crates/im-app/src/commands.rs`
  (`/device remove NAME`), `crates/im-app/src/state.rs` (the notices),
  `crates/im-gui/src/views/devices.rs` (Remove, the confirm with the
  password), `crates/im-tui` (the password prompt of the command)
- Test: unit tests of these files

**Interfaces:**

- Consumes: `remove_device`, `DeviceView`, `Snapshot::removed` (task 2).
- Produces:
  `Action::RemoveDevice { leaf: MemberId, password: Zeroizing<String> }`.
- [ ] **Step 1: Write the failing tests:**
      `device_remove_command_names_a_device` (commands),
      `a_remove_needs_the_password` (worker: the action reaches the core
      with it), `the_removed_notice_shows` (state),
      `remove_shows_on_other_devices_only` (GUI view model).
- [ ] **Step 2: Run them to see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `-p im-app`, `-p im-gui --lib devices`,
      `-p im-tui --lib`.
- [ ] **Step 5: Docs:** README.md, features.md, code-map, AGENTS.md.
- [ ] **Step 6: Commit** `feat: remove a device from the screens`.

### the end

- [ ] the full workspace, clippy, fmt; the final review; the plan table in
      `docs/superpowers/README.md`.
