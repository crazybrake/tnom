# native iOS participant screen

## approved design

on 2026-12-10 the owner approved a full-screen UIKit participant screen.
tapping a sender name opens it directly with a horizontal push transition.
the Back button and interactive swipe return to the exact source screen.
the native Info member menu also routes to this screen rather than the old
GPUI participant dialogs. desktop behavior stays unchanged.

the screen uses native grouped lists, system text sizes, an avatar, names,
alias, role, verification, access actions, and removal when allowed. Alias
opens a native editing page with immediate field focus, Return/Save, and
standard editing. Verify opens a native page with Emoji/Words/Code and They
match. roles use a native selection list. removal and ownership transfer
use explicit UIKit confirmations. disabled access actions retain their
reasons. there is no chat Send control on these pages.

## boundaries and lifecycle

Rust remains the authority for chat/member identity, permissions, disabled
reasons, commands, verification codes, and live state. UIKit only renders
in-memory snapshots and sends typed action codes with the bound token.
action validation rechecks the current chat, member, and permissions. chat
switches, member disappearance, profile lock, and logout invalidate the
screen. role/alias/status changes refresh it. no UI callback waits for
network, disk, or a worker lock. no plaintext persistence is added.

navigation uses a UIKit navigation stack above the existing GPUI content.
return retains the chat position and draft. an open message keyboard is
restored only after returning to the source; viewing a profile does not
open it. native child pages support Back, swipe, Esc, external keyboard
focus, and Dynamic Type. alias editing opens the software keyboard.

## verification

named Rust regressions cover source binding, current permission checks,
profile lifecycle, alias commands, verification target, and draft/keyboard
restoration. native simulator tests cover opening, alias Return/Save,
verification, role/removal confirmations, swipe-back, large text, portrait,
and landscape. a device build is installed in place without launch. the
existing participant-sheet layout defect is removed when replaced. release
0.1 scope is unchanged; iOS is outside it.
