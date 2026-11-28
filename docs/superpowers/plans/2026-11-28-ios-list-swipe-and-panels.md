# iOS list swipe and panel follow-ups

## requirements

- show held-row feedback before opening its menu, with a short visible lead
  after recognition. preserve one haptic pulse and drag cancellation.
- swipe a chat left to reveal a red trash button while the row moves.
  pressing trash asks for deletion or group leave, without navigating. keep
  owner-transfer and pending-action guards. cancel keeps selection.
- do not toast a successful code-warning switch change in the GUI; its
  checked state is sufficient. keep terminal confirmation and real errors.
- show only the member count in the phone group header. own group names
  remain in Info; connection and verification warnings keep priority.
- remove the phone member-card X. outside tap and Esc dismiss the card,
  with child confirmations preserved.
- refresh the About build ID after a linked-worktree commit. the owner's
  screenshot exposed a stale version label after an updated installation.

## tasks and checks

- [x] reproduce the success-toast and simultaneous-menu defects with named
  GUI tests, then fix them.
- [x] add real-touch swipe coverage before implementation; reuse the
      existing target-bound leave confirmation and add owner/member
      coverage.
- [x] cover compact header text and member-card outside/Esc dismissal;
  preserve a pending child removal dialog.
- [x] resolve actual git metadata paths in the GUI build script; verify its
  emitted ID and watched paths in this linked worktree.
- [x] run GUI library tests, GUI Clippy, simulator/device builds, review,
  and documentation checks. update the same phone bundle in place.
- [x] record installed source and push the completed stage.

## verification

- GUI library: 376 passed, one ignored; GUI Clippy passed.
- simulator and device builds passed. code commit `fba7dc0` was pushed,
  signed, installed over the existing iPhone app, and launched. signature
  verification passed. the installed package contains the clean current
  build ID. the app profile was preserved.
- named RED tests reproduced simultaneous feedback/menu, the redundant
  success toast, missing swipe actions, the member-card X and failed Esc.
- real-touch and direct-event regressions cover progressive reveal,
  confirmation, owner blocking, Esc, outside release and stale capture.
- review requested robust gesture-owner capture after Started. it was added
  with regressions and confirmed in a second review.
- local documentation links and the diff were checked. formatting reports
  retain only the eight existing warnings.

## verification limits

this stage changes only the shared GUI and its build metadata. it needs no
core or app tests repeated; the prior app/terminal run passed 421 tests.
the full workspace and native input suite are not repeated. native haptics,
lowered-screen Reachability, and visual comfort remain physical owner
checks. iOS remains outside release 0.1.

## links and references

- [previous action-context stage](2026-11-28-ios-context-menu-feedback.md)
- [iOS notes](../../ios.md)
- [feature map](../../features.md)
