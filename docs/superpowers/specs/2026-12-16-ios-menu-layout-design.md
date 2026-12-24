# iOS menu placement and invitation results

## owner decisions

the owner selected native menus next to their trigger on 2026-12-16.
replace the plus at the top of the chat list with a circular ellipsis; the
open chat keeps its ellipsis. item 14 is the result of Invite someone. item
37 removes deleted-message placeholders from the iOS feed. this continues
the selected menu/action priority before the remaining UI work.

## invitation result

keep the native result page and full-value Copy/Share. place the compact
code summary above the QR, so it does not hang below a large image or
require a scroll to find. give the QR an accessibility identifier and keep
both reachable with large text and landscape. the group-invitation card
keeps the same ordering. following the owner feedback of 2026-12-17, the
personal result is a plain page without a form cell or disclosure arrow;
its QR stays square and fits the available area. creation errors stay above
the form and keyboard, with fields kept for retry.

## deleted messages

filter deleted messages before building iOS feed rows, including date
separators and the first-unread marker. keep the underlying records for
sync. skip a deleted first-unread target to the next visible message.
retain failed-send positions and ordinary grouping. desktop and terminal
behavior stays unchanged. future references to deleted messages must not
resurrect their text; no reply feature is added here.

## native header menus

UIKit owns a real transparent UIButton over the painted GPUI trigger. its
UIMenu opens on a normal tap through public iOS 17 APIs. GPUI keeps the
visible icon and layout; the native button supplies menu presentation and
accessibility. programmatic keyboard activation opens the same menu on iOS
17.4 or later; earlier systems retain a native action-sheet fallback for
that activation. ordinary taps use the anchored menu on all supported
systems. the fallback does not replace the regular tap menu.

keep existing actions and authorization. list actions are Create group,
Invite someone, Saved messages, Paste the code, and Settings. chat items
come from current phone chat actions and preserve Info, permission-aware
invitations, names, and confirmed leave/delete. the true saved chat keeps
its current restricted policy. native controls disappear under forms, Info,
lock, navigation transitions, or a hidden source header.

## binding and lifecycle

the bridge returns a menu token, source rectangle, kind, title, action
mask, and disabled mask. bind each token to its source, selected chat,
label, geometry, and action state. stable unchanged polls keep the token;
changed geometry or permissions invalidate it. the action callback
recomputes the current target before running anything. reject stale,
disabled, locked, hidden, or retargeted actions. selection consumes the
token. native UI discards hidden menus and never owns messaging state. use
the existing message target layout with kind 5 for the list menu.

## boundaries and checks

no network, wire, stored-state, or scheduling change. preserve desktop
menus. test native menu construction, visibility, and real tap behavior;
test Rust token stability, changed chat/bounds/permissions, lock, and
actual routed actions. test the two feed policies and tombstone retention.
full iOS build and physical acceptance are separate from fixture tests.

## links and references

- [implementation plan](../plans/2026-12-16-ios-menu-layout.md)
- [earlier action corrections](2026-12-16-ios-menu-action-corrections-design.md)
