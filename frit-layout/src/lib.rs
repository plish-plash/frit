//! The layout engine behind frit: constraint-based box, stack and grid layouts over a tree of nodes.
//!
//! This crate knows nothing about widgets, drawing or input. It lays out a tree of [`Node`]s stored in a
//! [`SlotMap`], whose child lists live in a separate [`SecondaryMap`]. Each node has a [`Style`] (the inputs) and an
//! [`Area`] (the outputs), and may hold a widget that implements [`LayoutWidget`] to report its own size.
//! `frit` uses it with `Box<dyn Widget>` as the widget type and re-exports everything here.
//!
//! **This crate is part of frit's implementation.** Depend on `frit`, which re-exports what apps and hosts need
//! from it, rather than on this crate: its API changes with frit's, without a stability promise of its own.
//!
//! # How layout works
//!
//! Layout runs in two passes over integer physical pixels:
//!
//! 1. [`measure`] runs bottom-up. It first converts the node's [`Style`], whose sizes are in grid units, and its own
//!    lengths, in logical pixels, to physical pixels (see [`Units`]). Each node is offered some space as
//!    [`PhysicalSizeLimit`], in which an axis may be unbounded. Its size is the larger of its children's combined size
//!    and its widget's intrinsic size, clamped to [`Style::min_size`] and [`Style::max_size`], plus its margin, border
//!    and padding. Measuring answers a question and changes nothing in the tree: each node keeps what it measured in
//!    each space it was offered in the pass, and is measured once per space.
//! 2. [`layout`] runs top-down. Each container gives its children rectangles according to its [`Layout`], placing them
//!    by the measurement for the space it was measured in, and each node stores its measured size and final rectangles
//!    in its [`Area`]. Each node is laid out once.
//!
//! Both passes follow the same rules:
//!
//! - Only the children that take part in layout count: a [collapsed](Visibility::Collapsed) child takes no space and no
//!   gaps. [`Node::gap`] goes between each pair of adjacent children that do take part, whatever their size.
//! - In a [`Layout::Box`] or [`Layout::Grid`], the children that don't [grow](Style::grow) are measured first, each in
//!   the whole space less the gaps. The children that grow then share what is left equally. So the order of the
//!   children decides only where they are placed.
//! - In a [`Layout::Box`] whose children don't fit along its main axis, the children that may [shrink](Style::shrink)
//!   make room before the ones that grow are measured: first children are [dropped](Shrink::Drop), then children that
//!   may be [squeezed or dropped](Shrink::SqueezeOrDrop) are dropped until the rest fit squeezed, then children are
//!   [squeezed](Shrink::Squeeze) and measured again in less space. These are the only nodes measured in more than one
//!   space in a pass.
//! - A child is never given less than its measured size, and never more than its [`Style::max_size`]. A child that is
//!   held back by its maximum size is placed in the space it was given by its parent's alignment.
//! - Content that doesn't fit overflows its parent's content box. The parent's [`Area::overflowed`] is set, so the
//!   renderer can clip the children to the padding box, and debug builds log a warning naming the parent. Axes with
//!   [`Style::overflow`] (scroll areas) are exempt.
//!
//! There is no absolute positioning: a node's position always comes from its parent's layout.
//!
//! # Box model
//!
//! From the outside in: [`Node::margin`], then the border ([`Node::border`]), then [`Node::padding`], then the
//! content. [`Area::background_rect`] is the padding box (inside the border), and [`Area::content_rect`] is the content
//! box. This crate draws nothing: the host decides what the border and background look like (`frit` draws the
//! node's surface over the border and padding boxes).
//!
//! # Example
//!
//! ```
//! use frit_layout::*;
//! use slotmap::{DefaultKey, SecondaryMap, SlotMap};
//!
//! struct Fixed(PhysicalSize);
//! impl LayoutWidget for Fixed {
//!     type Context = ();
//!     fn measure(&mut self, _available_space: PhysicalSizeLimit, _context: &mut ()) -> PhysicalSize {
//!         self.0
//!     }
//!     fn layout(&mut self, _area: &Area, _context: &mut ()) {}
//! }
//!
//! let mut nodes: SlotMap<DefaultKey, Node<DefaultKey, Fixed>> = SlotMap::new();
//! let mut children = SecondaryMap::new();
//! let mut column = Node::new(
//!     Style {
//!         direction: Direction::Column,
//!         ..Default::default()
//!     },
//!     None,
//! );
//! column.gap = 4;
//! column.padding = LogicalSideOffsets::new_all_same(8);
//! let root = nodes.insert(column);
//! let a = nodes.insert(Node::new(Style::default(), Some(Fixed(PhysicalSize::new(100, 20)))));
//! let b = nodes.insert(Node::new(Style::default(), Some(Fixed(PhysicalSize::new(60, 20)))));
//! children.insert(root, vec![a, b]);
//!
//! let area = PhysicalRect::new(PhysicalPoint::zero(), PhysicalSize::new(400, 300));
//! measure_and_layout(&mut nodes, &children, root, area, false, Units::identity(), &mut ());
//!
//! // With a grid unit of one logical pixel at 100% scale, grid units, logical and physical pixels are the same. The
//! // children are stacked vertically inside the padding, 4 pixels apart. The default cross alignment is
//! // `Stretch`, so both are as wide as the content box.
//! assert_eq!(nodes[a].area.content_rect, PhysicalRect::new(PhysicalPoint::new(8, 8), PhysicalSize::new(384, 20)));
//! assert_eq!(nodes[b].area.content_rect, PhysicalRect::new(PhysicalPoint::new(8, 32), PhysicalSize::new(384, 20)));
//! assert_eq!(nodes[root].area.measured_size, PhysicalSize::new(116, 60));
//! ```

#![warn(missing_docs)]

mod layout;
#[cfg(test)]
mod tests;

use std::marker::PhantomData;

use euclid::{BoolVector2D, point2, size2};
use slotmap::{Key, SecondaryMap, SlotMap};

use crate::layout::*;

/// The unit of [`Style`] lengths: the theme's grid unit, which is [`GridScale`] logical pixels (4 in the built-in
/// themes). Layouts written in it keep to the theme's grid, so their spacing stays consistent. The types without a
/// prefix ([`Size`], [`SizeLimit`]) use it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grid;

/// The unit of theme metrics and of the lengths a [`Node`] gets from outside its style: logical pixels, which are
/// [`ScaleFactor`] physical pixels each. At 100% scale, a logical pixel is a physical one. The `Logical` types
/// ([`LogicalSize`], [`LogicalSideOffsets`], ...) use it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Logical;

/// The unit of layout coordinates: whole physical pixels of the screen, with the origin at the top left and y pointing
/// down. [`Area`]s, pointer positions, hit-testing and drawing use it, through the `Physical` types
/// ([`PhysicalSize`], [`PhysicalRect`], ...).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Physical;

/// A size in grid units, used for [`Style::min_size`].
pub type Size = euclid::Size2D<i32, Grid>;

/// A position in logical pixels.
pub type LogicalPoint = euclid::Point2D<i32, Logical>;
/// An offset in logical pixels.
pub type LogicalVector = euclid::Vector2D<i32, Logical>;
/// A size in logical pixels.
pub type LogicalSize = euclid::Size2D<i32, Logical>;
/// A rectangle in logical pixels.
pub type LogicalRect = euclid::Rect<i32, Logical>;
/// Per-side widths (top, right, bottom, left) in logical pixels, such as a node's [border](Node::border).
pub type LogicalSideOffsets = euclid::SideOffsets2D<i32, Logical>;
/// A width and a height in logical pixels, each of which may be missing: [`Node::fixed_size`], for one.
pub type FixedSize = euclid::Size2D<Option<i32>, Logical>;

/// A position in layout coordinates, in physical pixels.
pub type PhysicalPoint = euclid::Point2D<i32, Physical>;
/// An offset in physical pixels.
pub type PhysicalVector = euclid::Vector2D<i32, Physical>;
/// A size in physical pixels.
pub type PhysicalSize = euclid::Size2D<i32, Physical>;
/// A rectangle in layout coordinates, in physical pixels.
pub type PhysicalRect = euclid::Rect<i32, Physical>;
/// Per-side widths (top, right, bottom, left) in physical pixels.
pub type PhysicalSideOffsets = euclid::SideOffsets2D<i32, Physical>;

/// How many physical pixels a logical pixel is: 1.5 at 150% scale.
pub type ScaleFactor = euclid::Scale<f32, Logical, Physical>;
/// How many logical pixels a grid unit is: the theme's grid metric, 4 in the built-in themes.
pub type GridScale = euclid::Scale<i32, Grid, Logical>;

/// What a layout pass converts lengths with: [`Style`] lengths from grid units to logical pixels, then every logical
/// length to physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Units {
    /// How many physical pixels a logical pixel is.
    pub scale: ScaleFactor,
    /// How many logical pixels a grid unit is.
    pub grid: GridScale,
}

impl Units {
    /// Units with the given scale factor and grid unit.
    pub fn new(scale: ScaleFactor, grid: GridScale) -> Self {
        Units { scale, grid }
    }
    /// A grid unit of one logical pixel at 100% scale, so that grid units, logical and physical pixels are the same.
    pub fn identity() -> Self {
        Units::new(ScaleFactor::identity(), GridScale::identity())
    }
}

/// Conversion from logical to physical pixels.
///
/// Each whole-pixel value is converted on its own to `round(value × scale)`, and a non-zero value is at least 1 pixel
/// (or -1 for a negative one), so a 1-pixel border never disappears. Sizes don't scale exactly proportionally: at
/// 150%, a 1-pixel gap becomes 2 pixels. Font sizes are `f32`, and are scaled without rounding. See ARCHITECTURE.md,
/// Units and scaling.
pub trait ToPhysical {
    /// The value in physical pixels.
    type Physical;
    /// Converts `self` to physical pixels at `scale`.
    fn to_physical(self, scale: ScaleFactor) -> Self::Physical;
}

impl ToPhysical for i32 {
    type Physical = i32;
    fn to_physical(self, scale: ScaleFactor) -> i32 {
        let scaled = (self as f32 * scale.get()).round() as i32;
        if scaled == 0 { self.signum() } else { scaled }
    }
}
impl ToPhysical for f32 {
    type Physical = f32;
    fn to_physical(self, scale: ScaleFactor) -> f32 {
        self * scale.get()
    }
}
impl ToPhysical for LogicalSize {
    type Physical = PhysicalSize;
    fn to_physical(self, scale: ScaleFactor) -> PhysicalSize {
        PhysicalSize::new(self.width.to_physical(scale), self.height.to_physical(scale))
    }
}
impl ToPhysical for LogicalVector {
    type Physical = PhysicalVector;
    fn to_physical(self, scale: ScaleFactor) -> PhysicalVector {
        PhysicalVector::new(self.x.to_physical(scale), self.y.to_physical(scale))
    }
}
impl ToPhysical for LogicalSideOffsets {
    type Physical = PhysicalSideOffsets;
    fn to_physical(self, scale: ScaleFactor) -> PhysicalSideOffsets {
        PhysicalSideOffsets::new(
            self.top.to_physical(scale),
            self.right.to_physical(scale),
            self.bottom.to_physical(scale),
            self.left.to_physical(scale),
        )
    }
}
impl ToPhysical for Limit {
    type Physical = Limit;
    fn to_physical(self, scale: ScaleFactor) -> Limit {
        match self {
            Limit::Max(max) => Limit::Max(max.to_physical(scale)),
            Limit::Unbounded => Limit::Unbounded,
        }
    }
}
impl ToPhysical for LogicalSizeLimit {
    type Physical = PhysicalSizeLimit;
    fn to_physical(self, scale: ScaleFactor) -> PhysicalSizeLimit {
        PhysicalSizeLimit::new(self.width.to_physical(scale), self.height.to_physical(scale))
    }
}

/// A limit on the size along one axis: at most a number of pixels, or unbounded.
///
/// Arithmetic on a limit keeps [`Unbounded`](Self::Unbounded) unbounded, so taking margins or gaps away from
/// unbounded space can't turn it into a very large number that is then treated as a real limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// At most this many pixels. Layout never makes this negative.
    Max(i32),
    /// No limit.
    Unbounded,
}

impl Limit {
    /// The maximum number of pixels, or `None` if unbounded.
    pub fn bound(self) -> Option<i32> {
        match self {
            Limit::Max(max) => Some(max),
            Limit::Unbounded => None,
        }
    }
    /// The limit after `pixels` are taken away, stopping at zero. Unbounded stays unbounded.
    pub fn shrink(self, pixels: i32) -> Self {
        match self {
            Limit::Max(max) => Limit::Max((max - pixels).max(0)),
            Limit::Unbounded => Limit::Unbounded,
        }
    }
    /// The tighter of the two limits.
    pub fn min(self, other: Self) -> Self {
        match (self, other) {
            (Limit::Max(a), Limit::Max(b)) => Limit::Max(a.min(b)),
            (Limit::Max(max), Limit::Unbounded) | (Limit::Unbounded, Limit::Max(max)) => Limit::Max(max),
            (Limit::Unbounded, Limit::Unbounded) => Limit::Unbounded,
        }
    }
    /// The limit raised to at least `pixels`. Unbounded stays unbounded.
    pub fn at_least(self, pixels: i32) -> Self {
        match self {
            Limit::Max(max) => Limit::Max(max.max(pixels)),
            Limit::Unbounded => Limit::Unbounded,
        }
    }
    /// `pixels`, reduced to the limit if it is larger.
    pub fn clamp(self, pixels: i32) -> i32 {
        match self {
            Limit::Max(max) => pixels.min(max),
            Limit::Unbounded => pixels,
        }
    }
}

/// A [`Limit`] on each axis: a maximum size, or the space offered to a node while measuring.
///
/// `U` is the unit: [`Grid`] (the default) for [`Style::max_size`], [`Physical`] for the space offered while
/// measuring, which is [`PhysicalSizeLimit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeLimit<U = Grid> {
    /// The limit on the width.
    pub width: Limit,
    /// The limit on the height.
    pub height: Limit,
    unit: PhantomData<U>,
}

/// A [`SizeLimit`] in physical pixels: the space offered to a node or widget while measuring.
pub type PhysicalSizeLimit = SizeLimit<Physical>;
/// A [`SizeLimit`] in logical pixels.
pub type LogicalSizeLimit = SizeLimit<Logical>;

impl SizeLimit<Grid> {
    /// The limits in logical pixels, `grid` logical pixels to a grid unit.
    pub fn to_logical(self, grid: GridScale) -> LogicalSizeLimit {
        let convert = |limit: Limit| match limit {
            Limit::Max(max) => Limit::Max(max * grid.get()),
            Limit::Unbounded => Limit::Unbounded,
        };
        SizeLimit::new(convert(self.width), convert(self.height))
    }
}

impl<U> SizeLimit<U> {
    /// No limit on either axis.
    pub const UNBOUNDED: SizeLimit<U> = SizeLimit::new(Limit::Unbounded, Limit::Unbounded);

    /// A size limit with the given width and height limits.
    pub const fn new(width: Limit, height: Limit) -> Self {
        SizeLimit {
            width,
            height,
            unit: PhantomData,
        }
    }
    /// The limits after `size` is taken away from each axis, stopping at zero.
    pub fn shrink(self, size: euclid::Size2D<i32, U>) -> Self {
        SizeLimit::new(self.width.shrink(size.width), self.height.shrink(size.height))
    }
    /// The tighter limit on each axis.
    pub fn min(self, other: Self) -> Self {
        SizeLimit::new(self.width.min(other.width), self.height.min(other.height))
    }
    /// The limits raised to at least `size` on each axis.
    pub fn at_least(self, size: euclid::Size2D<i32, U>) -> Self {
        SizeLimit::new(self.width.at_least(size.width), self.height.at_least(size.height))
    }
    /// `size`, reduced to the limits on each axis.
    pub fn clamp(self, size: euclid::Size2D<i32, U>) -> euclid::Size2D<i32, U> {
        euclid::Size2D::new(self.width.clamp(size.width), self.height.clamp(size.height))
    }
    /// Whether either axis is limited to zero pixels or fewer, so nothing fits.
    pub fn is_empty(self) -> bool {
        self.width.bound().is_some_and(|max| max <= 0) || self.height.bound().is_some_and(|max| max <= 0)
    }
    /// The limit on the horizontal axis if `horizontal` is true, otherwise on the vertical one.
    fn axis(self, horizontal: bool) -> Limit {
        if horizontal { self.width } else { self.height }
    }
    /// These limits with the limit on one axis replaced.
    fn with_axis(mut self, horizontal: bool, limit: Limit) -> Self {
        if horizontal {
            self.width = limit;
        } else {
            self.height = limit;
        }
        self
    }
}

impl<U> Default for SizeLimit<U> {
    /// No limit on either axis.
    fn default() -> Self {
        Self::UNBOUNDED
    }
}
impl<U> From<euclid::Size2D<i32, U>> for SizeLimit<U> {
    /// A limit of exactly `size` on each axis.
    fn from(size: euclid::Size2D<i32, U>) -> Self {
        SizeLimit::new(Limit::Max(size.width), Limit::Max(size.height))
    }
}

/// Whether a node is shown, and whether it takes up space.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    /// The node is shown.
    #[default]
    Visible,
    /// The node and its children are not shown, but take up the same space as if they were.
    Hidden,
    /// The node and its children are not shown, and take no space and no gaps, as if they weren't in the tree.
    Collapsed,
}

/// How a node makes room in a [`Layout::Box`] whose children don't fit along its main axis, as [`Style::shrink`].
///
/// When the children that don't [grow](Style::grow) are wider (or taller) together than the box's content box, less the
/// minimum sizes of those that do, the box first drops children marked [`Drop`](Self::Drop), lowest priority first, until the rest fit. If they still
/// don't fit, it drops children marked [`SqueezeOrDrop`](Self::SqueezeOrDrop) until the rest would fit squeezed as far
/// as they go. Then it squeezes the children marked [`Squeeze`](Self::Squeeze) or `SqueezeOrDrop`: the longest are
/// measured again in less space, so that they end up about as long as each other, while shorter ones keep their size.
/// Whatever still doesn't fit overflows, as without shrinking. Space that is unbounded along the main axis makes
/// nothing shrink, so a window sized to its content gets every child at its natural size.
///
/// Shrinking only happens in a box's main axis, and only the box's own children shrink: a nested row shrinks its
/// children only if the space it is offered is too small, which happens if the row is itself a shrinking child.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Shrink {
    /// The node keeps its measured size, and overflows the box if it doesn't fit.
    #[default]
    No,
    /// The node may be measured again in less space along the main axis, which it should fit into if it can, by
    /// ellipsizing its text, for example. The longest of these are squeezed first. It is never squeezed below what its
    /// measure returns.
    Squeeze,
    /// The node is shown whole or not at all: it is dropped if the box doesn't fit, as if it were
    /// [collapsed](Visibility::Collapsed), and its [`Area::dropped`] and [`Area::hidden`] are set. Children are dropped
    /// in order of priority, the lowest first, and the last first among equal priorities.
    Drop(u8),
    /// The node is [squeezed](Self::Squeeze), but no further than its floor (what its measure returns in no space,
    /// which its minimum size can raise), and [dropped](Self::Drop) if the box doesn't fit even when it and the other
    /// squeezable children are at their floors: a desktop panel's window buttons, which shorten their titles before
    /// any goes into a menu. These children are dropped after every `Drop` child, in order of priority as those are.
    ///
    /// Their floors are measured only when the box doesn't fit, so each is then measured a third time.
    SqueezeOrDrop(u8),
    /// The node is shown only while the box drops some of its other children, and dropped otherwise: a button that
    /// shows the dropped children in a menu, for example. When the box has to drop children, it makes room for this
    /// node first, so the children dropped are those that don't fit beside it.
    DropIndicator,
}

/// How a node arranges its children.
///
/// In every layout, [`Style::cross_align`] places each child on the cross axis, unless the child overrides it with
/// [`Style::align_self`].
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// Children are placed one after another along [`Style::direction`], separated by [`Node::gap`].
    ///
    /// - On the main axis, children with [`Style::grow`] share the free space equally, and children that don't fit make
    ///   room if they [shrink](Style::shrink). If no child grows, [`Style::main_align`] positions the whole row (`End`
    ///   or `Center`; `Start` and `Stretch` both pack the children at the start).
    /// - On the cross axis, each child is placed in the whole cross size of the content box.
    #[default]
    Box,
    /// Children overlap, each placed in the whole content box.
    ///
    /// - On the axis of [`Style::direction`], each child is placed by the parent's [`Style::main_align`], or stretched
    ///   if the child has [`Style::grow`] set.
    /// - On the other axis, each child is placed by the cross alignment, as in every layout.
    Stack,
    /// Children fill a grid in order, row by row, with the [`Columns`] given (or column by column, if
    /// [`Style::direction`] is a column direction, in which case the "columns" run down the page).
    ///
    /// Each row is as tall as its tallest child, as in a table or a form, but with [`Columns::Fill`], every row is as
    /// tall as the tallest child, as every column is as wide as the widest. Columns are placed like the children of a
    /// [`Layout::Box`]: with [`Columns::Fixed`] or [`Columns::Fitted`], a column grows if its first child has
    /// [`Style::grow`] set, and [`Style::main_align`] positions the columns if none grows.
    /// Rows are packed at the start, and each child is placed within its row by the cross alignment. To position the
    /// whole grid, align the grid node in its parent.
    Grid(Columns),
    /// Content that scrolls, with its scrollbars: the first child with [`Style::overflow`] is the content, which
    /// scrolls along those axes, and the others are its scrollbars, the vertical one (if it scrolls vertically) and
    /// then the horizontal one (if it scrolls horizontally).
    ///
    /// A child before the content is its header, which doesn't scroll: it is above the content and as wide, beside a
    /// vertical scrollbar, which is as tall as both.
    ///
    /// A scrollbar is shown only while the content doesn't fit along its axis. The scrollbars shown in the last layout
    /// are kept while that is consistent: the content's children overflow beside each shown scrollbar, and fit along
    /// the axis of each hidden one, in the content box less the shown ones. Otherwise the content is measured with no
    /// scrollbars, a scrollbar is added for each axis its children overflow, and so on, at most twice. The content
    /// fills what the shown scrollbars leave; a vertical scrollbar is as wide as it measures, along the end of the
    /// content box, and a horizontal one as tall, along its bottom, each stopping short of the other. A hidden scrollbar is [dropped](Area::dropped). The decision is made again in [`layout`], from the size
    /// the node is given, so it is settled in one pass.
    ///
    /// Further children are dropped.
    Scroll,
}

/// How many columns a [`Layout::Grid`] has, and how wide they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Columns {
    /// This many columns, each as wide as its widest child. The number must not be zero.
    Fixed(usize),
    /// This many columns, each as wide as its widest child, as with [`Fixed`](Self::Fixed), if they all fit. Otherwise
    /// the widest are made narrower until they do, all to the same width, and their children are measured again in it.
    /// So in a table of text, a column of numbers or names stays whole, and those of sentences share the rest and wrap.
    /// The grid then fills its space: a column made narrower is as wide as its share, also if its wrapped text is not.
    ///
    /// Columns are made no narrower than `min_width`, so that words aren't broken into pieces: where even that is too
    /// wide, the grid is wider than its space, for a scroll area that [offers it its width](Style::overflow_fits) to
    /// scroll. Children that need more than their column's width overflow the grid.
    Fitted {
        /// How many columns. The number must not be zero.
        columns: usize,
        /// The least width, in grid units, that a wider column is made narrower to. Columns whose children are all
        /// narrower stay as wide as those.
        min_width: i32,
    },
    /// This many columns that share the grid's width equally, whatever is in them, even if there are fewer children.
    /// Each child is measured in its column's width. The grid asks for no width itself, so what it is in gives it one,
    /// by stretching it, for example: the number of columns can then be chosen by that width, without the number
    /// changing it in turn. The number must not be zero.
    Equal(usize),
    /// As many columns as fit, all as wide as the widest child, as in a file manager's icon view: the count is
    /// worked out from the space the grid is given, so it changes when the grid is resized. Always at least one
    /// column; when the space is unbounded, every child is in one row. Columns don't grow; [`Style::main_align`]
    /// places them in the space left.
    Fill,
    /// As many columns, and as wide, as the node's widget says ([`LayoutWidget::column_widths`]), as in the rows of a
    /// table, which are nodes of their own whose columns line up. Each child is measured in its column's width, and
    /// gets that width even if it measures more. The grid measures as wide as the widget's columns are in unbounded
    /// space, or the space it has if that is less. The children in a column with no width are
    /// [dropped](Area::dropped). One column, if the node has no widget.
    Custom,
}

impl Layout {
    fn measure<Id: Key, Widget: LayoutWidget>(
        self,
        nodes: &mut SlotMap<Id, Node<Id, Widget>>,
        children: &SecondaryMap<Id, Vec<Id>>,
        id: Id,
        available_space: PhysicalSizeLimit,
        units: Units,
        context: &mut Widget::Context,
    ) -> (PhysicalSize, Vec<ChildMeasurement<Id>>) {
        match self {
            Layout::Box => BoxLayout::measure(nodes, children, id, available_space, units, context),
            Layout::Stack => StackLayout::measure(nodes, children, id, available_space, units, context),
            Layout::Grid(columns) => GridLayout::measure(nodes, children, id, available_space, columns, units, context),
            Layout::Scroll => ScrollLayout::measure(nodes, children, id, available_space, units, context),
        }
    }
    /// Lays out the children of `id` in its content box `rect`, as `measured` (the children's part of the node's
    /// measurement), and returns on which axes they don't fit in it.
    #[allow(clippy::too_many_arguments)]
    fn layout<Id: Key, Widget: LayoutWidget>(
        self,
        nodes: &mut SlotMap<Id, Node<Id, Widget>>,
        children: &SecondaryMap<Id, Vec<Id>>,
        id: Id,
        rect: PhysicalRect,
        measured: &[ChildMeasurement<Id>],
        units: Units,
        context: &mut Widget::Context,
    ) -> BoolVector2D {
        match self {
            Layout::Box => BoxLayout::layout(nodes, children, id, rect, measured, units, context),
            Layout::Stack => StackLayout::layout(nodes, children, id, rect, measured, units, context),
            Layout::Grid(columns) => GridLayout::layout(nodes, children, id, rect, columns, measured, units, context),
            Layout::Scroll => ScrollLayout::layout(nodes, children, id, rect, measured, units, context),
        }
    }
}

/// A horizontal or vertical axis, such as the one a scroll area scrolls along.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Axis {
    /// Left and right.
    Horizontal,
    /// Up and down.
    Vertical,
}

/// The main axis of a [`Layout::Box`] or [`Layout::Grid`], and the order of children along it.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Left to right.
    #[default]
    Row,
    /// Top to bottom.
    Column,
    /// Right to left: the first child is at the right edge.
    RowReverse,
    /// Bottom to top: the first child is at the bottom edge.
    ColumnReverse,
}

impl Direction {
    /// Whether the main axis is horizontal: a row.
    pub fn horizontal(&self) -> bool {
        *self == Direction::Row || *self == Direction::RowReverse
    }
    /// Whether the children are placed from the end: the first child is at the right or at the bottom.
    pub fn reversed(&self) -> bool {
        *self == Direction::RowReverse || *self == Direction::ColumnReverse
    }
    /// Takes `length` pixels and a gap from the start of `rect` along the main axis, and returns the rectangle of
    /// those pixels, which has the whole cross size of `rect`.
    fn layout_area(&self, rect: &mut PhysicalRect, length: i32, gap: i32) -> PhysicalRect {
        match self {
            Direction::Row => {
                let area = PhysicalRect::new(rect.origin, size2(length, rect.height()));
                rect.origin.x += length + gap;
                rect.size.width -= length + gap;
                area
            }
            Direction::Column => {
                let area = PhysicalRect::new(rect.origin, size2(rect.width(), length));
                rect.origin.y += length + gap;
                rect.size.height -= length + gap;
                area
            }
            Direction::RowReverse => {
                rect.size.width -= length + gap;
                PhysicalRect::new(point2(rect.max_x() + gap, rect.min_y()), size2(length, rect.height()))
            }
            Direction::ColumnReverse => {
                rect.size.height -= length + gap;
                PhysicalRect::new(point2(rect.min_x(), rect.max_y() + gap), size2(rect.width(), length))
            }
        }
    }
}

/// How children are positioned on an axis when they are smaller than the space they were given.
///
/// See [`Layout`] for which axis each of [`Style::main_align`] and [`Style::cross_align`] controls. Where the start
/// and end are depends on the axis:
///
/// - On the main axis of a [`Layout::Box`] or [`Layout::Grid`], they follow [`Style::direction`], like the order of the
///   children. In [`Direction::RowReverse`] the start is the right edge, and in [`Direction::ColumnReverse`] it is the
///   bottom edge.
/// - On the cross axis, and on both axes of a [`Layout::Stack`], the start is always the left or top edge.
///
/// A child is never made smaller than its measured size or larger than its [`Style::max_size`]. When the space is
/// larger than the maximum, the child is placed in it as if it weren't stretched (`Stretch` places it like `Start`).
/// When the space is smaller than the child, the child overflows it on the side the alignment points away from: past
/// the end for `Start`, past both sides for `Center`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// Fill the available space. On the main axis of a box or grid, children keep their measured size unless they
    /// [grow](Style::grow), so this packs them at the start, like `Start`.
    #[default]
    Stretch,
    /// Keep the measured size, at the start.
    Start,
    /// Keep the measured size, at the end.
    End,
    /// Keep the measured size, centered. An odd leftover pixel goes after the children, towards the end.
    Center,
}

/// The layout inputs of a node: its size constraints, its box model and how it arranges its children.
///
/// Fields that describe the node itself ([`visibility`](Self::visibility), [`min_size`](Self::min_size),
/// [`grow`](Self::grow), [`align_self`](Self::align_self), and so on) are read by the parent's layout. Fields that
/// describe the children ([`layout`](Self::layout), [`direction`](Self::direction), the alignments) are read by the
/// node's own layout.
///
/// Sizes are in grid units ([`Grid`]), so layouts keep to the theme's grid, and are converted to physical pixels when
/// the node is measured (see [`Units`]). Spacing (the gap between children, the margin and the padding) isn't part of
/// the style: it is the [`Node`]'s own lengths, which come from the theme (in `frit`, from metric roles).
///
/// Build one with struct update syntax: `Style { grow: true, ..Default::default() }`.
#[derive(Clone)]
pub struct Style {
    /// Whether the node is shown, and whether it takes up space.
    pub visibility: Visibility,

    /// The minimum size of the content box (excluding padding, border and margin).
    pub min_size: Size,
    /// The maximum size of the content box (excluding padding, border and margin). It limits both the space the node
    /// is offered while measuring and the space it is given by its parent's layout.
    pub max_size: SizeLimit,
    /// Whether the node takes a share of its parent's free space along the parent's main axis (see [`Layout`]).
    pub grow: bool,
    /// Whether the node makes room when it and its siblings don't fit along its parent's main axis, if the parent is a
    /// [`Layout::Box`] (see [`Shrink`]). It applies only to nodes that don't [grow](Self::grow).
    pub shrink: Shrink,
    /// How the node is placed on its parent's cross axis, instead of the parent's [`cross_align`](Self::cross_align).
    /// `None` uses the parent's.
    pub align_self: Option<Align>,
    /// For each axis, whether the children may be larger than the node. On an axis with overflow, children are
    /// measured with unbounded space, and their size doesn't count towards the node's measured size. Scroll areas
    /// use this. The children's full size is in [`Area::children_size`].
    pub overflow: BoolVector2D,
    /// For each axis with [`overflow`](Self::overflow), whether the children are offered the node's own space first,
    /// instead of unbounded space, so that text wraps in it and only what still doesn't fit overflows. The node is
    /// then as long as its children are in unbounded space, if that fits, and otherwise as long as its space.
    pub overflow_fits: BoolVector2D,

    /// How the node arranges its children.
    pub layout: Layout,
    /// The main axis for [`Layout::Box`] and [`Layout::Grid`], and the alignment axis for [`Layout::Stack`].
    pub direction: Direction,
    /// Alignment of the children along the main axis. See [`Layout`].
    pub main_align: Align,
    /// Alignment of the children across the main axis. A child can override it with
    /// [`align_self`](Self::align_self). See [`Layout`].
    pub cross_align: Align,
}

impl Style {
    /// Same as [`Style::default`].
    pub fn new() -> Self {
        Self::default()
    }
}

/// The lengths of a [`Style`] converted to physical pixels, when its node is measured.
#[derive(Debug, Default, Clone)]
struct Metrics {
    min_size: PhysicalSize,
    max_size: PhysicalSizeLimit,
    gap: i32,
    margin: PhysicalSideOffsets,
    border: PhysicalSideOffsets,
    padding: PhysicalSideOffsets,
    /// Whether the node has a fixed width but is narrower where there is less space ([`Shrink::Squeeze`]). That width
    /// is its maximum, and it has no minimum.
    yields_width: bool,
    /// The same for its height.
    yields_height: bool,
}

impl Metrics {
    /// Converts `node`'s style, and the node's own lengths, to physical pixels.
    fn new<Id, W>(node: &Node<Id, W>, units: Units) -> Self {
        let Units { scale, grid } = units;
        let style = &node.style;
        let mut metrics = Metrics {
            min_size: (style.min_size * grid).max(node.min_size).to_physical(scale),
            max_size: style.max_size.to_logical(grid).to_physical(scale),
            gap: (node.gap as i32).to_physical(scale),
            margin: node.margin.to_physical(scale),
            border: node.border.to_physical(scale),
            padding: node.padding.to_physical(scale),
            yields_width: false,
            yields_height: false,
        };
        let squeezes = style.shrink == Shrink::Squeeze;
        // A fixed size is the whole node's, so the content box is what its margin, border and padding leave.
        let box_size = metrics.box_size();
        if let Some(width) = node.fixed_size.width {
            let width = (width.to_physical(scale) - box_size.width).max(0);
            metrics.yields_width = squeezes;
            metrics.min_size.width = if squeezes { 0 } else { width };
            metrics.max_size.width = Limit::Max(width);
        }
        if let Some(height) = node.fixed_size.height {
            let height = (height.to_physical(scale) - box_size.height).max(0);
            metrics.yields_height = squeezes;
            metrics.min_size.height = if squeezes { 0 } else { height };
            metrics.max_size.height = Limit::Max(height);
        }
        metrics
    }
    fn box_offsets(&self) -> PhysicalSideOffsets {
        self.margin + self.border + self.padding
    }
    fn box_size(&self) -> PhysicalSize {
        let offsets = self.box_offsets();
        PhysicalSize::new(offsets.horizontal(), offsets.vertical())
    }
    /// The space for the content box when the node is offered `limit`, including its margin, border and padding.
    fn content_space(&self, limit: PhysicalSizeLimit) -> PhysicalSizeLimit {
        limit.shrink(self.box_size()).at_least(self.min_size).min(self.max_size)
    }
    /// The size of a content box whose content measured `size` in `space`, as [`content_space`](Self::content_space)
    /// gives it.
    fn content_size(&self, size: PhysicalSize, space: PhysicalSizeLimit) -> PhysicalSize {
        let mut size = self.max_size.clamp(size.max(self.min_size));
        if let (true, Limit::Max(width)) = (self.yields_width, space.width) {
            size.width = width;
        }
        if let (true, Limit::Max(height)) = (self.yields_height, space.height) {
            size.height = height;
        }
        size
    }
    /// The minimum size including margin, border and padding.
    fn outer_min_size(&self) -> PhysicalSize {
        self.min_size + self.box_size()
    }
    /// The maximum size including margin, border and padding.
    fn outer_max_size(&self) -> PhysicalSizeLimit {
        let box_size = self.box_size();
        let grow = |limit: Limit, pixels: i32| match limit {
            Limit::Max(max) => Limit::Max(max + pixels),
            Limit::Unbounded => Limit::Unbounded,
        };
        PhysicalSizeLimit::new(
            grow(self.max_size.width, box_size.width),
            grow(self.max_size.height, box_size.height),
        )
    }
}
impl Default for Style {
    fn default() -> Self {
        Style {
            visibility: Visibility::default(),
            min_size: Size::zero(),
            max_size: SizeLimit::UNBOUNDED,
            grow: false,
            shrink: Shrink::No,
            align_self: None,
            overflow: BoolVector2D { x: false, y: false },
            overflow_fits: BoolVector2D { x: false, y: false },
            layout: Layout::default(),
            direction: Direction::default(),
            main_align: Align::default(),
            cross_align: Align::default(),
        }
    }
}

/// The layout outputs of a node, written by [`measure`] and [`layout`], in physical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    /// The combined size of the children, as measured by this node's [`Layout`]. Unlike
    /// [`measured_size`](Self::measured_size), this includes the full size on axes with [`Style::overflow`], so
    /// scroll areas use it to find how far they can scroll.
    pub children_size: PhysicalSize,
    /// The size the node asked for, including margin, border and padding. Containers use it when laying out their
    /// children.
    pub measured_size: PhysicalSize,
    /// Whether the node is hidden: because its [`Style::visibility`] isn't [`Visibility::Visible`], because it was
    /// [dropped](Self::dropped), or because it was given no more space than its margin, border and padding. Hidden nodes and their children are not drawn and
    /// don't receive input.
    ///
    /// When a node is hidden for lack of space or is collapsed, its rectangles keep their values from the previous
    /// layout. The descendants of a hidden node aren't laid out, so their areas, measured sizes included, keep theirs
    /// too.
    pub hidden: bool,
    /// Whether the node's parent dropped it to make room for its other children ([`Shrink::Drop`],
    /// [`Shrink::SqueezeOrDrop`]), or left its column of a [`Columns::Custom`] grid no width. A dropped node
    /// takes no space and no gaps, like a collapsed one, and is hidden. Its [`measured_size`](Self::measured_size) is
    /// still its size from before it was dropped.
    pub dropped: bool,
    /// Whether the children don't fit in the content box, on an axis without [`Style::overflow`]. The parts of the
    /// children outside the padding box ([`background_rect`](Self::background_rect)) should be clipped; `frit`
    /// does this when drawing and for pointer input. Children may extend over the padding on purpose, with a negative
    /// margin.
    pub overflowed: bool,
    /// The content box: where the widget draws and where children are placed.
    pub content_rect: PhysicalRect,
    /// The padding box (the content box plus padding). The border surrounds it.
    pub background_rect: PhysicalRect,
    /// The width of the border on each side, in physical pixels: [`Node::border`] converted at
    /// [`scale`](Self::scale).
    pub border: PhysicalSideOffsets,
    /// The scale factor the node was laid out at. Widgets use it to convert their own logical sizes, such as a
    /// slider's handle, with [`ToPhysical`].
    pub scale: ScaleFactor,
}

impl Area {
    /// Same as [`Area::default`].
    pub fn new() -> Self {
        Self::default()
    }
    /// The border box: [`background_rect`](Self::background_rect) with the border around it.
    pub fn border_rect(&self) -> PhysicalRect {
        self.background_rect.outer_rect(self.border)
    }
}
impl Default for Area {
    /// An empty area at 100% scale.
    fn default() -> Self {
        Area {
            children_size: PhysicalSize::zero(),
            measured_size: PhysicalSize::zero(),
            hidden: false,
            dropped: false,
            overflowed: false,
            content_rect: PhysicalRect::zero(),
            background_rect: PhysicalRect::zero(),
            border: PhysicalSideOffsets::zero(),
            scale: ScaleFactor::identity(),
        }
    }
}

/// The part of a widget that takes part in layout.
pub trait LayoutWidget {
    /// What [`measure`](Self::measure) and [`layout`](Self::layout) get besides the space or the area: whatever the
    /// widgets of a tree need to lay themselves out, such as the scale factor and their fonts. It is passed to the
    /// [`measure`] and [`layout`] functions and handed to every widget in the tree. Use `()` for widgets that need
    /// nothing.
    type Context: ?Sized;
    /// Returns the size of the widget's content in physical pixels, given the space available for the content box.
    ///
    /// - It may be called several times in a layout pass, in different spaces (a box that doesn't fit asks how small
    ///   its [shrinking](Shrink) children get), and must return the same result for the same input. A node is measured
    ///   once per space in a pass. Work out what depends on the final size again in [`layout`](Self::layout): the last
    ///   call isn't necessarily for the final area.
    /// - An axis may be [`Limit::Unbounded`], and the widget must still return a finite size for it.
    /// - The final [`Area`] may be larger or smaller than the size returned here.
    fn measure(&mut self, available_space: PhysicalSizeLimit, context: &mut Self::Context) -> PhysicalSize;
    /// Called once per layout pass with the node's final area, unless the node is hidden. Cache anything that
    /// depends on the final size here.
    fn layout(&mut self, area: &Area, context: &mut Self::Context);
    /// The widths of the columns of a node laid out as [`Columns::Custom`], in physical pixels, when its content box is
    /// `width` wide, or the widths they would best have if that is unbounded. They should fit in `width`, with the gaps
    /// between them. It is called whenever the node is measured or laid out, and must return the same result for the
    /// same input until the node's measurements are forgotten. For a node whose direction is a column, they are the
    /// heights of its rows.
    ///
    /// The default is one column, as wide as there is room for.
    fn column_widths(&mut self, width: Limit, context: &mut Self::Context) -> Vec<i32> {
        let _ = context;
        vec![width.bound().unwrap_or(0)]
    }
}

/// An entry in the layout tree: a style, its computed area and an optional widget.
///
/// A node without a widget is a plain container. The `Id` parameter is the slotmap key type of the tree the node
/// belongs to.
pub struct Node<Id, Widget> {
    /// The layout inputs.
    pub style: Style,
    /// The width of the border on each side, in logical pixels, between the margin and the padding. It isn't part of
    /// [`Style`], because it comes from how the node is drawn: `frit` sets it from the node's surface, which the
    /// theme draws. Zero by default.
    pub border: LogicalSideOffsets,
    /// A minimum size for the content box, in logical pixels, from outside the style: the node is at least the larger
    /// of this and [`Style::min_size`] on each axis. `frit` sets it from the theme's metrics, so that the theme
    /// sets a floor for a widget's size, such as the height of controls, and the app can still make it larger. Zero by
    /// default.
    pub min_size: LogicalSize,
    /// The space between adjacent children, in logical pixels. `frit` sets it from the theme's metrics. Zero by
    /// default.
    pub gap: u32,
    /// The space outside the border, where nothing is drawn, in logical pixels. `frit` sets it from the theme's
    /// metrics. Zero by default. A negative side extends the node past its parent's content box, over the parent's
    /// padding or the gap before it, and the node takes that much less space in its parent's measured size:
    /// `frit` does this where borders merge.
    pub margin: LogicalSideOffsets,
    /// The space between the border and the content, in logical pixels. `frit` sets it from the theme's metrics.
    /// Zero by default.
    pub padding: LogicalSideOffsets,
    /// The size of the node on each axis that has one, in logical pixels, including its margin, border and padding,
    /// whatever the style's and this node's minimum and maximum sizes: a size that comes from input rather than
    /// appearance, such as a splitter's pane, whose size is the divider's position. A node that is
    /// [squeezed](Shrink::Squeeze) is smaller where it is offered less space. `None` on both axes by default.
    pub fixed_size: FixedSize,
    /// The layout outputs.
    pub area: Area,
    /// The widget, if any. Its measured size is combined with the children's (see [`measure`]).
    pub widget: Option<Widget>,
    metrics: Metrics,
    /// What measuring the node found in each of the last few limits it was offered, the most recently used last.
    measurements: Vec<Measurement<Id>>,
}

impl<Id, Widget> Node<Id, Widget> {
    /// Creates a node with an empty [`Area`].
    pub fn new(style: Style, widget: Option<Widget>) -> Self {
        Node {
            style,
            border: LogicalSideOffsets::zero(),
            min_size: LogicalSize::zero(),
            gap: 0,
            margin: LogicalSideOffsets::zero(),
            padding: LogicalSideOffsets::zero(),
            fixed_size: FixedSize::new(None, None),
            area: Area::new(),
            widget,
            metrics: Metrics::default(),
            measurements: Vec::new(),
        }
    }
    /// Forgets what the node measured (see [`measure`]), so that it is measured again: for a change that can change
    /// its size. Its ancestors' measurements hold its size too, so forget theirs as well.
    pub fn forget_measurements(&mut self) {
        self.measurements.clear();
    }
    /// The least size the node has in physical pixels, its margin, border and padding included, whatever its content:
    /// from its minimum sizes, or its [`fixed_size`](Self::fixed_size) where it has one.
    pub fn outer_min_size(&self, units: Units) -> PhysicalSize {
        Metrics::new(self, units).outer_min_size()
    }
}
impl<Id, Widget> Default for Node<Id, Widget> {
    fn default() -> Self {
        Self::new(Style::default(), None)
    }
}

/// How many measurements a node keeps, each for one limit it was offered (see [`measure`]). Measuring in more limits
/// than this in one pass forgets the least recently used, which layout then measures again.
const MEASUREMENTS_KEPT: usize = 8;

/// What measuring a node in one limit found: its size, and how each of its children was measured for it. Layout places
/// the children by the measurement for the limit the node's parent measured it in.
#[derive(Clone, Debug)]
struct Measurement<Id> {
    /// The space the node was offered, including margin, border and padding.
    limit: PhysicalSizeLimit,
    /// The node's size, including margin, border and padding: [`Area::measured_size`].
    size: PhysicalSize,
    /// [`Area::children_size`].
    children_size: PhysicalSize,
    /// The children that take part in layout, in order.
    children: Vec<ChildMeasurement<Id>>,
}

/// How a child was measured for one of its parent's measurements.
#[derive(Clone, Copy, Debug)]
struct ChildMeasurement<Id> {
    id: Id,
    /// The space the child was offered, which picks its own measurement when it is laid out.
    limit: PhysicalSizeLimit,
    /// The child's measured size in `limit`.
    size: PhysicalSize,
    /// Whether the parent dropped the child to make room for the others ([`Shrink`]).
    dropped: bool,
}

/// Measures `id` and its subtree bottom-up in `available_space`, the space the parent offers including margin, border
/// and padding, and returns `id`'s measured size, which is also stored in its [`Area::measured_size`] (and its
/// [`Area::children_size`]).
///
/// Each node keeps what it measured in each of the last few limits it was offered, and isn't measured again in one of
/// them, in this pass or a later one, until its measurements are forgotten: call [`Node::forget_measurements`] on each
/// node that changed in a way that can change its size (its style, its own lengths, its children, or what its widget
/// measures) and on its ancestors, and [`forget_measurements`] on the whole tree when `units` change. [`layout`] uses
/// the measurements, and stores each node's area. Each node's style is converted to physical pixels with `units` when
/// it is measured. A [collapsed](Visibility::Collapsed) node measures as zero, and its subtree isn't measured. Each
/// widget's [`LayoutWidget::measure`] gets `context`.
pub fn measure<Id: Key, Widget: LayoutWidget>(
    nodes: &mut SlotMap<Id, Node<Id, Widget>>,
    children: &SecondaryMap<Id, Vec<Id>>,
    id: Id,
    available_space: PhysicalSizeLimit,
    units: Units,
    context: &mut Widget::Context,
) -> PhysicalSize {
    let size = measure_node(nodes, children, id, available_space, units, context);
    let node = &mut nodes[id];
    node.area.measured_size = size;
    node.area.children_size = node
        .measurements
        .last()
        .map_or(PhysicalSize::zero(), |measurement| measurement.children_size);
    size
}
/// Forgets the measurements of `id` and its subtree (see [`measure`]), so that they are measured again.
pub fn forget_measurements<Id: Key, Widget>(
    nodes: &mut SlotMap<Id, Node<Id, Widget>>,
    children: &SecondaryMap<Id, Vec<Id>>,
    id: Id,
) {
    let mut stack = vec![id];
    while let Some(node_id) = stack.pop() {
        nodes[node_id].forget_measurements();
        stack.extend(children.get(node_id).into_iter().flatten().copied());
    }
}
/// Measures `id` in `available_space` (see [`measure`]), or returns what it measured there before.
pub(crate) fn measure_node<Id: Key, Widget: LayoutWidget>(
    nodes: &mut SlotMap<Id, Node<Id, Widget>>,
    children: &SecondaryMap<Id, Vec<Id>>,
    id: Id,
    available_space: PhysicalSizeLimit,
    units: Units,
    context: &mut Widget::Context,
) -> PhysicalSize {
    let node = &mut nodes[id];
    if let Some(index) = node
        .measurements
        .iter()
        .position(|measurement| measurement.limit == available_space)
    {
        let measurement = node.measurements.remove(index);
        let size = measurement.size;
        node.measurements.push(measurement);
        return size;
    }
    node.metrics = Metrics::new(node, units);
    node.area.scale = units.scale;
    if node.style.visibility == Visibility::Collapsed {
        return PhysicalSize::zero();
    }
    let limit = available_space;
    let style = &node.style;
    let metrics = &node.metrics;
    let box_size = metrics.box_size();
    let available_space = metrics.content_space(available_space);
    let (layout, overflow) = (style.layout, style.overflow);
    let fits = overflow.and(style.overflow_fits);
    // The children's space, unbounded along the axes in `unbounded`.
    let space = |unbounded: BoolVector2D| {
        PhysicalSizeLimit::new(
            if unbounded.x {
                Limit::Unbounded
            } else {
                available_space.width
            },
            if unbounded.y {
                Limit::Unbounded
            } else {
                available_space.height
            },
        )
    };
    let mut size = PhysicalSize::zero();
    if fits.any() {
        // The size without wrapping, or the whole space. In a size between those, such as that of the wrapped text, the
        // text would wrap again when it is laid out.
        let (natural, _) = layout.measure(nodes, children, id, space(overflow), units, context);
        let natural = available_space.clamp(natural);
        size = fits.select_size(natural, size);
    }
    let (children_size, measured) =
        layout.measure(nodes, children, id, space(overflow.and(fits.not())), units, context);
    let node = &mut nodes[id];
    size = overflow.select_size(size, children_size);
    if let Some(widget) = node.widget.as_mut() {
        size = size.max(widget.measure(available_space, context));
    }
    size = node.metrics.content_size(size, available_space) + box_size;
    if node.measurements.len() == MEASUREMENTS_KEPT {
        node.measurements.remove(0);
    }
    node.measurements.push(Measurement {
        limit,
        size,
        children_size,
        children: measured,
    });
    size
}
/// Lays out `id` and its subtree top-down in `rect`, which includes the node's margin, by the measurement [`measure`]
/// made last in this pass.
///
/// Each node's [`Area`] is updated, its children are placed by the measurement for the limit it was offered, and each
/// visible widget's [`LayoutWidget::layout`] is called with `context`. If the children don't fit,
/// [`Area::overflowed`] is set, and debug builds log a warning when that starts. A node keeps its measurements in a few
/// spaces only; one whose measurement was forgotten, because it was measured in more spaces in the pass, is measured
/// again with `units`.
pub fn layout<Id: Key, Widget: LayoutWidget>(
    nodes: &mut SlotMap<Id, Node<Id, Widget>>,
    children: &SecondaryMap<Id, Vec<Id>>,
    id: Id,
    rect: PhysicalRect,
    units: Units,
    context: &mut Widget::Context,
) {
    layout_node(nodes, children, id, rect, None, units, context);
}
/// Lays out `id` in `rect` (see [`layout`]) by its measurement in `limit`, measuring it again if it was forgotten, or
/// by its latest measurement if `limit` is `None`.
pub(crate) fn layout_node<Id: Key, Widget: LayoutWidget>(
    nodes: &mut SlotMap<Id, Node<Id, Widget>>,
    children: &SecondaryMap<Id, Vec<Id>>,
    id: Id,
    mut rect: PhysicalRect,
    limit: Option<PhysicalSizeLimit>,
    units: Units,
    context: &mut Widget::Context,
) {
    let node = &mut nodes[id];
    if node.style.visibility == Visibility::Collapsed {
        node.area.measured_size = PhysicalSize::zero();
        node.area.children_size = PhysicalSize::zero();
        node.area.hidden = true;
        return;
    }
    let found = match limit {
        Some(limit) => node
            .measurements
            .iter()
            .position(|measurement| measurement.limit == limit),
        None => node.measurements.len().checked_sub(1),
    };
    let index = match found {
        Some(index) => index,
        None => {
            let limit = limit.unwrap_or(rect.size.into());
            measure_node(nodes, children, id, limit, units, context);
            nodes[id].measurements.len() - 1
        }
    };
    // The children's measurements are taken out while they are laid out, which doesn't change this node's.
    let measurement = &mut nodes[id].measurements[index];
    let (size, children_size) = (measurement.size, measurement.children_size);
    let measured = std::mem::take(&mut measurement.children);
    let node = &mut nodes[id];
    node.area.measured_size = size;
    node.area.children_size = children_size;
    let box_offsets = node.metrics.box_offsets();
    let hidden = rect.width() <= box_offsets.horizontal() || rect.height() <= box_offsets.vertical();
    if !hidden {
        rect = rect.inner_rect(box_offsets);
        node.area.content_rect = rect;
        node.area.background_rect = rect.outer_rect(node.metrics.padding);
        node.area.border = node.metrics.border;
    }
    node.area.hidden = hidden || node.style.visibility == Visibility::Hidden;
    if node.area.hidden {
        mark_dropped(nodes, &measured);
        nodes[id].measurements[index].children = measured;
        return;
    }
    if let Some(widget) = node.widget.as_mut() {
        widget.layout(&node.area, context);
    }
    // A scroll layout decides which scrollbars to show again, in the size it was given, and equal and custom columns
    // share the width they were given.
    let layout = nodes[id].style.layout;
    let replanned = matches!(
        layout,
        Layout::Scroll | Layout::Grid(Columns::Equal(_) | Columns::Custom)
    )
    .then(|| layout.measure(nodes, children, id, rect.size.into(), units, context).1);
    let plan = replanned.as_deref().unwrap_or(&measured);
    mark_dropped(nodes, plan);
    let overflow = layout.layout(nodes, children, id, rect, plan, units, context);
    nodes[id].measurements[index].children = measured;
    // Collapsed and dropped children aren't laid out, so they are marked hidden here.
    for child_id in children.get(id).into_iter().flatten() {
        let child = &mut nodes[*child_id];
        if child.style.visibility == Visibility::Collapsed {
            child.area.dropped = false;
            child.area.hidden = true;
        } else if child.area.dropped {
            child.area.hidden = true;
        }
    }
    let node = &mut nodes[id];
    let overflowed = overflow.and(node.style.overflow.not()).any();
    let was_overflowed = std::mem::replace(&mut node.area.overflowed, overflowed);
    // Only when it starts, not on every layout of a window that stays too small.
    if cfg!(debug_assertions) && overflowed && !was_overflowed {
        log::warn!("the children of node {id:?} don't fit in its content box {rect:?}, and are clipped");
    }
}
/// Stores in the areas of the children in `measured` whether they were dropped, and the sizes of those that were, which
/// aren't laid out.
fn mark_dropped<Id: Key, Widget>(nodes: &mut SlotMap<Id, Node<Id, Widget>>, measured: &[ChildMeasurement<Id>]) {
    for child in measured {
        let area = &mut nodes[child.id].area;
        area.dropped = child.dropped;
        if child.dropped {
            area.measured_size = child.size;
        }
    }
}
/// Measures and lays out `id` in `rect`, which includes the node's margin, converting styles to physical pixels with
/// `units`. Each widget's [`LayoutWidget::measure`] and [`LayoutWidget::layout`] get `context`.
///
/// The node fills `rect`, up to its [`Style::max_size`]. If `shrink` is true, it gets its measured size at
/// `rect.origin` instead, which is for sizing a window to its content: pass the largest size the window may have, and
/// use the node's [`Area::measured_size`] as the window's size.
pub fn measure_and_layout<Id: Key, Widget: LayoutWidget>(
    nodes: &mut SlotMap<Id, Node<Id, Widget>>,
    children: &SecondaryMap<Id, Vec<Id>>,
    id: Id,
    mut rect: PhysicalRect,
    shrink: bool,
    units: Units,
    context: &mut Widget::Context,
) {
    let size = measure(nodes, children, id, rect.size.into(), units, context);
    rect.size = if shrink {
        size
    } else {
        nodes[id].metrics.outer_max_size().clamp(rect.size)
    };
    layout(nodes, children, id, rect, units, context);
}
