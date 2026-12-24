use std::{cell::Cell, rc::Rc};

use super::button::hide_from_accessibility;
use crate::*;

/// A panel whose heading shows or hides what is in it: details most people don't need, such as the output of a command
/// or advanced settings.
///
/// The heading is a row with a small arrow, which points right while the content is hidden and down while it is shown,
/// then an icon if it has one, and the title, which can have [code](WidgetId::set_rich_title) in it. It can have a [status](ExpanderBuilder::status) at its end. The content is
/// a column below it, in the same frame ([`MetricRole::EXPANDER_PADDING`] from it, and [`MetricRole::SPACING_RELATED`]
/// apart). It stays built while it is hidden, so it keeps what the user did in it, but it isn't laid out.
///
/// It is a region (DESIGN.md, Surfaces and borders): where it reaches the borders around it, its frame merges with
/// theirs, and expanders one below the other share the lines between them, so that they read as one block.
///
/// Clicking the heading expands or collapses it, and so do Enter and Space while it has the focus. Something dragged
/// that is held over the heading expands it. Assistive technology sees a button that is expanded or not, named by the
/// title. For content that should always be in view, use a [`GroupBox`]. Create one with [`Expander::builder`].
pub struct Expander {
    parts: Option<Parts>,
}

/// The nodes of an expander.
#[derive(Clone, Copy)]
struct Parts {
    heading: WidgetId<Heading>,
    title: WidgetId<Label>,
    content: NodeId,
}

impl Expander {
    /// A builder for an expander titled `title` (or for one with code in its title, set it with
    /// [`set_rich_title`](WidgetId::set_rich_title) once it is built), collapsed and with nothing in it yet. Add its content with
    /// [`child`](ContainerBuilder::child).
    pub fn builder(title: &str) -> ExpanderBuilder {
        ExpanderBuilder {
            node: NodeBuilder::new(),
            title: title.to_string(),
            icon: None,
            status: None,
            expanded: false,
        }
    }
}
#[cfg(test)]
impl Expander {
    /// The node of the heading that takes the focus, and the one that holds the content.
    pub(crate) fn heading_and_content(&self) -> (NodeId, NodeId) {
        let parts = self.parts.unwrap();
        (parts.heading.into(), parts.content)
    }
}
impl Widget for Expander {
    fn framing(&self) -> Framing {
        Framing::Region
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
}

/// The row at the top of an expander, which tells the heading in it where it is.
struct HeadingRow {
    rect: Rc<Cell<PhysicalRect>>,
}

impl Widget for HeadingRow {
    fn layout(&mut self, area: &Area, _context: &mut LayoutContext) {
        self.rect.set(area.border_rect());
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
}

/// The part of the row that expands and collapses, which holds the arrow, the icon and the title. It draws the whole
/// row and takes clicks anywhere in it, but the status is beside it rather than in it, so that a button there isn't
/// inside another button.
struct Heading {
    expanded: bool,
    state: ButtonState,
    row: Rc<Cell<PhysicalRect>>,
    /// Expands or collapses, as the user asked.
    toggle: EventFn<bool, Heading>,
}

impl Widget for Heading {
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let state_input = self.state.handle_input(input, self.row.get());
        if state_input.changed {
            context.request_redraw();
        }
        if state_input.clicked {
            context.queue(&self.toggle, !self.expanded);
        }
        state_input.action
    }
    fn draw(&mut self, context: &mut DrawContext) {
        let rect = self.row.get();
        let state = VisualState::new(self.state.into(), false);
        let foreground = context.draw_visual(VisualRole::LIST_ROW, state, rect);
        context.set_foreground(foreground);
        let role = if self.expanded {
            VisualRole::ARROW_DOWN_SMALL
        } else {
            VisualRole::ARROW_RIGHT_SMALL
        };
        let width = context.theme().metric(MetricRole::TREE_INDENT).unwrap_or(0.0).round() as i32;
        let content = context.area().content_rect;
        let arrow = PhysicalSize::new(width.to_physical(context.scale()), content.height());
        context.draw_visual(role, VisualState::default(), PhysicalRect::new(content.origin, arrow));
    }
    fn focusable(&self) -> bool {
        true
    }
    fn focus_role(&self) -> VisualRole {
        VisualRole::FOCUS_SQUARE
    }
    fn focus_rect(&self, _area: &Area, _theme: &Theme) -> PhysicalRect {
        self.row.get()
    }
    fn opens_for_drag(&self) -> bool {
        !self.expanded
    }
    fn open_for_drag(&mut self, context: &mut InputContext) {
        context.queue(&self.toggle, true);
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        use accessibility::accesskit::{Action, Role};
        node.set_role(Role::Button);
        node.set_expanded(self.expanded);
        node.add_action(Action::Click);
        node.add_action(if self.expanded {
            Action::Collapse
        } else {
            Action::Expand
        });
    }
    fn accessibility_action(
        &mut self,
        request: &accessibility::accesskit::ActionRequest,
        context: &mut InputContext,
    ) -> bool {
        use accessibility::accesskit::Action;
        let expand = match request.action {
            Action::Click => !self.expanded,
            Action::Expand => true,
            Action::Collapse => false,
            _ => return false,
        };
        if expand != self.expanded {
            context.queue(&self.toggle, expand);
        }
        expand != self.expanded
    }
}

/// The space for the arrow, which the heading draws.
struct ArrowSpace;

impl Widget for ArrowSpace {
    fn measure(&mut self, _available_space: PhysicalSizeLimit, context: &mut LayoutContext) -> PhysicalSize {
        let width = context.theme().metric(MetricRole::TREE_INDENT).unwrap_or(0.0).round() as i32;
        PhysicalSize::new(width.to_physical(context.scale()), 0)
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
}

fn content_visibility(expanded: bool) -> Visibility {
    if expanded {
        Visibility::Visible
    } else {
        Visibility::Collapsed
    }
}

impl WidgetId<Expander> {
    fn parts(&self, gui: &Gui) -> Option<Parts> {
        gui.get_widget(*self)?.parts
    }
    /// Whether the content is shown. `false` if the expander has been deleted.
    pub fn is_expanded(&self, gui: &Gui) -> bool {
        let heading = self.parts(gui).and_then(|parts| gui.get_widget(parts.heading));
        heading.is_some_and(|heading| heading.expanded)
    }
    /// Shows or hides the content, without calling the handler. If the focus is in content that is hidden, it moves to
    /// the heading. Does nothing if the expander has been deleted.
    pub fn set_expanded(&self, gui: &mut Gui, expanded: bool) {
        if self.is_expanded(gui) == expanded {
            return;
        }
        let Some(parts) = self.parts(gui) else {
            return;
        };
        if let Some(heading) = gui.get_widget_mut(parts.heading) {
            heading.expanded = expanded;
        }
        let mut around = std::iter::successors(gui.focused(), |node| gui.parent(*node));
        if !expanded && around.any(|node| node == parts.content) {
            gui.set_focus_within(parts.heading);
        }
        gui.set_visibility(parts.content, content_visibility(expanded));
    }
    /// Shows the content while `expanded` holds of the app's state, from now on: see [`Gui::follow_state`]. The handler
    /// has to change the state, or the expander goes back to what it says.
    pub fn follow<A: 'static>(&self, gui: &mut Gui, expanded: impl Fn(&A) -> bool + 'static) {
        let id = *self;
        gui.follow_state(id, move |gui, state| id.set_expanded(gui, expanded(state)));
    }
    /// The title, without the styles of its spans. Empty if the expander has been deleted.
    pub fn title(&self, gui: &Gui) -> String {
        self.parts(gui).map_or_else(String::new, |parts| parts.title.text(gui))
    }
    /// Changes the title, to plain text. Does nothing if the expander has been deleted.
    pub fn set_title(&self, gui: &mut Gui, title: &str) {
        if let Some(parts) = self.parts(gui) {
            gui.set_name(parts.heading, title);
            parts.title.set_text(gui, title);
        }
    }
    /// Changes the title to spans that each have a style of their own, such as code in it, or a command that is all of
    /// it. Assistive technology gets the text without the styles. Don't use [`ColorRole::LINK`]: the heading is a
    /// button, so nothing in it can be a link. Does nothing if the title is these spans already, or if the expander has
    /// been deleted.
    ///
    /// ```no_run
    /// # use frit::*;
    /// # fn example(gui: &mut Gui, section: WidgetId<Expander>) {
    /// section.set_rich_title(
    ///     gui,
    ///     [
    ///         ("Read ", SpanStyle::default()),
    ///         ("src/main.rs", SpanStyle::code()),
    ///     ],
    /// );
    /// # }
    /// ```
    pub fn set_rich_title<'s>(&self, gui: &mut Gui, spans: impl IntoIterator<Item = (&'s str, SpanStyle)>) {
        if let Some(parts) = self.parts(gui) {
            parts.title.set_rich_text(gui, spans);
            let name = parts.title.text(gui);
            gui.set_name(parts.heading, &name);
        }
    }
}

/// Builds an [`Expander`]. Create one with [`Expander::builder`].
///
/// The builder's style is the expander's, the node placed in the parent. The children are the content.
///
/// ```no_run
/// # use frit::*;
/// # struct App { output_shown: bool }
/// # fn example(gui: &mut Gui) -> WidgetId<Expander> {
/// let output = Label::builder("12 tests passed")
///     .font(FontRole::CODE)
///     .build(gui);
/// let status = Label::builder("Done")
///     .color(ColorRole::FOREGROUND_DIM)
///     .build(gui);
/// Expander::builder("Ran the tests")
///     .status(status)
///     .child(output)
///     .build(gui, |mut context, expanded| {
///         context.app::<App>().output_shown = expanded
///     })
/// # }
/// ```
#[must_use]
pub struct ExpanderBuilder {
    node: NodeBuilder,
    title: String,
    icon: Option<IconRole>,
    status: Option<NodeId>,
    expanded: bool,
}

impl ExpanderBuilder {
    /// Shows an icon before the title.
    pub fn icon(mut self, role: IconRole) -> Self {
        self.icon = Some(role);
        self
    }
    /// Shows `status` at the end of the heading, whether the content is shown or not: a label that says how it went, or
    /// a progress bar, or a button that stops it. It must be detached. A click on it expands the content too, unless it
    /// uses the click.
    pub fn status(mut self, status: impl Into<NodeId>) -> Self {
        self.status = Some(status.into());
        self
    }
    /// Sets whether the content is shown at first. The default is `false`.
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded;
        self
    }
    /// Creates the expander, which calls `on_toggled` when the user expands (`true`) or collapses it. It has shown or
    /// hidden the content by then: use the handler to keep that, for an expander that may be built again, as in a
    /// [`Feed`].
    ///
    /// # Panics
    ///
    /// Panics if the status or a child already has a parent.
    pub fn build<F>(mut self, gui: &mut Gui, on_toggled: F) -> WidgetId<Expander>
    where
        F: Fn(EventContext<Expander>, bool) + 'static,
    {
        let children = self.node.take_children();
        let expander = self
            .node
            .surface(SurfaceRole::PANEL)
            .modify_style(|style| style.direction = Direction::Column)
            .build_widget(gui, Expander { parts: None });

        let on_toggled = EventFn::new(on_toggled);
        let toggle = EventFn::new(move |mut context: EventContext<Heading>, expanded| {
            expander.set_expanded(context.gui(), expanded);
            context.executor().queue_from(expander, &on_toggled, expanded);
        });
        let title = Label::builder(&self.title).ellipsize().grow().build(gui);
        // The heading has the title as its name.
        hide_from_accessibility(gui, title);
        let space = NodeBuilder::new().build_widget(gui, ArrowSpace);
        let icon = self.icon.map(|role| {
            // Spaced from the title only, since the arrow has space around it.
            let icon = Icon::builder(role)
                .metric_style(MetricStyle::square(MetricRole::ICON_SIZE))
                .build(gui);
            NodeId::from(icon)
        });
        let named = NodeBuilder::new()
            .modify_style(|style| {
                style.grow = true;
                style.cross_align = Align::Center;
            })
            .metric_style(MetricStyle::new().gap(MetricRole::SPACING_RELATED))
            .children(icon)
            .child(title)
            .build(gui);
        let row_rect = Rc::new(Cell::default());
        let heading = NodeBuilder::new()
            .name(&self.title)
            .modify_style(|style| {
                style.grow = true;
                style.shrink = Shrink::Squeeze;
                style.cross_align = Align::Center;
            })
            .metric_style(MetricStyle {
                min_height: Some(MetricRole::CONTROL_HEIGHT),
                ..Default::default()
            })
            .child(space)
            .child(named)
            .build_widget(
                gui,
                Heading {
                    expanded: self.expanded,
                    state: ButtonState::Normal,
                    row: row_rect.clone(),
                    toggle,
                },
            );
        let row = NodeBuilder::new()
            .modify_style(|style| style.cross_align = Align::Center)
            .metric_style(MetricStyle {
                padding: Some(MetricRole::EXPANDER_HEADING_PADDING),
                gap: Some(MetricRole::SPACING_UNRELATED),
                ..Default::default()
            })
            .child(heading)
            .children(self.status)
            .build_widget(gui, HeadingRow { rect: row_rect });
        let content = NodeBuilder::new()
            .modify_style(|style| {
                style.direction = Direction::Column;
                style.grow = true;
                style.visibility = content_visibility(self.expanded);
            })
            .metric_style(
                MetricStyle::new()
                    .gap(MetricRole::SPACING_RELATED)
                    .padding(MetricRole::EXPANDER_PADDING),
            )
            .children(children)
            .build(gui);
        gui.add_child(expander, row);
        gui.add_child(expander, content);
        if let Some(expander) = gui.get_widget_mut(expander) {
            expander.parts = Some(Parts {
                heading,
                title,
                content,
            });
        }
        expander
    }
}
impl Builder for ExpanderBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
/// The children are the content the heading shows or hides.
impl ContainerBuilder for ExpanderBuilder {}
