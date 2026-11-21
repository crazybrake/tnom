# iOS client handover: 2026-11-14

## stop state

the last keyboard findings were recorded without a fix. active builds,
tests, and the disposable test peer were stopped. the installed phone app
and the owner's desktop client were left alone.

## workspace and decisions

- worktree: `/Users/OPERATOR/src/im/gwt/ios-client`.
- branch: `feat/ios-client`, originally based on local master `cb3bde5`.
- `gwt` is the common parent for other worktrees, not one worktree.
- do not edit or reset `/Users/OPERATOR/src/im`. another Claude session is
  developing gateway changes there. do not copy its state blindly.
- the owner selected Rust and GPUI after an input probe. reuse `im-gui` and
  `im-app`; retain phone navigation and native platform boundaries.
- APNs and camera QR entry are deferred. do not add them on resumption
  without renewed scope. manual device-link codes are supported.
- follow AGENTS.md, including English docs, width limits, encrypted
  persistence, proportional checks, and stage commits. use Superpowers.
- user-facing replies start with lowercase `tony` and use Russian «ты».

## commits and uncommitted work

all source work is committed on `feat/ios-client`; the tree was clean at
the end of 2026-11-14. no branch merge or publication occurred. commits:

| commit | area | state |
| --- | --- | --- |
| `4ba3c0c` | link recovery, safe failure reasons | installed, verified |
| `1753634` | Face ID opt-in, unlock model | model tests only |
| `cbfaeec` | `opt-level = 1` for the iOS dev profile | not built |
| `1388a05` | findings and this handover | documents |

earlier stages:

- `3f133a7`: the shared GPUI iOS host.
- `bce428e`: ordered shared-session lock.
- `c02b9d4`: approved iOS design and implementation plan.
- `e9b4cd7`: disposable input probe.
- `cd8322e`: deferred APNs.
- `174ae78`: reserved worktree parent.

committed does not mean verified: the Face ID and stack commits carry the
checks listed in their messages and in the section "verification state".

## state in short

a shallow analysis on 2026-11-14, from this document and the sources:

- works on the physical iPhone: Welcome, unlock, manual device link with
  comparison words, approval on the primary, chats arriving, recovery of a
  failed first link.
- built but not run on the phone: the Face ID opt-in and the optimized dev
  profile against the stack overflow.
- known defects, not fixed: the More participant sheet crash (mitigation
  unproven), the key icon on ordinary text fields, a possible redraw on
  each key press, and the input behavior in the owner question about the
  native kit.
- open decisions: native kit or GPUI; see the owner question below.
- wishes: swipe gestures for back navigation; see the backlog.
- deferred by decision: APNs and camera QR linking.
- unchecked: the full workspace run after these commits, and the
  intermittent `ProfileBusy` failure.

## installed phone state

the app is installed on a physical iPhone. device identifiers and signing
settings stay in local records outside git. the owner signed into Xcode,
enabled Developer Mode, and trusted the developer profile. a free Personal
Team signs it; provisioning lasts seven days.

the owner deleted the app and data once, then requested reinstallation. the
latest installation after that contains failed-link recovery and safe error
messages. the owner confirmed all of these on the physical phone:

1. Welcome opens.
1. unlock of the incomplete profile returns to setup.
1. a repeated link produces comparison words and a primary-side request.
1. approval after comparison results in chats on the iPhone.

do not delete this working linked profile. updates must keep its bundle
identifier and signing team. the latest Face ID checkbox and stack
mitigation are committed but have not been installed or verified on the
phone.

## architecture and important fixes

- `apps/ios/native/main.m`: one UIScene-owned UIWindow embeds the GPUI
  controller. the scene forwards active/background events. ImApp retains
  the runtime, frame demand, pump, privacy cover, and protected-data hook.
- `apps/ios/native/Info.plist`: single-scene declaration. the original iOS
  27 startup crash was missing UIScene adoption; this was fixed and
  verified on the phone. the iOS 26 simulator had not caught it.
- `apps/ios/rust/src/lib.rs`: PhoneRoot hosts shared Root and Bridge,
  updates safe-area/keyboard geometry, and drops visible content on lock.
- `Session::lock`: drafts and last-chat writes precede vault closure; stale
  worker results cannot repopulate a locked screen.
- `apps/ios/native/Platform.m` and `rust/src/platform.rs`: optional
  biometric Keychain and secure native password input. Keychain accounts
  use the stable profile filename, not the replaceable container path.
- profile: app sandbox `Library/Application Support/im/default`. SQLCipher
  remains portable; native complete protection and backup exclusion are
  additional boundaries, not a replacement for encryption.
- `apps/ios/prepare.py`: pinned GPUI Mobile revision
  `7548ebc4b24f00494af9976af8852c7163ded9ce`, aligned with GPUI 0.3.11.
  patches supply renderer config, soft-keyboard hooks, and length-aware
  NSString clipboard creation with the correct void-pointer ABI. changes to
  the ignored backend checkout must be reproducible here.
- phone controls include narrow navigation, safe-area layout, explicit
  Send, Return for a newline, scrolling sheets, and message long press. no
  input logger is enabled. native/GUI memory zeroization is limited.

## shared failed-link defect

`Client::initialize_from_link` saves its connection record before the first
PostJoin. if posting fails, enrollment and own-device state remain absent.
reopening previously treated this record as a configured client and showed
an empty Online screen.

the new `Client::connection` predicate returns None only when enrollment,
own-device state, chats, and outbox are all absent/empty. the worker then
returns NeedsSetup using the existing vault and password. waiting links,
completed links, enrolled profiles, chats, and queued messages retain their
connection. the regression retries the same vault and verifies two devices
after primary confirmation.

`UnlockFailure` now preserves fixed Storage, Connection, Service, and
Device reasons, including the reconnect path. no raw error, password, link
code, token, or endpoint is exposed by these messages.

the original first-post failure on the phone was not captured. the owner
confirmed the same Wi-Fi and allowed local-network access. do not claim
that its precise transport cause was established. recovery and subsequent
linking with chat arrival were confirmed.

## findings and pending changes

### keyboard findings: record only

the owner reported that ordinary text entry always offers "Choose
password..." with a key icon. do not assume the native input's secure state
or autofill classification is correct. no diagnosis or fix was made for
this report.

the owner also reported an apparent redraw or flicker on each software
keyboard keypress. this is a visual observation, not a measured rendering
regression. record the field, keyboard language, and reproduction on
resumption before changing rendering or keyboard handling.

### owner question: native kit

the owner says the experiments show four defects: the interface, a wrong
focus, no cursor movement in the text as in normal fields, and no
autocorrection. the owner asks whether UIKit or SwiftUI over the shared
Rust core would have been better than GPUI. this is an open decision. do
not start a native rewrite and do not drop GPUI before the owner decides.
see the section "iOS keyboard and modal findings" in the backlog.

### More participant sheet crash

reproduction: open a participant profile through More in a chat, then tap
outside the input field. two device reports reproduce the crash. the latest
is `Im-2026-11-14-182228.ips`.

the report shows SIGSEGV in the main-thread stack guard below a 1008 KiB
stack, during `InfoPanel::member_sheet` and nested GPUI layout. there is
one touch dispatch and one draw, not a repeated reentrant draw loop.

the mitigation (commit `cbfaeec`) adds `opt-level = 1` to the standalone
iOS `[profile.dev]`; it keeps `debug = 0`. the optimized build was stopped
while compiling dependencies. this is a hypothesis supported by stack
evidence, not a verified fix. finish the build and repeat this exact
interaction on the phone before claiming resolution.

### Face ID for an existing profile

the first-start biometric offer was skipped after recovery of a profile.
commit `1753634` adds "Enable Face ID / Touch ID" on the phone password
screen when biometrics are disabled. a successful password unlock leads to
the existing explicit consent screen, then Keychain storage and settings.
the next unlock reads the Keychain and invokes native biometrics.

two model tests passed: enrollment after successful password unlock and no
save after a rejected password. native enrollment and repeat Face ID unlock
remain unverified. Keychain save failures currently only produce a fixed
warning; do not infer success solely from the checkbox setting. review
found a minor pending cleanup: after Busy and Retry, unchecking opt-in can
retain the zeroizing pending password until the next open or background.
consider clearing it immediately, with a regression test.

### other known limits

- upstream suggestions may fail to replace a word; compound emoji may
  delete in parts. these came from the input probe.
- full VoiceOver, Chinese/Japanese IME, hardware-keyboard, group, device,
  Face ID, and background/draft UI matrices remain incomplete.
- simulator verified native key entry, unlock, keyboard hide/reopen, and
  Return without send. full recipient/echo and draft UI proof remain
  pending; shared tests cover their underlying data behavior.
- never enable Device Hub Capture Keyboard: it previously stole input from
  other apps. it was turned off. use on-screen keys for UI checks.

## build, install, and diagnostics

the machine has Xcode 27.2, XcodeGen, and Homebrew Rust 1.99.1 with
rust-src, without rustup. scripts use build-std only in that case. ignored
Local.xcconfig stores the current team, bundle ID, and cache. do not commit
local signing settings or replace them with another team.

from the iOS worktree:

```sh
# Reuse the existing compilation cache and limit concurrent compilers.
CARGO_BUILD_JOBS=3 \
CARGO_TARGET_DIR="$PWD/tools/ios-input-spike/target" \
bash apps/ios/build.sh device

# Discover the current physical-device identifier.
xcrun devicectl list devices

# Sign, update the same app, and launch; do not uninstall it.
bash apps/ios/install.sh YOUR-IPHONE-UDID
```

Xcode build uses the UDID. CoreDevice transfer needed its current UUID;
install.sh resolves that identifier from device details. if launch fails,
read the reason: a locked phone needs user unlock; an untrusted profile
needs trust in Settings. do not label either case a runtime crash.

`codesign --verify --deep --strict` needed normal macOS trust services: in
the sandbox it returned CSSMERR_TP_NOT_TRUSTED, then passed outside it.

the default build/run target is an arm64 simulator, Debug, iOS 17 minimum.
Device Hub's available iPhone 17 Pro simulator uses iOS 26.4.1.
`local.im.client` there contains an owner-created profile; preserve it.
`local.im.client.uitest` is the separate disposable imported test profile.
the temporary gui-demo peer has been stopped.

## verification state

- before these follow-ups, all 1120 workspace tests passed for the port.
- link recovery: five focused link checks passed; red evidence showed the
  incomplete profile incorrectly returned Some(connection).
- link changes: im-app suites passed, and 249 GUI library tests passed. the
  real-font test failed in sandbox because macOS pasteboard access was
  unavailable. it is not evidence of a font regression.
- the normal-services workspace rerun passed 147 core unit tests and 17
  contact tests, then failed
  `actual_mls_groups_reload_and_decrypt_after_reopen` with ProfileBusy.
  that same test immediately passed alone. its intermittent cause is
  unproven; do not silently label the whole suite green.
- the serial remaining core integrations were interrupted by the owner's
  stop request. the remaining workspace run had not started.
- two new biometric model tests passed. full GUI checks after that new
  checkbox and all final-source checks are not complete.
- the installed recovery build passed Rust, native build, signing, and
  physical linking. the later optimized build was interrupted.
- reviewer found no important recovery or biometric-flow issue; its small
  retention observation is recorded above. stack mitigation still needs
  runtime evidence.

use targeted checks while resuming. finish the verification of the Face ID
and stack commits before any merge. avoid rerunning already-passed
expensive checks unless source changes or an unresolved failure justify
them.

## evidence and communication

temporary evidence may disappear after cleanup or reboot:

- `/private/tmp/im-link-recovery-red.log`
- `/private/tmp/im-link-recovery-tests.log`
- `/private/tmp/im-link-app-gui-tests.log`
- `/private/tmp/im-link-workspace-tests.log`
- `/private/tmp/im-link-foundation-retry.log`
- `/private/tmp/im-core-integration-checks.log`
- `/private/tmp/im-ios-biometric-tests.log`
- `/private/tmp/im-ios-more-crash.ips`
- `/private/tmp/im-ios-stack-build.log`
- `/private/tmp/im-link-device-install.log`

the owner requested notification of Claude session
`DEVICE-UUID`. it was not delivered directly.
computer-use access to Terminal was denied, and no direct CLI message
command was available. the owner was given the report path
`/private/tmp/im-link-bug-for-claude.md` to pass manually. there is no
acknowledgement from Claude. this handover preserves the substantive report
in the repository; the other session must adapt any shared fix to its newer
multi-gateway state rather than copy it blindly.

## links and references

- [iOS usage and limits](ios.md)
- [findings backlog](backlog.md#ios-keyboard-and-modal-findings)
- [feature map](features.md)
- [storage contract](storage.md)
- [implementation record](superpowers/plans/2026-11-14-ios-client.md)
- [design](superpowers/specs/2026-11-14-ios-client-design.md)
