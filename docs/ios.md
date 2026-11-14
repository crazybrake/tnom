# iOS client

## status

the iOS client uses the shared `im-gui` views and `im-app` session through
GPUI Mobile. the owner selected this approach after the input probe.
this is development software; it is not an App Store release.

## shared functions and phone controls

the shared views cover profile/server onboarding, device linking, chats,
groups, invitations, verification, search, names, admission, roles,
deletion, history, drafts, and receipts. permission checks and encrypted
storage are the same Rust code used on macOS.

the phone uses one window. tap a chat to open it and use the back button
to return to the list. tap the chat title for Info or the ellipsis for
chat actions. hold a message for its copy/delete menu. Devices and About
are at the bottom of the list. Return inserts a line; the adjacent Send
button submits the message. tap a message or go back to dismiss the
keyboard. sheets scroll in the usable area.
safe-area and keyboard bounds reduce the area available to the views.

desktop-only window controls and Open in New Window are not offered on
iOS. the desktop client retains its existing Enter-to-send behavior.

## build and run

requires macOS, Xcode with an iOS runtime, XcodeGen, Python 3, and Rust.
Homebrew Rust needs rust-src; rustup installs the selected target.
the first build fetches the pinned backend and Cargo dependencies.

from this worktree's root:

```sh
# Build an unsigned arm64 simulator app.
bash apps/ios/build.sh
# Install and launch in the already booted simulator.
bash apps/ios/run.sh
```

`build.sh` accepts `simulator` (default) or `device`. both use Debug and
iOS 17.0 minimum. the device target is `aarch64-apple-ios`; the simulator
target is `aarch64-apple-ios-sim`. the default Cargo output directory is
`apps/ios/rust/target`; `CARGO_TARGET_DIR` can select an absolute shared
cache. the script uses a command-local `RUSTC_BOOTSTRAP=1` only when it
must build the standard library with Homebrew Rust.

```sh
# Compile for a physical iPhone without installing or signing it.
bash apps/ios/build.sh device
# Select a specific existing simulator, instead of the default booted.
bash apps/ios/run.sh SIMULATOR-UUID
```

Xcode output is in `apps/ios/build/simulator` or `apps/ios/build/device`.
`run.sh` accepts one optional simulator ID, default `booted`, and launches
bundle `local.im.client`. it does not install on a physical device.

for a physical phone:

1. build with `bash apps/ios/build.sh device`. the script records its
   Rust cache path in ignored `apps/ios/Local.xcconfig`.
1. open `apps/ios/Im.xcodeproj` in Xcode. add your Apple Account in
   Xcode Settings > Accounts, then select your Personal Team in the
   Im target's Signing & Capabilities tab. automatic signing is enabled.
1. choose a unique bundle identifier, for example `net.example.imtest`.
   keep it unchanged for later updates to preserve the app container.
1. connect and unlock the iPhone, trust the Mac if prompted, and enable
   Settings > Privacy & Security > Developer Mode on the phone. follow
   Apple's restart and confirmation prompts.
1. select the physical phone as the run destination and press Run.
   Xcode creates a development certificate and installs the app.
1. if iOS refuses the first launch, open Settings > General > VPN &
   Device Management, select your developer account, and trust it.
   launch im again.

an Apple Developer Program subscription is not required for Personal
Team installation. the provisioning profile expires after seven days;
rebuild and reinstall with the same team and bundle ID. do not delete
an existing app to renew its signature. see [Apple account help][team].

`build.sh` validates unsigned builds with `CODE_SIGNING_ALLOWED=NO` on
the command line. the generated IDE project uses automatic signing.
it chooses the correct Rust library for the selected SDK from
`Local.xcconfig`; do not use a simulator library for a physical phone.
regenerating the project resets signing selections made in the IDE;
put your `DEVELOPMENT_TEAM` and `PRODUCT_BUNDLE_IDENTIFIER` in the ignored
`Local.xcconfig` to keep them local across regeneration.
after this setup, `install.sh DEVICE-ID` signs, installs, and launches
an already compiled device build. the device argument is required;
there is no default device. it uses Debug and writes to `build/signed`.
example:

```sh
# Build the Rust device library, then renew the local installation.
bash apps/ios/build.sh device
bash apps/ios/install.sh YOUR-IPHONE-UDID
```

account enrollment, distribution, and App Store submission are separate.

## native boundary and backend

`apps/ios/rust` is a standalone Cargo package that depends on the shared
workspace crates. desktop builds do not prepare or compile this package.
the UIKit host provides app lifecycle, geometry, the protected sandbox
path, and optional biometric Keychain access. it contains no messaging
or cryptography implementation.

`prepare.py` pins GPUI Mobile revision
`7548ebc4b24f00494af9976af8852c7163ded9ce`. it aligns GPUI with 0.3.11,
removes the unused vendor-only offscreen feature forwarding, and supplies
the renderer constructor's configuration argument. it connects GPUI's
virtual keyboard hooks to UIKit and uses length-aware NSString creation
for clipboard writes. camera/video modules
are enabled to satisfy backend references, but the app does not use them
or request camera/microphone permissions. text editing stays upstream.

the backend checkout, Cargo outputs, generated Xcode project, and app
bundles are ignored by git. no upstream input logger is installed.

## profile, biometrics, and lifecycle

the single profile is `Library/Application Support/im/default` inside the
app's sandbox. the parent directory has complete file protection and is
excluded from automatic backup. the app entitlement requests complete
protection for new files. SQLCipher and the portable password wrapper
remain the storage format; `gui.json` contains only presentation settings.

Face ID or Touch ID is optional. the Keychain account uses the stable
profile name, so an app container move does not change it. the entry is
device-only,
requires a device passcode, and is bound to the current biometric set.
cancelled or unavailable biometrics lead to password entry. no Apple
push credentials are needed for local builds or password unlock.

the native host creates one UIWindow from a UIWindowScene and embeds the
GPUI view controller. the scene delegate forwards active and background
events; the app delegate retains protected-data handling. this adopts
the [scene lifecycle required by iOS 27][scene]. reconnecting the scene
reuses the same GPUI session.

the app covers its window immediately when it becomes inactive. entering
background clears the visible session, queues draft writes before the
vault close, and requires unlock on return. a finite UIKit background
task lets closure finish; the OS may suspend it before acknowledgement.
in that case the UI stays empty until closure completes on resume.
the cover is not a guarantee against screenshots taken while active,
third-party keyboards, debugging, or residual toolkit allocations.

there are no background delivery modes or APNs entitlements. sync works
while open and resumes after unlock. suspended or terminated apps do not
give timely new-message notifications; APNs remains a later integration.

## checks and known limits

if a first link fails and the app is reopened, unlock resumes setup
instead of showing an empty Online client. select Link to my other
device to retry with a valid code; keep the existing profile password.
setup errors now distinguish protected-storage failures, secure-server
connection failures, server refusals, and known link-code problems.
raw errors, endpoints, and credentials are not shown in these messages.

the shared session suite covers stale events, ordered lock, vault lock
release, and encrypted draft recovery. GPUI tests exercise mobile Return
and Send behavior in addition to the existing macOS suite. geometry
tests cover keyboard/safe-area overlap and landscape bounds.

if Device Hub hides the keyboard, use Device > Keyboard > Toggle Software
Keyboard. a hardware-keyboard simulation can suppress UIKit display even
when the app has correctly requested it.

simulator build and end-to-end evidence are recorded after execution in
the implementation record. Personal Team signing and startup on an
iPhone 13 with iOS 27.2 passed; the owner confirmed Welcome, device-link
code comparison, approval on the primary, and chats on the phone.
Face ID still needs a device check. VoiceOver, Chinese/Japanese IME,
hardware keyboards, and the complete group/device workflow matrix remain
manual checks.

the input probe found suggestion replacement and grapheme deletion
problems. this port retains that backend behavior: compound emoji may
delete in parts, and a selected suggestion may not replace the word.
these are known toolkit issues, not guarantees of native iOS editing.

## links and references

- [2026-11-14 handover](ios-handoff-2026-11-14.md)
- [keyboard and modal findings](backlog.md#ios-keyboard-and-modal-findings)

- [feature map](features.md)
- [storage contract](storage.md)
- [threat model](threat-model.md)
- [input probe](../tools/ios-input-spike/README.md)
- [implementation record](superpowers/plans/2026-11-14-ios-client.md)
- [APNs follow-up](backlog.md#ios-push-notifications)
- [GPUI Mobile](https://github.com/longbridge/gpui-mobile)
- [Apple background tasks][bg]
- [Apple device-only Keychain protection][kc]

[bg]: https://developer.apple.com/documentation/uikit/uiapplication
[kc]: https://developer.apple.com/documentation/security/keychain-services

[team]: https://developer.apple.com/support/compare-memberships/

[scene]: https://developer.apple.com/documentation/uikit/transitioning-to-the-uikit-scene-based-life-cycle
