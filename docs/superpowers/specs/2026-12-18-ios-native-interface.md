# native iOS interface over the shared Rust core

## owner decision

on 2026-12-18 the owner chose a fully native iOS interface. remove GPUI
from the iOS client in stages. retain the shared Rust messaging core. UIKit
is the basis already used by the accepted composer, Info, invitation, and
participant screens. keep and adapt those screens rather than replace them
for a second time.

this is an architectural direction and migration design. it does not claim
that the current iOS client is already independent of GPUI. the live header
ellipsis defect is an immediate repair, not proof that every GPUI component
is defective.

the owner reaffirmed this direction after accepting the standard native
header buttons on 2026-12-18. use standard UIKit controls and their normal
press, focus, keyboard, menu, and navigation behavior. avoid recreating
these effects or layering a second custom control over a native one.
existing native screens remain the starting point for each migration.

the owner finds the standard button restoration after menu dismissal a
little too strong. this is a presentation preference to review with native
navigation, not approval to add another custom button animation.

## boundary

Rust owns the session, worker, Tor, protocol, encryption, profile storage,
synchronization, request ownership, and operation validation. UIKit owns
screens, navigation, lists, text input, focus, menus, accessibility, and
presentation state. desktop and terminal clients keep their interfaces.

extract the iOS session adapter from its dependency on GPUI Root and
Window. return bounded immutable presentation snapshots and explicit
operation results. UI actions carry stable source IDs and request tokens;
Rust rechecks current permissions and destinations. a stale screen cannot
retarget an action to another chat. UIKit observes progress asynchronously
and performs no network, database, or cryptographic work.

use one session for the app during the transition. native and remaining
GPUI screens must not open the vault twice, start competing workers, or
implement two independent copies of chat state. the final iOS Rust package
must depend on the shared application/core modules without GPUI.

## stages

1. native Settings and its session boundary. inventory current controls,
   replace the custom panel with native grouped navigation, and preserve
   Tor choices, per-server status, devices, preferences, and existing
   confirmations. background notifications remain opt-in and off by
   default. UI migration does not add backup or change security policy.
2. native chat list and navigation. use native list, search, row actions,
   avatars, and header controls. preserve saved-chat identity, unread
   state, multi-server status, and existing native Info entry points.
3. native chat screen. replace the rendered feed, selection, menus, and
   in-chat search; retain the native composer. preserve message order,
   scroll position, drafts, receipts, deleted-message policy, and correct
   behavior with the keyboard and large text.
4. remaining entry and device-link screens. preserve password and biometric
   policy, code validation, QR display, profile lifecycle, and pending
   operation ownership.
5. remove the iOS GPUI runtime and mobile-backend dependency after every
   entry point has a native replacement. remove transition-only adapters
   and document the final boundary.

## verification and delivery

each stage starts with a bounded implementation plan that names its Rust
module tests and native contract/UI cases. test the real application host
as well as the standalone UIKit fixture: the fixture alone cannot prove hit
testing, routing, or lifecycle integration. exercise both touch and
external keyboard entry, portrait and landscape, large text, and supported
OS versions. report unavailable hardware and OS checks separately.

before delivery, open an existing encrypted test profile in place. verify
outgoing and incoming message bytes, ordinary foreground return, and
connection recovery without a Settings action. test unavailable servers
without hiding access to the other settings. native dialogs cannot block
message processing. no migration may reset the app container, rewrite
history as plaintext, change the wire format for UI needs, or expose
private device/signing data in project files.

accept and deliver stages separately. keep the release scope unchanged.
mark automated and live results only from checks that actually ran.

## links and references

- [current iOS architecture](../../ios.md#native-boundary-and-backend)
- [application architecture](../../architecture.md)
- [chosen migration task](../../backlog.md#native-ui-for-the-ios-client)
- [release checks](../../release.md)
