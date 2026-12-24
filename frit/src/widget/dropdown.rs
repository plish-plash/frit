use std::rc::Rc;

use crate::*;

/// A button that shows the selected option and opens a menu of all the options when clicked.
///
/// `T` is the app's own option type. The handler receives the option the user picked. Create one with
/// [`DropdownButton::builder`].
///
/// In a row too narrow for it, a dropdown is [squeezed](Shrink::Squeeze) before the controls around it, and its
/// label ends in an ellipsis: the whole option is in the menu.
///
/// The options can change while the dropdown is shown, such as a list of devices:
/// [`set_options`](WidgetId::<DropdownButton<T>>::set_options).
pub struct DropdownButton<T> {
    state: ButtonState,
    /// Opens the menu below the dropdown.
    show: EventFn<(), Self>,
    value: T,
    on_selected: EventFn<T, Self>,
    options: Vec<T>,
    option_labels: Rc<Vec<String>>,
    label: WidgetId<Label>,
    menu: Option<NodeId>,
    selected_index: usize,
}

impl<T: Clone + 'static> DropdownButton<T> {
    /// The label that shows the selected option.
    #[cfg(test)]
    pub(crate) fn label(&self) -> WidgetId<Label> {
        self.label
    }
    fn create_label(gui: &mut Gui, text: &str) -> WidgetId<Label> {
        let label = Button::label_builder(text).build(gui);
        // The dropdown reports the selected option as its value, so the label would only repeat it.
        if let Some(label) = gui.get_widget_mut(label) {
            label.accessibility_hidden = true;
        }
        label
    }
    fn create_menu(gui: &mut Gui, dropdown: WidgetId<Self>) -> Option<WidgetId<PopupMenu>> {
        let mut builder = NodeBuilder::new()
            .surface(SurfaceRole::POPUP)
            .modify_style(|style| style.direction = Direction::Column);
        let labels = gui.get_widget(dropdown)?.option_labels.clone();
        for (index, label) in labels.iter().enumerate() {
            builder = builder.child(Button::menu_item_builder(label).build(gui, false, move |mut context| {
                let item = context.widget();
                let gui = context.gui();
                // An earlier handler may have changed the options, which closed the menu: the index is an old one.
                if gui.get_widget(item).is_none() {
                    return;
                }
                dropdown.hide_menu(gui);
                if let Some(value) = dropdown.select(gui, index) {
                    let event = gui.get_widget(dropdown).map(|dropdown| dropdown.on_selected.clone());
                    if let Some(event) = event {
                        context.executor().queue_from(dropdown, &event, value);
                    }
                }
            }));
        }
        Some(builder.build_widget(
            gui,
            PopupMenu::new(EventFn::new(move |mut context: EventContext<PopupMenu>, ()| {
                let menu = context.widget();
                let gui = context.gui();
                dropdown.hide_menu(gui);
                // If the dropdown was deleted, the menu is left.
                gui.delete(menu);
            })),
        ))
    }

    /// A builder for a dropdown named `name` with `options`, each an option and the label it is shown with, and the
    /// first option selected.
    ///
    /// The name is what assistive technology reads for the dropdown, usually the same as the text next to it; the
    /// selected option's label is its value.
    ///
    /// Options and their labels are given together, so each option always has a label, and the app's own option type
    /// doesn't need to be displayable.
    pub fn builder<S>(name: &str, options: impl IntoIterator<Item = (T, S)>) -> DropdownButtonBuilder<T>
    where
        S: Into<String>,
    {
        let (options, labels) = options
            .into_iter()
            .map(|(option, label)| (option, label.into()))
            .unzip();
        DropdownButtonBuilder {
            node: NodeBuilder::new()
                .style(Style {
                    shrink: Shrink::Squeeze,
                    ..Button::style()
                })
                .metric_style(Button::METRIC_STYLE)
                .name(name),
            options,
            labels,
            selected_index: 0,
        }
    }
}

/// Builds a [`DropdownButton`]. Create one with [`DropdownButton::builder`].
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui) -> WidgetId<DropdownButton<u32>> {
/// DropdownButton::builder("Size", [(12, "Small"), (16, "Medium"), (20, "Large")])
///     .selected_index(1)
///     .build(gui, |_context, size| println!("The size is now {size}"))
/// # }
/// ```
#[must_use]
pub struct DropdownButtonBuilder<T> {
    node: NodeBuilder,
    options: Vec<T>,
    labels: Vec<String>,
    selected_index: usize,
}

impl<T: Clone + 'static> DropdownButtonBuilder<T> {
    /// Selects the option at `index`. The default is the first.
    pub fn selected_index(mut self, index: usize) -> Self {
        self.selected_index = index;
        self
    }
    /// Selects the first option equal to `value`. The default is the first option.
    ///
    /// # Panics
    ///
    /// Panics if no option is equal to `value`.
    pub fn value(mut self, value: T) -> Self
    where
        T: PartialEq,
    {
        self.selected_index = self
            .options
            .iter()
            .position(|option| *option == value)
            .expect("no option of the dropdown is equal to its value");
        self
    }
    /// Creates the dropdown, which calls `on_selected` with the option the user picks.
    ///
    /// # Panics
    ///
    /// Panics if the selected index is out of range, which includes the dropdown having no options.
    pub fn build<F>(self, gui: &mut Gui, on_selected: F) -> WidgetId<DropdownButton<T>>
    where
        F: Fn(EventContext<DropdownButton<T>>, T) + 'static,
    {
        let DropdownButtonBuilder {
            node,
            options,
            labels,
            selected_index,
        } = self;
        assert!(
            selected_index < options.len(),
            "dropdown selected index {selected_index} is out of range for {} options",
            options.len()
        );
        let show_fn = EventFn::new(move |mut context: EventContext<DropdownButton<T>>, ()| {
            let dropdown = context.widget();
            let gui = context.gui();
            // An earlier handler may have deleted the dropdown.
            let Some(menu) = DropdownButton::create_menu(gui, dropdown) else {
                return;
            };
            gui.add_popup(menu, PopupAnchor::Below(dropdown.into()), true);
            if let Some(dropdown) = gui.get_widget_mut(dropdown) {
                dropdown.menu = Some(menu.into());
                // The menu has the focus; start at the selected option.
                let selected = dropdown.selected_index;
                if let Some(item) = gui.children(menu).get(selected).copied() {
                    gui.set_focus(item);
                }
            }
        });

        let label = DropdownButton::<T>::create_label(gui, &labels[selected_index]);
        let arrow = NodeBuilder::new()
            .metric_style(MetricStyle::square(MetricRole::CONTROL_HEIGHT))
            // Decoration: the dropdown tells assistive technology that it has a popup.
            .build_widget(gui, ThemeIcon(VisualRole::ARROW_DOWN));
        let value = options[selected_index].clone();
        let dropdown = DropdownButton {
            state: ButtonState::Normal,
            show: show_fn,
            value,
            on_selected: EventFn::new(on_selected),
            options,
            option_labels: Rc::new(labels),
            label,
            menu: None,
            selected_index,
        };
        node.child(label).child(arrow).build_widget(gui, dropdown)
    }
}
impl<T> Builder for DropdownButtonBuilder<T> {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
impl<T: 'static> Widget for DropdownButton<T> {
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let area = context.area();
        // It behaves like a button, and opens the menu when activated.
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
        let rect = context.area().content_rect;
        // It keeps its normal look while the menu is open: the menu shows that it is.
        let state = VisualState::new(self.state.into(), false);
        let foreground = context.draw_visual(VisualRole::BUTTON_DROPDOWN, state, rect);
        context.set_foreground(foreground);
    }
    fn focusable(&self) -> bool {
        true
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        use accessibility::accesskit::{Action, HasPopup, Role};
        node.set_role(Role::ComboBox);
        node.set_value(self.option_labels[self.selected_index].as_str());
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
impl<T: Clone + 'static> WidgetId<DropdownButton<T>> {
    fn hide_menu(&self, gui: &mut Gui) {
        let Some(dropdown) = gui.get_widget_mut(*self) else {
            return;
        };
        if let Some(menu) = dropdown.menu.take() {
            gui.remove_popup(menu);
            gui.delete(menu);
        }
    }
    /// Selects the option at `index` and shows its label, and returns the option. `None` if the dropdown has been
    /// deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    fn select(&self, gui: &mut Gui, index: usize) -> Option<T> {
        let dropdown = gui.get_widget_mut(*self)?;
        let count = dropdown.options.len();
        assert!(
            index < count,
            "dropdown index {index} is out of range for {count} options"
        );
        let value = dropdown.options[index].clone();
        dropdown.value = value.clone();
        dropdown.selected_index = index;
        let label = dropdown.label;
        let option_labels = dropdown.option_labels.clone();
        label.set_text(gui, &option_labels[index]);
        Some(value)
    }
    /// Replaces the options, each given with the label it is shown with, as to
    /// [`builder`](DropdownButton::builder). The first option equal to the selected one stays selected, wherever it is
    /// now, and if there is none, the first option is selected. The handler isn't called, since it is for the user's
    /// choices: if the selected option may be gone, ask for the [`value`](Self::value) afterwards.
    ///
    /// The menu closes if it is open. Does nothing if the options and labels are equal to the dropdown's, so an app can
    /// set them from its state in every frame, or if the dropdown has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if there are no options. When there is nothing to choose from, give an option that says so, or
    /// [hide](Gui::set_visibility) the dropdown.
    pub fn set_options<S>(&self, gui: &mut Gui, options: impl IntoIterator<Item = (T, S)>)
    where
        T: PartialEq,
        S: Into<String>,
    {
        let (options, labels): (Vec<T>, Vec<String>) = options
            .into_iter()
            .map(|(option, label)| (option, label.into()))
            .unzip();
        assert!(!options.is_empty(), "a dropdown needs at least one option");
        let Some(dropdown) = gui.get_widget(*self) else {
            return;
        };
        if dropdown.options == options && *dropdown.option_labels == labels {
            return;
        }
        let selected = options.iter().position(|option| *option == dropdown.value).unwrap_or(0);
        // Its items are the old options.
        self.hide_menu(gui);
        if let Some(dropdown) = gui.get_widget_mut(*self) {
            dropdown.options = options;
            dropdown.option_labels = Rc::new(labels);
        }
        self.select(gui, selected);
    }
    /// The selected option, or `None` if the dropdown has been deleted.
    pub fn value(&self, gui: &Gui) -> Option<T> {
        gui.get_widget(*self).map(|dropdown| dropdown.value.clone())
    }
    /// Selects the first option equal to `value`. Does nothing if no option is equal to it, or if the dropdown has
    /// been deleted. The handler isn't called: it is for the user's choices.
    pub fn set_value(&self, gui: &mut Gui, value: &T)
    where
        T: PartialEq,
    {
        let index = gui
            .get_widget(*self)
            .and_then(|dropdown| dropdown.options.iter().position(|option| option == value));
        if let Some(index) = index {
            self.set_selected_index(gui, index);
        }
    }
    /// Selects the option that `value` returns from the app's state, from now on: see [`Gui::follow_state`]. If no
    /// option is equal to it, the selected one stays.
    pub fn follow<A: 'static>(&self, gui: &mut Gui, value: impl Fn(&A) -> T + 'static)
    where
        T: PartialEq,
    {
        let id = *self;
        gui.follow_state(id, move |gui, state| id.set_value(gui, &value(state)));
    }
    /// The index of the selected option, or `None` if the dropdown has been deleted.
    pub fn selected_index(&self, gui: &Gui) -> Option<usize> {
        gui.get_widget(*self).map(|dropdown| dropdown.selected_index)
    }
    /// Selects the option at `index`. Does nothing if the dropdown has been deleted. The handler isn't called: it is
    /// for the user's choices.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn set_selected_index(&self, gui: &mut Gui, index: usize) {
        if self.selected_index(gui) != Some(index) {
            self.select(gui, index);
        }
    }
}
