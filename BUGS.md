# bugs

open defects that the owner found on live devices. each entry says what a
person sees, the cause if it is known, and the fix that is proposed.

## the bar of an ask breaks in a narrow window

found on 2026-11-19 in `im-gui`, branch `feat/gateways-c` (`bf05f42`).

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

## a profile with no registration cannot get one

found on 2026-11-19 in `im-gui`, branch `feat/gateways-c` (`bf05f42`).

what a person sees: alice (a profile that started by enrollment) gets an
ask from bob. the bar shows "Invitations need a registration on this
server; redeem a voucher", and Accept is off. alice cannot do what the text
says: no screen of an open profile takes a voucher.

cause: an enrollment gives access but no registration, so no invitation
budget (stage C, correct). the redeem of a voucher in an open profile has
no screen in the GUI or in the terminal; it is left for stage E. a voucher
pasted in an open profile goes to "Enter a code" or the `/join` usage, and
the join fails (see `docs/backlog.md`, "gateways stage C follow-ups").

proposed fix: an open profile redeems a voucher: the GUI "Enter a code"
takes a voucher, the terminal gets `/redeem CODE`. the core `redeem`
exists. after it, the profile has a registration, a self group, and an
invitation budget. until then, a profile that must invite starts from a
voucher.

## an action that is off looks like a label in the chat Info

found on 2026-11-19 in `im-gui`, branch `feat/gateways-c` (`bf05f42`).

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

found on 2026-11-19 in `im-gui`, branch `feat/gateways-c`.

what a person sees: the person opens the Info of a chat and goes back. if
the mouse pointer is over the header with the chat name, a frame shows
around that section, which has no use there.

cause: not checked yet. a guess: the click on the title opens Info, and the
return gives the focus back to the title, which then shows its focus frame
(or a hover frame) together with the pointer.

proposed fix: no focus or hover frame on the chat header after the return
from Info; keep a frame only for a move by the keyboard.

## the QR code of an invitation goes past the edge of a narrow window

found on 2026-11-21 in `im-gui`, branch `feat/gateways-d`.

what a person sees: in a narrow window, the sheet of a new invitation shows
only a part of the QR code; the rest is cut at the edge of the window, so a
camera cannot read it. the buttons "Copy" and "Close" are below the QR code
and go out of the window too, so the person cannot copy the code either
(found later the same day): the invitation is made, but the person can
neither scan it nor copy it.

cause: not checked yet. a guess: the QR code has a fixed module of 4 px
(`MODULE` in `crates/im-gui/src/views/new_chat.rs`, `qr_code`), so its side
is the module count times 4 px and does not shrink. the sheet is 440 px
wide with `max_w_full` and padding, and a window can be 360 px wide
(`MIN_WIDTH`). the code envelope of stage D makes codes longer (a direct
code is about 560 characters), so the QR code has more modules than before.

proposed fix: size the module from the free width of the sheet (the side
fits the sheet width minus the padding, with a lower limit of 2 px for each
module), and keep the quiet zone. the buttons must stay visible in each
window size: put "Copy" and "Close" above the QR code or in a fixed footer
of the sheet, and let the body of the sheet scroll when the window is lower
than the sheet. add a view check of a narrow and a low window that finds
the Copy button inside the window.

## the owner of a group can do nothing with its invitations in the terminal

found on 2026-11-21 in `im` (terminal), branch `feat/gateways-d`.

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

## Enter does not unlock in the GUI login window

found on 2026-11-21 in `im-gui`, branch `feat/gateways-d`.

what a person sees: in the window that asks for the password of the
profile, Enter does nothing; the person must click the button.

cause: not checked yet. `crates/im-gui/src/views/root.rs` subscribes to
`InputEvent::PressEnter` of the fields `main`, `name`, and `enrollment` and
calls `submit`. a guess: the login step uses another field or another view,
or `submit` does nothing in the state of that step.

proposed fix: Enter in the password field runs the same action as the main
button of the step, in each step of the login and the first start. add a
view test that types a password and Enter.

## Enter does not close the status sheet in the GUI

found on 2026-11-21 in `im-gui`, branch `feat/gateways-d`.

what a person sees: a click on "Online" opens the sheet "Status" with the
server lines and a button "Close". Enter does nothing; the person must
click "Close".

cause: `status_sheet` (`crates/im-gui/src/views/info.rs`) draws the sheet
with a primary button, but no key handler maps Enter (or Esc, not checked)
to `Action::ClosePanel`.

proposed fix: Enter and Esc close the sheet, as the primary button does;
the same rule for each sheet that has one primary button. add a key test.

## the text of the "+" menu does not fit its box

found on 2026-11-21 in `im-gui`, branch `feat/gateways-d`.

what a person sees: the "+" menu (the contact code, the invitation with
access, "Enter a code", "New group…") shows texts that go past the right
edge of the popup box.

cause: the labels are long: "Contact code (the chat only)" plus " on
SERVER" (`contact_label` in `crates/im-gui/src/model/members.rs`), the
invitation label with its server, and the reason of an off item
(`AccessProblem::NoAccess.description()`). the popup (`popup` in
`crates/im-gui/src/views/mod.rs`, gpui-component `PopupMenu`) has a width
of its own and does not wrap or grow for them.

proposed fix: short menu labels ("Contact code", "Invitation with access",
"Enter a code", "New group…") and the server and the reason on a second
muted line of the item, or a menu width from the longest label up to the
window width, with wrap of the reason. add a view check with a long server
name in a narrow window.

## the hint of a command goes away at the space after its name

found on 2026-11-21 in `im` (terminal), branch `feat/gateways-d`.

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

found on 2026-11-21 in `im-gui`, branch `feat/gateways-d`.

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

found on 2026-11-21 in `im` (terminal), branch `feat/gateways-d`.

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
spent start budget; the line does not tell which. the text "invite from
DATE" is also not clear: it must say "no invitations left; the next one on
DATE" (and "N invitations left" when there are some).

the GUI shows the same text (owner, 2026-11-21): the Info panel of a group,
section "Servers, invitations left", has the row "174.138.2.230 invite from
2026-11-28". under a heading "invitations left" a person expects a number
and does not see that it is 0. the text comes from `balance_text` in
[`text.rs`](crates/im-app/src/text.rs), which both clients use, so one fix
changes both. a better row: "0 left, next on 2026-11-28", and "3 left" when
there are some.

cause:

- step 1 is not found yet. the notice (`note_asks`) and the answer
  (`answer_ask`, both in `crates/im-app/src/state.rs`) read the same
  snapshot and the same filter (open, not own; `offer == mine`), and the
  chat was the same. something changed between the two tries; to find with
  a test that repeats the steps (is the chat a group or a direct chat, how
  dave's profile started, whether a sync came between). the backlog item
  "no end-to-end test of an ask in a direct chat from a profile with no
  access" is the same gap.
- step 2: bob's invitation budget on the server is 0. the server gives 3
  invitations at the start (`--invite-start`), one more each 7 days
  (`--invite-refill-days`) up to 20, and an invited person gets none in its
  first 7 days (`--invite-delay-days`). a `/contact access` code spends one
  at once, also when nobody uses it.
- the notice offers `/access accept` with no check of the budget, so the
  person learns only after the try that the action cannot work.

proposed fix:

- find and fix step 1 with an end-to-end test of the steps (dave asks in
  the chat, bob answers at once, and after a sync).
- the notice and the GUI bar read the balance: with a budget of 0 they say
  "dave asks for access to the server. You have no invitations left now;
  the next one comes in N days. /access refuse", and the accept is off with
  that reason (the GUI shows the off button with its reason).
- the refusal of an accept names the next refill time and how to get more
  (the operator of the server).
- the docs say in one place what the invitation budget is and what spends
  it.

## Devices and About in the main menu go grey while the "+" menu is open

found on 2026-11-21 in `im-gui`, `master` (`9770389`).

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

## an invited person gets access but cannot invite, and does not learn why

found on 2026-11-21 in `im-gui`.

what a person sees: alice started by a voucher. bob asks alice for access
in a chat, and alice accepts. bob then asks again and sees "You already
have access to this server". in the "+" menu, "Invitation with access"
stays off. bob does not know that the access works, or when he can invite.

cause:

- the access works. the text comes from `ask_access`
  ([`asks.rs`](crates/im-core/src/client/asks.rs), the check
  `AccessProblem::HasAccess`): bob asked again on a server where he has a
  registration. after the redeem of a grant, no line tells bob "you have
  access to this server now".
- the menu item is off by design: a registration from an invitation gets no
  invitation for `--invite-delay-days` (default 7); a voucher registration
  has no delay ([protocol](docs/protocol.md), "budgets").
  `access_invitation` in [`members.rs`](crates/im-gui/src/model/members.rs)
  turns the item off at a balance of 0.
- the reason of the off item is "You have no invitations left on this
  server now; the next one comes on DATE". a new person reads it as "I
  spent them", but bob spent nothing. the client cannot tell the delay from
  a spent budget: `GatewayView.invite_balance` holds only the count and
  `next_at`.

proposed fix:

- after the redeem of a grant, the chat shows "You have access to SERVER
  now" (and, in the delay, "you can invite from DATE").
- the ask control is not offered on a gateway where the profile has a
  registration, so the second ask does not happen.
- the reason of the off item names the delay: "a new member can invite from
  DATE". for this, the server tells the end of the delay (or the client
  keeps the time of its redeem by a right) and `GatewayView` carries it.
- a live check can use `imd --invite-delay-days 0` (default 7), so that an
  invited person invites at once.
- see also "bob cannot accept the access ask of dave in the terminal": the
  same texts of the balance.

## the note of a joiner by a one-time code is lost

found on 2026-11-21 in `im-gui`.

what a person sees: bob accepts an invitation to a group and types a note
for the person who invited him. the inviter never sees the note.

cause (confirmed: the code was one-time): the note reaches the inviter and
stays in `StoredRequest`, but a request of a one-time code
(`InviteKind::Once`) has `auto: true` (`auto_admits` in
[`group.rs`](crates/im-core/src/client/group.rs)). it is admitted with no
decision, and the lists of requests skip each `auto` request
(`filter(|r| !r.auto)` in `approve` and in the view). the
[design of stage D](docs/superpowers/specs/2026-11-20-gateways-d-design.md)
says that the note serves only the approval and does not stay. a one-time
code has no approval, so nobody sees the note, but the join form still asks
for one. this is a gap of the design.

fix (owner, 2026-11-21): a one-time group code asks for no note.

- `CodePreview::Group` ([`client.rs`](crates/im-core/src/client.rs),
  `preview_code`) also tells if the code admits at once
  (`InviteKind::Once`).
- GUI "Enter a code" ([`new_chat.rs`](crates/im-gui/src/views/new_chat.rs))
  shows the note field only for a group link code.
- terminal: `/join CODE NOTE` with a one-time code is refused with "This
  code admits you at once; nobody reads a note" and posts nothing;
  `/join CODE` works.
- core: `join_with_note` refuses a note for a one-time code, so that no
  client sends a note that nobody reads.
- the design of stage D and the [protocol](docs/protocol.md) say that the
  note is for a link code only.

## Enter does not save a new group title in the GUI

found on 2026-11-21 in `im-gui`.

what a person sees: in the Info panel of a group, a person types a new
title and presses Enter. nothing happens. the title changes only after a
click on the button.

cause: the field `title` in [`info.rs`](crates/im-gui/src/views/info.rs)
has no subscription for `InputEvent::PressEnter`. the fields of the rename
sheet, of the alias, of the own name, and of the chat name have one.
`submit_title` ([`group_info.rs`](crates/im-gui/src/views/group_info.rs))
runs only from the button. the test `the_title_field_performs_title` calls
`submit_title` directly, so it does not see the defect.

proposed fix: subscribe to `PressEnter` of `title` and call `submit_title`,
as for the other fields. a GPUI test types a title, sends Enter, and
expects the action `Title`.

## each chat shows "offline" when one server of the profile is down

found on 2026-11-21 in the GUI, a build of branch `feat/ios-client`
(`57b7085`); the code is the same on `master`.

what a person sees: bob had a profile on server 1. alice sent bob an
invitation to server 2, and bob accepted it. the chats on server 2 work:
messages go and come. but the header of each chat says "offline". server 1
of bob is off.

cause (from the code; the log of bob is not checked yet):

- the flag `online` is one for the whole profile. the worker sets it from
  the result of the whole sync pass: `sync_online` in
  [`worker.rs`](crates/im-app/src/worker.rs) is true only when
  `Client::sync` has no error, or when the error is a known `Problem`.
- `pass` in [`sync.rs`](crates/im-core/src/client/sync.rs) goes through all
  gateways and chats (`refresh_due`, `sync_self`, `flush`, each chat) and
  returns the first error. a connect to server 1 fails on each pass with a
  network error. that error is not a `ServiceError` or a `ClientProblem`,
  so `Problem::from_error` gives `None`, and `online` is false.
- `header_lines` in [`header.rs`](crates/im-gui/src/model/header.rs) shows
  "offline" in each chat when the flag is false. the state of each gateway
  exists (`Mailboxes::end_pass`, `GatewayView.problem`), but the header
  does not use it.

proposed fix:

- the header of a chat says "offline" only when the gateway of that chat is
  down (`GatewayView.problem` of the gateway of the chat).
- the status of the profile says "online" when at least one gateway works,
  and the status sheet names each gateway that is down.
- a test: two gateways, one off; the chat on the working gateway is not
  "offline", the chat on the gateway that is off is.
- check with the log of bob (`-v --log-file PATH`): each `sync` line has
  `online=false` and a connect error to server 1.

related: no screen and no core call removes a gateway from a profile, so a
server that is off for good stays in each pass.

## a chat on a server that is down cannot be deleted

found on 2026-11-21 in the GUI, a build of branch `feat/ios-client`
(`57b7085`); the code is the same on `master`.

what a person sees: the server of a chat is off. the person deletes the
chat; the delete fails, and the chat stays. a retry fails again as long as
the server is off, so a chat on a server that is off for good cannot be
deleted.

cause: the delete first tells the others on the server, and only then
deletes the chat on the device (both in
[`group.rs`](crates/im-core/src/client/group.rs)):

- direct chat, `leave_direct`: a ready chat seals a `Left` record and
  appends it to the gateway of the chat with `?`; `delete_and_tell` runs
  only after a good append. the comment says it: "a failed append keeps the
  chat, and the person can try again".
- group, `leave`: with other members and a write token, the remove
  proposals of each own leaf go to the gateway with `?` before
  `delete_and_tell`.

the retry is correct for a short break, but not for a server that does not
come back.

proposed fix (the owner picked way 2 on 2026-11-21, for part 0 of stage E;
way 1 is not planned):

1. delete at once, tell later: the delete on the device always works. the
   sealed `Left` record or the remove proposals go to an outbox of the
   gateway that does not need the chat or its keys; they go out when the
   server comes back. the own devices already have a like path
   (`departing`, `departure_out`, `depart` in sync).
1. try first; on a failure, offer "Delete on this device only". the peer
   then sees no "left" line, and a group keeps the own leaf until a manager
   removes it; the screen must say this.

a test: the gateway of a direct chat and of a group is off; the delete
removes the chat on the device.

if the server never comes back, the peer cannot get the "left" line in any
way, so the delete on the device alone loses nothing. the full answer for a
server that is off for good is the removal of the server from the profile
([backlog](docs/backlog.md), "remove a server from a profile").

## the Info of a chat lists each server of the profile

found on 2026-11-21 in the GUI.

what a person sees: the person opens the Info of a chat. under "Servers,
invitations left" the panel lists each server of the profile with its
invitations, also the servers that have no relation to this chat. the
person expects to see only the server of this chat.

cause: the Info panel ([`info.rs`](crates/im-gui/src/views/info.rs), the
block "The servers of the profile and their invitations left") calls
`gateway_lines` of [`text.rs`](crates/im-app/src/text.rs), which gives a
line for each registered gateway of the snapshot. it does not filter by the
gateway of the chat (`ChatView.gateway`). the same `gateway_lines` is
correct in the Status sheet of the GUI and in the terminal `/status`: they
describe the whole profile.

proposed fix:

- the Info of a chat shows one row: the server of this chat and its
  invitations (`chat_balance` in
  [`members.rs`](crates/im-gui/src/model/members.rs) already finds it),
  with a heading in the singular ("Server of this chat").
- the full list stays in the Status sheet.
- the row uses the per-gateway state, so that it can say "offline" for this
  server only (see "each chat shows "offline" when one server of the
  profile is down").
- the match is by the shown name (`gateway.name == chat.gateway`); a
  gateway ID in `ChatView` is safer, because two gateways can have the same
  name.
- a view test: a profile with two gateways; the Info of a chat on one of
  them shows only that one.
