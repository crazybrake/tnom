# native iOS participant screen implementation plan

> execution: apply `superpowers:executing-plans` in this session.

**Goal:** replace iOS participant dialogs with a native navigation flow.
**Architecture:** Rust owns a token-bound participant session and commands;
UIKit presents a grouped profile and native child pages on a navigation
stack. existing GPUI screens remain the source under that stack.
**Tech stack:** Rust GPUI bridge, Objective-C UIKit, iOS 17.0 minimum.
**Spec:** [approved design](../specs/2026-12-10-ios-participant-design.md).

## constraints and review focus

- preserve the profile, source screen, draft, and prior keyboard state.
- no messaging/storage logic in UIKit; no worker waits on the main thread.
- reject stale identity, chat, permissions, and verification targets.
- native controls support Dynamic Type, Return, Esc, and swipe-back.
- no new dependencies, protocol changes, or plaintext files.

## task 1: bound participant session and bridge

files: `views/root/participant.rs`, Root, feed, Info member targets, and
`apps/ios/rust/src/lib.rs`. expose open, snapshot, action, close functions.

- [x] add a failing named Rust target/permission/alias regression.
- [x] implement bound sessions and current-state JSON snapshots.
- [x] route actions to existing session commands; keep verification bound.
- [x] check lock/chat switch invalidation and draft/keyboard return.
- [x] run named tests and the affected GUI suite; integrate the bridge and
  its host in one feature commit, as recorded in the execution ledger.

## task 2: UIKit participant navigation

files: new `apps/ios/native/Participant.h` and `.m`, host `main.m`, and
native simulator fixture/tests. snapshots provide display data and action
availability; native callbacks send actions through the session token.

- [x] add failing native tests for profile and alias navigation.
- [x] implement profile, alias, verify, role pages and confirmations.
- [x] wire direct sender taps and Info actions to the native stack.
- [x] refresh live snapshots; close and clear on invalidation/lock.
- [x] test Return, swipe, text size, portrait, and landscape. hardware Esc
      is pending a physical-keyboard check; the test skips
      software-keyboard sessions after tracing showed no hardware dispatch
      to the field.
- [x] update README, feature map, architecture, iOS docs, and code map.
- [x] remove the replaced defect; run focused checks and one branch-wide
  verification before independent review. fix material findings.
- [x] build, sign, and install in place on iPhone without launch; commit.

## verification results

- nine named Rust participant regressions passed; final GUI suite: 455
  passed, one ignored. the incoming-read regression failed before its fix
  in an active window and passed after the transient Feed coverage gate.
- eight native UI scenarios passed, including alias Return, verification,
  confirmations, swipe, Dynamic Type, and actual landscape through a scene
  geometry request. the final full native run had eight passes and one
  explicit hardware-Escape skip. that live keyboard check remains pending.
- one full workspace run stopped in
  `a_note_too_large_for_a_record_is_refused` at `saved.rs:201`. the
  isolated named rerun passed. the instability is in the backlog; later
  workspace test binaries did not run after that failure. no full rerun.
- independent review found a hidden-feed read-receipt defect. the transient
  Feed flag and return/read regression fix it without changing LastChat or
  session persistence. the reviewer accepted the fix and found no further
  material issue in the final native keyboard and cell-action changes.
- the final alias UI regression also preserves the original participant
  name after setting an alias; it failed before the header correction and
  passed after it.
- device build, signing, and strict signature verification passed. the
  first install attempt failed with CoreDevice 4016. after the owner
  unlocked the phone, the retry installed source `70acf8c` in place. the
  installer did not launch the app. the owner later accepted the
  participant screen on iPhone. physical-keyboard Escape remains pending.
  no merge, push, or release-scenario mark change.

## integration into master

the owner approved the local merge after accepting the iPhone screen. the
feature tip `4c116f7` was combined with master `7563dd8` without conflicts.
one full run on that merged tree passed: 2134 passed, 14 ignored, none
failed. formatting, local links, and the merged diff were checked.

master already contains `277b727`, which fits the saved-note test to the
larger record and frame limits. the updated test passed in the merged
workspace run, so the obsolete saved-note finding was removed from the
backlog. hardware Escape remains a separate live check. native UI tests and
the iPhone installation were not repeated for this merge. release scope and
scenario marks remain unchanged. no push.
