/// A color: red, green, blue and straight (not premultiplied) alpha, each in 0..=1.
///
/// The components are in the framebuffer's own encoding, normally sRGB, as in Dear ImGui
/// and on the web. They are converted to 8 bits per channel when a vertex is written.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0.0, 0.0, 0.0, 0.0);
    pub const BLACK: Self = Self::rgb(0.0, 0.0, 0.0);
    pub const WHITE: Self = Self::rgb(1.0, 1.0, 1.0);

    #[inline]
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    #[inline]
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    #[inline]
    pub const fn rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        const S: f32 = 1.0 / 255.0;
        Self::rgba(r as f32 * S, g as f32 * S, b as f32 * S, a as f32 * S)
    }

    #[inline]
    pub const fn rgb8(r: u8, g: u8, b: u8) -> Self {
        Self::rgba8(r, g, b, 255)
    }

    /// An opaque color from `0xRRGGBB`.
    #[inline]
    pub const fn hex(rgb: u32) -> Self {
        Self::rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
    }

    /// A color from hue, saturation and value, each in 0..=1. The hue wraps around.
    pub fn hsv(h: f32, s: f32, v: f32) -> Self {
        if s == 0.0 {
            return Self::rgb(v, v, v);
        }
        // From Foley & van Dam p593.
        let h = h.rem_euclid(1.0) * 6.0;
        let f = h.fract();
        let p = v * (1.0 - s);
        let q = v * (1.0 - s * f);
        let t = v * (1.0 - s * (1.0 - f));
        match h as i32 {
            0 => Self::rgb(v, t, p),
            1 => Self::rgb(q, v, p),
            2 => Self::rgb(p, v, t),
            3 => Self::rgb(p, q, v),
            4 => Self::rgb(t, p, v),
            _ => Self::rgb(v, p, q),
        }
    }

    /// Hue, saturation and value, each in 0..=1. Alpha is not included.
    pub fn to_hsv(self) -> [f32; 3] {
        // http://lolengine.net/blog/2013/01/13/fast-rgb-to-hsv
        let (mut r, mut g, mut b) = (self.r, self.g, self.b);
        let mut k = 0.0;
        if g < b {
            std::mem::swap(&mut g, &mut b);
            k = -1.0;
        }
        if r < g {
            std::mem::swap(&mut r, &mut g);
            k = -2.0 / 6.0 - k;
        }
        let chroma = r - g.min(b);
        [
            (k + (g - b) / (6.0 * chroma + 1e-20)).abs(),
            chroma / (r + 1e-20),
            r,
        ]
    }

    #[inline]
    #[must_use]
    pub const fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    #[inline]
    #[must_use]
    pub const fn multiply_alpha(self, factor: f32) -> Self {
        Self {
            a: self.a * factor,
            ..self
        }
    }

    /// Interpolates every component, alpha included.
    #[must_use]
    pub fn lerp(self, to: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self::rgba(
            mix(self.r, to.r),
            mix(self.g, to.g),
            mix(self.b, to.b),
            mix(self.a, to.a),
        )
    }

    /// The opaque color seen when `over` is drawn on top of this one, whose own alpha is
    /// ignored.
    #[must_use]
    pub fn blend(self, over: Self) -> Self {
        self.lerp(over, over.a).with_alpha(1.0)
    }

    /// Whether drawing with this color leaves no trace, because its alpha rounds to 0.
    #[inline]
    pub fn is_invisible(self) -> bool {
        self.to_rgba8()[3] == 0
    }

    /// 8 bits per channel, saturating values outside 0..=1.
    #[inline]
    pub fn to_rgba8(self) -> [u8; 4] {
        // The cast saturates, so only rounding is left to do.
        let pack = |v: f32| (v * 255.0 + 0.5) as u8;
        [pack(self.r), pack(self.g), pack(self.b), pack(self.a)]
    }
}

impl From<[f32; 4]> for Color {
    #[inline]
    fn from([r, g, b, a]: [f32; 4]) -> Self {
        Self::rgba(r, g, b, a)
    }
}

impl From<[f32; 3]> for Color {
    #[inline]
    fn from([r, g, b]: [f32; 3]) -> Self {
        Self::rgb(r, g, b)
    }
}

impl From<Color> for [f32; 4] {
    #[inline]
    fn from(c: Color) -> Self {
        [c.r, c.g, c.b, c.a]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba8_round_trips() {
        for v in 0..=255u8 {
            let bytes = [v, 255 - v, v / 2, v];
            let [r, g, b, a] = bytes;
            assert_eq!(Color::rgba8(r, g, b, a).to_rgba8(), bytes);
        }
    }

    #[test]
    fn out_of_range_saturates() {
        assert_eq!(
            Color::rgba(-1.0, 2.0, f32::NAN, 1.0).to_rgba8(),
            [0, 255, 0, 255]
        );
    }

    #[test]
    fn hsv_round_trips() {
        for hex in [
            0xFF0000, 0x00FF00, 0x0000FF, 0x4296FA, 0x123456, 0xFEDCBA, 0x808080,
        ] {
            let color = Color::hex(hex);
            let [h, s, v] = color.to_hsv();
            assert_eq!(Color::hsv(h, s, v).to_rgba8(), color.to_rgba8());
        }
        assert_eq!(
            Color::hsv(-1.0 / 3.0, 1.0, 1.0).to_rgba8(),
            Color::hex(0x0000FF).to_rgba8()
        );
    }
}
