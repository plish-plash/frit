//! Popovers: modal popups of the app's own content, which a [`PopoverButton`] opens for settings and details, and a
//! [`Command`] for an action that asks for input first ([`CommandBuilder::build_form`]).

use crate::*;

/// What ran a [`Command`], which decides where its form opens.
#[derive(Debug, Clone, Copy)]
pub(crate) enum CommandSource {
    /// This widget, such as a button built from it: the form opens below it.
    Node(NodeId),
    /// An item of a menu that was placed against this rectangle of a surface: the form opens where the menu was.
    Menu(Option<NodeId>, PhysicalRect),
    /// Its shortcut, or app code: the form opens below the focused widget's current item.
    Shortcut,
}

/// What opened a popover, and what to put back when it closes.
#[derive(Debug, Clone, Copy)]
pub(crate) enum PopoverOwner {
    Button(WidgetId<PopoverButton>),
    /// A command, whose form the popover is, with the default button from before it.
    Command(CommandId, Option<WidgetId<Button>>),
}

/// What confirming a command's form passes on.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FormConfirmed {
    /// Shows why it can't be done.
    pub error: WidgetId<Label>,
    /// What had the focus, which gets it back if it can't be done.
    pub focused: Option<NodeId>,
}

/// The container of a popover: a modal popup that closes on Escape, a press outside it, the host dismissing it, or the
/// deletion of the button that opened it.
pub(crate) struct Popover {
    /// `None` once it is closed, while it waits to be deleted.
    owner: Option<PopoverOwner>,
    close: EventFn<(), Popover>,
    /// Whether it takes the focus itself: while nothing in it can, so that assistive technology reads it.
    focusable: bool,
}

impl Widget for Popover {
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        if input.blocked {
            return InputAction::Pass;
        }
        match &input.event {
            // A press outside closes it, and is consumed: the widgets below are blocked while it is open. So pressing
            // the button that opened it closes it.
            InputKind::PointerDown { .. } => {
                if !context.area().border_rect().contains(input.pointer) {
                    context.queue(&self.close, ());
                }
                InputAction::Block
            }
            InputKind::Key(key) if key.is_first_press(Key::Escape) => {
                context.queue(&self.close, ());
                InputAction::Block
            }
            _ => InputAction::Pass,
        }
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn dismissed(&mut self, context: &mut FocusContext) {
        context.queue(&self.close, ());
    }
    fn focusable(&self) -> bool {
        self.focusable
    }
    fn focus_role(&self) -> VisualRole {
        VisualRole::FOCUS_SQUARE
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(accessibility::accesskit::Role::Dialog);
        node.set_modal();
    }
}

impl Gui {
    /// Shows `children` in a popover named `name`, placed against what `source` says. The focus moves to the first
    /// focusable widget in it, whose text is selected if it is a single-line text field, or to the popover itself.
    pub(crate) fn open_popover(
        &mut self,
        name: &str,
        children: Vec<NodeId>,
        owner: PopoverOwner,
        source: CommandSource,
    ) -> WidgetId<Popover> {
        let close = EventFn::new(|mut context: EventContext<Popover>, ()| {
            let popover = context.widget();
            context.gui().close_popover(popover);
        });
        let popover = NodeBuilder::new()
            .modify_style(|style| style.direction = Direction::Column)
            .metric_style(
                MetricStyle::new()
                    .padding(MetricRole::PANEL_PADDING)
                    .gap(MetricRole::SPACING_UNRELATED),
            )
            .surface(SurfaceRole::POPUP)
            .name(name)
            .children(children)
            .build_widget(
                self,
                Popover {
                    owner: Some(owner),
                    close,
                    focusable: false,
                },
            );
        let node = popover.into();
        match source {
            CommandSource::Node(below) => self.add_popup(node, PopupAnchor::Below(below), true),
            CommandSource::Menu(surface, rect) => self.add_popup_below(node, surface, rect, true),
            CommandSource::Shortcut => {
                if let Some((surface, rect)) = self.focused().and_then(|focused| self.reveal_anchor(focused)) {
                    self.add_popup_below(node, surface, rect, true);
                } else if let PopoverOwner::Command(command, _) = owner
                    && let Some(control) = self.shown_control(command)
                {
                    self.add_popup(node, PopupAnchor::Below(control), true);
                }
            }
        }
        if self.popup_index(node).is_none() {
            // Nothing to place it against is shown.
            self.add_popup_centered(node);
        }
        match self.focused().filter(|focused| self.is_inside(*focused, node)) {
            Some(focused) => self.select_field_text(focused),
            None => {
                if let Some(popover) = self.get_widget_mut(popover) {
                    popover.focusable = true;
                }
                self.set_focus(node);
            }
        }
        popover
    }
    /// Closes `popover`, unless it is closed already, and tells what opened it. It is deleted once what was typed in it
    /// is committed.
    pub(crate) fn close_popover(&mut self, popover: WidgetId<Popover>) {
        let Some(owner) = self.get_widget_mut(popover).and_then(|popover| popover.owner.take()) else {
            return;
        };
        self.remove_popup(popover);
        match owner {
            PopoverOwner::Button(button) => {
                if let Some(button) = self.get_widget_mut(button) {
                    button.popover = None;
                }
            }
            PopoverOwner::Command(command, prev_default) => {
                if let Some(command) = self.commands.get_mut(command) {
                    command.popover = None;
                }
                let prev_default = prev_default.filter(|button| self.nodes.contains_key((*button).into()));
                self.set_default_button(prev_default);
            }
        }
        self.delete_after_events(popover);
    }
    /// Closes every open popover, before a dialog or file dialog is shown: those may be windows of their own, under
    /// which a popup can't keep its grab.
    pub(crate) fn close_popovers(&mut self) {
        let open: Vec<NodeId> = self.popups.iter().rev().map(|popup| popup.node).collect();
        for node in open {
            let is_popover = self
                .nodes
                .get(node)
                .and_then(|node| node.widget.as_ref())
                .is_some_and(|widget| widget.as_any().is::<Popover>());
            if is_popover {
                self.close_popover(WidgetId(node, std::marker::PhantomData));
            }
        }
    }
    /// Selects the text of `node` if it is a single-line text field, so that typing replaces it, unless the app chose
    /// what is selected.
    fn select_field_text(&mut self, node: NodeId) {
        let widget = self.nodes.get_mut(node).and_then(|node| node.widget.as_mut());
        let Some(widget) = widget.map(|widget| widget.as_any_mut()) else {
            return;
        };
        if let Some(field) = widget.downcast_mut::<TextField>() {
            field.select_line();
        } else if let Some(field) = widget.downcast_mut::<TextField<Password>>() {
            field.select_line();
        }
    }

    /// Opens the form of `command`, with `content` above the button that confirms it, which calls `on_confirm`.
    pub(crate) fn open_command_form(
        &mut self,
        command: CommandId,
        content: NodeId,
        source: CommandSource,
        on_confirm: EventFn<FormConfirmed>,
    ) {
        let Some(name) = command.name(self).map(str::to_string) else {
            self.delete(content);
            return;
        };
        let role = command.role(self);
        // What went wrong when the user confirmed.
        let error = Label::builder("")
            .visibility(Visibility::Collapsed)
            .max_width(Dialog::MAX_WIDTH)
            .build(self);
        if let Some(error) = self.get_widget_mut(error) {
            error.alert = true;
        }
        let mut confirm = Button::builder(&name).align_self(Align::End);
        if let Some(role) = role {
            confirm = confirm.role(role);
        }
        let confirm = confirm.build(self, move |mut context| {
            // Moving the focus to the button commits what is typed in a spin box, before the form is read.
            let button = context.widget();
            let gui = context.gui();
            let focused = gui.focused();
            gui.set_focus(button);
            gui.deferred.queue(&on_confirm, FormConfirmed { error, focused });
        });
        let prev_default = self.default_button();
        let popover = self.open_popover(
            &name,
            vec![content, error.into(), confirm.into()],
            PopoverOwner::Command(command, prev_default),
            source,
        );
        self.set_default_button((!role.is_some_and(CommandRole::is_destructive)).then_some(confirm));
        if let Some(command) = self.commands.get_mut(command) {
            command.popover = Some(popover);
        }
    }
}
