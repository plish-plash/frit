use std::marker::PhantomData;

use crate::*;

/// A row or column of joined buttons, its segments, each an option with a text label, or with an icon alone
/// ([`SegmentedControl::icon_builder`]). A selected segment has the selection color.
///
/// - **Single selection** ([`SegmentedControl::builder`]) is a choice of one option from a few, like radio buttons: one
///   segment is always selected, and selecting another calls the handler with its option. From the keyboard, the
///   control is a single stop for Tab, and the arrow keys select the previous or next segment.
/// - **Multiple selection** ([`SegmentedControl::multiple_builder`]) is a few related on/off settings shown together,
///   such as bold, italic and underline: each segment is selected or not on its own, and activating one calls the
///   handler with its option and new state. Each segment is a stop for Tab.
///
/// Segments are as wide as their labels, at least [`MetricRole::BUTTON_MIN_WIDTH`]. A [narrow](SegmentedControlBuilder::narrow)
/// control's segments are at least an icon button's square, [`MetricRole::CONTROL_HEIGHT`] on each side, for short
/// labels such as the numbers of a desktop's workspaces. An icon-only control's segments are that square, each with its
/// icon in the middle, named by its option's name for assistive technology and in its tooltip, for options whose
/// icons are well known, such as bold, italic and underline.
///
/// For a single on/off setting, use a check box ([`Button::checkbox_builder`]), and for a choice from many options, a
/// [`DropdownButton`]. A single-selection control is built and used like a dropdown, so switching between the two
/// changes only the type and the builder's name. The options are fixed, though: for ones that change while the control
/// is shown, use a dropdown ([`set_options`](WidgetId::<DropdownButton<T>>::set_options)).
///
/// `T` is the app's own option type, as in a [`DropdownButton`]. `M` is the kind of selection, [`SingleSelection`] or
/// [`MultipleSelection`], so each kind has the right methods on its [`WidgetId`].
pub struct SegmentedControl<T, M = SingleSelection> {
    options: Vec<T>,
    segments: Vec<WidgetId<Button<Segment>>>,
    mode: PhantomData<M>,
}

/// A [`SegmentedControl`] or [`ListView`] where one option is selected at a time.
pub struct SingleSelection;
/// A [`SegmentedControl`] or [`ListView`] where each option is selected or not on its own.
pub struct MultipleSelection;

impl<T: Clone + 'static> SegmentedControl<T, SingleSelection> {
    /// A builder for a segmented control named `name` with `options`, each an option and the label of its segment,
    /// where one segment is selected at a time, the first unless
    /// [`selected_index`](SegmentedControlBuilder::selected_index) says otherwise.
    ///
    /// The name is what assistive technology reads for the control as a whole, usually the same as the text next to
    /// it; each segment is named by its label. Options and their labels are given together, so each option always has
    /// a label, and the app's own option type doesn't need to be displayable.
    pub fn builder<S>(
        name: &str,
        options: impl IntoIterator<Item = (T, S)>,
    ) -> SegmentedControlBuilder<T, SingleSelection>
    where
        S: Into<String>,
    {
        SegmentedControlBuilder::new(name, options, vec![0])
    }
    /// A builder for a segmented control named `name` with `options`, each an option, the name of its segment and the
    /// icon the segment shows alone, where one segment is selected at a time, as with [`builder`](Self::builder).
    ///
    /// A segment's name is what assistive technology reads for it, and its tooltip, since its icon is all it shows.
    pub fn icon_builder<S>(
        name: &str,
        options: impl IntoIterator<Item = (T, S, IconRole)>,
    ) -> SegmentedControlBuilder<T, SingleSelection>
    where
        S: Into<String>,
    {
        SegmentedControlBuilder::new_with_icons(name, options, vec![0])
    }
}
impl<T: Clone + 'static> SegmentedControl<T, MultipleSelection> {
    /// A builder for a segmented control named `name` with `options`, each an option and the label of its segment,
    /// where each segment is selected or not on its own, none unless
    /// [`selected_indices`](SegmentedControlBuilder::selected_indices) says otherwise.
    ///
    /// The name is what assistive technology reads for the control as a whole; each segment is named by its label.
    pub fn multiple_builder<S>(
        name: &str,
        options: impl IntoIterator<Item = (T, S)>,
    ) -> SegmentedControlBuilder<T, MultipleSelection>
    where
        S: Into<String>,
    {
        SegmentedControlBuilder::new(name, options, Vec::new())
    }
    /// A builder for a segmented control named `name` with `options`, each an option, the name of its segment and the
    /// icon the segment shows alone, where each segment is selected or not on its own, as with
    /// [`multiple_builder`](Self::multiple_builder), such as bold, italic and underline.
    ///
    /// A segment's name is what assistive technology reads for it, and its tooltip, since its icon is all it shows.
    pub fn multiple_icon_builder<S>(
        name: &str,
        options: impl IntoIterator<Item = (T, S, IconRole)>,
    ) -> SegmentedControlBuilder<T, MultipleSelection>
    where
        S: Into<String>,
    {
        SegmentedControlBuilder::new_with_icons(name, options, Vec::new())
    }
}
impl<T: 'static, M: 'static> Widget for SegmentedControl<T, M> {
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        use accessibility::accesskit::Role;
        let multiple = std::any::TypeId::of::<M>() == std::any::TypeId::of::<MultipleSelection>();
        node.set_role(if multiple { Role::Group } else { Role::RadioGroup });
    }
}
impl<T: Clone + 'static, M: 'static> WidgetId<SegmentedControl<T, M>> {
    /// The segments, in order. Empty if the control has been deleted.
    fn segments(&self, gui: &Gui) -> Vec<WidgetId<Button<Segment>>> {
        gui.get_widget(*self)
            .map(|control| control.segments.clone())
            .unwrap_or_default()
    }
    /// The segment at `index`, or `None` if the control has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    fn segment(&self, gui: &Gui, index: usize) -> Option<WidgetId<Button<Segment>>> {
        let segments = &gui.get_widget(*self)?.segments;
        assert!(
            index < segments.len(),
            "segment index {index} is out of range for {} segments",
            segments.len()
        );
        Some(segments[index])
    }
    /// The option at `index`, or `None` if the control has been deleted or `index` is out of range.
    fn option(&self, gui: &Gui, index: usize) -> Option<T> {
        gui.get_widget(*self)?.options.get(index).cloned()
    }
    /// The index of the first option equal to `value`, or `None` if there is none or the control has been deleted.
    fn position(&self, gui: &Gui, value: &T) -> Option<usize>
    where
        T: PartialEq,
    {
        gui.get_widget(*self)?.options.iter().position(|option| option == value)
    }
}
impl<T: Clone + 'static> WidgetId<SegmentedControl<T, SingleSelection>> {
    /// The selected option, or `None` if the control has been deleted.
    pub fn value(&self, gui: &Gui) -> Option<T> {
        self.option(gui, self.selected_index(gui)?)
    }
    /// Selects the first option equal to `value`, without calling the handler. Does nothing if no option is equal to
    /// it, or if the control has been deleted.
    pub fn set_value(&self, gui: &mut Gui, value: &T)
    where
        T: PartialEq,
    {
        if let Some(index) = self.position(gui, value) {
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
    /// The index of the selected segment. `None` if the control has been deleted.
    pub fn selected_index(&self, gui: &Gui) -> Option<usize> {
        self.segments(gui).iter().position(|segment| segment.is_on(gui))
    }
    /// Selects the segment at `index`, without calling the handler. Does nothing if the control has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn set_selected_index(&self, gui: &mut Gui, index: usize) {
        if self.segment(gui, index).is_some() {
            for (segment_index, segment) in self.segments(gui).into_iter().enumerate() {
                segment.set_on(gui, segment_index == index);
            }
        }
    }
}
impl<T: Clone + 'static> WidgetId<SegmentedControl<T, MultipleSelection>> {
    /// The selected options, in order. Empty if the control has been deleted.
    pub fn values(&self, gui: &Gui) -> Vec<T> {
        let Some(control) = gui.get_widget(*self) else {
            return Vec::new();
        };
        control
            .segments
            .iter()
            .zip(&control.options)
            .filter(|(segment, _)| segment.is_on(gui))
            .map(|(_, option)| option.clone())
            .collect()
    }
    /// Selects the first option equal to `value`, or deselects it, without calling the handler. Does nothing if no
    /// option is equal to it, or if the control has been deleted.
    pub fn set_value_selected(&self, gui: &mut Gui, value: &T, selected: bool)
    where
        T: PartialEq,
    {
        if let Some(index) = self.position(gui, value) {
            self.set_index_selected(gui, index, selected);
        }
    }
    /// Selects the options equal to one that `values` returns from the app's state, and only them, from now on: see
    /// [`Gui::follow_state`].
    pub fn follow<A: 'static, V: IntoIterator<Item = T>>(&self, gui: &mut Gui, values: impl Fn(&A) -> V + 'static)
    where
        T: PartialEq,
    {
        let id = *self;
        gui.follow_state(id, move |gui, state| {
            let indices: Vec<usize> = (values(state).into_iter())
                .filter_map(|value| id.position(gui, &value))
                .collect();
            id.set_selected_indices(gui, indices);
        });
    }
    /// The indices of the selected segments, in order. Empty if the control has been deleted.
    pub fn selected_indices(&self, gui: &Gui) -> Vec<usize> {
        let segments = self.segments(gui);
        (0..segments.len())
            .filter(|index| segments[*index].is_on(gui))
            .collect()
    }
    /// Selects the segments at `indices`, and only them, without calling the handler. Does nothing if the control has
    /// been deleted.
    ///
    /// # Panics
    ///
    /// Panics if an index is out of range.
    pub fn set_selected_indices(&self, gui: &mut Gui, indices: impl IntoIterator<Item = usize>) {
        let segments = self.segments(gui);
        let count = segments.len();
        let mut selected = vec![false; count];
        for index in indices {
            assert!(
                index < count,
                "segment index {index} is out of range for {count} segments"
            );
            selected[index] = true;
        }
        for (segment, selected) in segments.into_iter().zip(selected) {
            segment.set_on(gui, selected);
        }
    }
    /// Whether the segment at `index` is selected. `false` if the control has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn is_index_selected(&self, gui: &Gui, index: usize) -> bool {
        self.segment(gui, index).is_some_and(|segment| segment.is_on(gui))
    }
    /// Selects the segment at `index`, or deselects it, leaving the others as they are, without calling the handler.
    /// Does nothing if the control has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn set_index_selected(&self, gui: &mut Gui, index: usize, selected: bool) {
        if let Some(segment) = self.segment(gui, index) {
            segment.set_on(gui, selected);
        }
    }
}

/// Builds a [`SegmentedControl`]. Create one with [`SegmentedControl::builder`] or
/// [`SegmentedControl::multiple_builder`].
///
/// The builder's style is the control's. The builder arranges the segments, which are joined, so the style's direction,
/// cross alignment and gap are replaced. In a row, the segments are as wide as their labels (at least
/// [`MetricRole::BUTTON_MIN_WIDTH`], or [`MetricRole::CONTROL_HEIGHT`] when [`narrow`](Self::narrow)), or an icon
/// button's square for icons; in a column, they are all as wide as the widest.
///
/// ```no_run
/// # use frit::*;
/// #[derive(Clone, Copy, Debug, PartialEq)]
/// enum TextAlign {
///     Left,
///     Center,
///     Right,
/// }
/// #[derive(Clone, Copy, Debug, PartialEq)]
/// enum Emphasis {
///     Bold,
///     Italic,
///     Underline,
/// }
/// # fn example(gui: &mut Gui) {
/// SegmentedControl::builder(
///     "Alignment",
///     [
///         (TextAlign::Left, "Left"),
///         (TextAlign::Center, "Center"),
///         (TextAlign::Right, "Right"),
///     ],
/// )
/// .build(gui, |_context, align| println!("{align:?}"));
/// SegmentedControl::multiple_builder(
///     "Style",
///     [
///         (Emphasis::Bold, "Bold"),
///         (Emphasis::Italic, "Italic"),
///         (Emphasis::Underline, "Underline"),
///     ],
/// )
/// .values([Emphasis::Bold])
/// .build(gui, |_context, emphasis, selected| {
///     println!("{emphasis:?}: {selected}")
/// });
/// # }
/// ```
#[must_use]
pub struct SegmentedControlBuilder<T, M> {
    node: NodeBuilder,
    options: Vec<T>,
    /// Each segment's label, or for an icon-only control, its name.
    labels: Vec<String>,
    /// Each segment's icon, for an icon-only control.
    icons: Option<Vec<IconRole>>,
    selected: Vec<usize>,
    vertical: bool,
    narrow: bool,
    mode: PhantomData<M>,
}

impl<T: Clone + 'static, M: 'static> SegmentedControlBuilder<T, M> {
    fn new<S: Into<String>>(name: &str, options: impl IntoIterator<Item = (T, S)>, selected: Vec<usize>) -> Self {
        let (options, labels) = options
            .into_iter()
            .map(|(option, label)| (option, label.into()))
            .unzip();
        SegmentedControlBuilder {
            node: NodeBuilder::new().name(name),
            options,
            labels,
            icons: None,
            selected,
            vertical: false,
            narrow: false,
            mode: PhantomData,
        }
    }
    fn new_with_icons<S: Into<String>>(
        name: &str,
        options: impl IntoIterator<Item = (T, S, IconRole)>,
        selected: Vec<usize>,
    ) -> Self {
        let mut icons = Vec::new();
        let options = options.into_iter().map(|(option, label, icon)| {
            icons.push(icon);
            (option, label)
        });
        let mut builder = Self::new(name, options.collect::<Vec<_>>(), selected);
        builder.icons = Some(icons);
        builder
    }
    /// Arranges the segments in a column, from top to bottom. The default is a row, from left to right.
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }
    /// Makes each segment at least an icon button's square, [`MetricRole::CONTROL_HEIGHT`] on each side, rather than
    /// [`MetricRole::BUTTON_MIN_WIDTH`] wide, for short labels such as numbers: a desktop's workspaces. A longer label
    /// still fits. An icon-only control's segments are that square already.
    pub fn narrow(mut self) -> Self {
        self.narrow = true;
        self
    }
    /// Creates the control and its segments, building each with `build_segment` from its index, a builder with its
    /// label, visual role and whether it starts selected, and the control.
    fn finish(
        self,
        gui: &mut Gui,
        mut build_segment: impl FnMut(
            &mut Gui,
            usize,
            ButtonBuilder<Segment>,
            WidgetId<SegmentedControl<T, M>>,
        ) -> WidgetId<Button<Segment>>,
    ) -> WidgetId<SegmentedControl<T, M>> {
        let count = self.labels.len();
        assert!(count > 0, "a segmented control needs at least one segment");
        for index in &self.selected {
            assert!(
                *index < count,
                "segment index {index} is out of range for {count} segments"
            );
        }
        let vertical = self.vertical;
        let control = self
            .node
            .modify_style(|style| {
                style.direction = if vertical { Direction::Column } else { Direction::Row };
                style.cross_align = Align::Stretch;
            })
            .build_widget(
                gui,
                SegmentedControl {
                    options: self.options,
                    segments: Vec::new(),
                    mode: PhantomData::<M>,
                },
            );
        let segments: Vec<WidgetId<Button<Segment>>> = self
            .labels
            .iter()
            .enumerate()
            .map(|(index, label)| {
                let joined = segment_joined(index, count, vertical);
                let mut builder = match &self.icons {
                    // The icon is all the segment shows, so its name is its tooltip too.
                    Some(icons) => Button::icon_segment_builder(label, icons[index], joined).tooltip(label),
                    None => Button::segment_builder(label, joined),
                };
                if self.narrow || self.icons.is_some() {
                    builder = builder.metric_style(MetricStyle::square(MetricRole::CONTROL_HEIGHT));
                }
                let builder = builder.parent(control).toggled(self.selected.contains(&index));
                build_segment(gui, index, builder, control)
            })
            .collect();
        if let Some(control) = gui.get_widget_mut(control) {
            control.segments = segments;
        }
        control
    }
}
impl<T: Clone + 'static> SegmentedControlBuilder<T, SingleSelection> {
    /// Selects the option at `index` at first. The default is the first.
    pub fn selected_index(mut self, index: usize) -> Self {
        self.selected = vec![index];
        self
    }
    /// Selects the first option equal to `value` at first. The default is the first option.
    ///
    /// # Panics
    ///
    /// Panics if no option is equal to `value`.
    pub fn value(mut self, value: T) -> Self
    where
        T: PartialEq,
    {
        let index = self
            .options
            .iter()
            .position(|option| *option == value)
            .expect("no option of the segmented control is equal to its value");
        self.selected = vec![index];
        self
    }
    /// Creates the segmented control, which calls `on_selected` with the option the user selects.
    ///
    /// # Panics
    ///
    /// Panics if it has no options, or if the selected index is out of range.
    pub fn build<F>(self, gui: &mut Gui, on_selected: F) -> WidgetId<SegmentedControl<T, SingleSelection>>
    where
        F: Fn(EventContext<SegmentedControl<T, SingleSelection>>, T) + 'static,
    {
        let on_selected = EventFn::new(on_selected);
        let mut group = None;
        self.finish(gui, |gui, _, builder, control| {
            let group = group.get_or_insert_with(|| {
                let on_selected = on_selected.clone();
                ExclusiveGroup::new(move |mut context, index| {
                    if let Some(value) = control.option(context.gui(), index) {
                        context.executor().queue_from(control, &on_selected, value);
                    }
                })
            });
            builder.build_in_group(gui, group)
        })
    }
}
impl<T: Clone + 'static> SegmentedControlBuilder<T, MultipleSelection> {
    /// Selects the options at `indices` at first. The default is none.
    pub fn selected_indices(mut self, indices: impl IntoIterator<Item = usize>) -> Self {
        self.selected = indices.into_iter().collect();
        self
    }
    /// Selects the options equal to any of `values` at first. The default is none.
    pub fn values(mut self, values: impl IntoIterator<Item = T>) -> Self
    where
        T: PartialEq,
    {
        let values: Vec<T> = values.into_iter().collect();
        self.selected = (0..self.options.len())
            .filter(|index| values.contains(&self.options[*index]))
            .collect();
        self
    }
    /// Creates the segmented control, which calls `on_toggled` with the option and new state of each segment the user
    /// selects or deselects.
    ///
    /// # Panics
    ///
    /// Panics if it has no options, or if a selected index is out of range.
    pub fn build<F>(self, gui: &mut Gui, on_toggled: F) -> WidgetId<SegmentedControl<T, MultipleSelection>>
    where
        F: Fn(EventContext<SegmentedControl<T, MultipleSelection>>, T, bool) + 'static,
    {
        let on_toggled = EventFn::new(move |context, (option, selected)| on_toggled(context, option, selected));
        self.finish(gui, |gui, index, builder, control| {
            let on_toggled = on_toggled.clone();
            builder.build_toggle(gui, move |mut context, selected| {
                if let Some(option) = control.option(context.gui(), index) {
                    context.executor().queue_from(control, &on_toggled, (option, selected));
                }
            })
        })
    }
}
impl<T, M> Builder for SegmentedControlBuilder<T, M> {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}

/// The sides where the segment at `index` of `count` is joined to its neighbors, in a column if `vertical`.
fn segment_joined(index: usize, count: usize, vertical: bool) -> Sides {
    let (before, after) = (index > 0, index + 1 < count);
    if vertical {
        Sides {
            top: before,
            bottom: after,
            ..Sides::NONE
        }
    } else {
        Sides {
            left: before,
            right: after,
            ..Sides::NONE
        }
    }
}
