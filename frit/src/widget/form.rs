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
/// ([`unlabeled`](FormBuilder::unlabeled)), as does a button, whose label says what it does. Create a form with
/// [`Form::builder`].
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

/// A row of a [`Form`], as the builder collects it.
struct Row {
    control: NodeId,
    /// What follows the control in its cell, such as a slider's value.
    after: Option<NodeId>,
    labeled: bool,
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
    rows: Vec<Row>,
}

impl FormBuilder {
    /// Adds a row for `control`, labeled with its name, after any added before. The control must be detached.
    pub fn row<W: Named>(mut self, control: WidgetId<W>) -> Self {
        self.rows.push(Row {
            control: control.into(),
            after: None,
            labeled: true,
        });
        self
    }
    /// Adds a row for `control`, labeled with its name, with `after` following it in the controls' column, such as a
    /// label showing a slider's value. Both must be detached.
    pub fn row_with<W: Named>(mut self, control: WidgetId<W>, after: impl Into<NodeId>) -> Self {
        self.rows.push(Row {
            control: control.into(),
            after: Some(after.into()),
            labeled: true,
        });
        self
    }
    /// Adds a row with nothing in the labels' column, and `control` in the controls' column: a control with a label of
    /// its own, such as a check box, or a button. It must be detached.
    pub fn unlabeled(mut self, control: impl Into<NodeId>) -> Self {
        self.rows.push(Row {
            control: control.into(),
            after: None,
            labeled: false,
        });
        self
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
        let mut cells = Vec::with_capacity(self.rows.len() * 2);
        for row in self.rows {
            let label = if row.labeled {
                let text = gui.name(row.control).unwrap_or_default().to_string();
                let label = Label::builder(&text).build(gui);
                gui.set_labelled_by(row.control, label);
                NodeBuilder::new()
                    .modify_style(|style| {
                        style.cross_align = Align::Center;
                        style.main_align = Align::Start;
                        style.align_self = Some(Align::Start);
                    })
                    .metric_style(MetricStyle {
                        min_height: Some(MetricRole::CONTROL_HEIGHT),
                        ..Default::default()
                    })
                    .child(label)
                    .build_widget(
                        gui,
                        FormLabel {
                            control: row.control,
                            focus: focus.clone(),
                        },
                    )
                    .into()
            } else {
                // An empty cell, so the control is in the controls' column.
                NodeBuilder::new().build(gui)
            };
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
            cells.push(label);
            cells.push(control);
        }
        self.node
            .modify_style(|style| {
                style.layout = Layout::Grid(Columns::Fixed(2));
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
