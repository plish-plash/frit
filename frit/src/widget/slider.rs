use std::{collections::BTreeSet, ops::RangeInclusive, rc::Rc};

use crate::*;

/// A handle that slides along a track, selecting a number in a range.
///
/// Pressing anywhere on the track moves the handle to the pointer, and the handle follows the pointer until the
/// button is released, even outside the track. When focused, the arrow keys move it by a step, Page Up and Page Down by
/// a fifth of the range, and Home and End to either end. With a [step](SliderBuilder::step), the value snaps to it. The
/// handler is called with the new value whenever it changes. The value is shown beside the track with
/// [`SliderBuilder::show_value`]. Scroll areas use sliders as scrollbars, which aren't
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
    /// The value as text beside the track, if the slider shows it.
    shown_value: Option<ShownValue>,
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
            format: None,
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
            shown_value: None,
            grab: None,
        }
    }
    /// The node builder of a slider, at least [`MetricRole::CONTROL_HEIGHT`] in each direction.
    fn node_builder() -> NodeBuilder {
        NodeBuilder::new().metric_style(MetricStyle::square(MetricRole::CONTROL_HEIGHT))
    }

    /// Where the track is in `area`: all of it, or what the value's text and the space before it leave. The text is
    /// after a horizontal track, and below a vertical one, which is then no wider than its handle is long, centered
    /// over the text.
    fn track_rect(&self, area: &Area, theme: &Theme) -> PhysicalRect {
        let mut rect = area.content_rect;
        let Some(shown_value) = &self.shown_value else {
            return rect;
        };
        let text = shown_value.size + ShownValue::gap(theme, area.scale);
        if self.vertical {
            let width = control_height(theme, area.scale).min(rect.width());
            rect.origin.x += (rect.width() - width) / 2;
            rect.size = PhysicalSize::new(width, (rect.height() - text.height).max(0));
        } else {
            rect.size.width = (rect.width() - text.width).max(0);
        }
        rect
    }
    /// The length of the handle along the track. It is at least [`MetricRole::CONTROL_HEIGHT`] in `theme`, unless the
    /// track is shorter, as beside a text field one line tall.
    fn handle_size(&self, area: &Area, theme: &Theme) -> i32 {
        let track = self.track_rect(area, theme).size;
        let track = if self.vertical { track.height } else { track.width };
        // A scrollbar's handle is the visible fraction of the track; a plain slider's is square.
        let visible = self.scroll.as_ref().map_or(0.0, |scroll| {
            let (view, content) = if self.vertical {
                (scroll.view.get().height, scroll.content.get().height)
            } else {
                (scroll.view.get().width, scroll.content.get().width)
            };
            (view as f32 / content.max(1) as f32).min(1.0)
        });
        ((visible * track as f32) as i32)
            .max(control_height(theme, area.scale))
            .min(track)
    }

    /// Whether the value runs against the track's direction: a vertical slider has its minimum at the bottom. A
    /// scrollbar's value is the scroll position, so it has 0 at the top.
    fn inverted(&self) -> bool {
        self.vertical && self.scroll.is_none()
    }
    /// Where the handle is drawn in `area`, at the current value.
    fn handle_rect(&self, area: &Area, theme: &Theme) -> PhysicalRect {
        let handle_size = self.handle_size(area, theme);
        let rect = self.track_rect(area, theme);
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
    /// area. Returns whether the text that shows the value changed, so that the slider must be laid out again.
    fn set_value(&mut self, value: f64) -> bool {
        let value = self.constrain(value);
        match &self.scroll {
            Some(scroll) => scroll.set_position(value, self.vertical),
            None => self.value = value,
        }
        (self.shown_value.as_mut()).is_some_and(|shown_value| shown_value.show(value))
    }
    /// What `format` makes of values throughout the range, to reserve space for the widest. Texts that differ only in
    /// their digits are given once, with zeros for the digits, so that there are few to measure.
    fn sample_texts(&self, format: &FormatValue) -> BTreeSet<String> {
        const SAMPLES: u32 = 100;
        (0..=SAMPLES)
            .map(|sample| self.min + (self.max - self.min) * f64::from(sample) / f64::from(SAMPLES))
            .map(|value| format(self.constrain(value)).replace(|c: char| c.is_ascii_digit(), "0"))
            .collect()
    }
}

/// [`MetricRole::CONTROL_HEIGHT`] in physical pixels.
fn control_height(theme: &Theme, scale: ScaleFactor) -> i32 {
    (theme.metric(MetricRole::CONTROL_HEIGHT).unwrap_or(0.0).round() as i32).to_physical(scale)
}

/// Turns a slider's value into the text that shows it.
type FormatValue = Box<dyn Fn(f64) -> String>;

/// A slider's value as text beside its track.
struct ShownValue {
    format: FormatValue,
    text: TextLayout,
    /// The size of the widest text of any value, with the font and scale it was measured in, so that the track keeps
    /// its length while the value changes. `None` when it must be measured again.
    widest: Option<(Font, ScaleFactor, PhysicalSize)>,
    /// The space the text has, since the last measurement: the widest text's, or the text's own if that is larger.
    size: PhysicalSize,
}
impl ShownValue {
    fn new(format: FormatValue) -> Self {
        ShownValue {
            format,
            text: TextLayout::new(""),
            widest: None,
            size: PhysicalSize::zero(),
        }
    }
    /// The space between the track and the text, in both directions.
    fn gap(theme: &Theme, scale: ScaleFactor) -> PhysicalSize {
        let gap = theme.metric(MetricRole::SPACING_RELATED).unwrap_or(0.0).round() as i32;
        PhysicalSize::splat(gap.to_physical(scale))
    }
    /// Shows `value`. Returns whether the text changed.
    fn show(&mut self, value: f64) -> bool {
        let text = (self.format)(value);
        let changed = !self.text.is_plain_text(&text);
        if changed {
            self.text.set_text(&text);
        }
        changed
    }
    /// The size of the widest of `texts`, whose zeros stand for any digit: they are measured as the font's widest one.
    fn measure_widest(texts: BTreeSet<String>, theme: &Theme, font: Font, scale: ScaleFactor) -> PhysicalSize {
        let measure = |text: &str| TextLayout::new(text).layout(theme.font_system(), font, scale, None);
        // Ten of each, since a size is rounded to whole pixels.
        let widest_digit = ('0'..='9')
            .max_by_key(|digit| measure(&digit.to_string().repeat(10)).width)
            .unwrap_or('0');
        texts
            .iter()
            .map(|text| measure(&text.replace('0', &widest_digit.to_string())))
            .fold(PhysicalSize::zero(), PhysicalSize::max)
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
    format: Option<FormatValue>,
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
    /// Shows the value as text beside the track, or below it if the slider is vertical: what `format` makes of it, with
    /// its unit, such as `40%`, `10 minutes`, or a word for a value that means something else, such as `Never`. It
    /// follows the handle, and assistive technology reads it as the slider's value. The default is no text, for a
    /// slider whose effect is seen as it moves.
    ///
    /// The text is part of the slider, so a minimum size is that of the track and the text together. The space for it
    /// is as wide as the longest text in the range, so the track keeps its length while the value changes. `format` is
    /// called often, and must always give the same text for a value.
    ///
    /// The value isn't rounded to what is shown: give the slider a [`step`](Self::step) for that.
    ///
    /// ```no_run
    /// # use frit::*;
    /// # fn example(gui: &mut Gui) -> WidgetId<Slider> {
    /// Slider::builder("Volume", 0.0..=100.0)
    ///     .step(1.0)
    ///     .show_value(|volume| format!("{volume}%"))
    ///     .build(gui, |_context, volume| {
    ///         println!("The volume is now {volume}%")
    ///     })
    /// # }
    /// ```
    pub fn show_value(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Some(Box::new(format));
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
            shown_value: self.format.map(ShownValue::new),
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
    fn framing(&self) -> Framing {
        // A scrollbar is along the edge of what it scrolls.
        if self.scroll.is_some() {
            Framing::Line
        } else {
            Framing::Content
        }
    }
    fn theme_changed(&mut self, _theme: &Theme) {
        if let Some(shown_value) = &mut self.shown_value {
            shown_value.text.invalidate();
            shown_value.widest = None;
        }
    }
    fn measure(&mut self, _available_space: PhysicalSizeLimit, context: &mut LayoutContext) -> PhysicalSize {
        // A slider's size comes from its metric style, which is the least its track has, with the value's text beside
        // it. A scrollbar is [`MetricRole::SCROLLBAR_WIDTH`] thick, which the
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
            None => self.measure_with_value(context),
        }
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let area = context.area();
        let rect = self.track_rect(area, context.theme());
        let state_input = self.state.handle_input(input, rect);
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
        let track_rect = self.track_rect(area, context.theme());
        let handle_rect = self.handle_rect(area, context.theme());
        // The track is in its normal look, or disabled with the slider. A scrollbar's is square.
        let track = if self.scroll.is_some() {
            VisualRole::TRACK_SCROLLBAR
        } else {
            VisualRole::TRACK
        };
        context.draw_visual(track, VisualState::default(), track_rect);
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
        if let Some(shown_value) = &self.shown_value {
            // At the end of its space, so that a unit after the number stays in place, or centered below the track.
            let rect = area.content_rect;
            let size = shown_value.text.size();
            let origin = if self.vertical {
                PhysicalPoint::new(
                    rect.min_x() + (rect.width() - size.width) / 2,
                    rect.max_y() - size.height,
                )
            } else {
                PhysicalPoint::new(
                    rect.max_x() - size.width,
                    rect.min_y() + (rect.height() - size.height) / 2,
                )
            };
            let foreground = context.foreground();
            context.renderer().draw_text(&shown_value.text, origin, foreground);
        }
    }
    fn focusable(&self) -> bool {
        self.scroll.is_none()
    }
    /// Around the track, which is what the user moves the handle on.
    fn focus_rect(&self, area: &Area, theme: &Theme) -> PhysicalRect {
        self.track_rect(area, theme)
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
        if let Some(shown_value) = &self.shown_value {
            node.set_value(shown_value.text.text());
        }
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
    /// The size of a slider that isn't a scrollbar: nothing of its own without a value to show, since its metric style
    /// gives it a minimum size, or else the shortest track with the value's text beside it.
    fn measure_with_value(&mut self, context: &mut LayoutContext) -> PhysicalSize {
        let Some(mut shown_value) = self.shown_value.take() else {
            return PhysicalSize::zero();
        };
        let (theme, scale) = (context.theme(), context.scale());
        let font = crate::theme::font(theme, FontRole::BODY);
        let widest = match shown_value.widest {
            Some((widest_font, widest_scale, size)) if (widest_font, widest_scale) == (font, scale) => size,
            _ => ShownValue::measure_widest(self.sample_texts(&shown_value.format), theme, font, scale),
        };
        shown_value.widest = Some((font, scale, widest));
        shown_value.size = (shown_value.text)
            .layout(theme.font_system(), font, scale, None)
            .max(widest);
        let track = control_height(theme, scale);
        let text = shown_value.size;
        let gap = ShownValue::gap(theme, scale);
        self.shown_value = Some(shown_value);
        if self.vertical {
            PhysicalSize::new(track.max(text.width), track + gap.height + text.height)
        } else {
            PhysicalSize::new(track + gap.width + text.width, track.max(text.height))
        }
    }
    /// Moves the handle to `value`, clamped and snapped, and calls the handler if the value changed.
    fn change_value(&mut self, value: f64, context: &mut InputContext) {
        let value = self.constrain(value);
        if value != self.value() {
            if self.set_value(value) {
                context.request_layout();
            }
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
        let text_changed = (gui.get_widget_mut(*self)).is_some_and(|slider| slider.set_value(value));
        if text_changed {
            gui.request_layout(*self);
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
