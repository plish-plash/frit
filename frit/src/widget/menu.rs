use euclid::BoolVector2D;

use super::scroll::{Viewport, ViewportKind};
use crate::*;

/// The container of a menu shown as a modal popup: a dropdown's options, a split button's commands, or what a row
/// dropped. It closes the menu on a click outside it, Escape or the host dismissing it, and moves the focus between the
/// items with the arrow keys. A menu taller than the space for it scrolls.
pub(crate) struct PopupMenu {
    /// The viewport the items are in.
    items: NodeId,
    close: EventFn<(), PopupMenu>,
    move_focus: EventFn<bool, PopupMenu>,
}

impl PopupMenu {
    /// Creates a menu with an item for each of `commands`, which raises `close` when it should close, including after
    /// an item runs its command. Each item shows its command's icon, name and shortcut, and is enabled with it. If any
    /// command has an icon, the items without one leave its space, so that the names line up.
    pub(crate) fn build_for_commands(
        gui: &mut Gui,
        commands: &[CommandId],
        close: EventFn<(), PopupMenu>,
    ) -> WidgetId<PopupMenu> {
        let reserve_icon = commands.iter().any(|command| command.icon(gui).is_some());
        let menu = Self::build(gui, &close);
        for command in commands {
            Self::add_command(gui, menu, *command, reserve_icon, &close);
        }
        menu
    }
    /// Creates a menu of what a row dropped ([`Gui::dropped_beside`]), for a [`MoreButton`], which raises `close`
    /// when it should close, including before an item does what it is for.
    pub(crate) fn build_for_dropped(
        gui: &mut Gui,
        dropped: Vec<(NodeId, WhenDropped)>,
        close: EventFn<(), PopupMenu>,
    ) -> WidgetId<PopupMenu> {
        let reserve_icon = dropped.iter().any(|(_, when_dropped)| match when_dropped {
            WhenDropped::Commands(commands) => commands.iter().any(|command| command.icon(gui).is_some()),
            _ => false,
        });
        let menu = Self::build(gui, &close);
        for (node, when_dropped) in dropped {
            match when_dropped {
                WhenDropped::Commands(commands) => {
                    for command in commands {
                        Self::add_command(gui, menu, command, reserve_icon, &close);
                    }
                }
                WhenDropped::Activate => {
                    let name = gui.name_or_text(node);
                    let close = close.clone();
                    let item = Button::menu_item_builder(&name)
                        .enabled(gui.is_enabled(node))
                        .max_width(Dialog::MAX_WIDTH)
                        .build(gui, reserve_icon, move |mut context| {
                            // The menu closes first, so that what the widget does can open a popup of its own.
                            context.executor().queue_from(menu, &close, ());
                            context.executor().queue_activation(node);
                        });
                    menu.add_item(gui, item);
                }
                WhenDropped::Unlisted => {}
            }
        }
        menu
    }
    /// Creates a menu without items, which raises `close` when it should close. Add them with
    /// [`add_item`](WidgetId::add_item).
    pub(crate) fn build(gui: &mut Gui, close: &EventFn<(), PopupMenu>) -> WidgetId<PopupMenu> {
        // As high as its items, if there is space for that.
        let vertical = BoolVector2D { x: false, y: true };
        let (parts, _) = Viewport::build(gui, ViewportKind::Menu, vertical, vertical, Vec::new());
        let items = parts[0];
        NodeBuilder::new()
            .surface(SurfaceRole::POPUP)
            .modify_style(|style| style.layout = Layout::Scroll)
            .children(parts)
            .build_widget(
                gui,
                PopupMenu {
                    items,
                    close: close.clone(),
                    move_focus: EventFn::new(|mut context, forward| context.gui().move_focus(forward)),
                },
            )
    }
    /// Adds an item for `command` to `menu`.
    fn add_command(
        gui: &mut Gui,
        menu: WidgetId<PopupMenu>,
        command: CommandId,
        reserve_icon: bool,
        close: &EventFn<(), PopupMenu>,
    ) {
        let close = close.clone();
        let item = Button::command_builder(command).build_menu_item(gui, menu.into(), reserve_icon, move |executor| {
            // The menu closes before the command runs, so the command can open a popup of its own.
            executor.queue_from(menu, &close, ());
        });
        menu.add_item(gui, item);
    }
}

impl WidgetId<PopupMenu> {
    /// Adds `item` at the end of the menu.
    pub(crate) fn add_item(&self, gui: &mut Gui, item: impl Into<NodeId>) {
        if let Some(items) = gui.get_widget(*self).map(|menu| menu.items) {
            gui.add_child(items, item);
        }
    }
    /// The menu's items, in order.
    pub(crate) fn items(&self, gui: &Gui) -> Vec<NodeId> {
        let menu = gui.get_widget(*self);
        menu.map_or_else(Vec::new, |menu| gui.children(menu.items).to_vec())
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
