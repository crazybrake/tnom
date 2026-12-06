//! iOS moving-surface clipping, using public GPUI scene primitives.

use gpui::prelude::*;
use gpui::{
    canvas, point, size, Bounds, ContentMask, Pixels, Primitive,
    PrimitiveBatch, ScaledPixels, Scene,
};
use std::cell::RefCell;
use std::sync::Arc;

pub const CHAT: usize = 0;
pub const INFO: usize = 1;

#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Band {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub opacity: f32,
}

#[derive(Clone)]
pub struct Profile {
    width: f32,
    height: f32,
    bands: Arc<[Band]>,
}
impl Profile {
    pub fn new(width: f32, height: f32, bands: Vec<Band>) -> Option<Self> {
        if !width.is_finite()
            || !height.is_finite()
            || width <= 0.
            || height <= 0.
            || bands.is_empty()
        {
            return None;
        }
        let mut previous_bottom = 0.;
        for b in &bands {
            let values = [b.x, b.y, b.width, b.height, b.opacity];
            if values.iter().any(|n| !n.is_finite())
                || b.x < 0.
                || b.y < 0.
                || b.width <= 0.
                || b.height <= 0.
                || b.opacity <= 0.
                || b.opacity > 1.
                || b.x + b.width > width + 0.01
                || b.y + b.height > height + 0.01
                || b.y + b.height < previous_bottom - 0.01
            {
                return None;
            }
            previous_bottom = b.y + b.height;
        }
        // Share one physical-pixel stencil across overlapping children.
        // Multiplying each child's alpha would darken translucent edges.
        let mut rows: Vec<Band> = Vec::new();
        for mut band in bands.into_iter().filter(|b| b.opacity >= 0.5) {
            band.opacity = 1.;
            if let Some(last) = rows.last_mut() {
                if last.y == band.y
                    && last.height == band.height
                    && (last.x + last.width - band.x).abs() < 0.001
                {
                    last.width = band.x + band.width - last.x;
                    continue;
                }
            }
            rows.push(band);
        }
        let mut bands: Vec<Band> = Vec::new();
        for band in rows {
            if let Some(last) = bands.last_mut() {
                if last.x == band.x
                    && last.width == band.width
                    && (last.y + last.height - band.y).abs() < 0.001
                {
                    last.height = band.y + band.height - last.y;
                    continue;
                }
            }
            bands.push(band);
        }
        Some(Self { width, height, bands: bands.into() })
    }
}

#[derive(Default)]
struct State {
    profile: Option<Profile>,
    active: [bool; 2],
    frames: [Option<Bounds<Pixels>>; 2],
    scale: f32,
    scene: Option<Scene>,
}
thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

#[cfg(feature = "ui-probe")]
pub fn probe_summary() -> (usize, usize) {
    STATE.with_borrow(|state| {
        (
            state.profile.as_ref().map_or(0, |p| p.bands.len()),
            state.scene.as_ref().map_or(0, Scene::len),
        )
    })
}
pub fn set_profile(width: f32, height: f32, bands: Vec<Band>) {
    STATE.with_borrow_mut(|state| {
        state.profile = Profile::new(width, height, bands);
    });
}
pub fn active(kind: usize, active: bool) {
    STATE.with_borrow_mut(|state| {
        state.active[kind] = active;
        if !active {
            state.frames[kind] = None;
        }
    });
}
pub fn clear() {
    STATE.with_borrow_mut(|state| {
        state.active = [false; 2];
        state.frames = [None; 2];
    });
}
#[cfg(test)]
pub(crate) fn recorded(kind: usize) -> Option<Bounds<Pixels>> {
    STATE.with_borrow(|state| state.frames[kind])
}
pub fn marker(kind: usize) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            STATE.with_borrow_mut(|state| {
                if state.active[kind] {
                    state.frames[kind] = Some(bounds);
                    state.scale = window.scale_factor();
                }
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

// The pinned iOS backend calls this synchronously on its drawing thread.
// The returned scene lives until the next call on that same thread.
pub fn render(scene: &Scene) -> *const Scene {
    STATE.with_borrow_mut(|state| {
        let Some(profile) = state.profile.as_ref() else {
            return scene as *const Scene;
        };
        let mut clipped = None;
        for frame in state.frames.iter().flatten() {
            // At rest the window itself clips the display corners. Also,
            // underlay and pane backgrounds have identical bounds here.
            if frame.origin == point(gpui::px(0.), gpui::px(0.)) {
                continue;
            }
            let source = clipped.as_ref().unwrap_or(scene);
            if let Some(next) =
                clip_scene(source, frame.scale(state.scale), profile)
            {
                clipped = Some(next);
            }
        }
        state.scene = clipped;
        state
            .scene
            .as_ref()
            .map_or(scene as *const Scene, |scene| scene as *const Scene)
    })
}

fn inside(
    inner: Bounds<ScaledPixels>,
    outer: Bounds<ScaledPixels>,
) -> bool {
    inner.origin.x >= outer.origin.x
        && inner.origin.y >= outer.origin.y
        && inner.origin.x + inner.size.width
            <= outer.origin.x + outer.size.width
        && inner.origin.y + inner.size.height
            <= outer.origin.y + outer.size.height
}
fn order(p: &Primitive) -> u32 {
    match p {
        Primitive::Quad(p) => p.order,
        Primitive::Shadow(p) => p.order,
        Primitive::Path(p) => p.order,
        Primitive::Underline(p) => p.order,
        Primitive::MonochromeSprite(p) => p.order,
        Primitive::SubpixelSprite(p) => p.order,
        Primitive::PolychromeSprite(p) => p.order,
        Primitive::Surface(p) => p.order,
    }
}
fn mask(p: &mut Primitive) -> &mut ContentMask<ScaledPixels> {
    match p {
        Primitive::Quad(p) => &mut p.content_mask,
        Primitive::Shadow(p) => &mut p.content_mask,
        Primitive::Path(p) => &mut p.content_mask,
        Primitive::Underline(p) => &mut p.content_mask,
        Primitive::MonochromeSprite(p) => &mut p.content_mask,
        Primitive::SubpixelSprite(p) => &mut p.content_mask,
        Primitive::PolychromeSprite(p) => &mut p.content_mask,
        Primitive::Surface(p) => &mut p.content_mask,
    }
}
fn primitives(scene: &Scene) -> Vec<Primitive> {
    let mut result = Vec::new();
    for batch in scene.batches() {
        match batch {
            PrimitiveBatch::Quads(r) => result.extend(
                scene.quads[r].iter().copied().map(Primitive::Quad),
            ),
            PrimitiveBatch::Shadows(r) => result.extend(
                scene.shadows[r].iter().copied().map(Primitive::Shadow),
            ),
            PrimitiveBatch::Paths(r) => result.extend(
                scene.paths[r].iter().cloned().map(Primitive::Path),
            ),
            PrimitiveBatch::Underlines(r) => result.extend(
                scene.underlines[r]
                    .iter()
                    .copied()
                    .map(Primitive::Underline),
            ),
            PrimitiveBatch::MonochromeSprites { range, .. } => result
                .extend(
                    scene.monochrome_sprites[range]
                        .iter()
                        .copied()
                        .map(Primitive::MonochromeSprite),
                ),
            PrimitiveBatch::SubpixelSprites { range, .. } => result
                .extend(
                    scene.subpixel_sprites[range]
                        .iter()
                        .copied()
                        .map(Primitive::SubpixelSprite),
                ),
            PrimitiveBatch::PolychromeSprites { range, .. } => result
                .extend(
                    scene.polychrome_sprites[range]
                        .iter()
                        .copied()
                        .map(Primitive::PolychromeSprite),
                ),
            PrimitiveBatch::Surfaces(r) => result.extend(
                scene.surfaces[r].iter().cloned().map(Primitive::Surface),
            ),
        }
    }
    result
}

fn clip_scene(
    scene: &Scene,
    frame: Bounds<ScaledPixels>,
    profile: &Profile,
) -> Option<Scene> {
    let background = scene
        .quads
        .iter()
        .filter(|q| q.bounds == frame)
        .min_by_key(|q| q.order)?;
    let clip = frame.intersect(&background.content_mask.bounds);
    let mut result = Scene::default();
    let sx = frame.size.width.0 / profile.width;
    let sy = frame.size.height.0 / profile.height;
    for p in primitives(scene) {
        // A Div paints its own background before pushing child overflow.
        let surface =
            order(&p) == background.order && p.bounds() == &frame;
        if !surface
            && (order(&p) < background.order
                || !inside(p.content_mask().bounds, clip))
        {
            result.insert_primitive(p);
            continue;
        }
        let visible = p.bounds().intersect(&p.content_mask().bounds);
        let start = profile.bands.partition_point(|b| {
            frame.origin.y.0 + (b.y + b.height) * sy <= visible.origin.y.0
        });
        for band in &profile.bands[start..] {
            let y = frame.origin.y.0 + band.y * sy;
            if y >= visible.origin.y.0 + visible.size.height.0 {
                break;
            }
            let bounds = Bounds::new(
                point(
                    ScaledPixels(frame.origin.x.0 + band.x * sx),
                    ScaledPixels(y),
                ),
                size(
                    ScaledPixels(band.width * sx),
                    ScaledPixels(band.height * sy),
                ),
            );
            let bounds = visible.intersect(&bounds);
            if bounds.is_empty() {
                continue;
            }
            let mut part = p.clone();
            mask(&mut part).bounds = bounds;
            if let Primitive::Quad(q) = &mut part {
                // WGPU clips fragments, not vertex geometry. A full-screen
                // solid repeated for every band causes massive overdraw.
                // Cropping is exact only without borders, corners or gradients.
                if q.background.as_solid().is_some()
                    && q.border_widths == Default::default()
                    && q.corner_radii == Default::default()
                {
                    q.bounds = bounds;
                }
            }
            result.insert_primitive(part);
        }
    }
    result.finish();
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{
        point, rgba, size, ContentMask, Quad, ScaledPixels, Scene,
    };

    fn rect(x: f32, y: f32, w: f32, h: f32) -> gpui::Bounds<ScaledPixels> {
        gpui::Bounds::new(
            point(ScaledPixels(x), ScaledPixels(y)),
            size(ScaledPixels(w), ScaledPixels(h)),
        )
    }
    fn quad(
        bounds: gpui::Bounds<ScaledPixels>,
        mask: gpui::Bounds<ScaledPixels>,
        color: u32,
    ) -> Quad {
        Quad {
            bounds,
            content_mask: ContentMask { bounds: mask },
            background: rgba(color).into(),
            ..Default::default()
        }
    }
    #[test]
    fn moving_mask_clips_children_and_keeps_underlay_and_popup() {
        let full = rect(0., 0., 100., 100.);
        let front = rect(40., 0., 100., 100.);
        let clip = front.intersect(&full);
        let child = rect(40., 0., 70., 15.);
        let popup = rect(45., 0., 20., 8.);
        let mut scene = Scene::default();
        scene.insert_primitive(quad(full, full, 0x0000ffff));
        scene.insert_primitive(quad(front, full, 0xffffffff));
        scene.insert_primitive(quad(child, clip, 0xff0000ff));
        scene.insert_primitive(quad(popup, full, 0x00ff00ff));
        scene.finish();
        let profile = Profile::new(
            100.,
            100.,
            vec![
                Band {
                    x: 10.,
                    y: 0.,
                    width: 80.,
                    height: 10.,
                    opacity: 1.,
                },
                Band {
                    x: 0.,
                    y: 10.,
                    width: 100.,
                    height: 90.,
                    opacity: 1.,
                },
            ],
        )
        .unwrap();
        let output = clip_scene(&scene, front, &profile).unwrap();
        assert!(output
            .quads
            .iter()
            .any(|q| q.bounds == full && q.content_mask.bounds == full));
        assert!(output
            .quads
            .iter()
            .any(|q| q.bounds == popup && q.content_mask.bounds == full));
        let edge = point(ScaledPixels(42.), ScaledPixels(2.));
        let inside = point(ScaledPixels(52.), ScaledPixels(2.));
        assert!(!output
            .quads
            .iter()
            .filter(|q| q.background == rgba(0xffffffff).into())
            .any(|q| q.content_mask.bounds.contains(&edge)));
        let children: Vec<_> = output
            .quads
            .iter()
            .filter(|q| q.background == rgba(0xff0000ff).into())
            .collect();
        assert!(!children.is_empty());
        assert!(!children
            .iter()
            .any(|q| q.content_mask.bounds.contains(&edge)));
        assert!(children
            .iter()
            .any(|q| q.content_mask.bounds.contains(&inside)));
    }
    #[test]
    fn contour_keeps_existing_opacity_for_shared_pixel_coverage() {
        let bounds = rect(0., 0., 100., 100.);
        let original = quad(bounds, bounds, 0xff000080);
        let mut scene = Scene::default();
        scene.insert_primitive(original);
        scene.finish();
        let profile = Profile::new(
            100.,
            100.,
            vec![Band {
                x: 0.,
                y: 0.,
                width: 100.,
                height: 100.,
                opacity: 0.5,
            }],
        )
        .unwrap();
        let output = clip_scene(&scene, bounds, &profile).unwrap();
        assert_eq!(output.quads.len(), 1);
        assert_eq!(output.quads[0].background, original.background);
    }
    #[test]
    fn plain_bands_rasterize_only_their_visible_area() {
        let bounds = rect(40., 0., 100., 100.);
        let mut scene = Scene::default();
        scene.insert_primitive(quad(bounds, bounds, 0xff000080));
        scene.finish();
        let profile = Profile::new(
            100.,
            100.,
            vec![
                Band {
                    x: 10.,
                    y: 0.,
                    width: 80.,
                    height: 50.,
                    opacity: 1.,
                },
                Band {
                    x: 0.,
                    y: 50.,
                    width: 100.,
                    height: 50.,
                    opacity: 1.,
                },
            ],
        )
        .unwrap();
        let output = clip_scene(&scene, bounds, &profile).unwrap();
        for q in &output.quads {
            assert_eq!(
                q.bounds, q.content_mask.bounds,
                "fragment clipping alone still rasterizes the full screen"
            );
        }
    }

    #[test]
    fn styled_bands_keep_the_original_shape_geometry() {
        let bounds = rect(40., 0., 100., 100.);
        let plain = quad(bounds, bounds, 0xff000080);
        let mut bordered = plain;
        bordered.border_widths.top = ScaledPixels(2.);
        let mut rounded = plain;
        rounded.corner_radii.top_left = ScaledPixels(12.);
        let mut gradient = plain;
        gradient.background = gpui::linear_gradient(
            90.,
            gpui::linear_color_stop(rgba(0xff0000ff), 0.),
            gpui::linear_color_stop(rgba(0x0000ffff), 1.),
        );
        for original in [bordered, rounded, gradient] {
            let mut scene = Scene::default();
            scene.insert_primitive(original);
            scene.finish();
            let profile = Profile::new(
                100.,
                100.,
                vec![Band {
                    x: 10.,
                    y: 0.,
                    width: 80.,
                    height: 100.,
                    opacity: 1.,
                }],
            )
            .unwrap();
            let output = clip_scene(&scene, bounds, &profile).unwrap();
            assert!(!output.quads.is_empty());
            for q in output.quads {
                assert_eq!(q.bounds, original.bounds);
                assert_eq!(q.background, original.background);
                assert_eq!(q.border_widths, original.border_widths);
                assert_eq!(q.corner_radii, original.corner_radii);
            }
        }
    }

    #[test]
    fn aligned_screen_uses_the_original_scene() {
        let bounds = rect(0., 0., 100., 100.);
        let mut scene = Scene::default();
        scene.insert_primitive(quad(bounds, bounds, 0x0000ffff));
        scene.insert_primitive(quad(bounds, bounds, 0xffffffff));
        scene.finish();
        set_profile(
            100.,
            100.,
            vec![Band {
                x: 10.,
                y: 0.,
                width: 80.,
                height: 100.,
                opacity: 1.,
            }],
        );
        STATE.with_borrow_mut(|state| {
            state.active[CHAT] = true;
            state.frames[CHAT] = Some(Bounds::new(
                point(gpui::px(0.), gpui::px(0.)),
                size(gpui::px(100.), gpui::px(100.)),
            ));
            state.scale = 1.;
        });
        assert_eq!(
            render(&scene),
            &scene as *const Scene,
            "the physical window already clips an aligned surface"
        );
        clear();
    }

    #[test]
    fn missing_surface_and_invalid_profile_do_no_work() {
        let mut scene = Scene::default();
        let bounds = rect(0., 0., 100., 100.);
        scene.insert_primitive(quad(bounds, bounds, 0xffffffff));
        scene.finish();
        let profile = Profile::new(
            100.,
            100.,
            vec![Band {
                x: 0.,
                y: 0.,
                width: 100.,
                height: 100.,
                opacity: 1.,
            }],
        )
        .unwrap();
        assert!(clip_scene(&scene, rect(40., 0., 100., 100.), &profile)
            .is_none());
        assert!(Profile::new(f32::NAN, 100., vec![]).is_none());
        assert!(Profile::new(
            100.,
            100.,
            vec![Band {
                x: 0.,
                y: 0.,
                width: 100.,
                height: 100.,
                opacity: -1.
            },]
        )
        .is_none());
    }
}
