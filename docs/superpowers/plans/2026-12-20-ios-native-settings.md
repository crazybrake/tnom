# native iOS Settings implementation plan

> for agentic workers: use superpowers:executing-plans in this session.
> implement the tasks in order, with a commit for each tested task.

**Goal:** replace the iOS app Settings panel with native grouped navigation
over the existing open Rust session.

**Architecture:** a presentation adapter in `im-app` borrows `Session`; it
does not own or start a session. the transitional iOS host reaches that
adapter through its existing bridge. UIKit owns navigation and controls.
the adapter and its tests have no dependency on GPUI.

**Tech Stack:** Rust, UIKit, Objective-C, the existing C ABI, and XCTest.

**Spec:** [approved native direction][direction], stage 1.

## status

approved for inline execution on 2026-12-20 on `feat/ios-usability`. tasks
1 through 3 are committed (`2699f26`, `39feb9e`, `5f2fff5`). task 4 is
implemented: native Devices, correlated authorization, expiring QR/SAS,
exact-device removal, and destination-labelled transfer progress. 369 app,
548 GUI (one ignored), 88 device, 27 transfer, 78 terminal-screen, and 17
native Settings checks passed. scoped Clippy and a Simulator build passed.
final actual-host acceptance remains. no merge or phone install.

## global constraints

- keep iOS 17.0 as the deployment floor and use public UIKit APIs.
- use one session for the app during the transition.
- Rust owns the session, worker, Tor, protocol, encryption, profile
  storage, synchronization, request ownership, and operation validation.
- UIKit owns screens, navigation, lists, text input, focus, menus,
  accessibility, and presentation state.
- background notifications remain opt-in and off by default.
- UI migration does not add backup or change security policy.
- no network, database, cryptographic work, or blocking file write on the
  UIKit main thread. polling reads memory only.
- preserve existing encrypted profiles, wire formats, and desktop and
  terminal behavior. retain the existing native child screens.
- do not reset an app container or publish device or signing details.
- accept and deliver stages separately. keep the release scope unchanged.

## current controls and scope

the current [Devices view][devices] contains the iOS app Settings panel:

| control or state | native destination and preserved behavior |
| --- | --- |
| version and build | Settings footer, using the existing version source |
| System, Light, Dark | Appearance child; keep the device-local choice and default System |
| app background color | Appearance child; Default and the existing eight colors; no new global circle option |
| Notifications | open the existing native notification flow; opening Settings alone asks for no permission |
| warn before sending a code | switch; use `Action::SetCodeWarning`, default on |
| Tor state and bridge lines | Connection child; No bridge, Snowflake, and Add bridge line retain existing validation and automatic recovery |
| per-server state | Connection child; reuse `sync_status` text and pinned server keys |
| own devices | Devices child; bind rows to leaves, mark this device and primary, retain removal restrictions |
| Add a device | preserve password/biometric authorization, cancellation, QR expiry, Copy, and SAS confirmation |
| Link to my other device | preserve the empty-profile restriction, code validation, name field, and Return action |
| transfer and history state | Devices child; retain chat identity, progress, failure, and Get older messages retry |
| unavailable operation | show its current reason without hiding the other settings |

Settings starts from the existing header action and uses the host's
navigation controller, including Back, interactive swipe, and Esc. it must
also work when no chat is selected. do not start another app root or vault.
the device-link entry screens outside Settings remain stage 4 work.

the existing live [background CPU and Tor recovery defects][bugs] remain
open. this stage must preserve drafts on background entry and recover
without a Settings tap. a poll-loop or Tor scheduling repair, if required,
is a separate bounded fix; do not claim it from a new Settings screen.

## review focus

- a closed or locked Settings flow cannot accept an old biometric reply,
  password result, removal confirmation, or link code.
- devices with equal names and reused server storage slots cannot retarget
  an action; resolve leaves and pinned server keys again at dispatch.
- an unavailable server cannot block controls, navigation, message delivery
  through another server, or cancellation.
- large text, keyboard appearance, and fractional safe areas cannot hide
  the primary action or make a visible control untappable.
- repeated snapshots cannot reset an edit, keyboard focus, scroll position,
  confirmation, or an unchanged native controller.

## task 1: independent session presentation adapter

files: add `native_settings.rs` under [im-app source][app-source]; export
it from [lib.rs][app-lib]. add its unit tests in the same module. the
existing [Session][session], [AppState][state], [view state][view], and
[connection text][sync-status] remain the operation owners.

interfaces:

- `SettingsFlow::open(session: &mut Session) -> Option<Self>` requires an
  open, non-locking profile. allocate a distinct `ViewId` for this flow.
- `token(&self) -> u64` returns a nonzero, process-unique flow token.
- `snapshot(&self, session: &Session, now: u64) -> Option<SettingsSnapshot>`
  returns owned presentation data, no chat messages or profile secrets.
- `dispatch(&mut self, session: &mut Session, request: SettingsRequest)`
  returns `SettingsReply`: accepted with request token, rejected with a
  safe reason, or a typed request for platform authorization.
- `close(self, session: &mut Session)` invalidates the flow, clears its
  secrets, and removes its view without changing the active chat.

`SettingsRequest` is an enum for code warning, bridge choice/line, app
background color, history retry, link authorization/submission, join
submission, leaf removal, and SAS confirmation. source identifiers and
request tokens are typed fields, never labels or row offsets.
`SettingsSnapshot` contains version-independent session data: connection
summary, key-bound server rows, Tor/bridge state, device rows, link phase,
history/transfer rows, allowed actions with reasons, and flow-owned errors.
theme, version, and notification consent are platform presentation inputs.

- [x] add `settings_requires_an_open_session`,
      `settings_actions_keep_the_selected_chat`, and
      `settings_rejects_a_removed_leaf_and_reused_server_slot`. use the
      existing worker-channel test pattern; assert emitted commands and
      unchanged chat.
- [x] add `settings_link_result_cannot_reopen_a_closed_flow` and
      `settings_confirmation_rejects_a_replaced_request`. correlate
      completion to its flow and request; an unrelated error cannot release
      ownership.
- [x] implement the adapter using existing actions. reuse link results
      already bound to `ViewId`. where an operation has only a generic
      worker result, add an explicitly correlated result before exposing it
      natively; do not infer completion from a global notice or a changed
      counter.
- [x] project status through `sync_status` and existing device eligibility
  rules. read no file and start no timer, worker, or network call here.
- [x] run
      `caffeinate -i cargo test -q -p im-app --lib native_settings::tests`.
      run each changed state/session unit module and the affected
      integration files named by the operation tests. update
      [code map][code-map] and [architecture][architecture] before
      committing.

## task 2: native Settings navigation and snapshot ABI

files: add `Settings.h` and `Settings.m` under [native host][native]; add
`settings.rs` under [iOS Rust source][ios-rust]. update the existing
[iOS bridge][ios-lib], [main host][host], [header action][header-menu], and
[phone Root][root] only for entry, ownership, visibility, and cleanup.

interfaces:

- `im_ios_settings_open(source: u64) -> u64` consumes a valid header
  source.
- `im_ios_settings_snapshot(token, output, capacity) -> size_t` uses the
  existing two-call ABI: return required byte count; never copy partially.
- `im_ios_settings_action(token, request, text, length) -> bool` validates
  UTF-8 and payload size before decoding a typed request.
- `im_ios_settings_close(token)` is idempotent; an old token cannot close a
  newer flow. snapshots and actions reject inactive or locked presentation.
- `ImSettings` exposes `openSource:`, `poll`, `close`, and `isShowing` to
  the host. its controller uses an inset grouped table and native children.

cap an ABI request at 64 KiB and an encoded snapshot at 256 KiB, consistent
with the existing participant flow. return a visible safe size error rather
than a blank screen for an oversized snapshot. page variable server and
transfer collections in groups of 64 with flow-bound cursors; never lose
rows silently. passwords and link codes use dedicated transient storage,
are absent from ordinary snapshots, and never enter logs or saved state.

- [x] add named Rust boundary cases for malformed input, insufficient
  output capacity, stale token, lock, pagination, and size overflow.
- [x] add native contract cases for grouped navigation and stable updates:
  unchanged snapshots retain the current controller, edit, focus, and
  scroll; a lock clears and closes the flow immediately.
- [x] route Settings from the existing source-bound menu. suppress covered
  GPUI input and composer interaction while native navigation is shown;
  continue pumping the single session. restore the prior list/chat and
  draft on return, without marking hidden messages read.
- [x] run affected header/Root tests and the iOS bridge check. document the
  transitional bridge explicitly; Settings logic must not import Root,
  Window, or GPUI into `im-app`.

## task 3: native preferences and Connection child

files: extend the new Settings controller and adapter. update
[theme bridge][phone-theme], [GUI settings persistence][gui-settings], and
[appearance controls][appearance] only to share existing preference data.
reuse [native Notifications][background] unchanged.

interfaces: theme values remain System/Light/Dark. add a serial background
preference writer beside `GuiSettings`, using `GuiSettings::update` for
each queued change and returning a flow/request-bound success or error. the
UI does not mark a choice saved until success. the writer preserves all
other `gui.json` fields and does not open the vault or start a session. an
initial theme value is loaded once with the existing profile startup, never
on each poll. apply the returned value to both UIKit and the remaining GPUI
screens. desktop persistence remains on its current path.

- [x] add preference tests for each theme, failed persistence, and a
      concurrent change to another GUI setting. add native cases showing
      that opening Settings/Notifications while disabled does not request
      consent or register delivery without the existing explicit opt-in
      action.
- [x] implement native theme selection, background color, and code-warning
      switch with existing defaults. use standard rows, switches, and
      buttons.
- [x] add `settings_connection_does_not_confirm_old_health_after_resume`;
      cover one failed and one healthy server. implement Connection using
      the adapter text, existing bridge validation, and errors above the
      keyboard. Return in Add bridge line performs the same action as its
      button.
- [x] verify a bridge choice remains actionable while the worker is busy,
  using the existing independent Tor control path. a new snapshot must
  not reset bridge-line input or trigger another connection attempt.
- [x] run new preference/adapter tests, changed phone-theme tests,
      `session::tests`, and native preference/Connection contract and UI
      cases. update usage defaults/examples and matching
      [iOS notes][ios-doc].

## task 4: native Devices and authorized operations

files: extend the adapter and split device child controllers into
`SettingsDevices.m` under [native host][native]. reuse platform biometric
services and native QR presentation patterns. keep messaging operations in
the shared application and core.

interfaces: authorization completion carries flow token, request token, and
the originally selected leaf where applicable. cancelling or replacing the
form invalidates that completion. passwords are `Zeroizing<String>` on the
Rust side and are cleared from native fields on submit/dismissal. link
output is copied only for the current authorized request, expires at the
existing `LinkView::expires_at`, and is cleared when the flow closes.

- [x] add adapter/worker tests for wrong-password retry, dismissal during
      biometrics, delayed results after reopening, identical device names,
      this-device removal rejection, lost primary capability, link expiry,
      replaced SAS request, and unrelated action failure during
      authorization.
- [x] implement device rows, native authorization, link QR/Copy/countdown,
      join form, SAS comparison, and removal confirmation. keep the
      previous settings screen visibly connected through native push/back
      navigation. preserve the existing password-versus-biometric policy.
- [x] show transfer/history rows with stable chat IDs and the existing
      history retry. do not combine same-name chats or infer transfer
      success from an unrelated state update.
- [x] run adapter tests, changed state/worker modules, and affected device
      command tests. use existing core device/history integration tests if
      an operation or shared command/result shape changes; do not run whole
      slow evidence crates. add native tests for Return, cancellation,
      expiry, and confirming the intended same-name device.

## task 5: actual host checks and stage delivery

files: add a Settings fixture under [iOS tests][ios-tests] and its runner
beside existing iOS test scripts. extend actual-app integration checks
using an existing encrypted fixture profile. update
[feature map][features], [ABOUT][about], [README][readme], [usage][usage],
[iOS notes][ios-doc], [architecture][architecture], [code map][code-map],
and [stage table][stages] with the behavior delivered and only the checks
that ran.

- [ ] run native contract/UI tests in portrait and landscape with ordinary
      text and accessibility XXXL. exercise touch, Return, Cmd-Return in
      the retained chat composer, Tab/Shift-Tab, visible focus, Esc, and
      swipe Back. test the actual host at fractional safe-area bounds as
      well as fixtures.
- [ ] build the Simulator app with `caffeinate -i bash apps/ios/build.sh`.
      update the existing fixture installation in place; open Settings from
      both the chat list and a selected chat, and return without losing
      draft, caret, unread state, or selected chat. check lock during a
      child form.
- [ ] prove incoming and outgoing bytes while Settings is open, one failed
      server with another reachable, ordinary foreground return, and
      automatic connection recovery without visiting or tapping Settings.
      record whether real suspension or a fixture transition was tested.
- [ ] run format, scoped Clippy, Markdown/links, and diff checks. run the
      full workspace once for this stage before final review, with
      `caffeinate -i`; record results and any residuals in the backlog. do
      not rerun the completed header-control stage's gate for this plan
      document.
- [ ] record iOS 17 fallback, physical keyboard, and phone checks as
      pending if unavailable. change release scenario marks only from
      actual checks; this stage touches scenarios 7–11 and 15 without
      changing release scope.
- [ ] commit the stage and report build, installation, launch, and live
      acceptance separately. leave merge and push to the owner. remove an
      open defect only in the commit that actually fixes it.

## links and references

- [approved migration direction][direction]
- [operations on people and devices](../../model.md#the-operations-that-exist)
- [live defects][bugs] and [backlog](../../backlog.md)
- [release scenarios](../../release.md#scenarios)

[direction]: ../specs/2026-12-18-ios-native-interface.md
[devices]: ../../../crates/im-gui/src/views/devices.rs
[app-source]: ../../../crates/im-app/src/
[app-lib]: ../../../crates/im-app/src/lib.rs
[session]: ../../../crates/im-app/src/session.rs
[state]: ../../../crates/im-app/src/state.rs
[view]: ../../../crates/im-app/src/view.rs
[sync-status]: ../../../crates/im-app/src/sync_status.rs
[native]: ../../../apps/ios/native/
[ios-rust]: ../../../apps/ios/rust/src/
[ios-lib]: ../../../apps/ios/rust/src/lib.rs
[host]: ../../../apps/ios/native/main.m
[header-menu]: ../../../crates/im-gui/src/views/header_menu.rs
[root]: ../../../crates/im-gui/src/views/root.rs
[phone-theme]: ../../../crates/im-gui/src/views/phone_theme.rs
[gui-settings]: ../../../crates/im-gui/src/model/settings.rs
[appearance]: ../../../crates/im-gui/src/views/appearance.rs
[background]: ../../../apps/ios/native/Background.m
[ios-tests]: ../../../apps/ios/tests/
[ios-doc]: ../../ios.md
[code-map]: ../../code-map.md
[architecture]: ../../architecture.md
[features]: ../../features.md
[about]: ../../../ABOUT.md
[readme]: ../../../README.md
[usage]: ../../usage.md
[stages]: ../README.md
[bugs]: ../../../BUGS.md
