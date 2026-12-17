//! Color types for frit, with explicit gamma encoding.
//!
//! This crate has no frit dependencies. Every other frit crate that handles colors uses its types, and `frit`
//! re-exports it, so applications normally reach it through `use frit::*`.
//!
//! See the wgpu wiki on sRGB: <https://github.com/gfx-rs/wgpu/wiki/Texture-Color-Formats-and-Srgb-conversions>
//!
//! In short:
//! - sRGB is a color space: a set of primaries and a transfer function, the gamma curve. Colors in it can be stored
//!   linear or gamma-encoded. In practice, "sRGB" on its own (in image formats, CSS, or the names of texture formats
//!   such as `Rgba8UnormSrgb`) means gamma-encoded, and the linear form is called "linear sRGB".
//! - Colors that people supply, such as images and hex codes, are almost always gamma-encoded.
//! - Colors must be linear to be blended or shaded correctly.
//! - An ordinary (8-bit) screen expects gamma-encoded values.
//!
//! What a shader should output depends on the format of its render target:
//! - On an sRGB format (`Rgba8UnormSrgb`, `Bgra8UnormSrgb`), the GPU gamma-encodes on write, and decodes to blend and
//!   to sample, so the shader outputs linear colors and blending is linear.
//! - On other integer formats (`Rgba8Unorm`), the GPU stores what the shader outputs. To display correctly, the shader
//!   must output gamma-encoded colors itself, and blending happens on the encoded values.
//! - Float formats (`Rgba16Float`, used for HDR) are linear.
//!
//! So use linear colors everywhere you can, including in shaders, and gamma-encode only where colors leave for
//! something that expects encoded values: image data, or a render target of the second kind. Frit's renderer
//! handles render targets: desktop apps get an sRGB surface, and on a host's target that isn't sRGB, frit encodes in
//! its shader.
//!
//! This crate provides [`Rgba`], which stores linear colors as four f32s, and [`Rgba8Gamma`], which stores
//! gamma-encoded colors as four u8s.
//!
//! # Example
//!
//! ```
//! use frit_color::{Rgba, Rgba8Gamma};
//!
//! // Hex codes are gamma-encoded, so parse them as `Rgba8Gamma`, then convert to linear for drawing.
//! let accent: Rgba8Gamma = "#426074".parse().unwrap();
//! let linear = Rgba::from(accent);
//! assert!(linear.r < 0.26); // 0x42 is about 0.26 gamma-encoded, and darker once linear
//!
//! // Converting back gives the original bytes.
//! assert_eq!(Rgba8Gamma::from(linear), accent);
//! ```
//!
//! Both types deserialize (with serde) from a hex string (`"#rrggbb"` or `"#aarrggbb"`), from an integer
//! (`0xAARRGGBB`), or from a sequence of three or four bytes (`[r, g, b]` or `[r, g, b, a]`). The bytes are always
//! gamma-encoded. [`Rgba`] converts them to linear when it deserializes.
//!
//! # The `color` crate
//!
//! With the `color` feature, the types convert to and from those of the [`color`](https://docs.rs/color) crate, which
//! has other color spaces (Oklab, Display P3) and CSS syntax: [`Rgba`] with its `AlphaColor<LinearSrgb>`, and
//! [`Rgba8Gamma`] with its `Rgba8` and `AlphaColor<Srgb>`. Convert a color in another space to one of those first, with
//! `AlphaColor::convert`; one that sRGB can't show then has channels outside 0 to 1, which [`Rgba`] keeps. A release of
//! this crate that moves to an incompatible version of `color` is a breaking release.

#![warn(missing_docs)]

#[cfg(feature = "color")]
mod interop;

use std::{
    fmt,
    hash::{Hash, Hasher},
    str::FromStr,
};

use bytemuck::{Pod, Zeroable};
use fast_srgb8::{f32_to_srgb8, srgb8_to_f32};
use serde::{Deserialize, Deserializer, Serialize, de};

/// A linear RGBA color, with each channel stored as an `f32`, normally between 0 and 1.
///
/// Use this for everything except where colors enter or leave as gamma-encoded bytes (image data and hex codes):
/// blending, shading, theme colors and vertex colors. Alpha is straight (not premultiplied).
///
/// It serializes and deserializes through [`Rgba8Gamma`], so in files it is written gamma-encoded.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[serde(from = "Rgba8Gamma", into = "Rgba8Gamma")]
#[repr(C)]
pub struct Rgba {
    /// Red, linear.
    pub r: f32,
    /// Green, linear.
    pub g: f32,
    /// Blue, linear.
    pub b: f32,
    /// Alpha (opacity), from 0 (transparent) to 1 (opaque).
    pub a: f32,
}

impl Rgba {
    /// Fully transparent black.
    pub const NONE: Rgba = Rgba::new(0.0, 0.0, 0.0, 0.0);
    /// Opaque black.
    pub const BLACK: Rgba = Rgba::new_opaque(0.0, 0.0, 0.0);
    /// Opaque white.
    pub const WHITE: Rgba = Rgba::new_opaque(1.0, 1.0, 1.0);
    /// Opaque gray (50% linear, which looks lighter than mid-gray on screen).
    pub const GRAY: Rgba = Rgba::new_opaque(0.5, 0.5, 0.5);
    /// Opaque red.
    pub const RED: Rgba = Rgba::new_opaque(1.0, 0.0, 0.0);
    /// Opaque green.
    pub const GREEN: Rgba = Rgba::new_opaque(0.0, 1.0, 0.0);
    /// Opaque blue.
    pub const BLUE: Rgba = Rgba::new_opaque(0.0, 0.0, 1.0);
    /// Opaque yellow.
    pub const YELLOW: Rgba = Rgba::new_opaque(1.0, 1.0, 0.0);
    /// Opaque magenta.
    pub const MAGENTA: Rgba = Rgba::new_opaque(1.0, 0.0, 1.0);
    /// Opaque cyan.
    pub const CYAN: Rgba = Rgba::new_opaque(0.0, 1.0, 1.0);

    /// Creates a color from linear channels.
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Rgba { r, g, b, a }
    }
    /// Creates an opaque color from linear channels.
    pub const fn new_opaque(r: f32, g: f32, b: f32) -> Self {
        Rgba { r, g, b, a: 1.0 }
    }
    /// Returns this color with its alpha replaced by `a`.
    pub fn with_alpha(self, a: f32) -> Self {
        Rgba { a, ..self }
    }
    /// Returns this color with its alpha multiplied by `rhs`, for fading.
    pub fn mul_alpha(self, rhs: f32) -> Self {
        Rgba {
            a: self.a * rhs,
            ..self
        }
    }
    /// Linearly interpolates every channel, including alpha, from `self` (at `t = 0`) to `rhs` (at `t = 1`).
    pub fn lerp(self, rhs: Rgba, t: f32) -> Self {
        fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
            (a * (1.0 - t)) + (b * t)
        }
        Rgba {
            r: lerp_f32(self.r, rhs.r, t),
            g: lerp_f32(self.g, rhs.g, t),
            b: lerp_f32(self.b, rhs.b, t),
            a: lerp_f32(self.a, rhs.a, t),
        }
    }
    /// Moves the color towards white by `amount` (0 to 1), keeping its alpha.
    pub fn lighten(self, amount: f32) -> Self {
        Rgba {
            a: self.a,
            ..self.lerp(Self::WHITE, amount)
        }
    }
    /// Moves the color towards black by `amount` (0 to 1), keeping its alpha.
    pub fn darken(self, amount: f32) -> Self {
        Rgba {
            a: self.a,
            ..self.lerp(Self::BLACK, amount)
        }
    }
}
impl Default for Rgba {
    fn default() -> Self {
        Rgba::WHITE
    }
}

impl From<Rgba> for u32 {
    fn from(value: Rgba) -> Self {
        Rgba8Gamma::from(value).into()
    }
}

impl std::ops::Mul<f32> for Rgba {
    type Output = Self;
    fn mul(self, rhs: f32) -> Self {
        Rgba {
            r: self.r * rhs,
            g: self.g * rhs,
            b: self.b * rhs,
            a: self.a,
        }
    }
}
impl std::ops::MulAssign<f32> for Rgba {
    fn mul_assign(&mut self, rhs: f32) {
        self.r *= rhs;
        self.g *= rhs;
        self.b *= rhs;
    }
}
impl std::ops::Mul for Rgba {
    type Output = Self;
    fn mul(self, rhs: Rgba) -> Self {
        Rgba {
            r: self.r * rhs.r,
            g: self.g * rhs.g,
            b: self.b * rhs.b,
            a: self.a * rhs.a,
        }
    }
}
impl std::ops::MulAssign for Rgba {
    fn mul_assign(&mut self, rhs: Rgba) {
        self.r *= rhs.r;
        self.g *= rhs.g;
        self.b *= rhs.b;
        self.a *= rhs.a;
    }
}

/// Deterministically hash an `f32`, treating all NANs as equal, and ignoring the sign of zero.
#[inline]
fn f32_hash<H: Hasher>(state: &mut H, f: f32) {
    if f == 0.0 {
        state.write_u8(0);
    } else if f.is_nan() {
        state.write_u8(1);
    } else {
        f.to_bits().hash(state);
    }
}
impl Hash for Rgba {
    fn hash<H: Hasher>(&self, state: &mut H) {
        f32_hash(state, self.r);
        f32_hash(state, self.g);
        f32_hash(state, self.b);
        f32_hash(state, self.a);
    }
}

fn default_alpha() -> u8 {
    u8::MAX
}

/// A gamma-encoded (sRGB) RGBA color, with each channel stored as a `u8`.
///
/// This is the format of image data and of colors written by people (hex codes). Convert it to [`Rgba`] before
/// doing any arithmetic on it. It parses from `"#rrggbb"` or `"#aarrggbb"` (the `#` is optional), and displays as
/// `#AARRGGBB`.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[serde(into = "u32")]
#[repr(C)]
pub struct Rgba8Gamma {
    /// Red, gamma-encoded.
    pub r: u8,
    /// Green, gamma-encoded.
    pub g: u8,
    /// Blue, gamma-encoded.
    pub b: u8,
    /// Alpha (opacity). Alpha is never gamma-encoded.
    #[serde(default = "default_alpha")]
    pub a: u8,
}

impl Rgba8Gamma {
    /// Opaque black.
    pub const BLACK: Rgba8Gamma = Rgba8Gamma::new_opaque(0, 0, 0);
    /// Opaque white.
    pub const WHITE: Rgba8Gamma = Rgba8Gamma::new_opaque(255, 255, 255);
    /// Creates a color from gamma-encoded channels.
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Rgba8Gamma { r, g, b, a }
    }
    /// Creates an opaque color from gamma-encoded channels.
    pub const fn new_opaque(r: u8, g: u8, b: u8) -> Self {
        Rgba8Gamma { r, g, b, a: u8::MAX }
    }
}
impl Default for Rgba8Gamma {
    fn default() -> Self {
        Rgba8Gamma::WHITE
    }
}

impl From<u32> for Rgba8Gamma {
    fn from(value: u32) -> Self {
        let bytes = value.to_be_bytes();
        Rgba8Gamma::new(bytes[1], bytes[2], bytes[3], bytes[0])
    }
}
impl From<Rgba8Gamma> for u32 {
    fn from(value: Rgba8Gamma) -> Self {
        u32::from_be_bytes([value.a, value.r, value.g, value.b])
    }
}
/// Channels are rounded to the nearest byte, and clamped to the range of one.
impl From<Rgba> for Rgba8Gamma {
    fn from(value: Rgba) -> Self {
        Rgba8Gamma {
            r: f32_to_srgb8(value.r),
            g: f32_to_srgb8(value.g),
            b: f32_to_srgb8(value.b),
            a: (value.a * 255.0).round() as u8,
        }
    }
}
impl From<Rgba8Gamma> for Rgba {
    fn from(value: Rgba8Gamma) -> Self {
        Rgba {
            r: srgb8_to_f32(value.r),
            g: srgb8_to_f32(value.g),
            b: srgb8_to_f32(value.b),
            a: value.a as f32 / 255.0,
        }
    }
}

impl FromStr for Rgba8Gamma {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.strip_prefix('#').unwrap_or(s);
        let has_alpha = if s.len() == 8 {
            true
        } else if s.len() == 6 {
            false
        } else {
            return Err("wrong length".to_string());
        };
        // `from_str_radix` takes a sign too.
        if !s.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("not a hexadecimal number".to_string());
        }
        let mut value = u32::from_str_radix(s, 16).map_err(|e| e.to_string())?;
        if !has_alpha {
            value |= 0xFF000000;
        }
        Ok(value.into())
    }
}
impl fmt::Display for Rgba8Gamma {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:08X}", u32::from(*self))
    }
}

struct Rgba8GammaVisitor;

impl<'de> de::Visitor<'de> for Rgba8GammaVisitor {
    type Value = Rgba8Gamma;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("an integer, string, or sequence")
    }

    fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        u32::try_from(v).map(Into::into).map_err(E::custom)
    }
    fn visit_u32<E>(self, v: u32) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(v.into())
    }
    fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        u32::try_from(v).map(Into::into).map_err(E::custom)
    }
    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        FromStr::from_str(value).map_err(E::custom)
    }
    fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
    where
        A: de::SeqAccess<'de>,
    {
        use de::Error;
        let r = seq.next_element()?.ok_or(A::Error::invalid_length(0, &"3 or 4"))?;
        let g = seq.next_element()?.ok_or(A::Error::invalid_length(1, &"3 or 4"))?;
        let b = seq.next_element()?.ok_or(A::Error::invalid_length(2, &"3 or 4"))?;
        let a = seq.next_element()?.unwrap_or(default_alpha());
        Ok(Rgba8Gamma { r, g, b, a })
    }
}
impl<'de> Deserialize<'de> for Rgba8Gamma {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(Rgba8GammaVisitor)
    }
}

#[cfg(test)]
mod tests {
    use std::hash::DefaultHasher;

    use serde::de::{
        IntoDeserializer,
        value::{Error, SeqDeserializer},
    };

    use super::*;

    #[test]
    fn every_byte_survives_becoming_linear() {
        for byte in 0..=u8::MAX {
            let color = Rgba8Gamma::new(byte, byte, byte, byte);
            assert_eq!(Rgba8Gamma::from(Rgba::from(color)), color);
        }
    }

    #[test]
    fn channels_are_rounded_and_clamped() {
        let alpha = |a| Rgba8Gamma::from(Rgba::BLACK.with_alpha(a)).a;
        assert_eq!(alpha(0.5), 128);
        assert_eq!(alpha(0.999), 255);
        assert_eq!(alpha(0.001), 0);
        assert_eq!(
            Rgba8Gamma::from(Rgba::new(-1.0, 2.0, 0.0, 2.0)),
            Rgba8Gamma::new(0, 255, 0, 255)
        );
        assert_eq!(alpha(-1.0), 0);
    }

    #[test]
    fn hex_strings_parse() {
        let parse = |s: &str| s.parse::<Rgba8Gamma>();
        let opaque = Rgba8Gamma::new_opaque(0x42, 0x60, 0x74);
        assert_eq!(parse("#426074"), Ok(opaque));
        assert_eq!(parse("426074"), Ok(opaque));
        let translucent = Rgba8Gamma::new(0xab, 0xcd, 0xef, 0x80);
        assert_eq!(parse("#80abcdef"), Ok(translucent));
        assert_eq!(parse("#80ABCDEF"), Ok(translucent));
        assert_eq!(parse(&translucent.to_string()), Ok(translucent));
        // Six or eight bytes that aren't all digits, the sign included.
        for wrong in ["", "#", "#123", "#12345g", "#+12345", "#-1234567", "##12345", "#ééé"] {
            assert!(parse(wrong).is_err(), "{wrong:?} parsed");
        }
    }

    #[test]
    fn colors_deserialize_from_strings_integers_and_bytes() {
        let opaque = Rgba8Gamma::new_opaque(0x42, 0x60, 0x74);
        let translucent = Rgba8Gamma::new(0x42, 0x60, 0x74, 0x80);
        let string = IntoDeserializer::<Error>::into_deserializer("#426074");
        assert_eq!(Rgba8Gamma::deserialize(string), Ok(opaque));
        let integer = IntoDeserializer::<Error>::into_deserializer(0x80426074_u32);
        assert_eq!(Rgba8Gamma::deserialize(integer), Ok(translucent));
        // Formats give integers their widest type.
        let integer = IntoDeserializer::<Error>::into_deserializer(0x80426074_i64);
        assert_eq!(Rgba8Gamma::deserialize(integer), Ok(translucent));
        let integer = IntoDeserializer::<Error>::into_deserializer(1_u64 << 32);
        assert!(Rgba8Gamma::deserialize(integer).is_err());

        let bytes = |bytes: &[u8]| Rgba8Gamma::deserialize(SeqDeserializer::<_, Error>::new(bytes.iter().copied()));
        assert_eq!(bytes(&[0x42, 0x60, 0x74]), Ok(opaque));
        assert_eq!(bytes(&[0x42, 0x60, 0x74, 0x80]), Ok(translucent));
        assert!(bytes(&[0x42, 0x60]).is_err());

        let string = IntoDeserializer::<Error>::into_deserializer("#426074");
        assert_eq!(Rgba::deserialize(string), Ok(opaque.into()));
    }

    #[test]
    fn changing_the_brightness_keeps_the_alpha() {
        let gray = Rgba::GRAY.with_alpha(0.25);
        assert_eq!(gray.lighten(0.5), Rgba::new(0.75, 0.75, 0.75, 0.25));
        assert_eq!(gray.darken(0.5), Rgba::new(0.25, 0.25, 0.25, 0.25));
        assert_eq!(gray * 0.5, Rgba::new(0.25, 0.25, 0.25, 0.25));
        assert_eq!(gray.mul_alpha(0.5), Rgba::new(0.5, 0.5, 0.5, 0.125));
        assert_eq!(gray.lerp(Rgba::NONE, 1.0), Rgba::NONE);
    }

    #[test]
    fn equal_colors_hash_alike() {
        let hash = |color: Rgba| {
            let mut hasher = DefaultHasher::new();
            color.hash(&mut hasher);
            hasher.finish()
        };
        let negative_zero = Rgba::new(-0.0, 0.0, -0.0, 1.0);
        assert_eq!(negative_zero, Rgba::BLACK);
        assert_eq!(hash(negative_zero), hash(Rgba::BLACK));
        assert_ne!(hash(Rgba::WHITE), hash(Rgba::BLACK));
    }
}
