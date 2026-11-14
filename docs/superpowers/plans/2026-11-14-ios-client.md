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

- [ ] add failing tests for lock clearing state, ignoring late events,
  ordered drafts before lock, and reopening the same encrypted profile.
- [ ] add `Session::lock(&mut self)` and `Session::is_locking(&self)`.
  add worker `Command::Lock` and `Event::Locked`; drop the client and
  pending vault before acknowledgement. clear UI state immediately.
- [ ] run `cargo test -q -p im-app`; preserve existing tests.
- [ ] document lifecycle semantics and commit the stage.

## task 2: shared phone interface

files: `im-gui/Cargo.toml`, `im-gui/src/{lib,platform,mobile}.rs`,
`im-gui/src/views/`, `im-gui/src/model/`.

- [ ] test phone layout/composer policy before implementation.
- [ ] enable shared code on iOS with platform-specific dependencies.
- [ ] expose `mobile::is_phone(&App)` and viewport/activity globals for
  the host. adapt root reset on lock, sheets, composer, menus, and touch
  controls. keep desktop tests on the desktop policy by default.
- [ ] keep platform services behind the existing `Platform` trait.
- [ ] run `cargo test -q -p im-gui`, update docs, and commit.

## task 3: packaged iOS host

files: `apps/ios/`, `docs/ios.md`, README, feature map, threat model.

- [ ] add a standalone Rust library using `im-gui` and the pinned mobile
  backend. add preparation, simulator/device build and run scripts.
- [ ] implement native profile protection, biometric service, privacy
  cover, lifecycle calls, and safe-area/keyboard metrics. do not enable
  input logging. handle startup errors with a visible error screen.
- [ ] wire lock on background and shared bridge pumping; replace the
  root after lock so old fields and message views are discarded.
- [ ] build Rust and Xcode targets; run the simulator and check the
  actual UI. check device compilation if the environment permits it.
- [ ] document defaults, examples, known limitations, and commit.

## task 4: integration and review

- [ ] use a disposable server/profile to check onboarding, a message
  exchange, background lock and encrypted draft recovery.
- [ ] run workspace tests and markdown/source checks before the final
  code commit. report any environment failures distinctly.
- [ ] get a fresh whole-branch review; fix material findings and verify.
- [ ] record evidence and remaining device/IME/toolkit limits. leave the
  worktree and branch available for the owner; do not merge or publish.

## execution record

the owner explicitly requested development after selecting GPUI. proceed
without another approval round. keep this record here because project
rules prohibit reading generated `.superpowers/` files.

- design and plan prepared; implementation not started.

## links and references

- [design](../specs/2026-11-14-ios-client-design.md)
- [feature map](../../features.md)
