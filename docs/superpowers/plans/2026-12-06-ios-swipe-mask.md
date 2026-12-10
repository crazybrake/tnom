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

- owner reported the merge on 2026-12-10. the branch tip is an ancestor of
  local `master` at `33e1a33`. this records integration only; existing test
  results and pending live checks do not change.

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

## bottom underlay follow-up

owner report after device installation: the revealed screen has a bottom
stripe of another color. the pixel check reproduced it on the existing
simulator screenshot. the underlay used the generic app background while
the list used the sidebar palette. use the same appearance resolution and
sidebar base color for the full-window list underlay. the extended pixel
regression compares the exposed list content with its home indicator area.

the 85 Shell module tests passed. the extended pixel regression failed on
an earlier screenshot, then passed on the corrected simulator fixture in
light and dark appearance. the full workspace already ran once for this
branch and was not repeated for this local palette correction.

## chat entry frame-time follow-up

owner report after installation: chat entry slides in uneven steps. the
isolated simulator probe recorded actual CADisplayLink intervals, moving
surface positions, mask time, and frame time. three paired mask-on/off runs
showed 75-157 ms final frames with the mask and at most 10 ms without it.
mask calculation itself took about 1 ms during motion. at the final aligned
frame the full-window underlay and moving surface share bounds; masking is
redundant because the physical window already clips corners.

an aligned-frame regression failed before the correction. bypass the scene
adapter only at the exact window origin. that removed redundant work but
did not eliminate all measured stalls. the WGPU quad vertex shader uses the
original bounds and rejects masked pixels only at the fragment stage. the
mask had repeated full-screen fill geometry for each contour band.

crop solid quads with no borders or corners to the visible band rectangle.
keep source bounds for rounded shapes, borders, gradients, and patterns.
the raster-area regression failed before this correction. preserve child
opacity and the shared stencil. three corrected masked chat entries had
maximum frame times of 8.19, 7.17, and 2.72 ms, with no frame over 20 ms.
actual visual checks verified rounded corners and a continuous underlay in
both appearances, plus chat and Info preview, cancel, and commit. all 415
GUI tests passed, one ignored. focused code review found no important
issue. the full workspace was not repeated; it already ran for this branch.
instrumentation exists only in the ignored disposable probe, not in the
production app. physical-device smoothness remains a live confirmation for
the owner.

## retained-screen biometric retry follow-up

owner report after installation: rejecting biometrics starts prompts in a
loop. the native gate retried on each scene-active callback, including the
callback caused by dismissing its own OS prompt. the request-count
regression failed before the correction. latch the automatic attempt before
requesting authentication. reset only on actual background suspension or an
explicit Unlock action with no in-flight context. keep success handling
before the latch and preserve generation-based late-result rejection.

all 19 native background-controller tests passed, including refusal,
repeated active callbacks, manual retry, duplicate taps, new background
cycles, success once, and stale replies. focused code review found no
important issue. no Rust code changed, so Rust tests and the full workspace
were not rerun for this correction. hardware prompt behavior still needs
the owner's live confirmation after the in-place update.

## links and references

- [design](../specs/2026-12-06-ios-swipe-mask-design.md)
- [defect](../../../BUGS.md)
