# iOS client implementation plan

> execution: use superpowers:executing-plans task by task, with a fresh
> whole-branch review after verification.

**goal:** build an iOS GPUI client from the existing macOS interface.

**architecture:** share `im-gui`, `im-app`, and all core code. a small
UIKit host owns iOS lifecycle, secure platform services, and packaging.

**tech stack:** Rust, GPUI 0.3.11, gpui-component 0.9.0, UIKit, SQLCipher.

**spec:** [iOS design](../specs/2026-11-14-ios-client-design.md).

## global constraints

- work in `gwt/ios-client` on `feat/ios-client`, based on master.
- minimum iOS 17; default build is arm64 Simulator Debug.
- no APNs, background delivery, protocol change, or plaintext profile.
- reuse the shared views and permissions; preserve macOS behavior.
- use 75-column English source and docs; update the feature map.

## review focus

- late worker events must not reopen a backgrounded session.
- pending drafts must precede vault closure and survive re-unlock.
- Return must not send a mobile message accidentally.
- keyboard and safe areas must not cover essential controls.
- biometric failure must allow password unlock without exposing it.

## task 1: ordered session lock

files: `im-app/src/{session,state,worker}.rs`, `docs/storage.md`.

- [x] add failing tests for lock clearing state, ignoring late events,
  ordered drafts before lock, and reopening the same encrypted profile.
- [x] add `Session::lock(&mut self)` and `Session::is_locking(&self)`. add
      worker `Command::Lock` and `Event::Locked`; drop the client and
      pending vault before acknowledgement. clear UI state immediately.
- [x] run `cargo test -q -p im-app`; preserve existing tests.
- [x] document lifecycle semantics and commit the stage.

## task 2: shared phone interface

files: `im-gui/Cargo.toml`, `im-gui/src/{lib,platform,mobile}.rs`,
`im-gui/src/views/`, `im-gui/src/model/`.

- [x] test phone layout/composer policy before implementation.
- [x] enable shared code on iOS with platform-specific dependencies.
- [x] expose `mobile::is_phone(&App)` and viewport/activity globals for the
      host. adapt root reset on lock, sheets, composer, menus, and touch
      controls. keep desktop tests on the desktop policy by default.
- [x] keep platform services behind the existing `Platform` trait.
- [x] run `cargo test -q -p im-gui`, update docs, and commit.

## task 3: packaged iOS host

files: `apps/ios/`, `docs/ios.md`, README, feature map, threat model.

- [x] add a standalone Rust library using `im-gui` and the pinned mobile
  backend. add preparation, simulator/device build and run scripts.
- [x] implement native profile protection, biometric service, privacy
  cover, lifecycle calls, and safe-area/keyboard metrics. do not enable
  input logging. handle startup errors with a visible error screen.
- [x] wire lock on background and shared bridge pumping; replace the root
      after lock so old fields and message views are discarded.
- [x] build Rust and Xcode targets; run the simulator and check the actual
      UI. check device compilation if the environment permits it.
- [x] document defaults, examples, known limitations, and commit.

## task 4: integration and review

- [ ] use a disposable server/profile to check onboarding, a message
  exchange, background lock and encrypted draft recovery.
- [x] run workspace tests and markdown/source checks before the final code
      commit. report any environment failures distinctly.
- [x] get a fresh whole-branch review; fix material findings and verify.
- [x] record evidence and remaining device/IME/toolkit limits. leave the
  worktree and branch available for the owner; do not merge or publish.

## execution record

the owner explicitly requested development after selecting GPUI. proceed
without another approval round. keep this record here because project rules
prohibit reading generated `.superpowers/` files.

- builder check: no important unanswered questions.
- task 1: session lock tests passed (152 im-app checks). the first red run
  found the missing lock API; the ordering check also includes the existing
  last-chat write.
- task 2: phone Return test failed on accidental send, then passed with a
  newline and explicit Send; all 250 GUI checks passed.
- task 3: arm64 simulator and unsigned physical-device builds passed. UIKit
  keyboard hooks were missing in the pinned backend; the adapter now
  implements them. removed polling-based keyboard control.
- simulator: native screen-key entry unlocked a disposable paired profile.
  tapping a message dismissed the keyboard, and tapping the composer
  reopened it. Return inserted a newline without sending. the full
  recipient/echo and draft recovery UI checks are still pending.
- review: fixed length-aware clipboard string conversion, including the
  Objective-C void-pointer ABI, and a stable per-profile Keychain account.
- verification: all 1120 workspace tests passed; formatting, markdown,
  shell syntax, and whitespace checks passed.
- installation: Personal Team signing and installation on a physical iPhone
  passed. CoreDevice required its current transport UUID, not the UDID;
  install.sh now resolves it. local signing settings stay in ignored
  Local.xcconfig.
- physical launch: the iOS 27.2 crash report identified missing UIScene
  lifecycle adoption. the native host now embeds GPUI in a scene-owned
  window and forwards scene lifecycle events. the signed update remained
  running, and the owner confirmed Welcome on the iPhone. a separate review
  found no important issue in the scene migration. the simulator host also
  rebuilt successfully after this change.

- link recovery: reproduced a failed first PostJoin followed by an empty
  Online client after reopen. connection discovery now returns to setup
  only for the incomplete state with no enrollment, own-device state,
  chats, or outbox. five targeted link tests passed, including retry with
  the same vault and preservation of a waiting link. startup failures keep
  fixed storage, connection, service, and device reasons.
- review found no data-loss or retry-lifecycle issue. both initial and
  reconnect failures now pass through the same error classifier.
- the updated phone build and signed installation passed. automatic launch
  was blocked while the phone was locked. after unlocking, the owner
  confirmed the comparison code/request on the other device, then confirmed
  that chats appeared on the iPhone after approval.

- session stopped at the owner's request. new keyboard findings were
  recorded without changes. Face ID opt-in is tested at model level; the
  optimized build for a confirmed stack-overflow crash was stopped.
  verification is incomplete and the follow-up code is uncommitted. see the
  [handover](../../ios-handoff-2026-11-14.md) before resuming.

## links and references

- [design](../specs/2026-11-14-ios-client-design.md)
- [feature map](../../features.md)
