//! Conversions to and from the `color` crate's types, with the `color` feature.

use color::{AlphaColor, LinearSrgb, Rgba8, Srgb};

use crate::{Rgba, Rgba8Gamma};

impl From<Rgba> for AlphaColor<LinearSrgb> {
    fn from(value: Rgba) -> Self {
        AlphaColor::new([value.r, value.g, value.b, value.a])
    }
}
impl From<AlphaColor<LinearSrgb>> for Rgba {
    fn from(value: AlphaColor<LinearSrgb>) -> Self {
        let [r, g, b, a] = value.components;
        Rgba { r, g, b, a }
    }
}

impl From<Rgba8Gamma> for Rgba8 {
    fn from(value: Rgba8Gamma) -> Self {
        let Rgba8Gamma { r, g, b, a } = value;
        Rgba8 { r, g, b, a }
    }
}
impl From<Rgba8> for Rgba8Gamma {
    fn from(value: Rgba8) -> Self {
        let Rgba8 { r, g, b, a } = value;
        Rgba8Gamma { r, g, b, a }
    }
}

impl From<Rgba8Gamma> for AlphaColor<Srgb> {
    fn from(value: Rgba8Gamma) -> Self {
        Rgba8::from(value).into()
    }
}
/// Channels are rounded to the nearest byte, and clamped to the range of one.
impl From<AlphaColor<Srgb>> for Rgba8Gamma {
    fn from(value: AlphaColor<Srgb>) -> Self {
        value.to_rgba8().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_crates_agree() {
        let ours = Rgba8Gamma::new(0x42, 0x60, 0x74, 0x80);
        let theirs = AlphaColor::<Srgb>::from(ours);
        assert_eq!(theirs, AlphaColor::from_rgba8(0x42, 0x60, 0x74, 0x80));
        assert_eq!(Rgba8Gamma::from(theirs), ours);
        // The two crates decode gamma to the same linear color.
        let linear = Rgba::from(theirs.convert::<LinearSrgb>());
        let expected = Rgba::from(ours);
        for (a, b) in [(linear.r, expected.r), (linear.g, expected.g), (linear.b, expected.b)] {
            assert!((a - b).abs() < 1e-4, "{a} {b}");
        }
        assert_eq!(linear.a, expected.a);
        assert_eq!(Rgba::from(AlphaColor::<LinearSrgb>::from(expected)), expected);
    }
}
