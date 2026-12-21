use crate::*;

/// A control whose name is on its own node, so a [`Form`] can show the name as the control's label.
///
/// Implemented by the controls whose builders take a name: [`TextField`] (password fields too), [`SpinBox`],
/// [`Slider`], [`DropdownButton`], [`SegmentedControl`] and [`ProgressBar`]. Implement it for a custom widget whose
/// builder names its node with [`NodeBuilder::name`].
pub trait Named: Widget {}

impl<K: TextKind> Named for TextField<K> {}
impl Named for SpinBox {}
impl Named for Slider {}
impl<T: Clone + 'static> Named for DropdownButton<T> {}
impl<T: 'static, M: 'static> Named for SegmentedControl<T, M> {}
impl Named for ProgressBar {}

/// Rows of a label and a control, with the labels in one column and the controls in another, so that the controls
/// line up.
///
/// Each label is its control's name ([`Gui::name`]), so the name is written once: the control's builder takes it, and
/// the form shows it. The label tells assistive technology that it labels the control ([`Gui::set_labelled_by`]), and
/// clicking it focuses the control, or the first focusable widget inside it, such as a spin box's text field.
///
/// Labels are at the start of their column, and each is centered on a band [`MetricRole::CONTROL_HEIGHT`] tall at the
/// top of its row, so it lines up with a single-line control, and with the first line of a taller one such as a list.
/// Controls are at the start of their column, which fills the rest of the form's width, so a control that grows (a
/// text field with `grow`) is as wide as the form allows. Rows are [`MetricRole::SPACING_UNRELATED`] apart, as is a
/// label from its control.
///
/// A check box has its own label, after its box, so it goes in a row without one, under the controls
/// ([`unlabeled`](FormBuilder::unlabeled)), as does a button, whose label says what it does.
///
/// A row of settings can have a button that puts its control back to the default ([`FormRow::reset`]), and a
/// [status](FormRow::status) before it. They are in a column of their own, at the form's end; a [`max_width`](Builder::max_width) keeps them near the controls in a wide
/// window.
///
/// Create a form with [`Form::builder`].
pub struct Form;

impl Form {
    /// A builder for a form with no rows yet.
    pub fn builder() -> FormBuilder {
        FormBuilder {
            node: NodeBuilder::new(),
            rows: Vec::new(),
        }
    }
}
impl Widget for Form {
    fn draw(&mut self, _context: &mut DrawContext) {}
}

/// A [`Form`]'s label: the control's name, which focuses the control when clicked.
struct FormLabel {
    control: NodeId,
    focus: EventFn<NodeId, FormLabel>,
}

impl Widget for FormLabel {
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        if input.blocked || !input.pointer_over(context.area().content_rect) {
            return InputAction::Pass;
        }
        if input.event.is_primary_down() {
            context.queue(&self.focus, self.control);
        }
        // Blocking the press keeps the focus where it is, rather than on whatever is under the label.
        if input.event.is_pointer() {
            InputAction::Block
        } else {
            InputAction::Pass
        }
    }
}

/// A row of a [`Form`]: a control, and what goes with it. A control alone can be passed to [`FormBuilder::row`] as it
/// is.
///
/// ```no_run
/// # use frit::*;
/// # struct App { volume: f64 }
/// # const DEFAULT_VOLUME: f64 = 0.5;
/// # fn example(gui: &mut Gui) -> WidgetId<Form> {
/// let volume = Slider::builder("Volume", 0.0..=1.0).build(gui, |mut context, volume| {
///     context.app::<App>().volume = volume
/// });
/// volume.follow(gui, |app: &App| app.volume);
/// let percent = Label::builder("").build(gui);
/// percent.follow(gui, |app: &App| format!("{:.0}%", app.volume * 100.0));
/// Form::builder()
///     .row(FormRow::new(volume).after(percent).reset(
///         |app: &App| app.volume != DEFAULT_VOLUME,
///         |mut context| context.app::<App>().volume = DEFAULT_VOLUME,
///     ))
///     .build(gui)
/// # }
/// ```
#[must_use]
pub struct FormRow {
    control: NodeId,
    after: Option<NodeId>,
    labeled: bool,
    status: Option<NodeId>,
    reset: Option<BuildReset>,
}
/// Builds the button that resets a control.
type BuildReset = Box<dyn FnOnce(&mut Gui, NodeId) -> NodeId>;

impl FormRow {
    /// A row for `control`, labeled with its name. The control must be detached.
    pub fn new<W: Named>(control: WidgetId<W>) -> Self {
        FormRow {
            control: control.into(),
            after: None,
            labeled: true,
            status: None,
            reset: None,
        }
    }
    /// A row with nothing in the labels' column, and `control` in the controls' column: a control with a label of its
    /// own, such as a check box, or a button. It must be detached.
    pub fn unlabeled(control: impl Into<NodeId>) -> Self {
        FormRow {
            control: control.into(),
            after: None,
            labeled: false,
            status: None,
            reset: None,
        }
    }
    /// Has `after` follow the control in its column, such as a label showing a slider's value. It must be detached.
    pub fn after(mut self, after: impl Into<NodeId>) -> Self {
        self.after = Some(after.into());
        self
    }
    /// Shows `status` at the end of the row, before the button that [resets](Self::reset) the control if there is one:
    /// what there is to say about the setting rather than its value, such as a label saying that it is the default, or
    /// why it can't be used. It must be detached. Give a label whose text can be long a
    /// [`max_width`](Builder::max_width), and have it [end in an ellipsis](LabelBuilder::ellipsize).
    pub fn status(mut self, status: impl Into<NodeId>) -> Self {
        self.status = Some(status.into());
        self
    }
    /// Gives the row a button that puts the control back to its default, for settings. The buttons of a form are in a
    /// column at its end, so they line up whatever the rows hold.
    ///
    /// `can_reset` says whether there is anything to reset, given the app's state, and the button is enabled while
    /// there is (see [`Gui::follow_state`]). Often that is whether the value isn't the default, but not always: a
    /// setting written to a file with the default's value can be reset by removing it. `on_reset` changes the state
    /// back, and the control should [follow](Gui::follow_state) it to show that. The focus then goes to the control,
    /// since the button has nothing left to do.
    ///
    /// The button is named after the control, such as "Reset Volume".
    pub fn reset<A: 'static>(
        mut self,
        can_reset: impl Fn(&A) -> bool + 'static,
        on_reset: impl Fn(EventContext<Button<ContentButton>>) + 'static,
    ) -> Self {
        self.reset = Some(Box::new(move |gui, control| {
            let name = format!("Reset {}", gui.name_or_text(control));
            let button = Button::icon_builder(&name, IconRole::EDIT_UNDO)
                .tooltip("Reset to default")
                .build(gui, move |mut context| {
                    on_reset(context.reborrow());
                    context.gui().set_focus_within(control);
                });
            gui.follow_state(button, move |gui, state| gui.set_enabled(button, can_reset(state)));
            button.into()
        }));
        self
    }
}
impl<W: Named> From<WidgetId<W>> for FormRow {
    fn from(control: WidgetId<W>) -> Self {
        FormRow::new(control)
    }
}

/// Builds a [`Form`]. Create one with [`Form::builder`].
///
/// The builder's style is the form's. It lays out the rows itself, so its layout, gap and alignment are replaced.
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui) -> WidgetId<Form> {
/// let name = TextField::builder("Display name").build(gui, |_context, _name| {});
/// let size = SpinBox::builder("Text size", 8.0..=72.0).build(gui, |_context, _size| {});
/// let updates = Button::checkbox_builder("Check for updates").build(gui, |_context, _on| {});
/// Form::builder()
///     .row(name)
///     .row(size)
///     .unlabeled(updates)
///     .build(gui)
/// # }
/// ```
#[must_use]
pub struct FormBuilder {
    node: NodeBuilder,
    rows: Vec<FormRow>,
}

impl FormBuilder {
    /// Adds a row, after any added before: a control, which is labeled with its name, or a [`FormRow`] for one that
    /// has something after it, a status, or a button to reset it. The control must be detached.
    pub fn row(mut self, row: impl Into<FormRow>) -> Self {
        self.rows.push(row.into());
        self
    }
    /// Adds a row for `control`, labeled with its name, with `after` following it in the controls' column, such as a
    /// label showing a slider's value. Both must be detached.
    pub fn row_with<W: Named>(self, control: WidgetId<W>, after: impl Into<NodeId>) -> Self {
        self.row(FormRow::new(control).after(after))
    }
    /// Adds a row with nothing in the labels' column, and `control` in the controls' column: a control with a label of
    /// its own, such as a check box, or a button. It must be detached.
    pub fn unlabeled(self, control: impl Into<NodeId>) -> Self {
        self.row(FormRow::unlabeled(control))
    }
    /// Creates the form.
    ///
    /// # Panics
    ///
    /// Panics if a control already has a parent.
    pub fn build(self, gui: &mut Gui) -> WidgetId<Form> {
        let focus = EventFn::new(|mut context: EventContext<FormLabel>, control: NodeId| {
            context.gui().set_focus_within(control);
        });
        // At the top of its row, in a band as tall as a single-line control.
        let first_line = |align| {
            NodeBuilder::new()
                .modify_style(move |style| {
                    style.cross_align = Align::Center;
                    style.main_align = align;
                    style.align_self = Some(Align::Start);
                })
                .metric_style(MetricStyle {
                    min_height: Some(MetricRole::CONTROL_HEIGHT),
                    ..MetricStyle::new().gap(MetricRole::SPACING_RELATED)
                })
        };
        let has_ends = (self.rows.iter()).any(|row| row.reset.is_some() || row.status.is_some());
        let columns = if has_ends { 3 } else { 2 };
        let mut cells = Vec::with_capacity(self.rows.len() * columns);
        for row in self.rows {
            // A row without a label has an empty cell, so the control is in the controls' column.
            cells.push(if row.labeled {
                let text = gui.name(row.control).unwrap_or_default().to_string();
                let label = Label::builder(&text).build(gui);
                gui.set_labelled_by(row.control, label);
                let label_widget = FormLabel {
                    control: row.control,
                    focus: focus.clone(),
                };
                first_line(Align::Start)
                    .child(label)
                    .build_widget(gui, label_widget)
                    .into()
            } else {
                NodeBuilder::new().build(gui)
            });
            let control = NodeBuilder::new()
                .modify_style(|style| {
                    style.grow = true;
                    style.main_align = Align::Start;
                    style.cross_align = Align::Center;
                })
                .metric_style(MetricStyle::new().gap(MetricRole::SPACING_RELATED))
                .child(row.control)
                .children(row.after)
                .build(gui);
            cells.push(control);
            if has_ends {
                let reset = row.reset.map(|build| build(gui, row.control));
                let end = first_line(Align::End).children(row.status).children(reset).build(gui);
                cells.push(end);
            }
        }
        self.node
            .modify_style(|style| {
                style.layout = Layout::Grid(Columns::Fixed(columns));
                style.cross_align = Align::Center;
            })
            .metric_style(MetricStyle::new().gap(MetricRole::SPACING_UNRELATED))
            .children(cells)
            .build_widget(gui, Form)
    }
}
impl Builder for FormBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
