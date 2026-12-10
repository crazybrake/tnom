# native iOS message context menu

## intent and scope

owner selected UIKit on 2026-12-08 and asked to proceed. a long press on a
message opens the native context menu with a visible message preview and
adjacent actions. Copy and Delete for all retain their current semantics;
delete still needs confirmation. no reactions or chat clearing are added.

## approaches

GPUI could draw a lifted bubble and its menu, but would own placement,
gestures, and animation. UIKit owns these interactions in the selected
approach. migrating the whole chat to UIKit is future work, outside this
change. the Rust core and existing desktop behavior stay shared.

## boundary and lifetime

UIKit attaches UIContextMenuInteraction to the rendering view. Rust reports
only painted, visible message bounds in the active chat, excluding sheets
and navigation transitions. UIKit gets a bounded UTF-8 copy in memory and
an opaque generation token. owner refinement on 2026-12-08: lift the actual
bubble with its existing appearance and keep the menu near its original
position. use a compositor snapshot as UITargetedPreview, with no separate
centered text card. UIKit adjusts placement at screen edges. a very tall
bubble preview uses its visible source region; it does not add a separate
full-text reader.

Rust validates the token, chat, current text, and action permission again
before running an action. closing, locking, backgrounding, or changing the
chat invalidates the menu; native preview objects are released. no message
content goes to logs, files, or preferences. no network or disk work runs
on the main thread. native gestures replace the GPUI touch-menu path on
iOS, with existing keyboard and desktop entry points retained.

## verification

Rust tests cover visible hit targets, copy, deletion confirmation, stale
tokens, changed chat, removed messages, and permission loss. a native test
host checks menu construction, preview bounds, dismissal, and invalidation
without a real profile. simulator checks cover actual long press, scroll
cancellation, edge placement, long messages, keyboard, and backgrounding.
run the workspace suite once before final review. physical-device checks
are reported separately. iOS stays outside release 0.1.

## links and references

- [feature map](../../features.md)
- [iOS guide](../../../apps/ios/AGENTS.md)
