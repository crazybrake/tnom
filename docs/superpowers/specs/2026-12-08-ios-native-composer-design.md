# native iOS message input

## intent and scope

owner decision on 2026-12-08: replace the message input with a visible
UIKit `UITextView` while keeping the current chat screen. provide native
cursor movement, selection, autocorrection, spelling, Copy, Cut, Paste, and
undo/redo. this is the first bounded step toward the future UIKit
interface, not a replacement of the whole chat screen.

## approaches

- keep the GPUI field and extend its hidden UIKit adapter: smaller visual
  change, but two editing documents still need position and menu mapping.
- use a visible `UITextView` for the composer: selected by the owner. UIKit
  owns editing; the current Rust draft and send path remain.
- migrate the whole chat screen now: a larger navigation and rendering
  change than the selected scope.

## editing and application state

UIKit owns the active editing document, selection, marked text, and undo
stack. do not forward native typing through the hidden GPUI input. Rust
owns the per-chat draft and existing `Composer` send rules. native edits
update that draft through a bounded UTF-8 bridge on the main thread.
callbacks carry a chat/session generation and document revision so stale
edits cannot change another chat or a newly opened profile.

native user edits are not echoed back as replacement text. Rust-originated
changes (chat switch, accepted send, history recall, or draft replacement)
use a new revision. do not replace text or selection during ordinary sync
or while marked text is active. a send commits pending native composition
before submitting once through the existing preview-send path. clear only
when that path accepts the draft update; a refused send retains the text.
both GPUI Send and Cmd-Return use one native commit/flush, draft-edit, then
send sequence. a clear acknowledgement is scoped to the submitted revision
and must not erase newer typing.

a pasted invitation or device-link code keeps the existing interception and
confirmation rules. ordinary text, including emoji, combining marks, and
multiple lines, is preserved exactly. do not turn rich paste into
attachments in this step. reset the undo stack across chat/profile
boundaries so Undo cannot reveal another chat's draft. on a chat switch,
flush the old document into its draft before ending composition, advancing
the generation, clearing selection/undo, and loading the new document. on
profile lock or close, privacy cleanup takes precedence over composition;
reject late callbacks rather than applying them to another document.

## presentation, focus, and lifetime

keep the current rounded field, theme, placeholder, Send button, and
one-to-five-line growth. a GPUI layout anchor reserves the field area;
UIKit places the real field there and reports height changes only when
needed. use point coordinates and the current screen transition offset.
clip and hide the native view with the same chat surface and safe area.

owner follow-up: entering a chat by touch must not open the keyboard. only
a tap on the native field or explicit keyboard navigation requests editing
focus. UIKit owns the composer first responder. route composer focus,
keyboard dismissal, external shortcuts, and Send through that responder
without activating the hidden GPUI field. Return makes a new line;
Cmd-Return sends. arrow keys edit normally; preserve supported empty-draft
history recall. a message menu retains the open keyboard. search and other
GPUI inputs retain their existing adapter and take focus explicitly. update
`Shell::focus_composer`, composer-zone detection, and host shortcut routing
to use the native responder.

covered chats cannot receive native input. hide or detach the field for
Info, chat-list navigation, modal sheets, read-only chats, profile lock,
and protected-data loss; retain only the existing session's allowed draft.
clear native text, selection, composition, and undo on profile close.
message menus are exempt from covered-field hiding: they retain the
composer responder. returning from another form restores the previous focus
state without opening a keyboard that was closed before entry. background
handling follows the existing retained-profile policy. use current host
frame/poll callbacks; add no timer, disk operation, network operation, or
wait to input handling. no text is logged or written to plaintext files by
this integration.

## verification and completion

add Rust tests for stale generations, draft edits, send/refusal, code
paste, chat switching, and the reserved geometry. add native tests and
simulator UI checks for autocorrection, cursor insertion/deletion at the
shown position, selection, Copy/Cut/Paste, undo/redo, emoji, marked text,
multiline growth, software Return, external shortcuts, and keyboard
retention across menus. verify portrait, landscape, themes, and text size.
check overlay/navigation hiding and profile-lock cleanup.

build and update the iPhone in place without launching. record simulator
results separately from the owner's live check. the existing owner cursor
defect stays open until this implementation has appropriate evidence.
release scenarios keep their scope and readiness marks. update README,
feature map, iOS notes, architecture, code map, and migration backlog with
the implemented boundary. desktop and terminal input paths stay unchanged.

## links and references

- [iOS agent guide](../../../apps/ios/AGENTS.md)
- [current input](../../../crates/im-gui/src/views/composer.rs)
- [native adapter](../../../apps/ios/native/Platform.m)
- [Rust host bridge](../../../apps/ios/rust/src/lib.rs)
- [migration backlog](../../backlog.md#native-ui-for-the-ios-client)
- [owner defects](../../../BUGS.md)
