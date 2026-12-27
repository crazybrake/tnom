# usage

this document is the reference of tnom: what each program does, how to
start it, and each command, key, option, and server setting. the
[README](../README.md) gives a short start and the main principles;
[about tnom](../ABOUT.md) is for the people who use the apps. the
[feature map](features.md) gives the code and the tests of each feature.

## data of a profile

each version of 0.1.x opens the data of each earlier 0.1.x version: the
server database and the profiles have a schema version with steps, a newer
one is refused unchanged, and `samples/` keeps data of each release that
the tests open.

make a [backup](#backup-and-restore): with no backup, a lost last device is
a lost profile. the first start of `tnom`, `tnom-gui`, and the iOS app says
so. a copy of a phone in iCloud or in Finder holds no tnom profile.

## start the programs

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

`--setup` makes the profile in a new directory or in an empty one. a
directory that holds other files is refused, and nothing in it changes.
when a profile cannot open, the error names the cause.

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
[`scripts/sign-gui.sh`](../scripts/sign-gui.sh) (see `.cargo/config.toml`).
the script puts `tnom-gui` into an app bundle next to it,
`target/debug/Trust No One.app` (keys from
[`crates/im-gui/Info.plist`](../crates/im-gui/Info.plist), the icon from
the app icon), so that Cmd-Tab, the Dock, and the menu bar show "Trust No
One", and runs it from there. it signs the bundle with a local certificate
"tnom local signing", so that the Keychain sees each new build as the same
app and "Always Allow" stays. a plain start of `target/debug/tnom-gui` has
no bundle and shows "tnom-gui". the first run makes the certificate in the
login keychain, and macOS asks once to trust it for code signing.
`TNOM_NO_SIGN=1` skips the signature. other programs and tests run as is.
the threat model says what this signature permits.
[`scripts/tests/sign-gui-cleans.sh`](../scripts/tests/sign-gui-cleans.sh)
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
a column from 1000 pt, else it covers the feed. a column closes when the
window gets too narrow for it, so the chat stays in view; Cmd-I opens the
panel again.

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
| Enter | in a sheet with only a Close button: close it; it answers no question of a sheet, and the message field behind a sheet gets no key |
| Left | back to the list, when the composer is empty |
| Up, Down, Home, End, Enter | in the list: move and open |
| a letter | in the list: start the chat search |
| Up, Down, Enter | in the feed: move between messages, open the menu |
| Space, Enter | in the header: open the chat menu |
| Shift-F10 | the menu of the chat or message in focus |
| Cmd-K | search the chats |
| Cmd-F | search in the chat |
| Cmd-1 to Cmd-9 | open the first nine chats; not while a sheet is open |
| Ctrl-Tab, Ctrl-Shift-Tab | next and previous chat; not while a sheet is open |
| Cmd-I | show or hide the info panel |
| Cmd-comma | the Status sheet |
| Cmd-W | close the window |

on iOS, Send appears beside a nonempty message field as a system button
with standard press feedback. it sends the current draft and keeps the
keyboard open. Return inserts a line; Cmd-Return sends.

## connection and history status

iOS Invite someone uses a full-screen native page with a separate server
list, explicit invitation kinds, inline retry, and QR/Copy/Share. the
compact code summary is above the QR; Copy and Share retain the full value.

the first-start and password screens show the app icon. Saved messages has
no chat-delete or rename action; notes can still be edited or deleted. on
iOS, a note uses Delete, and confirmation explains removal on your own
devices. group Info shows the shared name as plain information to
non-owners and omits actions their role cannot perform. message text uses
the full bubble width; the time moves to the next row when it would
otherwise force an early text wrap.

the iOS headers show `Connecting…` while connection is pending, including
Tor startup and automatic retries. the label stays in the existing header
space and opens Status when tapped. the normal online indicator stays
beside Chats. the chat subtitle uses only that chat's server, so a failure
on another server does not make a working chat look offline.

all clients separate connection state from initial history transfer.
initial history remains visible when waiting or arriving. Status lists each
server and known blocking chats. verified parts are counted without an
estimated percentage; completion appears only after the final part is
checked in this session. the terminal opens details with `/status` and
retries failed history with `/history`. the desktop GUI opens Status from
the connection and history strip; iOS opens it from the header status and
omits the permanent connected-server count.

## chats and groups

when the other person leaves a direct chat, its history becomes read-only.
an unsent draft stays available to select and copy, but cannot be edited or
sent in that chat. a new chat that is still connecting remains pending.

deleted messages do not count as unread. deleting one does not mark the
other messages read; the first-unread marker skips deleted messages.

after joining a group, a first message can wait briefly for its write
access. it stays queued in the encrypted profile and goes out when access
arrives, also after a client restart. a reader still cannot send.

the group join has a note and a request code. a person can add a note to
`/join CODE [NOTE]` (default: none); it is a claim, not an identity, only
the readers of the join box see it, and it is gone after the decision. both
sides show a request code of 12 symbols. `/reject N` now sends a sealed
refusal, and the joiner sees "Your request to join was refused"; an attempt
that ends by its time shows "The invitation ended with no answer". a full
outbox queues no refusal (the joiner then sees the no-answer line), and a
server without the feature `answers` gets none (the manager's chat shows
the upgrade problem). when one device rejects and another device of a
manager approves the same request, the refusal wins: the add merges, its
welcome finds the slot answered, and the manager removes the person again
("NAME was removed"). a chat record of a newer version shows "NAME sent a
message from a newer version; update the app".

group admission follows the [group admission plan][admission]: a one-time
code admits once, each link request waits for an owner or an admin with
`invite`, and a profile has at most one chat or join attempt for a group.
retries and restarts reuse that attempt.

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

### start a chat

1. the first person runs `/contact NAME [| NOTE]` (example:
   `/contact Ann Lee | from the club`), presses `y` to copy the one-time
   code, and gives it to the other person through another channel. NAME is
   the local name of the chat and stays on this device. NOTE is optional;
   the other person sees it before they accept, and their chat starts with
   it as its name. a name and a note have at most 64 bytes (64 Latin or 32
   Cyrillic letters); the fields of the macOS and iOS clients take no more,
   and a longer paste is cut; the terminal says how long the text is.
   `/contact` with no name shows the usage.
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
   code is an optional note for the approver of a group (at most 64 bytes;
   default: none; example: `/join tnom:... from the choir`). a one-time
   code admits at once. for a link, the top line shows `N requests`;
   `/requests` lists them as `N. NAME  note: TEXT  code: SYMBOLS` (the
   waiting person sees the same symbols as "Your request code"), and an
   owner or an admin with `invite` decides with `/approve N` or
   `/reject N`. a second `/join` of any code of the same group opens the
   chat or the waiting attempt and sends nothing.
4. `/members` lists members with their roles. each member has a random
   local name that only your client knows; other people see other names.
5. `/role MEMBER admin` gives a role, and `/remove MEMBER` removes a
   member. a member is named by its local name or a unique prefix of it.
6. `/verify MEMBER` compares the code with one member. the panel shows 22
   emoji, 22 words, or the hexadecimal code; `h` changes the view.

a reader sees `read only` in place of the composer. the owner must give the
owner role to another member before it leaves.

## servers and access

the [gateway design][gateways] and its [access design][gw-access] describe
independent gateways, access by invitation, per-user server limits, and
trust. all five stages, A to E, are in `master`. stage E adds the
moved-chat line, the access line, the delay of a new member
(`invite_state`), no note for a one-time group code, and `tnomd` under a
supervisor
([tnomd as a service](server-service.md)).

the server gives anonymous access with VOPRF tokens (RFC 9497,
[`crates/im-token`](../crates/im-token/src/lib.rs)), registration by an
operator voucher (`tnomd --voucher`) or an invitation right, chat and
invitation tokens with budgets and a daily ceiling of new registrations, an
emergency key turnover (`tnomd --rotate-token-keys`), and statistics
(`tnomd --stats`).

a new profile starts from a voucher code (`tnom:`, or the old `imv1:`) in
the first-start form of `tnom`, as it starts from a server code (`ims1:`)
or a link code. the client library keeps a stock of chat tokens for each
gateway, refills it, and pays each new log with a token. a profile can hold
several gateways: a chat lives on the gateway of its log, a code of another
gateway adds that gateway (a chat there needs access on that gateway), one
gateway down does not stop the others, and the gateways of a profile reach
its linked devices. the client checks the signed key list of a gateway
against the pin and against the lists that its peers tell, and stops the
use of a gateway that shows other keys to other people
(`GatewayProblem::KeySplit`). when a person deletes a chat that nobody else
reads, and this device paid its log with a token, the gateway gives the
token back. a profile with an enrollment secret keeps working on that path.

a person makes a personal invitation code with access (`IMINV010`). it
costs one invitation of the inviter and ends after 24 hours; the joiner
gets the chat and a registration on the server. a group link or a plain
contact code gives the chat only, with no access. a profile can start from
a code alone: it has the gateway of the code, no secret, and no self group,
and it chats. an action that makes a log shows "You have no access to this
server. Ask a member for access." (`/contact`, `/group`, and invitations
are off with that text). a person with no access asks for it inside any
chat, group or direct; a member with access grants it, or offers it first.
the asker redeems the grant at the next sync and gets the registration and
the self group. an ask ends with a grant, a refuse, a cancel, after 7 days,
or when the asked person leaves. a voucher is an `tnom:` code, and
`tnomd --voucher N --qr` prints it as a QR code. the protocol is version 4:
a client sends `hello` and the server answers with named features. the
server database of version 3 is not kept: start a new one. clients of
version 3 cannot use a server of version 4. what waits: no screen adds a
second gateway by a voucher, shows a halted gateway or lifts its halt
(stage E). client and server accept TLS 1.3 only.
[docs/standards.md](standards.md) names the standard behind each design
choice.

each `tnom:` code (direct, group, personal invitation, device link,
voucher) is sealed in an envelope of a random salt and a fixed size (384,
768, 1536, or 2944 bytes of inner data), so that the text shows no kind and
the size shows no kind. the envelope is no secret; it only hides the kind.
a code of the older plain form (before stage D) reads as "This code is from
an older version; ask for a new code". the voucher form changed too:
vouchers printed by an older `tnomd` do not read; make new ones with
`tnomd --voucher N --qr`. a direct code carries an optional note of its
creator, and the receiver's chat takes the note as its label (see
`/contact` below). the key list of a gateway takes a suite of 1 to 255
bytes, and an answer in a join box can hold 92160 bytes, so that the
welcome of a larger group fits. a welcome over that bound shows "This group
is too large to add a person by a link" in the chat of the manager.

a code in a message is allowed: a contact code, a group code, a personal
invitation, a voucher, or a server code goes into a chat after a warning
and a second send, also when it is inside a sentence. a device link code is
still refused. the setting `code-warning` (default on,
`/set code-warning off`, or the switch in the Settings window of the GUI)
turns the warning off.

## own devices

the iOS native Settings migration keeps the existing device operations and
password/biometric policy. native Appearance, Connection, and Devices are
connected; final integration checks remain. it adds no command or option.

a leaf binds to a person with `im.device.v1`, and `/device link` (or
"Settings…" in the app menu of the GUI) links a new device with a link code
and a 6-digit compare. a new profile can start from the link code alone,
with no server code. the link gives the gateways of the profile with their
registration and enrollment secrets (no chat token: each device issues its
own), and a voucher that one device redeems later reaches the others. the
new device then joins each direct chat and group, on any gateway, one by
one after a random pause. a chat that a device makes after the link reaches
the other devices; the device that made it gives the person key to the
primary and then changes its leaf key. a leave or a delete of a chat goes
to all own devices, and the confirmation says so. the client keeps the own
data the same on each own device: the names that the person gives to
members and to chats, the verified marks, and the read markers (a chat read
on one device is read on the others). the open chat stays the choice of
each device. the history of each chat is in records of its own, out of the
state record of the profile, so a long history does not fill the profile.
the client moves the whole older history of each chat to a new own device
through a transfer log of the server; the old device can go offline after
the upload. saved messages ("New" menu of `tnom-gui`, or `/saved`) keep
notes to self on each own device and move with the history. the removal of
a device is in (see above). with no device left, a
[backup](#backup-and-restore) gives the history, and the client comes back
into the chats.

each own device can remove another own device of the profile, after the
password: Remove in Settings of `tnom-gui`, or `/device remove NAME` in
`tnom`. the removed device leaves the profile and each chat, and the groups
rotate their tokens, and so does the own log, so a removed device cannot
lock the others out of it. a direct chat rotates its tokens too, when a
device of the person that made it is online after the removal; a direct
chat with a person on an older app (no `direct-access-v1`) does not rotate,
so there the removed device keeps its write token. the self group refuses a
change of the name or date of a staying device. a removed device of a
member with no manage token in a group keeps its write token until an owner
rotates (see [backlog](backlog.md), "device removal residuals"). a device
that a removal took from a chat by mistake shows the chat as lost, and your
main device brings it back with its history. a device shows a notice when
it cannot write to the log of your devices ("This device cannot write to
the log of your devices. Another device may have taken it. Remove the
devices that you do not trust."), and when a removal did not go through
("The removal of NAME did not go through. Try again.").

## iOS Settings

open Chats > ellipsis > Settings. Appearance has separate Theme and Chat
background groups. Theme offers System (default), Light, and Dark. for
example, choose Dark and wait for Saving appearance to end. the choice is
saved on this device. a failed save keeps the earlier choice and shows an
error. Chat background starts at Default; the existing eight named colors
remain available. they tint chats, not native menus. waiting or saving
appears once in the matching group footer, not below every choice.

Connection lists only servers, with a short status below each name.
transport waits are independent: a direct server can show Connected while
an onion server shows Waiting for Tor. Connected needs an actual reply from
that server; old confirmation is discarded after a network pause. long
names end with an ellipsis. the header connection label opens this page
directly; Back returns to the chat or chat list. entry through Settings
keeps Back to Settings. select a server to see its name, address, and
status as standard label/value rows. changing status text or system text
size recalculates row height; ordinary text wraps at words. Reconnect is a
separate blue native action row, with no nested button or busy-state
overlay. it resets only that server's cached connection and watcher, then
requests sync; it keeps access, chats, and bridge choices. for example,
open Connection, choose an unavailable server, and tap Reconnect.

onion-server details show a Snowflake switch, Tor progress, and custom
bridge input on the same page. there is no separate Tor settings page.
bridge choices apply to all onion servers on this device. direct Tor is the
default. turning Snowflake off selects direct Tor and native iOS does not
automatically re-enable Snowflake. desktop and terminal fallback is
unchanged. for example, choose an onion server and enable Snowflake, or
enter an obfs4 or webtunnel line and press Return or Add bridge line.
bridge choices can restart Tor while the shared worker waits.

Reconnect shows a native activity indicator and Reconnecting footer until
the selected server confirms the new connection or the operation reports a
failure. its result remains visible. a temporary TorNotReady does not end
the request before the normal 60-second Tor startup budget; normal network
deadlines still bound each attempt. moving to the background ends the
visible request as paused. normal recovery needs no Settings action.

the pencil beside Name starts editing in the same Server section. Done or
Return saves; Cancel discards the edit. saving keeps its input and shows an
error on failure. the name is only on this device. by default no local name
is set; an empty field restores the server name. no separate Local name
section is shown. internal token counts and protocol versions are not
shown. native Settings pages apply the saved System (default), Light, or
Dark choice before navigation and after a successful theme save.

Warn before a code goes into a chat is on by default. Notifications is off
by default; opening Settings does not ask for permission or start delivery.
open Notifications explicitly to use its existing opt-in flow.

Devices shows this device, the primary device, and registration dates. an
unknown date is shown as unknown. removal shows the chosen identity again
and requires the profile password. for example, choose Remove Phone, check
its date and ID, then enter the password and press Return. Add a device
uses the existing biometric opt-in or the profile password. after success,
Device link opens with the QR visible. Copy full link code copies the
current code until it expires. compare the SAS on both devices before
choosing They match. an empty profile also offers Link to my other device;
enter its code and a device name, then press Return. transfer rows name the
destination device and waiting step; Get older messages retries history
separately. Back cancels an unfinished authorization form.

Backup shows the recovery key and the age of the last backup. "Make a
recovery key" shows the 24 words with a QR code one time, then asks three
of them; Back cancels the key. an iPhone has no folder for backups: "Back
up now" writes one file and opens the share sheet, for example to save it
to Files or to another computer. only a sent file counts as a backup, and
the temporary file goes in each case. a reminder comes when the last backup
of all own devices is older than a week or a new chat came after it, and
after a restore until you save a new file. "Restore from a backup" is on
the first screen of a new profile. a copy of the phone in iCloud or in
Finder holds no tnom profile, so it does not replace a backup. after a
restore the sheet "What happens now" opens; the line
`Coming back to N chats` above the chats and the row on the page Backup
show it again. when the old words are missing, the pages Backup and Devices
offer "Type the 24 words", and "I lost the words" there names the loss
before a new key. the first press on Remove in a group that is not
confirmed removes nobody: a second question says why and has the button
"Remove anyway". see [backup and restore](#backup-and-restore).

## Tor

Tor: `tnom` and `tnom-gui` reach a server with a `.onion` address through
Tor built into the client (Arti), with optional bridges (Snowflake, obfs4,
webtunnel). the address decides the path: an onion address goes only
through Tor and never to DNS, any other address only directly; one profile
can hold both. `tnomd` has no Tor code: a standard `tor` next to it
publishes it (see "Tor: onion servers and bridges" below). the iOS
development client also embeds Arti and in-process Snowflake, obfs4, and
WebTunnel transports. the iOS client is part of release 0.1; it is not
published in the App Store. its chat and app headers show Connecting while
Tor starts. returning to a retained open profile restarts stale Tor
connections automatically, keeping the selected bridges. open Tor settings
before login or in Devices to choose bridges. the system camera can open a
`tnom:` invitation in the installed iOS app; review and confirm it in the
existing code form.

### onion servers and bridges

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
later, and `tnom-gui` has a Tor section in Settings. a bridges file has one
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
server: see [a tnom server in the Tor network](tor-server.md).

## backup and restore

a backup is a file with your chats and their messages, and a sealed copy of
your chat keys and server access, which only the 24 words open. after the
loss of all your devices it brings the history back, and then tnom returns
to your chats by itself. all three clients show this return. the format is
in
[storage.md](storage.md#archive-of-a-profile).

1. make a recovery key on your main device: `/backup key`. it shows 24
   words one time. write them on paper and type the three asked words. the
   key works after that.
1. choose a folder: `/backup folder ~/Backups`. the client writes a file at
   once, then one each 7 days while it runs, and keeps the last two. after
   a new chat or another change of access the next one comes within about
   two hours. default: no folder and no backup.
1. keep the words apart from the file. who has both can read all messages,
   write as you, and put your devices out of the chats; nothing stops it.
   the file alone or the words alone give nothing.

each own device writes its own files with the same key. a new recovery key
does not open the old files: keep the old words as long as you keep them.
after you remove a device, make a new key, as the removed device knows the
old one. destroy the old files and the old words after the first file with
the new key is written, not before: the client then says
`Destroy the old files and the old words`. one exception: when a key was
made with a loss (below), the older files can be the only way back to some
chats. the page of the backups then says
`Keep the old files and words: they can hold more chats`, also after each
later new key.

when you removed a lost main device, the device that took its place does
not have the keys of the old chats. a line stays on its screen until you
type the 24 words with `/backup words` (`/backup key` and `/device link`
ask for them too): until then new files cannot bring these chats back, and
the device cannot link another one. if the words are lost, send an empty
line. the client then says how many chats the new files cannot bring back,
and after a typed `yes` it makes a new key. it asks the same when there was
never a key.

after a restore, make a new key and save a new file when your chats are
back. the lost device knows the old key, and the old file cannot bring you
back a second time: the members change the tokens of a chat after your
return, and the server refuses the old ones. from the first chat that is
back, the client says
`Save a new backup now. The old file cannot bring you back a second time`
until a file is written, also with the old words. a file of before the
first return does not end it, as it has the old tokens. "Later"
(`/backup later`) hides it until the next start, and then the offer of the
new key shows.

a device whose chats came back on another one goes on with its backups too,
but its newer files do not have the keys of these chats: keep the files of
the new device.

to restore in the terminal, start a new profile with the file:
`tnom -p new --restore ~/Backups/FILE.tnombackup`. it asks for a new
password and the 24 words. with no option, type `restore` at the server
prompt, then the path of the file and the words. the arrows, Home, End,
Delete, and the keys Ctrl-A, Ctrl-E, Ctrl-W, Ctrl-U, and Ctrl-K edit a line
of each form. the words can also be a copy of the screen, with or without
the numbers. the restore itself needs no server. the chats show with "from
a backup, only to read"; `/leave` removes one from this device.

a restore makes all your other devices leave the chats. if one of them
still works, do not restore: link a new device from it. after the restore
the guide "What happens now" opens. Esc closes it, and until then it opens
at each start; `/restore` shows it again. the line `Coming back to 7 chats`
counts the chats that wait, and each chat says what it waits for:

| text in a chat | meaning |
| --- | --- |
| `Waiting for a member to come online` | the request is on the server; one member who can write has to open tnom. it can take days |
| `Ask a member for a new invitation` | the keys of the chat changed after the backup, or you only read the group |
| `This chat is no longer on the server` | only the old messages stay |
| `NAME can come back after OTHER updates tnom` | in a chat of yours: NAME lost all devices, and the client of OTHER is too old |
| `NAME cannot come back here. Send a new invitation` | the lost device of NAME had a client that is too old |

you can write in a chat when it is back. a chat with the name `Chat` and no
messages is one that only the copy of the keys has; it gets its name at the
return. `/leave` in a chat that waits ends its return. in a group, wait
until a second member writes before you remove somebody: until then the
client asks one time before each removal, as the group can be a false one.
a device that finds that you came back on another one shows
`This profile was restored on another device`, in a notice and in each chat
that you came back into. these chats take no text there. a chat that is
newer than the backup and the saved messages go on.

a file of an older version has no keys. it brings only the messages back:
`/setup` goes on to a server, a voucher, or a link, and you need a new
invitation to each chat. when you link this profile to a device that you
still have, each old chat joins its live chat.

with the messages come the names, the verified marks, the saved messages,
and the access to your servers, if you had it. in a group you have the same
role as before. what does not come back:

- messages between the last backup and the return.
- a chat that is newer than the last file, or whose keys changed after it,
  and a group that you could only read. each needs a new invitation.
- a chat in which nobody else is left, a direct chat whose other person
  lost all devices too, and a chat on a server that is gone or that deleted
  its log after 8 weeks with no use.
- a group in which all others can only read: a reader brings nobody back.
  the chat then waits with no end. a second writer or an admin before the
  loss helps.

versions: a return needs this version on all devices of the person and with
the other members. an older client of a member who can write holds the
return, and the other members see in the chat who must update. an older
client of a member who can only read, or on another device of a person
whose other device is new, is not noticed: it cannot read the chat after
the return and needs a new invitation.

limits: a chat comes back when another member who can write is online. a
message that you delete later stays in each file made before. a restore
shows it again, also when the restored chat joins its live chat. a device
that you link later does not get the restored chats. a very long text is in
the file as a short note.

## the terminal client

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
(2026-11-21, stage D); [TESTING.md](../TESTING.md) gives the kinds of
tests, how to run them, and the coverage of each crate. a terminal proof
checks real processes; it covers complete 32768-byte raw and paced
messages, verification, restart, recovery, and a group of four people with
titles, names, aliases, and deletion. each chat has its own identity and
its own log on the server. the project is not published and not ready for
production use: the open work is in [docs/backlog.md](backlog.md), and the
bugs are tracked in
[GitHub Issues](https://github.com/crazybrake/tnom/issues).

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
| `/backup` | show the recovery key, the folder, the age of the last backup, and a problem |
| `/backup key` | make a recovery key: write 24 words on paper, then type three of them. only the main device can do it |
| `/backup words` | type the 24 words on the device that took the place of a lost main device; an empty line means that they are lost |
| `/backup folder PATH` | choose the folder for the backups (default: none); `~/` works. for example `/backup folder ~/Backups` |
| `/backup now` | write a backup at once |
| `/backup later` | no recovery key now; one reminder comes after a week. after a restore it first hides the request for a new file, until the next start |
| `/restore` | after a restore: what happens now, step by step |
| `/setup` | after a restore of a file with no keys: go from the old chats to the setup of a server; `read` at the server prompt goes back |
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
`/access accept` (or `/access refuse`). A yes spends one invitation. With
no invitation left, the notice says when the next one comes and offers only
`/access refuse`; the operator of the server sets the budget
(`--invite-start`, `--invite-refill-days`). After a yes the asker sees "You
have access to SERVER now." A member with access can also run
`/access offer fox`; the other member answers with `/access accept`. In the
GUI use "Ask for access" and "Invite to my server" in the member menu (in
the Info of a direct chat for the other person), and the bar above the
feed. The commands need a member whose app names `access-v1`. A profile
that started by enrollment has access but no registration and no
invitations: it answers "Invitations need a registration on this server;
redeem a voucher", and the GUI turns these items off with that reason.

group commands show only in a group, and only when your role has the right.
`MEMBER` is an alias or a local name, or a unique prefix of one. an own
name never selects a member, because anyone can choose any own name; it
shows only as a quieter text after the name. in the terminal it is `~anna`,
and `~anna!` when two members use the same one. in the macOS and iOS
clients it is smaller and grey, and `⚠` stands before it when two members
use the same one. an own name that is the same as the shown name is left
out, but not when two members use it. an own name and an alias have at most
128 bytes (128 Latin or 64 Cyrillic letters). a message shows a long one
cut, and the list of members shows it whole. a build before 2026-12-26 does
not read an own name above 32 bytes: it shows an older own name of the
person, or none. the same own name in two of your groups links them for
people in both, and the client warns about it.

`/name` with no argument removes the optional group name. in iOS, clear My
name in this group and tap Save. older copies on linked devices must not
restore it. name edits use revisioned records; update the clients on your
devices for consistent display and editing.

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
a chat" is in the Settings window (app menu, Settings…).

while a search is open, Enter, Down, and Up move between matches, and a
command still runs. press Esc to close the search before you send text.

### keys

| key | action |
| --- | --- |
| Enter | send |
| Shift-Enter, Alt-Enter, Ctrl-J | new line |
| Tab, Shift-Tab | complete a command or its next part; next and previous match |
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

Tab goes through what can stand at the place of the cursor: the commands,
their fixed words, and the names that the client knows (chats, members,
devices, servers, roles, rights, and the numbers of invitations and
requests). type the first letters to see only what starts with them. a
space ends the argument, and Tab then goes through the next one. for
example, `/role `, Tab, Tab, a space, Tab gives the second member and the
role `owner`. the usage of the command stays under the input field. codes
and bridge lines are never offered. where a command takes a member as one
word, a space in the name is a `-`: `/remove bob-two` finds "bob two".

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

## options of the programs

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
| `--password-file PATH`, env `TNOMD_PASSWORD_FILE` | `tnomd` | read the password from a file (no default); for systemd, launchd, Docker, see [tnomd as a service](server-service.md); example: `tnomd --password-file /etc/tnomd/password` |
| `--snowflake` | `tnom` | reach onion servers through the built-in Snowflake bridge; the profile keeps it (default: no bridge) |
| `--bridges FILE` | `tnom` | reach onion servers through the bridge lines of FILE (default: none); example: `tnom --bridges bridges.txt` |
| `--restore FILE` | `tnom` | make a new profile from a backup file: the old chats show, and the client comes back into them; the program asks for the 24 words (default: no restore); example: `tnom -p new --restore old.tnombackup` |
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

## the macOS client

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

backups are in Settings, part "Backup": make a recovery key, choose a
folder, and "Back up now". after the first chat a bar above the chats
offers the key one time; "Later" brings one reminder after a week. after a
restore the bar first asks for a new file, at each start until one is
written. the sheet with the 24 words also shows them as a QR code; it has
no copy button, as the clipboard of a Mac can go to other devices. "Restore
from a backup" at the first start asks for the file and the words, and says
before them what a restore does to your other devices. after it the sheet
"What happens now" opens; Close or Esc ends it, and the line
`Coming back to N chats` above the chats and the button in Settings open it
again. each chat that waits says why above its messages. when the old words
are missing, the bar above the chats stays until "Type the 24 words"
brought them; "I lost the words" names the loss and asks before a new key.
the first press on Remove in a group that is not confirmed removes nobody:
the sheet says why, and "Remove anyway" is a second press. see
[backup and restore](#backup-and-restore).

[`docs/evidence/gui-manual-check.md`](evidence/gui-manual-check.md)
lists the checks that need a person, a window, and a finger.

## the iOS client

the [iOS document](ios.md) describes the iOS client in full: its build,
checks, and limits.

the [iOS client](ios.md) in `apps/ios/` reuses the macOS views and core,
with one-window phone navigation, safe areas, keyboard layout, explicit
Send, and background profile locking. the native host uses UIScene,
including the lifecycle required by iOS 27. build the unsigned simulator
app with `bash apps/ios/build.sh` (default: `simulator`, Debug, arm64, iOS
17 minimum), then use `bash apps/ios/run.sh` (default device: `booted`; it
launches the bundle ID from the built app). `bash apps/ios/build.sh device`
compiles for a physical phone; signing and installation can use a free
Apple Personal Team (seven-day profile). after setup, `make ios-build`
compiles and signs, then `make ios-install` installs the signed Debug app
without building or launching it. the private default phone ID is the
single line of ignored `apps/ios/Device.local`; there is no automatic
fallback. `make ios-sign` signs an existing device build.
`bash apps/ios/install.sh [DEVICE-ID]` signs and installs by default;
`--prepare-only` signs only, and `--install-only` installs only. both flags
default to off and cannot be combined. an explicit ID overrides the local
default. for example, use `make ios-sign ios-install` after a raw device
build. see the iOS document for setup and verification limits. the iOS
launcher shows the Matrix brushstroke icon under Trust No One. a failed
first device link resumes setup after unlock instead of opening an empty
client. setup errors distinguish local storage, server connection, server
refusal, and known device-link failures. the GUI lists chats by their
newest message, with the newest at the top and empty chats at the end. on
iOS, the Chats list shows server sections, with Saved messages first and
newest chats next within each server. section titles use the server alias
when set. a scroll indicator appears while scrolling an overflowing list
and fades after scrolling stops. tapping a chat briefly highlights its row
before the chat opens. chats slide in from the right and back out over the
list with Reduce Motion off. swipe right to close the top sheet or return
from Info to a chat and from a chat to the list. with Reduce Motion off,
Info and the chat follow the finger and reveal the previous screen. profile
biometrics start only when the app is active and protected data is
available. a protected-data lock blocks profile resume until iOS signals
that the data is available. each iOS biometric unlock makes one request. a
refusal leaves the profile locked and offers password entry. iOS text
follows the system text-size setting, including in chats.

the iOS client uses Rust and GPUI with native UIKit input. the old
standalone input experiment is retired; current checks use the production
backend and native test hosts described in [iOS checks](ios.md). iOS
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
see [background notifications](ios.md#background-notifications). with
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

the iOS message field uses a native UIKit editor with system selection,
Copy/Cut/Paste, undo/redo, and keyboard autocorrection according to system
settings. Rust retains per-chat drafts and the existing send checks. Return
inserts a line; Cmd-Return or Send submits the message.

opening and closing a message menu keeps an already open keyboard and the
message draft available.

in each client, a message goes without the spaces and empty lines at its
start and at its end. those inside the text stay. a text of only spaces and
empty lines is not sent.

iOS chat focus indicators appear for keyboard navigation and disappear
after a touch. the text caret and draft remain available.

pull down on the chat list at its top, or tap Chats, to reveal its hidden
first search row without opening the keyboard. the row scrolls with the
chats; it is not pinned under the header and does not resize the list. tap
the row to activate search in the header with standard press feedback and
keyboard focus. active search replaces the header and ellipsis; closing
restores both. pull the list up to hide the inactive row, or down to reveal
it again. Esc hides it too; a pull on active header search closes that
search. use the magnifying glass inside a chat to search messages and move
between matches with the outlined round arrow buttons. the keyboard stays
open when you tap a match arrow or jump to the newest message. the message
field and search use the same rounded outline and focus ring. on iOS, a
message appears when you press Send. its status updates as it goes from the
local outbox to the server. the worker starts sync after local writes, and
you can send the next message while a write is pending. the Chats ellipsis
menu contains groups, invitations, entering a code, and **Settings**.
Settings opens native navigation with Back to the source screen. it shows
app information, Devices, Connection, and Appearance. saved colors are
available on the first chat screen after unlock, even offline. chat circles
get automatic colors and can be customized per chat. the iOS Chats header
displays the connection state. chat rows keep titles and last messages
together, omit an empty preview, and use a thin inset separator. other
app-owned menus and dialogs open in the center of the available phone area,
including above the keyboard. long content scrolls within the panel. hold a
chat in the iOS list to lift the row and open native actions next to it, in
the same style as a message menu. the preview keeps its title, circle, and
text at their normal size. opening this menu does not open or mark the chat
read. swipe a row left to reveal a red trash button; tap it to ask for
deletion or leave. Rename edits the shared title for a group owner and the
local name for other members. non-owners can only read the shared title.
Delete chat and Leave group ask for confirmation. all actions except Info
open directly over the current screen. cancel keeps the selected chat and
list position. a drag scrolls without opening the menu. Shift-F10 opens the
same actions with an external keyboard. verification opens above Info and
chat Settings; the participant card closes first. Esc or Not now closes
verification while the underlying page stays open. after accepting a direct
invitation, setup waits for the other person to open the app. the chat
explains this wait; phone Info keeps Verify disabled with an explanation
until the connection is ready. new-chat notifications show the chat name;
terminal keyboard hints stay in the terminal. after unlocking, iOS returns
to the list or chat that was open before the app closed. tap the chat
header to slide into Info. the first chat opened after startup has the same
slide as later entries. chat Info shows the full server endpoint on a
separate line from the invitation limit. a missing limit is reported as not
received, without implying zero invitations. after a successful group
leave, iOS returns to Chats. sending to the group pauses while the leave is
pending. when other members remain, Info tells the owner to transfer
ownership before leaving. the ellipsis opens a native menu beside its
button when chat actions are available. active search covers the header and
ellipsis in Chats and in a chat. native Search opens the first result; the
circular cross or Esc clears and closes the field. its close button has the
ellipsis size. the circular ellipsis replaces the plus button and opens
Create group, Invite someone, Saved messages, Paste the code, and Settings.
these menu buttons remain available with larger system text. actions follow
the current chat and role permissions. Create group opens the keyboard.
Return submits the title and opens the new group after creation if you are
still in the chat list. if you open another chat while creation is pending,
the new group appears in the list and your current chat stays open. the
chat list springs back at its scroll limits. the native navigation bar
keeps Create above the keyboard. Invite someone opens a native page like
chat Info. choose the server first; a sole eligible server is selected
visibly, while several require a choice. Private chat is the default kind;
Server access also gives access and uses one invitation. enter a name (up
to 64 UTF-8 bytes) and an optional recipient note (up to 64 UTF-8 bytes).
the fields stay on the page after a failed request; its error appears above
the form and keyboard without scrolling. the ready code opens a plain page
with a square QR sized to the available area, plus Copy and Share controls.
the rename forms open the keyboard for the name. **Rename** opens over the
current screen and shows the new title locally once saved. in the Chats
menu, choose **Paste the code** to use a code from the clipboard. a group
link offers an optional note before joining. on iOS, invitation and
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
while typing. the [2026-11-14 handover](ios-handoff-2026-11-14.md) records
the installed build, unfinished changes, keyboard findings, and test
limits.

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

after removal from a group, Leave group in iOS Info removes the closed
chat, as the chat-list action does. confirmation is still required.

## the server

an idle client sends no request but one `watch` a minute to each server:
the server answers it when a watched log has a new record, and the client
then reads it at once. `tnomd` runs on tokio, so thousands of waiting
connections use no CPU. a server of before this change is polled each
second, as before.

the load tool `tnom-load` ([tools/load/README.md](../tools/load/README.md))
runs real clients and a protocol driver against `tnomd` on one machine. run
1 (100 clients, 20 minutes, kills of the server and of clients, a cut of
the network) passed: no text lost, doubled, or out of order, and no damaged
vault. run 2 found the limit of one server process: with 1000 watching
connections, 50 appends a second have a p99 under 0.2 s, and 100 a second
do not. [docs/load.md](load.md) gives the numbers, the bottlenecks, and
what is not measured yet.

the fixes that the load tests asked for are in: a group has at most 300
members, and an add that a group cannot take is refused before it goes out
("This group is full" for the joiner and the group). the ratchet tree of a
large group goes out of its welcome, sealed in a transfer log of the
server, so a join stays small (about 17 KB for 300 members with 5 devices
each). a client reaches its server again within about 6 s after the server
comes back, and `tnomd --setup` runs under a service manager with no
terminal.

### access settings of the server

the server keeps the settings of access in `AccessSettings`
([`crates/im-server/src/access.rs`](../crates/im-server/src/access.rs)).
each setting has a flag of `tnomd`. the settings are the same for each
person. the server reads them at start, so a change needs a restart.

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

## links and references

- [README](../README.md)
- [about tnom](../ABOUT.md)
- [feature map](features.md)
- [iOS client](ios.md)
- [protocol](protocol.md)
- [threat model](threat-model.md)

[admission]: superpowers/plans/2026-11-08-group-admission.md
[gateways]: superpowers/specs/2026-11-13-gateways-design.md
[gw-access]: superpowers/specs/2026-11-13-gateways-access-design.md
