use std::time::Duration;

use web_time::Instant;

use crate::*;

/// How long the bar of a task of unknown length stays in one place.
const STEP: Duration = Duration::from_millis(50);

/// How many steps that bar takes from one end of the track to the other.
const STEPS: u32 = 30;

/// How far a task has got, from 0 (not started) to 1 (done): a bar that fills a track from its start.
///
/// It isn't interactive, so it isn't focusable. Create one with [`ProgressBar::builder`], and change the progress with
/// [`set_value`](WidgetId::<ProgressBar>::set_value).
///
/// While it isn't known how far a task has got, such as a download whose size the server doesn't say, the bar is
/// *indeterminate* ([`ProgressBarBuilder::indeterminate`]): a short bar that moves from one end of the track to the
/// other and back, to show that work is going on. Once there is a progress to show, set it. Moving needs the host to
/// run widget timers ([`Gui::next_timer`]), and stops while the bar isn't shown.
pub struct ProgressBar {
    /// `None` while indeterminate.
    value: Option<f64>,
    /// When the bar was first drawn indeterminate, at the start of the track.
    moving_since: Option<Instant>,
}

impl ProgressBar {
    /// A builder for a progress bar at 0, at least [`MetricRole::CONTROL_HEIGHT`] in each direction. A progress bar has
    /// no text of its own, so `name` is what assistive technology reads for it, such as the name of the task.
    pub fn builder(name: &str) -> ProgressBarBuilder {
        ProgressBarBuilder {
            node: NodeBuilder::new()
                .metric_style(MetricStyle::square(MetricRole::CONTROL_HEIGHT))
                .name(name),
            value: Some(0.0),
        }
    }
    /// Where the bar is drawn over `track`: from its start, as long as the progress, but at least as long as the track
    /// is tall, so that its rounded ends keep their shape. `None` at 0.
    pub(crate) fn bar_rect(value: f64, track: PhysicalRect) -> Option<PhysicalRect> {
        if value <= 0.0 {
            return None;
        }
        let width = (value * track.width() as f64).round() as i32;
        let width = width.max(track.height()).min(track.width());
        Some(PhysicalRect::new(
            track.origin,
            PhysicalSize::new(width, track.height()),
        ))
    }
    /// Where the bar of a task of unknown length is drawn over `track` after it moved `steps` times: a quarter as long
    /// as the track, going to its end and back.
    pub(crate) fn moving_bar_rect(steps: u32, track: PhysicalRect) -> PhysicalRect {
        let width = (track.width() / 4).max(track.height()).min(track.width());
        let step = steps % (2 * STEPS);
        let step = step.min(2 * STEPS - step) as i32;
        let x = (track.width() - width) * step / STEPS as i32;
        PhysicalRect::new(
            track.origin + PhysicalVector::new(x, 0),
            PhysicalSize::new(width, track.height()),
        )
    }
}
impl Widget for ProgressBar {
    fn draw(&mut self, context: &mut DrawContext) {
        let track = context.area().content_rect;
        context.draw_visual(VisualRole::TRACK_PROGRESS, VisualState::default(), track);
        let bar = match self.value {
            Some(value) => Self::bar_rect(value, track),
            None => {
                let elapsed = self.moving_since.get_or_insert_with(Instant::now).elapsed().as_millis();
                let step = STEP.as_millis();
                let left = step - elapsed % step;
                context.request_timer(Duration::from_millis(left as u64));
                let steps = elapsed / step % (2 * STEPS as u128);
                Some(Self::moving_bar_rect(steps as u32, track))
            }
        };
        if let Some(bar) = bar {
            context.draw_visual(VisualRole::PROGRESS, VisualState::default(), bar);
        }
    }
    fn timer(&mut self, context: &mut InputContext) {
        if self.value.is_none() {
            context.request_redraw();
        }
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(accessibility::accesskit::Role::ProgressIndicator);
        // Without a value, assistive technology says that the progress isn't known.
        let Some(value) = self.value else {
            return;
        };
        // As a percentage, which is how screen readers announce progress.
        let percent = (value * 100.0).round();
        node.set_numeric_value(percent);
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(100.0);
        node.set_value(format!("{percent}%"));
    }
}
impl WidgetId<ProgressBar> {
    /// The progress, from 0 to 1. `None` while it is indeterminate, or if the progress bar has been deleted.
    pub fn value(&self, gui: &Gui) -> Option<f64> {
        gui.get_widget(*self).and_then(|bar| bar.value)
    }
    /// Sets the progress, clamped to 0 to 1, which an indeterminate bar then shows instead of moving. Does nothing if
    /// the progress bar has been deleted.
    pub fn set_value(&self, gui: &mut Gui, value: f64) {
        let value = Some(value.clamp(0.0, 1.0));
        if self.value(gui) != value
            && let Some(bar) = gui.get_widget_mut(*self)
        {
            bar.value = value;
            bar.moving_since = None;
        }
    }
    /// Shows the progress that `value` returns from the app's state, or while it returns `None`, is indeterminate, from
    /// now on: see [`Gui::follow_state`].
    pub fn follow<A: 'static, V: Into<Option<f64>>>(&self, gui: &mut Gui, value: impl Fn(&A) -> V + 'static) {
        let id = *self;
        gui.follow_state(id, move |gui, state| match value(state).into() {
            Some(value) => id.set_value(gui, value),
            None => id.set_indeterminate(gui),
        });
    }
    /// Makes the bar indeterminate, for when it isn't known how far the task has got, until the progress is
    /// [set](Self::set_value). One that already is goes on moving. Does nothing if the progress bar has been deleted.
    pub fn set_indeterminate(&self, gui: &mut Gui) {
        if self.value(gui).is_some()
            && let Some(bar) = gui.get_widget_mut(*self)
        {
            bar.value = None;
        }
    }
}

/// Builds a [`ProgressBar`]. Create one with [`ProgressBar::builder`].
///
/// In a column, a progress bar stretches to the column's width; in a row, give it [`Style::grow`] to fill the space
/// left.
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui) -> WidgetId<ProgressBar> {
/// // In a row, next to a label.
/// ProgressBar::builder("Download")
///     .value(0.25)
///     .grow()
///     .build(gui)
/// # }
/// ```
#[must_use]
pub struct ProgressBarBuilder {
    node: NodeBuilder,
    value: Option<f64>,
}

impl ProgressBarBuilder {
    /// Sets the progress it starts at, clamped to 0 to 1. The default is 0.
    pub fn value(mut self, value: f64) -> Self {
        self.value = Some(value.clamp(0.0, 1.0));
        self
    }
    /// Starts it indeterminate, moving to show that work is going on, until its progress is
    /// [set](WidgetId::<ProgressBar>::set_value): for a task that doesn't know yet, or at all, how long it is.
    pub fn indeterminate(mut self) -> Self {
        self.value = None;
        self
    }
    /// Creates the progress bar.
    pub fn build(self, gui: &mut Gui) -> WidgetId<ProgressBar> {
        self.node.build_widget(
            gui,
            ProgressBar {
                value: self.value,
                moving_since: None,
            },
        )
    }
}
impl Builder for ProgressBarBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
