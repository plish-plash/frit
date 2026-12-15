use crate::*;

/// How far a task has got, from 0 (not started) to 1 (done): a bar that fills a track from its start.
///
/// It isn't interactive, so it isn't focusable. Create one with [`ProgressBar::builder`], and change the progress with
/// [`set_value`](WidgetId::<ProgressBar>::set_value). A bar for a task whose length isn't known, which moves to show
/// that work is going on, is planned.
pub struct ProgressBar {
    value: f64,
}

impl ProgressBar {
    /// A builder for a progress bar at 0, at least [`MetricRole::CONTROL_HEIGHT`] in each direction. A progress bar has
    /// no text of its own, so `name` is what assistive technology reads for it, such as the name of the task.
    pub fn builder(name: &str) -> ProgressBarBuilder {
        ProgressBarBuilder {
            node: NodeBuilder::new()
                .metric_style(MetricStyle::square(MetricRole::CONTROL_HEIGHT))
                .name(name),
            value: 0.0,
        }
    }
    /// Where the bar is drawn over `track`: from its start, as long as the progress, but at least as long as the track
    /// is tall, so that its rounded ends keep their shape. `None` at 0.
    pub(crate) fn bar_rect(&self, track: PhysicalRect) -> Option<PhysicalRect> {
        if self.value <= 0.0 {
            return None;
        }
        let width = (self.value * track.width() as f64).round() as i32;
        let width = width.max(track.height()).min(track.width());
        Some(PhysicalRect::new(
            track.origin,
            PhysicalSize::new(width, track.height()),
        ))
    }
}
impl Widget for ProgressBar {
    fn draw(&mut self, context: &mut DrawContext) {
        let track = context.area().content_rect;
        context.draw_visual(VisualRole::TRACK_PROGRESS, VisualState::default(), track);
        if let Some(bar) = self.bar_rect(track) {
            context.draw_visual(VisualRole::PROGRESS, VisualState::default(), bar);
        }
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        // As a percentage, which is how screen readers announce progress.
        let percent = (self.value * 100.0).round();
        node.set_role(accessibility::accesskit::Role::ProgressIndicator);
        node.set_numeric_value(percent);
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(100.0);
        node.set_value(format!("{percent}%"));
    }
}
impl WidgetId<ProgressBar> {
    /// The progress, from 0 to 1. `0.0` if the progress bar has been deleted.
    pub fn value(&self, gui: &Gui) -> f64 {
        gui.get_widget(*self).map_or(0.0, |bar| bar.value)
    }
    /// Sets the progress, clamped to 0 to 1. Does nothing if the progress bar has been deleted.
    pub fn set_value(&self, gui: &mut Gui, value: f64) {
        if let Some(bar) = gui.get_widget_mut(*self) {
            bar.value = value.clamp(0.0, 1.0);
        }
    }
}

/// Builds a [`ProgressBar`]. Create one with [`ProgressBar::builder`].
///
/// In a column, a progress bar stretches to the column's width; in a row, give it [`Style::grow`] to fill the space
/// left.
///
/// ```no_run
/// # use silica_gui::*;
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
    value: f64,
}

impl ProgressBarBuilder {
    /// Sets the progress it starts at, clamped to 0 to 1. The default is 0.
    pub fn value(mut self, value: f64) -> Self {
        self.value = value.clamp(0.0, 1.0);
        self
    }
    /// Creates the progress bar.
    pub fn build(self, gui: &mut Gui) -> WidgetId<ProgressBar> {
        self.node.build_widget(gui, ProgressBar { value: self.value })
    }
}
impl Builder for ProgressBarBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
