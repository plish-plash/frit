use crate::*;

/// What every builder shares: the node's place in its parent's layout, its state, and its place in the tree.
///
/// Each builder is created by its widget's `builder` function, such as [`Button::builder`] or [`Label::builder`], and
/// a plain container's by [`Gui::column`], [`Gui::row`], [`Gui::grid`] or [`Gui::stack`]. Builders that hold children
/// implement [`ContainerBuilder`] too.
///
/// A widget's look and its insides are the widget's own, so a builder only says how the node sits in its parent:
/// whether it grows, how it is aligned, and limits on its size. Sizes are in the theme's grid units ([`Theme::grid`]).
///
/// A builder for your own widget wraps a [`NodeBuilder`], returns it from [`node_builder`](Self::node_builder), and
/// creates its node with [`NodeBuilder::build_widget`]. The `custom_widget` example of `silica-winit` shows how.
pub trait Builder: Sized {
    /// The node builder this builder creates its node with. The other methods change it.
    fn node_builder(&mut self) -> &mut NodeBuilder;

    /// Makes the node take a share of its parent's free space along the parent's main axis, as [`Style::grow`].
    fn grow(mut self) -> Self {
        self.node_builder().style.grow = true;
        self
    }
    /// Lets the node make room when it and its siblings don't fit along their parent's main axis, as [`Style::shrink`]:
    /// [`Shrink::Squeeze`] for a node that fits in less space, by ellipsizing its text (a row of tabs),
    /// [`Shrink::Drop`] for one that is shown whole or not at all, or [`Shrink::SqueezeOrDrop`] for one that is
    /// squeezed down to its minimum size and then dropped (a desktop panel's window buttons).
    fn shrink(mut self, shrink: Shrink) -> Self {
        self.node_builder().style.shrink = shrink;
        self
    }
    /// Places the node on its parent's cross axis with `align`, instead of the parent's cross alignment, as
    /// [`Style::align_self`].
    fn align_self(mut self, align: Align) -> Self {
        self.node_builder().style.align_self = Some(align);
        self
    }
    /// Makes the node's content box at least `size`, in grid units. A widget is never smaller than the theme's minimum
    /// for it, whatever this says (see [`MetricStyle`]).
    fn min_size(mut self, size: Size) -> Self {
        self.node_builder().style.min_size = size;
        self
    }
    /// Makes the node's content box at least `width` grid units wide. See [`min_size`](Self::min_size).
    fn min_width(mut self, width: i32) -> Self {
        self.node_builder().style.min_size.width = width;
        self
    }
    /// Makes the node's content box at least `height` grid units high. See [`min_size`](Self::min_size).
    fn min_height(mut self, height: i32) -> Self {
        self.node_builder().style.min_size.height = height;
        self
    }
    /// Makes the node's content box at most `size`, in grid units, as [`Style::max_size`].
    fn max_size(mut self, size: Size) -> Self {
        self.node_builder().style.max_size = SizeLimit::new(Limit::Max(size.width), Limit::Max(size.height));
        self
    }
    /// Makes the node's content box at most `width` grid units wide. See [`max_size`](Self::max_size).
    fn max_width(mut self, width: i32) -> Self {
        self.node_builder().style.max_size.width = Limit::Max(width);
        self
    }
    /// Makes the node's content box at most `height` grid units high. See [`max_size`](Self::max_size).
    fn max_height(mut self, height: i32) -> Self {
        self.node_builder().style.max_size.height = Limit::Max(height);
        self
    }
    /// Sets whether the node starts shown, and whether it takes up space when it isn't. Change it later with
    /// [`Gui::set_visibility`].
    fn visibility(mut self, visibility: Visibility) -> Self {
        self.node_builder().style.visibility = visibility;
        self
    }
    /// Sets whether the node starts enabled: a disabled control ignores input and is drawn disabled, and a disabled
    /// container disables everything inside it. The default is `true`. Change it later with [`Gui::set_enabled`].
    fn enabled(mut self, enabled: bool) -> Self {
        self.node_builder().enabled = enabled;
        self
    }
    /// Gives the node a tooltip: a short description that shows below it once the pointer has rested on it. See
    /// [`Gui::set_tooltip`].
    fn tooltip(mut self, text: &str) -> Self {
        self.node_builder().tooltip = Some(text.to_string());
        self
    }
    /// Makes the node accept drops of what `target` accepts. See [`Gui::set_drop_target`].
    fn drop_target(mut self, target: DropTarget) -> Self {
        self.node_builder().drop_target = Some(target);
        self
    }
    /// Appends the new node to `parent` when it is built.
    fn parent(mut self, parent: impl Into<NodeId>) -> Self {
        self.node_builder().parent = Some(parent.into());
        self
    }
}

/// Style changes for built-in widgets' builders of other widgets, such as a button's label, which may need more than
/// [`Builder`]'s placement.
pub(crate) trait StyleBuilder: Builder {
    /// Changes the style in place.
    fn modify_style(mut self, f: impl FnOnce(&mut Style)) -> Self {
        f(&mut self.node_builder().style);
        self
    }
    /// Sets which of the node's lengths come from the theme's metrics, replacing any the builder set.
    fn metric_style(mut self, metric_style: MetricStyle) -> Self {
        self.node_builder().metric_style = metric_style;
        self
    }
}

impl<B: Builder> StyleBuilder for B {}

/// A [`Builder`] whose node holds children: a container, or a widget with content, such as a button.
pub trait ContainerBuilder: Builder {
    /// Adds a child, after any added before. The child must be detached.
    fn child(mut self, child: impl Into<NodeId>) -> Self {
        self.node_builder().children.push(child.into());
        self
    }
    /// Adds several children, in order. They must be detached.
    fn children(mut self, iter: impl IntoIterator<Item = NodeId>) -> Self {
        self.node_builder().children.extend(iter);
        self
    }
}

/// Builds the node of a custom widget, with any [`Style`] and [`MetricStyle`].
///
/// Apps build containers with [`Gui::column`], [`Gui::row`], [`Gui::grid`] and [`Gui::stack`] instead, which space
/// them with the theme's metrics. A node builder is for the insides of a widget, which may need any style:
///
/// ```no_run
/// # use silica_gui::*;
/// # struct Gauge;
/// # impl Widget for Gauge {
/// #     fn draw(&mut self, _: &mut DrawContext) {}
/// # }
/// # fn example(gui: &mut Gui) -> WidgetId<Gauge> {
/// NodeBuilder::new()
///     .modify_style(|style| style.layout = Layout::Stack)
///     .metric_style(MetricStyle::square(MetricRole::CONTROL_HEIGHT))
///     .build_widget(gui, Gauge)
/// # }
/// ```
#[must_use]
pub struct NodeBuilder {
    style: Style,
    metric_style: MetricStyle,
    surface: Option<SurfaceRole>,
    name: Option<String>,
    tooltip: Option<String>,
    drop_target: Option<DropTarget>,
    enabled: bool,
    parent: Option<NodeId>,
    children: Vec<NodeId>,
}

impl NodeBuilder {
    /// A builder with the default style and no children.
    pub fn new() -> Self {
        NodeBuilder {
            style: Style::default(),
            metric_style: MetricStyle::default(),
            surface: None,
            name: None,
            tooltip: None,
            drop_target: None,
            enabled: true,
            parent: None,
            children: Vec::new(),
        }
    }
    /// Replaces the whole style.
    pub fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }
    /// Changes the style in place.
    pub fn modify_style(mut self, f: impl FnOnce(&mut Style)) -> Self {
        f(&mut self.style);
        self
    }
    /// Sets which of the node's lengths come from the theme's metrics. See [`MetricStyle`].
    pub fn metric_style(mut self, metric_style: MetricStyle) -> Self {
        self.metric_style = metric_style;
        self
    }
    /// Draws the node with `surface`, such as a panel. See [`Gui::set_surface`].
    pub fn surface(mut self, surface: SurfaceRole) -> Self {
        self.surface = Some(surface);
        self
    }
    /// Gives the node a name of its own, which assistive technology reads for it. See [`Gui::set_name`].
    ///
    /// Builders of controls without text of their own take a name and set it here, so a custom widget's builder can
    /// name its node the same way.
    pub fn name(mut self, name: &str) -> Self {
        self.name = Some(name.to_string());
        self
    }
    /// Takes the parent out, for a builder that attaches another node than the one this builder creates.
    pub(crate) fn take_parent(&mut self) -> Option<NodeId> {
        self.parent.take()
    }
    /// Takes the drop target out, for a builder that gives it to another node than the one this builder creates.
    pub(crate) fn take_drop_target(&mut self) -> Option<DropTarget> {
        self.drop_target.take()
    }
    /// Takes the children out, for a builder that puts them in another node than the one this builder creates.
    pub(crate) fn take_children(&mut self) -> Vec<NodeId> {
        std::mem::take(&mut self.children)
    }
    /// Creates the container node.
    ///
    /// # Panics
    ///
    /// Panics if a child already has a parent.
    pub fn build(mut self, gui: &mut Gui) -> NodeId {
        let node = gui.create_node(std::mem::take(&mut self.style));
        self.finish(gui, node);
        node
    }
    /// Creates a node holding `widget`. Use this in the builder of your own widget.
    ///
    /// # Panics
    ///
    /// Panics if a child already has a parent.
    pub fn build_widget<W: Widget>(mut self, gui: &mut Gui, widget: W) -> WidgetId<W> {
        let widget = gui.create_widget(std::mem::take(&mut self.style), widget);
        self.finish(gui, widget.into());
        widget
    }
    /// Gives the new `node` everything but its style.
    fn finish(self, gui: &mut Gui, node: NodeId) {
        if self.surface.is_some() {
            gui.set_surface(node, self.surface);
        }
        if !self.metric_style.is_empty() {
            gui.set_metric_style(node, self.metric_style);
        }
        if let Some(name) = &self.name {
            gui.set_name(node, name);
        }
        if let Some(tooltip) = &self.tooltip {
            gui.set_tooltip(node, Some(tooltip));
        }
        if self.drop_target.is_some() {
            gui.set_drop_target(node, self.drop_target);
        }
        if !self.enabled {
            gui.set_enabled(node, false);
        }
        gui.set_node_children(node, self.children);
        if let Some(parent) = self.parent {
            gui.add_child(parent, node);
        }
    }
}

impl Default for NodeBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl Builder for NodeBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        self
    }
}
impl ContainerBuilder for NodeBuilder {}

/// Builds a container that lays out its children in a column, a row, a grid or a stack. Create one with
/// [`Gui::column`], [`Gui::row`], [`Gui::grid`] or [`Gui::stack`].
///
/// The space between the children comes from the theme's metrics, named by what the space separates, so app layouts
/// follow the theme:
///
/// ```no_run
/// # use silica_gui::*;
/// # fn example(gui: &mut Gui, a: NodeId, b: NodeId) -> NodeId {
/// Gui::column()
///     .gap(MetricRole::SPACING_SECTION)
///     .children([a, b])
///     .build(gui)
/// # }
/// ```
///
/// The space around them is never the app's: a container is padded by what it is and where it is (DESIGN.md, Surfaces
/// and borders). A container with a [surface](Self::surface), such as a panel, pads its children by
/// [`MetricRole::PANEL_PADDING`], and one without passes the borders it reaches on to its children, as if it weren't
/// there ([`Framing::Transparent`]): the root's children are [`MetricRole::WINDOW_PADDING`] from the window's edges,
/// for example, unless they are regions, such as a scroll area or a list view, which extend to the edge and merge with
/// it.
#[must_use]
pub struct LayoutBuilder {
    node: NodeBuilder,
}

impl LayoutBuilder {
    fn new(layout: Layout, direction: Direction) -> Self {
        LayoutBuilder {
            node: NodeBuilder::new().modify_style(|style| {
                style.layout = layout;
                style.direction = direction;
            }),
        }
    }
    /// How the children are placed along the main axis, as [`Style::main_align`]. See [`Layout`].
    pub fn main_align(mut self, align: Align) -> Self {
        self.node.style.main_align = align;
        self
    }
    /// How the children are placed across the main axis, as [`Style::cross_align`]. A child can override it with
    /// [`Builder::align_self`]. See [`Layout`].
    pub fn cross_align(mut self, align: Align) -> Self {
        self.node.style.cross_align = align;
        self
    }
    /// Separates the children by the metric `role`, such as [`MetricRole::SPACING_RELATED`]. Without it, they touch.
    pub fn gap(mut self, role: MetricRole) -> Self {
        self.node.metric_style.gap = Some(role);
        self
    }
    /// Draws the container with `surface`, such as a panel. See [`Gui::set_surface`]. With a surface, the container is
    /// a region ([`Framing::Region`]): its children are padded by [`MetricRole::PANEL_PADDING`] (a window's frame by
    /// [`MetricRole::WINDOW_PADDING`]), and its frame merges with the borders it reaches.
    pub fn surface(mut self, surface: SurfaceRole) -> Self {
        self.node = self.node.surface(surface);
        self
    }
    /// Gives the container a name, which assistive technology reads for it, such as a group's. See [`Gui::set_name`].
    pub fn name(mut self, name: &str) -> Self {
        self.node = self.node.name(name);
        self
    }
    /// Creates the container node.
    ///
    /// # Panics
    ///
    /// Panics if a child already has a parent.
    pub fn build(self, gui: &mut Gui) -> NodeId {
        self.node.build(gui)
    }
}

impl Builder for LayoutBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
impl ContainerBuilder for LayoutBuilder {}

impl Gui {
    /// A container that lays out its children top to bottom. See [`LayoutBuilder`].
    pub fn column() -> LayoutBuilder {
        LayoutBuilder::new(Layout::Box, Direction::Column)
    }
    /// A container that lays out its children left to right. See [`LayoutBuilder`].
    pub fn row() -> LayoutBuilder {
        LayoutBuilder::new(Layout::Box, Direction::Row)
    }
    /// A container that lays out its children in a grid of `columns`, filling each row left to right. See
    /// [`LayoutBuilder`] and [`Layout::Grid`].
    pub fn grid(columns: Columns) -> LayoutBuilder {
        LayoutBuilder::new(Layout::Grid(columns), Direction::Row)
    }
    /// A container that lays out its children over each other, each in the whole content box, the last on top. See
    /// [`LayoutBuilder`] and [`Layout::Stack`].
    pub fn stack() -> LayoutBuilder {
        LayoutBuilder::new(Layout::Stack, Direction::Row)
    }
}
