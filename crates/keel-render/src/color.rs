/// An RGBA colour with components in linear space, 0.0..=1.0.
///
/// Render targets use sRGB formats, so the GPU converts these linear values
/// to sRGB when writing pixels. Use [`Color::from_srgb8`] for colours picked
/// in an image editor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const BLACK: Self = Self::rgb(0.0, 0.0, 0.0);
    pub const WHITE: Self = Self::rgb(1.0, 1.0, 1.0);
    pub const TRANSPARENT: Self = Self::rgba(0.0, 0.0, 0.0, 0.0);

    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self::rgba(r, g, b, 1.0)
    }

    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Builds a colour from 8-bit sRGB values, as shown in image editors.
    pub fn from_srgb8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r: srgb_to_linear(r),
            g: srgb_to_linear(g),
            b: srgb_to_linear(b),
            a: f32::from(a) / 255.0,
        }
    }

    /// The colour as 8-bit sRGB values, matching what an sRGB render target
    /// stores for this colour.
    pub fn to_srgb8(self) -> [u8; 4] {
        [
            linear_to_srgb(self.r),
            linear_to_srgb(self.g),
            linear_to_srgb(self.b),
            (self.a.clamp(0.0, 1.0) * 255.0).round() as u8,
        ]
    }
}

impl From<Color> for wgpu::Color {
    fn from(c: Color) -> Self {
        Self {
            r: f64::from(c.r),
            g: f64::from(c.g),
            b: f64::from(c.b),
            a: f64::from(c.a),
        }
    }
}

pub(crate) fn srgb_to_linear(v: u8) -> f32 {
    let c = f32::from(v) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub(crate) fn linear_to_srgb(v: f32) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb8_round_trips() {
        for v in 0..=255u8 {
            let c = Color::from_srgb8(v, v, v, v);
            assert_eq!(c.to_srgb8(), [v, v, v, v]);
        }
    }

    #[test]
    fn primaries_are_exact() {
        assert_eq!(Color::rgb(1.0, 0.0, 0.0).to_srgb8(), [255, 0, 0, 255]);
        assert_eq!(Color::TRANSPARENT.to_srgb8(), [0, 0, 0, 0]);
    }
}
