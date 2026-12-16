use crate::*;

/// The container of a menu shown as a modal popup: a dropdown's options, or a split button's commands. It closes the
/// menu on a click outside it, Escape or the host dismissing it, and moves the focus between the items with the arrow
/// keys.
pub(crate) struct PopupMenu {
    close: EventFn<(), PopupMenu>,
    move_focus: EventFn<bool, PopupMenu>,
}

impl PopupMenu {
    /// A menu that raises `close` when it should close.
    pub(crate) fn new(close: EventFn<(), PopupMenu>) -> Self {
        PopupMenu {
            close,
            move_focus: EventFn::new(|mut context, forward| context.gui().move_focus(forward)),
        }
    }
    /// Creates a menu with an item for each of `commands`, which raises `close` when it should close, including after
    /// an item runs its command. Each item shows its command's icon, name and shortcut, and is enabled with it. If any
    /// command has an icon, the items without one leave its space, so that the names line up.
    pub(crate) fn build_for_commands(
        gui: &mut Gui,
        commands: &[CommandId],
        close: EventFn<(), PopupMenu>,
    ) -> WidgetId<PopupMenu> {
        let reserve_icon = commands.iter().any(|command| command.icon(gui).is_some());
        let menu = NodeBuilder::new()
            .surface(SurfaceRole::POPUP)
            .modify_style(|style| style.direction = Direction::Column)
            .build_widget(gui, PopupMenu::new(close.clone()));
        for command in commands {
            let close = close.clone();
            let item =
                Button::command_builder(*command).build_menu_item(gui, menu.into(), reserve_icon, move |executor| {
                    // The menu closes before the command runs, so the command can open a popup of its own.
                    executor.queue_from(menu, &close, ());
                });
            gui.add_child(menu, item);
        }
        menu
    }
}

impl Widget for PopupMenu {
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let area = context.area();
        if input.blocked {
            return InputAction::Pass;
        }
        match &input.event {
            // A press outside the menu closes it, and is consumed: the widgets below are blocked while it is open.
            InputKind::PointerDown { .. } => {
                if !area.background_rect.contains(input.pointer) {
                    context.queue(&self.close, ());
                }
                InputAction::Block
            }
            InputKind::Key(key) if key.is_first_press(Key::Escape) => {
                context.queue(&self.close, ());
                InputAction::Block
            }
            InputKind::Key(key) if key.is_press(Key::ArrowDown) || key.is_press(Key::ArrowUp) => {
                context.queue(&self.move_focus, key.key == Key::ArrowDown);
                InputAction::Block
            }
            _ => InputAction::Pass,
        }
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn dismissed(&mut self, context: &mut FocusContext) {
        context.queue(&self.close, ());
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(accessibility::accesskit::Role::Menu);
    }
}
