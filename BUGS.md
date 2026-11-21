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

not reproduced in tests (part 0 of stage E, 2026-11-21): a real Enter key
in the password field unlocks on the first try, after a cancelled Touch ID,
and after a wrong password (`enter_in_the_password_field_unlocks`,
`enter_unlocks_after_a_cancelled_touch_id`,
`enter_unlocks_again_after_a_wrong_password` in
`crates/im-gui/src/views/root.rs`). the owner's exact steps are needed: the
first start or an open profile, Touch ID on or off, the keyboard layout,
and the branch of the build.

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
- the reason of the off item names the delay. part 0 of stage E added a
  general sentence ("A new member gets the first one some days after the
  join."); the exact day of the end of the delay still needs: for this, the
  server tells the end of the delay (or the client keeps the time of its
  redeem by a right) and `GatewayView` carries it.
- a live check can use `imd --invite-delay-days 0` (default 7), so that an
  invited person invites at once.
- see also "bob cannot accept the access ask of dave in the terminal".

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

## the GUI dies when its terminal closes

found on 2026-11-21 in `im-gui`, started from a terminal.

what a person sees: the person starts `im-gui` from a terminal in the
background (`im-gui &`, or several copies for several profiles). when the
terminal window closes, each GUI copy that it started quits at once. a GUI
cannot stay open after its terminal closes, except with `nohup`.

cause (not checked yet): a program that a shell starts stays in the session
of that terminal. when the terminal closes, the shell gets SIGHUP and sends
it to its jobs, and the default action of SIGHUP ends the process. `im-gui`
sets no handler for SIGHUP and does not leave the session of the terminal
(no `rg` hit for `SIGHUP` or `setsid` in `crates/im-gui`).

proposed fix: at the start of `im-gui`, before the window opens, leave the
terminal: ignore SIGHUP (`signal(SIGHUP, SIG_IGN)`), or start a new session
(`setsid`), so that a window app does not end with its terminal, as a Mac
app from the Dock does not. keep the log of a GUI in a file when the
terminal is gone (`--log-file`), because standard output then goes nowhere.
a check: start two GUI copies from a terminal, close the terminal, and see
both windows stay.

## the iPhone camera opens an invitation QR code in Messages

found on 2026-11-21: the QR code of an invitation in `im-gui`, read with
the camera of an iPhone.

what a person sees: the camera reads the QR code and offers "Open in
Messages". the code does not go to our app, and a tap opens Messages, which
has nothing to do with it.

cause: each code starts with `im:`, and iOS registers `im:` as the URL
scheme of iMessage. the camera treats the text of the QR code as a link of
that scheme.

proposed fix: the owner decided on 2026-11-21 that `im:` changes to a more
unique prefix (way 2 below); the choice goes with the product name. way 1
stays only as a stopgap.

- the QR code holds the code with no `im:` prefix (the envelope inside has
  its own magic, `IMINV010` and the others), and each code field takes a
  code with or without the prefix. the camera then offers to copy the text.
- or a prefix of our own that no other app holds, chosen with the product
  name ([backlog](docs/backlog.md), "product name"); the iOS client can
  then register it, so that a tap opens our app.
- a test: the QR text of each code kind has no `im:`, and the code fields
  read it.
