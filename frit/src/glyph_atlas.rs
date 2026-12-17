//! The glyph atlas: rasterized glyphs, icons and small images packed into one texture, drawn as quads with the rest of
//! the GUI.

use std::collections::HashMap;

use etagere::{AllocId, AtlasAllocator, size2};
use frit_wgpu::{Gpu, Texture, TextureConfig, TextureRect, TextureSize, Uv, UvRect, wgpu};

use crate::glyph::{GlyphImage, Rasterizer};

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
    pub uv: UvRect,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub color: bool,
}

struct Entry {
    /// `None` for a glyph that draws nothing, such as a space.
    slot: Option<(AllocId, AtlasGlyph)>,
    /// The frame the glyph was last drawn in.
    used: u64,
}

/// Rasterized glyphs, packed into a texture that grows as needed. Icons are kept here too: drawn in one color, they are
/// what a glyph is, a white image with its coverage in alpha. So are small pictures, in their colors, as color glyphs
/// (emoji) are.
///
/// Glyphs not drawn in the current frame are evicted when the texture is full. If that doesn't make room, the atlas
/// starts over with a new texture, twice as large up to the device's limit: quads recorded earlier in the frame keep
/// the old texture alive through their bind group.
pub(crate) struct GlyphAtlas {
    rasterizer: Rasterizer,
    texture: Option<Texture>,
    allocator: AtlasAllocator,
    size: u32,
    entries: HashMap<AtlasKey, Entry>,
    frame: u64,
}

impl GlyphAtlas {
    const INITIAL_SIZE: u32 = 512;
    /// Empty texels around each glyph, so that sampling at its edges never reads a neighbor.
    const PADDING: i32 = 1;

    pub fn new() -> Self {
        GlyphAtlas {
            rasterizer: Rasterizer::default(),
            texture: None,
            allocator: AtlasAllocator::new(size2(Self::INITIAL_SIZE as i32, Self::INITIAL_SIZE as i32)),
            size: Self::INITIAL_SIZE,
            entries: HashMap::new(),
            frame: 0,
        }
    }
    /// Starts a frame: glyphs drawn before this can be evicted.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
    }
    /// The texture that the glyphs [`get`](Self::get) returns are in. It changes when the atlas starts over, so take it
    /// after each `get`.
    pub fn texture(&self) -> Option<&Texture> {
        self.texture.as_ref()
    }
    /// The glyph or icon `key`, rasterized by `rasterize` and uploaded if it isn't in the atlas yet. Returns `None` for
    /// one that draws nothing.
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
        let image = rasterize(&mut self.rasterizer);
        let slot = image.and_then(|image| self.insert(gpu, config, &image));
        self.entries.insert(key, Entry { slot, used: frame });
        slot.map(|(_, glyph)| glyph)
    }
    fn insert(&mut self, gpu: Gpu, config: &TextureConfig, image: &GlyphImage) -> Option<(AllocId, AtlasGlyph)> {
        let max_size = gpu.device.limits().max_texture_dimension_2d;
        let padded = size2(
            image.width as i32 + 2 * Self::PADDING,
            image.height as i32 + 2 * Self::PADDING,
        );
        if padded.width > max_size as i32 || padded.height > max_size as i32 {
            log::warn!(
                "a glyph of {}x{} pixels is too large for the glyph atlas",
                image.width,
                image.height
            );
            return None;
        }
        let allocation = match self.allocator.allocate(padded) {
            Some(allocation) => allocation,
            None => {
                self.evict_unused();
                match self.allocator.allocate(padded) {
                    Some(allocation) => allocation,
                    None => {
                        // Start over with a larger texture. Glyphs already drawn this frame keep the old one.
                        let mut size = (self.size * 2).min(max_size);
                        while (size as i32) < padded.width.max(padded.height) && size < max_size {
                            size = (size * 2).min(max_size);
                        }
                        self.size = size;
                        self.reset();
                        self.allocator.allocate(padded)?
                    }
                }
            }
        };
        let texture = self.texture.get_or_insert_with(|| {
            Texture::new(
                gpu,
                config,
                TextureSize::new(self.size, self.size),
                wgpu::TextureFormat::Rgba8UnormSrgb,
            )
        });
        let min = allocation.rectangle.min;
        let rect = TextureRect::new(
            euclid::point2((min.x + Self::PADDING) as u32, (min.y + Self::PADDING) as u32),
            euclid::point2(
                (min.x + Self::PADDING) as u32 + image.width,
                (min.y + Self::PADDING) as u32 + image.height,
            ),
        );
        texture.write_data(gpu, rect, &image.data, 0, image.width * 4);
        let glyph = AtlasGlyph {
            uv: Uv::normalize(rect, texture.size()),
            left: image.left,
            top: image.top,
            width: image.width,
            height: image.height,
            color: image.color,
        };
        Some((allocation.id, glyph))
    }
    /// Frees the glyphs that weren't drawn in the current frame.
    fn evict_unused(&mut self) {
        let frame = self.frame;
        let allocator = &mut self.allocator;
        self.entries.retain(|_, entry| {
            let keep = entry.used == frame;
            if !keep && let Some((id, _)) = entry.slot {
                allocator.deallocate(id);
            }
            keep
        });
    }
    /// Forgets every glyph and drops the texture, so that the next glyph creates a new one of the current size.
    fn reset(&mut self) {
        self.entries.clear();
        self.texture = None;
        self.allocator = AtlasAllocator::new(size2(self.size as i32, self.size as i32));
    }
}
