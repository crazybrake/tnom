# iOS client

## status

the iOS client uses the shared `im-gui` views and `im-app` session through
GPUI Mobile. the owner selected this approach after the input probe. this
is development software; it is not an App Store release.

## shared functions and phone controls

direct and onion servers establish transport connections independently. a
pending Tor dial does not delay the direct server's own confirmation in
Connection. pause cancels pending attempts and resume needs fresh replies.
the core still serializes message RPCs and profile updates on its worker.

deleted messages have no placeholder in the iOS feed. date separators and
the first-unread marker use the visible messages; stored tombstones stay
available for synchronization. desktop and terminal presentation is
unchanged.

message text uses the full bubble width. time and delivery metadata wrap
onto the next row when needed, rather than narrowing every line of text.
short messages keep their time inline. the same rule applies on macOS.

Saved messages does not offer Delete chat or Rename, and its row cannot
swipe to a delete button. individual notes keep their existing edit and
delete actions. the saved identity flag controls this, so another chat with
the same name keeps its normal actions. a saved note uses Delete in its
native menu and confirmation; the confirmation describes removal on your
own devices. the underlying synchronized delete is unchanged.

personal invitation results use a plain full-screen page, with the compact
code summary above a square QR sized to the available width and height.
there is no form cell or disclosure arrow. full-value Copy and Share stay
in the navigation bar. group invitations retain their Info card layout.

the chat list and open chat header use one compact `Connecting…` label for
first connection, retry waits, repeated attempts, and Tor startup. there is
no separate Reconnecting label or permanent connection row. the list
indicator stays beside Chats and before the new-chat button. the chat uses
its existing subtitle slot. header height does not change between attempts
or recovery. a spinner respects reduced motion and has a fixed slot, so
starting or stopping it does not shift the text.

tap the connection label for Status: each server, Tor progress, known
history delays, and failed-history retry. the list describes the profile; a
healthy chat keeps its usual subtitle even if another server fails. a
server halted for a security check is not described as retrying. foreground
resume still waits for fresh health; routine healthy sync does not show
Connecting. the phone has no connected-server count strip. initial history
progress remains separate from connection state.

the shared views cover profile/server onboarding, device linking, chats,
groups, invitations, verification, search, names, admission, roles,
deletion, history, drafts, and receipts. permission checks and encrypted
storage are the same Rust code used on macOS.

the phone uses one window. chats with newer messages appear first; empty
chats come last. tapping a chat briefly highlights the row. the chat then
slides in from the right, including the first entry from the initial list,
or opens without a slide with Reduce Motion enabled. the back button slides
the chat out to the right over the list. a horizontal swipe to the right
from the left 90 percent of the screen also goes back one step. drags that
start in the message input or on a focused field's selection handles stay
with text editing. the swipe closes the top sheet, menu, or search before
leaving Info or a chat. the chat list is visible under the moving chat, and
the chat is visible under Info. both moving screens keep a continuous
rounded display outline across the status and home indicator areas.
cancelling restores the current screen. sheets, menus, and search close on
release. with Reduce Motion on, all back steps take place immediately on
release. tap the chat header to slide into Info from the right. the
ellipsis highlights while pressed and opens a native menu beside the button
for available chat actions. hold a message for its copy/delete menu.
background colors extend under the status and home indicator areas.
Settings in the Chats ellipsis menu shows device and app information.
Return inserts a line; the adjacent Send button submits the message. on an
external keyboard, Esc closes the top menu, sheet, or search, or animates
back to the previous screen. in the message field, Enter inserts a line
break and Cmd-Enter sends. in text fields, use the arrow keys to move,
Option-Left or Option-Right to move by word, and Command with an arrow to
reach a line or text boundary. hold Shift with a movement key to select
text. Cmd-A selects all. hold the software keyboard space bar and slide to
move the cursor, including between lines in the message field. tap the chat
feed, including empty space, or go back to dismiss the keyboard. the draft
stays available when you tap the input again. sheets scroll in the usable
area.

pull down on the chat rows at the top of the list, or tap Chats, to reveal
the hidden first search row inside the list. it moves with the chats and
scrolls out of view with them; the header and list viewport stay fixed. the
header and ellipsis stay, and the keyboard stays closed. tap this row for
standard press feedback and to move search into the header, open the
keyboard, and filter titles. matching title text is highlighted, and the
count shows the number of chats. swipe up to scroll the inactive row out of
view. once search is active, the cross or Esc closes the filter; a pull on
its header can close it too. search replaces the header and ellipsis;
closing restores them in both the list and chat. its close button has the
same size as the ellipsis. a pull elsewhere in a scrolled list scrolls it.
swipe up from the top to scroll toward later chats. the indicator on the
right shows the position within a long list. inactive reveal uses ordinary
list scrolling.

the iOS interface follows the Dynamic Type setting in Settings and Control
Center. the chat feed, composer, titles, and captions use the system text
sizes. chat rows and text controls give larger text extra room. changes
take effect while the app is open. at accessibility sizes, the message
bubble puts the time and delivery status below the text to leave the full
line for the message.

in a chat, the magnifying glass opens message search in the header. the
query runs as you type. the feed jumps to the message containing the first
match, and the header shows its index and the total. the outlined round
arrow buttons at the bottom right move to the previous or next match and
keep the keyboard open. tap the chat to hide the keyboard. the separate
down arrow at the bottom center jumps to the newest message and keeps the
keyboard open. the arrows, search cross, and back buttons in the chat and
Info have 44-point touch targets. the feed highlights the exact text and
emphasizes the current match. a search match keeps its highlight border
when its message has focus. Results shows snippets around the matching
text; tap one to jump to its message. a back swipe or the cross exits
search. the message field uses the same rounded border and focus ring as
search. chat focus indicators appear only during keyboard navigation. a
touch hides these indicators while retaining logical focus, the text caret,
and the draft. search matches keep their highlighting.

sheets with a Close action show a cross in the upper-right corner. the app
Settings uses grouped UIKit navigation with Back and a swipe to the
previous screen. chat Settings still opens in the center with scrolling
content and fades out to close. the Info back button completes the same
rightward slide as a back swipe. with Reduce Motion, these transitions
happen immediately.

entering a chat by touch keeps the software keyboard closed. tap the
message field to open it; keyboard navigation can focus it explicitly.

the message composer uses a visible UIKit `UITextView`; the other fields
continue through the GPUI input adapter. UIKit owns message text editing,
selection, cursor movement, marked text, undo/redo, and system edit menus.
autocorrection and spelling follow the system keyboard settings. paste
inserts plain text and retains the existing refusal of device-link codes.
the field grows from one to five lines, then scrolls. Return inserts a
line; Cmd-Return sends. the empty field's Up recalls history; while walking
history, Up and Down move between drafts. Tab and Shift-Tab leave the
native field through the chat's existing focus order. Send is a system
UIKit button with standard press feedback; it keeps the keyboard open. its
touch action belongs to the document where the press began. the button is
hidden for an empty draft and over covered or read-only chats.

Rust holds the per-chat draft and preview-send rules. an opaque document
token and replacement revision reject stale native callbacks. ordinary sync
does not replace UIKit text or selection. Send flushes composition before
reading the draft, and delayed clear acknowledgements cannot erase newer
typing. the native view is hidden over covered chats and cleared on profile
close or lock. the existing host frame/poll callbacks update its layout
without adding a timer or I/O to typing.

## chats, invitations, and settings

the Chats search row is the first list item, initially scrolled out of
view. a top-of-list pull reveals it with the chats; tapping Chats also
scrolls to it. it is a system button with press feedback, without keyboard
focus. tap it to activate the native UISearchBar in the header. native text
editing and the clear button update the shared chat-name filter. Search
opens the first result; the circular cross or Esc clears the filter and
closes the field. search replaces the whole header, including its ellipsis.
closing search restores them.


the chat-list actions include Saved messages for a profile with server
access. its first open creates the notes-to-self chat through the shared
client; the worker reply opens it in the requesting window. Saved messages
stays first in the desktop list. the iOS list groups chats by server, with
Saved messages first and newest chats next inside each server. section
titles use server aliases when set. its scroll indicator appears only while
scrolling overflowing content, then fades out. the existing history retry
in Devices uses the same phone-sized controls.

an open incoming server-access ask shows "N access request(s)" in its
chat-list preview, including after the chat was read. the normal message
preview returns after the request ends. errors from answering access asks
show only in the originating chat. Dismiss removes the latest action
notice, and a new answer clears it while the result is pending. an action
in another chat can also replace the latest notice; these are transient
results, not an error history.

Settings > Appearance offers System (default), Light, and Dark themes. the
native rows keep the previous saved selection until the serial background
writer confirms the change. a failed save shows an error. that writer also
saves iOS biometric and password-display preferences, so a concurrent
update cannot restore an older value of another field. System follows
changes to the device appearance. Light and Dark also select the native
keyboard appearance. one palette defines the text, surfaces, fields,
buttons, selection, and incoming/outgoing messages. text contrast tests
require at least 4.5:1 for normal text pairs in both palettes. the choice
is device-local in `gui.json`; for example, `"theme":"dark"` selects Dark.
existing background and chat-circle choices remain available.

message times are always visible. in Invite someone, Server access remains
selectable when unavailable, so the form can explain its reason. Create
stays off until registration and invitation credit permit the action.

Accept beside an incoming server-access ask runs the grant operation.
unknown failures now name the step: reading the request, checking the
invitation balance, preparing the grant, or creating access on the server.
known server refusals keep their specific text. the UI never shows raw
error details. the 2026-12-02 diagnostic build located the failure at the
invitation balance check. the TLS adapter rejected the valid `InviteState`
reply as `response kind mismatch`; its allowed request/reply pairs now
include that pair. chat traffic used other pairs and kept working. real TLS
regressions cover single and batched requests and reject mismatched Balance
replies. the fixed build still needs the owner's iPhone recheck.

after a grant is saved, a temporary transport failure says "Access is
pending; the app will retry automatically". the user does not need to tap
Accept again. if the answer succeeded but refreshing its view failed, the
message says that the answer was saved.

Link a device uses a native password field, including system AutoFill. when
the profile already has biometric unlock enabled, the form requests its
protected Keychain password once. Use biometrics retries a cancelled
request; manual password input remains available. the form stays open while
authorization runs, blocks duplicate requests, and shows errors inline.
closing the form or locking the profile discards a late biometric result.
this does not enable biometric password storage without consent.

UIKit retains the focused input context for smart dashes and system text
replacement. edits replace the corresponding GPUI range once; ranges use
UTF-16 units so an earlier emoji does not shift the replacement. native
composition stays separate from ordinary committed edits. native selection
is restored even when the text is unchanged. NSString reads use explicit
byte lengths so embedded NUL cannot discard later text.


message and chat-list row long presses use the same UIKit context-menu
component. a compositor snapshot retains the selected bubble's color,
shape, time, and status. UIKit lifts it from its source position and places
Copy and, when allowed, Delete for all nearby, adjusting for screen edges.
there is no separate centered text card. a tall message uses its visible
source region. deletion retains the existing confirmation. desktop and
keyboard menus retain their existing entry points. opening or closing a
message menu does not dismiss an already open keyboard or clear its draft.
UIKit owns menu layout and gestures.

tap a sender name to open a full-screen UIKit participant profile. tapping
or holding the participant row in Info opens the same screen. the system
navigation stack pushes it horizontally; Back and an interactive edge swipe
return to the source. it does not navigate to group Info first.

native grouped lists show names, alias, role, verification, access, and the
actions allowed by current permissions. Alias opens a native editing page
with immediate field focus and keyboard, standard Copy/Cut/Paste, Return,
and Save. leaving it empty removes the alias. Verify opens a native page
with Emoji, Words, Code, and They match. roles use a native selection list.
removal and owner transfer need native confirmation. unavailable access
actions show their reason. there is no chat Send button on these pages.

Rust supplies bounded in-memory snapshots and validates every action
against the bound chat and member. changing permissions refreshes actions;
chat switches, member disappearance, lock, and logout invalidate the flow.
verification confirmation requires the same current identity code. UIKit
uses the existing host poll; it does not perform network or storage work.
return preserves the source view, draft, and previous message keyboard
state. incoming messages stay unread under native participant pages and are
checked for reading when the chat becomes visible again. alias editing
opens the keyboard; viewing the profile alone does not. Dynamic Type,
Return, Esc, and system keyboard navigation use native controls. the owner
accepted the participant screen on iPhone at source `70acf8c`.

personal-chat headers and their Info menu actions open the same UIKit flow
with a direct-chat subject. Info shows the local chat name, verification,
server details, access actions, local appearance, and Delete chat. pending
chats show why verification is unavailable. changed identities retain their
warning, and confirmation requires the current code and ready setup. Chat
name focuses a native field; empty restores the default name. Appearance
uses the existing Background and Chat circle palette with Default reset.
these local controls are absent from group participant pages. deletion uses
a native confirmation with the existing leave/history semantics. source
tokens bind the selected direct chat and are consumed at entry.

group headers and Info actions also use UIKit. non-owners see the shared
group name as read-only information, without a forbidden edit action or
permission explanation. other actions follow the current role rights. Group
name keeps the phone owner gate; My name changes the name seen by all
members; clear the field and Save to remove it. the shared core orders name
changes across own devices, so a stale copied name does not return. use
current client builds for consistent display of revisioned names. the
existing local name control remains for other roles. Members opens a native
list and pushes the existing participant profile. Back returns to that
list, then to group Info. member departure returns to the nearest group
page.

group invitation pages use the existing one-time and reusable-link actions.
links default to 50 uses and 7 days, with limits of 1 to 1000 uses and 1 to
30 days. every link join needs owner or admin approval. native code pages
provide standard selection, Copy, and a QR image when encodable. revoke and
leave use native confirmation. owner leave retains the transfer-first
reason. requests keep their note and comparison code. admin switches keep
the current generation guard while the next snapshot is pending. group Info
has no appearance controls.

member, invitation, and request lists use pages of 25 rows. member sorting
is cached for the snapshot generation. numbered actions bind the painted
generation and row, rejecting a stale selection; member actions bind the
member ID. all commands recheck current state and permissions. no new poll,
worker, storage, or network path is added. lock and source restoration use
the same native session as direct Info. closing a code page hides its
completed or late result; it does not revoke an invitation already made. an
interactive swipe that is cancelled keeps the code and Copy available.

the isolated native fixture has no account or network service. run it on an
already booted simulator with
`bash apps/ios/test-participant.sh SIMULATOR-UUID`. it checks native alias
Return/Save, verification, confirmations, swipe return, large text, and
landscape via the scene geometry API. direct tests cover native name entry,
waiting verification, identity-change warnings, colors, and deletion
confirmation. hardware Escape skips sessions with a software keyboard and
remains a physical-keyboard live check.

the group-link form requests the keyboard for its first field. phone
dialogs hide the chat composer, then restore its draft. the composer keeps
its own send-code confirmation. normal message entry shows Send only for
nonblank draft text, and hides it after clearing or sending.

a held chat row keeps the original text and circle size. wide row previews
crop their trailing edge so the system can place actions nearby without
shrinking the content. the leading avatar, title, and preview stay at the
source scale. Info opens that chat's Info page. other row actions use the
existing forms over the list, without changing the selected chat or read
markers. group-owner and pending-leave guards remain; a blocked leave is
disabled and explains that ownership must be transferred. Delete chat and
Leave group still ask for confirmation. the swipe-to-trash path stays
separate.

[MessageMenu](../apps/ios/native/MessageMenu.m) copies the visible message
text or row label through the [Rust host](../apps/ios/rust/src/lib.rs). the
feed exposes current-frame hit targets, including clipping and overlay
occlusion. a selection token binds actions to one chat and message; actions
recheck the current text and deletion permission. the host's existing poll
dismisses a stale menu. background, protected-data loss, and window size
changes also dismiss it. preview objects stay in memory and are hidden on
dismissal.

run `bash apps/ios/test-message-menu.sh SIMULATOR-UUID` for the synthetic
native host's contract and long-press UI tests. it uses no real profile or
network service. this is separate from a check in the actual GPUI chat or
on a physical device.

the owner chose centered popup windows on 2026-11-28. other app-owned menus
and dialogs retain the center of the available phone area where a native
page has not replaced them. header menus now use native menus beside their
ellipsis buttons; participant and creation pages use native navigation. a
long menu scrolls its keyboard selection into view. panels cap their height
and scroll when the keyboard or landscape leaves little room. Reachability
still needs a separate check on a physically lowered screen.

the chat list uses compact title and preview line boxes with a thin
translucent separator between rows, inset to the text. a chat with no
messages shows its title without an empty preview line. row and
virtual-list heights stay aligned when system text sizes change.

hold a chat row to highlight it and open actions headed by the chat name.
one short tactile pulse marks recognition. the highlighted row has a 90 ms
lead before the menu opens; a tap or drag gives no pulse. the highlight
ends on dismissal or action. all actions except Info open the required form
or confirmation over the current screen without selecting the target chat.
cancel keeps navigation and list position. Rename edits the shared title
for an owner and the local name for another member. non-owners, including
admins with edit rights, see the shared title as read-only. legacy owner
local labels stay stored but the phone list and header show the shared
title. Delete chat and Leave group keep confirmation and the owner-transfer
restriction. dragging cancels a hold. the same actions are available from
the chat ellipsis and Shift-F10; Esc closes the native menu.

swipe a row left to reveal a red trash button while it moves. tap the
button to ask for deletion or leave without opening chat Settings. a short
or cancelled swipe closes the reveal; starting a vertical scroll in a chat
row also closes it. swipe right, tap a row, or press Esc to close it.
vertical drags keep scrolling. owner-transfer and pending-action guards
also apply to trash.

the phone group header shows only the member count; your own group name
remains in Info. tap outside a member card or press Esc to close it. the
phone card has no X. a child removal or transfer confirmation stays above
its member card.

after a direct invitation is accepted, the inviter must open and unlock the
app to complete the key exchange. either person can stay in the chat list;
selecting the chat is not required. while setup waits, the feed says
**Waiting for the other person to open the app**. phone Info shows
**Waiting for connection** and a disabled Verify button with the same
explanation. the button enables when the chat becomes ready. iOS does not
complete this exchange while the inviter's profile is locked in the
background.

verification opened from a participant card replaces that card and appears
above chat Info and Settings. Not now and Esc close only the verification
sheet. new-chat notices contain the chat label without terminal shortcut
text. these paths have automated GPUI checks; a new live-device check is
pending.

tap the circular ellipsis in Chats to open a native menu beside the button.
a private chat title is centered vertically when no subtitle or connection
message is shown. groups and connection messages keep their second line.
the chat header uses the same filled circular UIKit button and press
feedback. both are standard system UIButton controls with a filled circular
configuration and UIMenu as their primary action. UIKit owns highlighting,
menu presentation, dismissal, and restoration. there is no custom button
subclass, press animation, symbol resizing, or second menu anchor. both
buttons use accent and text colors from the shared application theme,
including during swipe navigation. **Create group** and **Invite someone**
are enabled when the profile has creation access on any server.
**Saved messages**, **Paste the code**, and **Settings** are also
available. tap outside or press Esc to close the menu. keyboard activation
uses the same menu on iOS 17.4 or later, with a native action-sheet
fallback on iOS 17.0 through 17.3.

menus stay bound to the visible header, current chat, and current
permissions. navigation, lock, changed bounds, or a hidden source dismisses
them. a delayed selection cannot act on a different chat. fractional layout
coordinates are retained when checking visible header controls, so larger
system text does not remove a fully visible menu button.

**Create group** opens a native full-screen page with a title field and a
Server row. tap the row to open a native server list with swipe back. the
edit button beside each server opens the Server page with its local alias
field and keyboard. a fixed identity area shows the saved name and full
endpoint above the scrolling form. it stays visible in portrait and
landscape while the field is edited, including when the alias is empty. the
table follows the keyboard layout guide and reveals the field when focus or
viewport size changes. aliases default to none, use up to 64 UTF-8 bytes,
and empty removes them; for example, name a server `Friends`. they stay in
this device's encrypted profile. the alias is the main label and the full
endpoint remains secondary text. unavailable servers show their reason. a
new form shows the last chosen server if it is still usable; the person can
change it. this preference is local to the encrypted profile. otherwise a
choice is required, except that one eligible server is shown automatically
when no remembered choice exists. the alias page also offers Remove server
with confirmation. removal is blocked for servers with chats, own-device
setup/sync, or a required profile access binding. the confirmation explains
that this device forgets saved access. new operations bind to the pinned
fingerprint, so a reused legacy storage slot cannot change the selected
server. server access received without a chat permits creation there. a
missing selection never falls back.

Create and software Return run the same validation. pending creation blocks
repeated submission; failure keeps the title and server. after success, the
native page offers a one-time invitation or an approval link, then Open
chat. a generated invitation shows QR, Copy, and Share. only `tnom:` and
the first 12 and last 12 payload characters separated by `...` are shown as
text. copy/share/QR retain the full code. leaving a pending creation page
cancels automatic chat opening; the eventual group remains in the list.
native pages close when the profile locks.

**Invite someone** opens a native full-screen inset-grouped page, with the
same push/pop and swipe-back navigation as chat Info. Server comes first
and opens a dedicated list with a checkmark. the selected name and full
address remain above the keyboard, in portrait and landscape. a sole
eligible server is selected visibly; several need an explicit choice. no
eligible server leaves Create disabled with a reason.

Private chat is the default kind. Server access also gives server access
and uses one invitation; its eligibility reason is shown when blocked. the
name is for the own chat list (up to 64 UTF-8 bytes); the optional
recipient note is at most 32 UTF-8 bytes. field validation and the selected
server control the same Create action for tap and Return. Tab and Shift-Tab
move between the fields; Escape has native commands, with physical-keyboard
acceptance still pending because of the simulator injection limitation.

creation shows progress and blocks duplicate submission. a failed request
shows its error beside the selected-server identity, above the form and
keyboard, without scrolling. name, note, kind, and server stay for retry.
the ready code opens the native QR/Copy/Share page; text is compact while
each operation uses the full payload. Back or lock discards presentation of
late results, and a successful job can update the chat list without opening
a chat. desktop and unsupported-native phone fallback paths keep the shared
form. the list springs back at its scroll limits. the Chats action menu
waits for a pending group creation before another action can open. after
unlocking, iOS restores the last open chat or returns to the chat list if
the list was open. **Paste the code** reads the clipboard from the action
panel. if the clipboard is empty or the code is invalid, the panel shows
the reason. a group link opens a confirmation with an optional note for the
approver. tap outside an input sheet to close it and dismiss the keyboard.
chat rows highlight while pressed.

the Chats header displays the connection state. the server of a chat is
shown in its Info when the profile is registered on that server. for an
invitation choose **Private chat** or **Server access** before making the
code. the server code also starts a private chat and uses one invitation.
the app shows when server access is unavailable.

in a group, `⋯` opens the action sheet with **Info**, then **Invite** and
**Rename**. **Info** opens the same screen as tapping the chat header.
Invite opens choices for a one-time code or a group link in a rounded
centered sheet over the chat. the invitation and device-link screens use
the system font for the code and provide Copy and a QR code. tap outside or
press Esc to close it. Rename opens a form over the current screen. the new
title appears locally once the change is saved and reaches the other
members after sync. the rename forms focus their name fields and open the
keyboard. tap a member in Info to open their details, or hold the row for
the member's context actions. use the chat menu to leave a group or delete
a private chat. after you confirm **Leave**, sending to the group pauses
until the result. on success, Info closes and Chats opens. on failure, the
group stays available and Info shows the reason. if other members remain,
the owner must give the owner role to another member first. Info explains
this next to **Leave group**. an admin can leave while the owner remains.

chat Info shows the full endpoint of its server on a separate wrapping
line. the invitation limit is below it. **Invitation limit not received**
means no successful balance response is cached; it is not a zero balance.
**No invitation access** means this profile has no registration on that
server. desktop server rows retain their compact presentation.

**Settings** in the Chats menu opens grouped native navigation. its page
Backup makes the recovery key and sends a backup file with the share sheet;
the words leave the core by a call of their own, never in the JSON of the
page. the 24 words of a lost primary go into the core by
`im_ios_settings_old_words`; their field has no autocorrection, spelling
check, or prediction, and it is empty after a leave or a move of the app to
the background. the page also has the state of a return, the row "What
happens now" with the guide, and the notes of the core. a new key that
loses chats comes only after an alert with the text of the core. Appearance
contains separate Theme and Chat background groups. System/Light/Dark
changes the interface theme; background colors tint chats only. saving or
waiting is shown once per group, never below every choice. Connection lists
only servers with subtitle statuses and names truncated at the end. the
header connection label opens this page directly; Back returns to the
source chat or list. entering through Settings keeps Back to Settings. each
server opens a grouped native page with Name, Address, and Status values
beside their labels. Reconnect is a standard blue action row without a
nested pill or overlaid busy text. the pencil next to Name edits the name
in place; Done or Return saves and Cancel discards. the separate Local name
section is absent. the edit is local to this device, with no local name by
default; an empty field restores the server name. failed saves retain the
edit. the native window applies the saved theme before pushing a Settings
page and on successful preference updates, including System inheritance.
Reconnect drops only the selected cached connection and watcher and asks
for sync; it preserves chats, access, and bridges. its correlated request
finishes after the selected server confirms the new connection or an
attempt fails. TorNotReady is retried within the normal 60-second Tor
startup budget; it is not reported as immediate success. the row shows a
native progress indicator and a footer, then keeps the outcome visible.

onion-server details include a Snowflake switch, Tor progress, and custom
bridge input directly in the Connection section. there is no Tor child
page. bridge choices apply to all onion servers on the device. direct Tor
is the default; turning Snowflake off selects direct Tor. native iOS opts
out of automatic Snowflake fallback, so an off switch stays off. desktop
and terminal automatic fallback is unchanged. for example, open Connection,
choose an onion server, and turn Snowflake on. Return in the bridge field
runs Add bridge line. the independent Tor control path remains available
while a device operation waits. internal token counts, protocol versions,
and registration details are absent from server presentation. the
code-warning switch is on by default. Notifications remains off until
explicit opt-in. each chat's **Settings** in Info can override its
background and circle colors and rename the chat. the owner edits its
shared group title; other members edit a local name and see the shared
title read-only. group owners can also set the rights of the admin role.
**Default** restores inherited colors, or theme colors in app settings.
chats choose from the least-used automatic circle colors. a color picked in
a chat's Settings takes precedence. colors apply as soon as they are
selected and save in the encrypted local profile. after unlock, the first
chat screen uses the saved colors even while the servers are unreachable.

text buttons and single-line fields use the same rounded shape. the
single-line composer and Send have the same height. the composer grows for
longer text and Send stays vertically centered. Send immediately adds the
message to the feed and clears the composer. the next message can be typed
and sent while earlier writes are pending. after a local write, the worker
starts sending without waiting for the regular sync timer. delivery updates
come before invitation balance reads. its status changes as the send
progresses. a final refusal marks the message with an error icon. if the
local outbox write fails, the error stays in the feed for the open session.
tap the caret in a focused field to open the system Paste menu when the
clipboard has text.

safe-area and keyboard bounds reduce the area available to the views.

desktop-only window controls and Open in New Window are not offered on iOS.
the desktop client retains its existing Enter-to-send behavior.

## Tor and system-camera codes

an onion server uses the same embedded Arti route as the desktop client.
plain Tor is the default. after 20 seconds without bootstrap progress, the
worker tries Snowflake. Tor settings are available before login and in
Devices: choose No bridge or Snowflake, or add an obfs4 or webtunnel line.
for example, select Snowflake before opening an onion profile. bridge
choices are kept in the encrypted profile. the phone needs no external Tor
application or child process.

IPtProxy 5.10.0 runs bridge listeners inside the app. its Swift package is
pinned to `9f533ed6a3946487941e4a4a97fbc3ff8087966b`; SwiftPM verifies the
binary archive checksum. its MIT notice is bundled in the app. Arti uses
only the selected ephemeral loopback SOCKS ports. lock and bridge
replacement stop the listeners; stale cleanup cannot stop a new lease.
IPtProxy permits one controller per process, so it is retained and reused
for the same protected state directory. another directory is refused. a
pending upstream transport dial can finish after Stop; this upstream limit
is tracked in the backlog.

the headers show Connecting while an onion connection is pending. tap the
status for Tor progress or an error. a spinner is omitted when Reduce
Motion is enabled. readiness restores the normal subtitle.

when an open profile is retained in the background, returning to the
foreground restarts the old Tor dialer without a Settings action. the
selected bridge mode stays the same. this control reaches the Tor thread
even if a stale connection is blocking the worker. repeated active-scene
notifications do not restart Tor again.

the app registers the `tnom` URL scheme. scan a current `tnom:` QR code
with Camera or Photos and open its link. cold and warm scene delivery use
the same existing code confirmation. a locked profile keeps the last
pending code in zeroized memory until unlock; a new profile prefills its
setup code. no link text is logged or saved as a pending file. a link does
not grant permission to join by itself: confirm in the app. another app can
claim a custom scheme, so the existing code checks and device comparison
words remain necessary. manual paste remains available.

the native transport tests start local listeners only; they do not prove
public Tor connectivity. run `bash apps/ios/test-tor.sh SIMULATOR-UUID` on
an existing simulator. real bridge access and a physical-camera handoff
need separate live checks.

## build and run

[run.sh](../apps/ios/run.sh) reads the bundle ID from the built app and
replaces its running process before launch. this keeps local signing
identity overrides and separate fixture IDs aligned with the installed
build. it does not remove the app container. the launcher regression is
`python3 apps/ios/tests/test_run.py`.


requires macOS, Xcode with Swift 6.3 or newer and an iOS runtime, XcodeGen,
Python 3, and Rust. Homebrew Rust needs rust-src; rustup installs the
selected target. the first build fetches the pinned backend and Cargo
dependencies.

from this worktree's root:

```sh
# Build an unsigned arm64 simulator app.
bash apps/ios/build.sh
# Install and launch in the already booted simulator.
bash apps/ios/run.sh
```

[build.sh][build-script] accepts `simulator` (default) or `device`. both
use Debug and iOS 17.0 minimum. the device target is `aarch64-apple-ios`;
the simulator target is `aarch64-apple-ios-sim`. the default Cargo output
directory is `apps/ios/rust/target`; `CARGO_TARGET_DIR` can select an
absolute shared cache. the script uses a command-local `RUSTC_BOOTSTRAP=1`
only when it must build the standard library with Homebrew Rust.

```sh
# Compile for a physical iPhone without installing or signing it.
bash apps/ios/build.sh device
# Select a specific existing simulator, instead of the default booted.
bash apps/ios/run.sh SIMULATOR-UUID
```

Xcode output is in `apps/ios/build/simulator` or `apps/ios/build/device`.
[run.sh][run-script] accepts one optional simulator ID, default `booted`,
and launches bundle `local.im.client`. it does not install on a physical
device.

for a physical phone:

1. build with `bash apps/ios/build.sh device`. the script records its Rust
   cache path in ignored `apps/ios/Local.xcconfig`.
1. open `apps/ios/Im.xcodeproj` in Xcode. add your Apple Account in Xcode
   Settings > Accounts, then select your Personal Team in the Im target's
   Signing & Capabilities tab. automatic signing is enabled.
1. choose a unique bundle identifier, for example `net.example.imtest`.
   keep it unchanged for later updates to preserve the app container.
1. connect and unlock the iPhone, trust the Mac if prompted, and enable
   Settings > Privacy & Security > Developer Mode on the phone. follow
   Apple's restart and confirmation prompts.
1. select the physical phone as the run destination and press Run. Xcode
   creates a development certificate and installs the app.
1. if iOS refuses the first launch, open Settings > General > VPN & Device
   Management, select your developer account, and trust it. launch im
   again.

on a Mac with Apple silicon, build the device Rust library first, then
select **My Mac (Designed for iPad)** in Xcode and press Run. the project
supplies the bundle build number (default `1`) and version (default
`0.1.0`). local signing settings are in `Local.xcconfig`.

an Apple Developer Program subscription is not required for Personal Team
installation. the provisioning profile expires after seven days; rebuild
and reinstall with the same team and bundle ID. do not delete an existing
app to renew its signature. see [Apple account help][team].

[build.sh][build-script] validates unsigned builds with
`CODE_SIGNING_ALLOWED=NO` on the command line. the generated IDE project
uses automatic signing. it chooses the correct Rust library for the
selected SDK from `Local.xcconfig`; do not use a simulator library for a
physical phone. regenerating the project resets signing selections made in
the IDE; put your `DEVELOPMENT_TEAM` and `PRODUCT_BUNDLE_IDENTIFIER` in the
ignored `Local.xcconfig` to keep them local across regeneration. after this
setup, keep the chosen phone's device ID as the single line of ignored
`apps/ios/Device.local`. the install scripts do not choose a device by list
order. an explicit device ID overrides this local default. real device
names, IDs, signing settings, and local absolute paths stay out of Git.

from the checkout root, use:

```sh
# Compile and sign the device app, without installing or launching it.
make ios-build
# Install that signed app, without building or launching it.
make ios-install
```

`make ios-sign` signs an existing Rust device build. for example, after
`bash apps/ios/build.sh device`, use `make ios-sign ios-install`.
`make ios-install` uses the signed Debug app under `apps/ios/build/signed`.
it checks its signature and refuses a newer unsigned device executable; run
`make ios-sign` in that case. an update keeps the app container.

[install.sh][install-script] defaults to signing and installing, with no
launch. `--prepare-only` signs without installation; `--install-only`
installs without a build. both flags default to off and are mutually
exclusive. the device argument defaults to `Device.local`; a missing or
invalid local target fails instead of guessing. examples with an explicit
placeholder device:

```sh
bash apps/ios/install.sh --prepare-only YOUR-IPHONE-UDID
bash apps/ios/install.sh --install-only YOUR-IPHONE-UDID
```

account enrollment, distribution, and App Store submission are separate.

## native boundary and backend

the native Settings migration starts with the independent
[session adapter](../crates/im-app/src/native_settings.rs). it reads the
existing session in memory and sends correlated commands to its worker; it
opens no second profile. native grouped navigation, appearance controls,
and device operations are connected; actual-host acceptance remains. the
Rust ABI bounds requests at 64 KiB and snapshots at 256 KiB. server and
transfer lists use pages of 64 with source-bound cursors. ordinary
snapshots contain no password or link code. unchanged data keeps the native
controller, edit, focus, and scroll. closing during a push invalidates the
flow at once and restores the stack after the transition. native Settings
does not acknowledge the hidden chat.

Devices uses stable leaves, registration dates, and a separate password
confirmation for removal. older records say that the registration date is
unknown. link authorization reuses the existing biometric opt-in; a refusal
does not start another prompt. an explicit retry or a profile password
continues. saved-password reads run off the UI thread and carry the flow
and form tokens. real background entry cancels a secret form and discards
its late biometric output. a temporary biometric interruption does not.
successful authorization replaces the form with a QR-first Device link
page. Copy uses the full current code, a local-only pasteboard entry, and
the code expiry. SAS buttons carry the compared request. transfer rows
identify both chat and destination device and describe computed progress;
history retry remains separate. these are presentation changes, with no
wire or stored format change.

run the profile-free Settings contract and UI tests with
`bash apps/ios/test-settings.sh SIMULATOR-UUID`. the fixture does not prove
integration with the real profile or messaging worker.

the iOS Home Screen shows Trust No One with the [Matrix icon][app-icon].
the shared first-start and password screens embed this app icon instead of
the old text in a circle.

`apps/ios/rust` is a standalone Cargo package that depends on the shared
workspace crates. desktop builds do not prepare or compile this package.
the UIKit host provides app lifecycle, geometry, the protected sandbox
path, and optional biometric Keychain access. it contains no messaging or
cryptography implementation.

[prepare.py][prepare-script] pins GPUI Mobile revision
`7548ebc4b24f00494af9976af8852c7163ded9ce`. it aligns GPUI with 0.3.11,
removes the unused vendor-only offscreen feature forwarding, and supplies
the renderer constructor's configuration argument. it connects GPUI's
virtual keyboard hooks to UIKit and uses length-aware NSString creation for
clipboard writes. camera/video modules are enabled to satisfy backend
references, but the app does not use them or request camera/microphone
permissions. for fields that still use GPUI, the native adapter replaces
its hidden UITextView when its secure-input mode changes. the backend hands
over its retained pointer and window callback link. preparation checks the
pinned input-slot declaration, initialization, and uses. text forwarding
and composition remain upstream. clearing the secure flag on the old object
alone left the password suggestion above ordinary text input in the UIKit
reproducer. repeated typing does not replace the input.

moving chat and Info surfaces cover the full window, with their contents
kept in the safe area, including when the keyboard is visible. UIKit
supplies a cached blank contour through
[ScreenMask](../apps/ios/native/ScreenMask.m). on iOS 26 and later, public
concentric-corner APIs resolve the window radius. older versions use a
safe-area estimate; that fallback is not an exact display measurement. the
contour samples a continuous CALayer at physical-pixel precision.
[the scene adapter](../crates/im-gui/src/phone_mask.rs) clips the moving
background and all child primitives to the same coverage stencil without
changing their opacity. this avoids seams between overlapping children.
preparation adds an optional scene-filter callback to the pinned backend;
the Rust bridge registers it. idle frames keep the original scene. the
adapter does not capture app content, save images, or add a timer. the
revealed list uses the sidebar palette through the home indicator area,
matching its content instead of the generic app background. plain solid
quads use their clipped geometry, so WGPU does not rasterize a full screen
for each thin contour band. quads with borders, rounded corners, or
non-solid backgrounds keep their source bounds. the exactly aligned frame
uses the physical window clip without scene replacement. paired simulator
measurements found and removed 75-157 ms GPU stalls; three corrected masked
chat entries had maximum frame times of 8.2, 7.2, and 2.8 ms. these are
simulator measurements, not device frame-rate guarantees.

the backend checkout, Cargo outputs, generated Xcode project, and app
bundles are ignored by git. no upstream input logger is installed.

## profile, biometrics, and lifecycle

the single profile is `Library/Application Support/im/default` inside the
app's sandbox. the parent directory has complete file protection and is
excluded from automatic backup. the app entitlement requests complete
protection for new files. SQLCipher and the portable password wrapper
remain the storage format; `gui.json` contains only presentation settings.

Face ID or Touch ID is optional. on the password screen, turn on
**Use Face ID or Touch ID next time**, then enter the profile password. the
Keychain account uses the stable profile name, so an app container move
does not change it. the entry is device-only, requires a device passcode,
and is bound to the current biometric set. the app saves the opt-in after
the Keychain accepts the password. each automatic or manual biometric
unlock evaluates biometrics once. the app reads the password through the
same authenticated context with interaction disabled. a refusal leaves the
profile locked and shows password entry. entering the profile password
after a refusal keeps the existing Keychain entry. the biometric attempt
starts only for the active scene with protected data available. entering
the background or losing access to protected data invalidates any
outstanding authentication context and discards its result. the
protected-data lock notification blocks profile resume and new biometric
reads until the matching availability notification. this also blocks an
active-scene callback during lock. normal foreground return still starts
automatic unlock when enabled. no Apple push credentials are needed for
local builds or password unlock.

the native host creates one UIWindow from a UIWindowScene and embeds the
GPUI view controller. the scene delegate forwards active and background
events; the app delegate retains protected-data handling. this adopts the
[scene lifecycle required by iOS 27][scene]. reconnecting the scene reuses
the same GPUI session.

the app covers its window immediately when it becomes inactive. by default,
entering background clears the visible session, cancels network waits, and
queues draft writes before the vault close. the app requires unlock on
return. a finite UIKit background task lets closure finish. the OS may
suspend it before acknowledgement; the UI stays empty until closure
completes on resume. the cover is not a guarantee against screenshots while
active, third-party keyboards, debugging, or residual toolkit allocations.

startup prepares file protection asynchronously, then creates the GPUI
controller. the scene activation state controls when rendering can start:
UIKit can call sceneDidBecomeActive while the application-wide state is
still Inactive. waiting for the latter loses this event and leaves an empty
screen. protected-data and retained-profile authentication gates remain in
force.

[the launch check](../apps/ios/test-launch.py) installs the built simulator
app in place, runs three cold launches, then returns from Settings. it
requires nonblank content across at least three screenshots spanning two
seconds, so an initial launch snapshot cannot pass on its own. it checks
actual app-region screenshot pixels with
[FirstFrame.swift](../apps/ios/tests/FirstFrame.swift), excluding the
system bars. run `python3 apps/ios/test-launch.py SIMULATOR-UUID`. default:
`--cycles 3`; example: `python3 apps/ios/test-launch.py booted --cycles 1`.
this detects a blank rendered region; it does not prove password unlock,
message delivery, or usability of every control. it leaves the final app
running and keeps its container.

## background notifications

Settings > Notifications is off by default. for example, tap Notifications,
read the explanation, and choose Enable. only then does the app request
local alert and sound permission. a device passcode must be available for
screen authentication. if permission or storage preparation fails, the
option stays off. there is no APNs registration, delivery token, relay, or
Apple push entitlement in this mode.

when on, the unlocked vault and the GUI session stay in process memory. the
UI is covered and cannot mark incoming text read while hidden. after
return, Face ID or the device passcode opens the screen. cancellation keeps
the cover with Unlock and Close profile buttons; Close profile returns to
the existing profile-password flow. this protects the screen, not the keys
in memory. it does not change the profile-password or Keychain rules for a
normal cold unlock.

outside foreground runtime, the worker pauses networking and stops its
watchers. BGAppRefreshTask resumes it in an iOS-granted window, with a
20-second local limit and cancellation on OS expiry. each request leaves
earliestBeginDate unset, so there is no app-imposed start delay. iOS still
chooses whether and when to run it; there is no fixed polling interval.
Background App Refresh must be allowed in iOS Settings; power and system
policy can further limit it. notifications do not hold the app running
indefinitely.

returning to the retained profile permits one automatic authentication
attempt per actual background cycle. refusal or cancellation keeps the
screen cover visible. tap Unlock to try again, or Close profile to use the
normal profile-unlock flow. closing the system prompt can activate the
scene again; this event does not rearm authentication. tapping Unlock while
a request is in flight does not queue another attempt. successful replies
are consumed once; backgrounding rejects late results as before.

removing the old 15-minute delay can increase the number of checks that iOS
permits and thus energy use. it does not start a polling loop. the app
requests one next task when it goes into background or a granted task
starts. the 20-second cap and cancellation remain. actual battery impact
has not been measured on a phone.

APNs is deliberately not used for these checks. the design avoids adding a
remote push service, push tokens, and push-delivery metadata to the
messenger's threat model. the existing trust in iOS for local notification
display remains. the retained-memory and file-protection trade-offs below
still apply.

a background check shows only "New messages" for newly observed unread
incoming text, with no sender, chat, message ID, or text. it uses one fixed
local notification identifier and suppresses repeated snapshots. the icon
badge shows the number of distinct unread incoming messages, excluding
saved messages, deleted messages, outgoing text, and group events. for
example, three unread incoming messages show badge 3; reading all of them
clears it. opening the app alone does not clear unread messages. the list
can retain an internal chat selection for navigation; this does not make
that chat visible or permit read markers. opening the chat explicitly
permits normal reading when its feed is at the bottom. updates run after
normal sync/read changes and during granted background checks, with no
extra network requests or timers. a closed profile keeps the last known
badge until the next unlock. enabling requests badge permission as well as
alerts and sound; existing enabled installations request these options
again on launch. the count is visible to iOS and anyone who can see the app
icon. outgoing text, saved messages, deleted text, and group event lines do
not produce an alert. notification state contains only in-memory IDs and is
not sent to Apple. no alert is produced for the initial baseline after
opening a profile. notification permission never controls ordinary sync.

enabling changes the app-support directory and existing profile files to
NSFileProtectionCompleteUntilFirstUserAuthentication, so encrypted sync
writes can finish while the phone is locked after its first unlock. vault
encryption remains; no new password or key is stored. this also weakens OS
file protection for the non-secret settings and file metadata. Disable
cancels future refresh requests, stops notification work, removes the fixed
pending/delivered alert, clears the badge, and restores complete file
protection. ordinary foreground sync continues. the next background
transition closes the profile as before.

a killed process or device restart loses the retained vault. cold
background launches never unlock a profile, display authentication, or
check messages; open and unlock the app to resume. this mode cannot promise
notifications after a force quit or timely delivery.

verification:
[native controller tests](../apps/ios/tests/background/BackgroundTests.m)
cover default-off, cold launch, authentication refusal and stale success,
expiry cancellation, close-profile fallback, recursive protection
reconciliation requests, and generic payloads. the simulator does not
report actual kernel file-protection classes; those need a physical check.
[notice policy tests](../crates/im-gui/src/model/background.rs) cover
baselines and repeated/foreground/off suppression.
[session tests](../crates/im-app/src/session.rs) cover pause without
closure. [worker tests](../crates/im-app/src/worker.rs) cover retained
vault ownership and byte-equal incoming text after resume. real background
the owner confirmed real background notification delivery and a badge
update on a locked iPhone with `b78b3a3` on 2026-12-05, without opening the
app. the reported wait was about five minutes. this proves that live case;
it does not establish a fixed interval, repeated-delivery reliability, or
battery impact. simulator controls separately show no receipt or badge
increase after a rejected task request, followed by actual TLS receipt, a
visible banner, and a system badge update when runtime is supplied.

## planned push notification boundary

owner decision on 2026-11-30: keep the message server address out of the
APNs path. notifications will use a separate relay with a different public
IP address:

```text
message server -> notification relay -> Apple APNs -> iPhone
```

this is the selected architecture, not an implemented feature. the project
has no APNs provider or push entitlements. the implemented notification
setting currently controls only
[background checks](#background-notifications). implementation requires
Apple Developer Program membership, an App ID with Push Notifications
enabled, signing with that capability, provider credentials, and deployment
of the separate relay. a third-party provider subscription is not required;
the relay can be operated by the owner.

### separation and payload

the relay is separate from message storage, encryption, sync, and delivery
receipts. the message server sends only a notification signal and the
routing data needed by the relay. this channel carries no message text,
sender or chat names, chat or message IDs, identity keys, or message-read
credentials. the relay must not need access to message logs. exact relay
routing and authorization formats still need a design; this decision does
not add a wire operation or change the protocol version.

only the relay connects to APNs. its request contains the required device
token, application topic, provider authentication, and a fixed generic
alert, "New messages". do not include the message server's IP address,
hostname, endpoint, links, or other identifying values in the APNs payload
or optional headers. do not copy internal routing data into the push.

the message server must have no direct APNs path, including retries and
fallbacks. enforce this in deployment egress rules, not only in the normal
code path. a relay failure may delay or lose an alert; it must not cause a
direct APNs connection or block message sync. the app opens normally and
syncs after unlock; a push is not proof of delivery or a replacement for
sync.

### consent and disabled state

future remote notifications are a separate opt-in, off by default. before
enabling, explain the relay and Apple metadata exposure. while off, do not
request notification permission, register with APNs, send a token to the
relay or message server, or start notification-related network work.
ordinary message sync remains independent.

disablement must stop new notification work, cancel notification retries,
and remove earlier relay registrations. the implementation design must
specify cleanup when offline and the treatment of alerts already queued
outside the app. do not claim that a local switch can retract a push
already accepted by APNs.

### metadata and trust limits

in this topology Apple receives connections from the relay address, not
directly from the message server. APNs still receives the device token,
application topic, provider identity, generic payload, and request timing.
this is protection against direct disclosure of the message server address
through push requests, not a guarantee against traffic correlation or other
ways to discover that address.

the relay is another trust boundary: it knows delivery tokens and timing,
and a direct connection from the message server exposes that server's
network address to the relay. a compromised relay can link signals and
destinations, send false alerts, or suppress alerts. it must not receive
chat content or cryptographic access to chats. retention, logs, routing
authorization, rate limits, and token revocation need an implementation
design and tests. there is no claim of anonymous or metadata-free push.

references: [APNs connections][apns-connect], [APNs requests][apns-send],
and [push capability][apns-register].

[apns-connect]: https://developer.apple.com/documentation/usernotifications/establishing-a-connection-to-apns
[apns-send]: https://developer.apple.com/documentation/usernotifications/sending-notification-requests-to-apns
[apns-register]: https://developer.apple.com/documentation/usernotifications/registering-your-app-with-apns

## native composer checks

[the native composer suite](../apps/ios/tests/composer/ComposerTests.m)
checks selection, emoji replacement, native cut/paste, undo/redo, document
reset, marked text, send ordering, privacy hiding, five-line growth, and
text size. system Send checks cover the latest text, disabled actions,
keyboard retention, and a chat change during a press.
[UI tests](../apps/ios/tests/composer/ComposerUITests.swift) exercise
actual typing, multiline Return, Send, and message menus with an open
keyboard. these use a profile-free fixture with the production native
adapter. actual-app Send checks use a separate encrypted fixture and
confirm exact local-peer delivery, retained keyboard, and portrait geometry
at normal and largest text sizes. the largest size exposes
[legacy screen layout limits](backlog.md#ios-legacy-screens-overlap-at-the-largest-accessibility-text-size);
full-app landscape geometry remains unconfirmed. Rust `native_input_` tests
cover revisions, stale edits, per-chat drafts, paste refusal, preview send,
and newer typing after send.

```sh
# Run the profile-free native composer checks on an explicit simulator.
bash apps/ios/test-composer.sh SIMULATOR-UUID
```

on 2026-12-08 the signed update was installed on iPhone without launch by
the installer. the owner tried it, reported that input is now much better,
and approved the commit. the follow-up touch-entry fix keeps the software
keyboard closed until the field is tapped.

these checks do not establish the quality of every keyboard language,
third-party keyboard, or autocorrection dictionary. record the owner's
phone check separately from fixture and build results.

## checks and known limits

the rounded-swipe checks include six scene tests and three shell geometry
tests for portrait, landscape safe areas, and a visible keyboard. the
[native mask tests](../apps/ios/tests/mask/MaskTests.m) check continuous
corner coverage, square geometry, and cache reuse. the isolated simulator
fixture uses disposable data and contrasting list/chat colors. its scene
callback, chat and Info previews, cancellation, and completion were
checked. [the pixel check](../apps/ios/tests/MaskPixels.swift) verifies
that the top and bottom moving corners reveal the underlay. a missing
background mask failed that check before the correction. light and dark
simulator appearances passed. physical-device confirmation and older-iOS
fallback confirmation remain pending. the optional `ui-probe` Cargo feature
is off by default and exposes fixture navigation only.


on 2026-11-30 the owner repeated `--` on the installed phone and still saw
`-—`. previous algorithm tests had not tested the keyboard's incoming
replacement selection. the native fixture reproduced it: a normal
UITextView made an em dash, while the production GPUI backend appended it
after a hyphen. incoming synchronization had overwritten UIKit's selection.

the corrected bridge retains a focused-field/text-fingerprint/selection
state after native commits. unchanged GPUI state leaves UIKit's replacement
selection alone. changed GPUI state is projected before native input, so a
GPUI arrow followed immediately by a native character uses the new caret.
the fingerprint stores no additional copy of the field text. five native
keyboard tests pass, including the actual software `-`, `-`, Space taps,
explicit replacement, immediate/deferred caret movement, and composition.
physical-device recheck of this correction remains pending.


the successful code-warning switch change uses the checked state only in
the GUI. terminal confirmations remain available. linked-worktree git
metadata is watched when building the GUI, so About refreshes its build ID
after a commit.

on 2026-11-28, pending-verification build `469c3bc` passed 380 GUI tests
with one ignored, GUI Clippy and simulator/device builds. both development
phones were updated in place. one launched; the other refused launch with
Locked until the owner unlocks it. a fresh signed build directory avoided
an asset-thinning signature cache defect; its strict signature check passed
before installation. the installer follow-up is in the
[backlog](backlog.md#ios-signed-build-cache-across-devices). the full
workspace and native input suite were not repeated.

on 2026-11-28, first-entry and server-details build `9990ae1` passed 379
GUI tests with one ignored, GUI Clippy, and simulator/device builds. the
same iPhone app was updated in place and launched; signature and current
build ID checks passed. the full workspace and native input suite were not
repeated. the first-entry motion and server block need owner live
confirmation.

on 2026-11-28, list-swipe and panel build `fba7dc0` passed 376 GUI tests
with one ignored, GUI Clippy, and simulator/device builds. signing,
in-place installation and launch passed. the installed package contains the
current clean build ID. the full workspace and native input suite were not
repeated. swipe feel, tactile feedback, and Reachability remain live owner
checks.

on 2026-11-28, action-context build `18f118d` passed 365 GUI library tests
and 421 app/terminal tests. simulator and device builds, signing, in-place
installation, and launch passed. physical tactile feel remains an owner
check.

on 2026-11-28, the centered-overlay and list-separation build `0a4fa50`
passed 202 GUI view tests and the simulator and physical-device builds. the
existing iPhone app was updated in place and launched. this does not mark
the lowered-screen Reachability scenario as checked. the full workspace and
native input suite were not repeated for this view-only change.

verification on 2026-11-28: the unsigned simulator build, the full
workspace test run (1646 passed, five ignored), and the focused send and
large-text regressions passed. the native ownership handoff test passed.
the native UIKit suite passed six of seven tests;
`testPasswordThenMessageAndBack` still fails on the second typing burst.
the
[input test finding](backlog.md#native-ios-input-test-loses-keyboard-focus)
remains open. no new physical-device installation or live check was made in
this run.

if a first link fails and the app is reopened, unlock resumes setup instead
of showing an empty Online client. select Link to my other device to retry
with a valid code; keep the existing profile password. setup errors now
distinguish protected-storage failures, secure-server connection failures,
server refusals, and known link-code problems. the setup form shows fixed
messages. runtime mailbox diagnostics use the request kind and the
transport error in debug tracing.

the shared session suite covers stale events, ordered lock, vault closure
during a stalled TLS handshake, and encrypted draft recovery. the GUI test
covers Keychain success and failure when enabling biometrics. GPUI tests
exercise mobile Return and Send behavior in addition to the existing macOS
suite. geometry tests cover keyboard/safe-area overlap and landscape
bounds.

the feed now requests keyboard dismissal from its container, including
empty chat space. shell tests cover the request, unchanged drafts, resumed
editing, one request for a message tap, and unchanged desktop behavior. the
owner confirmed keyboard dismissal on the updated app on 2026-11-21. draft
preservation and resumed editing are covered by the view tests; they were
not separately confirmed in that live check.

the
[keyboard integration tests](../apps/ios/tests/keyboard/KeyboardTests.swift)
link the same prepared mobile backend as the app and use a local Textarea.
UIKit labels expose the native buffer and GPUI value separately. the test
host has no profile, message service, or persistence. a normal UITextView
is the reference for system smart punctuation. XCTest `typeText` bypasses
that transformation, so the smart-dash test taps the actual screen keys.

```sh
# Run on an already booted arm64 iOS simulator, in portrait.
bash apps/ios/test-keyboard.sh SIMULATOR-UUID
```

[test-keyboard.sh](../apps/ios/test-keyboard.sh) requires an explicit
simulator ID; it does not default to a phone. it builds unsigned Debug code
for `aarch64-apple-ios-sim`. the Cargo cache defaults to
`apps/ios/rust/target`, with `CARGO_BUILD_JOBS=3`; for example,
`CARGO_BUILD_JOBS=2 bash apps/ios/test-keyboard.sh SIMULATOR-UUID` uses two
build jobs. Xcode output stays in `apps/ios/tests/keyboard/build`. these
checks cover the real keyboard/backend boundary, independently of the
native adapter host below.

the [native input tests](../apps/ios/tests/InputTests.swift) use the
production native adapter in a separate UIKit host. they have no profile,
network, or real credentials. the host substitutes the GPUI window pointer
handoff. the simulator must use English for the Passwords button assertion.
on the installed update the owner entered a password, then checked the
group composer and the new-group form. neither showed the password key icon
or keyboard flicker while typing.

```sh
# Run the native input checks on an available iOS simulator.
bash apps/ios/test-input.sh SIMULATOR-UUID
```

the [handoff regression](../apps/ios/tests/handoff/Cargo.toml) runs on
macOS with the real Objective-C runtime. it compiles the same
[ownership helper](../apps/ios/input_handoff.rs) copied into the backend.
it covers the `retain` return ABI, old and new backpointers, object
lifetimes, and repeated or null replacement requests. it caught a crash
that the UIKit host's pointer substitute could not catch.

```sh
# Check native reference ownership without building the whole client.
caffeinate -i cargo test --manifest-path apps/ios/tests/handoff/Cargo.toml
```

[test-input.sh][input-script] requires one simulator ID with no default. it
generates a separate Xcode project under `apps/ios/tests` and stores build
and test results in its ignored `build` directory. it does not build Rust
or install on a physical phone.

if Device Hub hides the keyboard, use Device > Keyboard > Toggle Software
Keyboard. a hardware-keyboard simulation can suppress UIKit display even
when the app has correctly requested it.

simulator build and end-to-end evidence are recorded after execution in the
implementation record. Personal Team signing and startup on a physical
iPhone passed; the owner confirmed Welcome, device-link code comparison,
approval on the primary, and chats on the phone. the owner also confirmed
repeat unlock through Face ID on 2026-11-21. VoiceOver, Chinese/Japanese
IME, hardware keyboards, and the complete group/device workflow matrix
remain manual checks.

the input probe found suggestion replacement and grapheme deletion
problems. this port retains that backend behavior: compound emoji may
delete in parts, and a selected suggestion may not replace the word. these
are known toolkit issues, not guarantees of native iOS editing.

## links and references

- [Apple lists and tables](https://developer.apple.com/design/human-interface-guidelines/lists-and-tables)
- [Apple buttons](https://developer.apple.com/design/human-interface-guidelines/buttons)
- [Apple list content configurations](https://developer.apple.com/documentation/uikit/uilistcontentconfiguration-c.class)
- [Apple table cell styles](https://developer.apple.com/library/archive/documentation/UserExperience/Conceptual/TableView_iPhone/TableViewStyles/TableViewCharacteristics.html)

- [2026-11-14 handover](ios-handoff-2026-11-14.md)
- [keyboard and modal findings](backlog.md#ios-keyboard-and-modal-findings)

- [feature map](features.md)
- [storage contract](storage.md)
- [threat model](threat-model.md)
- [input probe](../tools/ios-input-spike/README.md)
- [implementation record](superpowers/plans/2026-11-14-ios-client.md)
- [APNs follow-up](backlog.md#ios-push-notifications)
- [GPUI Mobile](https://github.com/longbridge/gpui-mobile)
- [Apple background tasks][bg]
- [Apple device-only Keychain protection][kc]

[app-icon]: ../apps/ios/native/Assets.xcassets/AppIcon.appiconset/AppIcon.png
[build-script]: ../apps/ios/build.sh
[run-script]: ../apps/ios/run.sh
[install-script]: ../apps/ios/install.sh
[prepare-script]: ../apps/ios/prepare.py
[input-script]: ../apps/ios/test-input.sh
[bg]: https://developer.apple.com/documentation/uikit/uiapplication
[kc]: https://developer.apple.com/documentation/security/keychain-services

[team]: https://developer.apple.com/support/compare-memberships/

[scene]: https://developer.apple.com/documentation/uikit/transitioning-to-the-uikit-scene-based-life-cycle
