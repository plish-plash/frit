use std::{ops::RangeInclusive, rc::Rc};

use crate::*;

/// A handle that slides along a track, selecting a number in a range.
///
/// Pressing anywhere on the track moves the handle to the pointer, and the handle follows the pointer until the
/// button is released, even outside the track. When focused, the arrow keys move it by a step, Page Up and Page Down by
/// a fifth of the range, and Home and End to either end. With a [step](SliderBuilder::step), the value snaps to it. The
/// handler is called with the new value whenever it changes. Scroll areas use sliders as scrollbars, which aren't
/// focusable: the scroll area handles the keys. Create one with [`Slider::builder`].
pub struct Slider {
    vertical: bool,
    min: f64,
    max: f64,
    /// What the value snaps to, counted from `min`; `None` for any value.
    step: Option<f64>,
    value: f64,
    scroll: Option<Rc<ScrollState>>,
    state: ButtonState,
    on_changed: Option<EventFn<f64, Slider>>,
    /// While the handle is dragged, how far from its start (along the track) it was grabbed, so that spot stays under
    /// the pointer.
    grab: Option<i32>,
}

impl Slider {
    /// A builder for a horizontal slider for a number in `range`, starting at its start, with any value in it (no
    /// step), at least [`MetricRole::CONTROL_HEIGHT`] in each direction. A slider has no text of its own, so `name` is
    /// what assistive technology reads for it, usually the same as the text next to it.
    ///
    /// # Panics
    ///
    /// Panics if the range is empty or not finite.
    pub fn builder(name: &str, range: RangeInclusive<f64>) -> SliderBuilder {
        let (min, max) = range.into_inner();
        assert!(
            min.is_finite() && max.is_finite() && min < max,
            "a slider's range must be finite and not empty, not {min}..={max}"
        );
        SliderBuilder {
            node: Self::node_builder().name(name),
            vertical: false,
            min,
            max,
            step: None,
            value: min,
        }
    }
    /// A scrollbar for the scroll area that shares `scroll`. Its value is the area's scroll position on its axis, from
    /// 0 to 1, and its handle shows how much of the content is visible.
    pub(crate) fn new_scrollbar(vertical: bool, scroll: Rc<ScrollState>) -> Self {
        Slider {
            vertical,
            min: 0.0,
            max: 1.0,
            step: None,
            value: 0.0,
            scroll: Some(scroll),
            state: ButtonState::Normal,
            on_changed: None,
            grab: None,
        }
    }
    /// The node builder of a slider, at least [`MetricRole::CONTROL_HEIGHT`] in each direction.
    fn node_builder() -> NodeBuilder {
        NodeBuilder::new().metric_style(MetricStyle::square(MetricRole::CONTROL_HEIGHT))
    }

    /// The length of the handle along the track. It is at least [`MetricRole::CONTROL_HEIGHT`] in `theme`.
    fn handle_size(&self, area: &Area, theme: &Theme) -> i32 {
        let track = if self.vertical {
            area.content_rect.size.height
        } else {
            area.content_rect.size.width
        };
        // A scrollbar's handle is the visible fraction of the track; a plain slider's is square.
        let visible = self.scroll.as_ref().map_or(0.0, |scroll| {
            let (view, content) = if self.vertical {
                (scroll.view.get().height, scroll.content.get().height)
            } else {
                (scroll.view.get().width, scroll.content.get().width)
            };
            (view as f32 / content.max(1) as f32).min(1.0)
        });
        let min_length = theme.metric(MetricRole::CONTROL_HEIGHT).unwrap_or(0.0).round() as i32;
        ((visible * track as f32) as i32).max(min_length.to_physical(area.scale))
    }

    /// Whether the value runs against the track's direction: a vertical slider has its minimum at the bottom. A
    /// scrollbar's value is the scroll position, so it has 0 at the top.
    fn inverted(&self) -> bool {
        self.vertical && self.scroll.is_none()
    }
    /// Where the handle is drawn in `area`, at the current value.
    fn handle_rect(&self, area: &Area, theme: &Theme) -> PhysicalRect {
        let handle_size = self.handle_size(area, theme);
        let rect = area.content_rect;
        let travel = if self.vertical { rect.height() } else { rect.width() } - handle_size;
        let fraction = (self.value() - self.min) / (self.max - self.min);
        let fraction = if self.inverted() { 1.0 - fraction } else { fraction };
        let offset = (fraction * travel.max(0) as f64) as i32;
        if self.vertical {
            PhysicalRect::new(
                PhysicalPoint::new(rect.min_x(), rect.min_y() + offset),
                PhysicalSize::new(rect.width(), handle_size),
            )
        } else {
            PhysicalRect::new(
                PhysicalPoint::new(rect.min_x() + offset, rect.min_y()),
                PhysicalSize::new(handle_size, rect.height()),
            )
        }
    }
    /// How far the arrow keys move the value: the step, or a twentieth of the range without one.
    fn key_step(&self) -> f64 {
        self.step.unwrap_or((self.max - self.min) / 20.0)
    }
    /// How far Page Up and Page Down move the value: a fifth of the range, in whole key steps.
    fn page_step(&self) -> f64 {
        let key_step = self.key_step();
        ((self.max - self.min) / 5.0 / key_step).round().max(1.0) * key_step
    }
    /// `value` clamped to the range and snapped to the step. The end of the range is always a value, even when the
    /// range isn't a whole number of steps.
    fn constrain(&self, value: f64) -> f64 {
        let value = value.clamp(self.min, self.max);
        match self.step {
            Some(step) if value < self.max => (self.min + ((value - self.min) / step).round() * step).min(self.max),
            _ => value,
        }
    }
    /// The value. For a scrollbar, the scroll position on its axis, from 0 to 1.
    pub(crate) fn value(&self) -> f64 {
        match &self.scroll {
            Some(scroll) if self.vertical => scroll.position().y,
            Some(scroll) => scroll.position().x,
            None => self.value,
        }
    }
    /// Moves the handle to `value`, clamped and snapped, without calling the handler. For a scrollbar, this scrolls the
    /// area.
    fn set_value(&mut self, value: f64) {
        let value = self.constrain(value);
        match &self.scroll {
            Some(scroll) => scroll.set_position(value, self.vertical),
            None => self.value = value,
        }
    }
}
/// Builds a [`Slider`]. Create one with [`Slider::builder`].
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui) -> WidgetId<Slider> {
/// Slider::builder("Autosave every", 1.0..=60.0)
///     .step(1.0)
///     .value(10.0)
///     .build(gui, |_context, minutes| {
///         println!("Autosave every {minutes} minutes")
///     })
/// # }
/// ```
#[must_use]
pub struct SliderBuilder {
    node: NodeBuilder,
    vertical: bool,
    min: f64,
    max: f64,
    step: Option<f64>,
    value: f64,
}

impl SliderBuilder {
    /// Makes the slider vertical, with the start of its range at the bottom, so that Up raises the value. The default
    /// is horizontal, with the start at the left.
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }
    /// Makes the value snap to `step`, counted from the start of the range, and the arrow keys move it by one step. The
    /// end of the range is a value too, even if the range isn't a whole number of steps. The default is no step: any
    /// value in the range, and the arrow keys move it by a twentieth of the range.
    ///
    /// # Panics
    ///
    /// Panics if `step` isn't positive and finite.
    pub fn step(mut self, step: f64) -> Self {
        assert!(
            step.is_finite() && step > 0.0,
            "a slider's step must be positive, not {step}"
        );
        self.step = Some(step);
        self
    }
    /// Sets the value the slider starts at, clamped to the range and snapped to the step. The default is the start of
    /// the range.
    pub fn value(mut self, value: f64) -> Self {
        self.value = value;
        self
    }
    /// Creates the slider, which calls `on_changed` with the new value whenever the user moves it.
    pub fn build<F>(self, gui: &mut Gui, on_changed: F) -> WidgetId<Slider>
    where
        F: Fn(EventContext<Slider>, f64) + 'static,
    {
        let mut slider = Slider {
            vertical: self.vertical,
            min: self.min,
            max: self.max,
            step: self.step,
            value: self.min,
            scroll: None,
            state: ButtonState::Normal,
            on_changed: Some(EventFn::new(on_changed)),
            grab: None,
        };
        slider.set_value(self.value);
        self.node.build_widget(gui, slider)
    }
}
impl Builder for SliderBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}

impl Widget for Slider {
    fn measure(&mut self, _available_space: PhysicalSizeLimit, context: &mut LayoutContext) -> PhysicalSize {
        // A slider's size comes from its metric style. A scrollbar is [`MetricRole::SCROLLBAR_WIDTH`] thick, which the
        // scroll area's layout leaves beside the content while it shows the scrollbar; the scroll area is long enough
        // for its handle.
        match &self.scroll {
            Some(_) => {
                let width = ScrollState::bar_width(context);
                if self.vertical {
                    PhysicalSize::new(width, 0)
                } else {
                    PhysicalSize::new(0, width)
                }
            }
            None => PhysicalSize::zero(),
        }
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let area = context.area();
        let state_input = self.state.handle_input(input, area.content_rect);
        if state_input.changed {
            context.request_redraw();
        }
        if input.focused
            && self.scroll.is_none()
            && let Some(key) = input.event.key()
        {
            let value = self.value();
            let new_value = if key.is_press(Key::ArrowLeft) || key.is_press(Key::ArrowDown) {
                value - self.key_step()
            } else if key.is_press(Key::ArrowRight) || key.is_press(Key::ArrowUp) {
                value + self.key_step()
            } else if key.is_press(Key::PageDown) {
                value - self.page_step()
            } else if key.is_press(Key::PageUp) {
                value + self.page_step()
            } else if key.is_press(Key::Home) {
                self.min
            } else if key.is_press(Key::End) {
                self.max
            } else {
                return state_input.action;
            };
            self.change_value(new_value, context);
            return InputAction::Block;
        }
        let rect = area.content_rect;
        let along = |point: PhysicalPoint| if self.vertical { point.y } else { point.x };
        if state_input.action == InputAction::Block && input.event.is_primary_down() {
            // Grabbing the handle keeps the spot grabbed under the pointer; a press on the track away from it brings
            // the handle's middle to the pointer.
            let handle = self.handle_rect(area, context.theme());
            let handle_size = self.handle_size(area, context.theme());
            let grabbed = along(input.pointer) - along(handle.origin);
            self.grab = Some(if (0..handle_size).contains(&grabbed) {
                grabbed
            } else {
                handle_size / 2
            });
        } else if input.event.is_primary_up() {
            self.grab = None;
        }
        let dragging = input.captured || (input.event.is_primary_down() && !input.blocked);
        if let Some(grab) = self.grab
            && dragging
        {
            let handle_size = self.handle_size(area, context.theme());
            let (position, travel) = if self.vertical {
                (input.pointer.y - rect.origin.y, rect.size.height - handle_size)
            } else {
                (input.pointer.x - rect.origin.x, rect.size.width - handle_size)
            };
            // With no room for the handle to move, the only value is the start of the range.
            let fraction = if travel > 0 {
                ((position - grab) as f64 / travel as f64).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let fraction = if self.inverted() && travel > 0 {
                1.0 - fraction
            } else {
                fraction
            };
            self.change_value(self.min + fraction * (self.max - self.min), context);
        }
        state_input.action
    }
    fn draw(&mut self, context: &mut DrawContext) {
        let area = context.area();
        let handle_rect = self.handle_rect(area, context.theme());
        // The track is in its normal look, or disabled with the slider. A scrollbar's is square.
        let track = if self.scroll.is_some() {
            VisualRole::TRACK_SCROLLBAR
        } else {
            VisualRole::TRACK
        };
        context.draw_visual(track, VisualState::default(), area.content_rect);
        let handle_state = VisualState::new(self.state.into(), false);
        context.draw_visual(VisualRole::BUTTON_HANDLE, handle_state, handle_rect);
        // A slider's handle has grip lines across the way it moves, in the handle's state so that they dim with it, and
        // it reads as something to drag. A scrollbar's handle shows how much is visible, and stays plain.
        if self.scroll.is_none() {
            let grip = if self.vertical {
                VisualRole::GRIP_COLUMN
            } else {
                VisualRole::GRIP
            };
            context.draw_visual(grip, handle_state, handle_rect);
        }
    }
    fn focusable(&self) -> bool {
        self.scroll.is_none()
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        use accessibility::accesskit::{Action, Orientation, Role};
        node.set_role(if self.scroll.is_some() {
            Role::ScrollBar
        } else {
            Role::Slider
        });
        node.set_orientation(if self.vertical {
            Orientation::Vertical
        } else {
            Orientation::Horizontal
        });
        node.set_numeric_value(self.value());
        node.set_min_numeric_value(self.min);
        node.set_max_numeric_value(self.max);
        node.set_numeric_value_step(self.key_step());
        if self.focusable() {
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
            node.add_action(Action::SetValue);
        }
    }
    fn accessibility_action(
        &mut self,
        request: &accessibility::accesskit::ActionRequest,
        context: &mut InputContext,
    ) -> bool {
        use accessibility::accesskit::{Action, ActionData};
        if !self.focusable() {
            return false;
        }
        let value = self.value();
        let new_value = match (request.action, &request.data) {
            (Action::Increment, _) => value + self.key_step(),
            (Action::Decrement, _) => value - self.key_step(),
            (Action::SetValue, Some(ActionData::NumericValue(new_value))) => *new_value,
            _ => return false,
        };
        self.change_value(new_value, context);
        true
    }
}
impl Slider {
    /// Moves the handle to `value`, clamped and snapped, and calls the handler if the value changed.
    fn change_value(&mut self, value: f64, context: &mut InputContext) {
        let value = self.constrain(value);
        if value != self.value() {
            self.set_value(value);
            if let Some(on_changed) = &self.on_changed {
                context.queue(on_changed, value);
            }
            context.request_redraw();
        }
    }
}
impl WidgetId<Slider> {
    /// The value. `0` if the slider has been deleted.
    pub fn value(&self, gui: &Gui) -> f64 {
        gui.get_widget(*self).map(|slider| slider.value()).unwrap_or(0.0)
    }
    /// Moves the handle to `value`, clamped to the range and snapped to the step, without calling the handler. Does
    /// nothing if the handle is there already, or if the slider has been deleted.
    pub fn set_value(&self, gui: &mut Gui, value: f64) {
        if (gui.get_widget(*self)).is_none_or(|slider| slider.value() == slider.constrain(value)) {
            return;
        }
        if let Some(slider) = gui.get_widget_mut(*self) {
            slider.set_value(value);
        }
    }
    /// Shows `value`, a number of the app's state, from now on: see [`Gui::follow_state`]. While the user drags the
    /// handle, it stays under the pointer, and shows the state again when it is released.
    pub fn follow<A: 'static, V: Into<f64>>(&self, gui: &mut Gui, value: impl Fn(&A) -> V + 'static) {
        let id = *self;
        gui.follow_state(id, move |gui, state| {
            if gui.pointer_capture() != Some(id.into()) {
                id.set_value(gui, value(state).into());
            }
        });
    }
}
