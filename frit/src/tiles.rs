//! Splitting a bitmap larger than a texture can be into tiles, along one axis at a time.

use std::ops::Range;

/// One tile of an axis of an image.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tile {
    /// The pixels of the image the tile's texture holds: those it shows, and a margin of its neighbors' (see
    /// [`Tile::MARGIN`]).
    pub stored: Range<u32>,
    /// The pixels of the image the tile shows. Those of all tiles make up the image.
    shown: Range<u32>,
}

impl Tile {
    /// How many pixels of its neighbors a tile holds on each side, so that it is filtered and scaled down near its
    /// edges as if the image were whole. The smaller copies a texture is drawn from when it is scaled down mix pixels
    /// further apart, up to this many at 1/256 of the size. A power of two, and tiles start at multiples of it, so that
    /// these copies average the same pixels in each tile.
    const MARGIN: u32 = 256;

    /// The tiles of an axis `length` pixels long, of which a texture holds at most `max`: a single one if it fits.
    pub fn split(length: u32, max: u32) -> Vec<Tile> {
        if length <= max {
            return vec![Tile {
                stored: 0..length,
                shown: 0..length,
            }];
        }
        let margin = Self::MARGIN.min(max / 8);
        // At least 1 for any `max`, and a multiple of the margin.
        let step = max.checked_div(margin).map_or(1, |margins| (margins - 2) * margin);
        (0..length)
            .step_by(step as usize)
            .map(|start| {
                let end = start.saturating_add(step).min(length);
                Tile {
                    stored: start.saturating_sub(margin)..end.saturating_add(margin).min(length),
                    shown: start..end,
                }
            })
            .collect()
    }
    /// Where the tile is drawn when the axis, `length` pixels long, is drawn over `size` physical pixels: the physical
    /// pixels, from the start of the image, and the texture coordinates at their ends. Tiles meet at whole physical
    /// pixels. `None` if the tile is too small to be drawn.
    pub fn place(&self, length: u32, size: i32) -> Option<(Range<i32>, Range<f32>)> {
        let scale = size as f64 / length as f64;
        let edge = |pixel: u32| (pixel as f64 * scale).round() as i32;
        let uv = |edge: i32| {
            ((edge as f64 / scale - self.stored.start as f64) / (self.stored.end - self.stored.start) as f64) as f32
        };
        let edges = edge(self.shown.start)..edge(self.shown.end);
        (!edges.is_empty()).then(|| (edges.clone(), uv(edges.start)..uv(edges.end)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_that_fits_is_one_tile() {
        let tiles = Tile::split(4096, 4096);
        assert_eq!(tiles.len(), 1);
        assert_eq!(tiles[0].stored, 0..4096);
        assert_eq!(tiles[0].place(4096, 1000), Some((0..1000, 0.0..1.0)));
    }

    #[test]
    fn tiles_make_up_the_image_and_fit_in_textures() {
        for (length, max) in [(40000, 8192), (8193, 8192), (5000, 2048), (100, 9), (20, 4)] {
            let tiles = Tile::split(length, max);
            assert!(tiles.len() > 1);
            let mut end = 0;
            for tile in &tiles {
                assert_eq!(tile.shown.start, end);
                end = tile.shown.end;
                assert!(tile.stored.end - tile.stored.start <= max);
                assert!(tile.stored.start <= tile.shown.start && tile.stored.end >= tile.shown.end);
                if max >= 2048 {
                    assert_eq!(tile.stored.start % Tile::MARGIN, 0);
                }
            }
            assert_eq!(end, length);
        }
    }

    #[test]
    fn tiles_meet_and_show_the_same_pixels_there() {
        let length = 40000;
        for size in [300, 999, 40000, 100_001] {
            let mut end = 0;
            let mut shown_to = 0.0;
            for tile in Tile::split(length, 8192) {
                let (edges, uv) = tile.place(length, size).unwrap();
                let pixel =
                    |uv: f32| tile.stored.start as f64 + uv as f64 * (tile.stored.end - tile.stored.start) as f64;
                assert_eq!(edges.start, end);
                assert!((pixel(uv.start) - shown_to).abs() < 0.01);
                assert!(uv.start >= 0.0 && uv.end <= 1.0);
                end = edges.end;
                shown_to = pixel(uv.end);
            }
            assert_eq!(end, size);
        }
    }

    #[test]
    fn a_tile_too_small_to_see_is_left_out() {
        let placed: Vec<_> = Tile::split(1000, 16)
            .iter()
            .filter_map(|tile| tile.place(1000, 3))
            .collect();
        assert_eq!(placed.len(), 3);
        assert_eq!(placed.last().unwrap().0, 2..3);
    }
}
