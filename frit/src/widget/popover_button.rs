use std::marker::PhantomData;

use super::button::{content_row, hide_from_accessibility};
use crate::*;

/// A button that opens a popover: the app's own content, in a popup below it.
///
/// It is for settings and details that belong to something but don't need to be in view all the time: the options of a
/// list's view, the filters of a search, a panel's volume slider, the progress of a transfer. What the user changes in
/// it applies at once, so it has no OK or Cancel. Other popups have widgets of their own:
///
/// - an action that needs input first, such as Rename, is a command with a form ([`CommandBuilder::build_form`]);
/// - a choice from a list is a [`DropdownButton`], and variations of an action a [`SplitButton`];
/// - a decision the user must make before going on is a [`Dialog`].
///
/// The content is built each time the popover opens, by the function given to [`build`](PopoverButtonBuilder::build),
/// and deleted when it closes. To update it while it is open, such as the volume when a key changes it, keep the
/// handles of its widgets in the app's state: once it is closed, their methods do nothing.
///
/// The popover is modal. It closes on Escape, a press outside it (which does nothing else, so pressing the button again
/// closes it), or [`close`](WidgetId::close). The focus moves to its first control, or to the popover itself if it has
/// none, and back to the button when it closes. The popover has the theme's `popup` surface and is padded by
/// [`MetricRole::PANEL_PADDING`], so the content needs no padding; it is as large as its content, so a list in it
/// is given a height, or made [as tall as its items](ListViewBuilder::fit_height) up to a
/// [`max_height`](Builder::max_height).
///
/// In a toolbar, add one with [`ActionBarBuilder::popover`]. Otherwise create one with [`builder`](Self::builder),
/// [`icon_builder`](Self::icon_builder) or [`content_builder`](Self::content_builder).
pub struct PopoverButton {
    state: ButtonState,
    role: VisualRole,
    /// Opens the popover.
    show: EventFn<(), PopoverButton>,
    /// The popover, while it is open.
    pub(crate) popover: Option<WidgetId<Popover>>,
}

impl PopoverButton {
    /// A builder for a button with a text `label`, which is also its accessible name, and an arrow after it, as a
    /// dropdown has.
    pub fn builder(label: &str) -> PopoverButtonBuilder<PushButton> {
        PopoverButtonBuilder::new(label, Some(label), Button::METRIC_STYLE)
    }
    /// A builder for an icon-only button showing `icon`, a [`MetricRole::CONTROL_HEIGHT`] square. `name` is what
    /// assistive technology reads for it, and its tooltip unless it is given another.
    pub fn icon_builder(name: &str, icon: IconRole) -> PopoverButtonBuilder<ContentButton> {
        let mut builder = PopoverButtonBuilder::new(name, None, MetricStyle::square(MetricRole::CONTROL_HEIGHT));
        builder.icon = Some(icon);
        builder
    }
    /// A builder for a button whose content is its children, such as an [`Icon`] that changes, in a row as a content
    /// button's are ([`Button::content_builder`]). `name` is what assistive technology reads for it; change it with
    /// [`Gui::set_name`].
    pub fn content_builder(name: &str) -> PopoverButtonBuilder<ContentButton> {
        PopoverButtonBuilder::new(
            name,
            None,
            MetricStyle::min_size(MetricRole::CONTROL_HEIGHT, MetricRole::CONTROL_HEIGHT),
        )
    }
}

impl Widget for PopoverButton {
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
        let rect = context.area().border_rect();
        // It keeps its normal look while the popover is open: the popover shows that it is.
        let foreground = context.draw_visual(self.role, VisualState::new(self.state.into(), false), rect);
        context.set_foreground(foreground);
    }
    fn focusable(&self) -> bool {
        true
    }
    fn when_dropped(&self) -> WhenDropped {
        WhenDropped::Activate
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        use accessibility::accesskit::{Action, HasPopup, Role};
        node.set_role(Role::Button);
        node.set_has_popup(HasPopup::Dialog);
        node.set_expanded(self.popover.is_some());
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
        if opens && self.popover.is_none() {
            context.queue(&self.show, ());
            true
        } else {
            false
        }
    }
}

impl WidgetId<PopoverButton> {
    /// Opens the popover with the next events the host runs, such as when the handler that called this returns: for a
    /// command whose shortcut opens it, for example. Does nothing if it is open then, or if the button is disabled or
    /// has been deleted.
    pub fn open(&self, gui: &mut Gui) {
        if gui.is_enabled(*self)
            && let Some(show) = gui.get_widget(*self).map(|button| button.show.clone())
        {
            gui.queue_event(*self, &show, ());
        }
    }
    /// Closes the popover, for a button in it that finishes what it is for. Does nothing if it isn't open.
    pub fn close(&self, gui: &mut Gui) {
        if let Some(popover) = gui.get_widget(*self).and_then(|button| button.popover) {
            gui.close_popover(popover);
        }
    }
    /// Whether the popover is open. `false` if the button has been deleted.
    pub fn is_open(&self, gui: &Gui) -> bool {
        gui.get_widget(*self).is_some_and(|button| button.popover.is_some())
    }
}

/// Builds a [`PopoverButton`]. Create one with [`PopoverButton::builder`], [`PopoverButton::icon_builder`] or
/// [`PopoverButton::content_builder`]. The type parameter is the kind of button, as on [`ButtonBuilder`].
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui) {
/// PopoverButton::builder("View").build(gui, |mut context| {
///     let gui = context.gui();
///     let hidden = Button::checkbox_builder("Show hidden files").build(gui, |_, _| {});
///     let size = Slider::builder("Icon size", 16.0..=64.0).build(gui, |_, _| {});
///     Gui::column()
///         .gap(MetricRole::SPACING_RELATED)
///         .children([hidden.into(), size.into()])
///         .build(gui)
/// });
/// # }
/// ```
#[must_use]
pub struct PopoverButtonBuilder<K> {
    node: NodeBuilder,
    name: String,
    label: Option<String>,
    icon: Option<IconRole>,
    content: Vec<NodeId>,
    kind: PhantomData<K>,
}

impl<K> PopoverButtonBuilder<K> {
    fn new(name: &str, label: Option<&str>, metric_style: MetricStyle) -> Self {
        PopoverButtonBuilder {
            node: NodeBuilder::new()
                .style(Button::style())
                .metric_style(metric_style)
                .name(name),
            name: name.to_string(),
            label: label.map(str::to_string),
            icon: None,
            content: Vec::new(),
            kind: PhantomData,
        }
    }
    /// Creates the button, which calls `content` each time it opens its popover, for the root of what the popover
    /// shows. The root must be detached; the popover deletes it when it closes.
    pub fn build<N, F>(mut self, gui: &mut Gui, content: F) -> WidgetId<PopoverButton>
    where
        N: Into<NodeId>,
        F: Fn(EventContext<PopoverButton>) -> N + 'static,
    {
        let show = EventFn::new(move |mut context: EventContext<PopoverButton>, ()| {
            let button = context.widget();
            // An earlier handler may have opened it, or deleted the button.
            if (context.gui().get_widget(button)).is_none_or(|button| button.popover.is_some()) {
                return;
            }
            let content = content(context.reborrow()).into();
            let gui = context.gui();
            let name = gui.name(button).unwrap_or_default().to_string();
            let source = CommandSource::Node(button.into());
            let popover = gui.open_popover(&name, vec![content], PopoverOwner::Button(button), source);
            if let Some(button) = gui.get_widget_mut(button) {
                button.popover = Some(popover);
            }
        });
        let mut role = VisualRole::BUTTON;
        if let Some(text) = &self.label {
            role = VisualRole::BUTTON_DROPDOWN;
            let label = Button::label_builder(text).build(gui);
            hide_from_accessibility(gui, label);
            let label = match self.icon {
                Some(icon) => {
                    let icon = Icon::builder(icon).build(gui);
                    gui.set_metric_style(label, MetricStyle::new());
                    content_row(gui, vec![icon.into(), label.into()], true)
                }
                None => label.into(),
            };
            let arrow = NodeBuilder::new()
                .metric_style(MetricStyle::square(MetricRole::CONTROL_HEIGHT))
                // Decoration: the button tells assistive technology that it has a popup.
                .build_widget(gui, ThemeIcon(VisualRole::ARROW_DOWN));
            self.node = self.node.children([label, arrow.into()]);
        } else if let Some(icon) = self.icon {
            let icon = Icon::builder(icon).build(gui);
            self.node = self
                .node
                .modify_style(|style| style.main_align = Align::Center)
                .child(icon);
        } else {
            let row = content_row(gui, std::mem::take(&mut self.content), true);
            self.node = self.node.child(row);
        }
        let icon_only = self.label.is_none() && self.icon.is_some();
        let button = self.node.build_widget(
            gui,
            PopoverButton {
                state: ButtonState::Normal,
                role,
                show,
                popover: None,
            },
        );
        if icon_only && gui.tooltip(button).is_none() {
            gui.set_tooltip(button, Some(&self.name));
        }
        button
    }
}
impl PopoverButtonBuilder<PushButton> {
    /// Shows `icon` before the label.
    pub fn icon(mut self, icon: IconRole) -> Self {
        self.icon = Some(icon);
        self
    }
}
impl<K> Builder for PopoverButtonBuilder<K> {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
/// The children are the button's content, such as an icon and a label, in a padded row inside it. An
/// [icon-only button](PopoverButton::icon_builder) has none.
impl ContainerBuilder for PopoverButtonBuilder<ContentButton> {
    fn child(mut self, child: impl Into<NodeId>) -> Self {
        self.content.push(child.into());
        self
    }
    fn children(mut self, iter: impl IntoIterator<Item = NodeId>) -> Self {
        self.content.extend(iter);
        self
    }
}
