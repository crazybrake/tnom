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
camera cannot read it.

cause: not checked yet. a guess: the QR code has a fixed module of 4 px
(`MODULE` in `crates/im-gui/src/views/new_chat.rs`, `qr_code`), so its side
is the module count times 4 px and does not shrink. the sheet is 440 px
wide with `max_w_full` and padding, and a window can be 360 px wide
(`MIN_WIDTH`). the code envelope of stage D makes codes longer (a direct
code is about 560 characters), so the QR code has more modules than before.

proposed fix: size the module from the free width of the sheet (the side
fits the sheet width minus the padding, with a lower limit of 2 px for each
module), and keep the quiet zone. add a view check of a narrow width.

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
