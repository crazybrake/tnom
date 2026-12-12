# iOS keyboard dismissal implementation plan

> execute inline with superpowers:executing-plans. keep all other input
> findings open until their own tests and live checks pass.

## scope

make a tap in the chat feed dismiss the software keyboard on iOS, including
an empty feed and the space around messages. preserve the draft, message
actions, scrolling, and desktop focus behavior. this implements the owner
report in [defects](../../../BUGS.md) and retains the existing
[iOS architecture](../specs/2026-11-14-ios-client-design.md).

release 0.1 excludes iOS. this task changes no release scope or live mark.

## approach

keep GPUI. add the phone dismissal at the feed container, where taps in
empty space arrive. GPUI already removes composer focus on the checked tap;
the missing step is the request to hide the native keyboard. retain
descendant controls that consume their tap. use the existing
virtual-keyboard dismissal API; do not touch storage, network behavior, or
the profile lifecycle.

## task 1: dismiss from the feed

files: [feed](../../../crates/im-gui/src/views/feed.rs),
[shell tests](../../../crates/im-gui/src/views/shell.rs).

- [x] add a regression test `phone_feed_tap_leaves_input_and_keeps_draft`.
  type a draft, tap the empty feed, assert one dismissal event, lost
  composer focus, and an unchanged draft; resume editing afterward.
- [x] run only that test and observe the failure before the fix.
- [x] add phone-only keyboard dismissal on feed taps.
- [x] run the new test and the feed and shell module tests. retain the
  existing phone Return/Send and member-menu checks.
- [x] update README, the feature map, and the iOS document. record the
  limits: the native keyboard animation needs an owner check.
- [x] build the device app and install an update without removing its data.
- [x] obtain the owner's live result before claiming the symptom is fixed.

## result

the regression failed with no dismissal request before the fix, then
passed. the shell module passed 51 tests; the feed module passed 10. the
device build and update succeeded. the owner confirmed on 2026-11-21 that
the keyboard hides. draft preservation and continued editing have automated
coverage only. the full workspace and stage-final review remain for the iOS
branch boundary, not each input fix.

## subsequent input work

password suggestions and keyboard flicker need a separate reproduction of
the password-to-message transition. autocorrection needs a native document
context; the pinned backend both disables correction and clears its text
buffer after committed input. neither issue is closed by this task.

## links and references

- [feature map](../../features.md)
- [iOS client](../../ios.md)
- [defects](../../../BUGS.md)
