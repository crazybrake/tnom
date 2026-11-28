# iOS chat list actions plan

**goal:** a long press on a chat opens actions with Rename and Delete.

**design:** reuse GPUI touch recognition and the existing Chat actions
sheet. a hold opens the menu for its row without opening that chat.
movement cancels a hold. Rename changes the local name; a group keeps the
Leave the Group action and its existing confirmation. keyboard users keep
Shift-F10 and Esc. destructive actions keep the danger color.

**requirements:** the owner request of 2026-11-28: long press, Delete and
Rename. popup placement experiments and row styling stay separate from this
stage. release scenarios 4 and 5 use the same existing rename and leave
commands; their live marks stay unchanged.

## tasks and checks

- [x] add a failing model test for Rename and Leave on a direct chat with
      no server permission and a group with no admin rights.
- [x] add real-touch shell regressions: hold then release opens actions
      without selecting the row; movement cancels; rename and deletion
      target the held row; deletion still needs confirmation; keyboard
      access stays available.
- [x] use the existing canvas long-press event pattern in
      [sidebar](../../../crates/im-gui/src/views/sidebar.rs). add actions
      in the [menu model](../../../crates/im-gui/src/model/chat_menu.rs)
      and [menu view](../../../crates/im-gui/src/views/chat_menu.rs).
- [x] run model menu, menu view, sidebar and shell tests. build for the iOS
      simulator; check Clippy, formatting, Markdown and the diff. do not
      repeat the full workspace run for this local UI change.
- [x] update README, the feature map and the iOS notes; remove the
      completed backlog entry and update stage status. record a live check
      separately.

## verification

- menu model: nine tests passed; menu view: 14; sidebar: two; group Info:
  30; shell navigation: 77.
- the new touch-menu and action-model regressions failed before
  implementation. modal occlusion, owner-transfer and pending-leave
  regressions failed before their fixes.
- the modal test allows a release on the backdrop to dismiss the sheet; it
  forbids retargeting the menu to an underlying row.
- iOS simulator build, Clippy for `im-gui`, Rust formatting, Markdown
  checks, and the diff check passed. the full workspace and native input
  suite were not repeated for this UI-only stage.
- no new physical-device installation or live check. row separators and
  popup placement experiments remain in the backlog.

## links and references

- [stage status](../README.md)
- [iOS client](../../ios.md)
