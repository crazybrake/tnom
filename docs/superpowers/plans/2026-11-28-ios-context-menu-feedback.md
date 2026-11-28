# iOS context menu feedback and direct actions plan

**goal:** provide clear feedback and context for a held chat row, with
direct action dialogs that preserve navigation.

## owner requirements

- long press highlights the target row and emits one short tactile pulse
  when its menu opens; a drag and a normal tap emit no pulse.
- the menu title identifies the chat.
- Info keeps its normal navigation. every other item opens only the
  required form or confirmation above the current screen. cancel preserves
  the selected chat and the chat-list position.
- a group has one Rename item. for its owner it edits the shared group
  title; for every other member it edits the local name. the shared title
  is read-only for non-owners in the phone UI.
- use short labels, including Rename. explain the scope inside the form.
- keep all app-owned dialogs centered. preserve owner-transfer,
  pending-action and deletion-confirmation checks.
- do not take the owner's desktop keyboard or focus. verify through test
  harnesses and CLI; install the completed build on the same iPhone bundle
  in place.

## approach and tests

- [x] implement an injected native menu-feedback callback, keeping UIKit on
      the main thread. run its focused callback tests before and after
      implementation.
- [x] retain a held-row color while the menu is visible and clear it on
      dismissal/action. test haptic count and feedback lifetime with real
      touch start/move/end.
- [x] introduce non-exclusive action contexts for existing form components,
      rather than selecting the chat or opening Info to run a form. test
      that context actions target the requested chat without taking another
      view's chat or marking it read.
- [x] route local naming, shared title, invitation and leave through these
      contexts; include the invitation-code result in the context. test
      cancel, confirmation, stale target and pending action behavior.
- [x] show the chat title in the menu; route its single Rename item by
      owner role. show shared titles read-only to non-owners, including an
      admin with edit rights. test legacy local labels for owners.
- [x] run affected app/view/core projection tests, iOS simulator and device
      builds, and proportional Clippy. update README, feature map, iOS
      notes and stage state. report native tactile feel separately from
      callback execution and installation.

## verification

- native callback and action-view tests failed before implementation and
  passed after it.
- GUI library: 365 passed, one ignored. the final focus change passed all
  28 menu model and view tests.
- app and terminal tests: 421 passed. two app worker tests required local
  loopback access outside the sandbox; their repeat passed.
- Clippy passed for app, GUI and terminal targets. the final simulator
  build passed. edited-document links and the diff check passed; rumdl
  reports the same eight pre-existing formatting issues.
- UIKit feedback source passed the iOS 17.0 simulator syntax check.
- review found two context lifecycle defects: the initial snapshot could
  close a new form, and a closed form observer could take input focus. both
  were fixed with regressions; the second review found no further material
  issue.
- the previous full workspace run covers this branch baseline. it was not
  repeated for this task. the native input suite was not repeated because
  this task changes no text adapter. physical tactile feel and Reachability
  still need a live phone check.
- this is iOS work outside release 0.1; release scenarios and their live
  marks stay unchanged. the separate live group-title defect remains open.

the code commit `18f118d` was pushed, built for simulator and physical
phone, signed, installed over the existing app, and launched on 2026-11-28.
codesign verification passed outside the sandbox. physical feel is an owner
check. follow-up reports continue in the
[list swipe and panel plan](2026-11-28-ios-list-swipe-and-panels.md).

## links and references

- [iOS client](../../ios.md)
- [feature map](../../features.md)
- [stage status](../README.md)
