//! Style lengths that come from the theme's metrics.

use crate::*;

/// Which of a node's sizes and spacing come from the theme's metrics: each is a [`MetricRole`], or `None` for none (no
/// minimum size beyond the [`Style`]'s, and no gap, margin or padding).
///
/// Built-in widgets use this for their sizes and spacing (a button's minimum size, the padding of a text field), so the
/// theme decides them. Apps space their layouts the same way, by what the space separates, with roles such as
/// [`MetricRole::SPACING_SECTION`] given to [`LayoutBuilder::gap`], which sets a container's metric style. Apps don't
/// pad containers: the padding inside windows, panels and other regions is theirs, and `Gui` sets it from where each
/// node is before every layout (ARCHITECTURE.md, Style and layout), over the padding a metric style gives.
///
/// Set it with [`NodeBuilder::metric_style`] or [`Gui::set_metric_style`]. The node keeps the roles, and `Gui` resolves
/// them, in logical pixels, when they are set and before every layout, so they follow the theme. Metrics need not be
/// whole grid units (a text field's padding fits around its 1-pixel border).
///
/// The minimum width and height are a floor: the node is at least the larger of them and [`Style::min_size`], so an
/// app can make a widget larger than the theme's minimum but not smaller. The gap, margin and padding are the only
/// spacing a node has: they are the node's own lengths ([`Node::gap`], [`Node::margin`], [`Node::padding`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MetricStyle {
    /// A minimum width, under [`Style::min_size`]'s.
    pub min_width: Option<MetricRole>,
    /// A minimum height, under [`Style::min_size`]'s.
    pub min_height: Option<MetricRole>,
    /// The gap between children.
    pub gap: Option<MetricRole>,
    /// The margin, from a metric's sides.
    pub margin: Option<MetricRole>,
    /// The padding, from a metric's sides.
    pub padding: Option<MetricRole>,
}

impl MetricStyle {
    /// No lengths from metrics: only the style's sizes, and no spacing.
    pub const fn new() -> Self {
        MetricStyle {
            min_width: None,
            min_height: None,
            gap: None,
            margin: None,
            padding: None,
        }
    }
    /// A minimum size of `width` by `height`.
    pub const fn min_size(width: MetricRole, height: MetricRole) -> Self {
        MetricStyle {
            min_width: Some(width),
            min_height: Some(height),
            ..Self::new()
        }
    }
    /// A square minimum size, `side` in each direction.
    pub const fn square(side: MetricRole) -> Self {
        Self::min_size(side, side)
    }
    /// The same, with the gap between children from `role`.
    pub const fn gap(mut self, role: MetricRole) -> Self {
        self.gap = Some(role);
        self
    }
    /// The same, with the margin from `role`.
    pub const fn margin(mut self, role: MetricRole) -> Self {
        self.margin = Some(role);
        self
    }
    /// The same, with the padding from `role`.
    pub const fn padding(mut self, role: MetricRole) -> Self {
        self.padding = Some(role);
        self
    }
    /// Whether no length comes from a metric.
    pub fn is_empty(&self) -> bool {
        *self == MetricStyle::default()
    }
    /// Writes the metrics' values from `theme` into `node`'s own lengths ([`Node::min_size`], [`Node::gap`],
    /// [`Node::margin`] and [`Node::padding`]), rounded to whole logical pixels, and clears those without a role. A
    /// metric the theme doesn't define is left out (a minimum size as zero), and logs a warning.
    pub(crate) fn apply(&self, node: &mut Node, theme: &Theme) {
        let length = |role: MetricRole| {
            let value = theme.metric(role);
            if value.is_none() {
                log::warn!("the theme has no metric for {role:?}, or it isn't one number");
            }
            value.map(|value| value.round() as i32)
        };
        let sides = |role: MetricRole| {
            let metric = theme.metric_sides(role);
            if metric.is_none() {
                log::warn!("the theme has no metric for {role:?}");
            }
            metric.map(|metric| {
                let [top, right, bottom, left] = metric.sides.map(|side| side.round() as i32);
                LogicalSideOffsets::new(top, right, bottom, left)
            })
        };
        node.min_size = LogicalSize::new(
            self.min_width.and_then(length).unwrap_or(0),
            self.min_height.and_then(length).unwrap_or(0),
        );
        node.gap = self.gap.and_then(length).map_or(0, |gap| gap.max(0) as u32);
        node.margin = self.margin.and_then(sides).unwrap_or_default();
        node.padding = self.padding.and_then(sides).unwrap_or_default();
    }
}

impl Gui {
    /// Which of `node`'s lengths come from the theme's metrics. Empty if none do, or the node has been deleted.
    pub fn metric_style(&self, node: impl Into<NodeId>) -> MetricStyle {
        self.tables.metric_styles.get(node.into()).copied().unwrap_or_default()
    }
    /// Sets which of `node`'s lengths come from the theme's metrics, writes their values into the node, and
    /// requests layout. Does nothing if the node has been deleted.
    pub fn set_metric_style(&mut self, node: impl Into<NodeId>, metric_style: MetricStyle) {
        let node = node.into();
        let Some(entry) = self.nodes.get_mut(node) else {
            return;
        };
        metric_style.apply(entry, &self.theme);
        if metric_style.is_empty() {
            self.tables.metric_styles.remove(node);
        } else {
            self.tables.metric_styles.insert(node, metric_style);
        }
        self.request_layout(node);
    }
}

impl Gui {
    /// The outer size `node` is given on each axis that has one, in logical pixels, its margin, border and padding
    /// included, whatever its minimum and maximum sizes (see [`Node::fixed_size`]). `None` on both axes if it has none,
    /// or the node has been deleted.
    pub fn fixed_size(&self, node: impl Into<NodeId>) -> FixedSize {
        self.nodes
            .get(node.into())
            .map_or(FixedSize::new(None, None), |node| node.fixed_size)
    }
    /// The least size `node` is given in physical pixels, its margin, border and padding included, whatever is in it:
    /// from its style's and its theme metrics' minimum sizes, as of the last layout. Zero if it has been deleted.
    pub fn min_size(&self, node: impl Into<NodeId>) -> PhysicalSize {
        (self.nodes.get(node.into())).map_or(PhysicalSize::zero(), |node| node.outer_min_size(self.units()))
    }
    /// Gives `node` an outer size on each axis that has one, in logical pixels, its margin, border and padding
    /// included, whatever its minimum and maximum sizes, and requests layout. Does nothing if the node has been
    /// deleted. With [`Shrink::Squeeze`], it is smaller where there is less space.
    ///
    /// This is for sizes that come from input rather than appearance, which needn't be whole grid units, such as a
    /// splitter setting its first pane's size from where the divider was dragged. Lay out with [`Style`] and
    /// [`MetricStyle`] instead.
    pub fn set_fixed_size(&mut self, node: impl Into<NodeId>, size: FixedSize) {
        let node = node.into();
        if let Some(entry) = self.nodes.get_mut(node) {
            entry.fixed_size = size;
            self.request_layout(node);
        }
    }
}
