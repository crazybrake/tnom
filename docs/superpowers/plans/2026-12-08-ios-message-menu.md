# native iOS message menu implementation plan

> use superpowers:executing-plans for inline implementation.

**Goal:** show a UIKit message preview and context actions on long press.

**Architecture:** painted GPUI message bounds feed a token-based Rust
selection API. UIKit owns context-menu gestures, preview, and dismissal.
Rust owns current-chat and action validation.

**Tech Stack:** Rust, GPUI, Objective-C, UIKit, XCTest.

**Spec:** [design](../specs/2026-12-08-ios-message-menu-design.md).

## global constraints

- iOS 17 minimum; use public UIKit APIs only.
- no profile contents on disk or in logs; keep UI work in memory.
- no new network, disk, worker wait, or timer on the main thread.
- preserve Copy and confirmed Delete for all; retain desktop behavior.

## review focus

- a partially clipped bubble must not claim a touch outside the feed.
- old tokens must not act on a newly opened chat or profile.
- deletion and permission changes must be checked at action time.
- very long text and landscape must leave actions reachable.
- native preview must close on background and privacy-gate changes.

## task 1: native message selection and UIKit presentation

files: [feed](../../../crates/im-gui/src/views/feed.rs),
[root](../../../crates/im-gui/src/views/root.rs),
[shell keys](../../../crates/im-gui/src/views/shell_keys.rs),
[host bridge](../../../apps/ios/rust/src/lib.rs), and new
[menu](../../../apps/ios/native/MessageMenu.m) and header, attached by
[main](../../../apps/ios/native/main.m).

- [x] add failing named `native_message_menu_` tests in feed for visible
  targets, copied text, confirmation, and stale selections.
- [x] run `cargo test -q -p im-gui --lib native_message_menu_` and confirm
  missing selection API failure, then implement selection and guards.
- [x] add the native menu test host under
      [tests](../../../apps/ios/tests/message-menu/) and run its XCTest
      cases.
- [x] implement public UIKit menu interaction, bounded text handoff,
  preview, and lifecycle cleanup; run native tests again.
- [x] run feed, shell, root, and menu model unit tests and the iOS
      simulator build. run simulator interaction checks. record actual
      coverage.
- [x] update README, feature map, iOS notes, architecture, and code map.
  remove the completed backlog item only when verified.
- [x] run the full workspace once, format and check the diff, then review
  and commit the branch. leave merge and push to the owner.

## verification result

on 2026-12-08: the workspace passed 2070 tests with 14 ignored before final
review. three review regressions then failed and passed after correction;
the final GUI run passed 420 tests with one ignored. four native tests
passed: two contract tests and two real-touch UI tests. the simulator app
built. a local-only probe using the production host and feed confirmed the
Metal-rendered bubble snapshot, its source position, and the adjacent
native Copy action. no test probe code is part of the shipped application.

the full workspace was not repeated after the GUI-only review fixes. the
physical-device build, signing verification, and in-place installation
passed. the app was not launched, as requested for install-only delivery.
the owner will check the interface; no physical-device UI result is
claimed. the implementation is at `752867f`.

## links and references

- [stage table](../README.md)

## open keyboard follow-up

owner request on 2026-12-08: preserve an already open chat keyboard after
closing the native message menu. the display callback sent an unconditional
backend keyboard-hide request. a real UIKit input and menu reproduced the
lost keyboard and typing focus. removing that request fixes the issue.

checks: three native contract tests and four existing UI tests passed. the
new `testMessageMenuKeepsOpenKeyboardAndDraft` failed before the fix. the
general rerun omitted it from discovery; an explicit run by name then
passed, including Copy, outside-tap cancellation, retained draft, and
continued typing. signed device build and signature verification passed;
the iPhone update was installed in place without launch. the owner
confirmed that it works on iPhone on 2026-12-08 (`11221a9`). Rust tests and
the full workspace were not repeated for this native-only change. release
scope and readiness marks do not change.
