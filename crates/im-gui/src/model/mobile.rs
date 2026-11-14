//! Phone geometry, independent of the rendering backend.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
    pub keyboard: f32,
}

impl Insets {
    /// Returns x, y, width, height in logical points.
    pub fn content(self, width: f32, height: f32) -> [f32; 4] {
        let positive = |n: f32| if n.is_finite() { n.max(0.) } else { 0. };
        let (width, height) = (positive(width), positive(height));
        let left = positive(self.left).min(width);
        let top = positive(self.top).min(height);
        let bottom = positive(self.bottom).max(positive(self.keyboard));
        [
            left,
            top,
            (width - left - positive(self.right)).max(0.),
            (height - top - bottom).max(0.),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_replaces_bottom_safe_area_instead_of_adding_to_it() {
        let insets = Insets {
            top: 59.,
            bottom: 34.,
            keyboard: 320.,
            ..Default::default()
        };
        assert_eq!(insets.content(393., 852.), [0., 59., 393., 473.]);
        let closed = Insets { keyboard: 0., ..insets };
        assert_eq!(closed.content(393., 852.), [0., 59., 393., 759.]);
    }

    #[test]
    fn landscape_and_invalid_geometry_stay_inside_the_window() {
        let insets = Insets {
            left: 59.,
            right: 59.,
            bottom: 21.,
            ..Default::default()
        };
        assert_eq!(insets.content(852., 393.), [59., 0., 734., 372.]);
        let bad = Insets {
            top: 1000.,
            left: -1.,
            keyboard: f32::NAN,
            ..Default::default()
        };
        assert_eq!(bad.content(393., 852.), [0., 852., 393., 0.]);
    }
}
