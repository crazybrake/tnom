# iOS moving-screen mask

fix the reported square corners of a moving chat or Info screen. keep the
current GPUI client, navigation model, and gestures. the mask follows the
whole window, including safe areas, during opening, closing, interactive
back, and cancellation. stationary screens and desktop windows keep their
current layout.

GPUI 0.3.11 supports rectangular content masks only. rounded backgrounds
alone cannot clip text or child surfaces. use a small iOS rendering adapter
that clips the moving surface's scene primitives against a native contour.
UIKit resolves the public concentric corner radius on iOS 26 and later; a
blank continuous-corner layer produces a profile without capturing
application content. convert its coverage to one shared physical-pixel
contour, preserving child opacity and preventing overlapping layers from
accumulating edge alpha. the boundary is sampled at display-pixel
precision. earlier systems use safe-area geometry as a fallback. the
profile is cached until size, scale, or radius changes.

moving surfaces extend to the whole viewport and pad their contents back to
the existing safe area. their rectangular clip identifies descendants; the
adapter preserves the underlying screen and unrelated overlays. it uses
public GPUI scene primitives, does not patch the shared GPUI crate, and
adds no screenshots, disk writes, timers, networking, or profile work.

verify opaque children, text/image opacity, alpha edges, underlays and
unrelated overlays in scene tests. verify native contour generation and
caching separately. check both chat and Info gestures, cancellation,
light/dark appearance, portrait/landscape, and square-corner fallback.

## links and references

- [plan](../plans/2026-12-06-ios-swipe-mask.md)
- [iOS guide](../../../apps/ios/AGENTS.md)
