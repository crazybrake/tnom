# iOS menu placement implementation plan

> for agentic workers: use superpowers:executing-plans in this session.

**Goal:** finish review items 14, 33, 35, and 37.

**Architecture:** UIKit owns header menu presentation; Rust validates
source-bound actions. mobile feed projection hides tombstones only.

**Tech Stack:** Rust, GPUI, UIKit UIButton/UIMenu, and XCTest.

**Spec:**
[selected behavior](../specs/2026-12-16-ios-menu-layout-design.md).

## global constraints

- no centered GPUI header menu in the native iOS path.
- preserve current messaging, deletion, and authorization operations.
- keep the deployment floor iOS 17.0, with public API only.
- other clients retain their current presentation.

## review focus

- stale menus after navigation, lock, permission loss, or changed bounds.
- repeated polls must not close a stable menu or change its destination.
- a deleted first-unread target must not leave an orphan marker or day.
- invitation summary and actions must stay visible above the QR.
- keyboard activation and native fallback must reach the same actions.

## task 1: invitation result ordering

files: [native card](../../../apps/ios/native/GroupInfo.m) and
[participant UI tests](../../../apps/ios/tests/participant/ParticipantUITests.m).

- [x] extend `testInvitationReturnCreatesTheInvitation` to require the code
      above `group-invitation-qr`, then observe its failure.
- [x] place the summary above the image in the shared code card; add the QR
      accessibility identifier. keep full Copy and Share payloads.
- [x] run that native UI case and the sharing case. update documents and
  remove the fixed live defect in the same commit.

## task 2: iOS feed without deleted placeholders

files: [feed model](../../../crates/im-gui/src/model/feed.rs) and
[feed view](../../../crates/im-gui/src/views/feed.rs).

- [x] add `phone_rows_hide_deleted_messages_and_empty_days` and
  `phone_rows_move_a_deleted_unread_target_to_the_next_visible_message`.
  assert that stored messages remain, desktop rows retain their policy,
  and no marker/day is left for a deleted-only chat.
- [x] add `phone_feed_rows_at` with the existing row-projection signature,
      backed by a private helper that skips tombstones before row creation.
      use it only in the phone view. retain original indices and failed
      sends.
- [x] run model and feed tests plus the GUI library suite. update
  documentation and remove backlog item 37 with the implementation.

## task 3: source-bound native header menus

files: add
[header menu binding under views](../../../crates/im-gui/src/views/) and
native HeaderMenus.h/m; update mobile callbacks, Shell/Root, sidebar,
header geometry, iOS Rust/native bridge, and message-menu fixture targets.

interfaces: `Root::phone_header_menu(slot, window, cx)` returns the
existing `PhoneMessageMenu`;
`Root::phone_header_action(token, code, window, cx)` validates and consumes
the selected source. C exports mirror the snapshot and action calls. slots
1 and 2 name the list and chat headers.

- [ ] add named Rust regressions for token stability, source bounds,
      changed selection/rights, rejected stale actions, and routed
      commands. add native fixture tests for list/chat menu items and
      hiding controls.
- [ ] implement cached bound targets and revalidation using existing chat
      actions. capture painted trigger bounds and add the circular ellipsis
      to the phone list. keep fallback GPUI menus for non-native tests.
- [ ] add native transparent buttons with UIMenu. update them only when
      their bound target changes and dismiss when their source is
      unavailable. route keyboard opening through a queued native
      presenter.
- [ ] run GUI tests, native menu unit and UI cases, bridge checks, scoped
      Clippy, format, Markdown/links, and diff. update code map and user
      docs.
- [ ] commit the task, then run the stage's final review and workspace gate
  once; record device acceptance separately.

## links and references

- [release scenarios](../../release.md#scenarios)
