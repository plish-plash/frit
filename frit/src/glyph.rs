//! Rasterizing glyphs into images for the glyph atlas: outlines with skrifa and zeno, color glyphs from COLR tables
//! and color bitmaps from CBDT and sbix tables.
//!
//! Every image is RGBA in sRGB with straight alpha, so that one atlas texture holds both kinds: an outline is white,
//! with its coverage in alpha, and is drawn multiplied by the text color; a color glyph has its own colors.

use std::collections::HashMap;

use skrifa::{
    FontRef, GlyphId, MetadataProvider,
    bitmap::{BitmapData, BitmapFormat, BitmapStrikes, Origin},
    color::{Brush, ColorGlyphCollection, ColorPainter, CompositeMode, Transform},
    instance::{LocationRef, NormalizedCoord, Size},
    outline::{DrawSettings, HintingInstance, HintingOptions, OutlinePen, SmoothMode, Target},
    raw::{TableProvider, types::BoundingBox},
};
use zeno::{Command, Mask, Point, Stroke};

/// How many horizontal positions within a pixel a glyph is rasterized at. Glyphs are placed at the nearest one, so
/// that text is spaced as it was shaped while each glyph is rasterized only a few times.
pub(crate) const SUBPIXEL_STEPS: u8 = 4;

/// A glyph to rasterize.
pub(crate) struct GlyphRequest<'a> {
    /// The font's data and the index of the font in it (a collection file holds several).
    pub data: &'a [u8],
    pub index: u32,
    pub glyph: u32,
    /// The font size in physical pixels per em.
    pub size: f32,
    /// The position in the font's variation space.
    pub coords: &'a [NormalizedCoord],
    /// Which of [`SUBPIXEL_STEPS`] horizontal positions within a pixel the glyph's origin is at.
    pub subpixel: u8,
    /// Thickens the outline, for a bold face the font doesn't have.
    pub embolden: bool,
    /// Slants the outline by this angle in degrees, for an italic face the font doesn't have.
    pub skew: Option<f32>,
}

/// A rasterized glyph.
#[derive(Debug)]
pub(crate) struct GlyphImage {
    /// Where the image's top left corner is, relative to the glyph's origin on the baseline, in physical pixels (y
    /// down).
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    /// Whether the image has colors of its own. Otherwise it is white, and drawn in the text color.
    pub color: bool,
    /// RGBA, sRGB with straight alpha, row by row.
    pub data: Vec<u8>,
}

/// The hinting instances of the fonts and sizes rasterized so far, which are slow to create.
#[derive(Default)]
pub(crate) struct Rasterizer {
    hinting: HashMap<HintKey, Option<HintingInstance>>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct HintKey {
    font: u64,
    index: u32,
    size: u32,
    coords: Vec<i16>,
}

impl Rasterizer {
    /// The most hinting instances kept. Text uses few sizes, so this is only reached when the scale changes often.
    const HINTING_LIMIT: usize = 64;

    /// Rasterizes a glyph of the font whose data has the id `font` (fonts are only parsed when a glyph isn't cached).
    /// Returns `None` if the font can't be read or the glyph draws nothing, such as a space.
    pub fn rasterize(&mut self, font: u64, request: &GlyphRequest) -> Option<GlyphImage> {
        let font_ref = FontRef::from_index(request.data, request.index).ok()?;
        let glyph = GlyphId::new(request.glyph);
        let location = LocationRef::new(request.coords);
        let x_offset = request.subpixel as f32 / SUBPIXEL_STEPS as f32;
        if let Some(color_glyph) = ColorGlyphCollection::new(&font_ref).get(glyph) {
            let units_per_em = font_ref.head().map_or(1000, |head| head.units_per_em()).max(1) as f32;
            let scale = request.size / units_per_em;
            let base = Affine::new(scale, 0.0, 0.0, -scale, x_offset, 0.0).then_skew(request.skew);
            let bounds = color_glyph
                .bounding_box(location, Size::new(request.size))
                .map(|bounds| {
                    // The clip box is in pixels at the size, y up.
                    let skewed = Affine::new(1.0, 0.0, 0.0, -1.0, x_offset, 0.0).then_skew(request.skew);
                    Bounds::of_box(&bounds, skewed)
                })
                .or_else(|| {
                    let mut measure = ColorMeasure::new(&font_ref, location, base);
                    color_glyph.paint(location, &mut measure).ok()?;
                    measure.bounds
                })?;
            let mut painter = ColorCanvas::new(&font_ref, location, base, bounds.to_pixels(request.size)?);
            color_glyph.paint(location, &mut painter).ok()?;
            return Some(painter.into_image());
        }
        if let Some(image) = bitmap(&font_ref, glyph, request) {
            return Some(image);
        }
        let outline = font_ref.outline_glyphs().get(glyph)?;
        let mut pen = ZenoPen::new(Affine::new(1.0, 0.0, 0.0, -1.0, x_offset, 0.0).then_skew(request.skew));
        let hinting = self.hinting_instance(font, request, &font_ref);
        let settings = match hinting {
            Some(instance) => DrawSettings::hinted(instance, false),
            None => DrawSettings::unhinted(Size::new(request.size), location),
        };
        outline.draw(settings, &mut pen).ok()?;
        // A 24th of the size in all, as FreeType thickens glyphs.
        let embolden = request.embolden.then_some(request.size / 48.0);
        mask_image(&pen.commands, embolden)
    }

    fn hinting_instance(&mut self, font: u64, request: &GlyphRequest, font_ref: &FontRef) -> Option<&HintingInstance> {
        let key = HintKey {
            font,
            index: request.index,
            size: request.size.to_bits(),
            coords: request.coords.iter().map(|coord| coord.to_bits()).collect(),
        };
        if !self.hinting.contains_key(&key) && self.hinting.len() >= Self::HINTING_LIMIT {
            self.hinting.clear();
        }
        self.hinting
            .entry(key)
            .or_insert_with(|| {
                // Light hinting only moves points vertically, so glyphs keep the advances they were shaped with and
                // can be placed at subpixel positions.
                let options = HintingOptions::from(Target::from(SmoothMode::Light));
                let location = LocationRef::new(request.coords);
                HintingInstance::new(&font_ref.outline_glyphs(), Size::new(request.size), location, options).ok()
            })
            .as_ref()
    }
}

/// A 2D affine transform: `x' = a x + c y + e`, `y' = b x + d y + f`.
#[derive(Clone, Copy, Debug)]
struct Affine([f32; 6]);

impl Affine {
    const fn new(a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) -> Self {
        Affine([a, b, c, d, e, f])
    }
    fn apply(&self, x: f32, y: f32) -> Point {
        let [a, b, c, d, e, f] = self.0;
        Point::new(a * x + c * y + e, b * x + d * y + f)
    }
    /// `other`, then `self`.
    fn then(&self, other: &Affine) -> Affine {
        let [a, b, c, d, e, f] = self.0;
        let [a2, b2, c2, d2, e2, f2] = other.0;
        Affine([
            a * a2 + c * b2,
            b * a2 + d * b2,
            a * c2 + c * d2,
            b * c2 + d * d2,
            a * e2 + c * f2 + e,
            b * e2 + d * f2 + f,
        ])
    }
    /// This transform after slanting by `skew` degrees, keeping the baseline, for a synthesized italic. `self` maps
    /// to y-down pixels, so the slant moves points above the baseline (negative y) to the right.
    fn then_skew(self, skew: Option<f32>) -> Affine {
        match skew {
            Some(degrees) => Affine::new(1.0, 0.0, -degrees.to_radians().tan(), 1.0, 0.0, 0.0).then(&self),
            None => self,
        }
    }
}

impl From<Transform> for Affine {
    fn from(t: Transform) -> Self {
        Affine([t.xx, t.yx, t.xy, t.yy, t.dx, t.dy])
    }
}

/// Collects an outline as zeno path commands, transformed (from font coordinates, y up, to y-down pixels).
struct ZenoPen {
    transform: Affine,
    commands: Vec<Command>,
}

impl ZenoPen {
    fn new(transform: Affine) -> Self {
        ZenoPen {
            transform,
            commands: Vec::new(),
        }
    }
}

impl OutlinePen for ZenoPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.commands.push(Command::MoveTo(self.transform.apply(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.commands.push(Command::LineTo(self.transform.apply(x, y)));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let t = &self.transform;
        self.commands.push(Command::QuadTo(t.apply(cx0, cy0), t.apply(x, y)));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let t = &self.transform;
        self.commands
            .push(Command::CurveTo(t.apply(cx0, cy0), t.apply(cx1, cy1), t.apply(x, y)));
    }
    fn close(&mut self) {
        self.commands.push(Command::Close);
    }
}

/// How much of a pixel is covered by a shape together with a stroke along its edge, from how much each covers. Half of
/// the stroke is outside the shape and adds to it, except where the shape hardly reaches the pixel, and all of it does.
/// Taking only the larger of the two would leave a pale line along the shape's edge.
fn union_coverage(stroke: u8, fill: u8) -> u8 {
    stroke.max(fill.saturating_add(stroke / 2))
}

/// Rasterizes a path as a white image with its coverage in alpha, thickened by `embolden` pixels on each side.
fn mask_image(commands: &[Command], embolden: Option<f32>) -> Option<GlyphImage> {
    if commands.is_empty() {
        return None;
    }
    let (coverage, placement) = match embolden {
        Some(strength) => {
            // The stroke's bounds contain the fill's, so the fill is rendered into the same pixels and combined.
            let (mut stroke, placement) = Mask::new(commands).style(Stroke::new(strength * 2.0)).render();
            let (fill, _) = Mask::new(commands)
                .size(placement.width, placement.height)
                .offset(Point::new(-placement.left as f32, -placement.top as f32))
                .render();
            for (stroke, fill) in stroke.iter_mut().zip(fill) {
                *stroke = union_coverage(*stroke, fill);
            }
            (stroke, placement)
        }
        None => Mask::new(commands).render(),
    };
    if placement.width == 0 || placement.height == 0 {
        return None;
    }
    let data = coverage.iter().flat_map(|&alpha| [255, 255, 255, alpha]).collect();
    Some(GlyphImage {
        left: placement.left,
        top: placement.top,
        width: placement.width,
        height: placement.height,
        color: false,
        data,
    })
}

/// A glyph from the font's color bitmaps (CBDT or sbix, as emoji fonts on Linux and macOS have), scaled to the size.
fn bitmap(font: &FontRef, glyph: GlyphId, request: &GlyphRequest) -> Option<GlyphImage> {
    let strikes = BitmapStrikes::new(font);
    if !matches!(strikes.format(), Some(BitmapFormat::Cbdt | BitmapFormat::Sbix)) {
        return None;
    }
    let bitmap = strikes.glyph_for_size(Size::new(request.size), glyph)?;
    let (width, height) = (bitmap.width as usize, bitmap.height as usize);
    // Premultiplied RGBA, so that scaling blends colors correctly.
    let pixels: Vec<[f32; 4]> = match bitmap.data {
        BitmapData::Png(data) => {
            let image = frit_asset::Bitmap::read(std::io::Cursor::new(data)).ok()?;
            if image.width() != width || image.height() != height {
                return None;
            }
            image
                .data()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| {
                    let a = p[3] as f32 / 255.0;
                    [p[0] as f32 * a, p[1] as f32 * a, p[2] as f32 * a, p[3] as f32]
                })
                .collect()
        }
        BitmapData::Bgra(data) => {
            if data.len() < width * height * 4 {
                return None;
            }
            data.as_chunks::<4>()
                .0
                .iter()
                .take(width * height)
                .map(|p| [p[2] as f32, p[1] as f32, p[0] as f32, p[3] as f32])
                .collect()
        }
        BitmapData::Mask(_) => return None,
    };
    let scale = request.size / bitmap.ppem_y;
    let target_width = ((width as f32 * scale).round() as u32).max(1);
    let target_height = ((height as f32 * scale).round() as u32).max(1);
    let data = resample(&pixels, width, height, target_width as usize, target_height as usize);
    let (left, top) = match bitmap.placement_origin {
        Origin::TopLeft => (bitmap.inner_bearing_x * scale, -bitmap.inner_bearing_y * scale),
        Origin::BottomLeft => {
            let units_per_em = font.head().map_or(1000, |head| head.units_per_em()).max(1) as f32;
            let font_scale = request.size / units_per_em;
            let left = bitmap.bearing_x * font_scale + bitmap.inner_bearing_x * scale;
            let bottom = bitmap.bearing_y * font_scale + bitmap.inner_bearing_y * scale;
            (left, -bottom - target_height as f32)
        }
    };
    let subpixel = request.subpixel as f32 / SUBPIXEL_STEPS as f32;
    Some(GlyphImage {
        left: (left + subpixel).round() as i32,
        top: top.round() as i32,
        width: target_width,
        height: target_height,
        color: true,
        data,
    })
}

/// Scales premultiplied RGBA `pixels` (0 to 255) to the target size, averaging the source pixels each target pixel
/// covers, and returns straight-alpha RGBA bytes.
fn resample(pixels: &[[f32; 4]], width: usize, height: usize, target_width: usize, target_height: usize) -> Vec<u8> {
    let mut data = Vec::with_capacity(target_width * target_height * 4);
    let (sx, sy) = (width as f32 / target_width as f32, height as f32 / target_height as f32);
    for ty in 0..target_height {
        let (y0, y1) = (ty as f32 * sy, (ty + 1) as f32 * sy);
        for tx in 0..target_width {
            let (x0, x1) = (tx as f32 * sx, (tx + 1) as f32 * sx);
            let mut sum = [0.0f32; 4];
            let mut total = 0.0;
            let rows = (y0.floor() as usize)..(y1.ceil() as usize).min(height);
            for y in rows {
                let wy = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).max(0.0);
                let columns = (x0.floor() as usize)..(x1.ceil() as usize).min(width);
                for x in columns {
                    let w = wy * (x1.min(x as f32 + 1.0) - x0.max(x as f32)).max(0.0);
                    let p = pixels[y * width + x];
                    for (s, v) in sum.iter_mut().zip(p) {
                        *s += v * w;
                    }
                    total += w;
                }
            }
            let [r, g, b, a] = sum.map(|s| s / total.max(f32::EPSILON));
            let unpremultiply = |c: f32| {
                if a > 0.0 {
                    (c / (a / 255.0)).round().clamp(0.0, 255.0) as u8
                } else {
                    0
                }
            };
            data.extend([unpremultiply(r), unpremultiply(g), unpremultiply(b), a.round() as u8]);
        }
    }
    data
}

/// A rectangle in y-down pixels.
#[derive(Clone, Copy, Debug)]
struct Bounds {
    min: Point,
    max: Point,
}

impl Bounds {
    fn of_points(points: impl IntoIterator<Item = Point>) -> Option<Bounds> {
        let mut bounds: Option<Bounds> = None;
        for p in points {
            bounds = Some(match bounds {
                Some(b) => Bounds {
                    min: Point::new(b.min.x.min(p.x), b.min.y.min(p.y)),
                    max: Point::new(b.max.x.max(p.x), b.max.y.max(p.y)),
                },
                None => Bounds { min: p, max: p },
            });
        }
        bounds
    }
    fn of_box(rect: &BoundingBox<f32>, transform: Affine) -> Bounds {
        let corners = [
            (rect.x_min, rect.y_min),
            (rect.x_max, rect.y_min),
            (rect.x_min, rect.y_max),
            (rect.x_max, rect.y_max),
        ];
        Bounds::of_points(corners.map(|(x, y)| transform.apply(x, y))).expect("four corners")
    }
    fn union(self, other: Bounds) -> Bounds {
        Bounds::of_points([self.min, self.max, other.min, other.max]).expect("four points")
    }
    /// The whole pixels the bounds cover, or `None` if they are empty or unreasonably large for a glyph of `size`
    /// pixels (from a broken font).
    fn to_pixels(self, size: f32) -> Option<PixelRect> {
        let (left, top) = (self.min.x.floor() as i32, self.min.y.floor() as i32);
        let width = (self.max.x.ceil() as i32 - left) as u32;
        let height = (self.max.y.ceil() as i32 - top) as u32;
        let limit = (size * 4.0).max(64.0) as u32;
        (width > 0 && height > 0 && width <= limit && height <= limit).then_some(PixelRect {
            left,
            top,
            width,
            height,
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct PixelRect {
    left: i32,
    top: i32,
    width: u32,
    height: u32,
}

/// The pixel-space transform of a glyph's paint: the base transform (font units to y-down pixels) after the paint's
/// own transforms.
struct TransformStack {
    base: Affine,
    stack: Vec<Affine>,
}

impl TransformStack {
    fn current(&self) -> Affine {
        self.stack.last().copied().unwrap_or(self.base)
    }
    fn push(&mut self, transform: Transform) {
        let current = self.current();
        self.stack.push(current.then(&Affine::from(transform)));
    }
    fn pop(&mut self) {
        self.stack.pop();
    }
}

/// The path of `glyph`'s outline in font units, transformed.
fn glyph_path(font: &FontRef, location: LocationRef, glyph: GlyphId, transform: Affine) -> Vec<Command> {
    let mut pen = ZenoPen::new(transform);
    if let Some(outline) = font.outline_glyphs().get(glyph) {
        let _ = outline.draw(DrawSettings::unhinted(Size::unscaled(), location), &mut pen);
    }
    pen.commands
}

fn box_path(rect: &BoundingBox<f32>, transform: Affine) -> Vec<Command> {
    let t = &transform;
    vec![
        Command::MoveTo(t.apply(rect.x_min, rect.y_min)),
        Command::LineTo(t.apply(rect.x_max, rect.y_min)),
        Command::LineTo(t.apply(rect.x_max, rect.y_max)),
        Command::LineTo(t.apply(rect.x_min, rect.y_max)),
        Command::Close,
    ]
}

fn path_points(commands: &[Command]) -> impl Iterator<Item = Point> + '_ {
    commands.iter().flat_map(|command| match *command {
        Command::MoveTo(p) | Command::LineTo(p) => vec![p],
        Command::QuadTo(c, p) => vec![c, p],
        Command::CurveTo(c0, c1, p) => vec![c0, c1, p],
        Command::Close => vec![],
    })
}

/// Finds the bounds of a color glyph without a clip box (as COLRv0 glyphs have): the union of the glyphs it fills.
struct ColorMeasure<'a> {
    font: &'a FontRef<'a>,
    location: LocationRef<'a>,
    transforms: TransformStack,
    bounds: Option<Bounds>,
}

impl<'a> ColorMeasure<'a> {
    fn new(font: &'a FontRef<'a>, location: LocationRef<'a>, base: Affine) -> Self {
        ColorMeasure {
            font,
            location,
            transforms: TransformStack {
                base,
                stack: Vec::new(),
            },
            bounds: None,
        }
    }
}

impl ColorPainter for ColorMeasure<'_> {
    fn push_transform(&mut self, transform: Transform) {
        self.transforms.push(transform);
    }
    fn pop_transform(&mut self) {
        self.transforms.pop();
    }
    fn push_clip_glyph(&mut self, glyph_id: GlyphId) {
        let path = glyph_path(self.font, self.location, glyph_id, self.transforms.current());
        if let Some(glyph_bounds) = Bounds::of_points(path_points(&path)) {
            self.bounds = Some(self.bounds.map_or(glyph_bounds, |bounds| bounds.union(glyph_bounds)));
        }
    }
    fn push_clip_box(&mut self, _clip_box: BoundingBox<f32>) {}
    fn pop_clip(&mut self) {}
    fn fill(&mut self, _brush: Brush<'_>) {}
    fn push_layer(&mut self, _composite_mode: CompositeMode) {}
}

/// Paints a color glyph into an image. Fills are composited over what is below them (layers' composite modes are
/// treated as source-over), and gradients are filled with the average of their stops' colors, which is enough for
/// emoji at text sizes. The text color (palette index 0xFFFF) is drawn black.
struct ColorCanvas<'a> {
    font: &'a FontRef<'a>,
    location: LocationRef<'a>,
    palette: Vec<[f32; 4]>,
    transforms: TransformStack,
    rect: PixelRect,
    /// Premultiplied RGBA, 0 to 1.
    pixels: Vec<[f32; 4]>,
    /// The coverage of each clip pushed, intersected with the ones below it.
    clips: Vec<Vec<f32>>,
}

impl<'a> ColorCanvas<'a> {
    fn new(font: &'a FontRef<'a>, location: LocationRef<'a>, base: Affine, rect: PixelRect) -> Self {
        let palette = font
            .color_palettes()
            .get(0)
            .map(|palette| {
                palette
                    .colors()
                    .iter()
                    .map(|c| [c.red, c.green, c.blue, c.alpha].map(|v| v as f32 / 255.0))
                    .collect()
            })
            .unwrap_or_default();
        let len = (rect.width * rect.height) as usize;
        ColorCanvas {
            font,
            location,
            palette,
            transforms: TransformStack {
                base,
                stack: Vec::new(),
            },
            rect,
            pixels: vec![[0.0; 4]; len],
            clips: vec![vec![1.0; len]],
        }
    }
    fn push_clip_path(&mut self, path: &[Command]) {
        let (coverage, _) = Mask::new(path)
            .size(self.rect.width, self.rect.height)
            .offset(Point::new(-self.rect.left as f32, -self.rect.top as f32))
            .render();
        let below = self.clips.last().expect("the canvas's own clip");
        let clip = below
            .iter()
            .zip(coverage)
            .map(|(below, coverage)| below * coverage as f32 / 255.0)
            .collect();
        self.clips.push(clip);
    }
    fn color(&self, palette_index: u16, alpha: f32) -> [f32; 4] {
        let [r, g, b, a] = self
            .palette
            .get(palette_index as usize)
            .copied()
            .unwrap_or([0.0, 0.0, 0.0, 1.0]);
        [r, g, b, a * alpha]
    }
    fn into_image(self) -> GlyphImage {
        let data = self
            .pixels
            .iter()
            .flat_map(|&[r, g, b, a]| {
                let unpremultiply = |c: f32| {
                    if a > 0.0 {
                        (c / a * 255.0).round().clamp(0.0, 255.0) as u8
                    } else {
                        0
                    }
                };
                [
                    unpremultiply(r),
                    unpremultiply(g),
                    unpremultiply(b),
                    (a * 255.0).round() as u8,
                ]
            })
            .collect();
        GlyphImage {
            left: self.rect.left,
            top: self.rect.top,
            width: self.rect.width,
            height: self.rect.height,
            color: true,
            data,
        }
    }
}

impl ColorPainter for ColorCanvas<'_> {
    fn push_transform(&mut self, transform: Transform) {
        self.transforms.push(transform);
    }
    fn pop_transform(&mut self) {
        self.transforms.pop();
    }
    fn push_clip_glyph(&mut self, glyph_id: GlyphId) {
        let path = glyph_path(self.font, self.location, glyph_id, self.transforms.current());
        self.push_clip_path(&path);
    }
    fn push_clip_box(&mut self, clip_box: BoundingBox<f32>) {
        let path = box_path(&clip_box, self.transforms.current());
        self.push_clip_path(&path);
    }
    fn pop_clip(&mut self) {
        if self.clips.len() > 1 {
            self.clips.pop();
        }
    }
    fn fill(&mut self, brush: Brush<'_>) {
        let [r, g, b, a] = match brush {
            Brush::Solid { palette_index, alpha } => self.color(palette_index, alpha),
            Brush::LinearGradient { color_stops, .. }
            | Brush::RadialGradient { color_stops, .. }
            | Brush::SweepGradient { color_stops, .. } => {
                if color_stops.is_empty() {
                    return;
                }
                let sum = color_stops.iter().fold([0.0; 4], |mut sum, stop| {
                    let color = self.color(stop.palette_index, stop.alpha);
                    for (s, c) in sum.iter_mut().zip(color) {
                        *s += c;
                    }
                    sum
                });
                sum.map(|s| s / color_stops.len() as f32)
            }
        };
        let clip = self.clips.last().expect("the canvas's own clip");
        for (pixel, coverage) in self.pixels.iter_mut().zip(clip) {
            let alpha = a * coverage;
            if alpha > 0.0 {
                let keep = 1.0 - alpha;
                *pixel = [
                    r * alpha + pixel[0] * keep,
                    g * alpha + pixel[1] * keep,
                    b * alpha + pixel[2] * keep,
                    alpha + pixel[3] * keep,
                ];
            }
        }
    }
    fn push_layer(&mut self, _composite_mode: CompositeMode) {}
}

#[cfg(test)]
mod tests {
    use zeno::PathBuilder;

    use super::*;

    #[test]
    fn a_thickened_shape_is_solid() {
        // A bar whose edges are inside pixels, 3 pixels wide and thickened to 3.6.
        let mut bar: Vec<Command> = Vec::new();
        bar.move_to([2.4, 0.0]);
        bar.line_to([5.4, 0.0]);
        bar.line_to([5.4, 10.0]);
        bar.line_to([2.4, 10.0]);
        bar.close();
        let image = mask_image(&bar, Some(0.3)).unwrap();
        let row = (5 - image.top) as usize * image.width as usize;
        let alpha = |x: i32| image.data[(row + (x - image.left) as usize) * 4 + 3] as f32 / 255.0;
        for (x, expected) in [(2, 0.9), (3, 1.0), (4, 1.0), (5, 0.7)] {
            assert!((alpha(x) - expected).abs() < 0.03, "{x}: {}", alpha(x));
        }
    }
}
