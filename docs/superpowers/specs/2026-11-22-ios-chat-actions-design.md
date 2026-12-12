# iOS chat actions and controls

People who try the iOS client have trouble finding group creation and
invitations. The list and chat menus should name those actions directly.
Text fields and buttons should follow the same interaction rules across the
client.

## Adding chats and people

- The chat list `+` menu starts with **Create group**, then
  **Invite someone**, then **Enter a code**. If an action is unavailable,
  show its reason in the menu or sheet. People can still enter a code.
- **Invite someone** opens one sheet. Choose **Private chat** or
  **Server access** before generating a code. Keep the typed name and note
  when switching types. Only the create action makes a code. For server
  access, show the cost and any reason the option is unavailable.
- The private code opens a direct chat. The server access code also opens a
  direct chat and carries a right to register. Reuse the two existing
  formats.
- In a group, the `⋯` menu shows **Info**, **Invite**, and **Rename group**
  in that order. **Invite** opens the group invitation options.
  **Rename group** edits the title shown to all members. Apply the existing
  invite and title permissions. Keep **Leave group** in Info.
- A private chat has **Info** and access invitation when available.
  **Delete chat** stays in Info, with the existing confirmation.

## Information and device linking

Put one information entry in the chat-list header. Remove the device and
information buttons at the bottom of the list. The information sheet shows
the app version, linked devices, and **Add a device**. Reuse the existing
device-link flow and its eligibility checks.

## Appearance

- App Settings offers a background color and a default chat circle color.
  The chat list header provides the settings entry. Chat Info opens
  settings for just that chat.
- Each chat can override the background and circle colors independently.
  Default in a chat means inherit the app choice. Default in the app means
  use the current theme background and automatic avatar colors.
- Save the choices locally in the encrypted profile. Apply changes to the
  chat list, chat surfaces, and chat avatars. Member avatars have their own
  colors. Offer a reset and keep labels readable on the palette.

## Text editing and controls

- Agree with UIKit on which editable field owns the tap. A tap on the caret
  in a focused editable field opens the native edit menu, with **Paste**
  when available. The first tap into an unfocused field focuses it. Move
  the caret normally on taps elsewhere in the field. Read the clipboard
  only when the user chooses Paste. Keep composer invitation handling and
  secure-input behavior.
- Give Send and the composer the same minimum height and corner radius, and
  center their controls vertically in the row. The composer can grow for
  multiple lines.
- Use the same pill shape and 44-point minimum touch target for iOS text
  buttons. Use matching rounded fields. Use the close cross in the sheet
  title row and Back at the leading edge of navigation bars. Put Cancel
  before the primary action in confirmation rows.

## Approach and checks

Extend the current GPUI views for the menus, sheets, and shared button
style. Present the edit menu through the existing UIKit host. Moving the
whole client into UIKit would duplicate working screens and state for this
change. The macOS and terminal menus keep their current paths.

Test menu order and permission cases with the GUI tests. Check both
invitation choices, group Info actions, device linking entry, and the
single-line and multiline composer on the simulator. Test Paste with text
and a disposable invitation, with the clipboard read on selection. Check
action placement at a narrow width. Verify on the simulator before updating
the phone.
