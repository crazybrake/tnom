# Android client discussion

## status

this document records the discussion of 2026-11-28. it is a feasibility
note, not an approved implementation plan. no Android client has been built
or tested for this note. no implementation stage starts with this document,
and it does not change the [release scope](release.md).

this branch starts from local master at `520e925`. at that revision, the
[GUI library](../crates/im-gui/src/lib.rs) is macOS-only. the iOS
observations below come from the separate `feat/ios-client` branch, whose
committed HEAD at the discussion was `2cd3361`; its working tree also had
local edits. they do not describe code already present in master.

## reusable parts

the proposed client keeps the shared Rust implementation:

- [im-core](../crates/im-core/src/lib.rs): profiles, encrypted storage,
  cryptography, chats, groups, and device operations.
- [im-net](../crates/im-net/src/lib.rs): network transport and pinned TLS.
- [im-wire](../crates/im-wire/src/lib.rs): protocol types.
- [im-token](../crates/im-token/src/lib.rs): access tokens.
- [im-app](../crates/im-app/src/lib.rs): application state, sessions, and
  worker operations.

the existing server is the starting point for foreground chat. an Android
client alone does not call for a new messaging protocol. Android
compilation and runtime behavior of the dependencies still need proof,
especially SQLCipher, vendored OpenSSL, and native cryptographic
dependencies.

## interface options

### shared GPUI interface

the first option to evaluate is the shared Rust GPUI interface used by the
iOS work branch. that branch runs the shared views inside a small native
host; the host supplies platform behavior rather than messaging or storage.

[GPUI Mobile][gpui] advertises both iOS and Android backends. its Android
renderer uses wgpu with Vulkan/GL. the published package calls the platform
experimental and notes incomplete mobile text composition, accessibility,
and lifecycle integration. support upstream is not proof that the tnom
interface works on an Android phone.

the iOS branch pins GPUI Mobile revision
`7548ebc4b24f00494af9976af8852c7163ded9ce` and adapts it to GPUI 0.3.11. an
Android prototype must check this combination rather than assume that the
published package can replace it unchanged.

this route could retain shared screens and behavior. it still needs
Android-specific input, navigation, lifecycle, and platform adapters.

### native Android interface

an alternative is Kotlin with Jetpack Compose over the same Rust libraries
through a defined native bridge, such as JNI. this would require a separate
screen implementation and a clear API for commands, snapshots, events, and
errors.

this is an option if the GPUI prototype exposes unacceptable limitations.
the discussion did not select a final interface architecture.

## required platform work

- build: install Android SDK, NDK, JDK, and the Rust Android target;
  produce an ARM64 native library and a signed APK through an Android build
  project. verify dependency compatibility before selecting minimum Android
  and SDK versions.
- host: supply the application entry point, protected profile directory,
  lifecycle events, and a bridge to the shared application session.
- input and navigation: verify the software keyboard, composed text, emoji,
  selection, clipboard, scrolling, screen insets, rotation, and the Android
  Back action. also check an external keyboard.
- profile protection: retain encrypted persistence and password unlock.
  optional biometric unlock needs an Android Keystore and BiometricPrompt
  adapter; do not store an unprotected profile password. define lock
  behavior, key invalidation, backup rules, and recovery before enabling
  it.
- system actions: define handling of invitation links and codes,
  permissions, and optional camera QR scanning. camera access is not
  required for a first text-chat prototype.
- process recovery: handle suspension, process termination, network
  changes, and restart without losing stored messages or exposing profile
  data.
- distribution: keep the package identity and signing key stable so later
  APKs update the installed app and retain its profile. a local signed APK
  can precede store publication.

## foreground sync and notifications

these are separate scopes. a proposed first prototype syncs while open and
unlocked, then resumes when opened again. the iOS branch currently
documents the same limit and has no APNs integration. this is a proposal
for Android, not an approved product decision.

Android [Doze and App Standby][doze] restrict background network access. a
foreground connection does not establish timely delivery when the screen is
off or the process has stopped.

notifications need a separate design. FCM is one option on phones with
Google services; operation without Google services needs its own delivery
strategy and explicit latency and battery tradeoffs. a push design would
also need server integration, token registration, permission handling, and
a review of metadata exposure.

a push should be a wake-up hint, with no message text, sender name, or chat
name. normal encrypted sync remains the source of messages. the design must
explain what can run while the profile is locked and must not promise
guaranteed background delivery.

## proposed feasibility prototype

before committing to a full client, a small prototype should establish:

1. the selected GPUI backend and shared Rust dependencies build for Android
   ARM64.
2. a signed APK installs and launches on a real phone.
3. a test profile can be created or opened in protected application
   storage.
4. a direct chat exchanges text with an existing tnom client through the
   existing server; receipt is checked on the other client, not only in the
   local UI.
5. closing and reopening the app preserves the encrypted profile and stored
   messages.
6. a network interruption and return allow sync to resume.
7. an APK update preserves the profile.

use a disposable profile for this work. record emulator checks and
physical-phone checks separately. inspect text entry and process recovery
early, because they can determine whether the shared interface is
practical.

these are proposed acceptance checks, not test results. no Android build,
emulator check, phone check, or code test ran for this document. its checks
cover Markdown, line lengths, local links, and the diff only.

## open decisions

- target phone, Android version, and whether Google services are available.
- shared GPUI interface or a native interface after the feasibility check.
- whether the first usable version may sync only while open.
- biometric unlock and lock behavior in the first version.
- distribution by APK or a store, and responsibility for the signing key.
- relationship to the existing iOS work and the release roadmap.

reliable effort estimates depend on the native dependency build and the
GPUI phone check. no delivery date was agreed in the discussion.

## links and references

- [feature map](features.md)
- [code map](code-map.md)
- [release scope](release.md)
- [plans and designs](superpowers/README.md)
- [storage](storage.md)
- [threat model](threat-model.md)
- [GPUI Mobile][gpui]
- [Android background restrictions][doze]
- [Android biometric authentication][biometric]
- [Android Keystore][keystore]

[gpui]: https://docs.rs/crate/gpui-pre-mobile/0.1.0
[doze]: https://developer.android.com/training/monitoring-device-state/doze-standby
[biometric]: https://developer.android.com/identity/sign-in/biometric-auth
[keystore]: https://developer.android.com/privacy-and-security/keystore
