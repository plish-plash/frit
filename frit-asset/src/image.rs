//! Images: bitmaps and SVGs, rendered at the size they are drawn.

use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use frit_color::Rgba8Gamma;
use resvg::{tiny_skia, usvg};

use crate::{Bitmap, BitmapRect, BitmapSize};

/// The natural size of an [`Image`], in pixels: a bitmap's size, or the size an SVG declares, which needn't be whole.
pub type ImageSize = euclid::Size2D<f32, Image>;

/// A parsed SVG, which can be rendered at any size.
///
/// Text in it isn't drawn, since nothing is read from the system, not even fonts. Files it links to are never read
/// either, since an SVG can come from anyone. Of the images embedded in it, only SVGs are drawn.
pub struct Svg {
    tree: usvg::Tree,
}

/// The error from [`Svg::from_data`]: the data isn't an SVG that can be drawn.
#[derive(Debug)]
pub struct SvgError {
    message: String,
}

impl fmt::Display for SvgError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "invalid SVG: {}", self.message)
    }
}
impl std::error::Error for SvgError {}

impl Svg {
    /// Parses an SVG (not compressed: an `.svg` file, not `.svgz`).
    ///
    /// # Errors
    ///
    /// Returns an error if `data` isn't an SVG, or it has no size.
    pub fn from_data(data: &[u8]) -> Result<Self, SvgError> {
        // The default resolver opens any path that an image links to.
        let mut resolvers = usvg::Resolvers::default();
        resolvers.image_href.resolve_string = Box::new(|_, _, _| None);
        let tree = usvg::Tree::from_data(data, &usvg::Options::default(), &resolvers).map_err(|error| SvgError {
            message: error.to_string(),
        })?;
        Ok(Svg { tree })
    }
    /// The size the SVG declares, in pixels.
    pub fn size(&self) -> ImageSize {
        ImageSize::new(self.tree.size().width(), self.tree.size().height())
    }
    /// Renders the SVG stretched to `width` by `height` pixels, in its colors. `None` if either is 0.
    pub fn render(&self, width: u32, height: u32) -> Option<Bitmap> {
        self.render_part(BitmapSize::new(width, height), BitmapSize::new(width, height).into())
    }
    /// Renders the `part` that is shown of the SVG stretched to `size` pixels, which can be far larger than a bitmap
    /// could be: for a view that is zoomed in. `None` if `part` or `size` is empty.
    pub fn render_part(&self, size: BitmapSize, part: BitmapRect) -> Option<Bitmap> {
        if size.is_empty() || part.is_empty() {
            return None;
        }
        let mut pixmap = tiny_skia::Pixmap::new(part.width(), part.height())?;
        let natural = self.size();
        let transform =
            tiny_skia::Transform::from_scale(size.width as f32 / natural.width, size.height as f32 / natural.height)
                .post_translate(-(part.min.x as f32), -(part.min.y as f32));
        resvg::render(&self.tree, transform, &mut pixmap.as_mut());
        Some(from_pixmap(&pixmap))
    }
}

/// An image to show: a [`Bitmap`] or an [`Svg`], drawn at any size. An SVG is rendered at the size it is drawn, so it
/// is sharp at any scale; a bitmap is scaled.
///
/// The same image is drawn in its own colors as content (a picture), or as a template in one color (an icon), of which
/// only its coverage (its alpha) is used.
///
/// Cloning is cheap: the image is shared, and can be sent to other threads. Each image created from a bitmap or an
/// SVG has an id of its own, which renderers key what they render from it by, and which two images are equal by.
#[derive(Clone)]
pub struct Image {
    id: u64,
    source: Arc<Source>,
}

/// What an [`Image`] holds. The size of the variants doesn't matter: it is behind an `Arc`.
#[allow(clippy::large_enum_variant)]
enum Source {
    Bitmap(Bitmap),
    Svg(Svg),
}

impl From<Bitmap> for Image {
    fn from(bitmap: Bitmap) -> Self {
        Image::new(Source::Bitmap(bitmap))
    }
}
impl From<Svg> for Image {
    fn from(svg: Svg) -> Self {
        Image::new(Source::Svg(svg))
    }
}

impl Image {
    fn new(source: Source) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        Image {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            source: Arc::new(source),
        }
    }
    /// Parses an SVG image. See [`Svg::from_data`].
    ///
    /// # Errors
    ///
    /// Returns an error if `data` isn't an SVG, or it has no size.
    pub fn from_svg(data: &[u8]) -> Result<Self, SvgError> {
        Svg::from_data(data).map(Image::from)
    }
    /// The image's id, which no other image created by this program has.
    pub fn id(&self) -> u64 {
        self.id
    }
    /// The image's natural size, in pixels.
    pub fn size(&self) -> ImageSize {
        match &*self.source {
            Source::Bitmap(bitmap) => bitmap.size().to_f32().cast_unit(),
            Source::Svg(svg) => svg.size(),
        }
    }
    /// The bitmap, if the image is one.
    pub fn bitmap(&self) -> Option<&Bitmap> {
        match &*self.source {
            Source::Bitmap(bitmap) => Some(bitmap),
            Source::Svg(_) => None,
        }
    }
    /// The SVG, if the image is one.
    pub fn svg(&self) -> Option<&Svg> {
        match &*self.source {
            Source::Bitmap(_) => None,
            Source::Svg(svg) => Some(svg),
        }
    }
    /// Renders the image stretched to `width` by `height` pixels, in its colors: an SVG is drawn at that size, and a
    /// bitmap scaled smoothly (see [`Bitmap::reduced`]), and not at all if it has that size already. `None` if either
    /// is 0.
    pub fn render(&self, width: u32, height: u32) -> Option<Bitmap> {
        match &*self.source {
            Source::Svg(svg) => svg.render(width, height),
            Source::Bitmap(bitmap) => {
                let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
                // A side that gets smaller is averaged, and one that gets larger interpolated.
                let bitmap = bitmap.reduced(width, height);
                if bitmap.size() == BitmapSize::new(width, height) {
                    return Some(bitmap);
                }
                let source = to_pixmap(&bitmap)?;
                let transform = tiny_skia::Transform::from_scale(
                    width as f32 / bitmap.width() as f32,
                    height as f32 / bitmap.height() as f32,
                );
                pixmap.draw_pixmap(0, 0, source.as_ref(), &smooth(), transform, None);
                Some(from_pixmap(&pixmap))
            }
        }
    }
    /// Renders the image as a mask `size` pixels square: as large as fits, keeping its proportions, in the middle. The
    /// mask is white, with the image's coverage in alpha, so it can be drawn in any color, as icons are. `None` if
    /// `size` is 0 or the image is empty.
    pub fn render_mask(&self, size: u32) -> Option<Bitmap> {
        let mut pixmap = tiny_skia::Pixmap::new(size, size)?;
        let natural = self.size();
        if !(natural.width > 0.0 && natural.height > 0.0) {
            return None;
        }
        let scale = size as f32 / natural.width.max(natural.height);
        let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(
            (size as f32 - natural.width * scale) / 2.0,
            (size as f32 - natural.height * scale) / 2.0,
        );
        match &*self.source {
            Source::Svg(svg) => resvg::render(&svg.tree, transform, &mut pixmap.as_mut()),
            Source::Bitmap(bitmap) => {
                // Averaged down to the whole pixels it takes, of which the rest of the scaling is little.
                let reduced = bitmap.reduced(
                    (natural.width * scale).ceil() as u32,
                    (natural.height * scale).ceil() as u32,
                );
                let transform = transform.pre_scale(
                    natural.width / reduced.width() as f32,
                    natural.height / reduced.height() as f32,
                );
                let source = to_pixmap(&reduced)?;
                pixmap.draw_pixmap(0, 0, source.as_ref(), &smooth(), transform, None);
            }
        }
        let mut mask = Bitmap::new(size as usize, size as usize);
        for (out, pixel) in mask.color_data_mut().iter_mut().zip(pixmap.pixels()) {
            *out = Rgba8Gamma {
                r: 255,
                g: 255,
                b: 255,
                a: pixel.alpha(),
            };
        }
        Some(mask)
    }
    /// Whether the image is a bitmap without transparent pixels, so that nothing behind it shows. Every pixel is read,
    /// so keep the answer. `false` for any SVG, which usually has no background.
    pub fn is_opaque(&self) -> bool {
        (self.bitmap()).is_some_and(|bitmap| bitmap.color_data().iter().all(|pixel| pixel.a == u8::MAX))
    }
    /// Whether the image is drawn in one color: every pixel it covers by more than half has the same color, give or
    /// take a little. Drawn as a template, such an image loses nothing, so a provider of icons that may be in full
    /// color, such as the icons of an icon theme without `-symbolic` in their names, uses this to skip the others,
    /// which would become silhouettes. An SVG is drawn at twice its size to check.
    pub fn is_one_color(&self) -> bool {
        /// How far each channel may be from the first pixel's, out of 255.
        const TOLERANCE: u8 = 24;
        let size = self.size();
        let pixmap = match &*self.source {
            Source::Svg(svg) => {
                let (width, height) = ((size.width * 2.0).ceil() as u32, (size.height * 2.0).ceil() as u32);
                let Some(mut pixmap) = tiny_skia::Pixmap::new(width, height) else {
                    return true;
                };
                resvg::render(
                    &svg.tree,
                    tiny_skia::Transform::from_scale(2.0, 2.0),
                    &mut pixmap.as_mut(),
                );
                pixmap
            }
            Source::Bitmap(bitmap) => {
                let Some(pixmap) = to_pixmap(bitmap) else {
                    return true;
                };
                pixmap
            }
        };
        let mut covered = pixmap
            .pixels()
            .iter()
            .filter(|pixel| pixel.alpha() > 128)
            .map(|pixel| pixel.demultiply());
        let Some(first) = covered.next() else {
            return true;
        };
        covered.all(|color| {
            [
                (color.red(), first.red()),
                (color.green(), first.green()),
                (color.blue(), first.blue()),
            ]
            .into_iter()
            .all(|(a, b)| a.abs_diff(b) <= TOLERANCE)
        })
    }
}

impl PartialEq for Image {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for Image {}
impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let kind = match &*self.source {
            Source::Bitmap(_) => "bitmap",
            Source::Svg(_) => "svg",
        };
        let size = self.size();
        write!(f, "Image({kind} #{}, {}x{})", self.id, size.width, size.height)
    }
}

/// Smooth scaling, for bitmaps drawn at a larger size.
fn smooth() -> tiny_skia::PixmapPaint {
    tiny_skia::PixmapPaint {
        quality: tiny_skia::FilterQuality::Bicubic,
        ..Default::default()
    }
}

/// `bitmap` as a premultiplied pixmap, or `None` if it is empty.
fn to_pixmap(bitmap: &Bitmap) -> Option<tiny_skia::Pixmap> {
    let mut pixmap = tiny_skia::Pixmap::new(bitmap.width() as u32, bitmap.height() as u32)?;
    for (pixel, color) in pixmap.pixels_mut().iter_mut().zip(bitmap.color_data()) {
        *pixel = tiny_skia::ColorU8::from_rgba(color.r, color.g, color.b, color.a).premultiply();
    }
    Some(pixmap)
}

/// A premultiplied pixmap as a bitmap, with straight alpha.
fn from_pixmap(pixmap: &tiny_skia::Pixmap) -> Bitmap {
    let mut bitmap = Bitmap::new(pixmap.width() as usize, pixmap.height() as usize);
    for (out, pixel) in bitmap.color_data_mut().iter_mut().zip(pixmap.pixels()) {
        let color = pixel.demultiply();
        *out = Rgba8Gamma {
            r: color.red(),
            g: color.green(),
            b: color.blue(),
            a: color.alpha(),
        };
    }
    bitmap
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A red rectangle twice as wide as it is tall.
    const WIDE: &[u8] = br#"<svg width="16" height="8" xmlns="http://www.w3.org/2000/svg">
        <rect width="16" height="8" fill="red"/></svg>"#;

    #[test]
    fn svgs_render_in_color_at_any_size() {
        let image = Image::from_svg(WIDE).unwrap();
        assert_eq!(image.size(), ImageSize::new(16.0, 8.0));
        let bitmap = image.render(64, 32).unwrap();
        assert_eq!((bitmap.width(), bitmap.height()), (64, 32));
        let red = Rgba8Gamma {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        assert!(bitmap.color_data().iter().all(|pixel| *pixel == red));
        assert!(image.render(0, 4).is_none());
        assert!(image.svg().is_some() && image.bitmap().is_none());
    }

    #[test]
    fn files_an_svg_links_to_are_not_read() {
        let path = std::env::temp_dir().join(format!("frit-linked-{}.svg", std::process::id()));
        std::fs::write(&path, WIDE).unwrap();
        let drawn = |href: &str| {
            let svg = format!(
                r#"<svg width="16" height="8" xmlns="http://www.w3.org/2000/svg">
                <image href="{href}" width="16" height="8"/></svg>"#
            );
            let bitmap = Svg::from_data(svg.as_bytes()).unwrap().render(16, 8).unwrap();
            (svg, bitmap.color_data().iter().any(|pixel| pixel.a > 0))
        };
        let escaped = |svg: &str| -> String { svg.bytes().map(|byte| format!("%{byte:02x}")).collect() };
        let embedded = |svg: &str| format!("data:image/svg+xml,{}", escaped(svg));

        let (linking, linked) = drawn(path.to_str().unwrap());
        // An SVG embedded in it is drawn, but can't link to files either.
        let (_, inside) = drawn(&embedded(std::str::from_utf8(WIDE).unwrap()));
        let (_, linked_inside) = drawn(&embedded(&linking));
        std::fs::remove_file(&path).unwrap();
        assert!(!linked);
        assert!(inside);
        assert!(!linked_inside);
    }

    #[test]
    fn a_part_of_an_svg_is_the_same_as_in_the_whole() {
        let svg = Svg::from_data(
            br#"<svg width="16" height="8" xmlns="http://www.w3.org/2000/svg">
            <circle cx="8" cy="4" r="3" fill="blue"/></svg>"#,
        )
        .unwrap();
        let whole = svg.render(160, 80).unwrap();
        let part = BitmapRect::new(euclid::point2(40, 5), euclid::point2(100, 45));
        let rendered = svg.render_part(BitmapSize::new(160, 80), part).unwrap();
        assert_eq!((rendered.width(), rendered.height()), (60, 40));
        for (y, row) in rendered.color_data().chunks(60).enumerate() {
            let expected = &whole.color_data()[(y + 5) * 160 + 40..][..60];
            for (pixel, expected) in row.iter().zip(expected) {
                // At an edge, one of the 16 samples of a pixel may be on the other side.
                assert!(pixel.a.abs_diff(expected.a) <= 16, "{pixel:?} instead of {expected:?}");
            }
        }
    }

    #[test]
    fn only_a_bitmap_without_transparency_is_opaque() {
        assert!(!Image::from_svg(WIDE).unwrap().is_opaque());
        let mut bitmap = Bitmap::new(2, 2);
        bitmap.color_data_mut().fill(Rgba8Gamma::WHITE);
        assert!(Image::from(bitmap.clone()).is_opaque());
        bitmap.color_data_mut()[3].a = 254;
        assert!(!Image::from(bitmap).is_opaque());
    }

    #[test]
    fn masks_are_coverage_and_centered() {
        let image = Image::from_svg(WIDE).unwrap();
        let mask = image.render_mask(32).unwrap();
        assert_eq!((mask.width(), mask.height()), (32, 32));
        let pixel = |x: usize, y: usize| mask.color_data()[y * 32 + x];
        // A 2:1 image fills the width, and is centered vertically: 8 rows empty above and below.
        assert_eq!(pixel(0, 7).a, 0);
        assert_eq!(
            pixel(0, 8),
            Rgba8Gamma {
                r: 255,
                g: 255,
                b: 255,
                a: 255
            }
        );
        assert_eq!(pixel(31, 23).a, 255);
        assert_eq!(pixel(31, 24).a, 0);
        assert!(image.render_mask(0).is_none());
    }

    #[test]
    fn bitmaps_are_scaled() {
        let mut bitmap = Bitmap::new(2, 2);
        for pixel in bitmap.color_data_mut() {
            *pixel = Rgba8Gamma {
                r: 0,
                g: 0,
                b: 255,
                a: 255,
            };
        }
        let image = Image::from(bitmap);
        assert_eq!(image.size(), ImageSize::new(2.0, 2.0));
        assert_eq!(image.render_mask(8).unwrap().color_data()[4 * 8 + 4].a, 255);
        let scaled = image.render(8, 4).unwrap();
        assert_eq!(scaled.color_data()[2 * 8 + 4].b, 255);
        // At its own size, it is the bitmap itself.
        assert_eq!(image.render(2, 2).unwrap().data(), image.bitmap().unwrap().data());
    }

    #[test]
    fn colors_are_counted() {
        let svg = |body: &str| {
            let svg = format!(r#"<svg width="16" height="16" xmlns="http://www.w3.org/2000/svg">{body}</svg>"#);
            Image::from_svg(svg.as_bytes()).unwrap()
        };
        // Anti-aliased edges don't count as another color.
        let circles = r##"<circle cx="8" cy="8" r="5" fill="#444"/><circle cx="3" cy="3" r="2" fill="#444"/>"##;
        assert!(svg(circles).is_one_color());
        let halves = r##"<rect width="8" height="16" fill="#444"/><rect x="8" width="8" height="16" fill="#4285f4"/>"##;
        assert!(!svg(halves).is_one_color());
        // Classes recolor a symbolic icon, which is one color however its style sheet colors it.
        let styled = r##"<style>.ColorScheme-Text { color:#444444; }</style>
            <path style="fill:currentColor" class="ColorScheme-Text" d="M2,2 H14 V14 H2 Z"/>"##;
        assert!(svg(styled).is_one_color());
        assert!(svg("").is_one_color());
    }

    #[test]
    fn images_are_equal_by_id() {
        assert!(Image::from_svg(b"not an svg").is_err());
        let a = Image::from_svg(WIDE).unwrap();
        assert_ne!(a, Image::from_svg(WIDE).unwrap());
        assert_eq!(a, a.clone());
    }
}
