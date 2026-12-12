# iOS client design

## decision and scope

the owner selected GPUI after the input probe and authorized development on
2026-11-14. use Rust and reuse the macOS client. work stays on
`feat/ios-client`, based on master, in `gwt/ios-client`.

the first client covers the macOS client's application functions: profile
creation and unlock, server and device-link onboarding, direct chats,
groups, invitations, verification, search, names, roles, admission,
deletion, receipts, drafts, history, and device linking. desktop window
management becomes navigation within one phone window. APNs is deferred.

## approaches

- shared GPUI views: reuse `im-gui` and its `im-app` session. adapt the
  existing narrow layout and platform boundary. the owner selected GPUI to
  make progress despite known toolkit limitations.
- a native UIKit interface with Rust logic would need a second view
  implementation. it remains possible later and is not this change.

## structure

enable the `im-gui` library on iOS. keep macOS menus, window management,
and platform dependencies gated. reuse views and pure models directly; do
not duplicate protocol, cryptography, permissions, or persistence.

`apps/ios` contains an Objective-C UIKit host, an XcodeGen specification,
build scripts, and a standalone Rust static-library package. isolation
keeps the mobile backend's preparation out of desktop workspace builds. pin
the mobile backend to the probe revision and record every patch. use GPUI
0.3.11 and gpui-component 0.9.0 on both Apple platforms.

the native host supplies the sandbox profile path, safe area and keyboard
geometry, application activity, snapshot privacy cover, and biometric
Keychain operations. application behavior remains Rust code.

## phone behavior

- the chat list opens a chat with a back button; Info replaces the feed on
  narrow screens. do not offer a second chat window on iOS.
- safe areas protect controls from the notch and home indicator. the
  keyboard reduces available content height; sheets can scroll.
- Return inserts a line in the mobile composer. a visible Send button
  sends; disabled/read-only state uses the shared permission model.
- visible controls expose message actions, devices, and app information
  without a keyboard, hover, right click, or a macOS menu bar.
- use touch-sized controls and preserve scroll, drafts, and unread state.
- retain current GPUI text behavior. record the probe's suggestion and
  grapheme deletion issues; do not silently claim native editing parity.

## profile and lifecycle

use one profile in Application Support, with the existing encrypted
SQLCipher vault and profile lock. use iOS complete file protection and
exclude the profile from automatic backup. no clipboard auto-read,
plaintext content logs, network permission bypass, or plaintext exports.

optional Face ID or Touch ID stores the password in a device-only Keychain
entry protected by the current biometric set. cancellation or failure falls
back to the password. password unlock always remains.

on loss of activity, immediately cover the native window before the OS
takes a snapshot. on entry to background, flush pending drafts in command
order, close the worker's vault and network client, discard visible session
content, and require unlock on return. an in-flight operation may finish
before the ordered lock; the UI remains covered. do not claim that toolkit
text allocations or process memory are all zeroized.

no background modes or push entitlements. foreground synchronization
resumes after unlock. no promise of notifications while suspended or
terminated. interrupted writes rely on the existing transactional vault.

## build and verification

default build: arm64 iOS Simulator, Debug, minimum iOS 17. physical-device
build uses arm64 iOS; signing needs the developer's Apple team and
provisioning. do not create an account, publish, or change team settings.

test ordered lock, draft persistence, stale events, and re-unlock in
`im-app`. preserve the macOS GUI suite. test mobile layout and composer
behavior with GPUI's existing test support where possible. build and run
the simulator app, then exercise onboarding and a real server exchange.
record exact checks and untested device/IME/accessibility behavior.

## builder choices

the implementer chooses file splits, FFI representation, packaging details,
and control arrangement within these requirements. use existing project
names and formats. do not add gateway features from another branch or
redesign the protocol while porting the client.

## links and references

- [feature map](../../features.md)
- [input probe](../../../tools/ios-input-spike/README.md)
- [APNs follow-up](../../backlog.md#ios-push-notifications)
