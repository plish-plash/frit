use crate::*;

/// A titled panel around related widgets: like a tab view with one tab, whose title is a small panel with square
/// corners, which joins the panel below it (DESIGN.md, Surfaces and borders).
///
/// Its widgets are stacked in a column inside the panel, [`MetricRole::GROUP_PADDING`] from its border and
/// [`MetricRole::GROUP_GAP`] apart. The title is in [`FontRole::HEADING`]. Assistive technology sees a group named by
/// the title. Create one with [`GroupBox::builder`].
pub struct GroupBox {
    label: Option<WidgetId<Label>>,
}

impl GroupBox {
    /// A builder for a group box titled `title`, with no widgets yet. Add them with [`child`](ContainerBuilder::child).
    pub fn builder(title: &str) -> GroupBoxBuilder {
        GroupBoxBuilder {
            node: NodeBuilder::new().name(title),
            title: title.to_string(),
        }
    }
}
impl Widget for GroupBox {
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn framing(&self) -> Framing {
        Framing::Titled
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(accessibility::accesskit::Role::Group);
    }
}
impl WidgetId<GroupBox> {
    /// Changes the title. Does nothing if the group box has been deleted.
    pub fn set_title(&self, gui: &mut Gui, title: &str) {
        let Some(group) = gui.get_widget_mut(*self) else {
            return;
        };
        let label = group.label;
        gui.set_name(*self, title);
        if let Some(label) = label {
            label.set_text(gui, title);
        }
    }
}

/// The title of a [`GroupBox`]: a small panel, drawn over the panel's top border so that it joins it.
struct GroupTitle;

impl Widget for GroupTitle {
    fn draw(&mut self, context: &mut DrawContext) {
        let mut rect = context.area().content_rect;
        let border = context.theme().surface_border(SurfaceRole::PANEL).unwrap_or_default()[0];
        rect.size.height += border.to_physical(context.scale());
        let foreground = context.draw_visual(VisualRole::GROUP_TITLE, VisualState::default(), rect);
        context.set_foreground(foreground);
    }
}

/// Builds a [`GroupBox`]. Create one with [`GroupBox::builder`].
///
/// The builder's style is the group box's, the node placed in the parent. The builder arranges the title and the panel
/// inside it, so the style's direction is replaced. The children are the widgets inside the panel.
///
/// ```no_run
/// # use silica_gui::*;
/// # fn example(gui: &mut Gui, show_toolbar: NodeId, compact: NodeId) -> WidgetId<GroupBox> {
/// GroupBox::builder("Layout")
///     .child(show_toolbar)
///     .child(compact)
///     .build(gui)
/// # }
/// ```
#[must_use]
pub struct GroupBoxBuilder {
    node: NodeBuilder,
    title: String,
}

impl GroupBoxBuilder {
    /// Creates the group box.
    ///
    /// # Panics
    ///
    /// Panics if a child already has a parent.
    pub fn build(mut self, gui: &mut Gui) -> WidgetId<GroupBox> {
        let content = self.node.take_children();
        // The title comes after the panel in a reversed column, so it is on top and drawn after the panel's border.
        let group = self
            .node
            .modify_style(|style| style.direction = Direction::ColumnReverse)
            .build_widget(gui, GroupBox { label: None });
        let panel = NodeBuilder::new()
            .surface(SurfaceRole::PANEL)
            .modify_style(|style| {
                style.direction = Direction::Column;
                style.grow = true;
            })
            .metric_style(MetricStyle {
                padding: Some(MetricRole::GROUP_PADDING),
                gap: Some(MetricRole::GROUP_GAP),
                ..Default::default()
            })
            .children(content)
            .build(gui);
        let label = Button::label_builder(&self.title).font(FontRole::HEADING).build(gui);
        // The group box is named by the title, so the label would only repeat it.
        if let Some(label) = gui.get_widget_mut(label) {
            label.accessibility_hidden = true;
        }
        let title = NodeBuilder::new()
            .modify_style(|style| style.cross_align = Align::Center)
            .metric_style(MetricStyle {
                min_height: Some(MetricRole::CONTROL_HEIGHT),
                ..Default::default()
            })
            .child(label)
            .build_widget(gui, GroupTitle);
        // The title sits at the start of its row, as the first tab of a tab view does.
        let title_row = NodeBuilder::new()
            .modify_style(|style| style.main_align = Align::Start)
            .child(title)
            .build(gui);
        gui.add_child(group, panel);
        gui.add_child(group, title_row);
        if let Some(group) = gui.get_widget_mut(group) {
            group.label = Some(label);
        }
        group
    }
}
impl Builder for GroupBoxBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
/// The children are the widgets inside the panel.
impl ContainerBuilder for GroupBoxBuilder {}
