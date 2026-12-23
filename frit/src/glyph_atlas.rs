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
use parley::{Layout, PositionedLayoutItem};

use crate::{
    Physical, Rgba,
    glyph::{GlyphImage, GlyphRequest, Rasterizer, SUBPIXEL_STEPS},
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
}

/// Where a glyph's image is: its rectangle in the atlas, and its offset from the glyph's origin.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AtlasGlyph {
    pub uv: TextureRect,
    pub left: i32,
    pub top: i32,
    pub color: bool,
}

/// A glyph of a text, placed: the region of the atlas to draw, where, and the color to multiply it by.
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
    /// Places the glyphs of a parley layout whose top left corner is at `origin`, rasterizing those that aren't in the
    /// atlas yet, and passes each to `draw`, with the texture it is in. A glyph is placed at the nearest quarter of a
    /// pixel horizontally, and at a whole pixel vertically.
    ///
    /// `color` gives the color of a span's brush. With `visible`, the top and the bottom of what can be seen, lines
    /// outside it are skipped.
    #[allow(clippy::too_many_arguments, reason = "the two callers name each one")]
    pub fn place(
        &mut self,
        gpu: Gpu,
        config: &TextureConfig,
        layout: &Layout<TextBrush>,
        origin: (f32, f32),
        visible: Option<(f32, f32)>,
        color: impl Fn(TextBrush) -> Rgba,
        mut draw: impl FnMut(&Texture, PlacedGlyph),
    ) {
        for line in layout.lines() {
            let metrics = line.metrics();
            if let Some((visible_top, visible_bottom)) = visible {
                // Glyphs can reach outside their line box, by up to a line.
                let top = origin.1 + metrics.block_min_coord - metrics.line_height;
                let bottom = origin.1 + metrics.block_max_coord + metrics.line_height;
                if bottom < visible_top || top > visible_bottom {
                    continue;
                }
            }
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                let color = color(glyph_run.style().brush);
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
    }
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
}
