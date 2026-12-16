use crate::*;

/// A button for a [`Command`], joined to an arrow that lists variations of it: Save, with Save As and Export in its
/// list (DESIGN.md, principle 12).
///
/// It looks like a segmented control of two segments: the command's button, showing its icon and name (or its icon
/// alone, if the command is [`icon_only`](CommandBuilder::icon_only)), and an arrow
/// like a dropdown's, which opens a menu of the variations. The button is enabled with its command, and the arrow while
/// any variation is; each menu item is enabled with its command, and shows its command's shortcut. A split button is
/// for variations of one action, not a category of unrelated ones.
///
/// Besides on its own, it goes in an [`ActionBar`] ([`ActionBarBuilder::split`], or [`ActionBarItem::split`] in a
/// list's selection action bar).
///
/// The button and the arrow are separate stops for Tab. Assistive technology sees a group of the two, the arrow named
/// after the command and saying that it opens a menu. Create one with [`SplitButton::builder`].
pub struct SplitButton {
    /// Its command, then the variations.
    commands: Vec<CommandId>,
}

impl SplitButton {
    /// A builder for a split button that runs `command` when its button is clicked, with no variations until
    /// [`variation`](SplitButtonBuilder::variation) adds them.
    pub fn builder(command: CommandId) -> SplitButtonBuilder {
        SplitButtonBuilder {
            node: NodeBuilder::new(),
            command,
            variations: Vec::new(),
        }
    }
}

impl Widget for SplitButton {
    fn when_dropped(&self) -> WhenDropped {
        WhenDropped::Commands(self.commands.clone())
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(accessibility::accesskit::Role::Group);
    }
}

/// Builds a [`SplitButton`]. Create one with [`SplitButton::builder`].
///
/// The builder's style is the split button's. The button and the arrow are joined, so the style's direction, cross
/// alignment and gap are replaced.
///
/// ```no_run
/// # use silica_gui::*;
/// # fn example(gui: &mut Gui, save: CommandId, save_as: CommandId, export: CommandId) {
/// SplitButton::builder(save)
///     .variation(save_as)
///     .variation(export)
///     .build(gui);
/// # }
/// ```
#[must_use]
pub struct SplitButtonBuilder {
    node: NodeBuilder,
    command: CommandId,
    variations: Vec<CommandId>,
}

impl SplitButtonBuilder {
    /// Adds `command` to the arrow's menu, after the ones added before.
    pub fn variation(mut self, command: CommandId) -> Self {
        self.variations.push(command);
        self
    }
    /// Adds each of `commands` to the arrow's menu, in order.
    pub fn variations(mut self, commands: impl IntoIterator<Item = CommandId>) -> Self {
        self.variations.extend(commands);
        self
    }
    /// Creates the split button.
    ///
    /// # Panics
    ///
    /// Panics if it has no variations, since it would be a button with an arrow that does nothing (use
    /// [`Button::command_builder`]), or if a command isn't in `gui`, because it was created in another one.
    pub fn build(self, gui: &mut Gui) -> WidgetId<SplitButton> {
        assert!(
            !self.variations.is_empty(),
            "a split button needs variations; without them, use a button"
        );
        let name = self
            .command
            .name(gui)
            .expect("a split button's command was created in the same `Gui`")
            .to_string();
        let commands = std::iter::once(self.command)
            .chain(self.variations.iter().copied())
            .collect();
        let split = self
            .node
            .modify_style(|style| {
                style.direction = Direction::Row;
                style.cross_align = Align::Stretch;
            })
            .build_widget(gui, SplitButton { commands });
        let button = Button::command_builder(self.command)
            .segment(Sides {
                right: true,
                ..Sides::NONE
            })
            .build(gui);
        // The arrow, a square like a dropdown's.
        let icon = NodeBuilder::new()
            .metric_style(MetricStyle::square(MetricRole::CONTROL_HEIGHT))
            .build_widget(gui, ThemeIcon(VisualRole::ARROW_DOWN));
        let show = EventFn::new(move |mut context: EventContext<SplitArrow>, ()| {
            let arrow = context.widget();
            arrow.show_menu(context.gui(), split);
        });
        let arrow = NodeBuilder::new()
            .style(Button::style())
            .name(&format!("More options for {name}"))
            .child(icon)
            .build_widget(
                gui,
                SplitArrow {
                    state: ButtonState::Normal,
                    role: self
                        .command
                        .role(gui)
                        .map_or(VisualRole::BUTTON_SEGMENT, CommandRole::visual),
                    show,
                    variations: self.variations.clone(),
                    menu: None,
                },
            );
        // The arrow is enabled while any variation is, so that it never opens a menu of nothing to do.
        for variation in &self.variations {
            variation.add_control(gui, arrow);
        }
        gui.add_child(split, button);
        gui.add_child(split, arrow);
        split
    }
}

impl Builder for SplitButtonBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}

/// A split button's arrow, which opens a menu of the variations below the split button.
pub(crate) struct SplitArrow {
    state: ButtonState,
    /// What it is drawn as: the main button's command role, like the main button, or a segment.
    role: VisualRole,
    /// Opens the menu.
    show: EventFn<(), SplitArrow>,
    variations: Vec<CommandId>,
    /// The menu, while it is open.
    menu: Option<NodeId>,
}

impl SplitArrow {
    /// The visual role the arrow is drawn with.
    #[cfg(test)]
    pub(crate) fn visual_role(&self) -> VisualRole {
        self.role
    }
    /// The sides where the arrow is joined to the button: its left.
    const JOINED: Sides = Sides {
        left: true,
        ..Sides::NONE
    };
}

impl Widget for SplitArrow {
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let area = context.area();
        let state_input = self.state.handle_input(input, area.content_rect);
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
            context.area().content_rect,
            Self::JOINED,
            context.theme(),
            context.scale(),
        );
        // It keeps its normal look while the menu is open: the menu shows that it is.
        let state = VisualState::new(self.state.into(), false);
        let foreground = context.draw_visual_joined(self.role, state, rect, Self::JOINED);
        context.set_foreground(foreground);
    }
    fn focusable(&self) -> bool {
        true
    }
    fn focus_rect(&self, area: &Area, theme: &Theme) -> PhysicalRect {
        segment_rect(area.border_rect(), Self::JOINED, theme, area.scale)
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

impl WidgetId<SplitArrow> {
    /// Opens the menu of the variations below `split`, the arrow's split button, unless it is open.
    fn show_menu(&self, gui: &mut Gui, split: WidgetId<SplitButton>) {
        let arrow = *self;
        // An earlier handler may have deleted the split button.
        let Some(variations) = gui
            .get_widget(arrow)
            .filter(|arrow| arrow.menu.is_none())
            .map(|arrow| arrow.variations.clone())
        else {
            return;
        };
        let close = EventFn::new(move |mut context: EventContext<PopupMenu>, ()| {
            let menu = context.widget();
            let gui = context.gui();
            if let Some(arrow) = gui.get_widget_mut(arrow) {
                arrow.menu = None;
            }
            gui.remove_popup(menu);
            gui.delete(menu);
        });
        let menu = PopupMenu::build_for_commands(gui, &variations, close);
        gui.add_popup(menu, PopupAnchor::Below(split.into()), true);
        if let Some(arrow) = gui.get_widget_mut(arrow) {
            arrow.menu = Some(menu.into());
        }
    }
}
