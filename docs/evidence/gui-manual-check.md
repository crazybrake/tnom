# manual check of tnom-gui

the owner runs this list on a Mac with Touch ID. the tests cannot see a
window, a finger, or an input method. fill the result field with pass or
fail and a note. save a screenshot and write its path.

result values: pass, fail, or not run.

## 1. first start with a server code

run `tnomd --setup` and copy the `Server code:`. start `tnom-gui -p NEW`.
Welcome, Start, Paste, Continue. make a password. the window shows "Use
Touch ID to open tnom?". answer "Use Touch ID". `gui.json` has
`"touch_id":true`; Keychain Access has the item `tnom`.

- result:
- screenshot:

## 2. a bad server code

change one character: the screen stays with "The server code has a typing
error; copy it again".

- result:
- screenshot:

## 3. the Advanced form

endpoint, pin, and enrollment from `tnomd --setup` give the same result as
the code.

- result:
- screenshot:

## 4. Touch ID restart

restart: the prompt "unlock your tnom profile" shows. a good finger opens
the chat list with no password.

- result:
- screenshot:

## 5. cancelled Touch ID

cancel the prompt: the password field shows with no error. type the
password; the profile opens and the Keychain entry is saved again.

- result:
- screenshot:

## 6. busy profile with `tnom` open

open the profile in `tnom`, then start `tnom-gui`. after the finger the
screen says "The profile is open in another client; close it first". close
`tnom`, press "Try again": the profile opens, and the Keychain entry stays.

- result:
- screenshot:

## 7. wrong saved password

change the Keychain item by hand and restart: the password field shows.
after a typed unlock the item has the good password.

- result:
- screenshot:

## 8. no Touch ID on the Mac

with `touch_id` on and Touch ID off in System Settings: the field shows
"Touch ID is not available; enter the password".

- result:
- screenshot:

## 9. direct chat with `tnom`

`+ New` > "Contact code (the chat only)": the code, the QR code (a phone
reads it), "Copy". `+ New` > "Invitation with access (uses 1 of N)" makes a
personal code (24 hours) that a clean profile takes in the first-start
form; the choice is off, with the reason, at 0 invitations. `/join CODE` in
`tnom`: the chat opens on both sides. paste an `im1:` code in the composer:
the "Enter a code" sheet opens, and "Accept" joins.

- result:
- screenshot:

## 10. send and receive

send to `tnom` on another profile: the field clears after the send.
receive: the feed sticks to the bottom, and the unread count and the
preview update. receipts go from a clock to one check to two checks.

- result:
- screenshot:

## 11. verification

Info > Verify on both sides: Emoji, Words, and Code match `/verify` in
`tnom`. "They match" removes the banner.

- result:
- screenshot:

## 12. deletion

right click an own message > "Delete for all" > confirm. `tnom` shows
"Message deleted".

- result:
- screenshot:

## 13. 1000-message scroll

scroll a chat with 1000 messages: momentum and the place kept after a chat
switch. the "Newest" button appears.

- result:
- screenshot:

## 14. 120 Hz scroll smoothness

on a 120 Hz display the scroll of the 1000-message chat has no visible
stutter.

- result:
- screenshot:

## 15. IME input

Russian layout and the emoji picker work in the composer and in the search
field. Enter during IME composition does not send.

- result:
- screenshot:

## 16. 32768-byte message

send and receive one: the bubble wraps, and the scroll stays smooth.

- result:
- screenshot:

## 17. composer keys

Shift-Enter adds a line and Enter sends. Up in an empty composer shows the
last sent text. Cmd-K focuses the search.

- result:
- screenshot:

## 18. code pastes

paste a server code in the composer: the refusal shows.

- result:
- screenshot:

## 19. search, rename, and Status

Cmd-F or the search button, a word, Enter, Up, Down, Esc. a click on the
chat title opens Info; rename there. a click on the connection state in the
list header, or Cmd-comma, shows the profile path, server, and version.

- result:
- screenshot:

## 20. connection dot and toasts

stop the server: the dot goes red "offline". a toast goes away after about
4 s.

- result:
- screenshot:

## 21. themes and glyphs

light and dark themes: bubble, banner, and avatar colors are legible. the
clock and check icons of the delivery marks are sharp at each size.

- result:
- screenshot:

## 22. Touch ID prompt text

the prompt text reads well and names im.

- result:
- screenshot:

## 23. window close and Dock

close the window, then click the Dock icon: a new window opens and starts
the flow again. on the password screen too.

- result:
- screenshot:

## 24. Cmd-Q

Cmd-Q quits the app and releases the profile: `tnom` opens it.

- result:
- screenshot:

## 25. closing the window keeps sync

close the window with a chat open. send a message from `tnom` on another
profile: it arrives after the Dock click, and the chat shows no gap.

- result:
- screenshot:

## 26. no mouse from start to a sent message

put the mouse away. start `tnom-gui`, unlock, and with the keys only: Esc
to the list, Down to a chat, Enter, type, Enter to send, Shift-Tab to the
feed, Up to a message, Enter for its menu, Esc, Tab to the header, Space
for the chat menu, Down to Info, Enter, Esc. a focus ring shows each step.

- result:
- screenshot:

## 27. width change with an open chat and an open search

open a chat and Cmd-F with a word. make the window narrow: only the chat
shows, with `‹` and the unread count. make it wide: the list comes back
with the chat selected. the search and the draft stay at each step. with no
open chat, the list fills the window at each width.

- result:
- screenshot:

## 28. two windows with two chats

right click a chat, "Open in New Window". the main window goes back to the
list. open the same chat again: its window comes to the front, and no third
window opens. send and read in both windows. delete the chat from the
server side or leave it: its window closes and the main window shows "The
chat is gone, so its window closed".

- result:
- screenshot:

## 29. group info by role

open the info of one group as an owner, an admin, and a reader. the owner
sees members, invite, invitations, requests, title, admin rights, and
Leave; the admin sees what the admin rights allow; the reader sees members,
my name, and Leave. make a member admin, set and remove an alias, approve a
request, and leave with an owner: the hint asks to give the owner role
first.

- result:
- screenshot:

## 30. group events

in a group of three, add a member, make a member admin, change the title,
and remove a member. each member sees a grey line in the center for each
change, with `You` for itself. Up and Down in the feed and the message menu
skip the lines.

- result:
- screenshot:

## 31. delete a direct chat

open the info of a direct chat and press "Delete the chat", then Delete.
the chat goes from the list. the peer sees "The other person left the
chat", cannot send, and can delete the chat too.

- result:
- screenshot:

## 32. chat menu on another chat

open chat A. right click chat B in the list and choose Rename…; enter a
name. chat B opens and gets the name; chat A keeps its name. right click a
renamed group, choose Reset Name: the title shows again. choose Leave the
Group: the confirmation shows first.

- result:
- screenshot:

## 33. member menu and sheet from the feed

in a group, click the sender name of a message from another member. the
menu shows the names and the member actions. choose More…: the member sheet
shows the alias field with Set on its row, the role, the verification, and
Remove. set an alias; the feed shows it. the own messages and the messages
of a former member open no menu.

- result:
- screenshot:

## 34. date pill on a trackpad

open a chat with messages of more than one day. scroll with two fingers: a
pill with the date of the top row shows at the top. two seconds after the
scroll stops it fades out. a search jump and a new message show no pill.
the composer shows no focus ring.

- result:
- screenshot:

## 35. the Settings window

open the app menu "Trust No One" and choose "Settings…" ("Devices…" in
builds before 2026-12-25). the window lists this device with "this device"
and "primary". click "Link a device", the password field has the focus (a
typed key does not go to the chat); type the password: the QR code, the
text code, Copy, and "expires in N min" show. Copy puts the code on the
clipboard only when you click it. close the window and open it again: the
code is gone until you link again. on a second profile, start a link to the
code; the first window shows "NAME wants to link. Compare the code on both
screens" with the same number as the new device. "They match" links,
"Cancel" does not. a new profile with no chat shows "Link to my other
device": paste the code, name the device, and compare the number. the lists
of chats that wait show "joins soon", "waits until PERSON opens the new
version once", "read only on this device", or, after a restore, "waits
until another member writes". on a device that is not the primary, the
window has no "Link a device" and says "Link a new device on NAME."

- result: pass (owner, 2026-11-12, two profiles)
- screenshot:

## 36. the About window

open the app menu and choose "About NAME" (first item, above "Settings…").
the window shows the name, and "Version X.Y.Z (build HASH)"; the hash is
the short git hash of the build, with "-dirty" for a build from a changed
tree. Copy puts that line on the clipboard. Close and Escape close the
window.

- result: pass (owner, 2026-11-12, two profiles)
- screenshot:

## links and references

- `docs/superpowers/specs/2026-11-07-gui-macos-design.md`
- `docs/superpowers/specs/2026-11-08-gui-redesign-design.md`
- `docs/threat-model.md`
- `crates/im-evidence/tests/shared_profile.rs`
