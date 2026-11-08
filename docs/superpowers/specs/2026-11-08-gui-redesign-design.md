# graphical client redesign

## status and scope

the owner approved this design in conversation on 2026-11-08. the written
spec needs owner review before the implementation plan starts.

the first `im-gui` has a fixed layout of three columns, few icons, and
few chat actions. this design gives it an adaptive layout of one main
window, a chat menu, a selection of messages, and settings, in the style
of Telegram Desktop.

the work has four phases. each phase gets its own implementation plan.
this spec gives the requirements of all phases and the full design of
phase A. phases B, C, and D get a design section in this file before
their plans start.

| phase | content |
| --- | --- |
| A | layout, navigation, keys, chat header, windows, theme tokens |
| B | chat actions: pin, mute, read marks, clear, delete; core support |
| C | selection of messages: copy and delete |
| D | settings: appearance, language, status, storage cleanup, lock |

out of scope:

- more than one device for one account. see
  [backlog](../../backlog.md), "more devices for one account".
- VoiceOver and other screen readers. the normal interface and full
  keyboard control are necessary; a screen reader is not.
- replies, quotes, forwards, and attachments. they change the protocol.
- restore of secondary windows after a restart.

## requirements

### all phases

1. the app has one main window. it shows the current chat or the chat
   list.
1. the chat list shows next to the chat only when the window is wide
   enough. in a narrow window only one panel shows.
1. Left arrow and Esc go back to the chat list.
1. a right click on a chat in the list opens the chat menu: open in a new
   window, pin or unpin, mute or unmute, mark as read or unread, info,
   clear history, delete chat.
1. the chat header has two buttons at the right: search, and `⋯` with the
   same chat menu.
1. a person can select any number of messages, then copy them with date,
   time, and author, or delete them.
1. settings have the sections appearance (look, language, theme),
   status, storage cleanup, lock, Touch ID, and profiles.
1. each function works with the keyboard alone, without a mouse.
1. both clients `im` and `im-gui` show texts in English and Russian.

### rights for clear and delete

| who | clear history | delete chat |
| --- | --- | --- |
| member of a group | on this device | on this device; this is leave |
| admin with the right `wipe` | on this device or for all | same |
| owner | on this device or for all | same |
| direct chat | on this device or for both | same |

"for all" is a signed commit in the group log. the server then removes
the log and the ciphertexts, and honest clients remove their copy. the
owner gives `wipe` to the admin role with `/rights`, as the other admin
rights. the confirmation says that a changed client or a screenshot keeps
a copy. this agrees with "Delete for all" in the threat model.

### language

the texts of `im-app` (errors, banners, hints) and of `im-gui` move to
one catalog in Fluent (`.ftl`) files. the first languages are English and
Russian. a new language is one more file.

### lock

`Cmd-L` is not used: on a Windows keyboard the Cmd place has the Win key,
and Win-L locks Windows. the app locks:

- with the menu item "Lock im";
- with `Cmd-Shift-L` (`Ctrl-Shift-L` on Windows and Linux), which a
  person can change;
- when the system locks the screen, sleeps, or starts the screen saver;
- after an idle time from settings.

## phase A design

### layout

the window has two modes, not three columns.

- two panels: the chat list at the left, the current chat at the right.
  this mode shows when a chat is open and the width is at least the list
  width plus 380 pt. with the default list width this is 680 pt.
- one panel: the chat list or the chat.
- when no chat is open, the list fills the window at each width. there is
  no "select a chat" screen.
- the minimum window size is 360 x 480 pt.
- a person can drag the list border from 240 to 420 pt. the default is
  300 pt. `gui.json` keeps the width.

in one panel mode:

- to open a chat replaces the list with the chat.
- the chat header has `‹` at the left with the unread count of the other
  chats.
- `‹`, Left arrow, and Esc go back to the list (see "keys"). the list
  cursor is on the chat that was open.

when the width changes:

- narrow to wide: the open chat stays, and the list shows at the left
  with that chat selected.
- wide to narrow: the open chat shows; with no open chat the list shows.
- the draft, the scroll place, and the search stay. they live in
  `ViewState`, not in a view.

the info panel (members, invitations, roles):

- at 1000 pt or more it is a third column of 300 pt at the right.
- below 1000 pt it covers the feed, with `‹` to go back.
- a click on the chat title or avatar, `Cmd-I`, or the chat menu opens
  it.

`model/layout.rs` is a pure function from the window width, the list
width, the open chat, the narrow mode panel, and the info state to the
visible panels. tests cover each change above without a window.

### keys

the window has four focus zones: the chat list with its search field, the
chat header, the feed, and the composer. Tab and Shift-Tab move between
zones and items. a focus ring always shows during keyboard use.

Esc closes the top layer, one per press:

1. a menu or a dialog;
1. the chat search;
1. the message selection (phase C);
1. the info panel over the feed;
1. in one panel mode: back to the list; in two panel mode: focus to the
   list.

Esc never clears the composer. the draft stays.

Left arrow goes back to the list only when the composer is empty or has no
focus. in text it moves the cursor.

in the chat list:

| key | action |
| --- | --- |
| Up, Down | move the selection |
| Home, End | first and last chat |
| Enter, Right arrow | open the chat, focus to the composer |
| a letter | start the chat search with that letter |

in the feed:

- Shift-Tab from the composer goes to the feed.
- Up and Down move between messages. Enter or Shift-F10 opens the
  message menu. Esc goes back to the composer.
- Up in an empty composer recalls sent input, as now.

global keys. `Cmd` on macOS is `Ctrl` on Windows and Linux. one table
gives each key with the primary modifier.

| key | action |
| --- | --- |
| `Cmd-K` | quick switch to a chat |
| `Cmd-1` to `Cmd-9` | pinned chats; before phase B the first nine |
| `Ctrl-Tab`, `Ctrl-Shift-Tab` | next and previous chat in the list |
| `Cmd-F` | search in the chat |
| `Cmd-I` | info panel |
| `Cmd-,` | settings |
| `Shift-F10` | menu of the chat or message in focus |
| `Cmd-W` | close the window |
| `Cmd-Shift-L` | lock (phase D) |

Tab to `⋯` and Space also open the chat menu.

`model/keys.rs` maps a key and the focus state to an action, and resolves
Esc with the layer stack. tests cover each row of the tables above.

### chat header

the header is 52 pt high.

- left: `‹` with a count (one panel mode only), the avatar, the chat
  title, and a grey subtitle: the member count, "not verified" in yellow,
  or "offline".
- right: the search button (`Cmd-F`) and `⋯` with the chat menu. the
  search bar shows below the header.
- a click on the title or avatar opens the info panel.

icons come from Lucide (SVG, ISC license). only the necessary icons go to
`crates/im-gui/assets/`. they take the theme colors.

an avatar is a circle with one or two letters of the title. the color
comes from the chat identifier, and for a member from the member key, not
from the name. a new name thus does not give a new color.

### chat menu

the same menu opens with a right click in the list, with `⋯`, and with
Shift-F10:

```text
Open in New Window
Pin / Unpin
Mute >  1 hour | 8 hours | 1 day | Forever
Unmute
Mark as Read / Mark as Unread
---------
Info
---------
Clear History...
Delete Chat...          (red)
```

- a phase shows only the items that work. phase A shows "Open in New
  Window" and "Info". phase B adds the other items.
- clear and delete always show, because each person can remove the local
  copy. the confirmation offers "for all" or "for both" only with the
  right (see "rights for clear and delete").
- the default button of a confirmation that cannot be undone is Cancel.
  `Cmd-Delete` or Tab to the red button confirms.

`model/chat_menu.rs` maps the chat state, the role, and the rights to the
items. it extends `model/menu.rs`. tests cover each role.

### ViewState in im-app

`AppState` in `crates/im-app/src/state.rs` has one open chat for the
whole app. phase A moves the state of one window to a new type
`ViewState` (`im_core::client::ChatView` is another type):

- `active`, `search`, `at_bottom`, `new_marker`;
- the message selection in phase C.

`AppState` keeps the shared state: the snapshot, the drafts per chat, the
profile, the worker, the notice, and `views: BTreeMap<ViewId, ViewState>`.
commands that need the open chat (send, search, message deletion,
`/invite`, and others) take a `ViewId`. the terminal client has one view
`ViewId::MAIN`. its behavior and its checks do not change.

### windows

- one chat shows in one window at most, so that two composers never edit
  one draft.
- "Open in New Window" for a chat that another window shows makes that
  window active.
- when a chat moves to a new window, the main window goes back to the
  list, and the list fills the window.
- a secondary window has one panel with the chat and no list. its title
  is the chat title. the info panel follows "layout".
- a chat is read when a focused window shows it and the feed is at the
  bottom. this is the current rule for each window.
- `Cmd-W` closes a window. to close the main window keeps the session
  and the sync, as now; a click on the Dock icon opens it again.
- the lock covers all windows. the unlock is in the main window.
- a click on a notification opens the window that shows the chat, or
  opens the chat in the main window.
- when a chat is deleted or the person is removed, its secondary window
  closes and the main window shows a toast.
- `gui.json` keeps the size, the place, the list width, and the last
  chat of the main window.

### theme tokens

a new module `theme` gives the colors for light and dark mode, the
spacing, the radii, and the fonts. each view takes these values from it
and from no other place. phase D then changes the token set.

phase A also adds to the feed:

- date separators;
- one group for consecutive messages of one author;
- the time on hover and on keyboard focus.

### errors

- a chat that is gone when a window opens: the window does not open, and
  a toast says why.
- a bad `gui.json`: the defaults apply, as now.
- a window place outside all screens: the window opens on the main
  screen.

### testing

- `im-app`: two `ViewState` values with separate search and read marks,
  the move of a chat to another view, and the deletion of a chat that a
  view shows.
- `im-gui`: the models `layout`, `keys`, and `chat_menu`, and the rule of
  one chat in one window.
- the terminal checks of `scripts/prove_first_chat.py` pass without
  change.
- `docs/evidence/gui-manual-check.md` gets three checks: the full path
  from start to a sent message without a mouse, a width change with an
  open chat and an open search, and two windows with two chats.

## phase B, C, D outline

these phases get a full design section before their plans.

- B: pin, mute with a time, read and unread marks, and local clear and
  delete are profile data in the vault, so that `im` and `im-gui` show
  the same. "for all" and "for both" need a new group commit, the right
  `wipe`, and a server operation that removes a log. the muted chats do
  not count in the Dock badge. the list shows pinned chats at the top,
  in an order that a person can drag.
- C: Space or a click with Cmd or Shift selects messages. copy gives
  lines `[2026-11-08 14:28] alias: text`. delete gives "delete for me"
  for each message and "delete for all" when each selected message
  allows it.
- D: settings with appearance (theme light, dark, or system; accent
  color; font size and `Cmd-+`, `Cmd--`; density), language, status
  (this client, the server link, the version, the profile path), storage
  cleanup (local history of left chats, old drafts, a database compact),
  lock, Touch ID, and profiles. the language work adds Fluent to
  `im-app` and `im-tui`.
- D, Touch ID: a switch "open with Touch ID" for the open profile. on
  saves the password at the next unlock; off deletes the Keychain item.
- D, profiles: the profiles of this Mac (`~/.local/share/im/*`, or
  `$XDG_DATA_HOME/im/*`), with the open one marked.
  - open: restart `im-gui` on another profile; one profile is open at a
    time because of `profile.lock`.
  - new profile: a name, then the first start screens.
  - delete: a confirmation names the profile and says that the server
    mailbox and the chats of the other members stay. it removes the
    profile directory and its Keychain item, and as an option it leaves
    each group first, so that the members see the leave. the open
    profile cannot be deleted; open another one first.

## links and references

- [macOS graphical client design](2026-11-07-gui-macos-design.md)
- [threat model](../../threat-model.md)
- [backlog](../../backlog.md)
- [Fluent](https://projectfluent.org/)
- [Lucide icons](https://lucide.dev/)
