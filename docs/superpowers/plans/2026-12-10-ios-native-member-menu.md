# native iOS participant menus

## agreed scope and design

owner request: replace the old participant menu in the chat with UIKit, in
the same style as the message and chat-row menus. reuse the native
presenter and the existing `member_menu` permissions. handle sender-name
taps and Info member-row holds. preserve More, alias forms, access,
verification, removal confirmation, and owner-transfer confirmation.

UIKit owns actions, snapshots, placement, and dismissal. an opaque token
binds chat, member, actions, current access state, and source geometry.
revalidate at presentation and action time; reject departed participants,
chat switches, permission changes, covered screens, and stale callbacks.

sender taps queue a native primary-action context menu after the GPUI
callback returns. use public UIControl APIs on iOS 17.4 and later; preserve
iOS 17.0 support through a native anchored action-sheet fallback. Info
holds use the existing context interaction. native menus retain keyboard
and drafts. desktop and keyboard GPUI entry points remain available.

## implementation and checks

- [x] add failing native-member target tests for own-member exclusion,
      permissions, disabled access, stale chat/member/action validation,
      and existing confirmations. implement the shared member target.
- [x] add current-frame sender and Info-row hitboxes. route native prepare,
      pending tap presentation, validation, action, and cleanup through
      Root. exercise tap and hold routes with GUI tests.
- [x] add native participant UIAction and primary-control presentation
      tests before implementation. test real sender tap and member-row hold
      in the profile-free UIKit fixture, including cancel and action
      routing.
- [x] run the affected GUI modules, native menu tests, formatter, and
      document checks. run the full GUI suite before the final review. one
      full workspace run is made for the branch before final review; no
      core or stored/wire types change.
- [x] update README, feature map, iOS notes, architecture, and the stage
      table. preserve the separate participant-card layout defect and
      release 0.1 scope/marks. review, fix material findings, and
      build/install an in-place iPhone update without launch. owner live
      check remains separate.

## owner-check correction: participant action routing

the owner reported that participant actions first opened group Info. the
sender-event handler always called `show_info`, even for phone dialogs. on
phones it now keeps the current chat and opens the existing participant
forms over it. desktop navigation stays unchanged. a form observer restores
chat focus after closing; an already open native message keyboard is
restored, while a previously hidden keyboard stays hidden.

the new routing regression failed before the fix at More. it covers More,
Alias, Remove, ownership transfer, Verify, Esc, and subsequent keyboard
search. a separate regression checks both native keyboard states after a
form closes. the follow-up GUI suite passed: 444 passed, one ignored. the
full workspace was not repeated for this GUI-only fix. the standalone
participant-card layout defect in BUGS.md remains open. this routing fix
changes no release 0.1 scenario: iOS is outside that release scope.

the follow-up device build, signed build, and strict signature check
passed. the routing update was installed in place on iPhone without launch.
independent review found no material issue. owner visual confirmation of
the corrected routing is pending.

## owner-check correction: focus input when a form opens

the owner asked that a dialog with an input field focus that field and open
the keyboard immediately. More focused the participant card, leaving its
alias field inactive. phone More now focuses the alias field when the card
contains it. More, Alias, and the group-link form explicitly request the
software keyboard, as the existing rename and new-group forms do. the
own-member card contains no alias field and keeps its card focus.

the input regression failed on More before the change. after the fix, both
More and Alias accept text without an extra tap. this is a GUI regression;
it does not establish physical-device keyboard geometry. desktop behavior
and release 0.1 scope remain unchanged.

the follow-up GUI suite passed: 445 passed, one ignored. the full workspace
and unchanged native menu fixtures were not repeated. the device build,
signed build, and strict signature check passed. the update was installed
in place on iPhone without launch. physical keyboard display and geometry
still need the owner check.

## owner-check correction: hide chat Send under a dialog

the owner saw the chat Send button just above the keyboard while editing an
alias. the native message editor was hidden, but the shared chat column
still rendered its composer and Send button. on phones the column now omits
the composer while a dialog covers it. closing restores the same composer
entity and draft. the composer-owned send-code confirmation keeps its host
so its controls remain available. desktop layout is unchanged.

the regression failed before the fix at More. it covers More, Alias,
Remove, and Verify, then checks the returned Send button and unchanged
draft after Esc.

the GUI suite passed: 446 passed, one ignored. the full workspace and
unchanged native fixtures were not repeated. device build, signing, and
strict signature verification passed. the update was installed in place on
iPhone without launch; owner visual confirmation is pending.

## owner-check correction: dynamic Send in normal message entry

the owner asked that normal message entry show Send only after text is
entered, separately from action dialogs. the phone composer now shows its
Send button only for nonblank draft text. clearing or sending the draft
hides the button again. the field keeps the same minimum height; send
validation, pending-leave restrictions, and desktop behavior are unchanged.

the regression covers empty text, spaces, text, and clearing, plus the
field/button alignment while Send is visible. existing native input send
checks cover the UIKit draft path.

the named regression failed before implementation and passed after it. the
GUI suite passed: 446 passed, one ignored. the full workspace and unchanged
native fixtures were not repeated. device build, signing, and strict
signature verification passed. the update was installed in place on iPhone
without launch; owner visual confirmation is pending. release scope and
scenario marks are unchanged.

## files

[shared target](../../../crates/im-gui/src/views/member_menu.rs),
[feed](../../../crates/im-gui/src/views/feed.rs),
[group Info](../../../crates/im-gui/src/views/group_info.rs),
[Root](../../../crates/im-gui/src/views/root.rs),
[mobile callbacks](../../../crates/im-gui/src/mobile.rs),
[Rust FFI](../../../apps/ios/rust/src/lib.rs),
[UIKit presenter](../../../apps/ios/native/MessageMenu.m), and
[menu fixture](../../../apps/ios/tests/message-menu/main.m).
the new module updates [code map](../../code-map.md).

## verification and delivery

- baseline member-menu test passed before changes.
- the new target, sender, Info, Root-coverage, confirmation, keyboard, and
  return-to-chat regressions failed before implementation/correction and
  pass now. final GUI suite: 442 passed, one ignored.
- one workspace run: 2093 passed, 14 ignored, none failed. subsequent
  chat-target cleanup is covered by the final GUI run; core is unchanged.
- native menu fixture: four contract tests and six UI cases passed; the
  existing landscape rotation case timed out as already recorded in the
  backlog. the additional named sender-menu keyboard/draft check passed.
  all four new native participant checks passed. six native composer
  contract tests passed with the updated fixture ABI stub.
- device build, signed build, and strict signature verification passed. the
  first Wi-Fi install timed out; after the owner unlocked the phone, the
  in-place retry succeeded. the app was not launched by the installer.
  owner visual confirmation is pending.
- final independent review found no material issue. real external-keyboard
  operation and the iOS 17.0–17.3 native fallback remain live checks; GUI
  keyboard tests and public-API guards are the current evidence.
- formatter, source line lengths, local links, and diff checks passed. no
  merge or push. release scope and scenario marks are unchanged.

## links and references

- [existing menu plan](2026-12-08-ios-message-menu.md)
- [feature map](../../features.md)
- [participant actions](../../../crates/im-gui/src/model/members.rs)
- [iOS agent guide](../../../apps/ios/AGENTS.md)

## integration into master

the participant-menu commits are included with the accepted native
participant screen. the merged tree passed the full Rust workspace run:
2134 passed, 14 ignored, none failed. the UIKit profile supersedes the
participant menu and its old phone dialogs. desktop menus remain. native UI
tests and the device installation were not repeated for the merge.
