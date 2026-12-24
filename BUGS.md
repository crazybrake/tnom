# bugs

open defects that the owner found on live devices. each entry says what a
person sees, the cause if it is known, and the fix that is proposed.

## iOS chat-list search does not alternate on repeated pulls

owner clarification on 2026-12-24: the first downward pull reveals the
inactive search row, the second hides it, the third reveals it again, and
so on. the current first-item scrolling implementation does not provide
this alternating toggle. the owner explicitly deferred this follow-up and
asked to keep the current behavior for now. do not change it as part of the
next iOS task.

## iOS cannot reset the own displayed name in a group

owner report on 2026-12-22: the person cannot clear or reset their own
displayed name in a group through My name in this group. the exact app
build and response to an empty field were not supplied.

current-source check on 2026-12-24: the native form saves an empty name and
reopens it empty; the Rust adapter maps it to removal. a focused core test
confirms removal at the peer. the report did not reproduce in these checks.
the owner checked the latest iPhone build on 2026-12-24 and confirmed that
the name still does not reset. the isolated checks do not cover this live
failure. trace the actual app entry path, dispatched value, completion and
persisted state before changing the UI or core. keep this entry open.

proposed fix: allow clearing the optional own name in that group and
restore the default defined by the existing name rules. verify the save
action and empty-field behavior without changing another member's name.
this entry records the defect; implementation is a separate task.

## iOS Snowflake selection does not establish the reported connection

owner live report on 2026-12-22: selecting Snowflake does not establish a
connection to the onion server. the screenshot shows Snowflake selected and
Tor connecting at 92%; server connection remains unconfirmed. the exact
build and wait duration were not supplied. this is an observed connection
failure, not proof that the native transport never starts.

cause: not investigated. existing native transport tests check local
listener startup and cleanup, not public Snowflake connectivity.

next check: trace Snowflake startup, Tor bootstrap, and the onion
connection separately on an isolated profile, with bounded timeouts and
sanitized diagnostics. preserve the working profile and bridge choices. the
current Settings presentation fixes do not close this network defect.

follow-up diagnostic on 2026-12-24: a separate profile-free iOS 26.4
Simulator host, using the current Arti implementation and pinned native
IPtProxy adapter, reached a public control onion service by direct Tor in
6.67 seconds and by Snowflake in 31.93 seconds. both returned an HTTP
response. the reported onion server also accepted a Tor stream on port 443
in 13.85 seconds. that last check did not verify pinned TLS or application
authorization. these fresh-state checks do not reproduce the failed
application session or establish the cause of its earlier failure. the
ordinary `local.im.client` copy reached the password screen; its executable
is dated 2026-12-13, so it is not evidence of the current failing session.
no profile was unlocked or changed. retain this defect until the failing
session is traced. diagnostic source and logs remain in ignored local work
files.

additional shared-state check: after a successful direct connection, a
Snowflake connection using the same Tor cache initially returned
TorNotReady while the directory was usable but the bridge guards were not
ready. its bootstrap log reached about 93%, consistent with the truncated
UI value near 92%. a second run that kept the same Tor alive and retried
recovered and connected to the reported server in 35.76 seconds, within the
normal 60-second dial budget. this transient error does not establish the
cause of the owner's prolonged failure. do not treat it as a confirmed
permanent Snowflake defect or close the live report from the diagnostic
success.

owner follow-up on 2026-12-24: the current iPhone build works, and the
owner tentatively reports that switching through Snowflake works too.
retain this positive live result without treating it as a diagnosis of the
earlier failure; exact bridge state, connection duration, and repeat runs
were not supplied.

## iOS Appearance mixes the theme and chat background

owner reports on 2026-12-21 and 2026-12-22: Appearance combines
System/Light/Dark with background colors in one list and repeats Waiting
for the current operation under each color. the owner clarified that the
colors are chat backgrounds, not alternate interface themes.

cause: a single presentation section and a per-row busy subtitle.

proposed fix: separate Theme and Chat background groups, omit redundant row
subtitles, and show saving/waiting once in the relevant footer. native
menus keep the interface theme. implemented, targeted checks passed, owner
acceptance pending. the earlier jumping-menu report is not independently
reproduced by the current screenshots.

## iOS keeps doing interface work in the background

owner follow-up on 2026-12-23: the app appears to keep attempting
connections in the background and drain the battery. the installed build,
current Notifications setting, duration, and energy measurements are not
yet known.

source check at `af20ec2`: `Session::set_network_active(false)` cancels
client work and queues the watcher/sync pause, but sends no pause to the
independent Tor controller. its control channel has Choose and Resume only.
an existing Tor bootstrap can outlive a canceled dial; the Tor status loop
also continues polling. with Notifications enabled, background entry keeps
the profile open, and ending the allowed refresh window pauses client
network work without stopping Tor. this is a lifecycle gap, not proof of
continuous execution while iOS has suspended the process or measured energy
use on the reported phone.

owner requested a background CPU check on 2026-12-19. the owner confirmed
that the app was in the background with Notifications enabled. the live
check used an iPhone 13 on iOS 27.3; the installed source commit was not
verified.

Activity Monitor recorded about two minutes: mean CPU was 0.68% of one
core, with a 2.78% peak. no clear once-per-minute spike appeared. a second
Time Profiler recording lasted about 21 seconds: 270 of 291 sampled
milliseconds (about 93%) were on the main thread. stacks included
`-[ImApp poll]`, `-[ImComposer suspend:]`, and `-[UITextView setText:]`.
these samples show repeated interface work; they do not prove battery
impact or a continuous CPU cost while iOS suspends the process. Instruments
reported the lifecycle state as Unknown because it attached to an existing
process; background state came from the owner's confirmation.

source inspection: the host poll timer runs every 50 ms. while inactive, it
calls composer suspension; the clear path assigns empty text and clears the
undo state on every call. the network pause stops watchers and gates sync,
but does not stop the Tor runtime. no active Tor connection attempt was
identified in the short CPU sample. neither CPU recording establishes
whether Tor makes periodic network attempts.

proposed fix: avoid repeated composer cleanup after it is already hidden
and cleared, and pause interface polling outside the runtime that is needed
for profile close or an allowed background check. separately verify Tor
task and transport behavior on network pause and expiry of the 20-second
background check. measure CPU and network activity across real background
transitions without relying on profiler attachment alone. preserve drafts,
unread counts, and notification delivery.

## iOS Tor needs a manual No bridge tap to recover

owner report on 2026-12-17, installed source `923bc19`: Connecting appears,
but the actual connection is very slow and usually completes only after
tapping No bridge in Settings. the app must connect and recover on its own.

confirmed retained-resume cause: the old dial blocks the worker while
resume waits in its queue. the session now notifies the independent Tor
control thread, preserving bridges. the regression failed before the fix
and passes after it, including repeated-active suppression. the im-app unit
suite passed 99 tests. an isolated Simulator client also passed cold
unlock, exact-byte delivery and echo, automatic network pause/resume, and a
second exact-byte delivery through a real onion server. a fixture driver
supplied the password and network transitions; this does not prove recovery
after a real long iOS suspension. keep the wider live defect open.

proposed fix: recover independently of the blocked network pass, retaining
the selected bridge mode. avoid restarting a healthy connection on repeated
active notifications. verify automatic recovery and delivery without a
Settings action.

## iOS live review of 2026-12-16

owner report: the items below come from the owner's iOS review. the app
build and exact reproduction steps were not supplied with this list. item
numbers retain the order of the original 39-item report. causes are not
investigated; proposed fixes below are targets, not verified solutions.
related requests are in the
[iOS review backlog](docs/backlog.md#ios-review-of-2026-12-16).

### item 1: a scroll indicator stays visible

what a person sees: a permanent scroll indicator is visible. proposed fix:
use the expected iOS indicator behavior. the Chats list now shows its
indicator only while scrolling overflowing content and hides it after
scrolling stops (2026-12-18; owner acceptance pending). confirm whether
other screens are affected.

### item 3: long names do not display correctly

what a person sees: the owner reports a problem with long names. proposed
fix: establish the affected screens and expected truncation or wrapping;
keep actions reachable. the precise failure needs an example.

### item 6: the multiline composer jumps

what a person sees: the input field jumps with multiline messages. proposed
fix: stabilize its height and position as lines are added or removed,
including while the keyboard is visible.

### item 8: message timestamps need smaller text

what a person sees: the timestamp is not small enough relative to the
message text. proposed fix: make timestamp text smaller than message text
while keeping it readable with the system text-size setting.

### item 18: the screen shakes at the end of text

what a person sees: the screen shakes at the end of the text. proposed fix:
obtain the screen and reproduction steps and stabilize scrolling and
layout. do not assume this has the same cause as item 6.

### item 20: the keyboard hides search results and buttons

what a person sees: search results and buttons are hidden behind the
keyboard. proposed fix: respect the visible area above the keyboard and
keep results and actions reachable.

### item 21: the composer remains open during in-chat search

what a person sees: the message composer remains open in chat search.
proposed fix: hide the composer while searching and retain its draft when
returning to the chat.

### item 30: leading and trailing spaces need trimming

what a person sees: leading and trailing spaces are retained where the
owner expects trimming. proposed fix: identify the affected fields and trim
at the appropriate submission boundary. whether this includes message
bodies or only names and codes needs clarification; preserve intentional
formatting until that scope is decided.

## iOS chat-list online indicator looks arbitrarily placed

owner phone report with a screenshot on 2026-12-18: the green dot and
"online" label beside Chats look arbitrarily placed in the list header.
their position does not form a clear visual group with the title or the
header actions. cause not investigated.

proposed fix: review the status position, spacing, and alignment as part of
the native chat-list header. keep connection state clear and access to its
details available. the final layout is not selected. recorded only; no
interface change accompanies this report.

## Saved messages Info opens the chat instead of information

owner report on 2026-12-18: choosing Info in the long-press menu of Saved
messages opens the chat instead of its Info screen. the Info screen must
show at least the server that stores these notes.

proposed fix: route the Saved messages Info action to its own information
screen, with the server identity visible. preserve the source chat when
opening from the list. cause not yet investigated; recorded only.

## iOS chat circles and header ellipsis circles differ in size

owner report on 2026-12-18: the chat circle and the circular ellipsis menu
button should have the same visible diameter. align their visual size while
preserving accessible touch targets and large-text layout. exact locations
and current dimensions still need verification. recorded only.

## Saved messages is missing on each additional server

owner report and required behavior on 2026-12-18: Saved messages must be
available separately on every server, not only on the first server that the
profile joined.

current cause: the core keeps one saved chat per profile and creates it on
the self-group server. dividing the list into server sections does not
create saved chats on the other servers.

proposed fix: design server-specific saved chats and let a person open
Saved messages on each server. define compatibility for existing notes,
own-device synchronization, history transfer, and server availability
before changing storage or protocol behavior. preserve existing notes.
recorded only; this is outside the header press-feedback repair.

## iOS windows use inconsistent presentation and dismissal

owner report on 2026-12-18: windows do not follow one presentation and
dismissal model. Rename in a chat is one example. some windows use Cancel,
others use a close cross, and tapping outside a small window does not
consistently dismiss it.

requested behavior:

- a large window opens full screen with a slide transition and supports
  swipe-back return;
- a small window closes by tapping outside its bounds;
- opening a text-entry form should activate its input and offer a clear
  blue keyboard confirmation action, without making the person search for
  another control;
- consider removing a separate action button when keyboard confirmation
  performs the same action. this remains a design question: consult Apple
  guidance before choosing the final keyboard label and button policy.

Apple guidance to use during design:
[popovers](https://developer.apple.com/design/human-interface-guidelines/popovers)
may dismiss on an outside tap, but must not silently discard entered work.
[sheets](https://developer.apple.com/design/human-interface-guidelines/sheets)
need a clear cancellation path alongside confirmation.
[virtual keyboards](https://developer.apple.com/design/human-interface-guidelines/virtual-keyboards)
allow an appropriate Return-key meaning; this does not establish a blanket
rule to remove the primary form action.

preserve validation, disabled and pending states, and protection against
accidental loss of entered text. recorded only; no window redesign is part
of the current header/search repair.

## rejoining a group with a fresh one-time code can silently fail on iOS

owner report on 2026-12-12, during the macOS and iOS group check: a person
on iOS cannot join the group again through a newly created one-time
invitation after leaving or being removed. the owner confirmed that this is
a fresh code, not reuse of an already spent invitation.

after Accept, the invitation window closes, but the group does not appear.
whether both leave and removal reproduce the problem is not confirmed yet.
later checks succeeded through a reusable link and through a fresh one-time
code after restarting the app. another check with a fresh one-time code
also succeeded without restarting the app. the initial failure is
intermittent; a restart requirement is not established.

automated check on 2026-12-12 at `665c379`: eight cycles of rejoin with
fresh one-time codes, alternating leave and removal, passed without a
client restart. core admission and join-retry tests also passed. this does
not reproduce or close the iOS navigation failure.

cause: not investigated. check both a retained chat and a locally removed
chat, separately after voluntary leave and removal by the owner.

proposed fix: allow a fresh valid invitation to join the group after a
previous membership ends. keep rejection of a spent one-time code.

## the iOS failed-message indicator gives no explanation

owner report on 2026-12-12: tapping the exclamation mark on a failed
outgoing group message shows no explanation. the person cannot learn why it
failed or whether retry is possible.

cause: not investigated. the original incident followed a group-link
approval. the first-send race is fixed separately; this entry keeps the
missing error explanation open.

proposed fix: make the failure reason available from the indicator and show
the actions supported by that message state.

## the iOS pending group join text does not fit the screen

owner report on 2026-12-12, while joining a group through a link with
approval: the iOS waiting screen has a status line in the feed that is
clipped on both sides instead of wrapping within the screen. the upper
banner also explains that the join needs approval and shows the request
code. the screenshot shows the group header as "0 members" while waiting.

cause: not investigated.

proposed fix: wrap the waiting text within the available width and keep the
request code readable. review the repeated waiting text and show an unknown
member count as a pending state rather than a known zero.

## the group owner cannot understand the approval interface

owner report on 2026-12-12, during the macOS and iOS group-link check: the
group owner found the approval interface unclear. the owner did approve the
request, but the report does not identify which controls or texts were
confusing, or which client showed them.

cause: not investigated. get the owner's description of the confusing step
before choosing a layout or changing approval behavior.

proposed fix: make the pending request and its approval actions clear to
the owner, including the result of the action. confirm the exact problem
with the owner and repeat the live check after the fix.

## accepting an iOS group invitation shows no progress during the wait

owner report on 2026-12-12, during the macOS and iOS group invitation
check: after pressing Accept on iOS, there is a pause before the group
becomes available. no visible progress explains the wait, so the person
cannot tell whether the action is running or stuck.

cause: not investigated. the report does not establish which server or
client operation takes the time.

proposed fix: show a pending state as soon as Accept is pressed, keep it
visible until the join completes or fails, and prevent duplicate submits.
on failure, show the reason and a clear next action.

## the GUI unread count of a direct chat disappears at once

owner report on 2026-12-12, with macOS and iOS clients: in a direct chat,
the unread-message count in the GUI appears and disappears at once. the
live check does not establish that the messages were read.

cause: not investigated. record the active chat and window focus when
reproducing this; do not assume that the count alone proves a read.

proposed fix: keep the count until the messages meet the read conditions.
check incoming messages with the chat closed and with another chat open.

## an iOS QR invitation opens Accept over an unrelated chat

owner report on 2026-12-12: when accepting a new invitation through a QR
code in iOS, the Accept window opens over the last open chat. that chat has
no relation to the invitation. the placement makes the person think that
the invitation belongs to that chat.

cause: not investigated.

proposed fix: present the invitation from the app navigation, with enough
context to identify it, without making it look like an action of the last
open chat. check with an unrelated chat open before scanning.

## the first start shows no warning that a profile has no backup

owner report on 2026-12-12, during the voucher first-start check for
release 0.1: no warning about the lack of a profile backup was shown. the
client and tested build are not confirmed yet.

cause: not investigated. an automated text check does not prove that the
warning is visible on the actual first-start path.

proposed fix: show the warning on each first-start path before profile
creation completes. check the voucher path on the reported client. the
person must learn that losing all own devices loses the profile and its
chats.

## the main window of tnom-gui does not show the state of Tor

owner report on 2026-12-11: after a switch to Snowflake, the chat shows its
server as "offline", and the main window says nothing about Tor. the state
of Tor ("connecting N%", "ready", "failed: REASON") is only in Devices, in
the Tor section; `tnom` shows it in its bottom line.

cause: the shell of the GUI has no place for `AppState.tor`.

proposed fix: while a profile has an onion server and Tor is not ready, the
main window shows the state of Tor, for example in the bar of the
connection, as `tnom` does in its bottom line.

## the Info of a direct chat does not name the person

owner report on 2026-12-11: the Info panel of a direct chat in `tnom-gui`
has the title "Info" with a back arrow and no name of the person. a person
reads the arrow as a way back to some other "Info" and cannot see whose
Info it is.

cause: the header of the panel shows a fixed title.

proposed fix: the header names the person (the shown chat name), for
example "< tony", and the back arrow reads as a return to the chat.

## Start does not work by Enter at the start of tnom-gui

owner report on 2026-12-11: at the start of `tnom-gui`, Enter does not
press Start; only a click does.

cause: not investigated (the focus of the first screen, or no default
button).

proposed fix: Enter on the first screen presses Start, as on the other
screens of the start.

## tnomd takes an empty directory for a profile

owner report on 2026-12-11 (onion server on Linux): `tnomd -p DIR --setup`
with an existing empty `DIR` asks for the password once and stops with "The
profile could not open". `DIR` then holds only `profile.lock`.

cause: `tnomd` takes any existing path as a profile (`try_exists`), so
`--setup` opens it in place of a creation: it asks the password once, not
twice, takes the lock, and `Vault::open` fails. the cause of the failure is
dropped (`Err(_)` in `im-server/src/main.rs`), so the text says nothing
about it.

proposed fix: a directory with no vault is a new profile for `--setup` (and
an error "No profile in DIR; use --setup" with no `--setup`); a directory
with other files is refused with its name. the text of an open failure
names the cause, and the log keeps it. check `tnom` and `tnom-gui` for the
same case.

## iOS message cursor and edit position do not match

owner report on 2026-12-08: after moving the cursor in message text, the
visible cursor points to one position, but text is inserted or deleted at
another position.

cause: not investigated.

requested fix: cursor movement, insertion, and deletion must use the same
text position.

the native-composer change replaces message editing with `UITextView`.
fixture tests check selection and emoji replacement; the owner's exact
phone sequence remains a live follow-up. other fields still use GPUI.

## an accidental invitation to a server cannot be recalled in iOS

owner report on 2026-12-08: after sending an invitation to a server by
mistake, the person needs a way to recall it.

cause: not investigated.

requested behavior: allow the sender to recall an already sent server
invitation. the effect on an invitation that has already been accepted
still needs to be defined.

## iOS startup failure leaves no clear recovery action

owner report on 2026-12-05: after an in-place update, opening the app
showed a text-only screen about an unavailable or locked profile. there
were no buttons. the owner inferred that they had to force-close the app.
the exact displayed text has not been confirmed. this is separate from a
normal profile password or retained-screen authentication prompt.

source candidates: the UIKit startup-failure screen says "im could not open
its protected profile. Restart the app." with no controls. it combines
storage-protection failure, Rust startup failure, and a missing root
controller into the same message. the shared stopped-client screen also has
restart text and no controls. the responsible path and underlying error are
not yet known.

proposed fix: distinguish startup failures from ordinary authentication.
explain what happened and provide a safe retry for recoverable startup
steps. where restart is required, explain the actual action on iOS. do not
retry partially initialized GPUI state as if it were a storage retry.
retain privacy-safe failure categories so the cause can be checked.

## the iOS chat-list circle color cannot be changed

owner report on 2026-12-05: it is not possible to change the color of a
chat's circle in the chat list. the existing color controls do not provide
the expected result. the cause has not been confirmed.

proposed fix: reproduce the action through chat Settings and check the
saved color and the list rendering. restore the ability to change the
circle color. the requested color picker and chat-circle picture are in
[the appearance backlog](docs/backlog.md#colors-of-the-chats-in-the-gui).

status: recorded; no fix or live recheck yet.

## Reachability hides the iOS chat action sheet

what a person sees: with the iPhone screen lowered by Reachability, tapping
the ellipsis in a chat opens its action sheet below the visible area. the
user cannot see the actions.

cause in the reported build: the sheet was anchored to the bottom of the
app window, which iOS moves for Reachability. the current implementation
centers app-owned popups, but no lowered-screen check has confirmed this
defect fixed.

proposed fix: check native presentation on a phone, or place the chat
actions near the ellipsis where they are reachable. Apple's documented way
to restore the full screen is a tap on the upper half of the screen.

[Apple's Reachability guide](https://support.apple.com/en-gb/guide/iphone/iph145eba8e9/ios)

## iOS can ask for Face ID twice during profile unlock

what a person sees: iOS shows a second Face ID request. after declining the
second request, the app can still open.

cause: a password unlock after a cancelled biometric request rewrote the
existing protected Keychain item and could trigger another prompt. the
simulated rejection test now checks that one request returns no password.
the original sequence still needs a check on a physical phone.

## the iOS group title can differ from the last rename event

what a person sees: after several renames of a group with one member and no
chat messages, the chat header and list still show a different name from
the last title change in the history. the owner reports that the chat has
no local name.

cause: open. the test of a local name explains a similar display, but the
reported group has no local name.

proposed fix: reproduce the sequence without a local name and compare the
shared title in Info, the chat snapshot, and the last title event.

## the bar of an ask breaks in a narrow window

found on 2026-11-19 in `tnom-gui`, branch `feat/gateways-c` (`bf05f42`).

what a person sees: in a narrow chat window, the bar "bob asks for access
to the server" shows its text one letter on each line, down the full height
of the feed. the reason text ("Invitations need a registration on this
server; redeem a voucher") and the buttons go over the letters and past the
right edge. in a wide window the bar is correct.

cause: the text, the reason, and the buttons of the bar are in one row, and
the text can shrink to no width (`crates/im-gui/src/views/feed.rs`, the row
of `Banner::Ask`).

proposed fix: give the text a minimum width, and let the reason and the
buttons move under the text when the row has no space. add a view check of
a narrow width.

## an action that is off looks like a label in the chat Info

found on 2026-11-19 in `tnom-gui`, branch `feat/gateways-c` (`bf05f42`).

what a person sees: in the Info of a direct chat, under "Access to the
server", the action "Invite to my server" shows as plain text with its
reason in brackets: "Invite to my server (Invitations need a registration
on this server; redeem a voucher)". no button is visible, so the action
seems to be gone.

cause: when the action is off, the panel draws a plain text row in place of
the button (`crates/im-gui/src/views/info.rs`, the branch
`(Some(reason), _)` of the direct-chat access item). the member menu and
the bar show an off button with its reason; the Info panel does not. the
action is off because the profile has no registration (see "a profile with
no registration cannot get one").

proposed fix: draw a disabled button with the action label, and the reason
under it in small muted text, as the other off actions do.

## a frame on the chat title after the return from Info

found on 2026-11-19 in `tnom-gui`, branch `feat/gateways-c`.

what a person sees: the person opens the Info of a chat and goes back. if
the mouse pointer is over the header with the chat name, a frame shows
around that section, which has no use there.

cause: not checked yet. a guess: the click on the title opens Info, and the
return gives the focus back to the title, which then shows its focus frame
(or a hover frame) together with the pointer.

proposed fix: no focus or hover frame on the chat header after the return
from Info; keep a frame only for a move by the keyboard.

## the owner of a group can do nothing with its invitations in the terminal

found on 2026-11-21 in `tnom` (terminal), branch `feat/gateways-d`.

what a person sees: `/invites` opens the panel "Invitations" with rows such
as `1  code  1 uses  1 days`. the panel shows only "Esc close". the person
cannot see the code of a row again (to copy or send it) and does not know
how to remove a row.

```text
╭ Invitations ───────────────────────────────────────╮
│ 1  code  1 uses  1 days                            │
│ 2  code  1 uses  1 days                            │
│ 3  code  1 uses  1 days                            │
│ 4  code  1 uses  1 days                            │
│ 5  code  1 uses  1 days                            │
│                                                    │
│ Esc close                                          │
╰────────────────────────────────────────────────────╯
```

cause:

- the command `/revoke N` exists (`crates/im-app/src/commands.rs`, the
  registry and `Action::Revoke`; core `Client::revoke_invite`), but the
  panel does not name it. the person sees only "Esc close".
- `InviteView` (`crates/im-core/src/client.rs`) has the kind, the uses, the
  end, and the approval flag, but no code text, so no screen can show a
  code again after its sheet closed. a code can be made again from its
  invitation record and its secret (`invite_secret` in
  `crates/im-core/src/client/group.rs`); no API does it.
- the row texts are poor: "1 uses", "1 days", and "code" where the kind
  "one-time code" is meant; no time when less than a day is left.

proposed fix:

- the panel names its actions: "`/revoke N` remove `/invite-code N` show
  the code Esc close" (exact command names to choose; the GUI group Info
  needs the same two actions).
- a core call that makes the code text of a live invitation again, into a
  `Zeroizing` buffer; the terminal shows it as the invitation sheet does,
  with a QR code.
- plain row texts: "1. one-time code, 1 use left, ends in 23 h"; "link, 4
  uses left, approval, ends in 3 days".
- a test of the panel text and of the code that is made again (it must join
  as the first code does).

## the hint of a command goes away at the space after its name

found on 2026-11-21 in `tnom` (terminal), branch `feat/gateways-d`.

what a person sees: the person types `/access`; the hint line shows the
command with its arguments and its summary. at the space after the name
(`/access `) the hint goes away, at the moment when the person needs the
arguments.

cause: `suggestions` (`crates/im-app/src/commands.rs`) returns no hint when
the text after `/` holds white space
(`prefix.contains(char:: is_whitespace)`), so the hint lives only while the
name is typed.

proposed fix (agreed by the owner on 2026-11-21): when the first word is
the full name of one command, keep its usage line (`/access ARGS` and the
summary) while the person types the arguments; show the argument that is
next, if the registry can name it. the list of names stays only for an
incomplete first word. a line that holds a code shows no hint text with the
code in it. add tests in `crates/im-app/tests/commands.rs` and a screen
test in `im-tui`.

## Create goes off with no reason for a long note of a new chat

found on 2026-11-21 in `tnom-gui`, branch `feat/gateways-d`.

what a person sees: in the sheet "New chat", the person types a long text
in the optional field "Note for the receiver". at some length the button
Create goes grey. the sheet does not tell why, so the person does not know
that the note is the cause, or how long a note may be.

cause: the note has the rules of an own name (`valid_own_name` in
`crates/im-core/src/group/extension.rs`): at most `MAX_OWN_NAME` = 32 bytes
(less in characters for non-Latin text, for example 16 in Cyrillic) and no
control characters. the sheet turns Create off when the note is not valid
(`crates/im-gui/src/views/new_chat.rs`, the `ready` check near line 330)
and shows nothing.

proposed fix:

- the field limits the input to the rule, or shows a muted counter ("12 of
  64") and, past the limit, a short reason under the field ("The note is
  too long: at most 64 bytes"); the same for a character that is not
  allowed. the same rule for the chat name, the group title, and the note
  of a joiner.
- owner decision 2026-11-21: a note has a limit of 64 bytes (the title
  limit), not 32. this holds for the note of a direct code and for the note
  of a joiner; the own name keeps 32. one rule `valid_note` in
  `extension.rs`, used on encode and on read of the code and of the join
  request; the docs (`protocol.md`, `features.md`) and the tests of the
  limit change with it.
- a view test: a note past the limit shows the reason, and Create is off.

## bob cannot accept the access ask of dave in the terminal

found on 2026-11-21 in `tnom` (terminal), branch `feat/gateways-d`.

what a person sees: dave asks bob for access to the server. bob's terminal
shows "dave asks for access to the server. /access accept or /access
refuse". bob runs `/access accept` in the same chat:

1. the first answer is "No ask or offer waits for an answer here";
2. a later try in the same chat is "You have no invitations left on this
   server now".

dave gets no access, and bob has no way to give it. the terminal offered an
action that cannot work.

the steps, as far as the owner knows: a direct chat; bob's profile started
by a voucher, dave's profile by an invitation (not sure). bob had made
codes before in the same live check, so his budget could be spent. bob's
`/status` shows `Gateway:  127.0.0.1, invite from 2026-11-28`: a balance of
0 and the next invitation in 7 days. this is either the delay of an invited
person (so bob's profile started by an invitation, not by a voucher) or a
spent start budget; the line does not tell which.

the texts of the balance are fixed (part 0 of stage E, 2026-11-21):
`balance_text` gives "0 left, next on DATE" and "N left" in both clients,
and the Info of a chat shows only the server of that chat.

cause:

- step 1, the likely cause (part 0 of stage E, 2026-11-21; not proven with
  the owner's steps): `note_asks` noticed a new ask in any chat of the
  snapshot, with no chat name, but `answer_ask` looked only in the active
  chat. the notice and the answer read the same snapshot, so at the first
  try the ask was not in the active chat. a second direct chat with the
  same name ("dave") would look like the same chat. fixed: the notice names
  the chat ("dave asks for access to the server in CHAT"), and an answer in
  another chat says "The ask is in CHAT; open it to answer"
  (`an_ask_in_another_chat_is_named_by_the_notice`).
- step 2: bob's invitation budget on the server is 0. the server gives 3
  invitations at the start (`--invite-start`), one more each 7 days
  (`--invite-refill-days`) up to 20, and an invited person gets none in its
  first 7 days (`--invite-delay-days`). a `/contact access` code spends one
  at once, also when nobody uses it.
- the notice offers `/access accept` with no check of the budget, so the
  person learns only after the try that the action cannot work. fixed for
  the answer: an accept with a balance of 0 on the gateway of the chat
  fails at once with "You have no invitations left on this server now" and
  sends nothing (`accept_with_no_invitation_left_fails_at_once`).

proposed fix:

- the owner checks step 1 again with the named notice; if the ask was in
  the same chat, an end-to-end test of the steps is still needed.
- the notice and the GUI bar read the balance: with a budget of 0 they say
  "dave asks for access to the server. You have no invitations left now;
  the next one comes in N days. /access refuse", and the accept is off with
  that reason (the GUI shows the off button with its reason).
- the refusal of an accept names the next refill time and how to get more
  (the operator of the server).
- the docs say in one place what the invitation budget is and what spends
  it.

## Devices and About in the main menu go grey while the "+" menu is open

found on 2026-11-21 in `tnom-gui`, `master` (`9770389`).

what a person sees: a click on "+" opens the menu to send or enter an
invitation. while that menu is open, the items Devices and About in the
macOS main menu are grey and do nothing.

cause (not checked): macOS asks GPUI if an action is available, and GPUI
looks for a handler on the path from the focused element to the root. the
"+" menu takes the focus
([`new_chat.rs`](crates/im-gui/src/views/new_chat.rs), `focus` of the
`PopupMenu` in the function that opens it) and shows in a `deferred` layer.
the handlers of `ShowDevices` and `ShowAbout` are on the root of the shell
([`shell_keys.rs`](crates/im-gui/src/views/shell_keys.rs), `key_handlers`).
if the popup is not on that path, the items go grey. a second possible
cause: while a dialog layer is open (`Layer::Dialog`, also for the "+"
menu), the shell turns the keys of the window off.

proposed fix: find which cause it is with a GPUI test that opens the "+"
menu and asks `is_action_available` for `ShowDevices`. then register
`ShowDevices` and `ShowAbout` at the app level (`cx.on_action` in
[`main.rs`](crates/im-gui/src/main.rs)), so that they do not depend on the
focus, or close the "+" menu before the action runs. the same check for the
other popups (the chat menu, the message menu).

## the GUI dies when its terminal closes

found on 2026-11-21 in `tnom-gui`, started from a terminal.

what a person sees: the person starts `tnom-gui` from a terminal in the
background (`tnom-gui &`, or several copies for several profiles). when the
terminal window closes, each GUI copy that it started quits at once. a GUI
cannot stay open after its terminal closes, except with `nohup`.

cause (not checked yet): a program that a shell starts stays in the session
of that terminal. when the terminal closes, the shell gets SIGHUP and sends
it to its jobs, and the default action of SIGHUP ends the process.
`tnom-gui` sets no handler for SIGHUP and does not leave the session of the
terminal (no `rg` hit for `SIGHUP` or `setsid` in `crates/im-gui`).

proposed fix: at the start of `tnom-gui`, before the window opens, leave
the terminal: ignore SIGHUP (`signal(SIGHUP, SIG_IGN)`), or start a new
session (`setsid`), so that a window app does not end with its terminal, as
a Mac app from the Dock does not. keep the log of a GUI in a file when the
terminal is gone (`--log-file`), because standard output then goes nowhere.
a check: start two GUI copies from a terminal, close the terminal, and see
both windows stay.

## a narrow window shows the chat Info and not the chat

found on 2026-11-28 in `tnom-gui`.

what a person sees: in a wide window the chat list, the chat, and the chat
Info (the settings of the chat) are visible at one time. when the person
makes the window narrower, the window shows the Info over the chat, not the
chat. the person expects the chat, as before the Info was open.

cause: the Info stays open when the window becomes narrower. `layout` in
`crates/im-gui/src/model/layout.rs` shows an open Info as a column at the
right of the chat when the width is at least `INFO_COLUMN_AT`, and else as
a layer over the feed (`Info::Over`). so an Info that was a column becomes
a layer that hides the chat when the width goes under the limit.

proposed fix: an Info that was open as a column closes (or waits hidden)
when the window becomes too narrow for the column; only an Info that the
person opens in a narrow window shows as a layer. add a test in
`layout.rs`: open the Info at a wide width, then lay out at a narrow width,
and the chat shows with no Info layer.

## the link code shows no wait for the new device

- what a person sees: `tnom-gui` shows the link code of a new device, its
  QR code, "expires in N min", and Copy. nothing shows that the device
  waits for the new one; the screen looks still until the step "They match"
  comes.
- cause: the code panel in `crates/im-gui/src/views/devices.rs` has no wait
  line.
- proposed fix: a line "Waiting for the new device…" with a small motion
  under the code, until the request comes or the code expires.
