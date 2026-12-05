# iOS moving-screen mask plan

owner request: fix rounded moving-screen clipping in the existing GPUI
client. native UI migration is discussion only. work in
`gwt/ios-swipe-mask`, branch `feat/ios-swipe-mask`, with the shared Cargo
target. the merged background-notification branch was verified against
published master and deleted locally and remotely.

## tasks

1. generate and cache the native screen contour with public UIKit APIs.
   tests: native contour shape, alpha edges, square shape, cache reuse.
2. clip scene descendants, retaining original primitive order and colors.
   tests: opaque children, underlay/overlay isolation, retained opacity,
   and no work without moving surfaces.
3. apply the full-window surface to chat and Info transitions. preserve
   content geometry and input. tests: shell phone navigation and safe-area
   bounds, opening/closing/cancel, desktop regression.
4. verify simulator pixels and behavior; update usage, feature map,
   architecture, code map, and the fixed defect. run the full workspace
   once before final review, with caffeinate and the shared target.

## progress

- public UIKit probe passed on the booted simulator: its full-window
  concentric radius resolves to 62 points. no private screen API is used.
- both requested message-menu ideas were recorded separately in the
  backlog; they are not implemented by this task.
- implementation is complete. the shared physical-pixel stencil preserves
  primitive opacity. the GPUI surface background needs explicit clipping
  because GPUI paints it before the child overflow mask. a regression test
  failed before that correction and passed after it.
- the actual simulator draw callback, chat and Info previews, cancellation,
  and completion passed in light and dark appearance. the top and bottom
  corner pixel checks failed with a square background and passed with the
  correction. the production simulator build passed, as did cold launch and
  foreground return with a retained profile.
- three native contour/cache tests passed. GUI Clippy passed with only the
  already recorded `items_after_test_module` exception. formatting, Python
  syntax, and local document links passed; the six existing README table
  line-length exceptions remain.
- the full workspace passed: 2064 tests passed, 14 ignored, none failed.
  this includes 412 passing GUI tests and one ignored GUI test. a focused
  final code review found no remaining important issue. physical-device
  confirmation and older-iOS fallback confirmation remain pending.
- iOS is outside release 0.1; no release scope or scenario marks change.
  the broader choppy-panel transition backlog item remains open; this
  change fixes contour geometry, not its animation timing.

## links and references

- [design](../specs/2026-12-06-ios-swipe-mask-design.md)
- [defect](../../../BUGS.md)
