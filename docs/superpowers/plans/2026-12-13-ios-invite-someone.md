# native iOS invitation implementation plan

> **For agentic workers:** use `superpowers:executing-plans` to implement
> this plan task by task in the current session.

**Goal:** replace the iOS Invite someone overlay with native Info-style
navigation and remove invalid Saved messages actions.

**Architecture:** reuse the native participant coordinator and grouped
creation-page pattern. add a view- and token-bound worker result for
personal invitations, with server identity resolved by pinned key. keep
core invitation and note operations unchanged.

**Tech Stack:** Rust, im-app worker channels, GPUI bridge, UIKit, XCTest.

**Spec:**
[approved design](../specs/2026-12-13-ios-invite-someone-design.md).

## global constraints

all network and storage work stays on the worker. add no wire or stored
format, dependency, CLI flag, or release-scope change. no new deletion
operation. match saved identity by its flag. preserve desktop invitation
behavior. retain private device settings and build outputs in ignored
worktree files.

## review focus

- late success or failure after Back, lock, or reopening must not appear in
  another form.
- removed or replaced server identity and changed invitation balance must
  be rechecked.
- retry must preserve name, note, kind, and server and must not
  double-submit.
- native pages must work with large text, keyboard, safe areas, and
  interactive back navigation.
- a normal chat named Saved messages must keep normal actions, while the
  true saved chat has no rename, leave, or swipe-delete path.

### Task 1: make saved-chat action policy consistent

**Files:**
[chat-menu model](../../../crates/im-gui/src/model/chat_menu.rs),
[sidebar](../../../crates/im-gui/src/views/sidebar.rs),
[chat rows](../../../crates/im-gui/src/model/chats.rs),
[chat-menu view](../../../crates/im-gui/src/views/chat_menu.rs), and caller
tests in [shell](../../../crates/im-gui/src/views/shell.rs).

**Interfaces:** `chat_menu` and `phone_chat_actions` return no Rename or
Leave for `chat.saved`. Open in new window remains where supported. carry
saved identity into `ChatRow` if needed so swipe handling and rendering
share that policy.

- [x] add `saved_chat_menus_exclude_unsupported_actions` and
      `an_ordinary_chat_named_saved_messages_keeps_its_actions`; assert
      both desktop and phone policy by the flag, not title.
- [x] add `phone_saved_row_cannot_reveal_delete` and native-menu/header
      caller coverage; assert no horizontal capture, trash control, or
      invalid menu action for true saved notes.
- [x] run each new test by name and observe its failure.
- [x] implement the shared policy and prevent saved rows from entering
      swipe deletion. preserve per-message deletion.
- [x] run model chats/chat_menu, sidebar, chat_menu, and shell unit tests
      that use the policy. run targeted Clippy, formatting, Markdown, and
      links.
- [x] update README, ABOUT, feature map, and iOS usage; remove the matching
      Saved messages defect from BUGS. commit the verified task.

### Task 2: add token-bound personal invitation results

**Files:** [actions](../../../crates/im-app/src/action.rs),
[view state](../../../crates/im-app/src/view.rs),
[app state](../../../crates/im-app/src/state.rs),
[worker](../../../crates/im-app/src/worker.rs), and app tests
[state](../../../crates/im-app/tests/state.rs) and
[views](../../../crates/im-app/tests/views.rs).

**Interfaces:** add
`Action::CreatePersonalInvitation { request: u64, server: ServerKey, new: NewDirect, with_access: bool }`
and `Action::DismissPersonalInvitation(u64)`. the worker command carries
these values plus the dispatching `ViewId`. return
`Event::PersonalInvitationReady(ViewId, u64, Zeroizing<String>, Snapshot)`
or `Event::PersonalInvitationFailed(ViewId, u64, &'static str)`. view-local
`PersonalInvitation` tracks request token, visibility, pending state, code,
and safe inline error. keep an in-flight operation tracked after dismissal
until its response releases busy state.

- [x] add `personal_invitation_result_stays_with_its_view_and_token`,
      `dismissed_personal_invitation_cannot_open_a_new_form`, and
      `personal_invitation_retry_preserves_request_ownership` in app
      view/state tests. assert only the matching visible result can show
      output and stale completion cannot release a different pending
      action.
- [x] add worker coverage
      `personal_invitation_uses_the_selected_pinned_server` and
      `personal_invitation_rechecks_removed_server_and_budget`. verify
      decoded code identity and the actual selected service path for both
      invitation kinds.
- [x] run new tests by name and observe their failures.
- [x] implement typed dispatch and result application. resolve a key to its
      current gateway on the exclusive worker before calling existing
      `create_contact_on` or `create_invitation_on`; return fixed error
      text on failure.
- [x] adopt completed snapshots even when presentation was dismissed,
      without selecting a chat or presenting stale output. clear retained
      output at dismissal/lock. keep desktop commands unchanged.
- [x] run the affected worker unit tests and app state/views/commands
      integration files. update architecture and feature map, then commit.

### Task 3: render native Invite someone and test the full flow

**Files:** create `crates/im-gui/src/views/root/participant/invitation.rs`
and native `apps/ios/native/InviteSomeone.h` and
`apps/ios/native/InviteSomeone.m`; modify
[native root coordinator](../../../crates/im-gui/src/views/root/participant.rs),
[plus-menu forms](../../../crates/im-gui/src/views/new_chat.rs),
[UIKit coordinator](../../../apps/ios/native/Participant.m),
[native test host](../../../apps/ios/tests/participant/main.m),
[native UI tests](../../../apps/ios/tests/participant/ParticipantUITests.m),
and [test project](../../../apps/ios/tests/participant/project.yml). update
code-map links when the new modules are created.

**Interfaces:** `NativeParticipant::new_invitation(view: ViewId)` owns a
unique native token. its snapshot exposes `personal_invitation` with
servers, selection/eligibility metadata, pending/error, and scoped code
output. action code 100 submits JSON `{server, name, note, with_access}`
through the typed app action. reuse the existing participant ABI; route
this mode before chat-bound Info modes.
`NewChat::native_invitation: Option<u64>` hands the initiating source token
to the native root like native group creation. Native `ImInviteSomeonePage`
exposes `readData`, `run`, `kind`, and `refresh` like the existing creation
page, and uses the existing code/QR output page.

- [x] add Rust cases `native_invitation_opens_without_an_active_chat`,
      `native_invitation_requires_an_eligible_server`,
      `native_invitation_drops_stale_output`, and
      `native_invitation_failed_handoff_clears_its_source`; exercise
      native-capable phone mode without changing desktop/fallback behavior.
- [x] run each new Rust test by name and observe its failure.
- [x] implement the native invitation mode, view/token binding, safe
      payload validation, and supported phone handoff. preserve fields
      during child-page navigation and failed requests.
- [x] add native cases `testInvitationUsesNativeNavigation`,
      `testInvitationServerChoiceIsVisible`,
      `testInvitationFailureRetainsFields`,
      `testInvitationKeyboardAndEscape`, and
      `testInvitationServerIdentityLandscapeWithKeyboard` in the
      participant suite. cover zero, one, and several servers; disabled
      reasons; both kinds; large text; selection checkmark; duplicate
      Create prevention; QR/Copy/Share; Back during pending output. use the
      real page with deterministic host responses.
- [x] implement the UIKit page using inset grouped sections and full-screen
      push/pop. put Server first, retain selected name/address above the
      keyboard, use a server child page, show progress and inline errors,
      and use compact code labels with full payloads for QR/Copy/Share.
- [x] run native participant tests in the simulator, plus affected GUI
      participant/new_chat/shell tests. verify portrait and landscape and
      Return/Tab/Shift-Tab/Escape behavior; report any hardware-only skip.
- [x] update README, ABOUT, features, iOS, architecture, code map, and
      stage status. remove the Invite someone defect from BUGS in the fix
      commit. no release acceptance mark changes from fixture checks.
- [x] run full workspace once for this stage before final review, using
      `caffeinate -i cargo test -q --workspace` with output retained in the
      ignored plan workspace. run scoped Clippy, formatting, Markdown,
      links, and diff checks.
- [x] perform one independent whole-change review under the already
      selected inline workflow; address actionable findings with focused
      regression tests. commit and leave merge and push to the owner.
      report simulator and live device checks separately.

## links and references

- [approved design](../specs/2026-12-13-ios-invite-someone-design.md)
- [iOS agent guide](../../../apps/ios/AGENTS.md)
- [testing rules](../../../AGENTS.md#tests)

## execution result, 2026-12-13

all three tasks implemented in the isolated branch. native invitation mode
reuses the participant ABI and the existing compact code/QR renderer, with
a Share action. no wire, stored form, dependency, CLI flag, or release
scope changed. Back discards scoped output while successful data can still
arrive.

checks: workspace 2314 passed, 16 ignored before the final presentation
refinement; GUI 525 passed, 1 ignored afterward. native selected scenarios:
15 passed, 1 skipped (hardware Escape in a software-keyboard session).
separate checks confirm actual landscape dimensions and pending/reopen
behavior. Tab/Shift-Tab and Return passed; physical Escape remains a live
check under the existing backlog item. scoped Clippy, Markdown, links, and
formatting pass. the owner still needs to accept the live interface.

connection/history visibility and message wrapping landed as separate owner
follow-ups. a queued old request makes a fresh form wait; it does not claim
that the new form is creating a code. the native fields keep their draft,
server, kind, and note during retries. the final review result and install
receipts stay in the ignored work ledger.
