# native iOS message input implementation plan

> use superpowers:executing-plans for inline implementation.

**Goal:** give the iOS composer native text editing with the existing Rust
draft and send path.

**Architecture:** a visible UIKit text view reads a revisioned composer
snapshot from the current Rust chat. UIKit sends edits and commands with an
opaque document token. GPUI reserves the measured field rectangle.

**Tech Stack:** Rust, GPUI, Objective-C, UIKit, XCTest.

**Spec:**
[approved design](../specs/2026-12-08-ios-native-composer-design.md).

## global constraints

- iOS message input only; keep desktop and terminal behavior.
- retain per-chat drafts, preview send, code checks, and profile privacy.
- UIKit owns selection, marked text, undo, and text positions.
- no new timers, network calls, disk calls, or waits in input callbacks.

## review focus

- a stale callback cannot edit or send to another chat.
- pending autocorrection must reach Send before the draft is read.
- sync must not replace selection, composition, or newer typing.
- covered or locked input must not remain visible or interactive.
- ordinary native paste must not bypass device-link code refusal.

## task 1: revisioned draft boundary

files: new
[document model](../../../crates/im-gui/src/model/native_input.rs),
[model exports](../../../crates/im-gui/src/model/mod.rs), and
[composer](../../../crates/im-gui/src/views/composer.rs).

- [x] add failing `native_input_` tests for generations, revisions,
  replacement acknowledgements, and retained newer typing.
- [x] run the named tests, implement document tracking, then rerun.
- [x] add composer tests for edit, paste refusal, send/refusal, and switch.
- [x] implement snapshot/edit/command methods using existing Composer,
  EditDraft, history, and PreviewSend; run composer tests.
- [x] document the boundary and commit this tested unit.

## task 2: native field and host integration

files: new [native composer](../../../apps/ios/native/Composer.m) and
header, [host](../../../apps/ios/native/main.m),
[bridge](../../../apps/ios/native/Bridge.h),
[Rust bridge](../../../apps/ios/rust/src/lib.rs),
[root](../../../crates/im-gui/src/views/root.rs),
[shell](../../../crates/im-gui/src/views/shell.rs),
[keys](../../../crates/im-gui/src/views/shell_keys.rs), and composer.

snapshot carries token, replacement revision, UTF-8 text, field bounds,
style, focus/dismiss/send requests, and visibility. edit/command callbacks
validate token and document revision. native Send flushes text first and
uses the same path for the button and Cmd-Return. height reports reserve
one to five lines without per-frame text replacement.

- [x] add native tests for cursor edits, selection, paste/cut, undo,
  autocorrection traits, composition, send ordering, and hiding.
- [x] observe failures, implement the UITextView adapter and FFI.
- [x] reserve the native field in GPUI and route focus and shortcuts.
- [x] integrate existing host frame/poll and profile lifecycle cleanup.
- [x] run native tests and GUI tests; commit the integrated component.

## task 3: verification and delivery

- [x] run native simulator UI checks: autocorrection, emoji, cursor and
      deletion, edit menu, multiline, Return, Cmd-Return, menus, chat
      switch, overlay hiding, themes, text size, and portrait/landscape.
- [x] run `cargo test --offline -q -p im-gui --lib` with the shared target
      and `caffeinate -i`; run native input and menu checks for shared
      changes.
- [x] update README, feature map, iOS, architecture, code map, backlog,
      owner defects only with evidence, and stage status. release scope
      stays.
- [x] request one final review; fix material findings with regression
      tests.
- [x] build, sign, install in place without launch; record the owner's
  positive phone check and commit verified results.

## verification result

- GUI: 434 passed, one ignored. named review regressions failed before
  correction and now pass: Cmd-F action dispatch, covered focus cleanup,
  final composition cleanup, session-lock generation reset, and closed
  software keyboard at touch chat entry.
- native composer: six contract tests and two real UIKit UI tests passed.
  coverage includes emoji selection, Copy/Cut/Paste, undo/redo, marked
  text, send ordering, five-line growth, text size, privacy cleanup, native
  keyboard ring policy, multiline typing, and menu retention.
- existing GPUI native-input suite: six passed; the known
  `testPasswordThenMessageAndBack` focus failure remains in the backlog.
  its fixture now provides the missing view-controller callback to link.
- existing menu suite: seven passed; the landscape fixture timed out
  waiting for rotation, including one explicit retry. recorded in the
  backlog. this does not establish a live app rotation defect.
- simulator build and final device build passed. the simulator build was
  before the final focus/lock/autofocus corrections; those are covered by
  the final GUI suite and device build. no final full-app simulator launch
  or new landscape/theme UI proof is claimed. the native fixture checks are
  separate from the owner's live device check.
- the branch's earlier workspace run is not repeated for this component. no
  wire, storage, server, or core changes. release scenarios keep their
  scope and readiness marks.

final review's two material focus/action findings were fixed with failing
then passing tests. hardware-keyboard indication was fixed too because it
is an agreed requirement. native user-transition preflight unmarks and
flushes the old document before dispatch; token-validated final cleanup can
finish after an overlay while send remains blocked. a profile lock discards
the old chat UI/document generation.

autocorrection follows UIKit and system settings. tests establish marked
text flushing and the draft/send contract, not acceptance of every pending
word candidate for every keyboard. that behavior remains an owner phone
check; a differing candidate may change the final word as UIKit edits it.

the final signed update was installed in place without launch. the owner
reported on 2026-12-08 that the native input is now much better and
approved the commit. this is a positive general live check, not an
assertion that every keyboard/dictionary or the original cursor sequence
was tested.

## links and references

- [stage table](../README.md)
- [iOS guide](../../../apps/ios/AGENTS.md)
