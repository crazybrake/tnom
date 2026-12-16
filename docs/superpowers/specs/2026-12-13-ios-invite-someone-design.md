# native iOS invitation and saved-chat actions

## status and intent

the owner approved this design on 2026-12-13. Invite someone must use the
same full-screen swipe navigation and native grouped sections as chat Info.
server selection must be clear. Saved messages must not expose unsupported
chat deletion or rename actions.

## approaches

the owner selected native Info-style pages. enlarging the existing GPUI
overlay would retain a different form and navigation style. reuse the
existing UIKit participant coordinator, native group-creation server
selection pattern, and worker-based invitation operations.

## invitation page

open Invite someone by pushing a native page on the same navigation stack
as Info. support the back button, interactive swipe back, reduced motion,
and external-keyboard Escape. keep the existing desktop form and non-native
test fallback.

put Server first. show the selected display name and full address, with a
disclosure arrow to a dedicated selection page and a checkmark on the
selected server. show the sole available server directly; when several
servers require a choice, show Choose a server and an explicit reason
beside the disabled Create invitation action. preserve the existing
eligibility and single-server selection rules.

use native grouped sections for the local chat name, optional note for the
recipient, and invitation kind: Private chat or Server access. explain the
selected kind and any invitation cost or blocking reason. keep the selected
server identifiable when the keyboard is open, in portrait and landscape.

Create invitation remains on the page while the worker runs. prevent
duplicate submission. failures stay inline and preserve fields, kind, and
selection for retry. show the resulting invitation with the existing native
code presentation, QR, Copy, and Share. keep full code payloads for these
actions and compact labels for display.

## result ownership and privacy

bind creation and its outcome to the requesting view and a unique form
token. resolve the server from its pinned key again on the worker, and
check eligibility for the selected invitation kind. a removed server or
reused storage slot must not retarget the request.

Back and lock invalidate presentation of a late result. a late success may
update the chat snapshot because the network operation already completed,
but must not open a code page, select another chat, or replace a newer
form. keep the existing network operations on the worker, with no new wire
or stored format. keep codes in memory and clear dismissed output; do not
log codes or field contents.

## saved messages

use ChatView::saved rather than a title comparison. exclude Delete chat and
Rename from desktop chat menus, native phone menus, and swipe actions. keep
a useful Open in new window action on desktop where it already exists. a
saved row must not slide to reveal a blank deletion area. ordinary groups
or direct chats called Saved messages retain their normal actions.

preserve note editing and deletion as message operations. add no Clear
notes command. the broader saved-chat impersonation design and chat-list
folders remain separate work.

## validation and release scope

use Rust model, session, worker, and view tests for action policy, server
identity, result ownership, failure/retry, and late completion. use the
existing UIKit participant test host for native navigation, server choice,
keyboard operation, progress, code output, and portrait/landscape layout.
record simulator and live phone results separately.

iOS stays outside release 0.1. invitation semantics relate to release
scenarios 2 and 3; saved notes relate to scenario 9. this UI work does not
change release scope or acceptance marks without matching checks.

## links and references

- [implementation plan](../plans/2026-12-13-ios-invite-someone.md)
- [iOS guide](../../ios.md)
- [chat and device model](../../model.md)
- [live defects](../../../BUGS.md)
