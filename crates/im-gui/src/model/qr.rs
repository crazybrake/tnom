//! The QR code of an invitation as a square of dark and light modules.
//! The view draws the modules as rectangles; there is no text form.
use zeroize::Zeroizing;

/// The empty border around the code, in modules.
pub const QUIET: usize = 4;

/// The modules, row by row, with the quiet border. The modules hold
/// the secret too, so they stay in zeroized memory.
pub struct QrModules {
    pub side: usize,
    dark: Zeroizing<Vec<u8>>,
}

impl QrModules {
    // the modules go into a buffer with its final capacity, so that a
    // growing vector leaves no freed copy.
    pub fn new(text: &str) -> Option<Self> {
        let qr = qrcode::QrCode::new(text.as_bytes()).ok()?;
        let width = qr.width();
        let side = width + 2 * QUIET;
        let mut dark = Zeroizing::new(Vec::with_capacity(side * side));
        let inside = |v: usize| (QUIET..QUIET + width).contains(&v);
        for y in 0..side {
            for x in 0..side {
                let on = inside(x)
                    && inside(y)
                    && qr[(x - QUIET, y - QUIET)] == qrcode::Color::Dark;
                dark.push(u8::from(on));
            }
        }
        Some(Self { side, dark })
    }

    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        x < self.side && y < self.side && self.dark[y * self.side + x] == 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_has_finder_squares_inside_a_quiet_border() {
        let qr = QrModules::new("tnom:abcdef").unwrap();
        // version 1 is 21 modules wide.
        assert_eq!(qr.side, 21 + 2 * QUIET);
        assert!(!qr.is_dark(0, 0));
        assert!(qr.is_dark(QUIET, QUIET));
        assert!(!qr.is_dark(QUIET + 1, QUIET + 1));
        assert!(!qr.is_dark(qr.side, 0));
    }
}
