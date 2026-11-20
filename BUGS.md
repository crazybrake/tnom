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
