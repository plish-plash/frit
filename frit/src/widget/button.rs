use std::{marker::PhantomData, rc::Rc};

use crate::*;

/// What kind of control a button is: what assistive technology calls it, whether it shows a check mark when it is on,
/// and the visual role it is drawn with unless it is given another. Chosen by the function that creates the builder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ButtonKind {
    /// A push button, drawn as [`VisualRole::BUTTON`].
    Button,
    /// A check box, which draws [`VisualRole::CHECKMARK`] when it is on, drawn as [`VisualRole::BUTTON_CHECKBOX`].
    CheckBox,
    /// A tab in a [`TabView`], drawn as [`VisualRole::BUTTON_TAB`]. Toggled on, it is the active tab.
    Tab,
    /// A segment of a [`SegmentedControl`], drawn as [`VisualRole::BUTTON_SEGMENT`], joined to its neighbors.
    /// Toggled on, it is selected.
    Segment,
    /// An item in a menu, drawn as [`VisualRole::BUTTON_FLAT`].
    MenuItem,
    /// One of a spin box's up and down buttons, drawn as [`VisualRole::BUTTON_FLAT_STEPPER`]. It isn't focusable, and
    /// it is hidden from assistive technology: the spin box handles the keys and actions that step its value.
    Stepper,
    /// A button on a window's title bar, drawn as [`VisualRole::BUTTON_TITLEBAR`]. It isn't focusable: the desktop's
    /// own keys close and maximize windows.
    WindowControl,
}

impl ButtonKind {
    /// The visual role a button of this kind is drawn with, unless it is given another.
    fn default_role(self) -> VisualRole {
        match self {
            ButtonKind::Button => VisualRole::BUTTON,
            ButtonKind::CheckBox => VisualRole::BUTTON_CHECKBOX,
            ButtonKind::Tab => VisualRole::BUTTON_TAB,
            ButtonKind::MenuItem => VisualRole::BUTTON_FLAT,
            ButtonKind::Stepper => VisualRole::BUTTON_FLAT_STEPPER,
            ButtonKind::Segment => VisualRole::BUTTON_SEGMENT,
            ButtonKind::WindowControl => VisualRole::BUTTON_TITLEBAR,
        }
    }
}

/// The interaction state of a button-like widget, used to choose how the theme draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonState {
    /// The pointer is elsewhere.
    Normal,
    /// The pointer is over the button.
    Hover,
    /// The button is being pressed, by the pointer or by Space.
    Press,
}

/// The result of [`ButtonState::handle_input`].
pub struct ButtonStateInput {
    /// What to return from [`Widget::input`].
    pub action: InputAction,
    /// The state changed, so the widget should request a redraw.
    pub changed: bool,
    /// The button was activated by this event.
    pub clicked: bool,
}

impl From<ButtonState> for Interaction {
    fn from(state: ButtonState) -> Self {
        match state {
            ButtonState::Normal => Interaction::Normal,
            ButtonState::Hover => Interaction::Hover,
            ButtonState::Press => Interaction::Press,
        }
    }
}

impl ButtonState {
    /// Updates the state for an input event, for widgets that behave like a button.
    ///
    /// The pointer is over the widget if it is inside `rect` and the event isn't blocked. Pressing the primary button
    /// over the widget presses it and captures the pointer. Releasing the button activates the widget if the pointer
    /// is still over it; dragging off first cancels the click.
    ///
    /// From the keyboard, a focused widget is pressed by Space and activated when it is released, and activated at once
    /// by Enter. These keys are consumed. (Shortcuts belong to [`Command`]s, not to widgets.)
    ///
    /// A disabled widget needs no code of its own: `Gui` gives it only blocked pointer events, which return it to
    /// [`Normal`](ButtonState::Normal), and draws it disabled (see [`Gui::set_enabled`]).
    pub fn handle_input(&mut self, input: &GuiInput, rect: PhysicalRect) -> ButtonStateInput {
        let pointer_over = input.pointer_over(rect);
        let pointer_action = if input.event.is_pointer() && (pointer_over || input.captured) {
            InputAction::Block
        } else {
            InputAction::Pass
        };
        if matches!(input.event, InputKind::Text(_)) {
            // Text, such as the space that Space types, doesn't change anything.
            return ButtonStateInput {
                action: InputAction::Pass,
                changed: false,
                clicked: false,
            };
        }
        let hover = if pointer_over {
            ButtonState::Hover
        } else {
            ButtonState::Normal
        };
        if let Some(key) = input.event.key() {
            let key = *key;
            let focused = input.focused;
            let (state, clicked) = if focused && key.is_first_press(Key::Enter) {
                (ButtonState::Press, true)
            } else if focused && key.is_press(Key::Space) {
                (ButtonState::Press, false)
            } else if focused && key.key == Key::Space && !key.pressed && *self == ButtonState::Press {
                (ButtonState::Normal, true)
            } else if *self == ButtonState::Press && !input.captured {
                // Any other key releases a press made by a key.
                (ButtonState::Normal, false)
            } else {
                // Other keys don't change hover.
                return ButtonStateInput {
                    action: InputAction::Pass,
                    changed: false,
                    clicked: false,
                };
            };
            let changed = *self != state;
            *self = state;
            let consumed = state == ButtonState::Press || clicked;
            return ButtonStateInput {
                action: if consumed {
                    InputAction::Block
                } else {
                    InputAction::Pass
                },
                changed,
                clicked,
            };
        }
        let action = pointer_action;
        let (state, clicked) = if input.captured {
            if input.event.is_primary_up() {
                (hover, pointer_over)
            } else if pointer_over {
                (ButtonState::Press, false)
            } else {
                (ButtonState::Normal, false)
            }
        } else if pointer_over && input.event.is_primary_down() {
            (ButtonState::Press, false)
        } else {
            (hover, false)
        };
        let changed = *self != state;
        *self = state;
        ButtonStateInput {
            action,
            changed,
            clicked,
        }
    }
}

#[derive(Clone)]
enum ButtonEvent<K> {
    Normal(EventFn<(), Button<K>>),
    Toggle(EventFn<bool, Button<K>>),
    Exclusive(Rc<ExclusiveGroup<K>>),
    Command(CommandId),
}

/// Builds a [`Button`]. Create one with the function on [`Button`] for the kind of button:
///
/// | Function | Builds | Then |
/// |---|---|---|
/// | [`Button::builder`] | a push button | `build(gui, on_clicked)` |
/// | [`Button::checkbox_builder`] | a check box | `build(gui, on_toggled)` |
/// | [`Button::content_builder`] | a button whose content is its children | `build(gui, on_clicked)` |
/// | [`Button::icon_builder`] | an icon-only button | `build(gui, on_clicked)` |
/// | [`Button::command_builder`] | a push button that runs a [`Command`] | `build(gui)` |
///
/// Something that is on or off is a check box. For one of several choices, or for several related on/off settings
/// shown together, use a [`SegmentedControl`]; for a choice from a long list, a [`DropdownButton`].
///
/// The type parameter is the kind of button, so each kind has only the methods that make sense for it. Everything a
/// button needs is a parameter: its label or accessible name, which assistive technology reads, is a parameter of the
/// function that creates the builder, and its handler a parameter of `build`.
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui) -> WidgetId<Button> {
/// Button::builder("Quit").build(gui, |mut context| {
///     context.gui().request_exit();
/// })
/// # }
/// ```
///
/// Push buttons are gray. A command button takes the color of its command's [`CommandRole`], if it has one, such as
/// red for [`CommandRole::DELETE`], and the default button ([`Gui::set_default_button`]) is drawn as
/// [`VisualRole::BUTTON_DEFAULT`].
///
/// Only a content button has children. A labeled button's only content is its label:
///
/// ```compile_fail,E0599
/// # use frit::*;
/// # fn example(gui: &mut Gui, icon: NodeId) {
/// Button::builder("Close").child(icon).build(gui, |_| {});
/// # }
/// ```
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui, icon: NodeId) {
/// Button::content_builder("Close")
///     .child(icon)
///     .build(gui, |_| {});
/// # }
/// ```
///
/// Buttons are at least [`MetricRole::BUTTON_MIN_WIDTH`] by [`MetricRole::CONTROL_HEIGHT`] (a check box's box is
/// [`MetricRole::CONTROL_HEIGHT`] square, with its label [`MetricRole::SPACING_RELATED`] after it), set by their
/// [`MetricStyle`], and their content is centered vertically.
#[must_use]
pub struct ButtonBuilder<K> {
    node: NodeBuilder,
    kind: ButtonKind,
    /// The text of the label, created by `build`. A content button has none.
    label: Option<String>,
    /// The name of a button without a label, set on its node.
    name: Option<String>,
    /// The sides where a segment is joined to its neighbors.
    joined: Sides,
    /// The role of a command button's command.
    role: Option<CommandRole>,
    toggled: bool,
    /// The command a command button runs, whose name, icon and shortcut it takes when it is built.
    command: Option<CommandId>,
    /// Whether a command button shows its command's icon alone, if it has one, whatever the command prefers.
    icon_only: bool,
    /// An icon before the label, or the whole content of an icon-only button. Created by `build`.
    icon: Option<IconRole>,
    /// A content button's children, put in a padded row inside it by `build`.
    content: Vec<NodeId>,
    button_kind: PhantomData<K>,
}

/// A [`ButtonBuilder`] for a push button, which calls its handler each time it is activated.
pub struct PushButton;
/// A [`ButtonBuilder`] for a check box: a square box that shows a check mark when on, with its label after it.
pub struct CheckBox;
/// A [`ButtonBuilder`] for a button whose content is its children, such as an icon, instead of a label, or for an
/// icon-only button. Its handle is a `Button<ContentButton>`, which can be [selected](WidgetId::set_selected) when the
/// button stands for an object.
pub struct ContentButton;
/// A [`ButtonBuilder`] for a push button that runs a [`Command`], showing its name and icon.
pub struct CommandButton;
/// A [`ButtonBuilder`] for a tab, which only a tab view creates.
pub(crate) struct Tab;
/// A [`ButtonBuilder`] for a menu item, which only a menu creates.
pub(crate) struct MenuItem;
/// A [`ButtonBuilder`] for a segment, which only a segmented control creates.
pub(crate) struct Segment;
/// A [`ButtonBuilder`] for a spin box's up or down button, which only a spin box creates.
pub(crate) struct Stepper;
/// A [`ButtonBuilder`] for a button on a window's title bar, which only a title bar creates.
pub(crate) struct WindowControl;

impl<K> ButtonBuilder<K> {
    fn new(kind: ButtonKind, label: Option<&str>, name: Option<&str>) -> Self {
        let metric_style = match kind {
            // The box and its label belong together.
            ButtonKind::CheckBox => MetricStyle {
                min_height: Some(MetricRole::CONTROL_HEIGHT),
                ..MetricStyle::new().gap(MetricRole::SPACING_RELATED)
            },
            ButtonKind::Stepper => MetricStyle {
                min_width: Some(MetricRole::SPIN_BUTTON_WIDTH),
                ..Default::default()
            },
            ButtonKind::WindowControl => MetricStyle::square(MetricRole::TITLEBAR_BUTTON_SIZE),
            _ => Button::METRIC_STYLE,
        };
        ButtonBuilder {
            node: NodeBuilder::new().style(Button::style()).metric_style(metric_style),
            kind,
            label: label.map(str::to_string),
            name: name.map(str::to_string),
            role: None,
            toggled: false,
            command: None,
            icon_only: false,
            joined: Sides::NONE,
            icon: None,
            content: Vec::new(),
            button_kind: PhantomData,
        }
    }
    /// Sets whether the button starts on. The default is `false`.
    fn set_toggled(mut self, toggled: bool) -> Self {
        self.toggled = toggled;
        self
    }
    fn finish<W: 'static>(self, gui: &mut Gui, mut button: Button<W>) -> WidgetId<Button<W>> {
        button.kind = self.kind;
        button.role = self.role.map_or(self.kind.default_role(), CommandRole::visual);
        button.destructive = self.role.is_some_and(CommandRole::is_destructive);
        button.shortcut = self.command.and_then(|command| command.shortcut(gui));
        button.joined = self.joined;
        let mut node = self.node;
        if let Some(name) = &self.name {
            node = node.name(name);
        }
        let widget = node.build_widget(gui, button);
        let icon = self.icon.map(|role| Icon::builder(role).build(gui));
        if icon.is_some() {
            // The icon, and the label after it, are centered together.
            gui.modify_style(widget, |style| style.main_align = Align::Center);
        }
        let mut shown = None;
        if self.kind == ButtonKind::CheckBox
            && let Some(text) = self.label
        {
            // The box is drawn over a square before the label, which isn't centered and doesn't grow.
            let square = NodeBuilder::new()
                .metric_style(MetricStyle::square(MetricRole::CONTROL_HEIGHT))
                .build(gui);
            let label = Label::builder(&text).build(gui);
            gui.add_child(widget, square);
            gui.add_child(widget, label);
            shown = Some(label);
        } else if let Some(text) = self.label {
            let label = Button::create_label(gui, &text);
            if let Some(icon) = icon {
                // Measured with the icon rather than after it, so it is squeezed to make room for it.
                gui.modify_style(label, |style| {
                    style.grow = false;
                    style.shrink = Shrink::Squeeze;
                });
                gui.set_metric_style(label, MetricStyle::new());
                let row = content_row(gui, vec![icon.into(), label.into()], false);
                gui.add_child(widget, row);
            } else {
                gui.add_child(widget, label);
            }
            shown = Some(label);
        } else if let Some(icon) = icon {
            gui.add_child(widget, icon);
        }
        if let Some(button) = gui.get_widget_mut(widget) {
            button.label = shown;
        }
        widget
    }
    /// Creates a button of kind `W` that calls `on_clicked` each time it is activated.
    fn build_push<W: 'static, F>(self, gui: &mut Gui, on_clicked: F) -> WidgetId<Button<W>>
    where
        F: Fn(EventContext<Button<W>>) + 'static,
    {
        let event = ButtonEvent::Normal(EventFn::new(move |context, ()| on_clicked(context)));
        // Only a content button starts on: selected.
        let selected = self.toggled;
        self.finish(gui, Button::new(event, selected))
    }
    /// Creates a button of kind `W` that turns on or off each time it is activated, and calls `on_toggled`.
    fn build_toggled<W: 'static, F>(self, gui: &mut Gui, on_toggled: F) -> WidgetId<Button<W>>
    where
        F: Fn(EventContext<Button<W>>, bool) + 'static,
    {
        let toggled = self.toggled;
        self.finish(gui, Button::new(ButtonEvent::Toggle(EventFn::new(on_toggled)), toggled))
    }
    /// Creates a button of kind `W` in `group`, as its button at `index`.
    fn build_exclusive<W: 'static>(
        self,
        gui: &mut Gui,
        group: &Rc<ExclusiveGroup<W>>,
        index: usize,
    ) -> WidgetId<Button<W>> {
        if self.toggled {
            group.on_count.set(group.on_count.get() + 1);
        }
        let toggled = self.toggled;
        let widget = self.finish(gui, Button::new(ButtonEvent::Exclusive(group.clone()), toggled));
        group.buttons.borrow_mut().insert(index, widget);
        widget
    }
}
impl<K> Builder for ButtonBuilder<K> {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
/// The children are the button's content, such as a picture and a label, in a padded row inside it.
impl ContainerBuilder for ButtonBuilder<ContentButton> {
    fn child(mut self, child: impl Into<NodeId>) -> Self {
        self.content.push(child.into());
        self
    }
    fn children(mut self, iter: impl IntoIterator<Item = NodeId>) -> Self {
        self.content.extend(iter);
        self
    }
}

impl ButtonBuilder<PushButton> {
    /// Draws the button in `role`'s color: only for a dialog's destructive action, since a push button is otherwise
    /// gray, and color belongs to commands.
    pub(crate) fn role(mut self, role: CommandRole) -> Self {
        self.role = Some(role);
        self
    }
    /// Shows `role` before the label, centered with it. The label still names the button.
    pub fn icon(mut self, role: IconRole) -> Self {
        self.icon = Some(role);
        self
    }
    /// Creates the push button, which calls `on_clicked` each time it is activated.
    pub fn build<F>(self, gui: &mut Gui, on_clicked: F) -> WidgetId<Button>
    where
        F: Fn(EventContext<Button>) + 'static,
    {
        self.build_push(gui, on_clicked)
    }
}
impl ButtonBuilder<CheckBox> {
    /// Sets whether the check box starts checked. The default is `false`.
    pub fn toggled(self, toggled: bool) -> Self {
        self.set_toggled(toggled)
    }
    /// Creates the check box, which calls `on_toggled` with its new state each time it is activated. Its handle is a
    /// `WidgetId<Button<CheckBox>>`, which can be checked and unchecked.
    pub fn build<F>(self, gui: &mut Gui, on_toggled: F) -> WidgetId<Button<CheckBox>>
    where
        F: Fn(EventContext<Button<CheckBox>>, bool) + 'static,
    {
        self.build_toggled(gui, on_toggled)
    }
}
/// The tooltip of a button of `command`, unless the app gives it one. A button that shows only an icon, or hides a
/// shortcut, says what it does there, since there is no menu bar to list the shortcuts.
fn command_tooltip(gui: &Gui, command: CommandId, icon_only: bool) -> Option<String> {
    let name = command.offered_name(gui)?;
    match command.shortcut(gui) {
        Some(shortcut) => Some(format!("{name} ({shortcut})")),
        None => icon_only.then_some(name),
    }
}
/// What a button copied from its command's name when it was built, taken before the name changes, to change it with the
/// name ([`CommandId::set_name`]).
pub(crate) struct NamedByCommand {
    button: WidgetId<Button>,
    label: Option<WidgetId<Label>>,
    /// Whether its accessible name is the command's, rather than its label.
    has_name: bool,
    /// Whether its tooltip is the command's, rather than one of the app's.
    has_tooltip: bool,
}
impl NamedByCommand {
    /// `None` if `node` isn't a push button built from `command`.
    pub(crate) fn of(gui: &Gui, command: CommandId, node: NodeId) -> Option<Self> {
        let button = gui.widget_id::<Button>(node)?;
        let widget = gui.get_widget(button)?;
        if !matches!(widget.on_clicked, ButtonEvent::Command(of) if of == command) {
            return None;
        }
        let label = widget.label;
        let tooltip = command_tooltip(gui, command, label.is_none());
        Some(NamedByCommand {
            button,
            label,
            has_name: gui.name(node).is_some_and(|name| command.name(gui) == Some(name)),
            has_tooltip: tooltip.is_some() && gui.tooltip(node) == tooltip.as_deref(),
        })
    }
    /// Shows the name that `command` has now.
    pub(crate) fn update(&self, gui: &mut Gui, command: CommandId) {
        let (Some(name), Some(offered)) = (command.name(gui).map(str::to_string), command.offered_name(gui)) else {
            return;
        };
        if let Some(label) = self.label {
            label.set_text(gui, &offered);
        }
        if self.has_name {
            gui.set_name(self.button, &name);
        }
        if self.has_tooltip {
            let tooltip = command_tooltip(gui, command, self.label.is_none());
            gui.set_tooltip(self.button, tooltip.as_deref());
        }
    }
}
impl ButtonBuilder<CommandButton> {
    /// Shows the command's icon alone, in a [`MetricRole::CONTROL_HEIGHT`] square, if it has one, as the app action bar
    /// does, even if the command isn't [`icon_only`](CommandBuilder::icon_only). The command's name still names it.
    pub(crate) fn icon_only(mut self) -> Self {
        self.icon_only = true;
        self
    }
    /// Creates the push button, which runs its command each time it is activated. It shows the command's name, with
    /// its icon before it if it has one (or the icon alone, in a [`MetricRole::CONTROL_HEIGHT`] square, if the command
    /// is [`icon_only`](CommandBuilder::icon_only)), is drawn in the color of the command's role, if it has one, is enabled and
    /// disabled with the command, and tells assistive technology the command's shortcut. Its tooltip, unless the
    /// builder gave it one, is the command's name and shortcut, if it shows the icon alone or has a shortcut. It is a
    /// push button like any other, with the same handle.
    ///
    /// # Panics
    ///
    /// Panics if the command isn't in `gui`, because it was created in another one.
    pub fn build(mut self, gui: &mut Gui) -> WidgetId<Button> {
        let (command, plain_name) = self.command_and_name(gui);
        let name = command.offered_name(gui).unwrap_or_default();
        self.icon = command.icon(gui);
        self.role = command.role(gui);
        let icon_only = (self.icon_only || command.is_icon_only(gui)) && self.icon.is_some();
        let tooltip = command_tooltip(gui, command, icon_only);
        if icon_only {
            self.name = Some(plain_name);
            self.node = self.node.metric_style(MetricStyle::square(MetricRole::CONTROL_HEIGHT));
        } else {
            self.label = Some(name);
        }
        let opens_form = command.has_form(gui);
        if opens_form && !icon_only {
            // Assistive technology hears that it opens a form rather than its "…".
            self.name = command.name(gui).map(str::to_string);
        }
        let mut button = Button::new(ButtonEvent::Command(command), false);
        button.opens_form = opens_form;
        let widget = self.finish(gui, button);
        command.add_control(gui, widget);
        if gui.tooltip(widget).is_none() {
            gui.set_tooltip(widget, tooltip.as_deref());
        }
        widget
    }
    /// Joins the button to its neighbors on the `joined` sides, drawn as [`VisualRole::BUTTON_SEGMENT`] like a
    /// segment of a segmented control, or in its command's role (whose look needs an inner image): the main part of a
    /// split button.
    pub(crate) fn segment(mut self, joined: Sides) -> Self {
        self.kind = ButtonKind::Segment;
        self.joined = joined;
        self
    }
    /// Creates an item of `menu` that runs the command when it is activated, after calling `on_clicked`, which can
    /// queue events to run before it. It shows the
    /// command's icon, its name and its shortcut (in [`ColorRole::FOREGROUND_DIM`]), and is enabled and disabled with
    /// the command. With `reserve_icon`, an item whose command has no icon leaves its space.
    pub(crate) fn build_menu_item<F>(
        mut self,
        gui: &mut Gui,
        menu: NodeId,
        reserve_icon: bool,
        on_clicked: F,
    ) -> WidgetId<Button<MenuItem>>
    where
        F: Fn(&mut EventExecutor) + 'static,
    {
        let (command, name) = self.command_and_name(gui);
        let icon = command.icon(gui);
        let shortcut = command.shortcut(gui);
        self.kind = ButtonKind::MenuItem;
        self.name = Some(name);
        let name = command.offered_name(gui).unwrap_or_default();
        let opens_form = command.has_form(gui);
        let item = self.build_push(gui, move |mut context| {
            // A form opens where the menu was, which closes first.
            let anchor = context.gui().popup_anchor(menu);
            let source = anchor.map_or(CommandSource::Shortcut, |(surface, rect)| {
                CommandSource::Menu(surface, rect)
            });
            on_clicked(context.executor());
            context.executor().queue_command_from(command, source);
        });
        if let Some(item) = gui.get_widget_mut(item) {
            item.opens_form = opens_form;
        }
        // The icon, the name at the start and the shortcut at the end, all in the item's foreground.
        let icon_size = MetricStyle::square(MetricRole::ICON_SIZE);
        let mut children: Vec<NodeId> = Vec::new();
        if let Some(role) = icon {
            children.push(Icon::builder(role).metric_style(icon_size).build(gui).into());
        } else if reserve_icon {
            children.push(NodeBuilder::new().metric_style(icon_size).build(gui));
        }
        let label = Button::label_builder(&name).build(gui);
        hide_from_accessibility(gui, label);
        let mut labels = vec![label];
        if let Some(shortcut) = shortcut {
            let label = Button::label_builder(&shortcut.to_string())
                .color(ColorRole::FOREGROUND_DIM)
                .modify_style(|style| style.grow = false)
                .build(gui);
            hide_from_accessibility(gui, label);
            labels.push(label);
        }
        if children.is_empty() {
            // Each label has its own padding.
            for label in labels {
                gui.add_child(item, label);
            }
        } else {
            // The icon keeps its distance from the item's edge even when the labels are too long to leave space
            // around them.
            for label in labels {
                gui.set_metric_style(label, MetricStyle::new());
                children.push(label.into());
            }
            let row = content_row(gui, children, true);
            gui.add_child(item, row);
        }
        command.add_control(gui, item);
        item
    }
    /// The command, and its name.
    ///
    /// # Panics
    ///
    /// Panics if the command isn't in `gui`, because it was created in another one.
    fn command_and_name(&self, gui: &Gui) -> (CommandId, String) {
        let command = self.command.expect("a command button's builder has its command");
        let name = command
            .name(gui)
            .expect("a command button's command was created in the same `Gui`")
            .to_string();
        (command, name)
    }
}

/// A row of a button's `children`, such as an icon and a label, [`MetricRole::BUTTON_PADDING`] from the button's edges
/// and spaced by [`MetricRole::SPACING_RELATED`], centered across the button and squeezed with it; with `grow`, it
/// fills the button. The padding is the row's margin rather than the button's padding, as a lone label's is, so that
/// the button's minimum width ([`MetricRole::BUTTON_MIN_WIDTH`], for its content box) is its whole width, whatever its
/// content.
pub(super) fn content_row(gui: &mut Gui, children: Vec<NodeId>, grow: bool) -> NodeId {
    NodeBuilder::new()
        .modify_style(|style| {
            style.grow = grow;
            style.shrink = Shrink::Squeeze;
            style.cross_align = Align::Center;
        })
        .metric_style(MetricStyle {
            margin: Some(MetricRole::BUTTON_PADDING),
            gap: Some(MetricRole::SPACING_RELATED),
            ..Default::default()
        })
        .children(children)
        .build(gui)
}

/// Hides `label` from assistive technology, which reads what it shows from its control instead.
pub(super) fn hide_from_accessibility(gui: &mut Gui, label: WidgetId<Label>) {
    if let Some(label) = gui.get_widget_mut(label) {
        label.accessibility_hidden = true;
    }
}
impl ButtonBuilder<ContentButton> {
    /// Sets whether the button starts selected (see [`WidgetId::set_selected`]). The default is `false`.
    pub fn selected(self, selected: bool) -> Self {
        self.set_toggled(selected)
    }
    /// Creates the button, which calls `on_clicked` each time it is activated.
    pub fn build<F>(mut self, gui: &mut Gui, on_clicked: F) -> WidgetId<Button<ContentButton>>
    where
        F: Fn(EventContext<Button<ContentButton>>) + 'static,
    {
        if !self.content.is_empty() {
            let row = content_row(gui, std::mem::take(&mut self.content), true);
            self.node = self.node.child(row);
        }
        self.build_push(gui, on_clicked)
    }
}
impl ButtonBuilder<Tab> {
    /// Creates the tab in `group`, as its tab at `index`, which isn't active.
    pub(crate) fn build(self, gui: &mut Gui, group: &Rc<ExclusiveGroup<Tab>>, index: usize) -> WidgetId<Button<Tab>> {
        self.build_exclusive(gui, group, index)
    }
}
impl ButtonBuilder<Segment> {
    /// Sets whether the segment starts selected. The default is `false`.
    pub(crate) fn toggled(self, toggled: bool) -> Self {
        self.set_toggled(toggled)
    }
    /// Creates the segment in `group`, for a segmented control where one segment is selected.
    pub(crate) fn build_in_group(
        self,
        gui: &mut Gui,
        group: &Rc<ExclusiveGroup<Segment>>,
    ) -> WidgetId<Button<Segment>> {
        let index = group.buttons.borrow().len();
        self.build_exclusive(gui, group, index)
    }
    /// Creates the segment on its own, for a segmented control where each segment is selected or not.
    pub(crate) fn build_toggle<F>(self, gui: &mut Gui, on_toggled: F) -> WidgetId<Button<Segment>>
    where
        F: Fn(EventContext<Button<Segment>>, bool) + 'static,
    {
        self.build_toggled(gui, on_toggled)
    }
    /// Creates the segment on its own, calling `on_clicked` each time it is activated without turning it on or off,
    /// for breadcrumbs. A segment that is on is the current item for assistive technology.
    pub(crate) fn build_action<F>(self, gui: &mut Gui, on_clicked: F) -> WidgetId<Button<Segment>>
    where
        F: Fn(EventContext<Button<Segment>>) + 'static,
    {
        let toggled = self.toggled;
        let segment = self.build_push(gui, on_clicked);
        segment.set_on(gui, toggled);
        segment
    }
}
impl ButtonBuilder<Stepper> {
    /// Creates the button, which calls `on_clicked` each time it is activated.
    pub(crate) fn build<F>(self, gui: &mut Gui, on_clicked: F) -> WidgetId<Button<Stepper>>
    where
        F: Fn(EventContext<Button<Stepper>>) + 'static,
    {
        self.build_push(gui, on_clicked)
    }
}
impl ButtonBuilder<WindowControl> {
    /// Creates the button, which calls `on_clicked` each time it is activated.
    pub(crate) fn build<F>(self, gui: &mut Gui, on_clicked: F) -> WidgetId<Button<WindowControl>>
    where
        F: Fn(EventContext<Button<WindowControl>>) + 'static,
    {
        self.build_push(gui, on_clicked)
    }
}
impl ButtonBuilder<MenuItem> {
    /// Creates the menu item, which calls `on_clicked` when it is activated. Its label is at the start, not centered as
    /// a button's is, so that the items of a menu line up: after the space of an icon with `reserve_icon`, for a menu
    /// whose other items have one.
    pub(crate) fn build<F>(mut self, gui: &mut Gui, reserve_icon: bool, on_clicked: F) -> WidgetId<Button<MenuItem>>
    where
        F: Fn(EventContext<Button<MenuItem>>) + 'static,
    {
        let name = self.label.take().unwrap_or_default();
        let item = self.build_push(gui, on_clicked);
        let label = Button::label_builder(&name).build(gui);
        if reserve_icon {
            let space = NodeBuilder::new()
                .metric_style(MetricStyle::square(MetricRole::ICON_SIZE))
                .build(gui);
            gui.set_metric_style(label, MetricStyle::new());
            let row = content_row(gui, vec![space, label.into()], true);
            gui.add_child(item, row);
        } else {
            gui.add_child(item, label);
        }
        item
    }
}

/// A push button or check box, or a tab, segment or menu item inside another widget.
///
/// Create one with one of the builders ([`builder`](Self::builder), [`checkbox_builder`](Self::checkbox_builder),
/// [`content_builder`](Self::content_builder); see [`ButtonBuilder`]). Its content (usually a label) is its children. It is activated when the primary button is released over it, having been pressed
/// over it, or from the keyboard while it has the focus. A button built from a [`Command`] runs it.
///
/// The type parameter is the kind of button, as on [`ButtonBuilder`], so each kind's handle has only its own methods: a
/// push button is a `Button` ([`PushButton`]), a button with content or an icon alone a `Button<ContentButton>`, which
/// can be selected when it stands for an object, and a check box a `Button<CheckBox>`, which can be checked. A push
/// button can be neither, since there are no toggle buttons (DESIGN.md, States):
///
/// ```compile_fail,E0599
/// # use frit::*;
/// # fn example(gui: &mut Gui) {
/// let button = Button::builder("Bold").build(gui, |_| {});
/// button.set_toggled(gui, true);
/// # }
/// ```
pub struct Button<K = PushButton> {
    kind: ButtonKind,
    role: VisualRole,
    /// Whether its role is for a destructive action, so it can't be the default button.
    destructive: bool,
    /// The label that shows its text, if it was built with one.
    label: Option<WidgetId<Label>>,
    /// Whether it is the default button, which Enter triggers (see [`Gui::set_default_button`]).
    pub(crate) is_default: bool,
    state: ButtonState,
    shortcut: Option<Shortcut>,
    toggled: bool,
    on_clicked: ButtonEvent<K>,
    /// The sides where a segment is joined to its neighbors.
    joined: Sides,
    /// Whether it runs a command that asks for input first, so that it opens a form.
    opens_form: bool,
    /// For a stepper, whether the primary button is held after pressing it, so that it repeats.
    held: bool,
}

/// How long a stepper is held before it starts repeating, and how often it repeats then.
const REPEAT_DELAY: std::time::Duration = std::time::Duration::from_millis(500);
const REPEAT_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

impl Button {
    pub(super) fn style() -> Style {
        Style {
            cross_align: Align::Center,
            ..Default::default()
        }
    }
    /// A button's minimum size: [`MetricRole::BUTTON_MIN_WIDTH`] by [`MetricRole::CONTROL_HEIGHT`].
    pub(super) const METRIC_STYLE: MetricStyle =
        MetricStyle::min_size(MetricRole::BUTTON_MIN_WIDTH, MetricRole::CONTROL_HEIGHT);
    /// The metrics of a label in a button: grows to fill it, with [`MetricRole::BUTTON_PADDING`] around it, and ends
    /// in an ellipsis rather than wrapping, so that a button made narrower than its label keeps one line.
    pub(super) fn label_builder(text: &str) -> LabelBuilder<'_> {
        Label::builder(text).grow().ellipsize().metric_style(MetricStyle {
            margin: Some(MetricRole::BUTTON_PADDING),
            ..Default::default()
        })
    }
    fn create_label(gui: &mut Gui, text: &str) -> WidgetId<Label> {
        Self::label_builder(text).align(TextAlign::Center).build(gui)
    }

    /// A builder for a push button with a centered text `label`, which is also its accessible name. The label ends in
    /// an ellipsis if the button is narrower than it, as when the button is [squeezed](Shrink::Squeeze) in a row,
    /// such as a desktop panel's buttons for its windows.
    pub fn builder(label: &str) -> ButtonBuilder<PushButton> {
        ButtonBuilder::new(ButtonKind::Button, Some(label), None)
    }
    /// A builder for a check box, unchecked unless [`toggled`](ButtonBuilder::toggled), with a text `label` after the
    /// box, which is also its accessible name. The label is part of the check box: clicking it toggles the box.
    pub fn checkbox_builder(label: &str) -> ButtonBuilder<CheckBox> {
        ButtonBuilder::new(ButtonKind::CheckBox, Some(label), None)
    }
    /// A builder for a button whose content is its children, such as a picture and a label, instead of a label of its
    /// own. `name` is what assistive technology reads for it. The children are in a row, [`MetricRole::BUTTON_PADDING`]
    /// from the button's edges and spaced by [`MetricRole::SPACING_RELATED`], as a button's icon and label are, which
    /// is [squeezed](Shrink::Squeeze) when the button is.
    pub fn content_builder(name: &str) -> ButtonBuilder<ContentButton> {
        ButtonBuilder::new(ButtonKind::Button, None, Some(name))
    }
    /// A builder for an icon-only push button showing `icon`: a square, [`MetricRole::CONTROL_HEIGHT`] on each side,
    /// with the icon in the middle. It has no text, so `name` is what assistive technology reads for it, such as what
    /// the button does ("Delete").
    pub fn icon_builder(name: &str, icon: IconRole) -> ButtonBuilder<ContentButton> {
        let mut builder = ButtonBuilder::new(ButtonKind::Button, None, Some(name))
            .metric_style(MetricStyle::square(MetricRole::CONTROL_HEIGHT));
        builder.icon = Some(icon);
        builder
    }
    /// A builder for a push button that runs `command`, labeled with the command's name (see [`Command`]).
    pub fn command_builder(command: CommandId) -> ButtonBuilder<CommandButton> {
        let mut builder = ButtonBuilder::new(ButtonKind::Button, None, None);
        builder.command = Some(command);
        builder
    }
    /// A builder for a tab with a text `label`, for a tab view.
    /// Tabs are squeezed, their labels ending in an ellipsis, when the tab bar is too narrow for them.
    pub(crate) fn tab_builder(label: &str) -> ButtonBuilder<Tab> {
        ButtonBuilder::new(ButtonKind::Tab, Some(label), None).shrink(Shrink::Squeeze)
    }
    /// A builder for a segment with a text `label`, joined to its neighbors on the `joined` sides, for a segmented
    /// control.
    pub(crate) fn segment_builder(label: &str, joined: Sides) -> ButtonBuilder<Segment> {
        let mut builder = ButtonBuilder::new(ButtonKind::Segment, Some(label), None);
        builder.joined = joined;
        builder
    }
    /// A builder for an icon-only segment named `name`, showing `icon`, joined to its neighbors on the `joined` sides,
    /// for a segmented control.
    pub(crate) fn icon_segment_builder(name: &str, icon: IconRole, joined: Sides) -> ButtonBuilder<Segment> {
        let mut builder = ButtonBuilder::new(ButtonKind::Segment, None, Some(name));
        builder.joined = joined;
        builder.icon = Some(icon);
        builder
    }
    /// A builder for a spin box's up button (`up`) or down button, with a small arrow, growing to share the height of
    /// the spin box.
    pub(crate) fn stepper_builder(gui: &mut Gui, up: bool) -> ButtonBuilder<Stepper> {
        let role = if up {
            VisualRole::ARROW_UP_SMALL
        } else {
            VisualRole::ARROW_DOWN_SMALL
        };
        // The arrow fills the button, and is drawn in its middle.
        let arrow = NodeBuilder::new()
            .modify_style(|style| {
                style.grow = true;
                style.align_self = Some(Align::Stretch);
            })
            .build_widget(gui, ThemeIcon(role));
        let mut builder = ButtonBuilder::new(ButtonKind::Stepper, None, None).grow();
        builder.node = builder.node.child(arrow);
        builder
    }
    /// A builder for a button on a window's title bar named `name`, a [`MetricRole::TITLEBAR_BUTTON_SIZE`] square. Its
    /// content, an icon, is added by the title bar.
    pub(crate) fn window_control_builder(name: &str) -> ButtonBuilder<WindowControl> {
        ButtonBuilder::new(ButtonKind::WindowControl, None, Some(name))
            .modify_style(|style| style.main_align = Align::Center)
    }
    /// A builder for a menu item with a text `label`, for a menu.
    pub(crate) fn menu_item_builder(label: &str) -> ButtonBuilder<MenuItem> {
        ButtonBuilder::new(ButtonKind::MenuItem, Some(label), None)
    }
    /// Whether the button can be a window's default button: its role isn't destructive.
    pub(crate) fn can_be_default(&self) -> bool {
        !self.destructive
    }
}
impl<K: 'static> Button<K> {
    /// A button widget, of [`ButtonKind::Button`] until the builder sets its kind.
    fn new(on_clicked: ButtonEvent<K>, toggled: bool) -> Self {
        Button {
            kind: ButtonKind::Button,
            role: VisualRole::BUTTON,
            destructive: false,
            label: None,
            is_default: false,
            state: ButtonState::Normal,
            held: false,
            opens_form: false,
            shortcut: None,
            toggled,
            on_clicked,
            joined: Sides::NONE,
        }
    }
    #[cfg(test)]
    pub(crate) fn state(&self) -> ButtonState {
        self.state
    }
    /// The visual role the button is drawn with, unless it is the default button.
    #[cfg(test)]
    pub(crate) fn visual_role(&self) -> VisualRole {
        self.role
    }
    #[cfg(test)]
    pub(crate) fn joined(&self) -> Sides {
        self.joined
    }
    /// Does what activating the button does: calls its handler, after switching a check box or segment, or selects it
    /// in its group.
    fn activate(&mut self, context: &mut InputContext) {
        match &self.on_clicked {
            ButtonEvent::Normal(event) => context.queue(event, ()),
            ButtonEvent::Command(command) => context.run_command(*command),
            ButtonEvent::Toggle(event) => {
                self.toggled = !self.toggled;
                context.queue(event, self.toggled);
            }
            ButtonEvent::Exclusive(group) => {
                if !self.toggled {
                    let group = group.clone();
                    self.set_toggled(true);
                    context.queue(&group.activated, group.clone());
                }
            }
        }
    }
    /// The rectangle the segment over `rect` is drawn in (see [`segment_rect`]).
    fn segment_rect(&self, rect: PhysicalRect, theme: &Theme, scale: ScaleFactor) -> PhysicalRect {
        segment_rect(rect, self.joined, theme, scale)
    }
    /// Where a check box draws its box in `area`: a [`MetricRole::CONTROL_HEIGHT`] square at the start of the content
    /// box, centered vertically, before the label.
    fn box_rect(area: &Area, theme: &Theme) -> PhysicalRect {
        let content = area.content_rect;
        let side = (theme.metric(MetricRole::CONTROL_HEIGHT).unwrap_or_default().round() as i32)
            .to_physical(area.scale)
            .min(content.height());
        let y = content.origin.y + (content.height() - side) / 2;
        PhysicalRect::new(PhysicalPoint::new(content.origin.x, y), PhysicalSize::splat(side))
    }
    /// Where the pointer is over the button: its border box, or for a check box, the box and its label, but not the
    /// space after the label when the check box is stretched.
    fn hit_rect(&self, area: &Area) -> PhysicalRect {
        let mut rect = area.border_rect();
        if self.kind == ButtonKind::CheckBox {
            rect.size.width = rect.size.width.min(area.children_size.width);
        }
        rect
    }
    /// Whether a check box is checked, a segment or content button selected or a tab active.
    pub(crate) fn is_toggled(&self) -> bool {
        self.toggled
    }
    /// Turns the button on or off, without calling its handler.
    pub(crate) fn set_toggled(&mut self, toggled: bool) {
        if let ButtonEvent::Exclusive(group) = &self.on_clicked
            && toggled != self.toggled
        {
            let count = group.on_count.get();
            group
                .on_count
                .set(if toggled { count + 1 } else { count.saturating_sub(1) });
        }
        self.toggled = toggled;
    }
}
impl<K: 'static> Widget for Button<K> {
    fn when_dropped(&self) -> WhenDropped {
        match &self.on_clicked {
            ButtonEvent::Normal(_) => WhenDropped::Activate,
            ButtonEvent::Command(command) => WhenDropped::Commands(vec![*command]),
            // A check box, tab or segment is a setting or a choice, not an action.
            ButtonEvent::Toggle(_) | ButtonEvent::Exclusive(..) => WhenDropped::Unlisted,
        }
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let area = context.area();
        // Enter triggers the default button, unless the focused widget used it, as a list or a multi-line text field
        // does, or something else did.
        if self.is_default
            && !input.blocked
            && let Some(key) = input.event.key()
            && key.is_first_press(Key::Enter)
            && key.modifiers == Modifiers::NONE
        {
            self.activate(context);
            return InputAction::Block;
        }
        let state_input = self.state.handle_input(input, self.hit_rect(area));
        if state_input.changed {
            context.request_redraw();
        }
        if self.kind == ButtonKind::Stepper {
            // A stepper steps when pressed rather than when released, and again and again while it is held, until
            // the button is released; it pauses while the pointer is off it.
            if !input.captured && input.event.is_primary_down() && self.state == ButtonState::Press {
                self.held = true;
                self.activate(context);
                context.request_timer(REPEAT_DELAY);
            } else if input.blocked || (input.captured && input.event.is_primary_up()) {
                // Released, or disabled or covered by a modal popup while held.
                self.held = false;
            }
            return state_input.action;
        }
        if state_input.clicked {
            self.activate(context);
        }
        // In an exclusive group, such as tabs or the segments of a segmented control, the arrow keys select the
        // previous or next button.
        if let ButtonEvent::Exclusive(group) = &self.on_clicked
            && input.focused
            && let Some(key) = input.event.key()
        {
            let step = if key.is_press(Key::ArrowLeft) || key.is_press(Key::ArrowUp) {
                Some(-1)
            } else if key.is_press(Key::ArrowRight) || key.is_press(Key::ArrowDown) {
                Some(1)
            } else {
                None
            };
            if let Some(step) = step {
                context.queue(&group.select_neighbor, (group.clone(), step));
                return InputAction::Block;
            }
        }
        state_input.action
    }
    fn timer(&mut self, context: &mut InputContext) {
        if self.held {
            if self.state == ButtonState::Press {
                self.activate(context);
            }
            context.request_timer(REPEAT_INTERVAL);
        }
    }
    fn draw(&mut self, context: &mut DrawContext) {
        // The border box, around the padding of a button with an icon and a label.
        let mut rect = context.area().border_rect();
        let scale = context.scale();
        // Tabs, segments and content buttons look different when on: a selected segment or content button has the
        // selection color, and the active tab
        // joins the panel below it, so its look extends over the panel's top border. A check box shows a check mark.
        let active_tab = self.kind == ButtonKind::Tab && self.toggled;
        if active_tab {
            let border = context.theme().surface_border(SurfaceRole::PANEL).unwrap_or_default()[0];
            rect.size.height += border.to_physical(scale);
        }
        if self.kind == ButtonKind::Segment {
            rect = self.segment_rect(rect, context.theme(), scale);
        }
        if self.kind == ButtonKind::CheckBox {
            rect = Self::box_rect(context.area(), context.theme());
        }
        // A selected content button has the selection color too: its look toggled on.
        let toggled_look =
            active_tab || (matches!(self.kind, ButtonKind::Segment | ButtonKind::Button) && self.toggled);
        let state = VisualState::new(self.state.into(), toggled_look);
        // The default button has its own look, whatever its role.
        let role = if self.is_default {
            VisualRole::BUTTON_DEFAULT
        } else {
            self.role
        };
        let foreground = context.draw_visual_joined(role, state, rect, self.joined);
        // The label is drawn in the button's foreground, which is dimmed when it is disabled. So is the check mark.
        context.set_foreground(foreground);
        // A hovered or pressed menu item is highlighted, and its shortcut drawn like its name.
        if self.kind == ButtonKind::MenuItem && self.state != ButtonState::Normal {
            context.set_highlighted(true);
        }
        if self.kind == ButtonKind::CheckBox && self.toggled {
            context.draw_visual(VisualRole::CHECKMARK, VisualState::default(), rect);
        }
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        use accessibility::accesskit::{Action, Role, Toggled};
        if self.kind == ButtonKind::Stepper {
            // The spin box around it reports its value and handles the actions that step it.
            node.set_hidden();
            return;
        }
        let role = match (&self.on_clicked, self.kind) {
            (_, ButtonKind::CheckBox) => Role::CheckBox,
            (_, ButtonKind::Tab) => Role::Tab,
            (_, ButtonKind::MenuItem) => Role::MenuItem,
            (ButtonEvent::Exclusive(..), ButtonKind::Segment) => Role::RadioButton,
            (_, ButtonKind::Button) if self.is_default => Role::DefaultButton,
            (_, ButtonKind::Button | ButtonKind::Segment | ButtonKind::Stepper | ButtonKind::WindowControl) => {
                Role::Button
            }
        };
        node.set_role(role);
        match &self.on_clicked {
            ButtonEvent::Toggle(_) | ButtonEvent::Exclusive(..) if role == Role::Tab => node.set_selected(self.toggled),
            ButtonEvent::Toggle(_) | ButtonEvent::Exclusive(..) => node.set_toggled(Toggled::from(self.toggled)),
            // A breadcrumb: the one that is on is where the user is.
            ButtonEvent::Normal(_) if self.kind == ButtonKind::Segment && self.toggled => {
                node.set_aria_current(accessibility::accesskit::AriaCurrent::Location)
            }
            // A selected content button: its object is the current one of those beside it, such as the active window.
            // Buttons aren't selectable to assistive technology, which reads "current" instead.
            ButtonEvent::Normal(_) if self.toggled => {
                node.set_aria_current(accessibility::accesskit::AriaCurrent::True)
            }
            _ => {}
        }
        if self.opens_form {
            node.set_has_popup(accessibility::accesskit::HasPopup::Dialog);
        }
        if let Some(shortcut) = self.shortcut {
            node.set_keyboard_shortcut(shortcut.to_string());
        }
        node.add_action(Action::Click);
    }
    fn accessibility_action(
        &mut self,
        request: &accessibility::accesskit::ActionRequest,
        context: &mut InputContext,
    ) -> bool {
        if request.action == accessibility::accesskit::Action::Click {
            self.activate(context);
            context.request_redraw();
            true
        } else {
            false
        }
    }
    fn focus_rect(&self, area: &Area, theme: &Theme) -> PhysicalRect {
        // Around what a segment draws, which extends over its neighbor, and around a check box's box.
        match self.kind {
            ButtonKind::Segment => self.segment_rect(area.border_rect(), theme, area.scale),
            ButtonKind::CheckBox => Self::box_rect(area, theme),
            _ => area.border_rect(),
        }
    }
    fn focusable(&self) -> bool {
        // An exclusive group is a single stop for Tab: only the button that is on is focusable, or every button if none
        // is. The arrow keys move between the buttons.
        // A spin box's buttons aren't Tab stops: its text field takes the keys that step the value.
        // Nor are a title bar's: the desktop's own keys close and maximize windows.
        !matches!(self.kind, ButtonKind::Stepper | ButtonKind::WindowControl)
            && match &self.on_clicked {
                ButtonEvent::Exclusive(group) => self.toggled || group.on_count.get() == 0,
                _ => true,
            }
    }
}
impl WidgetId<Button<WindowControl>> {
    /// Draws the button as `role`, as its title bar's window is activated or not. Does nothing if the button has been
    /// deleted.
    pub(crate) fn set_visual_role(&self, gui: &mut Gui, role: VisualRole) {
        if let Some(button) = gui.get_widget_mut(*self) {
            button.role = role;
        }
    }
}
impl<K: 'static> WidgetId<Button<K>> {
    /// Whether the check box is checked, the segment or content button selected or the tab active. `false` if the
    /// button has been deleted.
    pub(crate) fn is_on(&self, gui: &Gui) -> bool {
        gui.get_widget(*self).is_some_and(|button| button.is_toggled())
    }
    /// Turns the check box, segment, content button or tab on or off, without calling its handler. Does nothing if the
    /// button has been deleted.
    pub(crate) fn set_on(&self, gui: &mut Gui, on: bool) {
        if self.is_on(gui) == on {
            return;
        }
        if let Some(button) = gui.get_widget_mut(*self) {
            button.set_toggled(on);
        }
    }
}
impl WidgetId<Button<Tab>> {
    /// The label that shows the tab's text, or `None` if the tab has been deleted.
    pub(crate) fn text_label(&self, gui: &Gui) -> Option<WidgetId<Label>> {
        gui.get_widget(*self)?.label
    }
}
impl WidgetId<Button> {
    /// The label the button shows: the label it was built with, the last one [set](Self::set_label), or its command's
    /// name. This is the whole label, even where the button shortens it. Empty if the button shows only an icon (a
    /// command's button, with [`CommandBuilder::icon_only`]) or has been deleted.
    pub fn label(&self, gui: &Gui) -> String {
        gui.get_widget(*self)
            .and_then(|button| button.label)
            .map(|text| text.text(gui))
            .unwrap_or_default()
    }
    /// Replaces the button's label, and requests layout, since the text's size may change. It is the button's
    /// accessible name too. Does nothing if the button already shows `label`, so an app can set it from its state in
    /// every frame without laying out again. This is for a button whose action follows the app's state, such as Connect
    /// and then Disconnect, or whose label says what it acts on, such as "Install 3 updates"; something that is on or
    /// off is a check box ([`Button::checkbox_builder`]). Does nothing if the button has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if the button was built from a [`Command`] ([`Button::command_builder`]): it shows the command's name,
    /// as everything else that offers the command does. [`CommandId::set_name`] changes it.
    pub fn set_label(&self, gui: &mut Gui, label: &str) {
        let Some(button) = gui.get_widget(*self) else {
            return;
        };
        assert!(
            !matches!(button.on_clicked, ButtonEvent::Command(_)),
            "a command's button shows the command's name, so its label can't be changed"
        );
        if let Some(text) = button.label {
            text.set_text(gui, label);
        }
    }
}
impl WidgetId<Button<ContentButton>> {
    /// Whether the button is selected. `false` if it has been deleted.
    pub fn is_selected(&self, gui: &Gui) -> bool {
        self.is_on(gui)
    }
    /// Selects the button or not, which gives it the selection color, and tells assistive technology that its object
    /// is the current one. Does nothing if the button has been deleted.
    ///
    /// This is a special case, for a button that stands for an object rather than an action, such as a desktop panel's
    /// button for each window, selected for the active window. It doesn't make the button a toggle: activating it
    /// calls its handler and doesn't select it, and the app selects it when its object becomes the current one, however
    /// that happened. To let the user choose one of a few options, or turn related settings on and off, use a
    /// [`SegmentedControl`]; for something that is on or off, a check box ([`Button::checkbox_builder`]); and to
    /// choose items from a collection, a [`ListView`].
    pub fn set_selected(&self, gui: &mut Gui, selected: bool) {
        self.set_on(gui, selected);
    }
}
impl WidgetId<Button<CheckBox>> {
    /// Whether the check box is checked. `false` if it has been deleted.
    pub fn is_toggled(&self, gui: &Gui) -> bool {
        self.is_on(gui)
    }
    /// Checks or unchecks the check box, without calling its handler. Does nothing if it has been deleted.
    pub fn set_toggled(&self, gui: &mut Gui, toggled: bool) {
        self.set_on(gui, toggled);
    }
    /// Checks the check box while `toggled` holds of the app's state, from now on: see [`Gui::follow_state`].
    pub fn follow<A: 'static>(&self, gui: &mut Gui, toggled: impl Fn(&A) -> bool + 'static) {
        let id = *self;
        gui.follow_state(id, move |gui, state| id.set_toggled(gui, toggled(state)));
    }
}

/// The rectangle a segment over `rect`, joined to its neighbors on the `joined` sides, is drawn in. Each segment after
/// the first is drawn over the edge it shares with the one before it: the previous segment's right edge in a row, or
/// its bottom edge in a column ([`MetricRole::SEGMENT_OVERLAP`]).
pub(crate) fn segment_rect(mut rect: PhysicalRect, joined: Sides, theme: &Theme, scale: ScaleFactor) -> PhysicalRect {
    let [_, right, bottom, _] = theme
        .metric_sides(MetricRole::SEGMENT_OVERLAP)
        .map(|metric| metric.sides.map(|side| (side.round() as i32).to_physical(scale)))
        .unwrap_or_default();
    if joined.left {
        rect.origin.x -= right;
        rect.size.width += right;
    }
    if joined.top {
        rect.origin.y -= bottom;
        rect.size.height += bottom;
    }
    rect
}
