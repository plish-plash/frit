use super::button::segment_rect;
use crate::*;

/// A "…" button that its row shows only while it is too narrow for its other children and drops some of them, and that
/// lists those in a menu.
///
/// Add it to a row whose children may be dropped ([`Shrink::Drop`], [`Shrink::SqueezeOrDrop`]), usually as the last
/// one: a desktop panel's window buttons, for example. The row makes room for it first when it drops something
/// ([`Shrink::DropIndicator`], which [`build`](MoreButtonBuilder::build) sets). An [`ActionBar`] and [`Breadcrumbs`]
/// have one of their own.
///
/// The menu lists what the row doesn't show when it opens, in the row's order, and choosing an item does what
/// activating the widget does. Each widget says what it is there ([`Widget::when_dropped`]):
///
/// - a button (but not a check box), or a [`PopoverButton`]: an item with its accessible name;
/// - a command's button: an item with the command's icon, name and shortcut, as in other menus;
/// - a [`SplitButton`]: an item for its command and each of its variations.
///
/// Settings, such as check boxes and dropdowns, aren't listed, since menus hold actions: don't let such a row drop
/// them. A widget that is disabled is listed disabled.
///
/// While a widget is dropped, popups that would open below it open below the "…" button, such as its popover or its
/// command's form, and if it had the focus, the "…" button takes it.
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui, windows: Vec<String>) {
/// let row = Gui::row().gap(MetricRole::SPACING_RELATED).build(gui);
/// for title in windows {
///     Button::builder(&title)
///         .shrink(Shrink::SqueezeOrDrop(0))
///         .parent(row)
///         .build(gui, |_| {});
/// }
/// MoreButton::builder("More windows").parent(row).build(gui);
/// # }
/// ```
pub struct MoreButton {
    state: ButtonState,
    /// The sides where it is joined to its neighbors, in breadcrumbs.
    joined: Sides,
    /// Opens the menu.
    show: EventFn<(), MoreButton>,
    /// The menu, while it is open.
    menu: Option<NodeId>,
}

impl MoreButton {
    /// A builder for a "…" button named `name`, which is what assistive technology reads for it, and its tooltip
    /// unless it is given another: "More windows", for example.
    pub fn builder(name: &str) -> MoreButtonBuilder {
        MoreButtonBuilder {
            node: NodeBuilder::new()
                .style(Button::style())
                .metric_style(MetricStyle::square(MetricRole::CONTROL_HEIGHT))
                .name(name),
            name: name.to_string(),
            joined: Sides::NONE,
        }
    }
    /// What it is drawn as: a button, or joined to its neighbors, a segment.
    fn role(&self) -> VisualRole {
        if self.joined == Sides::NONE {
            VisualRole::BUTTON
        } else {
            VisualRole::BUTTON_SEGMENT
        }
    }
}

/// Builds a [`MoreButton`]. Create one with [`MoreButton::builder`].
#[must_use]
pub struct MoreButtonBuilder {
    node: NodeBuilder,
    name: String,
    joined: Sides,
}

impl MoreButtonBuilder {
    /// Joins the button to its neighbors on the `joined` sides, drawn as [`VisualRole::BUTTON_SEGMENT`], for
    /// breadcrumbs.
    pub(crate) fn joined(mut self, joined: Sides) -> Self {
        self.joined = joined;
        self
    }
    /// Creates the button. Its row decides when it is shown: any [`shrink`](Builder::shrink) given to the builder is
    /// replaced.
    pub fn build(self, gui: &mut Gui) -> WidgetId<MoreButton> {
        let label = Button::label_builder("…").align(TextAlign::Center).build(gui);
        let show = EventFn::new(|mut context: EventContext<MoreButton>, ()| {
            let button = context.widget();
            // An earlier handler may have deleted the button, or opened the menu.
            let gui = context.gui();
            if gui.get_widget(button).is_none_or(|button| button.menu.is_some()) {
                return;
            }
            let splits: Vec<WidgetId<SplitButton>> = (gui.dropped_beside(button.into()).into_iter())
                .filter_map(|(node, _)| gui.widget_id(node))
                .collect();
            for split in splits {
                split.update_variations(&mut context.without_widget());
            }
            button.show_menu(context.gui());
        });
        let button = self
            .node
            .modify_style(|style| style.shrink = Shrink::DropIndicator)
            .child(label)
            .build_widget(
                gui,
                MoreButton {
                    state: ButtonState::Normal,
                    joined: self.joined,
                    show,
                    menu: None,
                },
            );
        if gui.tooltip(button).is_none() {
            gui.set_tooltip(button, Some(&self.name));
        }
        button
    }
}

impl Builder for MoreButtonBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}

impl Widget for MoreButton {
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let state_input = self.state.handle_input(input, context.area().border_rect());
        if state_input.changed {
            context.request_redraw();
        }
        if state_input.clicked {
            context.queue(&self.show, ());
        }
        state_input.action
    }
    fn draw(&mut self, context: &mut DrawContext) {
        let rect = segment_rect(
            context.area().border_rect(),
            self.joined,
            context.theme(),
            context.scale(),
        );
        // It keeps its normal look while the menu is open: the menu shows that it is.
        let state = VisualState::new(self.state.into(), false);
        let foreground = context.draw_visual_joined(self.role(), state, rect, self.joined);
        context.set_foreground(foreground);
    }
    fn focusable(&self) -> bool {
        true
    }
    fn focus_rect(&self, area: &Area, theme: &Theme) -> PhysicalRect {
        segment_rect(area.border_rect(), self.joined, theme, area.scale)
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        use accessibility::accesskit::{Action, HasPopup, Role};
        node.set_role(Role::Button);
        node.set_has_popup(HasPopup::Menu);
        node.set_expanded(self.menu.is_some());
        node.add_action(Action::Click);
        node.add_action(Action::Expand);
    }
    fn accessibility_action(
        &mut self,
        request: &accessibility::accesskit::ActionRequest,
        context: &mut InputContext,
    ) -> bool {
        use accessibility::accesskit::Action;
        let opens = matches!(request.action, Action::Click | Action::Expand);
        if opens && self.menu.is_none() {
            context.queue(&self.show, ());
            true
        } else {
            false
        }
    }
}

impl WidgetId<MoreButton> {
    /// Opens the menu of what the row dropped, unless there is nothing to list.
    fn show_menu(&self, gui: &mut Gui) {
        let button = *self;
        let dropped = gui.dropped_beside(button.into());
        if dropped.is_empty() {
            return;
        }
        let close = EventFn::new(move |mut context: EventContext<PopupMenu>, ()| {
            let menu = context.widget();
            let gui = context.gui();
            if let Some(button) = gui.get_widget_mut(button) {
                button.menu = None;
            }
            gui.remove_popup(menu);
            gui.delete(menu);
        });
        let menu = PopupMenu::build_for_dropped(gui, dropped, close);
        gui.add_popup(menu, PopupAnchor::Below(button.into()), true);
        if let Some(button) = gui.get_widget_mut(button) {
            button.menu = Some(menu.into());
        }
    }
}
