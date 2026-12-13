# tnom

<!-- rumdl-disable MD033 -->
<p>
  <img src="crates/im-gui/assets/app-icon.png"
       alt="tnom logo" width="128" height="128">
</p>
<!-- rumdl-enable MD033 -->

tnom, Trust No One Messenger.

new here? read [about tnom](ABOUT.md) for a user introduction.

a private messenger in Rust, with end-to-end encryption on MLS. it has a
native macOS client (`tnom-gui`), a slash-command terminal client (`tnom`)
for macOS and Linux, and a separate log server (`tnomd`). an iPhone client
is in development. clients embed Tor for onion servers.

the first version uses one permanent identity per client profile. contacts
exchange one-time codes through another channel. direct chats use
two-member MLS groups. clients compare a shared identity code through an
independent trusted channel before marking a peer verified.

## current status

iOS Invite someone uses a full-screen native page with a separate server
list, explicit invitation kinds, inline retry, and QR/Copy/Share.

the first-start and password screens show the app icon. Saved messages has
no chat-delete or rename action; notes can still be edited or deleted.
message text uses the full bubble width; the time moves to the next row
when it would otherwise force an early text wrap.

the iOS chat list and chat header show the first connection, reconnection,
and automatic retry waits. opening a profile or returning from a network
pause shows progress before the fresh server answer. onion connections show
Tor bootstrap progress. an unavailable server does not mark chats on other
working servers as offline. the normal online indicator stays beside Chats.

all clients separate connection state from initial history transfer. the
main screen shows how many servers are connected and whether older messages
are waiting or arriving. Status lists each server and known blocking chats.
verified parts are counted without an estimated percentage; completion
appears only after the final part is checked in this session. the terminal
opens details with `/status` and retries failed history with `/history`;
the GUI opens Status from the connection and history strip.

each version of 0.1.x opens the data of each earlier 0.1.x version: the
server database and the profiles have a schema version with steps, a newer
one is refused unchanged, and `samples/` keeps data of each release that
the tests open.

a profile has no backup: if you lose all your devices, the profile and its
chats are gone. the first start of `tnom`, `tnom-gui`, and the iOS app says
so.

after joining a group, a first message can wait briefly for its write
access. it stays queued in the encrypted profile and goes out when access
arrives, also after a client restart. a reader still cannot send.

deleted messages no longer count as unread. deleting one does not mark the
other messages read; the first-unread marker skips deleted messages.

after removal from a group, Leave group in iOS Info removes the closed
chat, as the chat-list action does. confirmation is still required.

when the other person leaves a direct chat, its history becomes read-only.
an unsent draft stays available to select and copy, but cannot be edited or
sent in that chat. a new chat that is still connecting remains pending.

Tor: `tnom` and `tnom-gui` reach a server with a `.onion` address through
Tor built into the client (Arti), with optional bridges (Snowflake, obfs4,
webtunnel). the address decides the path: an onion address goes only
through Tor and never to DNS, any other address only directly; one profile
can hold both. `tnomd` has no Tor code: a standard `tor` next to it
publishes it (see "Tor: onion servers and bridges" below). the iOS
development client also embeds Arti and in-process Snowflake, obfs4, and
WebTunnel transports. iOS remains outside the 0.1 release scope. its chat
and app headers show Connecting while Tor starts. open Tor settings before
login or in Devices to choose bridges. the system camera can open a `tnom:`
invitation in the installed iOS app; review and confirm it in the existing
code form.

each own device can remove another own device of the profile, after the
password: Remove in Devices of `tnom-gui`, or `/device remove NAME` in
`tnom`. the removed device leaves the profile and each chat, and the groups
rotate their tokens, and so does the own log, so a removed device cannot
lock the others out of it. a direct chat rotates its tokens too, when a
device of the person that made it is online after the removal; a direct
chat with a person on an older app (no `direct-access-v1`) does not rotate,
so there the removed device keeps its write token. the self group refuses a
change of the name or date of a staying device. a removed device of a
member with no manage token in a group keeps its write token until an owner
rotates (see [backlog](docs/backlog.md), "device removal residuals"). a
device that a removal took from a chat by mistake shows the chat as lost,
and your main device brings it back with its history. a device shows a
notice when it cannot write to the log of your devices ("This device cannot
write to the log of your devices. Another device may have taken it. Remove
the devices that you do not trust."), and when a removal did not go through
("The removal of NAME did not go through. Try again.").

an idle client sends no request but one `watch` a minute to each server:
the server answers it when a watched log has a new record, and the client
then reads it at once. `tnomd` runs on tokio, so thousands of waiting
connections use no CPU. a server of before this change is polled each
second, as before.

the load tool `tnom-load` ([tools/load/README.md](tools/load/README.md))
runs real clients and a protocol driver against `tnomd` on one machine. run
1 (100 clients, 20 minutes, kills of the server and of clients, a cut of
the network) passed: no text lost, doubled, or out of order, and no damaged
vault. run 2 found the limit of one server process: with 1000 watching
connections, 50 appends a second have a p99 under 0.2 s, and 100 a second
do not. [docs/load.md](docs/load.md) gives the numbers, the bottlenecks,
and what is not measured yet.

the fixes that the load tests asked for are in: a group has at most 300
members, and an add that a group cannot take is refused before it goes out
("This group is full" for the joiner and the group). the ratchet tree of a
large group goes out of its welcome, sealed in a transfer log of the
server, so a join stays small (about 17 KB for 300 members with 5 devices
each). a client reaches its server again within about 6 s after the server
comes back, and `tnomd --setup` runs under a service manager with no
terminal.

the iOS client uses Rust and GPUI with native UIKit input. the old
standalone input experiment is retired; current checks use the production
backend and native test hosts described in [iOS checks](docs/ios.md). iOS
Settings > Notifications offers optional background checks, off by default.

these notifications deliberately do not use Apple's Push Notification
service (APNs). this avoids adding a remote push service, push tokens, and
push-delivery metadata to the messenger's threat model. local alerts show
only "New messages" and an unread incoming-message badge.

for example, choose Enable to allow checks when iOS gives the app runtime.
the badge also updates as messages are read. returning to the phone chat
list keeps messages in hidden chats unread. the unlocked profile stays in
memory; Face ID or the device passcode protects the returning screen.
checks stop after process termination until the next normal unlock. there
is no app-imposed start delay or fixed delivery interval. iOS chooses each
background window, limited to 20 seconds by the app. a live check confirmed
notification delivery and a badge update on a locked iPhone without
reopening the app, after about five minutes of waiting. this is an observed
wait, not a delivery guarantee. actual battery use has not been measured.
see [background notifications](docs/ios.md#background-notifications). with
notifications off, backgrounding closes the profile, cancels network waits,
and saves pending drafts.

returning to a retained profile makes one automatic screen-authentication
attempt. after refusal or cancellation, tap Unlock to try again, or Close
profile to return to normal profile unlock. dismissing the system prompt
does not start another request.

iOS starts rendering after asynchronous storage preparation as soon as its
scene becomes active. it does not wait for the later application-wide state
change. startup regression checks cover cold launches and returning from
another app in the simulator.

iOS Settings offers System (default), Light, and Dark themes. System
follows the device appearance; the explicit choices also set the keyboard
appearance. the choice is local to this device and survives restart.

open Saved messages from the iOS chat-list actions when the profile has
server access. this chat stays first, even when it is empty or older than
other chats. the same profile keeps its saved messages on its own devices.

iOS smart-dash replacement preserves the system keyboard's selection.
software-keyboard regressions check `--` followed by Space against a native
text field, and check GPUI/native cursor changes and composition. these
simulator checks do not replace the owner's phone recheck.

iOS device-link authorization offers saved-password biometrics and native
password AutoFill. the form stays open during authorization and shows
failed attempts inline. message times remain visible without hover. the
Server access invitation choice explains unavailable invitation credit.

access-answer failures name a closed request or the failed invitation step,
while keeping known server refusals. raw diagnostic errors remain private.
the TLS adapter accepts the matching invitation-balance reply. open access
requests appear in the chat-list preview until answered. an access error
belongs to its originating chat and has a Dismiss action. the phone recheck
of these changes is pending.

the moving iOS chat and Info keep the rounded display outline during
swipes, including the status and home indicator areas. the revealed chat
list keeps its own background through the home indicator area. the mask
limits solid fills to their visible area to avoid repeated full-screen GPU
work during navigation.

tap a sender name in iOS to open a full-screen UIKit participant profile.
the participant row in Info opens the same screen. Back or an interactive
swipe returns to the source. Alias, verification, and role editing use
native pages; removing a member and transferring ownership use native
confirmations. current permissions and disabled-action reasons remain. the
source chat, draft, and previous message keyboard state are retained.

tap a personal chat's header to open UIKit Info with the same push and
swipe navigation. chat name, identity verification, server access, local
colors, and chat deletion use native pages and confirmations. group
participant profiles have no appearance controls.

group headers open UIKit Info too. native pages keep the group name, your
name, members, invitations, join requests, admin rights, and Leave group.
member rows push their participant profile and return to the group.
invitation codes support selection, Copy, and QR display. group Info has no
appearance controls.

in normal phone message entry, Send appears only when the draft contains
nonblank text. phone dialogs hide the chat composer until they close.

hold a message or a chat-list row in iOS to open its native UIKit menu
beside the lifted content. the preview keeps its appearance and starts at
the message position, with placement adjusted at the screen edges. wide
chat-row previews crop their trailing edge to keep text and circles at
their normal size. Copy copies the text. Delete for all appears only when
allowed and still asks for confirmation. the menu closes when the app
becomes inactive or the selected message is no longer current.

the [iOS client](docs/ios.md) in `apps/ios/` reuses the macOS views and
core, with one-window phone navigation, safe areas, keyboard layout,
explicit Send, and background profile locking. the native host uses
UIScene, including the lifecycle required by iOS 27. build the unsigned
simulator app with `bash apps/ios/build.sh` (default: `simulator`, Debug,
arm64, iOS 17 minimum), then use `bash apps/ios/run.sh` (default device:
`booted`; it launches the bundle ID from the built app).
`bash apps/ios/build.sh device` compiles for a physical phone; signing and
installation can use a free Apple Personal Team (seven-day profile). after
setup, `bash apps/ios/install.sh YOUR-IPHONE-UDID` signs and installs the
Debug build; the device argument is required. see the iOS document for
defaults, device selection, and verification limits. the iOS launcher shows
the Matrix brushstroke icon under Trust No One. a failed first device link
resumes setup after unlock instead of opening an empty client. setup errors
distinguish local storage, server connection, server refusal, and known
device-link failures. the GUI lists chats by their newest message, with the
newest at the top and empty chats at the end. on iOS, the Chats list shows
a scroll indicator when more rows are available. tapping a chat briefly
highlights its row before the chat opens. chats slide in from the right and
back out over the list with Reduce Motion off. swipe right to close the top
sheet or return from Info to a chat and from a chat to the list. with
Reduce Motion off, Info and the chat follow the finger and reveal the
previous screen. profile biometrics start only when the app is active and
protected data is available. a protected-data lock blocks profile resume
until iOS signals that the data is available. each iOS biometric unlock
makes one request. a refusal leaves the profile locked and offers password
entry. iOS text follows the system text-size setting, including in chats.

the iOS message field uses a native UIKit editor with system selection,
Copy/Cut/Paste, undo/redo, and keyboard autocorrection according to system
settings. Rust retains per-chat drafts and the existing send checks. Return
inserts a line; Cmd-Return or Send submits the message.

opening and closing a message menu keeps an already open keyboard and the
message draft available.

iOS chat focus indicators appear for keyboard navigation and disappear
after a touch. the text caret and draft remain available.

pull down on the chat list at its top or tap Chats to reveal the list
search. use the magnifying glass inside a chat to search messages and move
between matches with the outlined round arrow buttons. the keyboard stays
open when you tap a match arrow or jump to the newest message. the message
field and search use the same rounded outline and focus ring. on iOS, a
message appears when you press Send. its status updates as it goes from the
local outbox to the server. the worker starts sync after local writes, and
you can send the next message while a write is pending. the action panel
opens in the center from `+` in Chats for groups, invitations, entering a
code, and **Settings**. tap outside the panel to close it. Settings opens
in the center and scrolls if it is too tall. it shows the app version,
device linking, and the app background color. saved colors are available on
the first chat screen after unlock, even offline. chat circles get
automatic colors and can be customized per chat. swipe the panel handle
down or tap outside to close it. the iOS Chats header displays the
connection state. chat rows keep titles and last messages together, omit an
empty preview, and use a thin inset separator. other app-owned menus and
dialogs open in the center of the available phone area, including above the
keyboard. long content scrolls within the panel. hold a chat in the iOS
list to lift the row and open native actions next to it, in the same style
as a message menu. the preview keeps its title, circle, and text at their
normal size. opening this menu does not open or mark the chat read. swipe a
row left to reveal a red trash button; tap it to ask for deletion or leave.
Rename edits the shared title for a group owner and the local name for
other members. non-owners can only read the shared title. Delete chat and
Leave group ask for confirmation. all actions except Info open directly
over the current screen. cancel keeps the selected chat and list position.
a drag scrolls without opening the menu. Shift-F10 opens the same actions
with an external keyboard. verification opens above Info and chat Settings;
the participant card closes first. Esc or Not now closes verification while
the underlying page stays open. after accepting a direct invitation, setup
waits for the other person to open the app. the chat explains this wait;
phone Info keeps Verify disabled with an explanation until the connection
is ready. new-chat notifications show the chat name; terminal keyboard
hints stay in the terminal. after unlocking, iOS returns to the list or
chat that was open before the app closed. tap the chat header to slide into
Info. the first chat opened after startup has the same slide as later
entries. chat Info shows the full server endpoint on a separate line from
the invitation limit. a missing limit is reported as not received, without
implying zero invitations. after a successful group leave, iOS returns to
Chats. sending to the group pauses while the leave is pending. when other
members remain, Info tells the owner to transfer ownership before leaving.
the ellipsis highlights while pressed and opens a centered sheet when chat
actions are available. Create group opens the keyboard. Return submits the
title and opens the new group after creation if you are still in the chat
list. if you open another chat while creation is pending, the new group
appears in the list and your current chat stays open. the chat list springs
back at its scroll limits. the native navigation bar keeps Create above the
keyboard. Invite someone opens a native page like chat Info. choose the
server first; a sole eligible server is selected visibly, while several
require a choice. Private chat is the default kind; Server access also
gives access and uses one invitation. enter a name (up to 64 UTF-8 bytes)
and an optional recipient note (up to 32 UTF-8 bytes). the fields stay on
the page after a failed request. the ready code has QR, Copy, and Share
controls. the rename forms open the keyboard for the name. **Rename** opens
over the current screen and shows the new title locally once saved. in the
`+` panel, choose **Paste the code** to use a code from the clipboard. a
group link offers an optional note before joining. on iOS, invitation and
device-link codes use the system font and can be copied or scanned as QR
codes. tap outside an input sheet to dismiss it. the password screen has a
switch for biometric unlock on future opens. open Info from the chat header
or the **Info** action in the chat sheet. tap outside a member card or
press Esc to close it. the phone group header shows the member count; your
group name is in Info. the code-warning switch confirms its state with its
check mark, without a success toast. use **Settings** there to choose chat
colors and edit the chat name. the owner edits one shared group name; other
members edit their local name and see the shared name as read-only. admin
rights controls follow role permissions. **Invite** opens a centered sheet
over the chat. tap outside to close it. phone keyboard dismissal covers
taps in empty chat space as well as messages. targeted view tests pass, and
the owner confirmed dismissal. on an external keyboard, Esc goes back one
step. in the message field, Enter inserts a line break and Cmd-Enter sends.
in text fields, use arrow keys to move the cursor and Shift to select. hold
the software keyboard space bar and slide to move the cursor. drags that
start in the message input or on a focused field's selection handles stay
with text editing. password and ordinary text use separate native input
objects across a mode change, so message input does not retain the password
suggestion. native transition and Rust ownership checks pass. the owner
confirmed password fallback without a crash. after password unlock, neither
the group composer nor the new-group form showed a key icon or flickered
while typing. the [2026-11-14 handover](docs/ios-handoff-2026-11-14.md)
records the installed build, unfinished changes, keyboard findings, and
test limits.

the [gateway design][gateways] and its [access design][gw-access] describe
independent gateways, access by invitation, per-user server limits, and
trust. all five stages, A to E, are in `master`. stage E adds the
moved-chat line, the access line, the delay of a new member
(`invite_state`), no note for a one-time group code, and `tnomd` under a
supervisor
([tnomd as a service](docs/server-service.md)).

stage A, the server: anonymous access with VOPRF tokens (RFC 9497,
[`crates/im-token`](crates/im-token/src/lib.rs)), registration by an
operator voucher (`tnomd --voucher`) or an invitation right, chat and
invitation tokens with budgets and a daily ceiling of new registrations, an
emergency key turnover (`tnomd --rotate-token-keys`), and statistics
(`tnomd --stats`).

stage B, the client side of access: a new profile starts from a voucher
code (`tnom:`, or the old `imv1:`) in the first-start form of `tnom`, as it
starts from a server code (`ims1:`) or a link code. the client library
keeps a stock of chat tokens for each gateway, refills it, and pays each
new log with a token. a profile can hold several gateways: a chat lives on
the gateway of its log, a code of another gateway adds that gateway (a chat
there needs access on that gateway), one gateway down does not stop the
others, and the gateways of a profile reach its linked devices. the client
checks the signed key list of a gateway against the pin and against the
lists that its peers tell, and stops the use of a gateway that shows other
keys to other people (`GatewayProblem::KeySplit`). when a person deletes a
chat that nobody else reads, and this device paid its log with a token, the
gateway gives the token back. a profile with an enrollment secret keeps
working on that path.

stage C, invitations: a person makes a personal invitation code with access
(`IMINV010`). it costs one invitation of the inviter and ends after 24
hours; the joiner gets the chat and a registration on the server. a group
link or a plain contact code gives the chat only, with no access. a profile
can start from a code alone: it has the gateway of the code, no secret, and
no self group, and it chats. an action that makes a log shows "You have no
access to this server. Ask a member for access." (`/contact`, `/group`, and
invitations are off with that text). a person with no access asks for it
inside any chat, group or direct; a member with access grants it, or offers
it first. the asker redeems the grant at the next sync and gets the
registration and the self group. an ask ends with a grant, a refuse, a
cancel, after 7 days, or when the asked person leaves. a voucher is an
`tnom:` code, and `tnomd --voucher N --qr` prints it as a QR code. the
protocol is version 4: a client sends `hello` and the server answers with
named features. the server database of version 3 is not kept: start a new
one. clients of version 3 cannot use a server of version 4. what waits: no
screen adds a second gateway by a voucher, shows a halted gateway or lifts
its halt (stage E). client and server accept TLS 1.3 only.
[docs/standards.md](docs/standards.md) names the standard behind each
design choice.

the group join (stage D1) has a note and a request code. a person can add a
note to `/join CODE [NOTE]` (default: none); it is a claim, not an
identity, only the readers of the join box see it, and it is gone after the
decision. both sides show a request code of 12 symbols. `/reject N` now
sends a sealed refusal, and the joiner sees "Your request to join was
refused"; an attempt that ends by its time shows "The invitation ended with
no answer". a full outbox queues no refusal (the joiner then sees the
no-answer line), and a server without the feature `answers` gets none (the
manager's chat shows the upgrade problem). when one device rejects and
another device of a manager approves the same request, the refusal wins:
the add merges, its welcome finds the slot answered, and the manager
removes the person again ("NAME was removed"). a chat record of a newer
version shows "NAME sent a message from a newer version; update the app".

the codes of stage D: each `tnom:` code (direct, group, personal
invitation, device link, voucher) is sealed in an envelope of a random salt
and a fixed size (384, 768, 1536, or 2944 bytes of inner data), so that the
text shows no kind and the size shows no kind. the envelope is no secret;
it only hides the kind. a code of the older plain form (before stage D)
reads as "This code is from an older version; ask for a new code". the
voucher form changed too: vouchers printed by an older `tnomd` do not read;
make new ones with `tnomd --voucher N --qr`. a direct code carries an
optional note of its creator, and the receiver's chat takes the note as its
label (see `/contact` below). the key list of a gateway takes a suite of 1
to 255 bytes, and an answer in a join box can hold 92160 bytes, so that the
welcome of a larger group fits. a welcome over that bound shows "This group
is too large to add a person by a link" in the chat of the manager.

a code in a message is not blocked any more (stage D): a contact code, a
group code, a personal invitation, a voucher, or a server code goes into a
chat after a warning and a second send, also when it is inside a sentence.
a device link code is still refused. the setting `code-warning` (default
on, `/set code-warning off`, or the switch in the Devices window of the
GUI) turns the warning off.

group admission follows the [group admission plan][admission]: a one-time
code admits once, each link request waits for an owner or an admin with
`invite`, and a profile has at most one chat or join attempt for a group.
retries and restarts reuse that attempt.

the stages 1 to 3c of more devices for one person are in `master`: a leaf
binds to a person with `im.device.v1`, and `/device link` (or "Devices..."
in the GUI) links a new device with a link code and a 6-digit compare. a
new profile can start from the link code alone, with no server code. the
link gives the gateways of the profile with their registration and
enrollment secrets (no chat token: each device issues its own), and a
voucher that one device redeems later reaches the others. the new device
then joins each direct chat and group, on any gateway, one by one after a
random pause. a chat that a device makes after the link reaches the other
devices; the device that made it gives the person key to the primary and
then changes its leaf key. a leave or a delete of a chat goes to all own
devices, and the confirmation says so. stage 3b keeps the own data the same
on each own device: the names that the person gives to members and to
chats, the verified marks, and the read markers (a chat read on one device
is read on the others). the open chat stays the choice of each device.
stage 3c moves the history of each chat out of the state record of the
profile into records of its own, so a long history no longer fills the
profile, and moves the whole older history of each chat to a new own device
through a transfer log of the server; the old device can go offline after
the upload. saved messages ("New" menu of `tnom-gui`, or `/saved`) keep
notes to self on each own device and move with the history. the removal of
a device is in (see above); recovery of a profile with no device left is
not.

this project is under development. the design has owner approval. encrypted
storage, real MLS persistence, the log service, and pinned TLS have
executable tests and recorded evidence.

the macOS client `tnom-gui` (GPUI) shows the same chats, with a chat list,
a feed, a composer, invitations, verification, search, deletion, and
optional Touch ID unlock. a chat menu renames, resets, and leaves a chat; a
click on a sender name opens a member menu; a date shows at the top while
the feed scrolls. its window shows the list and the chat side by side when
it is wide, and one of them when it is narrow. a chat can open in its own
window, and each function works with the keyboard alone. `tnom-gui` and
`tnom` use the same profiles, one client at a time: a lock file
`profile.lock` makes the second client say "The profile is open in another
client; close it first". the log server prints a server code (`ims1:`) that
holds the endpoint, the pin, and the enrollment secret, and both clients
accept it at first start.
[`docs/evidence/gui-manual-check.md`](docs/evidence/gui-manual-check.md)
lists the checks that need a person, a window, and a finger.

the terminal client supports slash commands, invitations, bidirectional
text, multi-line input, durable history and drafts, unread counts, search,
delivery receipts, and local identity verification. groups have up to 300
members and about 2500 devices in all (an add over a limit shows "This
group is full") with the roles owner, admin, member, and reader, one-time
codes, links that need approval, removal, leaving, local member names, own
names, aliases, and titles. each client shows a grey line for each join,
leave, removal, role, title, and admin rights change. a former member can
join again. a direct chat can be deleted; the peer then sees that the
person left. the author or a member with `delete` deletes a message for
all, and the server removes its ciphertext. members keep a hash chain over
the group log and see when the server shows them a different or incomplete
history. Up recalls sent input. the tests reach 89% of the code lines
(2026-11-21, stage D); [TESTING.md](TESTING.md) gives the kinds of tests,
how to run them, and the coverage of each crate. a terminal proof checks
real processes; it covers complete 32768-byte raw and paced messages,
verification, restart, recovery, and a group of four people with titles,
names, aliases, and deletion. each chat has its own identity and its own
log on the server. the project is not published and not ready for
production use: the open work is in [docs/backlog.md](docs/backlog.md), and
the open defects found on live devices are in [BUGS.md](BUGS.md).

on iOS, Create group opens a native full-screen page. enter a title, choose
a server, then create. the page stays open to make one-time invitations or
approval links; Open chat enters the group. the Server editor keeps the
name and full address above its scrolling form, including with the keyboard
open in portrait or landscape. the server list has an edit button for local
aliases, such as `Friends`. an alias defaults to none, accepts up to 64
UTF-8 bytes, and an empty value restores the address. it stays in this
device's encrypted profile and does not change routing. the next group form
shows the last chosen server if it is still usable. this choice stays
encrypted in this profile. the alias editor also offers Remove server, with
confirmation. removal is local and is blocked while the server has chats,
holds device setup/sync, or is needed to keep the profile usable. no remote
account is deleted. these operations identify the server by its pinned TLS
fingerprint. invitation pages show `tnom:` plus the first 12 and last 12
payload characters separated by `...`; Copy, Share, and QR use the full
code.

new chats use an explicit server choice. all servers are equal: with more
than one eligible server the GUI requires a visible choice, including an
available last choice in iOS; with one it shows that server directly. a
server invitation can enable group creation even when there is no chat on
that server yet. failed group creation keeps the title and selection. this
choice does not change a profile default or move any existing chat.

the terminal accepts `--server ID` before a new group or contact name.
`/status` shows the server IDs. the default is no explicit ID: creation
without it is allowed only with one eligible server. examples:
`/group --server 7 Team`, `/contact --server 7 Ann`, and
`/contact access --server 7 Bob | from work`.

## components and dependencies

| crate | role |
| --- | --- |
| `im-core` | encrypted profiles, identity, MLS, invitations, client API |
| `im-app` | actions, commands, state, and search, with no terminal types |
| `im-gui` | macOS GPUI client; builds only on macOS |
| `im-cli` | common options, logs, exit codes, and password input |
| `im-wire` | bounded frames, requests, replies, and capability types |
| `im-token` | one-use access tokens: VOPRF of RFC 9497, ristretto255 |
| `im-net` | TCP and pinned TLS mailbox adapter |
| `im-server` | encrypted log service and the `tnomd` executable |
| `im-tui` | terminal view and the `tnom` executable |
| `im-evidence` | integration tests across components |

the main libraries are:

- [OpenMLS] 0.9.2 for MLS, with its SQLite storage provider 0.3.0.
- [rusqlite] 0.37.0 with bundled [SQLCipher] and vendored OpenSSL.
- [rustls] 0.23 for TLS; the client pins the server certificate hash.
- [ratatui] and [crossterm] for the terminal UI.
- GPUI and gpui-component (exact versions) for `tnom-gui`.
- Argon2id for password key derivation and XChaCha20-Poly1305 for wrapping
  the random database key.

`Cargo.lock` records the exact dependency graph. SQLCipher and OpenSSL are
built from bundled sources. a separate system SQLCipher or OpenSSL
installation is not required.

## build requirements

- Rust and Cargo; the manifests declare Rust 1.91 or later. native checks
  used Rust 1.99.1. the minimum version has not been independently tested.
- a C compiler, linker, make, Perl, and pkg-config for native dependencies.
- a UTF-8 terminal.
- network access for the first Cargo dependency download.

### macOS

install the Xcode command line tools if they are missing:

```sh
xcode-select --install
```

with an existing Homebrew installation:

```sh
brew install rust pkg-config
export PATH="$(brew --prefix)/bin:$PATH"
rustc --version
cargo --version
```

the observed build platform is Apple Silicon.

for `tnom-gui` install Xcode (not only the command line tools) and the
Metal Toolchain, because GPUI builds Metal shaders:

```sh
xcodebuild -downloadComponent MetalToolchain
```

without the Metal Toolchain, no GPUI crate builds. `tnom` and `tnomd` do
not need it. on Linux, `tnom-gui` builds as a stub that prints "tnom-gui
needs macOS".

### Linux

on Debian or Ubuntu, install the native build dependencies:

```sh
sudo apt-get update
sudo apt-get install build-essential perl pkg-config
```

install a suitable Rust toolchain using the [Rust installation guide]. for
an existing rustup installation, enable the development checks:

```sh
rustup component add rustfmt clippy
```

## build and checks

run these commands from the repository root:

```sh
cargo build --locked --workspace
```

the executables are `target/debug/tnomd`, `target/debug/tnom`, and, on
macOS, `target/debug/tnom-gui`. to build optimized executables in
`target/release`:

```sh
cargo build --locked --release --workspace
```

use `--locked` to keep dependency resolution consistent with `Cargo.lock`.
after downloading the dependencies, add `--offline` to work without network
access. [Cargo build documentation] describes these options.

the full development checks are:

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
scripts/check-md.sh
```

GitHub Actions runs these checks on Linux and macOS for each push to
`master` and each pull request, and checks the dependencies with
`cargo deny` each week. no workflow publishes a program: build the programs
from the source. [TESTING.md](TESTING.md#checks-on-github) gives the jobs.
the hook against secrets in a commit needs gitleaks:

```sh
brew install gitleaks
git config core.hooksPath scripts/hooks
```

run the storage foundation separately when investigating storage changes:

```sh
cargo test --locked -p im-core --test foundation
```

some tests start local TCP listeners and need permission to bind loopback
sockets. the ignored `crash_child` test is a helper launched by the parent
crash tests; those tests exercise it with real child processes.

the optional terminal proof runner needs Python 3 and its pinned packages:

```sh
python3 -m venv .cache/pty-venv
.cache/pty-venv/bin/pip install -r scripts/requirements-pty.txt
.cache/pty-venv/bin/python scripts/prove_first_chat.py --probe-burst
```

the runner starts a real server and two clients in separate PTYs. its
report contains named checks, without raw terminal captures or generated
secrets. a complete run must end with `PASS first_chat_complete`. the burst
option also compares the complete raw-paste message at the recipient.
`--projection-self-test` runs seven terminal-model checks.

## usage

### start a local server

```sh
./target/debug/tnomd --setup
```

with no options, `tnomd` listens on `127.0.0.1:7443` and uses the profile
`~/.local/share/tnomd/default`. enter a profile password of 12 to 1024
bytes at the masked prompt. initial setup prints `Enrollment:` and then
`Server code:` to the controlling terminal. the server code is one `ims1:`
text with the endpoint, the pin, and the enrollment secret, and a QR code
of the same text follows it. give the code to each client operator through
a trusted channel; the client pastes it at first start. the code holds the
secret, so `tnomd` never writes it to standard output or a log. public
output contains `Pin:` and `Listening:`.

the code uses the listen address as the endpoint. for a listen address for
all interfaces (`0.0.0.0` or `::`), or when clients reach the server by
another name, set `--public-endpoint HOST:PORT` (env
`TNOMD_PUBLIC_ENDPOINT`).

restart with no options. the server keeps the enrollment secret in its
encrypted profile: `tnomd --show-enrollment` shows it again on the terminal
(it works while the server runs), and `--setup` on an existing profile
shows it and keeps it. `--setup` with no terminal (under a service manager)
makes the profile and serves; it does not show the secret, and it writes on
standard error:
`Profile created at PATH. The enrollment secret is not shown: no terminal. Show it with tnomd --show-enrollment on a terminal.`
only `tnomd --rotate-enrollment` makes a new secret, for example after a
leak. existing chats go on, but each client must then run `/enroll` with
the new secret before it can create a chat. the pin is the SHA-256 hash of
the server certificate in DER form, and it stays the same across restart.

### start a client

```sh
./target/debug/tnom
```

with no options, `tnom` uses the profile `~/.local/share/tnom/default`, or
`$XDG_DATA_HOME/tnom/default` when that variable is set. missing parent
directories get mode 0700. the first start opens a form that asks for a
password, and then the server code from `tnomd`. paste the `ims1:` code at
the prompt `Server, voucher, link or chat code, or host:port`; the field is
hidden while it holds a code. to type the values by hand, enter the
endpoint, the TLS pin, and the enrollment value instead.

to start with a voucher, paste a `tnom:` voucher code (from
`tnomd --voucher N`; the old `imv1:` form works too) at the same prompt.
the code holds the endpoint and the pin, so the form asks for nothing more.
the client uses the code once, and the server gives the profile a
registration and a first batch of chat tokens. the profile has no
enrollment secret.

```text
Server, voucher, link or chat code, or host:port
tnom:SU1WQ0gwMDEAFGd3LmV4YW1wbGUub3JnOjc0NDM...
```

to start with one chat and no server of your own, paste a contact code or a
group code (the `tnom:` code that a member sends) at the same prompt. the
code names the gateway, so the form asks for nothing more. the new profile
joins that chat. it has no self group and no access: it cannot make a new
contact, a group, an invitation, or a device link, and each such action
shows "You have no access to this server. Ask a member for access." the
Devices view says "Other devices need access to a server. Ask a member for
access." a voucher later gives access. the first-start form of `tnom-gui`
takes the same code in its field "Paste the server code, a voucher, or a
chat code". a voucher (`tnom:` or the old `imv1:`) starts the profile with
a registration, as in `tnom`.

```text
Server, voucher, link or chat code, or host:port
tnom:SU1JTlYwMDYB...
```

a voucher code works once, for one person. a server at its daily number of
new people refuses new codes for that day, and the same code works on the
next day. today a refused code at the first start shows the general text
"Unlock or setup failed". the form comes back with no profile data saved,
and the person can paste the code again. the exact reasons (a used code, a
damaged code, a full day) show from stage E. a refused contact or group
code is different: a damaged, an older, or a newer code shows its own
reason ("This code is from an older version; ask for a new code").

use `-p NAME` for another profile, such as a second client on one machine.
a value with `/` is a path. the name stays visible on disk, so do not use a
personal name.

### start the macOS client

```sh
cargo run -p im-gui
```

the Metal Toolchain must be installed (see build requirements). use
`-p NAME` for another profile, as in `tnom`. at the first start paste the
`Server code:` from `tnomd` in the Welcome form and choose a password. the
app then offers Touch ID: with "Use Touch ID" the app keeps the password in
the Keychain and asks for a finger at each start, and with "No" it asks for
the password. to turn Touch ID on later, switch on "Use Touch ID next time"
on the password screen and enter the password. the limit of this plan is in
the threat model.

on macOS `cargo run` starts programs through
[`scripts/sign-gui.sh`](scripts/sign-gui.sh) (see `.cargo/config.toml`).
the script puts `tnom-gui` into an app bundle next to it,
`target/debug/Trust No One.app` (keys from
[`crates/im-gui/Info.plist`](crates/im-gui/Info.plist), the icon from the
app icon), so that Cmd-Tab, the Dock, and the menu bar show "Trust No One",
and runs it from there. it signs the bundle with a local certificate "tnom
local signing", so that the Keychain sees each new build as the same app
and "Always Allow" stays. a plain start of `target/debug/tnom-gui` has no
bundle and shows "tnom-gui". the first run makes the certificate in the
login keychain, and macOS asks once to trust it for code signing.
`TNOM_NO_SIGN=1` skips the signature. other programs and tests run as is.
the threat model says what this signature permits.
[`scripts/tests/sign-gui-cleans.sh`](scripts/tests/sign-gui-cleans.sh)
checks that the script runs the program from the bundle, signs it, and
leaves no key file on disk.

`tnom` and `tnom-gui` can use the same profile, but only one at a time. the
second client shows "The profile is open in another client; close it
first". close the first client and try again. closing the window of
`tnom-gui` keeps the session and the sync running; click the Dock icon to
open the window again, and press Cmd-Q to quit. `gui.json` in the profile
directory keeps the switches `touch_id` and `show_text`, the list width,
the window place, and the last open chat.

the window shows the chat list and the open chat side by side when it is at
least the list width plus 380 pt wide. a narrower window shows one of them:
the chat has `‹` with the unread count of the other chats, and Left or Esc
goes back to the list. with no open chat, the list fills the window. drag
the list border to change its width, from 240 to 420 pt. the info panel is
a column from 1000 pt, else it covers the feed.

the info panel of a group lists the members with alias, own name, role, and
verified mark; a right click, Enter, or Shift-F10 on a member opens its
menu: Verify, Set Alias, Remove Alias, a role, and Remove. by the own
rights it also has a one-time code and a link form, the invitations with
Revoke, the join requests with Approve and Reject, the group title, the
rights of the admin role (owner), and Leave.

the chat header has the search button and `⋯`, the chat menu. the same menu
opens with a right click on a chat in the list and with Shift-F10. "Open in
New Window" moves the chat to a window of its own. a chat shows in one
window at most: a second open brings its window to the front, and a window
whose chat is gone closes.

| key | action |
| --- | --- |
| Tab, Shift-Tab | move between list, header, feed, and composer |
| Esc | close the top layer: menu, sheet, search, info; then the list |
| Left | back to the list, when the composer is empty |
| Up, Down, Home, End, Enter | in the list: move and open |
| a letter | in the list: start the chat search |
| Up, Down, Enter | in the feed: move between messages, open the menu |
| Space, Enter | in the header: open the chat menu |
| Shift-F10 | the menu of the chat or message in focus |
| Cmd-K | search the chats |
| Cmd-F | search in the chat |
| Cmd-1 to Cmd-9 | open the first nine chats |
| Ctrl-Tab, Ctrl-Shift-Tab | next and previous chat |
| Cmd-I | show or hide the info panel |
| Cmd-comma | the Status sheet |
| Cmd-W | close the window |

### start a chat

1. the first person runs `/contact NAME [| NOTE]` (example:
   `/contact Ann Lee | from the club`), presses `y` to copy the one-time
   code, and gives it to the other person through another channel. NAME is
   the local name of the chat and stays on this device. NOTE is optional;
   the other person sees it before they accept, and their chat starts with
   it as its name. `/contact` with no name shows the usage.
2. the other person runs `/join CODE`. the first Enter shows what the code
   names ("A direct chat, note: NOTE" or "Group: TITLE") and the own note;
   a second Enter of the same line joins. an edit, Esc, or a chat change
   cancels it.
3. each person runs `/verify` and compares the code through an independent
   trusted channel, then presses Enter to confirm it.
4. type a message and press Enter to send it.

A personal invitation gives a new person the chat and access to your
server. Run `/contact access NAME [| NOTE]` (example:
`/contact access Ann | from the club`, then `y`). The code works once and
ends in 24 hours. One invitation of your budget pays for it, and a profile
with no registration or no invitation left gets a text and no code ("You
have no invitations left on this server now" or "Invitations need a
registration on this server; redeem a voucher"). The new person pastes the
code into the first-start form of `tnom` or `tnom-gui`; the app registers
the profile, makes its self group, and joins the chat. If the right was
used already, the person gets the chat only and the text "This invitation
was already used; you have the chat only". In the GUI, both choices first
open the "New chat" sheet with "Chat name, only on this device" and "Note
for the receiver (optional)", both empty each time; Create is off while the
name is empty. `+ New` has two choices: "Contact code (the chat only)" and
"Invitation with access (uses 1 of N)"; the second is off, with the reason,
at 0 invitations, in the delay of an invited person, and with no
registration. The menu, the sheets, and the terminal answers name the
server ("on SERVER") where the chat or the invitation is made: your home
server.

### start a group

1. run `/group NAME` with one eligible server, or select one explicitly:
   `/group --server 7 Team`. you are the owner.
2. run `/invite` for a one-time code, or `/link` for a code that several
   people can use: `/link uses=10 days=3`. a link has 50 uses and lives 7
   days by default, and each request waits for approval.
3. each person runs `/join CODE [NOTE]`; the rest of the line after the
   code is an optional note for the approver of a group (default: none;
   example: `/join tnom:... from the choir`). a one-time code admits at
   once. for a link, the top line shows `N requests`; `/requests` lists
   them as `N. NAME  note: TEXT  code: SYMBOLS` (the waiting person sees
   the same symbols as "Your request code"), and an owner or an admin with
   `invite` decides with `/approve N` or `/reject N`. a second `/join` of
   any code of the same group opens the chat or the waiting attempt and
   sends nothing.
4. `/members` lists members with their roles. each member has a random
   local name that only your client knows; other people see other names.
5. `/role MEMBER admin` gives a role, and `/remove MEMBER` removes a
   member. a member is named by its local name or a unique prefix of it.
6. `/verify MEMBER` compares the code with one member. the panel shows 22
   emoji, 22 words, or the hexadecimal code; `h` changes the view.

a reader sees `read only` in place of the composer. the owner must give the
owner role to another member before it leaves.

### Tor: onion servers and bridges

a server with an address `NAME.onion:PORT` hides its host: the codes hold
only the onion address, and the clients reach it through Tor. Tor hides the
clients from the server too. a client starts Tor at its first connection to
an onion server; a profile with no onion server runs no Tor. the first
start takes 10 to 30 s; the bottom line of `tnom` shows "Tor: connecting
N%", then "Tor: ready", and `tnom-gui` shows the same line while it opens
the profile. while Tor is not ready, the server shows "waiting for Tor";
nothing goes to it by another path.

with no bridge (the default), Tor goes to the network directly. when it
makes no progress for 20 s, the network most likely blocks Tor: the client
then goes to the built-in Snowflake bridge by itself, and the profile keeps
it. `/tor no-snowflake` goes back to the direct path. set a bridge by hand
only to skip those 20 s, or with own lines where Snowflake is blocked too:

```sh
tnom --snowflake              # the built-in Snowflake bridge
tnom --bridges bridges.txt    # own obfs4 or webtunnel lines, one each
```

the profile keeps the choice, so the flag is needed once; `/tor` changes it
later, and `tnom-gui` has a Tor section in Devices. a bridges file has one
line each, `#` starts a comment, at most 32 lines of at most 1024 bytes:

```text
# from https://bridges.torproject.org
obfs4 192.0.2.1:443 0123...ABCD cert=... iat-mode=0
```

the bridge programs `lyrebird` and `snowflake-client` must be next to the
executable (inside the app for `tnom-gui`), or in the folder of
`TNOM_PT_DIR` (default: none). build them with Go:

```sh
scripts/build-pt.sh          # target/pt/<target>/, this machine
scripts/build-pt.sh all      # macOS arm64 and x86_64, Linux
TNOM_PT_DIR=target/pt/aarch64-apple-darwin tnom --snowflake
```

`cargo run -p im-gui` puts the programs into the app and signs them. a
server: see [tnomd as a service](docs/server-service.md), section "Tor
onion service".

### commands

| command | action |
| --- | --- |
| `/help [CMD]` | show all commands or one command |
| `/chats` | open the chat list |
| `/open NAME` | open a chat |
| `/contact [access] [--server ID] NAME [\| NOTE]` | create a code for a new direct chat named NAME; the receiver sees NOTE; `access` adds a one-time right to register on your server |
| `/join CODE [NOTE]` | accept an invitation; a note goes to the approver of a group link (a one-time code takes no note); the first Enter shows what the code names, a second Enter joins. a voucher (`tnom:` code of an operator) gives access to its server, also a new one: "A voucher for SERVER", then Enter |
| `/join tnom:... met at the club` | example: join with the note "met at the club" |
| `/verify [MEMBER]` | compare and confirm the identity code |
| `/rename [NAME]` | set the local chat name; no name resets it |
| `/search TEXT` | search in the current chat |
| `/status` | show connection, server, profile, version, and for each server its path and state and the invitations left ("via Tor" for an onion server; "waiting for Tor" while Tor is not ready; "offline" for a server that did not answer; then "N left", "0 left, next on DATE", or "0 left, you can invite from DATE" in the first days of a person who joined by an invitation) |
| `/tor` | show the state of Tor and the bridges |
| `/tor snowflake` | use the built-in Snowflake bridge |
| `/tor no-snowflake` | go from Snowflake back to no bridge (default); own bridge lines stay |
| `/tor no-bridges` | use no bridge: drop Snowflake and the own bridge lines |
| `/tor off` | does not turn Tor off: an onion server always goes through Tor, so it only says to use `/tor no-bridges` |
| `/tor bridge LINE` | add one own `obfs4` or `webtunnel` bridge line, for example `/tor bridge obfs4 192.0.2.1:443 ABCD cert=... iat-mode=0` |
| `/enroll` | enter a new enrollment secret or server code (hidden) |
| `/devices` | show the devices of this person |
| `/device link` | ask for the password, show a link code |
| `/device remove NAME` | ask for the password, remove that own device from the profile and each chat |
| `/device join CODE NAME` | link this new profile to another device |
| `/device confirm`, `/device reject` | decide a link after the compare |
| `/device history` | ask the primary again for the older messages |
| `/saved` | open saved messages: notes to self on each own device |
| `/access ask [NAME]` | ask a member (or the other person) for access to this server |
| `/access offer [NAME]` | offer a member (or the other person) access on a server of yours |
| `/access accept [NAME]`, `/access refuse [NAME]` | answer an ask or offer |
| `/access cancel` | end your open ask in this chat |
| `/set [code-warning on\|off]` | list the settings, or turn the warning before a code goes into a chat on or off (default: on) |
| `/debug` | show debug data, only with `--debug` |
| `/quit` | quit |

| `/group [--server ID] NAME` | create a group on the selected server; no ID is allowed only with one eligible server |
| `/invite` | create a one-time code for this group |
| `/link [uses=N] [days=N]` | create a link; each join needs approval |
| `/invites`, `/revoke N` | show or revoke the invitations |
| `/requests`, `/approve N`, `/reject N` | decide requests (owner, admin) |
| `/members` | show members and roles |
| `/role MEMBER ROLE` | change a role: owner, admin, member, reader |
| `/rights +RIGHT -RIGHT` | change the rights of the admin role |
| `/remove MEMBER` | remove a member |
| `/title NAME` | set the group title for all members |
| `/name [NAME]` | set or remove your own name in this group |
| `/alias MEMBER [NAME]` | set or remove a local alias for a member |
| `/leave` | leave this group, or delete this direct chat |
| `/leave here` | delete this chat on this device only, when its server does not answer; the other people do not see that you left |

Access inside a chat: a member with no access runs `/access ask fox` (in a
direct chat, `/access ask` with no name asks the other person). The asked
member sees "fox asks for access to the server in CHAT" and runs
`/access accept` (or `/access refuse`). A yes spends one invitation, and
the asker then sees "You have access to SERVER now." A member with access
can also run `/access offer fox`; the other member answers with
`/access accept`. In the GUI use "Ask for access" and "Invite to my server"
in the member menu (in the Info of a direct chat for the other person), and
the bar above the feed. The commands need a member whose app names
`access-v1`. A profile that started by enrollment has access but no
registration and no invitations: it answers "Invitations need a
registration on this server; redeem a voucher", and the GUI turns these
items off with that reason.

group commands show only in a group, and only when your role has the right.
`MEMBER` is an alias or a local name, or a unique prefix of one. an own
name never selects a member, because anyone can choose any own name; it
shows only as a grey hint after the name, with `!` when two members use the
same one. the same own name in two of your groups links them for people in
both, and the client warns about it.

a command must start the composer. an unknown command is not sent as a
message. `//text` sends text that starts with `/`. a text with line breaks
that starts with `/` is a message, so that a paste cannot run a command.
`/join` is the exception: it accepts a code with line breaks and box
characters, because a copied code can have them and must never become a
message.

a code in a message asks first. each word that starts with `tnom:` (read by
its magic, or a damaged code of 64 or more base64url characters), `imv1:`,
or `ims1:` is a code, at the start of a line, inside a sentence, or after a
quote, a bracket, a backtick, or a colon (`code:tnom:...`). Enter on such a
text shows a warning above the composer and keeps the text; a second Enter
on the same text sends it, and an edit, Esc, or a chat change cancels it. a
contact code or a group code gives "This is an invitation code. Send it to
CHAT?". a personal invitation, a voucher, or a server code gives "This code
gives access to your server. Anyone in CHAT can use it first. Send it?" (in
a group, CHAT is "the N members of CHAT"). a device link code is refused:
use it on the new device. in `/join` and in the GUI "Enter a code", a
device link code shows "This is a device link code. Use it on your new
device." a one-line command that holds a code is refused too ("A command
cannot carry a code; use /join CODE"); `/join` and `/device join` take
their code as before. in the GUI, Enter shows the sheet "Send a code?";
while the sheet is open, Enter in the field does nothing, only its Send
button sends, and Esc or Cancel closes it and keeps the text. a text with a
code is never stored as a draft or kept for Up. `/enroll` accepts a server
code only for the server of the profile.

`/set` lists the settings of the profile, one on each line
(`code-warning: on`). `/set code-warning on|off` turns the warning on or
off; the default is `on`, for example `/set code-warning off`. the profile
keeps the setting, so the terminal and the GUI of one profile share it.
with the warning off, a code goes out at the first Enter; a device link
code is still refused. in the GUI, the switch "Warn before a code goes into
a chat" is in the Devices window (app menu, Devices…).

while a search is open, Enter, Down, and Up move between matches, and a
command still runs. press Esc to close the search before you send text.

### keys

| key | action |
| --- | --- |
| Enter | send |
| Shift-Enter, Alt-Enter, Ctrl-J | new line |
| Tab | complete a command |
| Up, Down | move in a multi-line composer, then walk sent input |
| Alt-Up | select messages; Up past the oldest input also does it |
| Up, Down, Delete, Esc | in a selection: move, delete (press twice), end |
| Page Up, Page Down | scroll the message view |
| Ctrl-O | select a chat, with a name filter |
| Ctrl-F | search; Enter or Down: next match; Up: previous match |
| Ctrl-A, Ctrl-E, Ctrl-W, Ctrl-U, Ctrl-K | edit as in readline |
| Esc | close the overlay or search |
| Ctrl-C | clear the composer; quit if it is empty |
| Ctrl-Q | quit and keep the draft |

many terminals cannot send Shift-Enter as a separate key.
`tnom --check-terminal` shows what your terminal supports. Ctrl-J always
works. the Linux text console and some macOS terminals do not send Alt-Up;
there, Up past the oldest sent input starts the selection. sent input stays
in memory only, for each chat, and never holds an invitation code.

in the invitation panel, `y` copies the code with `pbcopy`, `wl-copy`,
`xclip`, or `xsel`. over SSH, or with no such program, it asks the terminal
to copy with OSC 52. a program cannot see if a terminal accepted this
request, so select the code with the mouse if a paste is empty. `/join`
removes the box characters and line breaks from such a selection.

### options

| option | program | meaning |
| --- | --- | --- |
| `-h`, `--help` | both | show help with the resolved default profile |
| `-V`, `--version` | both | show version and commit |
| `-p`, `--profile NAME-OR-PATH` | both | select a profile |
| `-v` up to `-vvv`, `-q` | both | info, debug, trace; errors only; a running `tnomd` starts at info (default), so its `-v` is debug: each connection, see "the log of the server" |
| `--log-file PATH` | both | write the log to a file, with mode 0600 |
| `--log-format text\|json` | both | select the log format |
| `--color auto\|always\|never` | both | select color use |
| `--password-fd N` | both | read the password from a descriptor |
| `--password-file PATH`, env `TNOMD_PASSWORD_FILE` | `tnomd` | read the password from a file (no default); for systemd, launchd, Docker, see [tnomd as a service](docs/server-service.md); example: `tnomd --password-file /etc/tnomd/password` |
| `--snowflake` | `tnom` | reach onion servers through the built-in Snowflake bridge; the profile keeps it (default: no bridge) |
| `--bridges FILE` | `tnom` | reach onion servers through the bridge lines of FILE (default: none); example: `tnom --bridges bridges.txt` |
| env `TNOM_PT_DIR` | `tnom`, `tnom-gui` | folder of the bridge programs (default: the folder of the executable); example: `TNOM_PT_DIR=target/pt/aarch64-apple-darwin` |
| `--completions SHELL` | both | print shell completion |
| `--man` | both | print the manual page |
| `-l`, `--listen HOST:PORT` | `tnomd` | select the listen address |
| `--public-endpoint HOST:PORT` | `tnomd` | endpoint in the server code (default: the listen address); it must have a port of 1 to 65535, else exit 64 "An endpoint must be HOST:PORT"; a `NAME.onion:PORT` must be a v3 onion address, and then `--objects-endpoint` must be an onion address too; example: `--public-endpoint NAME.onion:443` |
| `--setup` | `tnomd` | create the profile, or show the enrollment secret |
| `--show-enrollment` | `tnomd` | show the enrollment secret and exit |
| `--rotate-enrollment` | `tnomd` | make a new enrollment secret |
| `--check` | `tnomd` | validate the setup and exit |
| `--print-pin` | `tnomd` | print the TLS pin and exit |
| `--voucher N` | `tnomd` | make N voucher codes and print them |
| `--rotate-token-keys` | `tnomd` | end the token keys and old tokens |
| `--stats` | `tnomd` | print the statistics of the server and exit |
| `--chat-budget` and 7 more | `tnomd` | access settings, see below |
| `--transfer-log-bytes` and 4 more | `tnomd` | limits of large objects, see below |
| `--max-connections COUNT` | `tnomd` | most connections at one time (default 10000) |
| `--idle-timeout SECONDS` | `tnomd` | close a connection with no frame (default 120) |
| `--debug` | `tnom` | enable `/debug`; take setup values from the env |
| `--check-terminal` | `tnom` | report terminal capabilities and exit |

the environment values are `TNOM_PROFILE`, `TNOM_LOG`, `TNOMD_PROFILE`,
`TNOMD_LOG`, `TNOMD_LISTEN`, and `NO_COLOR`. under systemd, `tnomd` uses
`$STATE_DIRECTORY/profile` by default. passwords are not accepted as
arguments.

with `--debug`, a new profile takes the endpoint, the TLS pin, and the
enrollment secret from `TNOM_DEBUG_ENDPOINT`, `TNOM_DEBUG_PIN`, and
`TNOM_DEBUG_ENROLLMENT`, so a test setup needs only the password. each
value is used once; a refused value must be typed. the environment of a
process is visible to the same user, so use this only for tests:

```sh
export TNOM_DEBUG_ENDPOINT=127.0.0.1:7443
export TNOM_DEBUG_PIN="$(tnomd --print-pin)"
export TNOM_DEBUG_ENROLLMENT=...   # from tnomd --show-enrollment
tnom --debug -p test
```

`tnomd` stays in the foreground and logs to stderr. SIGTERM and SIGINT stop
it, SIGHUP opens the log file again, and SIGUSR1 writes counters to the
log. `tnom -v` needs `--log-file` on a terminal, because log lines would
damage the screen. exit codes are 64 for usage, 69 for an unavailable
service or no terminal, 70 for an internal failure, 77 for no permission,
and 78 for configuration.

logs contain operation types, sizes, durations, error codes, and hashes
with a new key for each process. they never contain message text, typed
characters, names, client server addresses, passwords, codes, tokens, or
keys. `TNOM_LOG` and `TNOMD_LOG` can enable only modules of this project,
because dependency logs at trace level can contain key material.

### access settings of the server

the server keeps the settings of access in `AccessSettings`
([`crates/im-server/src/access.rs`](crates/im-server/src/access.rs)). each
setting has a flag of `tnomd`. the settings are the same for each person.
the server reads them at start, so a change needs a restart.

| flag | default | meaning |
| --- | --- | --- |
| `--chat-budget COUNT` | 1000 | live chat budget of a registration |
| `--invite-start COUNT` | 3 | invitations at the start |
| `--invite-refill-days DAYS` | 7 | days to refill one invitation |
| `--invite-max COUNT` | 20 | most invitations a registration holds |
| `--invite-delay-days DAYS` | 7 | delay of 1st invitation (invited) |
| `--daily-registrations COUNT` | 200 | new registrations for each day |
| `--token-batch COUNT` | 50 | tokens in one batch |
| `--token-period-days DAYS` | 30 | token key period; old key: one more |

`tnomd` checks the values at start and exits with code 64 and a message if
one is wrong: each count and each period (but not the delay) must be
greater than 0, `--chat-budget` must be at least `--token-batch`, and
`--invite-start` must not be above `--invite-max`. a delay of 0 means no
delay. each flag of days takes at most 3650, and `--token-batch` takes at
most 500, so that an exchange fits into one frame.

```sh
tnomd --daily-registrations 50 --chat-budget 500 --token-batch 25 \
    --invite-start 2 --invite-refill-days 14
```

all eight flags together, each with its default value:

```sh
tnomd --chat-budget 1000 --invite-start 3 --invite-refill-days 7 \
    --invite-max 20 --invite-delay-days 7 --daily-registrations 200 \
    --token-batch 50 --token-period-days 30
```

a small gateway with a short delay and a lower maximum:

```sh
tnomd --invite-max 10 --invite-delay-days 3 --token-period-days 14
```

in a test,
`service.set_access_settings(AccessSettings { daily_registrations: 50, ..Default::default() })`
does the same.

### the log of the server

a running `tnomd` writes its info lines to stderr with no `-v`: "profile
opened: PATH", "the codes name the server ENDPOINT", "the objects endpoint
is ...", "listening on ADDRESS", "stopping". `-v` adds each connection
under a number of the process, with no address of the client:

```text
connection 17 opened
connection 17: TLS ready
connection 17: hello ok
connection 17: redeem Unauthorized
connection 17 closed: closed by the client
```

`-vv` adds trace lines; `-q` leaves only errors. a one-time command
(`--check`, `--voucher`, `--print-pin`, `--show-enrollment`, `--stats`,
`--rotate-token-keys`) shows only warnings, as before. the log holds no
address of a client, no token, and no log ID.

### connections of the server

`tnomd` runs on tokio: each connection is a task, and a connection that
waits costs no CPU. `--max-connections` (default 10000) bounds the
connections at one time; `--idle-timeout` (default 120 s) closes a
connection with no frame, and a waiting `watch` is no idle time.

```sh
tnomd --max-connections 2000 --idle-timeout 300
```

### limits of large objects and of all records

a transfer log is a one-time log for a large object, such as the history of
a person for a new own device. it drops no record: an append over a limit
gets `Quota`, and the client tries again. it goes 7 days after its
creation. a size is a whole number and `B`, `KiB`, `MiB`, or `GiB`. the
server reads them at start.

| flag | default | meaning |
| --- | --- | --- |
| `--transfer-log-bytes SIZE` | `2GiB` | most bytes of one transfer log |
| `--transfer-rate SIZE` | `64MiB` | bytes of one transfer log in each minute |
| `--total-bytes SIZE` | `8GiB` | most bytes of all records of the server |
| `--transfer-total-bytes SIZE` | `4GiB` | most bytes of all transfer logs; under `--total-bytes` |
| `--objects-endpoint HOST:PORT` | none | endpoint of large objects; none: this server |

a server on a small disk:

```sh
tnomd --transfer-log-bytes 512MiB --transfer-total-bytes 1GiB --total-bytes 2GiB
```

`--transfer-total-bytes` must be less than `--total-bytes`: the rest stays
for the chat logs, so transfers never stop the chats. a full transfer part
waits, and the client tries again later.

### vouchers and statistics of the server

`tnomd --voucher N` (1 to 10000) asks for the profile password, makes N
voucher rights, and prints N codes, one on each line. a code is `tnom:` and
a short text that holds the endpoint, the TLS pin, and the right. one code
registers one person, once. use `--public-endpoint` if the server listens
on all interfaces. the command opens the profile for writing, so stop the
server first.

```sh
$ tnomd --voucher 2 --public-endpoint gw.example.org:7443
Password:
tnom:gXq2k0b1...
tnom:Zr7Wc3Hn...
```

`--qr` (default off; it needs `--voucher`) prints a QR code below each
code, so that a phone can scan it:

```sh
tnomd --voucher 2 --qr --public-endpoint gw.example.org:7443
```

`tnomd --rotate-token-keys` (no default; needs the profile password) is the
emergency turnover: it ends the current keys of both kinds now and makes
each old token invalid at once, with `expired`. a person asks for new
tokens with `issue`, and the next request makes new keys. the command opens
the profile for writing, so stop the server first.

```sh
$ tnomd --rotate-token-keys
Password:
The token keys are ended; old tokens are invalid
```

the running server writes `stats.json` in the profile folder (mode 0600) at
start and each minute: counts for the last 30 days and the totals of live
logs and storage, with no data of a person: a row for each day (date,
registrations, tokens issued, spent, and exchanged, refunds, refusals, new
logs, and appended records), and the totals of live logs (chat logs and
transfer logs), stored records, and logs used (read or written) in 7 and 30
days. the server cannot tell a message from a receipt or a group event, so
it counts records. `tnomd --stats` prints it and needs no password.
exchanged tokens have their own column and are not in the spent columns.

```sh
$ tnomd --stats
date        registrations  issued chat  issued invite  spent chat  spent invite  exchanged  refunds  refusals  new logs  appends
2026-11-12              4          260             40         198            31          1        0         0         9      812
2026-11-13             12          640            120         455            88          3        1         0        21     2310

live logs: 212
chat logs (chats, own device logs, saved messages): 190
transfer logs: 22
records (messages, receipts, group events): 18430
logs used (read or written): 87 in 7 days, 141 in 30 days
storage: 41.5 MiB of 8192 MiB (0.5 %)
written: 2026-11-13 10:42 UTC
```

if the file does not exist yet, the command says so and exits with 78. the
server logs a warning when the daily ceiling is reached (once for each
day), when it is reached on 3 days in a row, and when storage is over 90 %
of the total limit.

## storage and security scope

client and server profiles use a password-wrapped random database key.
SQLCipher stores application and MLS state in the same database and
transaction. no Apple key-storage service is required. `key.bin` contains
the encrypted key wrapper; `vault.db` and its journal hold encrypted data.
stop all processes that use a profile before copying the entire profile for
backup.

the vault is the only store for user names, chat names, messages, drafts,
read markers, and server addresses. two names stay visible on disk. the
profile directory name is visible, because the program must find a profile
before it can unlock it, so do not use a personal name with `-p`. a log
file is readable, so it exists only after `--log-file` and contains no user
data.

the requirement is that application secrets and message content do not
reach disk in plaintext. the foundation tests scan real profile files and
exercise process crashes. they do not prove protection against all OS
dumps, terminal recordings, hibernation, or hostile profile rollback.

each chat has its own identity and its own log on the server, so members of
one chat cannot recognize a person in another chat. the server can see that
one network address reads several logs. profiles and codes of the earlier
format do not open. the server database of protocol version 3 is not kept
and not migrated.

the current resource limits include 128 chats and 1000 waiting outgoing
records. a contact code lives 24 hours. the server keeps records for 14
days and at most 64 MiB for each log.

the service can observe log traffic and standard MLS header metadata.
peer-code comparison checks identity binding; it is not a guarantee that no
interception or endpoint compromise has occurred. see the threat model and
evidence reports for the exact scope.

## license

original project work is available under the [MIT license](LICENSE). keep
its copyright and permission notice when distributing copies or substantial
portions. dependencies and third-party assets retain their own licenses;
see [distribution licensing](docs/licensing.md).

## contribution rules

use English with simple technical wording. keep source and Markdown lines
at most 75 characters long. comment blocks normally have at most three
lines; rare comments directly before a function may have up to ten. update
this README when a significant change affects it. follow the repository
instructions for checks and commit messages.

to find the code of a task, start with the [feature map](docs/features.md)
(each feature, its code, and its tests) and the
[code map](docs/code-map.md) (each module in one line).
[AGENTS.md](AGENTS.md) holds the rules for AI agents and for each
contributor: tests, documentation, navigation, and git.

## links and references

- [about tnom](ABOUT.md)
- [testing](TESTING.md)
- [feature map](docs/features.md)
- [code map](docs/code-map.md)
- [plans and designs](docs/superpowers/README.md)
- [backlog](docs/backlog.md)
- [open defects](BUGS.md)
- [group admission plan][admission]
- [project overview](PROJECT.md)
- [repository instructions](AGENTS.md)
- [coding style](docs/rules/code.md)
- [Markdown rules](docs/rules/markdown.md)
- [approved first-chat design][design]
- [console interface design][console]
- [terminal library decision](docs/adr/0003-terminal-library.md)
- [identity and log for each chat][adr4]
- [groups design][groups]
- [console interface evidence](docs/evidence/04-console-ui.md)
- [implementation plan][plan]
- [protocol](docs/protocol.md)
- [table of the codes](docs/protocol.md#codes)
- [storage](docs/storage.md)
- [threat model](docs/threat-model.md)
- [standards](docs/standards.md)
- [design evidence](docs/evidence/01-design.md)
- [storage evidence](docs/evidence/02-storage.md)
- [service evidence](docs/evidence/service.md)
- [client evidence](docs/evidence/client.md)
- [terminal and platform evidence](docs/evidence/03-first-chat.md)
- [independent review and fixes](docs/evidence/review.md)
- [execution decisions and limits](docs/evidence/decisions.md)
- [OpenMLS]
- [SQLCipher]
- [rusqlite]
- [rustls]
- [ratatui]
- [crossterm]
- [Rust installation guide]
- [Cargo build documentation]

[admission]: docs/superpowers/plans/2026-11-08-group-admission.md
[design]: docs/superpowers/specs/2026-10-30-first-chat-design.md
[gateways]: docs/superpowers/specs/2026-11-13-gateways-design.md
[gw-access]: docs/superpowers/specs/2026-11-13-gateways-access-design.md
[plan]: docs/superpowers/plans/2026-10-30-first-chat.md
[console]: docs/superpowers/specs/2026-10-31-console-ui-design.md
[groups]: docs/superpowers/specs/2026-11-03-groups-design.md
[adr4]: docs/adr/0004-identity-and-log-for-each-chat.md
[OpenMLS]: https://openmls.tech/
[SQLCipher]: https://www.zetetic.net/sqlcipher/
[rusqlite]: https://github.com/rusqlite/rusqlite
[rustls]: https://rustls.dev/
[ratatui]: https://ratatui.rs/
[crossterm]: https://github.com/crossterm-rs/crossterm
[Rust installation guide]: https://rust-lang.org/tools/install/
[Cargo build documentation]:
  https://doc.rust-lang.org/cargo/commands/cargo-build.html
