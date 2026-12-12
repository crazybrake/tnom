# unread count after message deletion

## scope

release scenarios 4 and 5, after the first-group-send fix on
`fix/group-first-send`. exclude a deleted text from the unread count and
the first-unread position. keep the stored read marker and log sequence
unchanged. no wire or storage format change.

the disappearing direct-chat badge reported on macOS is a separate defect.
this fix only removes deleted texts from the count.

## checks

- [state units](../../../crates/im-core/src/client/state.rs): mixed read
  and unread deletions, first-unread position, and unchanged markers.
- [group tests](../../../crates/im-evidence/tests/groups.rs): two unread
  texts deleted in order, reopen, and a later incoming text.
- [direct tests](../../../crates/im-evidence/tests/chat_view.rs): deletion
  of the only unread text and an explicit read afterwards.
- [own-device tests](../../../crates/im-evidence/tests/devices_sync.rs):
  deletion reaches both devices, read sync, and a later incoming text.
- history storage and app/GUI read-related tests; formatting, Clippy for
  the changed crate, Markdown baseline, links, and diff review.

the branch workspace run at `173cfbc` passed 2262 tests with 16 ignored. do
not repeat it for this predicate-only change; current validation uses the
affected modules and test files above. device acceptance is separate.

## status

implemented at `93d88fa` and reviewed, awaiting the owner. the new state
regression failed before the filter changed: the count stayed 2 instead of
1.

225 distinct targeted tests passed: 22 state units, 22 own-data units, 106
group tests, 41 own-device sync tests, 12 chat-view tests, six history
store tests, nine app read-related tests, four GUI unread tests, and three
terminal unread tests. `im-core` library Clippy, Rust formatting, links,
and the diff passed. Markdown has no new lint findings against the base. no
full workspace rerun, coverage, or physical-device check was done for this
fix.

## links and references

- [release](../../release.md)
- [storage](../../storage.md)
- [defects](../../../BUGS.md)
