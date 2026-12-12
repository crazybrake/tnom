# iOS password input transition plan

> execute inline with superpowers:executing-plans. use the existing iOS
> design and keep the working GPUI client.

## scope and evidence

ordinary text must not inherit the password suggestion from profile unlock.
the UIKit reproducer has no profile or network. a new ordinary field
passes; reusing a password field fails even with secure entry off. changing
content type or resigning before changing traits still fails. a fresh input
object at the mode transition passes.

this is evidence for the password suggestion. keyboard flicker is still an
owner observation and needs a separate live result. release 0.1 excludes
iOS; its scope and scenario marks do not change.

## approach

keep GPUI's text-input subclass and event forwarding. replace its hidden
UIKit object only when switching between secure and ordinary input. the
native adapter performs UIKit work after the current GPUI callback, clears
composition, cancels pending focus requests, and removes the old object.
the backend swaps its retained pointer and moves the window backpointer.
repeated requests in the same mode do not replace the input. no input text
is logged or stored by this change.

## task

files: [native adapter](../../../apps/ios/native/Platform.m),
[FFI declarations](../../../apps/ios/native/Bridge.h),
[backend preparation](../../../apps/ios/prepare.py),
[native input tests](../../../apps/ios/tests/).

- [x] reproduce the extra Passwords button with actual UIKit UI tests.
- [x] compare ordinary input with and without a preceding password field.
- [x] prove that a fresh native input removes the extra suggestion.
- [x] retain the regression in a small simulator test host that compiles
  the production adapter and has no profile or network.
- [x] add deferred replacement and the backend pointer handoff.
- [x] test ordinary input, password-to-text transitions, and return to
  password entry. confirm repeated typing keeps the same native object.
- [x] build the device client and install an update preserving its data.
- [x] update README, the feature map, the iOS document, and the code map.
- [x] obtain the owner's password suggestion and flicker checks.

## result

the first two UIKit tests and the device build passed, but the owner found
a crash when cancelling biometrics before entering a password. the device
report points to the Rust input handoff; its `retain` call used the wrong
return type. the UIKit host substituted this handoff and missed the crash.
the initial code review also missed it.

the backend now uses the same ownership helper as a small macOS runtime
test. that test reproduced the ABI panic, then passed with the corrected
return type. it checks backpointers, lifetimes, and same/null requests. all
three UIKit checks pass, including a password screen with no typing.
renewed review found no remaining actionable issue. the corrected device
build passed and its update is installed. automatic launch was refused
because the phone was locked. the owner then confirmed on 2026-11-21 that
cancellation no longer crashes and password entry works. after password
unlock, the owner typed in the group composer and the new-group form.
neither showed a password key icon or keyboard flicker.

## validation limits

the small UIKit host tests the production native adapter. its window
pointer adapter substitutes for GPUI ownership. the separate runtime test
covers the shared ownership helper. the live check covers the two reported
input paths. no workspace-wide run was made for these native changes; the
iOS stage remains in progress.

## links and references

- [iOS design](../specs/2026-11-14-ios-client-design.md)
- [iOS client](../../ios.md)
- [defects](../../../BUGS.md)
