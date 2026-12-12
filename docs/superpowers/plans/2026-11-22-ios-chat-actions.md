# iOS chat actions and controls implementation plan

> Work in the iOS worktree. Run the focused tests for each task and verify
> the integrated UI on the simulator.

The [design][design] describes the iOS menus, devices, editing, controls,
and appearance. Keep existing code formats and access checks.

- [x] Wire the `+` menu and invitation type selection in `new_chat.rs`.
  Test menu order, eligibility, and both invitation actions.
- [x] Wire chat `⋯` in `model/chat_menu.rs`, `views/chat_menu.rs`,
  `info.rs`, and `group_info.rs`. Test ordering and permissions.
- [x] Move app information and add-device into a single sheet. Test its
  entry from the chat list and the link button in `devices.rs`.
- [x] Present a native edit menu from an eligible caret tap and send Paste
      through the focused Rust editor. Put Paste the code in the iOS Chats
      action panel.
- [x] Use shared iOS sizes and radii for text buttons and form fields.
  Align Send with the message composer. Check sheet action positions
  and both single-line and multiline composer layouts.
- [x] Persist app and per-chat appearance in the local encrypted vault.
  Verify default inheritance, resets and reopening the same profile.
- [x] Update the usage and feature map. Build locally in the iOS worktree
      and verify the integrated flows on the simulator.

The simulator opened both forms and applied distinct colors. Tap-to-paste
inserted ordinary text in the simulator; the native input suite passed. The
GUI suite checks menu paste for a one-time invitation and for a group link
with an optional note. The simulator check covered the group form in
landscape. A signed build was installed and launched on a phone.

[design]: ../specs/2026-11-22-ios-chat-actions-design.md
