# device removal security residuals, implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use
> superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** a removed device loses the write token of a direct chat, the
manage token of a group, and any power to change the names and dates of the
staying own devices.

**Architecture:** three independent changes in `im-core`: a stricter
`open_self` check; a rotating removal commit in a group where the own
person holds manage; a rotation of a direct chat by its manage holder with
a new sealed record that gives the new write token to the peer.

**Tech Stack:** Rust, `im-core` (OpenMLS), tests in `im-evidence`.

**Spec:** [design](../specs/2026-12-05-removal-security-design.md)

## Global Constraints

- branch `feat/removal-security`, from `master`.
- no change of the server or of `im-wire` operations.
- new state fields `#[serde(default)]`; no vault schema step.
- a new record kind of a direct chat is skipped by an older client (the
  version rule of release 0.1).
- the rotation rule of `rotate` in `client/group.rs` holds everywhere: new
  tokens saved before the network call; old manage, then new; drop only
  when both are `Unauthorized`.
- tests: one by name while you write; before a commit the tests of the task
  and the unit tests of each changed module (AGENTS.md, "tests").
- markdown: Simplified Technical English, `rumdl` with line length 75.

## Review Focus

1. a rotation that the server applied but whose reply was lost must not
   leave the remover or the peer without the new tokens (task 2 and 3
   restart tests).
2. the removed device must never get the new write token (task 3: the
   record goes in the new epoch only).
3. a peer of an older version keeps reading the direct chat (task 3: the
   new record kind is skipped, not an error).
4. the self check must not refuse a normal link or removal (task 1).

---

### Task 1: names and dates in a self group commit

**Files:** `crates/im-core/src/chat_crypto/self_group.rs` (`open_self`),
unit tests there, and an evidence test in
`crates/im-evidence/tests/devices.rs` if a forged commit can be made with
the existing hooks (else unit tests only, and say so).

- [ ] test: a commit that keeps the leaves but changes the name (or the
  link date) of a staying device is refused; a normal add by the
  primary and a normal removal pass.
- [ ] implement: compare the entries of the staying leaves of the old and
      the new `SelfState`; an add brings the entries of the new leaves
      only; a removal takes the entry of the removed leaf only.
- [ ] run `cargo test -q -p im-core --lib self_group` and the devices tests
      with `link`, `remov` in the name; commit
      `fix: a self group commit cannot change the staying devices`.

### Task 2: the removal by a manager rotates the group tokens

**Files:** `crates/im-core/src/client/devices.rs` (`sweep_removed`,
`remove_leaves`), `crates/im-core/src/client/group.rs` (reuse `Rotation`,
`rotate`, `queue_access`, `pending.rotated`); test in
`crates/im-evidence/tests/devices.rs`.

- [ ] test `a_manager_removal_rotates_the_group_at_once`: a person with two
      own devices is the owner of a group with another member; one device
      removes the other; only the remover and its server run (the other
      member stays offline); the old write and manage tokens of the removed
      device are refused (`Unauthorized`); then the other member syncs,
      takes the new tokens, and sends a text that the remover reads. also a
      stop between the rotation and the append goes on after a reopen.
- [ ] implement: in `remove_leaves` for a group whose own role holds
      manage, start the commit as a rotating one (as `change_by` does when
      a member loses a token); else as today.
- [ ] run the new test, `cargo test -q -p im-core --lib group`, the devices
      tests with `remov` and the groups tests with `rotat`; commit
      `fix: a manager's removal rotates the group tokens at once`.

### Task 3: the tokens of a direct chat

**Files:** `crates/im-core/src/client/group.rs` or a new small module
`crates/im-core/src/client/direct_tokens.rs` (the builder picks; a new
module updates `docs/code-map.md`), the direct chat paths of
`crates/im-core/src/client/sync.rs` (where a device change commit of a
direct chat is merged) and the record kinds of a direct chat (find where
direct chat app records are sealed and parsed); tests in
`crates/im-evidence/tests/devices.rs` or `direct_chat.rs`.

- [ ] tests: `a_removal_in_a_direct_chat_rotates_its_tokens` for a device
      of the creator and for a device of the peer (the manage holder
      rotates in both cases); the old write token of the removed device is
      refused; both persons send and read after;
      `a_direct_rotation_goes_on_after_a_restart` (stop after the server
      rotation, reopen); an older peer: a record of the new kind is skipped
      with no error (unit test of the parser).
- [ ] implement: on a merged commit of a direct chat that removes a leaf,
  the holder of `chat.manage` saves a `Rotation` and rotates (the group
  two-step); after the commit merged it sends a new sealed record with
  the new write token to the peer's leaves; the peer takes it and sets
  its write token; appends with the old token wait for it.
- [ ] run the new tests, `cargo test -q -p im-core --lib sync`,
      `--lib group`, the direct_chat tests and the devices tests with
      `remov`; commit
      `feat: a direct chat rotates its tokens on a device removal`.

### Task 4: documents

- [ ] docs/model.md, docs/protocol.md (the new record kind),
      docs/threat-model.md, docs/features.md, docs/backlog.md (remove the
      three items from "device removal residuals"), README.md "current
      status", docs/superpowers/README.md (the row of this stage); `rumdl`;
      commit `docs: device removal security residuals`.

### Stage end

- [ ] `caffeinate -is cargo test -q --workspace`,
      `cargo fmt --all --check`; final review of the branch.
