# native iOS chat-list context menu

## design

owner request on 2026-12-08: use the same native UIKit style for long-press
menus in the chat list and on messages. extend the existing presentation
component instead of adding a second native interaction. lift a snapshot of
the touched row at its source position and place actions beside it.

keep Info, invitations when allowed, Rename, and Delete chat or Leave
group. keep existing confirmation and group-owner guards. a row menu must
not select its chat or mark it read; only Info navigates. preserve desktop,
keyboard, and swipe-to-delete behavior. recheck current rights at action
time, reject stale tokens, and allow cleanup behind overlays or a lock. no
protocol, storage, membership policy, or release 0.1 scope changes.

## implementation plan

- [x] add failing `native_chat_menu_` tests in
      [chat menu](../../../crates/im-gui/src/views/chat_menu.rs) for row
      targeting without selection, confirmation, and stale or blocked
      actions.
- [x] collect current-frame row hitboxes in
      [sidebar](../../../crates/im-gui/src/views/sidebar.rs); bind native
      chat selections to one row and route existing actions through the
      shell.
- [x] extend the bounded [C ABI](../../../apps/ios/rust/src/lib.rs) and
      [UIKit component](../../../apps/ios/native/MessageMenu.m) with chat
      action metadata. use one token generator for both kinds of menu.
- [x] add native contract and real-touch row-menu checks to the existing
      [test host](../../../apps/ios/tests/message-menu/). run the named
      tests, all affected GUI modules, and the four existing native message
      checks.
- [x] build the simulator; update README, feature map, iOS notes,
      architecture, and stage table. review and commit the change. the
      owner requested phone installation for the visual check before more
      probe work.
- [x] build, sign, and update the same iPhone app without launching it.

## verification scope

run `cargo test --offline -q -p im-gui --lib native_chat_menu_` while
implementing, then the GUI unit suite and the native menu runner. the full
workspace already ran once on this branch for the original native menu;
this UI-only extension uses the affected caller tests instead of another
slow core run. device and owner UI checks are reported separately.

## results

initial GUI checks passed 423 tests with one ignored. after review fixes,
the final GUI suite passed 425 tests with one ignored. native checks passed
three contract tests and three real-touch UI tests, covering both message
and row menus. review found that a synthesized release tap could open the
row and that a reordered row could retain a preview at the old position.
both regressions failed and then passed after the fixes. cancellation,
confirmation, and row-targeting checks also pass. the displayed phone name
is used for native accessibility and title-change validation.

the simulator build passed before the final Rust guard fixes. the owner
requested installation on the iPhone to judge the look; the optional GPUI
visual-probe build was stopped to prioritize that installation. no new GPUI
row visual check or phone UI result is claimed here.

the production iPhone build, signing verification, and in-place update
passed for implementation `2659375`. the app was not launched. the owner
will check the native row preview and actions on the phone.

## row preview scale follow-up

owner report on 2026-12-08: the landscape menu makes the selected row's
text and circle much smaller than the surrounding rows. the full-width
source snapshot is scaled down by the system to fit beside the actions. the
native fixture now uses a full-width row. its pixel regression found an
avatar width of 132 pixels before opening and 76 pixels in the preview.

bound the chat preview width to 340 points and to half the usable landscape
width after 64 points of spacing. crop the trailing part of the source
rectangle at its original scale. keep its height and leading content,
including the avatar and title. message previews use their existing source
bounds. no Rust, wire, storage, or action changes are part of this
correction.

verify the avatar's rendered width before and after opening the actual
UIKit menu, then run the native menu suite. rebuild and sign only the
native iPhone host using the existing production Rust library. the owner
will check the updated phone interface. the landscape pixel regression
passed with an avatar width of 132 pixels before opening and 141 pixels
after the normal native lift. all seven native contract and UI checks
passed. the native iPhone build, signature check, and in-place update
passed; the app was not launched. Rust tests and the full workspace were
not rerun because no Rust source changed.

## links and references

- [original design](../specs/2026-12-08-ios-message-menu-design.md)
- [stage table](../README.md)
