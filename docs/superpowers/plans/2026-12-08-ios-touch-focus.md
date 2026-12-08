# iOS keyboard-only focus indicators

## agreed behavior

owner decision on 2026-12-08: keyboard navigation needs a visible focus
indicator; touch-screen operation does not. retain the text caret, logical
focus, keyboard actions, and search highlighting. use the existing GPUI
input modality. desktop behavior stays unchanged.

## plan

- [x] reproduce input and message-ring behavior in named
  `phone_input_ring_follows_keyboard_and_touch` and
  `phone_message_ring_follows_keyboard_and_touch` tests.
- [x] gate the phone composer ring, feed cursor border, and list focus
      indicator on keyboard input. retain the header's existing
      focus-visible behavior and the normal input border.
- [x] run the affected GUI tests, update user and feature documentation,
  remove the fixed owner defect, then review and commit.
- [x] build, sign, and update the existing iPhone app without launching it.

## files and checks

[composer](../../../crates/im-gui/src/views/composer.rs),
[feed](../../../crates/im-gui/src/views/feed.rs),
[sidebar](../../../crates/im-gui/src/views/sidebar.rs), and
[shell tests](../../../crates/im-gui/src/views/shell.rs).

run each named regression first, then the GUI unit suite because the change
touches shared chat views. no second full workspace run on this branch; no
core, protocol, storage, or release 0.1 scenario changes.

## verification

GUI unit suite: 427 passed, one ignored. device and signed builds passed.
code signature verified; the existing iPhone app was updated in place
without launch. review found two remaining button rings in search results
and swipe deletion; both now use the same modality policy. the message test
checks rendered bubble bounds and retained menu anchors. the composer test
checks modality, logical focus, and draft retention, but does not inspect
ring pixels.

no simulator UI or native input suite was run for this visual GPUI change.
the earlier branch workspace run is not repeated. owner phone appearance
and external-keyboard checks remain pending. release 0.1 scenario scope and
readiness marks are unchanged.

## links and references

- [stage table](../README.md)
- [iOS keyboard rules](../../../apps/ios/AGENTS.md#keyboard-operation)
