//! The glyph atlas: rasterized glyphs, icons and small images packed into one texture, drawn as quads with the rest of
//! the GUI.

use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
};

use etagere::{AllocId, AtlasAllocator, size2};
use euclid::{Box2D, point2};
use frit_theme::TextBrush;
use frit_wgpu::{Gpu, Texture, TextureConfig, TextureRect, TextureSize, wgpu};
use parley::{Layout, Line, PositionedLayoutItem};

use crate::{
    ColorRole, Physical, Rgba,
    glyph::{GlyphImage, GlyphRequest, Rasterizer, SUBPIXEL_STEPS},
    text_layout::line_extent,
};

/// What identifies a rasterized glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct GlyphKey {
    /// The id of the font's data, and the index of the font in it.
    pub font: u64,
    pub index: u32,
    pub glyph: u32,
    /// The font size in physical pixels, as bits.
    pub size: u32,
    /// A hash of the position in the font's variation space.
    pub coords: u64,
    pub subpixel: u8,
    pub embolden: bool,
    /// The synthesized slant in degrees, as bits, or 0.
    pub skew: u32,
}

/// What identifies an image in the atlas: a glyph, an image rendered as an icon's mask, or an image rendered in its
/// colors, each at a size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum AtlasKey {
    Glyph(GlyphKey),
    /// An [image's id](frit_asset::Image::id), and the size of its square mask in physical pixels.
    Mask {
        id: u64,
        size: u32,
    },
    /// An image's id, and its size in physical pixels.
    Image {
        id: u64,
        width: u32,
        height: u32,
    },
    /// White texels, for solid rectangles.
    White,
}

/// Where a glyph's image is: its rectangle in the atlas, and its offset from the glyph's origin.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AtlasGlyph {
    pub uv: TextureRect,
    pub left: i32,
    pub top: i32,
    pub color: bool,
}

/// A glyph of a text, or a line or background of it, placed: the region of the atlas to draw, where, and the color to
/// multiply it by.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PlacedGlyph {
    pub rect: Box2D<i32, Physical>,
    pub uv: TextureRect,
    pub color: Rgba,
}

/// What a full atlas does with a glyph it has no room for, when it is as large as the device allows and every glyph in
/// it is drawn in the current frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WhenFull {
    /// Starts over with a new texture. Quads recorded earlier in the frame keep the old one alive through their bind
    /// group.
    StartOver,
    /// Leaves the glyph out, so that a frame's glyphs are all in one texture.
    Skip,
}

/// Where a [`Packer`] put something, to free it again.
#[derive(Clone, Copy, Debug)]
struct Slot {
    region: usize,
    id: AllocId,
}

/// Packs rectangles into a square that can grow without moving them.
struct Packer {
    size: u32,
    /// The square it started as, and the parts added each time it grew, each with the position of its corner.
    regions: Vec<(TextureSize, AtlasAllocator)>,
}

impl Packer {
    fn new(size: u32) -> Self {
        let mut packer = Packer {
            size,
            regions: Vec::new(),
        };
        packer.add_region(0, 0, size, size);
        packer
    }
    fn add_region(&mut self, x: u32, y: u32, width: u32, height: u32) {
        let allocator = AtlasAllocator::new(size2(width as i32, height as i32));
        self.regions.push((TextureSize::new(x, y), allocator));
    }
    /// Adds room at the right and the bottom, up to `size` on each side.
    fn grow(&mut self, size: u32) {
        let (old, added) = (self.size, size - self.size);
        self.add_region(old, 0, added, old);
        self.add_region(0, old, size, added);
        self.size = size;
    }
    fn allocate(&mut self, size: TextureSize) -> Option<(Slot, TextureRect)> {
        self.regions
            .iter_mut()
            .enumerate()
            .find_map(|(region, (corner, allocator))| {
                let allocation = allocator.allocate(size.to_i32().cast_unit())?;
                let min = allocation.rectangle.min.to_u32().cast_unit() + *corner;
                let slot = Slot {
                    region,
                    id: allocation.id,
                };
                Some((slot, TextureRect::from_origin_and_size(min, size)))
            })
    }
    fn free(&mut self, slot: Slot) {
        self.regions[slot.region].1.deallocate(slot.id);
    }
}

struct Entry {
    /// `None` for a glyph that draws nothing, such as a space.
    slot: Option<(Slot, AtlasGlyph)>,
    /// The frame the glyph was last drawn in.
    used: u64,
}

/// Rasterized glyphs, packed into a texture that grows as needed. Icons are kept here too: drawn in one color, they are
/// what a glyph is, a white image with its coverage in alpha. So are small pictures, in their colors, as color glyphs
/// (emoji) are.
///
/// Glyphs not drawn in the current frame are evicted when the texture is full. If that doesn't make room, the texture
/// is copied into one twice as large, where every glyph keeps its place, up to the device's limit.
pub(crate) struct GlyphAtlas {
    rasterizer: Rasterizer,
    texture: Texture,
    packer: Packer,
    entries: HashMap<AtlasKey, Entry>,
    when_full: WhenFull,
    /// Whether a glyph was left out because the atlas was full, which is only logged once.
    warned_full: bool,
    frame: u64,
}

impl GlyphAtlas {
    const INITIAL_SIZE: u32 = 512;
    /// Empty texels around each glyph, so that sampling at its edges never reads a neighbor.
    const PADDING: u32 = 1;

    pub fn new(gpu: Gpu, config: &TextureConfig, when_full: WhenFull) -> Self {
        GlyphAtlas {
            rasterizer: Rasterizer::default(),
            texture: Self::create_texture(gpu, config, Self::INITIAL_SIZE),
            packer: Packer::new(Self::INITIAL_SIZE),
            entries: HashMap::new(),
            when_full,
            warned_full: false,
            frame: 0,
        }
    }
    fn create_texture(gpu: Gpu, config: &TextureConfig, size: u32) -> Texture {
        Texture::new(
            gpu,
            config,
            TextureSize::new(size, size),
            wgpu::TextureFormat::Rgba8UnormSrgb,
        )
    }
    /// Starts a frame: glyphs drawn before this can be evicted.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
    }
    /// The texture that the glyphs [`get`](Self::get) returns are in. It changes when the atlas grows or starts over, so
    /// take it after each `get`. A larger one has every glyph of the one before at the same texels.
    pub fn texture(&self) -> &Texture {
        &self.texture
    }
    /// The glyph or icon `key`, rasterized by `rasterize` and uploaded if it isn't in the atlas yet. Returns `None` for
    /// one that draws nothing, or that there is no room for.
    pub fn get(
        &mut self,
        gpu: Gpu,
        config: &TextureConfig,
        key: AtlasKey,
        rasterize: impl FnOnce(&mut Rasterizer) -> Option<GlyphImage>,
    ) -> Option<AtlasGlyph> {
        let frame = self.frame;
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.used = frame;
            return entry.slot.map(|(_, glyph)| glyph);
        }
        let max_size = gpu.device.limits().max_texture_dimension_2d;
        let image = rasterize(&mut self.rasterizer).filter(|image| {
            let fits = image.width.max(image.height) + 2 * Self::PADDING <= max_size;
            if !fits {
                log::warn!(
                    "a glyph of {}x{} pixels is too large for the glyph atlas",
                    image.width,
                    image.height
                );
            }
            fits
        });
        let slot = match image {
            // A glyph left out isn't remembered, since there may be room for it in a later frame.
            Some(image) => Some(self.insert(gpu, config, &image, max_size)?),
            None => None,
        };
        self.entries.insert(key, Entry { slot, used: frame });
        slot.map(|(_, glyph)| glyph)
    }
    /// Uploads `image`, which fits in a texture of `max_size`. Returns `None` if there is no room for it.
    fn insert(
        &mut self,
        gpu: Gpu,
        config: &TextureConfig,
        image: &GlyphImage,
        max_size: u32,
    ) -> Option<(Slot, AtlasGlyph)> {
        let size = TextureSize::new(image.width, image.height);
        let padded = size + TextureSize::new(2 * Self::PADDING, 2 * Self::PADDING);
        let (slot, padded_rect) = match self.packer.allocate(padded) {
            Some(allocation) => allocation,
            None => {
                self.evict_unused();
                match self.allocate_growing(gpu, config, padded, max_size) {
                    Some(allocation) => allocation,
                    None if self.when_full == WhenFull::StartOver => {
                        self.entries.clear();
                        self.packer = Packer::new(self.packer.size);
                        self.texture = Self::create_texture(gpu, config, self.packer.size);
                        self.packer.allocate(padded)?
                    }
                    None => {
                        if !self.warned_full {
                            log::warn!("the text of a frame doesn't fit in the largest texture, so some isn't drawn");
                            self.warned_full = true;
                        }
                        return None;
                    }
                }
            }
        };
        let uv = padded_rect.inner_box(euclid::SideOffsets2D::new_all_same(Self::PADDING));
        self.texture.write_data(gpu, uv, &image.data, 0, image.width * 4);
        let glyph = AtlasGlyph {
            uv,
            left: image.left,
            top: image.top,
            color: image.color,
        };
        Some((slot, glyph))
    }
    /// Makes room for `size` by growing the texture, unless there already is.
    fn allocate_growing(
        &mut self,
        gpu: Gpu,
        config: &TextureConfig,
        size: TextureSize,
        max_size: u32,
    ) -> Option<(Slot, TextureRect)> {
        let old_size = self.packer.size;
        let allocation = loop {
            let allocation = self.packer.allocate(size);
            if allocation.is_some() || self.packer.size >= max_size {
                break allocation;
            }
            self.packer.grow((self.packer.size * 2).min(max_size));
        };
        if self.packer.size > old_size {
            let texture = Self::create_texture(gpu, config, self.packer.size);
            self.texture.copy_to(gpu, &texture);
            self.texture = texture;
        }
        allocation
    }
    /// Frees the glyphs that weren't drawn in the current frame.
    fn evict_unused(&mut self) {
        let frame = self.frame;
        let packer = &mut self.packer;
        self.entries.retain(|_, entry| {
            let keep = entry.used == frame;
            if !keep && let Some((slot, _)) = entry.slot {
                packer.free(slot);
            }
            keep
        });
    }
    /// The region of a few white texels, to stretch over a rectangle: smaller than what is white, so that sampling at
    /// its edges reads only white. `None` if there is no room for them.
    fn white(&mut self, gpu: Gpu, config: &TextureConfig) -> Option<TextureRect> {
        const SIZE: u32 = 4;
        let glyph = self.get(gpu, config, AtlasKey::White, |_| {
            Some(GlyphImage {
                left: 0,
                top: 0,
                width: SIZE,
                height: SIZE,
                color: false,
                data: vec![255; (SIZE * SIZE * 4) as usize],
            })
        })?;
        Some(glyph.uv.inner_box(euclid::SideOffsets2D::new_all_same(1)))
    }
    /// Passes `rect`, filled with `color`, to `draw`, with the texture it is in, unless nothing of it would be seen.
    fn place_solid(
        &mut self,
        gpu: Gpu,
        config: &TextureConfig,
        rect: Box2D<i32, Physical>,
        color: Rgba,
        draw: &mut impl FnMut(&Texture, PlacedGlyph),
    ) {
        if rect.is_empty() || color.a <= 0.0 {
            return;
        }
        if let Some(uv) = self.white(gpu, config) {
            draw(&self.texture, PlacedGlyph { rect, uv, color });
        }
    }
    /// Places the glyphs of a parley layout whose top left corner is at `origin`, rasterizing those that aren't in the
    /// atlas yet, and passes each to `draw`, with the texture it is in. A glyph is placed at the nearest quarter of a
    /// pixel horizontally, and at a whole pixel vertically. The backgrounds of code and the lines under links come
    /// before the glyphs, and the lines through deleted text after them.
    ///
    /// `text` is what `layout` was made from: fonts have no glyph for its tabs, so nothing is drawn for them.
    /// `color` gives the color of a role, or of the text (`None`). With `visible`, the top and the bottom of what can
    /// be seen, lines outside it are skipped.
    #[allow(clippy::too_many_arguments, reason = "the two callers name each one")]
    pub fn place(
        &mut self,
        gpu: Gpu,
        config: &TextureConfig,
        layout: &Layout<TextBrush>,
        text: &str,
        origin: (f32, f32),
        visible: Option<(f32, f32)>,
        color: impl Fn(Option<ColorRole>) -> Rgba,
        mut draw: impl FnMut(&Texture, PlacedGlyph),
    ) {
        let is_visible = |line: &Line<TextBrush>| {
            let metrics = line.metrics();
            visible.is_none_or(|(visible_top, visible_bottom)| {
                // Glyphs can reach outside their line box, by up to a line.
                let top = origin.1 + metrics.block_min_coord - metrics.line_height;
                let bottom = origin.1 + metrics.block_max_coord + metrics.line_height;
                bottom >= visible_top && top <= visible_bottom
            })
        };
        let mut over = Vec::new();
        // First, what is under the glyphs of every line, since a line's glyphs can reach into the next.
        for line in layout.lines().filter(&is_visible) {
            let decorations = Decorations::of(&line, layout.is_rtl());
            for (rect, role) in decorations.under {
                self.place_solid(gpu, config, snap(rect, origin), color(role), &mut draw);
            }
            over.extend(decorations.over);
        }
        let has_tabs = text.contains('\t');
        for line in layout.lines().filter(&is_visible) {
            let mut tabs = has_tabs.then(|| tab_glyphs(&line, text));
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                let color = color(glyph_run.style().brush.color);
                let run = glyph_run.run();
                let font = run.font();
                let synthesis = run.synthesis();
                let coords = run.normalized_coords();
                let mut hasher = std::hash::DefaultHasher::new();
                for coord in coords {
                    coord.to_bits().hash(&mut hasher);
                }
                let key = GlyphKey {
                    font: font.data.id(),
                    index: font.index,
                    glyph: 0,
                    size: run.font_size().to_bits(),
                    coords: hasher.finish(),
                    subpixel: 0,
                    embolden: synthesis.embolden(),
                    skew: synthesis.skew().unwrap_or(0.0).to_bits(),
                };
                for glyph in glyph_run.positioned_glyphs() {
                    if tabs.as_mut().and_then(Iterator::next) == Some(true) {
                        continue;
                    }
                    let (left, subpixel) = subpixel_position(origin.0 + glyph.x);
                    let y = (origin.1 + glyph.y).round() as i32;
                    let key = GlyphKey {
                        glyph: glyph.id,
                        subpixel,
                        ..key
                    };
                    let atlas_glyph = self.get(gpu, config, AtlasKey::Glyph(key), |rasterizer| {
                        let coords: Vec<_> = coords
                            .iter()
                            .map(|coord| skrifa::instance::NormalizedCoord::from_bits(coord.to_bits()))
                            .collect();
                        rasterizer.rasterize(
                            key.font,
                            &GlyphRequest {
                                data: font.data.data(),
                                index: font.index,
                                glyph: glyph.id,
                                size: run.font_size(),
                                coords: &coords,
                                subpixel: key.subpixel,
                                embolden: key.embolden,
                                skew: synthesis.skew(),
                            },
                        )
                    });
                    let Some(atlas_glyph) = atlas_glyph else {
                        continue;
                    };
                    let min = point2(left + atlas_glyph.left, y + atlas_glyph.top);
                    let placed = PlacedGlyph {
                        rect: Box2D::from_origin_and_size(min, atlas_glyph.uv.size().to_i32().cast_unit()),
                        uv: atlas_glyph.uv,
                        // A color glyph keeps its colors, and is only faded with the text.
                        color: if atlas_glyph.color {
                            Rgba::new(1.0, 1.0, 1.0, color.a)
                        } else {
                            color
                        },
                    };
                    draw(&self.texture, placed);
                }
            }
        }
        for (rect, role) in over {
            self.place_solid(gpu, config, snap(rect, origin), color(role), &mut draw);
        }
    }
}

/// Whether each glyph of `line` is a tab's, in the order of its glyph runs.
fn tab_glyphs(line: &Line<TextBrush>, text: &str) -> impl Iterator<Item = bool> {
    line.runs().flat_map(|run| run.visual_clusters()).flat_map(|cluster| {
        // Text shortened with an ellipsis is as `text` up to that.
        let is_tab = text.get(cluster.text_range()) == Some("\t");
        cluster.glyphs().map(move |_| is_tab)
    })
}

/// A solid rectangle of a line of text, relative to the corner of its layout, and the role it is colored in, or `None`
/// for the color of the text.
type Solid = (Box2D<f32, Physical>, Option<ColorRole>);

/// The solid rectangles of a line of text.
#[derive(Debug, Default, PartialEq)]
struct Decorations {
    /// The backgrounds of code, then the lines under links.
    under: Vec<Solid>,
    /// The lines through deleted text.
    over: Vec<Solid>,
}

impl Decorations {
    /// How far the background of code reaches past it on each side, for each pixel of the font's size: about two pixels
    /// in body text, half the space between two words.
    const CODE_MARGIN: f32 = 0.14;

    fn of(line: &Line<TextBrush>, is_rtl: bool) -> Self {
        let metrics = line.metrics();
        let (line_left, line_right) = line_extent(metrics, is_rtl);
        let mut font_size: f32 = 0.0;
        let (mut backgrounds, mut underlines, mut over) = (Vec::new(), Vec::new(), Vec::new());
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                continue;
            };
            let brush = run.style().brush;
            let font = run.run().font_metrics();
            let baseline = run.baseline();
            // The spaces a line ends in aren't part of what is seen.
            let left = run.offset().max(line_left);
            let right = (run.offset() + run.advance()).min(line_right);
            if left >= right {
                continue;
            }
            let add = |solids: &mut Vec<Solid>, top: f32, bottom: f32, role| {
                // What one span is made of, such as a link with code in it, gets one line, at one height.
                if let Some((last, last_role)) = solids.last_mut()
                    && *last_role == role
                    && (last.max.x - left).abs() < 0.01
                {
                    last.max.x = right;
                } else {
                    solids.push((Box2D::new(point2(left, top), point2(right, bottom)), role));
                }
            };
            if brush.code {
                font_size = font_size.max(run.run().font_size());
                let top = (baseline - font.ascent).max(metrics.block_min_coord);
                let bottom = (baseline + font.descent).min(metrics.block_max_coord);
                add(&mut backgrounds, top, bottom, Some(ColorRole::CODE_BACKGROUND));
            }
            if run.style().underline.is_some() {
                let top = baseline - font.underline_offset;
                add(&mut underlines, top, top + font.underline_size, brush.color);
            }
            if run.style().strikethrough.is_some() {
                let top = baseline - font.strikethrough_offset;
                add(&mut over, top, top + font.strikethrough_size, brush.color);
            }
        }
        for (rect, _) in &mut backgrounds {
            let margin = Self::CODE_MARGIN * font_size;
            *rect = rect.inflate(margin, 0.0);
        }
        let mut under = backgrounds;
        under.append(&mut underlines);
        Decorations { under, over }
    }
}

/// `rect`, in a layout at `origin`, as whole pixels: at least one, so that a thin line shows.
fn snap(rect: Box2D<f32, Physical>, origin: (f32, f32)) -> Box2D<i32, Physical> {
    let (left, right) = ((origin.0 + rect.min.x).round(), (origin.0 + rect.max.x).round());
    let top = (origin.1 + rect.min.y).round();
    let height = rect.height().round().max(1.0);
    Box2D::new(
        point2(left as i32, top as i32),
        point2(right as i32, (top + height) as i32),
    )
}

/// The pixel that a glyph at `x` starts in, and which of the [`SUBPIXEL_STEPS`] in it is the nearest.
fn subpixel_position(x: f32) -> (i32, u8) {
    let steps = SUBPIXEL_STEPS as f32;
    let left = x.floor();
    let subpixel = ((x - left) * steps).round();
    if subpixel >= steps {
        (left as i32 + 1, 0)
    } else {
        (left as i32, subpixel as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Font, ScaleFactor, SpanStyle, TextLayout, Theme};

    #[test]
    fn packer_grows_without_overlaps() {
        let mut packer = Packer::new(64);
        let size = TextureSize::new(13, 17);
        let mut placed: Vec<TextureRect> = Vec::new();
        while placed.len() < 200 {
            match packer.allocate(size) {
                Some((_, rect)) => {
                    assert_eq!(rect.size(), size);
                    assert!(rect.max.x <= packer.size && rect.max.y <= packer.size);
                    assert!(placed.iter().all(|other| !other.intersects(&rect)));
                    placed.push(rect);
                }
                // Not a power of two the last time, as a device's limit may not be.
                None => packer.grow((packer.size * 2).min(300)),
            }
        }
        assert!(packer.size > 64);
    }

    #[test]
    fn packer_reuses_freed_room_in_every_region() {
        let mut packer = Packer::new(32);
        packer.grow(64);
        let size = TextureSize::new(32, 32);
        let slots: Vec<_> = std::iter::from_fn(|| packer.allocate(size)).collect();
        assert_eq!(slots.len(), 4);
        for (slot, _) in slots {
            packer.free(slot);
        }
        assert_eq!(std::iter::from_fn(|| packer.allocate(size)).count(), 4);
    }

    #[test]
    fn glyphs_snap_to_quarter_pixels() {
        assert_eq!(subpixel_position(3.0), (3, 0));
        assert_eq!(subpixel_position(3.3), (3, 1));
        assert_eq!(subpixel_position(3.9), (4, 0));
        assert_eq!(subpixel_position(-0.5), (-1, 2));
    }

    /// The solid rectangles of a text's lines, in a 16-pixel font with lines 20 pixels high.
    fn decorations(spans: &[(&str, SpanStyle)], width: Option<i32>) -> Vec<Decorations> {
        let font = Font {
            size: 16.0,
            line_height: 20.0,
            weight: 400,
            code: false,
        };
        let mut layout = TextLayout::new("");
        layout.set_rich_text(spans.iter().copied());
        layout.layout(Theme::light().font_system(), font, ScaleFactor::new(1.0), width);
        let layout = layout.parley();
        layout.lines().map(|line| Decorations::of(&line, false)).collect()
    }

    #[test]
    fn plain_text_has_no_solid_rectangles() {
        let text = [("plain ", SpanStyle::default()), ("bold", SpanStyle::weight(600))];
        assert_eq!(decorations(&text, None), [Decorations::default()]);
    }

    #[test]
    fn only_the_glyphs_of_tabs_are_left_out() {
        let plain = SpanStyle::default();
        let bold = SpanStyle::weight(600);
        let font = Font {
            size: 16.0,
            line_height: 20.0,
            weight: 400,
            code: false,
        };
        // Inter has no Hebrew, so those are missing glyphs too.
        for (spans, tabs) in [
            (
                vec![("\ta fi\t", plain), ("\tb\n\t", bold), ("c\td", SpanStyle::code())],
                5,
            ),
            (vec![("\u{5d0}\t\u{5d1} a\t", plain), ("b\u{5d2}\t\u{5d3}", bold)], 3),
        ] {
            let mut layout = TextLayout::new("");
            layout.set_rich_text(spans);
            layout.layout(Theme::light().font_system(), font, ScaleFactor::new(1.0), None);
            let (mut left_out, mut missing) = (0, 0);
            for line in layout.parley().lines() {
                let glyphs = line.items().flat_map(|item| match item {
                    PositionedLayoutItem::GlyphRun(run) => run.positioned_glyphs().map(|glyph| glyph.id).collect(),
                    PositionedLayoutItem::InlineBox(_) => Vec::new(),
                });
                let glyphs: Vec<_> = glyphs.collect();
                let is_tab: Vec<_> = tab_glyphs(&line, layout.text()).collect();
                assert_eq!(glyphs.len(), is_tab.len());
                assert!(glyphs.iter().zip(&is_tab).all(|(glyph, is_tab)| !is_tab || *glyph == 0));
                left_out += is_tab.iter().filter(|is_tab| **is_tab).count();
                missing += glyphs.iter().filter(|glyph| **glyph == 0).count();
            }
            assert_eq!(left_out, tabs);
            let hebrew = layout.text().chars().filter(|c| *c > '\u{500}').count();
            assert_eq!(missing, tabs + hebrew);
        }
    }

    #[test]
    fn code_has_a_background() {
        let lines = decorations(&[("run ", SpanStyle::default()), ("cargo", SpanStyle::code())], None);
        let [(rect, role)] = lines[0].under[..] else {
            panic!("{lines:?}")
        };
        assert_eq!(role, Some(ColorRole::CODE_BACKGROUND));
        assert!(rect.min.y >= 0.0 && rect.max.y <= 20.0, "{rect:?}");
        // Five characters of 0.6 em, and the margins.
        assert!((rect.width() - (5.0 * 9.6 + 2.0 * 2.24)).abs() < 0.1, "{rect:?}");
    }

    #[test]
    fn a_link_has_one_line_under_it() {
        let link = SpanStyle::color(ColorRole::LINK);
        let code = SpanStyle { code: true, ..link };
        let lines = decorations(&[("the ", link), ("frit", code), (" guide", link)], None);
        let under: Vec<_> = lines[0].under.iter().map(|(_, role)| role.unwrap()).collect();
        assert_eq!(under, [ColorRole::CODE_BACKGROUND, ColorRole::LINK]);
        let (rect, _) = lines[0].under[1];
        assert_eq!(rect.min.x, 0.0);
        assert!(rect.min.y > 14.0 && rect.max.y <= 20.0, "{rect:?}");
    }

    #[test]
    fn lines_under_wrapped_text_leave_out_the_space_at_the_end() {
        let link = SpanStyle::color(ColorRole::LINK);
        let lines = decorations(&[("wide wide", link)], Some(50));
        assert_eq!(lines.len(), 2);
        let width = |line: &Decorations| line.under[0].0.width();
        assert_eq!(width(&lines[0]), width(&lines[1]));
    }

    #[test]
    fn deleted_text_has_a_line_through_it() {
        let lines = decorations(&[("gone", SpanStyle::strikethrough())], None);
        assert!(lines[0].under.is_empty());
        let (rect, role) = lines[0].over[0];
        assert_eq!(role, None);
        assert!(rect.min.y > 5.0 && rect.max.y < 14.0, "{rect:?}");
    }

    #[test]
    fn thin_lines_are_a_pixel() {
        let rect = Box2D::new(point2(0.4, 3.4), point2(9.6, 3.7));
        assert_eq!(snap(rect, (1.0, 2.0)), Box2D::new(point2(1, 5), point2(11, 6)));
    }
}
