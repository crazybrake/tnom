# GUI requests of 2026-11-09

## status and scope

the owner approved this design in conversation on 2026-11-09. it covers
five requests from `docs/backlog.md`, section "GUI requests of
2026-11-09". all of them change only `im-gui`; no protocol, core, or
terminal change is in scope.

out of scope:

- rights for one member: they are in the backlog and need a core
  change. "rights" in this design means the role of a member.
- reply to a message: a later spec.

## 1. chat menu

the chat menu opens in the chat list (right click), at `⋯` in the
header, and with Shift-F10. a click on the chat header already opens
Info, so the menu has no Info item.

items, in this order:

1. Open in New Window: only in the main window and for a ready chat.
2. Rename…: opens a small sheet with one field that holds the shown
   name. Enter or the Rename button sets the local name; an empty field
   resets it (`Action::Rename("")`).
3. Reset name: only when the chat has a local name (the label differs
   from the group title of a group). it sends `Action::Rename("")`.
4. a separator.
5. Leave the group (a group) or Delete the chat (a direct chat), in the
   danger color. it opens the same confirmation sheet as Info and then
   sends `Action::Leave { confirmed: true }`.

the model is `model/chat_menu.rs` (`ChatAction`, `chat_menu`); the view
is `views/chat_menu.rs`.

## 2. Info: buttons beside their fields

in the chat Info (`views/info.rs`) and the group Info
(`views/group_info.rs`), each button that applies a field (Rename, Set
title, Set name, Set alias) stands on the same row as its field, at the
right. the label of the field stays above the row. a narrow panel keeps
the row: the field shrinks, the button keeps its width.

## 3. member menu from the feed

in a group feed, a click on the sender name of a bubble opens a member
menu at the name. the own messages and the messages of a former member
(no longer in `members`) have no menu.

the menu has:

- a header with the local name, the own name in grey (with `!` on a
  clash), and the alias if there is one.
- Set alias…, Remove alias (with an alias), Role ▸ (with `GRANT`), and
  Remove from group (with `REMOVE`): the items of `member_menu` in
  `model/members.rs`, so the feed and the group Info agree.
- More…: opens a member sheet.

the member sheet (a modal card over the window, Esc closes it) shows:

- the local name and the own name.
- the alias field with a Set button on the same row; an empty field
  removes the alias.
- the role, with a choice of role when the own role has `GRANT`.
- the verification state and a Verify button.
- Remove from group, with `REMOVE`, after a confirmation.

each action goes through the existing actions (`AliasOf`, `SetRoleOf`,
`RemoveMember`, `ShowVerify`), so the core checks the rights again.

## 4. composer without a focus ring

the message field draws no focus ring. the blinking caret shows the
focus. other fields keep their ring.

## 5. date while the feed scrolls

while a person scrolls the feed by hand, a pill with the date of the top
visible row shows at the top center of the feed, in the style of the
date row. two seconds after the last scroll it fades out. a jump to a
search hit, a new message, or the open of a chat does not show it.

the date of the top row comes from a model function over the feed rows
and the index of the top visible row, so a unit test covers it.

## testing

- model tests: the chat menu items for a direct chat, a group, a
  pending chat, a chat with and without a local name, and a secondary
  window; the member menu header and items by own rights; the date of
  the top row for rows with day rows, events, and bubbles.
- gpui tests: Rename… and Reset name send their actions; Leave asks
  first; a click on a sender name opens the member menu, and More…
  opens the sheet; the own name has no menu.
- the GUI stand (`tools/gui-stand`) draws each change, and the
  pictures are read before the work is called done.
- `docs/evidence/gui-manual-check.md` gets the scroll date and the
  member menu, which need a person.

## links and references

- [backlog](../../backlog.md)
- [GUI redesign spec](2026-11-08-gui-redesign-design.md)
- [feature map](../../features.md)
