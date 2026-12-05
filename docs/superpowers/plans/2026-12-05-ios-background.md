# iOS background checks implementation plan

> **For agentic workers:** use superpowers:executing-plans to implement
> this approved owner request inline.

**Goal:** optional background checks and generic local alerts, without
APNs.

**Architecture:** retain the worker and encrypted vault in memory. UIKit
grants bounded runtime and protects the interface with device
authentication. network cancellation and worker commands pause and resume
sync without closing the vault.

**Tech Stack:** Rust, UIKit, BackgroundTasks, UserNotifications,
LocalAuthentication.

**Spec:** [agreed design](../specs/2026-12-05-ios-background-design.md).

## global constraints

- notifications default off; no APNs or relay work.
- no content or identifiers in local alerts.
- never wait for network, disk, or authentication on the UI thread.
- restart requires normal unlock; no key persistence change.
- owner merges and pushes; keep work on its branch.

## review focus

- a cancelled authentication must keep the screen covered.
- a background launch without a live session must do no sync.
- expiry and disablement must stop work and pending alerts.
- incoming messages must stay unread behind the cover.
- file protection must allow encrypted sync writes while locked.

## task 1: retained session and notification policy

**Files:** session.rs and worker.rs in im-app; model/background.rs in
im-gui.

**Interfaces:** Session::set_network_active(bool) queues
Command::NetworkActive(bool), cancellation is immediate on pause.
BackgroundNotice::observe tracks unread incoming IDs and returns a generic
alert decision only.

- [x] add and run failing tests for pause/resume keeping Phase::Open and
      for baseline, repeat, off, and foreground suppression.
- [x] implement the methods and worker pause/resume; run session and worker
      module tests and notification policy tests.

## task 2: UIKit runtime and settings

**Files:** apps/ios/native/Background.h and Background.m, main.m, Bridge.h,
Info.plist, project.yml; apps/ios/rust/src/lib.rs; im-gui mobile.rs and
views/devices.rs.

**Interfaces:** native controller owns the opt-in, scheduler, runtime
timer, notification permissions and screen authentication. Rust exposes
open-session status, network pause/resume, and generic alert readiness. the
phone Settings button opens a native notification choice with disclosure.

- [x] connect the off-by-default setting and disclosure, persist no
      secrets.
- [x] retain only an open opted-in session, hide content, clear
      visibility/read marking, and pause network work.
- [x] implement BGAppRefreshTask with expiry, bounded runtime and no cold
      unlock.
- [x] implement cancellable device authentication and a close-profile
      fallback; compile all native sources and build the simulator app.

## task 3: documentation and final checks

**Files:** README.md, docs/features.md, ios.md, architecture.md,
storage.md, threat-model.md, backlog.md, code-map.md,
superpowers/README.md.

- [x] describe usage, default, exposure, restart and scheduling limits;
      mark the stage started and then checked accurately.
- [x] run the changed tests and their callers, fmt and scoped clippy; run
      the full workspace once before final review.
- [x] check Markdown and links; review the final diff and commit the
      implementation. do not merge or push.

## verification record

- full workspace: 1982 passed, 6 ignored, 0 failures; one run before final
  review. after the review fix, im-app unit tests: 69 passed; state tests:
  139 passed. a named reopen regression failed before the fix and passed
  after it. the whole workspace was not repeated after that local fix.
- simulator build passed. native controller suite: 9 tests, including
  cancelled/stale authentication, generic payloads, expiry, close fallback,
  and recursive protection requests. the simulator omits the protection
  class on file reads; the test records real file-manager requests.
- review: two important findings fixed (network resume after profile close,
  and protection reconciliation on launch); targeted re-review has no new
  critical or important findings.
- strict Clippy is blocked by the existing `items_after_test_module` in
  unchanged [composer](../../../crates/im-gui/src/views/composer.rs). the
  same check with only that lint allowed passed. Markdown checks have no
  new diagnostics compared with master, and all relative file links exist.
- real background scheduling, locked physical-device writes/delivery,
  actual system Face ID/passcode UI and keyboard navigation remain live
  checks. no physical app was installed or launched. iOS is outside release
  0.1, so no release scenario marks changed.

## startup regression follow-up

owner report on 2026-12-05: the installed app opens to white. reproduced
with the matching simulator build before changing the host. the GPUI
controller existed, but activate rejected sceneDidBecomeActive because
UIApplication still reported Inactive while the window scene was active.

- [x] record the live regression in BUGS.md, then remove it in the fixing
  commit after verification.
- [x] change the activation guard to the active window scene; keep the
  protected-data and retained-profile authentication gates.
- [x] add [rendered-frame checks](../../../apps/ios/test-launch.py) and
      [pixel validation](../../../apps/ios/tests/FirstFrame.swift). the
      recorded white screen fails the pixel check. three fixed cold
      launches pass and visually show the password screen; foreground
      return is also checked.
- [x] commit and update the installed phone app after simulator checks.

current result at `7fc43d6`: three cold simulator launches and foreground
return pass with stable nonblank frames over two seconds. visual inspection
shows the password screen. the signed device build and signature check
pass. after the owner connected the phone, the existing app was updated in
place with this fix. the app was not launched; physical unlock and
background delivery remain unverified. the earlier CoreDevice 4016
connection failure is resolved.

this follow-up changes native startup only. no Rust tests or another full
workspace run are needed for the native lifecycle fix. no release 0.1
scenario marks change because iOS remains outside that release.

## background-delay follow-up

owner request on 2026-12-05: remove the app-imposed 15-minute delay and
check the effect on energy use. use earliestBeginDate = nil; iOS keeps
control of scheduling. preserve the existing 20-second runtime cap and
expiry cancellation. no battery-consumption claim is made without a
physical measurement.

- [x] add the scheduler-boundary regression. the old request fails the nil
  earliest-date assertion; disabled notifications schedule no request.
- [x] remove the explicit date and update the matching documentation.
- [x] run the 10 native controller tests, including expiry cancellation;
  rebuild and cold-launch the simulator before updating the phone.

result: 10 native tests pass; three cold launches and foreground return
pass with stable rendered frames. Rust and workspace tests were not
repeated for this native-only scheduling change. phone delivery is recorded
after installation.

this native-only change needs no Rust or repeated workspace test run.

## real notification delivery investigation

owner report on 2026-12-05: no iPhone banner after allowing notifications.
the saved opt-in on the connected phone is true, and its app process was
present during inspection. neither check proves that a refresh task ran.

- a separate disposable simulator app uses the production UIKit host and
  background controller, a copied Rust bridge with fixture unlock/status
  exports, and a real paired peer with pinned TLS.
- the owner allowed the actual system notification prompt. system settings
  report authorized alerts, banner style, and Notification Center enabled.
- the harness provides a finite background runtime and invokes the real
  refresh handler. Simulator rejects the real scheduler request with
  BGTaskScheduler error 1; automatic scheduling is not covered.
- two real peer sends produced unread messages and delivered system
  notifications. a repeat run captured a visible "New messages" banner. the
  actual notification has no custom payload keys and no badge.
- evidence is local and ignored, under `.superpowers/notification-e2e/`:
  `banner-trial.log`, `delivery-result2.json`, and `banner-04.png`.
  personal profiles and production source were not changed for this test.

result: the granted-runtime message-to-banner path works. the phone's
missing banner is still an open defect. scheduling registration,
submission, and notification errors are currently discarded, so the next
phone diagnostic needs coarse local status for those boundaries and task
entry/exit. do not infer that iOS refused or delayed a task without that
record. the existing backlog tracks this diagnostic gap.

no Rust tests or full workspace run were repeated for this investigation;
the disposable build and actual TLS-to-banner check ran. this report
changes no release 0.1 scenario marks: iOS remains outside that release.

## unread badge follow-up

owner request on 2026-12-05: add an icon badge. use the existing notice
policy's distinct incoming-message IDs as the count. apply the existing
exclusions: saved messages, outgoing/deleted messages, and group events.
reuse the host poll and request badge authorization with the opt-in.

- native controller: include the count in generic alerts, update the icon
  after count changes without requiring a background task, clear zero and
  disablement, and retry on foreground return after Settings changes.
- Rust bridge: export only the count; add no network work, timers, or
  persistent message metadata. retain the last known icon value while the
  profile is closed.
- tests: notice-policy module tests; native tests for reading/count
  changes, zero, off/locked gates, enabled launch permission, and disable
  cleanup; production simulator build and startup; real TLS and
  UserNotifications delivery in the isolated fixture app.

verification: the old native code fails seven badge assertions. the pure
policy count test initially fails because the method is absent. the Cargo
notice-policy module now passes four tests. the first Cargo run hit the
sandbox Metal compiler restriction; the host run passed. sixteen native
tests pass, including a reproduced stale-delivery race: an old alert cannot
restore the badge after disablement. the actual system icon badge changes
from 1 to 2 after one real TLS incoming message; unread count and delivered
notification badge are both 2. the harness supplies only the background
runtime grant. its first assertion incorrectly expected 1 despite the
fixture's existing unread message; validation against the real count
passes.

full workspace tests are not repeated: they already ran once on this
branch. the signed badge build at `8d4905d` passed signature verification
and was installed in place on the connected iPhone without launch.
automatic phone scheduling and physical badge display remain unverified.
release 0.1 excludes iOS, so no scenario marks change.

## hidden selected chat read follow-up

owner report on 2026-12-05: entering the app makes new messages read
without opening their chats. reproduced in the state and phone-shell
regressions: the list retains a selected chat, whose hidden feed observes
new snapshots and issues MarkRead when the app window is active. the
background interface guard no longer blocks it after foreground return.

require the main chat to be visible before dispatching MarkRead, using the
existing main_chat_visible flag. preserve independent secondary views and
desktop/terminal defaults. explicitly retry MarkRead when the phone opens
the chat after making it visible, so list-to-chat ordering cannot suppress
normal reading.

regressions: state test
`phone_list_does_not_mark_the_hidden_selected_chat_read` and GUI test
`phone_list_keeps_new_messages_unread_until_chat_open` failed before the
fix and pass after it. the latter covers actual feed observation while the
list is visible, then explicit chat opening. also cover reading from an
independent secondary view while the main phone chat is hidden.

checks: affected state integration file, im-app unit tests, GUI shell, feed
and sidebar module tests, simulator build and startup. the initial sandbox
unit run could not bind local TLS sockets; repeat on the ordinary host
without sudo. full workspace testing is not repeated on this branch.
read-marker synchronization across own devices is unchanged; no release
scenario marks change from these phone-only checks. actual phone
notification scheduling remains unverified and is a separate defect.

delivery: signed build `b78b3a3` passed signature verification and was
installed in place on the connected iPhone without launch. the profile was
not reset. physical unread behavior still needs the owner's check.

## live acceptance and APNs rationale

owner confirmation on 2026-12-05 for the installed `b78b3a3`: the app
remained in background and the iPhone screen was locked. a notification
appeared and the badge updated without opening the app. the owner reported
about five minutes of waiting. this is a successful live case, not a fixed
refresh interval or a bounded-delivery guarantee. remove the reported
missing-banner defect from BUGS.md; keep the separate startup-screen,
chat-color, and swipe-corner defects open.

simulator control immediately before this confirmation: a real TLS peer
queued an incoming message while the app was backgrounded. the actual
scheduler rejected its request with error 1; no task entry or receipt was
observed and the system badge stayed at 1. after a harness runtime grant,
the production sync received the message, a visible generic banner
appeared, and the actual system badge became 2. these two paths distinguish
a missing runtime grant from a broken message-to-notification path; they do
not measure the phone's scheduler timing.

no diagnostic build was installed on the phone. the temporary local-status
experiment is not part of the committed code; its patch and test evidence
stay in the ignored work directory. the working phone process is retained.

owner request: document that avoiding APNs is deliberate. explain that this
keeps a remote push service, push tokens, and push-delivery metadata out of
this notification path's threat model. do not claim that all threat-model
boundaries are unchanged: iOS still handles local display, the badge
exposes the unread count, and the accepted retained-memory/file-protection
trade-offs remain. README, iOS usage, and the threat model use this
wording.

this final change is documentation only. check Markdown, file links, line
lengths, and the diff; do not repeat Rust or workspace runs. release 0.1
still excludes iOS, so its scenario marks do not change. the owner
requested commit and push of this branch, with no merge to master.

## rebase onto master

owner request on 2026-12-05: rebase the published feature branch onto local
master. replayed all 16 commits onto `0aff801`, without conflicts. the
range comparison changes only README hunk context; feature-owned iOS,
im-app, and GUI files are byte-identical to the original branch tip.

the recovery ref is `backup/ios-background-before-rebase-20261205-22107ce`.
master remains unchanged. the remote branch update uses an explicit lease
against the previously published `22107ce` to preserve concurrent changes.

targeted post-rebase verification passed: 69 im-app unit tests, 141 state
tests, the phone hidden-chat regression, and four notice-policy tests.
formatting and the iOS simulator build also pass. a full workspace run is
not repeated: it already ran once for this branch. no release scenario
marks change from this integration. physical acceptance still refers to the
installed pre-rebase `b78b3a3`; the phone app is not updated or relaunched
for this operation.

## links and references

- [design](../specs/2026-12-05-ios-background-design.md)
- [test rules](../../../AGENTS.md#tests)
