# iOS menu action corrections plan

**Goal:** apply the owner's explicit review items 34 and 36.

**Spec:**
[bounded correction design](../specs/2026-12-16-ios-menu-action-corrections-design.md).

## task: role actions and saved-note deletion

- [x] reproduce the forbidden group title action in
  `group_info_non_owner_has_read_only_title_without_permission_reason`.
- [x] render non-owner group titles as metadata in
  [the group snapshot](../../../crates/im-gui/src/views/root/participant/group.rs),
  preserving owner/admin actions and stale-command permission checks.
- [x] reproduce the missing saved-note menu subtype in native
  `testSavedMessagesUsesDeleteWithoutForAllAndKeepsMessagePreview`.
- [x] select kind 4 from the saved flag in
      [the feed](../../../crates/im-gui/src/views/feed.rs), and handle it
      as a message in
      [the native menu](../../../apps/ios/native/MessageMenu.m).
- [x] add saved-note wording in
      [the menu model](../../../crates/im-gui/src/model/menu.rs) for both
      the native fallback and confirmation. preserve the operation itself.
- [x] run GUI library tests: 530 passed, 1 ignored. native message-menu
      unit tests: 5 passed. full native UI suite and physical checks not
      run.
- [x] check Clippy, Rust format, Markdown, links, and diff; commit only
  these corrections with their documents.

## links and references

- [iOS review](../../backlog.md#ios-review-of-2026-12-16)
