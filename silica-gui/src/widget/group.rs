use crate::*;

/// A panel around related widgets, with a heading above it that names them (DESIGN.md, Surfaces and borders).
///
/// The heading is its title in [`FontRole::HEADING`], [`MetricRole::SPACING_RELATED`] above the panel. Its widgets are
/// stacked in a column inside the panel, padded by it ([`MetricRole::PANEL_PADDING`]) and
/// [`MetricRole::SPACING_RELATED`] apart. Where the panel merges with the borders around it, the heading stays in line
/// with the content around the group box. Assistive technology sees a group named by the title. Create one with
/// [`GroupBox::builder`].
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
        Framing::Attached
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

/// Builds a [`GroupBox`]. Create one with [`GroupBox::builder`].
///
/// The builder's style is the group box's, the node placed in the parent. The builder arranges the heading and the
/// panel inside it, so the style's direction is replaced. The children are the widgets inside the panel.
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
        let group = self
            .node
            .modify_style(|style| style.direction = Direction::Column)
            .metric_style(MetricStyle::new().gap(MetricRole::SPACING_RELATED))
            .build_widget(gui, GroupBox { label: None });
        // The heading, at the start of its row, as the group box's widgets are in the panel.
        let label = Label::builder(&self.title)
            .font(FontRole::HEADING)
            .align_self(Align::Start)
            .build(gui);
        // The group box is named by the title, so the label would only repeat it.
        if let Some(label) = gui.get_widget_mut(label) {
            label.accessibility_hidden = true;
        }
        // Padded by `panel.padding`, as any panel is.
        let panel = NodeBuilder::new()
            .surface(SurfaceRole::PANEL)
            .modify_style(|style| {
                style.direction = Direction::Column;
                style.grow = true;
            })
            .metric_style(MetricStyle::new().gap(MetricRole::SPACING_RELATED))
            .children(content)
            .build(gui);
        gui.add_child(group, label);
        gui.add_child(group, panel);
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
