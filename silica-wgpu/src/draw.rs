//! Turning rectangles into textured quads: borders and nine-slices.
//!
//! Everything here draws through the [`DrawQuad`] trait, so it works with any renderer (and in tests).

use euclid::{Box2D, SideOffsets2D, point2, vec2};
use silica_color::Rgba;

use crate::{Texture, TextureRect, TextureSize, Uv, UvRect};

/// Corner accessors for [`euclid::Box2D`].
pub trait RectExt<T, U> {
    /// The corner with the smallest x and y.
    fn top_left(&self) -> euclid::Point2D<T, U>;
    /// The corner with the largest x and smallest y.
    fn top_right(&self) -> euclid::Point2D<T, U>;
    /// The corner with the smallest x and largest y.
    fn bottom_left(&self) -> euclid::Point2D<T, U>;
    /// The corner with the largest x and y.
    fn bottom_right(&self) -> euclid::Point2D<T, U>;
}

impl<T, U> RectExt<T, U> for euclid::Box2D<T, U>
where
    T: Copy,
{
    fn top_left(&self) -> euclid::Point2D<T, U> {
        self.min
    }
    fn top_right(&self) -> euclid::Point2D<T, U> {
        point2(self.max.x, self.min.y)
    }
    fn bottom_left(&self) -> euclid::Point2D<T, U> {
        point2(self.min.x, self.max.y)
    }
    fn bottom_right(&self) -> euclid::Point2D<T, U> {
        self.max
    }
}

/// Something that can draw a textured rectangle.
///
/// `P` is what the texture is painted with: by default a color that the texture is multiplied by, but a renderer can
/// accept other paints, such as a color for each channel of a template image.
pub trait DrawQuad<T, U, P = Rgba> {
    /// Draws `rect`, sampling the texture at `uv` and painting it with `paint`.
    fn draw_quad(&mut self, rect: Box2D<T, U>, uv: UvRect, paint: P);
}

/// Draws a border of the given widths just **outside** `rect`, as up to four quads.
///
/// Sides with a width of zero are skipped, and nothing is drawn if `rect` is empty. The corners are covered by the top
/// and bottom quads.
pub fn draw_border<U>(
    drawer: &mut impl DrawQuad<i32, U>,
    mut rect: Box2D<i32, U>,
    border: SideOffsets2D<i32, U>,
    uv: UvRect,
    color: Rgba,
) {
    if rect.is_empty() {
        return;
    }
    rect = rect.outer_box(border);
    let tl = rect.top_left();
    let tr = rect.top_right();
    let bl = rect.bottom_left();
    let br = rect.bottom_right();
    if border.top > 0 {
        drawer.draw_quad(Box2D::new(tl, tr + vec2(0, border.top)), uv, color);
    }
    if border.bottom > 0 {
        drawer.draw_quad(Box2D::new(bl - vec2(0, border.bottom), br), uv, color);
    }
    if border.left > 0 {
        drawer.draw_quad(Box2D::new(tl, bl + vec2(border.left, 0)), uv, color);
    }
    if border.right > 0 {
        drawer.draw_quad(Box2D::new(tr - vec2(border.right, 0), br), uv, color);
    }
}

/// `uv` moved half a texel inwards on each side, so that linear filtering of a magnified image doesn't sample the
/// texels around it.
pub fn half_texel_inside(uv: UvRect, texture_size: TextureSize) -> UvRect {
    let half = vec2(0.5 / texture_size.width as f32, 0.5 / texture_size.height as f32);
    UvRect::new(uv.min + half, uv.max - half)
}

/// Which sides of a rectangle something applies to, such as the sides where a nine-slice is joined to its neighbors
/// (see [`NineSlice::draw_joined`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sides {
    /// The top side.
    pub top: bool,
    /// The right side.
    pub right: bool,
    /// The bottom side.
    pub bottom: bool,
    /// The left side.
    pub left: bool,
}

impl Sides {
    /// No side.
    pub const NONE: Sides = Sides {
        top: false,
        right: false,
        bottom: false,
        left: false,
    };
    /// Every side.
    pub const ALL: Sides = Sides {
        top: true,
        right: true,
        bottom: true,
        left: true,
    };
}

/// An image that stretches to any size without distorting its corners.
///
/// The image is split by its insets into a 3x3 grid. When it is drawn, the corners keep their size, the edges stretch
/// along one axis, and the center stretches along both. The target rectangle should be at least as large as the
/// insets.
///
/// The stretched parts sample half a texel inside the middle of the image, so that filtering never blends the corners'
/// edges into them, however far they stretch.
#[derive(Clone, Copy)]
pub struct NineSlice<U> {
    uv_outer: UvRect,
    uv_inner: UvRect,
    /// `uv_inner` shrunk by half a texel on each side (or to its center, if it is a texel or less), for the parts that
    /// stretch.
    uv_middle: UvRect,
    insets: SideOffsets2D<i32, U>,
    texture_size: TextureSize,
}

impl<U> NineSlice<U> {
    /// Creates a nine-slice from the texel rectangle `rect` in a texture of `texture_size`, with `insets` (in texels)
    /// marking the size of the corners.
    pub fn new(texture_size: TextureSize, rect: TextureRect, insets: SideOffsets2D<u32, Texture>) -> Self {
        let uv_outer = Uv::normalize(rect, texture_size);
        let uv_inner = Uv::normalize(rect.inner_box(insets), texture_size);
        let (half_x, half_y) = (0.5 / texture_size.width as f32, 0.5 / texture_size.height as f32);
        let shrink = |min: f32, max: f32, half: f32| {
            if max - min > 2.0 * half {
                (min + half, max - half)
            } else {
                let center = (min + max) / 2.0;
                (center, center)
            }
        };
        let (min_x, max_x) = shrink(uv_inner.min.x, uv_inner.max.x, half_x);
        let (min_y, max_y) = shrink(uv_inner.min.y, uv_inner.max.y, half_y);
        NineSlice {
            uv_outer,
            uv_inner,
            uv_middle: UvRect::new(point2(min_x, min_y), point2(max_x, max_y)),
            insets: SideOffsets2D::new(
                insets.top as i32,
                insets.right as i32,
                insets.bottom as i32,
                insets.left as i32,
            ),
            texture_size,
        }
    }
    /// The nine-slice drawn `scale` times larger (or smaller, below 1): its corners are `round(inset × scale)` pixels
    /// (at least 1 for a non-zero inset), and the texture is magnified or reduced to fit.
    ///
    /// Above 1, the outer edge samples half a texel inside the image, so that filtering doesn't blend in the texels
    /// next to it in the texture. Below 1, filtering never reaches past the edge.
    pub fn scaled(mut self, scale: f32) -> Self {
        if scale == 1.0 {
            return self;
        }
        let side = |inset: i32| {
            let scaled = (inset as f32 * scale).round() as i32;
            if inset > 0 { scaled.max(1) } else { scaled }
        };
        self.insets = SideOffsets2D::new(
            side(self.insets.top),
            side(self.insets.right),
            side(self.insets.bottom),
            side(self.insets.left),
        );
        if scale > 1.0 {
            self.uv_outer = half_texel_inside(self.uv_outer, self.texture_size);
        }
        self
    }
    /// The texture coordinates of column (or row) `index` of the grid along one axis: the corners exactly, and the
    /// stretched middle half a texel inside.
    fn uv_span(outer: (f32, f32), inner: (f32, f32), middle: (f32, f32), index: usize) -> (f32, f32) {
        match index {
            0 => (outer.0, inner.0),
            1 => middle,
            _ => (inner.1, outer.1),
        }
    }
    /// Draws the cells of the grid in the first `rows` rows (0 for the top, 1 for the middle, 2 for the bottom) over
    /// `rect`, each from the nine-slice `source` returns for its row and column, which must have the same insets as
    /// this one. With `open_bottom`, the middle row stretches to the bottom of `rect`.
    fn draw_cells<'a, P: Copy>(
        &'a self,
        drawer: &mut impl DrawQuad<i32, U, P>,
        rect: Box2D<i32, U>,
        color: P,
        rows: usize,
        open_bottom: bool,
        source: impl Fn(usize, usize) -> &'a NineSlice<U>,
    ) {
        let center = rect.inner_box(self.insets);
        let xs = [rect.min.x, center.min.x, center.max.x, rect.max.x];
        let mut ys = [rect.min.y, center.min.y, center.max.y, rect.max.y];
        if open_bottom {
            ys[2] = rect.max.y;
        }
        for row in 0..rows {
            for column in 0..3 {
                let slice = source(row, column);
                let (outer, inner, middle) = (slice.uv_outer, slice.uv_inner, slice.uv_middle);
                let v = Self::uv_span(
                    (outer.min.y, outer.max.y),
                    (inner.min.y, inner.max.y),
                    (middle.min.y, middle.max.y),
                    row,
                );
                let u = Self::uv_span(
                    (outer.min.x, outer.max.x),
                    (inner.min.x, inner.max.x),
                    (middle.min.x, middle.max.x),
                    column,
                );
                let cell = Box2D::new(point2(xs[column], ys[row]), point2(xs[column + 1], ys[row + 1]));
                if cell.is_empty() {
                    continue;
                }
                drawer.draw_quad(cell, UvRect::new(point2(u.0, v.0), point2(u.1, v.1)), color);
            }
        }
    }
    /// Draws the nine-slice stretched over `rect`, painted with `color` (see [`DrawQuad`]).
    pub fn draw<P: Copy>(&self, drawer: &mut impl DrawQuad<i32, U, P>, rect: Box2D<i32, U>, color: P) {
        self.draw_cells(drawer, rect, color, 3, false, |_, _| self);
    }
    /// Draws the nine-slice stretched over `rect` without the cells along the `open` sides: there, the middle and the
    /// edges beside them reach `rect`'s edge, as if the shape went on past it. This is for a frame that merges with a
    /// border it lies against, which is drawn once, by the border.
    pub fn draw_open<P: Copy>(
        &self,
        open: Sides,
        drawer: &mut impl DrawQuad<i32, U, P>,
        rect: Box2D<i32, U>,
        color: P,
    ) {
        let mut slice = NineSlice {
            uv_outer: self.uv_outer,
            uv_inner: self.uv_inner,
            uv_middle: self.uv_middle,
            insets: self.insets,
            texture_size: self.texture_size,
        };
        let insets = &mut slice.insets;
        for (side, inset) in [
            (open.top, &mut insets.top),
            (open.right, &mut insets.right),
            (open.bottom, &mut insets.bottom),
            (open.left, &mut insets.left),
        ] {
            if side {
                *inset = 0;
            }
        }
        slice.draw(drawer, rect, color);
    }
    /// Draws the nine-slice stretched over `rect`, with the cells along the `joined` sides taken from `inner` instead:
    /// a shape joined to its neighbors on those sides, such as the square edge between two segments of a segmented
    /// control. A corner cell comes from `inner` if either of its sides is joined.
    ///
    /// `inner` must have the same insets as this nine-slice, scaled the same way.
    pub fn draw_joined<P: Copy>(
        &self,
        inner: &NineSlice<U>,
        joined: Sides,
        drawer: &mut impl DrawQuad<i32, U, P>,
        rect: Box2D<i32, U>,
        color: P,
    ) {
        debug_assert!(
            self.insets == inner.insets,
            "a joined nine-slice's inner image has other insets"
        );
        self.draw_cells(drawer, rect, color, 3, false, |row, column| {
            let on_joined_side = (row == 0 && joined.top)
                || (row == 2 && joined.bottom)
                || (column == 0 && joined.left)
                || (column == 2 && joined.right);
            if on_joined_side { inner } else { self }
        });
    }
    /// Draws only the top and middle rows of the nine-slice, with the middle row stretched to the bottom of `rect`.
    ///
    /// This is for shapes that are open at the bottom, such as an active tab joining the panel below it.
    pub fn draw_top<P: Copy>(&self, drawer: &mut impl DrawQuad<i32, U, P>, rect: Box2D<i32, U>, color: P) {
        self.draw_cells(drawer, rect, color, 2, true, |_, _| self);
    }
}

#[cfg(test)]
mod tests {
    use euclid::UnknownUnit;

    use super::*;

    #[derive(Default)]
    struct Record(Vec<(Box2D<i32, UnknownUnit>, UvRect)>);
    impl DrawQuad<i32, UnknownUnit> for Record {
        fn draw_quad(&mut self, rect: Box2D<i32, UnknownUnit>, uv: UvRect, _color: Rgba) {
            self.0.push((rect, uv));
        }
    }

    #[test]
    fn stretched_parts_sample_inside_the_middle() {
        // An 8×8 image with 2-texel corners, in an 8×8 texture: the middle is texels 2 to 6.
        let nine_slice = NineSlice::<UnknownUnit>::new(
            TextureSize::new(8, 8),
            TextureRect::new(point2(0, 0), point2(8, 8)),
            SideOffsets2D::new_all_same(2),
        );
        let mut record = Record::default();
        nine_slice.draw(&mut record, Box2D::new(point2(0, 0), point2(100, 50)), Rgba::WHITE);
        assert_eq!(record.0.len(), 9);
        // The top-left corner samples its texels exactly.
        assert_eq!(
            record.0[0],
            (
                Box2D::new(point2(0, 0), point2(2, 2)),
                UvRect::new(point2(0.0, 0.0), point2(0.25, 0.25))
            )
        );
        // The center samples half a texel inside the middle, so the corners' edges never blend into it.
        let (rect, uv) = record.0[4];
        assert_eq!(rect, Box2D::new(point2(2, 2), point2(98, 48)));
        assert_eq!(
            uv,
            UvRect::new(point2(2.5 / 8.0, 2.5 / 8.0), point2(5.5 / 8.0, 5.5 / 8.0))
        );
    }

    #[test]
    fn open_sides_have_no_cells() {
        let nine_slice = NineSlice::<UnknownUnit>::new(
            TextureSize::new(8, 8),
            TextureRect::new(point2(0, 0), point2(8, 8)),
            SideOffsets2D::new_all_same(2),
        );
        let mut record = Record::default();
        let open = Sides {
            top: true,
            left: true,
            ..Sides::NONE
        };
        nine_slice.draw_open(
            open,
            &mut record,
            Box2D::new(point2(0, 0), point2(100, 50)),
            Rgba::WHITE,
        );
        // The middle, the right edge and the bottom edge and their corner: the edges run to the open sides.
        let rects: Vec<_> = record.0.iter().map(|(rect, _)| *rect).collect();
        assert_eq!(
            rects,
            [
                Box2D::new(point2(0, 0), point2(98, 48)),
                Box2D::new(point2(98, 0), point2(100, 48)),
                Box2D::new(point2(0, 48), point2(98, 50)),
                Box2D::new(point2(98, 48), point2(100, 50)),
            ]
        );
        // The middle is still sampled from the middle of the image.
        assert_eq!(
            record.0[0].1,
            UvRect::new(point2(2.5 / 8.0, 2.5 / 8.0), point2(5.5 / 8.0, 5.5 / 8.0))
        );
    }

    #[test]
    fn joined_sides_come_from_the_inner_image() {
        // Two 8×8 images side by side in a 16×8 texture: the outer one on the left, the inner one on the right.
        let texture = TextureSize::new(16, 8);
        let insets = SideOffsets2D::new_all_same(2);
        let outer = NineSlice::<UnknownUnit>::new(texture, TextureRect::new(point2(0, 0), point2(8, 8)), insets);
        let inner = NineSlice::<UnknownUnit>::new(texture, TextureRect::new(point2(8, 0), point2(16, 8)), insets);
        let joined = Sides {
            right: true,
            ..Sides::NONE
        };
        let mut record = Record::default();
        outer.draw_joined(
            &inner,
            joined,
            &mut record,
            Box2D::new(point2(0, 0), point2(100, 50)),
            Rgba::WHITE,
        );
        assert_eq!(record.0.len(), 9);
        // Cells are drawn row by row: the right column (2, 5, 8) samples the inner image, the rest the outer one.
        for (index, (_, uv)) in record.0.iter().enumerate() {
            let from_inner = uv.min.x >= 0.5;
            assert_eq!(from_inner, index % 3 == 2, "cell {index}");
        }
        // The grid is the same as without joining.
        let mut plain = Record::default();
        outer.draw(&mut plain, Box2D::new(point2(0, 0), point2(100, 50)), Rgba::WHITE);
        let rects = |record: &Record| record.0.iter().map(|(rect, _)| *rect).collect::<Vec<_>>();
        assert_eq!(rects(&record), rects(&plain));
    }
}
