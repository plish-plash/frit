use std::{cell::Cell, ops::RangeInclusive};

use crate::*;

/// A field for a number in a range: a text field with small up and down buttons at its right.
///
/// The user types a number, or steps it with the buttons, with the arrow keys (Page Up and Page Down step ten times as
/// far), or with the mouse wheel while the spin box has the focus, so that scrolling past it never changes it. What is
/// typed is committed when Enter is pressed, when the field loses the focus, or when the value is stepped: a number is
/// rounded to the spin box's decimals and clamped to its range, and anything else is replaced by the value before.
/// Enter then goes on to the default button, so it also confirms the form or dialog the spin box is in. The handler is
/// called with each committed value that differs from the one before, not for every key typed.
///
/// The buttons step when pressed, and repeat while they are held. Create one with [`SpinBox::builder`].
pub struct SpinBox {
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    decimals: u32,
    /// The text field inside it, set once it is built.
    field: Option<WidgetId<TextField>>,
    change: EventFn<Change, SpinBox>,
    on_changed: EventFn<f64, SpinBox>,
    /// Wheel movement, in lines, that hasn't added up to a step yet.
    wheel_lines: f32,
}

/// A change to a spin box's value, queued by the spin box, its buttons or its text field.
#[derive(Clone, Copy, Debug)]
enum Change {
    /// Commits what is typed, then steps by this many steps.
    Step(i32),
    /// Sets the value, as assistive technology does.
    Set(f64),
}

impl SpinBox {
    /// A builder for a spin box named `name`, for a number in `range`, starting at its start, stepped by 1 and shown
    /// without decimals. `name` is what assistive technology reads for it, usually the same as the text next to it.
    ///
    /// # Panics
    ///
    /// Panics if the range is empty or not finite.
    pub fn builder(name: &str, range: RangeInclusive<f64>) -> SpinBoxBuilder {
        let (min, max) = range.into_inner();
        assert!(
            min.is_finite() && max.is_finite() && min <= max,
            "a spin box's range must be finite and not empty, not {min}..={max}"
        );
        SpinBoxBuilder {
            node: NodeBuilder::new().name(name),
            name: name.to_string(),
            min,
            max,
            value: min,
            step: 1.0,
            decimals: 0,
        }
    }
    /// `value` rounded to the decimals and clamped to the range.
    fn normalize(&self, value: f64) -> f64 {
        let factor = 10f64.powi(self.decimals as i32);
        ((value * factor).round() / factor).clamp(self.min, self.max)
    }
    /// `value` as the field shows it.
    fn format(&self, value: f64) -> String {
        format!("{value:.*}", self.decimals as usize)
    }
    /// The number typed in `text`, or `None` if it isn't one.
    fn parse(text: &str) -> Option<f64> {
        text.trim().parse::<f64>().ok().filter(|value| value.is_finite())
    }
    /// The internal event that applies a [`Change`], committing what is typed and calling the handler if the value
    /// changes.
    fn change_event() -> EventFn<Change, SpinBox> {
        EventFn::new(|mut context: EventContext<SpinBox>, change| {
            let spin = context.widget();
            if let Some((value, on_changed)) = spin.apply(context.gui(), change) {
                context.executor().queue_from(spin, &on_changed, value);
            }
        })
    }
}
impl Widget for SpinBox {
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        // The text field passes the keys it doesn't use to the spin box around it.
        if input.focus_within
            && let Some(key) = input.event.key()
        {
            let steps = [
                (Key::ArrowUp, 1),
                (Key::ArrowDown, -1),
                (Key::PageUp, 10),
                (Key::PageDown, -10),
            ]
            .into_iter()
            .find(|(step_key, _)| key.is_press(*step_key));
            if let Some((_, steps)) = steps {
                context.queue(&self.change, Change::Step(steps));
                return InputAction::Block;
            }
            // Enter commits what is typed, and then goes on to the default button, as it does from a text field.
            if key.is_first_press(Key::Enter) && key.modifiers == Modifiers::NONE {
                context.queue(&self.change, Change::Step(0));
            }
        }
        InputAction::Pass
    }
    fn wheel(&mut self, delta: WheelDelta, context: &mut InputContext) -> bool {
        // Only while it has the focus, so that scrolling past it never changes it.
        if !context.focus_within() {
            return false;
        }
        let line = ScrollArea::LINE_HEIGHT.to_physical(context.area().scale);
        // Positive deltas scroll up, which steps the value up.
        self.wheel_lines += match delta {
            WheelDelta::Lines(lines) => lines.y,
            WheelDelta::Pixels(pixels) => pixels.y / line,
        };
        let steps = self.wheel_lines.trunc();
        if steps != 0.0 {
            self.wheel_lines -= steps;
            context.queue(&self.change, Change::Step(steps as i32));
        }
        true
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn shows_focus_for_descendants(&self) -> bool {
        true
    }
    fn focus_role(&self) -> VisualRole {
        VisualRole::FOCUS_SQUARE_FIELD
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        use accessibility::accesskit::{Action, Role};
        node.set_role(Role::SpinButton);
        node.set_numeric_value(self.value);
        node.set_min_numeric_value(self.min);
        node.set_max_numeric_value(self.max);
        node.set_numeric_value_step(self.step);
        node.set_value(self.format(self.value));
        node.add_action(Action::Increment);
        node.add_action(Action::Decrement);
        node.add_action(Action::SetValue);
    }
    fn accessibility_action(
        &mut self,
        request: &accessibility::accesskit::ActionRequest,
        context: &mut InputContext,
    ) -> bool {
        use accessibility::accesskit::{Action, ActionData};
        let change = match (request.action, &request.data) {
            (Action::Increment, _) => Change::Step(1),
            (Action::Decrement, _) => Change::Step(-1),
            (Action::SetValue, Some(ActionData::NumericValue(value))) => Change::Set(*value),
            (Action::SetValue, Some(ActionData::Value(text))) => match Self::parse(text) {
                Some(value) => Change::Set(value),
                None => return false,
            },
            _ => return false,
        };
        context.queue(&self.change, change);
        true
    }
}
impl WidgetId<SpinBox> {
    /// The value. `0.0` if the spin box has been deleted.
    pub fn value(&self, gui: &Gui) -> f64 {
        gui.get_widget(*self).map_or(0.0, |spin| spin.value)
    }
    /// Sets the value, rounded to the spin box's decimals and clamped to its range, without calling the handler.
    /// Replaces anything typed but not committed. Does nothing if the spin box has been deleted.
    pub fn set_value(&self, gui: &mut Gui, value: f64) {
        self.update(gui, value);
    }
    /// Shows `value`, a number of the app's state, from now on: see [`Gui::follow_state`]. What the user typed and
    /// hasn't committed yet stays, unless the number in the state changes meanwhile.
    pub fn follow<A: 'static, V: Into<f64>>(&self, gui: &mut Gui, value: impl Fn(&A) -> V + 'static) {
        let id = *self;
        let last = Cell::new(None);
        gui.follow_state(id, move |gui, state| {
            let value = value(state).into();
            let changed = last.replace(Some(value)) != Some(value);
            if changed || !id.is_typing(gui) {
                id.set_value(gui, value);
            }
        });
    }
    /// Whether the user typed something that isn't committed yet.
    fn is_typing(&self, gui: &Gui) -> bool {
        gui.get_widget(*self).is_some_and(|spin| {
            let text = spin.field.map(|field| field.text(gui));
            text.is_some_and(|text| text != spin.format(spin.value))
        })
    }
    /// Sets the value to `value`, normalized, and shows it in the field. Returns the new value and the handler if the
    /// value changed.
    fn update(&self, gui: &mut Gui, value: f64) -> Option<(f64, EventFn<f64, SpinBox>)> {
        let spin = gui.get_widget(*self)?;
        let value = spin.normalize(value);
        let changed = value != spin.value;
        let (text, field, on_changed) = (spin.format(value), spin.field, spin.on_changed.clone());
        if changed && let Some(spin) = gui.get_widget_mut(*self) {
            spin.value = value;
        }
        if let Some(field) = field {
            field.set_text(gui, &text);
        }
        changed.then_some((value, on_changed))
    }
    /// Applies `change`, starting from what is typed if it is a number, or else from the value. Returns the new value
    /// and the handler if the value changed.
    fn apply(&self, gui: &mut Gui, change: Change) -> Option<(f64, EventFn<f64, SpinBox>)> {
        let spin = gui.get_widget(*self)?;
        let typed = spin.field.and_then(|field| SpinBox::parse(&field.text(gui)));
        let base = typed.unwrap_or(spin.value);
        let target = match change {
            Change::Step(steps) => base + steps as f64 * spin.step,
            Change::Set(value) => value,
        };
        self.update(gui, target)
    }
}

/// Builds a [`SpinBox`]. Create one with [`SpinBox::builder`].
///
/// The builder's style is the spin box's frame, which is drawn as a [`SurfaceRole::FIELD`] and is at least
/// [`MetricRole::SPIN_MIN_WIDTH`] wide. The builder arranges the text field and the buttons inside it, so the style's
/// direction is replaced.
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui) -> WidgetId<SpinBox> {
/// SpinBox::builder("Opacity", 0.0..=1.0)
///     .value(0.5)
///     .step(0.05)
///     .decimals(2)
///     .build(gui, |_context, opacity| {
///         println!("The opacity is now {opacity}")
///     })
/// # }
/// ```
#[must_use]
pub struct SpinBoxBuilder {
    node: NodeBuilder,
    name: String,
    min: f64,
    max: f64,
    value: f64,
    step: f64,
    decimals: u32,
}

impl SpinBoxBuilder {
    /// Sets the value the spin box starts with, rounded to its decimals and clamped to its range. The default is the
    /// start of the range.
    pub fn value(mut self, value: f64) -> Self {
        self.value = value;
        self
    }
    /// Sets how far the buttons, the arrow keys and the wheel step the value. The default is 1.
    ///
    /// # Panics
    ///
    /// Panics if `step` isn't positive and finite.
    pub fn step(mut self, step: f64) -> Self {
        assert!(
            step.is_finite() && step > 0.0,
            "a spin box's step must be positive, not {step}"
        );
        self.step = step;
        self
    }
    /// Sets how many decimals the value has: it is rounded to them, and shown with them. The default is 0, for whole
    /// numbers.
    pub fn decimals(mut self, decimals: u32) -> Self {
        self.decimals = decimals;
        self
    }
    /// Creates the spin box, which calls `on_changed` with each value the user commits that differs from the one
    /// before.
    pub fn build<F>(self, gui: &mut Gui, on_changed: F) -> WidgetId<SpinBox>
    where
        F: Fn(EventContext<SpinBox>, f64) + 'static,
    {
        let change = SpinBox::change_event();
        let spin = self
            .node
            .surface(SurfaceRole::FIELD)
            .metric_style(MetricStyle {
                min_width: Some(MetricRole::SPIN_MIN_WIDTH),
                ..Default::default()
            })
            .modify_style(|style| style.direction = Direction::Row)
            .build_widget(
                gui,
                SpinBox {
                    value: f64::NAN,
                    min: self.min,
                    max: self.max,
                    step: self.step,
                    decimals: self.decimals,
                    field: None,
                    change: change.clone(),
                    on_changed: EventFn::new(on_changed),
                    wheel_lines: 0.0,
                },
            );
        // What is typed is committed when the field loses the focus: at once, so that an event queued after the focus
        // moved, such as confirming a form, finds the new value.
        let commit = move |mut context: EventContext<TextField>, _text: String| {
            if let Some((value, on_changed)) = spin.apply(context.gui(), Change::Step(0)) {
                context.executor().queue_from(spin, &on_changed, value);
            }
        };
        let field = TextField::builder(&self.name)
            .frameless()
            .grow()
            .on_focus_lost(commit)
            .build(gui, |_, _| {});
        let stepper = |gui: &mut Gui, up: bool| {
            let change = change.clone();
            let steps = if up { 1 } else { -1 };
            Button::stepper_builder(gui, up).build(gui, move |mut context| {
                context.executor().queue_from(spin, &change, Change::Step(steps));
            })
        };
        let (up, down) = (stepper(gui, true), stepper(gui, false));
        let buttons = NodeBuilder::new()
            .modify_style(|style| style.direction = Direction::Column)
            .child(up)
            .child(down)
            .build(gui);
        gui.add_child(spin, field);
        gui.add_child(spin, buttons);
        if let Some(widget) = gui.get_widget_mut(spin) {
            widget.field = Some(field);
        }
        // Normalizes the starting value and shows it in the field.
        spin.update(gui, self.value);
        spin
    }
}
impl Builder for SpinBoxBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
