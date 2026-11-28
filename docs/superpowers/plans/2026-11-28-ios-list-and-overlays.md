# iOS list separation and overlay placement plan

**goal:** make adjacent chats distinct and give phone overlays predictable
placement, then install the result in place on iPhone.

**list design:** use compact system-sized title and preview line boxes,
omit an empty preview, and draw a half-point translucent separator between
rows from the text inset to the trailing inset. keep row heights and
virtual sizes in sync at accessibility sizes.

**overlay choice:** the owner chose all windows in the center on
2026-11-28. center all app-owned menus, editing forms, settings,
participant information and verification in the available phone area.
compare portrait, landscape and keyboard geometry. native iOS system menus
keep system placement. keep Reachability open until a physical
lowered-screen check succeeds.

## tasks and checks

- [x] add a failing sidebar layout regression with previews, empty
      previews, and text sizes 17, 34 and 40. compare line-box spacing and
      separators.
- [x] apply phone-only row styling in
      [sidebar](../../../crates/im-gui/src/views/sidebar.rs), retaining
      scroll, hold and keyboard behavior.
- [x] settle the placement rule and add a failing regression for
      inconsistent sheet geometry before changing the
      [shared presentation helpers](../../../crates/im-gui/src/views/mod.rs).
- [x] verify affected layout, sheet, navigation and menu tests; build the
      simulator app and inspect its geometry. run proportional Clippy and
      formatting checks, with no repeated full workspace run.
- [x] update README, feature map, iOS notes and stage status. retain
      explicit limits for Reachability and live checks.
- [x] commit and push the stage, build the device target, sign with ignored
      local settings, update the same app container, and verify
      installation and launch separately.

## verification

- Clippy for `im-gui`, Rust formatting, Markdown lint and the diff check
  passed.
- 202 GUI view tests passed, including compact rows at text sizes 17, 34
  and 40, centered portrait/landscape/keyboard-space panels, and keyboard
  scrolling to the last menu item.
- the original separator and placement tests failed before repair. review
  regressions reproduced the clipped keyboard selection and feed-relative
  delete confirmation, then passed after repair.
- an updated disposable simulator fixture was installed and opened. the
  owner unlocked it. a read-only capture confirmed the open chat; no
  desktop keyboard control was used after the owner requested
  shared-keyboard access.
- Reachability remains open. installation and launch on iPhone are separate
  from a physical lowered-screen check.
- the full workspace and native input suite are not repeated for this
  view-only stage.

## device delivery

on 2026-11-28, code commit `0a4fa50` built for the physical iPhone. the
signed bundle and team matched the existing installation. CoreDevice
accepted the in-place installation and application launch. no profile reset
was performed. the owner's visual and Reachability checks remain separate.

## links and references

- owner list separation request and screenshot, 2026-11-28
- owner decision: all popup windows centered, 2026-11-28
- [iOS client](../../ios.md)
