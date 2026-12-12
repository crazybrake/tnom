# the first text after a group join

## scope and decision

fix the first text sent after a welcome, before the member has its write
token. the owner approved this release fix on 2026-12-12. branch:
`fix/group-first-send`. release scenario 5; no scope change.

a welcome already gives membership and the MLS keys. keep Setup Ready and
accept text only when the current group rights allow SEND. store the text
in the encrypted outbox as Queued. the flush skips that text until an
access record gives the write token, then sends the same record. other
records and chats still proceed. no new wire or stored fields.

the missing explanation when a person taps an existing failed-message
indicator is a separate UI defect. it is not part of this fix.

## tasks and checks

1. add regressions in
   [groups](../../../crates/im-evidence/tests/groups.rs):
   `the_first_text_after_approval_waits_for_access`,
   `the_first_text_after_a_one_time_join_waits_for_access`, and
   `a_text_waiting_for_group_access_survives_reopen`. show the failure
   before changing the product. check one exact delivery, persistence, no
   unauthorized append, and progress of another chat. update
   `a_new_member_appends_only_after_its_access_record` to accept queued
   text while still proving that append waits for access.
2. allow [send](../../../crates/im-core/src/client.rs) to queue an
   authorized text before its write token arrives. make
   [flush](../../../crates/im-core/src/client/sync.rs) wait for that token.
3. run the groups test file and the sync module units. before final review,
   run the workspace once for the shared send and flush paths. check
   formatting, documentation, and the diff. inspect the final change for
   outbox order, rights, restart, and duplicate delivery.
4. update release evidence and remove the fixed defect in the fix commit.
   keep the other owner findings open. the owner merges and pushes;
   physical device acceptance stays separate from automation.

## status

implemented at `173cfbc` and reviewed on `fix/group-first-send`, awaiting
the owner. the approval regression failed with "chat is not ready" before
the fix. all 105 groups tests and three sync module units passed. the full
workspace passed: 2262 passed, 16 ignored. the first attempt was blocked by
sandbox loopback permissions; the permitted run passed. `im-core` library
Clippy, Rust formatting, and the diff passed. Markdown checks found no new
findings compared with the base; old lint findings are in the backlog. no
iOS build, install, or physical check ran for this fix.

## links and references

- [release](../../release.md)
- [architecture](../../architecture.md)
- [defects](../../../BUGS.md)
