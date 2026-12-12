# group admission implementation plan

> for agentic workers: use superpowers:subagent-driven-development or
> superpowers:executing-plans to implement this plan task by task. steps
> use checkbox syntax to track work and verification.

**goal:** make a one-time invitation admit once, make every group link
require approval, and prevent duplicate memberships in one profile.

**architecture:** shared core code recognizes a group before it posts a
request. the encrypted profile stores one durable attempt, including the
member key, reply log, and exact encrypted request. the accepted MLS commit
consumes invitation uses. terminal and GUI expose the same rules.

**tech stack:** Rust, OpenMLS, SQLCipher, the existing mailbox service,
`im-app`, ratatui, and GPUI. add no dependency for this work.

**spec:** [groups design], section "admission update: 2026-11-08".

## status and handoff

the owner approved the behavior and requested this documentation commit. no
product code is changed by this plan. all implementation tasks below are
pending. another agent will implement them.

the reported duplicate admission has not been reproduced. the existing
`create_a_group_and_join_by_a_one_time_code` evidence test passes for
sequential reuse. it does not prove concurrent use or retry recovery. first
add the regression tests below; do not claim a confirmed exploit from
source inspection alone.

## global constraints

- follow `AGENTS.md`, including 75-character lines and stage commits.
- keep different member keys for different chats, as ADR 0004 requires.
- identify a group by its random 32-byte MLS ID, never its title, own
  names, aliases, invitation secret, or join box ID.
- scope local lookups by pinned service and MLS group ID. all codes for the
  same group resolve to one active chat or pending attempt.
- links always require approval by an owner or administrator that has
  `Rights::INVITE`. `InviteKind::Once` admits once without a separate
  approval. preserve existing limits: 1 to 1000 link uses, 1 to 30 days,
  defaults 50 uses and 7 days; one-time codes live 24 hours.
- a use is spent only when the add commit is accepted. rejected, pending,
  retried, and duplicate requests spend no use.
- persist keys, request bytes, codes, and retry state only in the vault.
  never include them in logs, command history, or evidence output.
- independent profiles remain independent identities. this work does not
  promise one membership per physical person.
- keep direct chat behavior and the profile lock. do not add devices,
  global keys, an account directory, or a permanent person ban.
- old group codes lack a group ID and cannot satisfy the new rule. reject
  them with a clear unsupported-code notice; do not auto-join. keep
  existing direct codes and established chats usable.
- treat stored legacy `Link` records as approval-only even when their old
  `approval` flag is false. allow the state to load and sync; new link
  records must set it true. do not invalidate an established group just
  because it contains an older link. old pending links cannot add
  automatically after the update.

## review focus

1. two requests arrive before a manager syncs: only one can spend a
   one-time invitation, including two managers racing (task 3).
2. the server stores a post but its reply is lost: retry and restart reuse
   the original key, reply log, and request (task 2).
3. two different codes name the same group: a ready chat or pending attempt
   wins before any key, log, or request is created (task 2).
4. a code names the wrong group, or a welcome arrives for another group: no
   unrelated MLS state is replaced (tasks 1 and 2).
5. a member can invite but is not an owner or admin: it cannot approve a
   link through the API, commands, or GUI (tasks 3 and 4).

## file map and interfaces

- `crates/im-core/src/group/contact.rs`: sealed group code metadata. add
  `GroupAdmission { group_id: Token, kind: InviteKind }` and
  `ContactCode::admission: Option<GroupAdmission>`; direct codes use
  `None`. seal group ID, kind, and title together under the existing
  invitation secret. the group log ID and member key stay absent. split
  metadata decoding from expiry validation: supported codes for an existing
  chat can open it even after expiry. new admission still requires an
  unexpired code; malformed or wrong-service codes fail.
- `crates/im-core/src/client.rs`: keep
  `Client::join(&mut self, text: &str) -> Result<ChatId>`; return the
  existing chat ID for an active membership or attempt. add no UI-only
  duplicate check as a substitute for this API rule.
- `crates/im-core/src/client/state.rs`: persist a `PendingJoin` on the
  chat. it holds expected group ID, code kind, join box, write token, exact
  sealed request, and post state. existing `Chat::own` and
  `Stage::Joining::reply` hold the member identity and reply log. add
  `Stage::PreparingGroupJoin` for the saved identity before the reply log
  exists; transition to `Joining` once that log is saved.
- `crates/im-core/src/client/sync.rs`: resume durable pending posts, fetch
  original replies, and pass the expected ID to welcome checks.
- `crates/im-core/src/chat_crypto/group.rs`: extend `join_group` with
  `expected: &Token`; require that ID before deleting stale MLS state.
- `crates/im-core/src/client/group.rs`: make codes from `chat.group`,
  enforce admission policy, deduplicate requests, and consume uses.
- `crates/im-core/src/group/{extension,rules}.rs`: validate link policy for
  every member that processes a commit, including approver role.
- `crates/im-server/src/lib.rs`: make replay of the exact stored post
  idempotent within its join box; preserve existing mailbox limits.
- `crates/im-app/src/{action,commands,state}.rs`: remove the optional link
  approval flag from the action and command policy.
- `crates/im-gui/src/views/group_info.rs`: remove the approval toggle and
  show the fixed rule; keep uses and days fields.
- `crates/im-evidence/tests/groups.rs`: admission and restart tests. use
  the existing mailbox fixture and fault-injection patterns.

the exact storage layout of `PendingJoin` is an implementer choice. group
identity, member key, reply log, and sealed post must survive each retry
boundary. a failed first log allocation must not create a second member
identity on restart. clean up unused temporary logs when possible.

### task 1: encode group identity and admission kind

- [ ] add codec tests in `group/contact.rs`: all codes for one group decode
      to the same ID; two groups with the same title have different IDs;
      once and link round-trip; corrupt sealed metadata fails; old group
      codes fail clearly; existing direct codes still round-trip.
- [ ] run `cargo test -q -p im-core contact 2>&1 | tail -n 30` with pipe
      failure propagation; confirm the new assertions fail first.
- [ ] implement the interfaces in the file map. use a new group code format
      marker; do not silently reinterpret `IMINV003` group codes. create
      group metadata from the existing random MLS group ID. preserve
      canonical decoding, size bounds, and pinned-service checks. validate
      expiry after the local chat lookup and before creating a new attempt.
- [ ] add an expected-ID mismatch test for `join_group`: reject before
  stale-state deletion and preserve a separately loaded group. retain
  the existing `active` guard as a second line of defense.
- [ ] rerun the focused tests, then the core crate; both must pass.
- [ ] update `docs/protocol.md` code format and commit this stage with the
      repository's required checks. do not claim retries fixed yet.

### task 2: persist and reuse one join attempt

- [ ] add evidence tests: repeated import while joining returns the same
      chat ID; another code for that group returns that ID too; a renamed
      ready member opens its existing chat. assert no extra request, member
      key, log, pending chat, or invitation use is created.
- [ ] add recovery cases: stop after saving the identity, after saving the
      reply log, before posting, after the server stores the post but
      before its reply, and before saving the welcome. reopen the vault and
      complete with one membership, one key, and the original reply.
- [ ] run
      `cargo test -q -p im-evidence --test groups join_attempt 2>&1 | tail -n 30`;
      name the new tests with `join_attempt` and confirm that the new
      behavior fails before implementation.
- [ ] save the attempt before the first `PostJoin`. retry the exact saved
      request bytes, including the original encryption nonce. fetch the
      original reply before retrying a post that may have succeeded. a
      `Closed` response alone does not prove admission failed: preserve the
      attempt and fetch its welcome until it arrives or times out. resume
      `PreparingGroupJoin` without creating a new member key; build and
      save the sealed request once its reply log is available.
- [ ] in `im-server`, return the original post number when the same
      ciphertext is already stored in that box; do not add a second row or
      spend quota. check authorization first. closed-box retries must never
      reopen admission. add the corresponding service unit test.
- [ ] store the expected ID separately from `Chat::group` until MLS has
      joined; do not make a pending chat look like loaded MLS state.
      validate the expected ID against the authenticated welcome; peers
      validate admission policy against the pre-commit state. do not mark
      an unverified code match as a new membership.
- [ ] exclude closed chats from active matching. keep a leaving chat active
      until its local membership closes. a fresh allowed attempt after exit
      uses a new key; an old one-time code remains consumed. expiry or
      explicit abandonment can close a pending attempt; neither may
      silently start a fresh attempt on a transient network error.
- [ ] run the focused evidence tests,
      `cargo test -q -p im-server 2>&1 | tail -n 30`, and the core crate.
      update `docs/storage.md` with the durable boundaries, then check and
      commit this stage.

### task 3: enforce one-time use and link approval in core

- [ ] add tests named with `admission_policy`: one-time reuse after success
      fails; two profiles post before sync and only one joins; competing
      managers cannot spend the same use twice; loss of an add reply and
      restart do not create a second member or decrement twice.
- [ ] add link tests: importing alone changes neither member count nor uses
      left; one owner/admin approval adds exactly one member and spends one
      use; rejection spends none; expiry and revocation cannot admit a
      queued request. check duplicate requests and stale approvals.
- [ ] add role cases: a member with `INVITE` may create a link but cannot
      approve it; an admin without `INVITE` cannot approve; an owner or
      admin with `INVITE` can. all peers reject an unauthorized commit.
- [ ] add re-entry cases: after leave or removal, the old one-time code
      fails, a new one-time code works, and a live link waits for a new
      approval. repeat imports while waiting reuse the same attempt.
- [ ] run
      `cargo test -q -p im-evidence --test groups admission_policy 2>&1 | tail -n 30`;
      confirm the new policy tests fail first.
- [ ] enforce `Once` with one use and no separate approval, and `Link` with
      mandatory approval. reject inconsistent `InviteOptions` from any
      caller. validate new invitation records and admission commits, not
      only `create_invite`. honor the legacy rule in global constraints;
      test loading a group with a false legacy link flag and keeping its
      requests pending. authorize the link approver's role and right.
- [ ] keep accepted commit order authoritative; validate stale plans
  against current state. count uses per invitation; an unrelated
  invitation must not pay for another code's request. do not replace
  the group commit with a server-only first-post claim.
- [ ] rerun both focused tests and all group evidence tests. retain direct
      chat and former-member regressions; check and commit the stage.

### task 4: align terminal and GUI with shared policy

- [ ] change `Action::Link` to `{ uses: u32, days: u32 }`; application
  state always creates `InviteOptions` with `approval: true` for links.
  `/link [uses=N] [days=N]` keeps its limits. accept the old `approve`
  word as a redundant alias; it must never enable auto-admission.
- [ ] remove `link_approval` and its checkbox from `group_info.rs`. show
      "Each join needs approval by an owner or admin" in the form. show
      request decisions only to eligible owners/admins; stale actions are
      still refused by the core. invitation creation keeps `INVITE`.
- [ ] add command, application, and GUI tests: default `/link` creates an
      approval link; `/link approve` has the same result; invalid limits
      fail; the form has no bypass; ineligible members have no approval
      action; repeated import focuses the existing or waiting chat in both
      clients. pending link state says "Waiting for approval".
- [ ] confirm the new tests fail before changing behavior. run each
      affected crate separately using
      `cargo test -q -p CRATE 2>&1 | tail -n 30`; on macOS include
      `im-gui`. require pass, then check and commit this stage.

### task 5: proof, current docs, and final handoff

- [ ] extend `scripts/prove_first_chat.py`: create a group link without
      `approve`, observe waiting, approve once, rename, import it again,
      and verify one chat and one member entry. include one-time replay and
      restart while waiting. inspect recipient state, not only notices.
- [ ] update `README.md`, `docs/protocol.md`, `docs/storage.md`, and the
      phase 4 group section of the macOS GUI spec. describe actual code
      versions and compatibility. replace the README pending notice only
      after implementation and evidence pass.
- [ ] update old link tests that intentionally expected auto-admission;
  keep explicit coverage for the replacement policy. do not delete a
  failing test just to make the suite green.
- [ ] run markdownlint, a 75-character line check, and local link
      validation on changed docs. run `cargo fmt --all --check`,
      `cargo clippy --locked --workspace --all-targets -- -D warnings`, and
      `cargo test --locked --workspace`. preserve pipe exit status whenever
      using `tail`; zero tests matching a filter is not a pass.
- [ ] run the terminal proof using the documented command in README. record
      actual results and remaining manual GUI checks. update plan
      checkboxes from evidence, then commit only this stage's files.

## links and references

- [groups design]
- [GUI groups plan](2026-11-08-gui-groups.md)
- [ADR 0004](../../adr/0004-identity-and-log-for-each-chat.md)
- [protocol](../../protocol.md)
- [storage](../../storage.md)
- [project instructions](../../../AGENTS.md)

[groups design]: ../specs/2026-11-03-groups-design.md
