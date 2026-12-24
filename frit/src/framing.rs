//! Borders and padding from the structure of the tree: regions merge with the borders they reach, and padding belongs
//! to containers (DESIGN.md, Surfaces and borders; ARCHITECTURE.md, Style and layout).
//!
//! Before every layout, `Gui` sets each node's margin, padding and border from its metric style and surface, and then
//! adjusts them from what the node is ([`Framing`]) and where it is. A region or line that reaches a side of a
//! container whose side is a border gets a negative margin there, so that it extends over the container's padding to
//! the border, and a region leaves that side of its own border out. Beside a region or a line, a gap is replaced by the
//! padding of the container around them, as at a border.

use crate::*;

/// What a node is, for borders and padding (DESIGN.md, Surfaces and borders). A widget says what it is with
/// [`Widget::framing`]; a node without a widget is a [`Region`](Self::Region) if it has a surface, such as a panel, and
/// [`Transparent`](Self::Transparent) otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Framing {
    /// Anything else, controls included: padded from the borders around it. The default.
    #[default]
    Content,
    /// The heading of a section of text to read, such as a [`Paragraph`] built with
    /// [`heading`](ParagraphBuilder::heading): content that starts a new section, so in a column it has at least
    /// [`MetricRole::SPACING_SECTION`] above it, whatever the gap, unless it is the first thing in the column. The
    /// title of a part of the interface, such as a group box's, isn't one.
    Heading,
    /// Something with a frame of its own that holds content filling part of a window, such as a scroll area or a list
    /// view. Where it reaches the edge of a container whose edge is a border, it extends over the container's padding
    /// to the border, and that side of its frame merges with it, so the border is drawn once. Two regions side by side
    /// share one line. Its own padding pads its content, and its own edges are borders for what is inside it.
    Region,
    /// A line that divides its container into sections, such as a separator or a splitter's divider, or lies along its
    /// edge, such as a multi-line text field's scrollbar: it extends over its container's padding to the borders it
    /// reaches, and what is beside it is padded from it as from a border.
    Line,
    /// A container that passes the borders it reaches on to its children, as a plain container does: it extends to
    /// them and takes the padding on itself, so that its children meet them as if they were the container's own.
    Transparent,
    /// Like [`Transparent`](Self::Transparent), for a widget made of a region and what is attached to it: a tab view
    /// (its tabs above its panel), a group box (its heading above its panel) or a list view (its action bar
    /// above the frame of its rows). What is attached is spaced from the region by the widget's own gap, not padded
    /// from it as content beside a region is, and what is beside the widget is padded from it as from a region.
    Attached,
}

impl Framing {
    /// Whether it is a frame or a line, which share one line with a region or line beside them.
    fn is_line(self) -> bool {
        matches!(self, Framing::Region | Framing::Line)
    }
    /// Whether it passes borders on to its children.
    fn passes(self) -> bool {
        matches!(self, Framing::Transparent | Framing::Attached)
    }
    /// Whether it is spaced from the borders and regions around it, rather than meeting them.
    fn is_content(self) -> bool {
        matches!(self, Framing::Content | Framing::Heading)
    }
}

/// A side of a node, as an index into [`Sides4`]: top, right, bottom, left, as in side offsets.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    const ALL: [Side; 4] = [Side::Top, Side::Right, Side::Bottom, Side::Left];
    /// The first and the second side along an axis: left and right, or top and bottom.
    fn along(horizontal: bool) -> (Side, Side) {
        if horizontal {
            (Side::Left, Side::Right)
        } else {
            (Side::Top, Side::Bottom)
        }
    }
    fn get(self, offsets: &LogicalSideOffsets) -> i32 {
        match self {
            Side::Top => offsets.top,
            Side::Right => offsets.right,
            Side::Bottom => offsets.bottom,
            Side::Left => offsets.left,
        }
    }
    fn get_mut(self, offsets: &mut LogicalSideOffsets) -> &mut i32 {
        match self {
            Side::Top => &mut offsets.top,
            Side::Right => &mut offsets.right,
            Side::Bottom => &mut offsets.bottom,
            Side::Left => &mut offsets.left,
        }
    }
    fn set(self, sides: &mut Sides) {
        match self {
            Side::Top => sides.top = true,
            Side::Right => sides.right = true,
            Side::Bottom => sides.bottom = true,
            Side::Left => sides.left = true,
        }
    }
}

/// A value for each side of a node, indexed by [`Side`].
type Sides4<T> = [T; 4];

/// A border that a side of a node meets, from the container it is in.
#[derive(Clone, Copy)]
struct Edge {
    /// The space between the node and the border: the container's padding, or the gap to a region or line beside it.
    /// A region, line or transparent node extends over it.
    cross: i32,
    /// The padding that content keeps from the border: what a transparent node takes on itself.
    pad: i32,
    /// How much more space content beside a region or line keeps than the gap already gives it.
    extra: i32,
}

impl Gui {
    /// What `node` is, for borders and padding.
    fn framing(&self, node: NodeId) -> Framing {
        match self.nodes[node].widget.as_ref() {
            Some(widget) => widget.framing(),
            None if self.tables.surfaces.contains_key(node) => Framing::Region,
            None => Framing::Transparent,
        }
    }
    /// `role`'s sides in logical pixels, rounded, or nothing if the theme lacks it.
    fn metric_offsets(&self, role: MetricRole) -> LogicalSideOffsets {
        offsets(self.theme.metric_sides(role))
    }
    /// Writes every node's lengths: its metric style's, its surface's border, and then the borders and padding that
    /// come from where it is, and forgets the measurements of each node whose lengths changed (and its ancestors').
    /// [`layout`](Self::layout) calls this before measuring.
    pub(crate) fn apply_lengths(&mut self) {
        let before: Vec<_> = self.nodes.iter().map(|(id, node)| (id, lengths(node))).collect();
        self.write_lengths();
        for (id, lengths_before) in before {
            if self.nodes.get(id).is_some_and(|node| lengths(node) != lengths_before) {
                self.request_layout(id);
            }
        }
    }
    /// Writes every node's lengths, from scratch.
    fn write_lengths(&mut self) {
        self.reset_lengths();
        let window_padding = self.metric_offsets(MetricRole::WINDOW_PADDING);
        let root = self.top_node();
        if matches!(
            self.tables.surfaces.get(root),
            Some(&(SurfaceRole::WINDOW | SurfaceRole::WINDOW_INACTIVE))
        ) {
            // The root is the window's frame, which frit draws: it is the border.
            self.frame_container(root, window_padding);
        } else {
            // The window's edges are a border around the root, `window.padding` from what is inside: as the root's
            // margin, since there is no node outside it.
            let edge = Edge {
                cross: 0,
                pad: 0,
                extra: 0,
            };
            let edges = Side::ALL.map(|side| {
                Some(Edge {
                    cross: side.get(&window_padding),
                    pad: side.get(&window_padding),
                    ..edge
                })
            });
            self.place(root, edges, window_padding, window_padding);
        }
        for index in 0..self.popups.len() {
            // A popup is a border around its content, padded by its own padding.
            let popup = self.popups[index].node;
            self.frame_container(popup, window_padding);
        }
    }
    /// Sets every node's lengths from its metric style and its surface alone, with the padding of a container with a
    /// surface and no padding of its own from its surface ([`Theme::surface_padding`]): a panel's `panel.padding`, a
    /// window's `window.padding`, an app's `bar` surface's `bar.padding`.
    fn reset_lengths(&mut self) {
        self.tables.open_sides.clear();
        for (id, node) in &mut self.nodes {
            let metric_style = self.tables.metric_styles.get(id).copied().unwrap_or_default();
            metric_style.apply(node, &self.theme);
            let surface = self.tables.surfaces.get(id).copied();
            node.border = surface.map_or_else(LogicalSideOffsets::zero, |role| surface_border(&self.theme, role));
            if let Some(surface) = surface
                && node.widget.is_none()
                && metric_style.padding.is_none()
            {
                node.padding = offsets(self.theme.surface_padding(surface));
            }
        }
    }
    /// Adjusts `node`, which meets the borders `edges` on its sides, and then its subtree. `base` is added to its
    /// margin: the root's space from the window's edges. `context` is the padding of the nearest container that is a
    /// border, which spaces content from a region or line beside it.
    fn place(
        &mut self,
        node: NodeId,
        edges: Sides4<Option<Edge>>,
        base: LogicalSideOffsets,
        context: LogicalSideOffsets,
    ) {
        let framing = self.framing(node);
        let entry = &mut self.nodes[node];
        entry.margin += base;
        let mut open = Sides::NONE;
        for side in Side::ALL {
            let Some(edge) = edges[side as usize] else {
                continue;
            };
            match framing {
                Framing::Region => {
                    *side.get_mut(&mut entry.margin) -= edge.cross;
                    *side.get_mut(&mut entry.border) = 0;
                    side.set(&mut open);
                }
                Framing::Line => *side.get_mut(&mut entry.margin) -= edge.cross,
                Framing::Transparent | Framing::Attached => {
                    *side.get_mut(&mut entry.margin) -= edge.cross;
                    *side.get_mut(&mut entry.padding) += edge.pad;
                }
                Framing::Content | Framing::Heading => *side.get_mut(&mut entry.margin) += edge.extra,
            }
        }
        if open != Sides::NONE {
            self.open(node, open);
        }
        match framing {
            Framing::Region => {
                let padding = self.nodes[node].padding;
                let context = if padding == LogicalSideOffsets::zero() {
                    context
                } else {
                    padding
                };
                self.frame_children(node, Side::ALL.map(|side| Some(side.get(&padding))), framing, context);
            }
            Framing::Transparent | Framing::Attached => {
                let padding = self.nodes[node].padding;
                let borders = Side::ALL.map(|side| edges[side as usize].map(|_| side.get(&padding)));
                self.frame_children(node, borders, framing, context);
            }
            Framing::Content | Framing::Heading | Framing::Line => {
                self.frame_children(node, [None; 4], framing, context)
            }
        }
    }
    /// Adjusts the children of `node`, a container whose every side is a border, such as a popup or the window's
    /// frame, padded by its own padding.
    fn frame_container(&mut self, node: NodeId, context: LogicalSideOffsets) {
        let padding = self.nodes[node].padding;
        let context = if padding == LogicalSideOffsets::zero() {
            context
        } else {
            padding
        };
        let borders = Side::ALL.map(|side| Some(side.get(&padding)));
        self.frame_children(node, borders, Framing::Region, context);
    }
    /// Leaves `sides` of `node`'s surface out when it is drawn.
    fn open(&mut self, node: NodeId, sides: Sides) {
        let open = self.tables.open_sides.entry(node).unwrap().or_insert(Sides::NONE);
        open.top |= sides.top;
        open.right |= sides.right;
        open.bottom |= sides.bottom;
        open.left |= sides.left;
    }
    /// Adjusts the children of `node`, whose sides are borders where `borders` has the padding between them and the
    /// content, and then their subtrees. `framing` is the node's.
    fn frame_children(
        &mut self,
        node: NodeId,
        borders: Sides4<Option<i32>>,
        framing: Framing,
        context: LogicalSideOffsets,
    ) {
        let Some(children) = self.children.get(node) else {
            return;
        };
        let entry = &self.nodes[node];
        let style = entry.style.clone();
        let gap = entry.gap as i32;
        // The children that take part in layout, in the order they are shown.
        let mut children: Vec<NodeId> = children
            .iter()
            .copied()
            .filter(|child| self.nodes[*child].style.visibility != Visibility::Collapsed)
            .collect();
        if style.direction.reversed() {
            children.reverse();
        }
        let horizontal = style.direction.horizontal();
        let reaches = self.reaches(&style, &children);
        let mut edges: Vec<Sides4<Option<Edge>>> = reaches
            .iter()
            .map(|reach| {
                Side::ALL.map(|side| {
                    let pad = borders[side as usize]?;
                    reach[side as usize].then_some(Edge {
                        cross: pad,
                        pad,
                        extra: 0,
                    })
                })
            })
            .collect();
        // Beside a region or a line, a gap is a border: a region or line shares the line, and content keeps the
        // padding from it. What is attached to a region is spaced from it by the gap alone.
        if matches!(style.layout, Layout::Box) && framing != Framing::Attached {
            let (start, end) = Side::along(horizontal);
            let pad = start.get(&context);
            let section = (self.theme.metric(MetricRole::SPACING_SECTION)).map_or(0, |section| section.round() as i32);
            let beside = Edge {
                cross: gap,
                pad,
                extra: pad - gap,
            };
            for index in 1..children.len() {
                let (before, after) = (children[index - 1], children[index]);
                let (a, b) = (self.framing(before), self.framing(after));
                if a.is_line() && b.is_line() {
                    *start.get_mut(&mut self.nodes[after].margin) -= gap;
                    match (a, b) {
                        (Framing::Region, Framing::Line) => self.open_side(before, end),
                        _ if b == Framing::Region => self.open_side(after, start),
                        _ => {}
                    }
                } else if a.is_line() && (b.is_content() || b.passes()) {
                    edges[index][start as usize] = Some(beside);
                } else if b.is_line() && (a.is_content() || a.passes()) {
                    edges[index - 1][end as usize] = Some(beside);
                } else if a == Framing::Attached && (b.is_content() || b == Framing::Attached) {
                    // Two regions with what is attached to them: the later one extends to the earlier one's line and
                    // shares it, and what is attached to it keeps the padding from it.
                    edges[index][start as usize] = Some(beside);
                } else if b == Framing::Attached && a.is_content() {
                    edges[index - 1][end as usize] = Some(beside);
                }
                // A heading starts a section: it has a section's space above it, or more if what is above it is a
                // region or a line that content keeps further from.
                if b == Framing::Heading && !horizontal {
                    let edge = &mut edges[index][start as usize];
                    let extra = edge.map_or(0, |edge| edge.extra).max(section - gap);
                    *edge = Some(Edge {
                        cross: 0,
                        pad: 0,
                        extra,
                    });
                }
            }
        }
        for (child, edges) in children.into_iter().zip(edges) {
            self.place(child, edges, LogicalSideOffsets::zero(), context);
        }
    }
    /// Leaves `side` of `node`'s frame out, for a region beside a line or region that draws it.
    fn open_side(&mut self, node: NodeId, side: Side) {
        *side.get_mut(&mut self.nodes[node].border) = 0;
        let mut sides = Sides::NONE;
        side.set(&mut sides);
        self.open(node, sides);
    }
    /// Which sides of a container with `style` each of `children`, in the order they are shown, reaches: where no space
    /// can be left between them. A child that doesn't reach both sides along one axis or the other reaches nothing, so
    /// that a panel in a corner keeps its whole frame.
    fn reaches(&self, style: &Style, children: &[NodeId]) -> Vec<Sides4<bool>> {
        if style.layout == Layout::Scroll {
            return self.scroll_reaches(children);
        }
        let horizontal = style.direction.horizontal();
        // Whether `child` fills the container along an axis by stretching.
        let stretches = |child: NodeId, along_horizontal: bool, align: Align| {
            let node = &self.nodes[child];
            let max = if along_horizontal {
                node.style.max_size.width
            } else {
                node.style.max_size.height
            };
            let fixed = if along_horizontal {
                node.fixed_size.width
            } else {
                node.fixed_size.height
            };
            align == Align::Stretch && max == Limit::Unbounded && fixed.is_none()
        };
        let grows = |child: NodeId| {
            let node = &self.nodes[child];
            let max = if horizontal {
                node.style.max_size.width
            } else {
                node.style.max_size.height
            };
            node.style.grow && max == Limit::Unbounded
        };
        let any_grows = children.iter().any(|child| grows(*child));
        let last = children.len().saturating_sub(1);
        children
            .iter()
            .enumerate()
            .map(|(index, child)| {
                let cross_align = self.nodes[*child].style.align_self.unwrap_or(style.cross_align);
                let (main_start, main_end, cross) = match style.layout {
                    Layout::Box => (
                        index == 0 && (matches!(style.main_align, Align::Stretch | Align::Start) || any_grows),
                        index == last && (style.main_align == Align::End || any_grows),
                        stretches(*child, !horizontal, cross_align),
                    ),
                    Layout::Stack => {
                        let main = grows(*child) || stretches(*child, horizontal, style.main_align);
                        (main, main, stretches(*child, !horizontal, cross_align))
                    }
                    Layout::Grid(_) | Layout::Scroll => (false, false, false),
                };
                let (mut main_start, mut main_end, mut cross) = (main_start, main_end, cross);
                // Content that scrolls along an axis moves, so it never reaches the sides across it.
                let (main_overflow, cross_overflow) = if horizontal {
                    (style.overflow.x, style.overflow.y)
                } else {
                    (style.overflow.y, style.overflow.x)
                };
                if main_overflow {
                    (main_start, main_end) = (false, false);
                }
                if cross_overflow {
                    cross = false;
                }
                if !(main_start && main_end) && !cross {
                    return [false; 4];
                }
                let (start, end) = Side::along(horizontal);
                let (cross_start, cross_end) = Side::along(!horizontal);
                let mut reach = [false; 4];
                reach[start as usize] = main_start;
                reach[end as usize] = main_end;
                reach[cross_start as usize] = cross;
                reach[cross_end as usize] = cross;
                reach
            })
            .collect()
    }
}

impl Gui {
    /// Which sides of a [`Layout::Scroll`] container each of `children` reaches: the content reaches the top and the
    /// left, and the right and the bottom where it has no scrollbar; a vertical scrollbar reaches the right and the
    /// top, and the bottom if there is no horizontal one; a horizontal scrollbar the bottom and the left, and the right
    /// if there is no vertical one. A header reaches nothing: it isn't a region or a line.
    fn scroll_reaches(&self, children: &[NodeId]) -> Vec<Sides4<bool>> {
        let scrolls = |child: &NodeId| self.nodes[*child].style.overflow.any();
        let index = children.iter().position(scrolls).unwrap_or(0);
        let Some(content) = children.get(index) else {
            return Vec::new();
        };
        let overflow = self.nodes[*content].style.overflow;
        let (vertical, horizontal) = (overflow.y, overflow.x);
        let reach = |sides: &[Side]| {
            let mut reach = [false; 4];
            for side in sides {
                reach[*side as usize] = true;
            }
            reach
        };
        let mut content_sides = vec![Side::Top, Side::Left];
        content_sides.extend((!vertical).then_some(Side::Right));
        content_sides.extend((!horizontal).then_some(Side::Bottom));
        let mut reaches = vec![[false; 4]; index];
        reaches.push(reach(&content_sides));
        if vertical {
            let mut sides = vec![Side::Right, Side::Top];
            sides.extend((!horizontal).then_some(Side::Bottom));
            reaches.push(reach(&sides));
        }
        if horizontal {
            let mut sides = vec![Side::Bottom, Side::Left];
            sides.extend((!vertical).then_some(Side::Right));
            reaches.push(reach(&sides));
        }
        reaches.resize(children.len(), [false; 4]);
        reaches
    }
}

/// The border of `role`'s surface in `theme`, in logical pixels: nothing if the theme lacks it.
pub(crate) fn surface_border(theme: &Theme, role: SurfaceRole) -> LogicalSideOffsets {
    let [top, right, bottom, left] = theme.surface_border(role).unwrap_or_else(|| {
        log::warn!("the theme has no surface for {role:?}");
        [0; 4]
    });
    LogicalSideOffsets::new(top, right, bottom, left)
}

/// A node's lengths that [`Gui::apply_lengths`] writes, to tell which changed.
fn lengths(
    node: &frit_layout::Node<NodeId, Box<dyn Widget>>,
) -> (
    LogicalSideOffsets,
    LogicalSize,
    u32,
    LogicalSideOffsets,
    LogicalSideOffsets,
) {
    (node.border, node.min_size, node.gap, node.margin, node.padding)
}

/// A metric's sides in logical pixels, rounded, or nothing for no metric.
fn offsets(metric: Option<Metric>) -> LogicalSideOffsets {
    metric.map_or_else(LogicalSideOffsets::zero, |metric| {
        let [top, right, bottom, left] = metric.sides.map(|side| side.round() as i32);
        LogicalSideOffsets::new(top, right, bottom, left)
    })
}
