# manual check of im-gui

the owner runs this list on a Mac with Touch ID. the tests cannot see
a window, a finger, or an input method. fill the result field with
pass or fail and a note. save a screenshot and write its path.

result values: pass, fail, or not run.

## 1. first start with a server code

run `imd --setup` and copy the `Server code:`. start `im-gui -p NEW`.
Welcome, Start, Paste, Continue. make a password. the window shows "Use
Touch ID to open im?". answer "Use Touch ID". `gui.json` has
`"touch_id":true`; Keychain Access has the item `im`.

- result:
- screenshot:

## 2. a bad server code

change one character: the screen stays with "The server code has a typing
error; copy it again".

- result:
- screenshot:

## 3. the Advanced form

endpoint, pin, and enrollment from `imd --setup` give the same result as
the code.

- result:
- screenshot:

## 4. Touch ID restart

restart: the prompt "unlock your im profile" shows. a good finger opens the
chat list with no password.

- result:
- screenshot:

## 5. cancelled Touch ID

cancel the prompt: the password field shows with no error. type the
password; the profile opens and the Keychain entry is saved again.

- result:
- screenshot:

## 6. busy profile with `im` open

open the profile in `im`, then start `im-gui`. after the finger the screen
says "The profile is open in another im client; close it first". close
`im`, press "Try again": the profile opens, and the Keychain entry stays.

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

## 9. direct chat with `im`

`+ New` > "Invite a person": the code, the QR code (a phone reads it),
"Copy". `/join CODE` in `im`: the chat opens on both sides. paste an `im1:`
code in the composer: the "Enter a code" sheet opens, and "Accept" joins.

- result:
- screenshot:

## 10. send and receive

send to `im` on another profile: the field clears after the send. receive:
the feed sticks to the bottom, and the unread count and the preview update.
receipts go from a clock to one check to two checks.

- result:
- screenshot:

## 11. verification

Info > Verify on both sides: Emoji, Words, and Code match `/verify` in
`im`. "They match" removes the banner.

- result:
- screenshot:

## 12. deletion

right click an own message > "Delete for all" > confirm. `im` shows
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

Cmd-F, a word, Enter, Up, Down, Esc. rename in Info. the Status button
shows the profile path, server, and version.

- result:
- screenshot:

## 20. connection dot and toasts

stop the server: the dot goes red "offline". a toast goes away after about
4 s.

- result:
- screenshot:

## 21. themes and glyphs

light and dark themes: bubble and banner colors are legible. the glyphs of
the delivery marks show in the system font.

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

Cmd-Q quits the app and releases the profile: `im` opens it.

- result:
- screenshot:

## 25. closing the window keeps sync

close the window with a chat open. send a message from `im` on another
profile: it arrives after the Dock click, and the chat shows no gap.

- result:
- screenshot:

## links and references

- `docs/superpowers/specs/2026-11-07-gui-macos-design.md`
- `docs/threat-model.md`
- `crates/im-evidence/tests/shared_profile.rs`
