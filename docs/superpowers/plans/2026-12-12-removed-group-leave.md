# leave a group after removal

## scope

release scenario 5 on `fix/group-first-send`. let a removed participant use
Leave group from native iOS Info, as from the chat list. this routes to the
existing confirmed Leave action and client cleanup. no membership, wire,
storage, or confirmation policy changes.

the command's setup guard must exempt leave only. keep busy and duplicate
leave guards, the owner's transfer rule, and all guards for group changes.
the closed group's local-name form is a separate backlog finding.

## checks

- native group Info snapshot: the removed member's Leave row is enabled.
- native command to app state: confirmed Leave produces one worker command,
  then rejects a repeated request while it is pending.
- group Info tests preserve the owner rule and reject member changes in a
  closed group.
- phone chat actions still require leave confirmation; owner and pending
  leave controls retain their existing behavior.
- server-backed group tests verify local cleanup after removal even when
  the server is down.
- run the tests of the changed GUI modules and the group evidence file,
  formatting, Markdown baseline, links, and diff review. no repeat of the
  branch workspace run or physical-device claim for this policy fix.

## status

implemented at `9324cdb` and reviewed, awaiting the owner. the new native
Info test failed before the fix because Leave had a not-ready disabled
reason. the row is now enabled and the action dispatches one Leave command.

202 tests in the main validation set passed: 23 native participant, 28
chat-menu, 37 group-Info, seven app leave tests, and 107 group evidence
tests. named approval/owner/pending controls also passed. Rust formatting,
links, Markdown delta, and the diff passed. no workspace rerun, coverage,
full GUI Clippy, iOS build/install, or physical check ran for this fix.

## links and references

- [release](../../release.md)
- [group Info](../../../crates/im-gui/src/views/root/participant/group.rs)
- [chat actions](../../../crates/im-gui/src/views/chat_menu.rs)
- [group tests](../../../crates/im-evidence/tests/groups.rs)
