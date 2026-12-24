use crate::*;

/// Builds a [`Label`]. Create one with [`Label::builder`].
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui) -> WidgetId<Label> {
/// Label::builder("Settings").font(FontRole::TITLE).build(gui)
/// # }
/// ```
#[must_use]
pub struct LabelBuilder<'a> {
    node: NodeBuilder,
    text: &'a str,
    font: FontRole,
    color: Option<ColorRole>,
    align: TextAlign,
    overflow: TextOverflow,
}

impl<'a> LabelBuilder<'a> {
    fn new(text: &'a str) -> Self {
        LabelBuilder {
            node: NodeBuilder::new(),
            text,
            font: FontRole::BODY,
            color: None,
            align: TextAlign::Start,
            overflow: TextOverflow::Wrap,
        }
    }
    /// Sets the font role of the text, such as [`FontRole::TITLE`], which gives its size, line height and weight. The
    /// default is [`FontRole::BODY`].
    pub fn font(mut self, font: FontRole) -> Self {
        self.font = font;
        self
    }
    /// Draws the text in the color the theme gives `role`, instead of the foreground color.
    pub fn color(mut self, role: ColorRole) -> Self {
        self.color = Some(role);
        self
    }
    /// Sets the horizontal alignment. The default is [`TextAlign::Start`].
    pub fn align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }
    /// Keeps the text on one line, ending in an ellipsis (…) where it is wider than the label, rather than wrapping
    /// (see [`TextOverflow::Ellipsis`]): for text whose width comes from outside, such as a name in a row that may be
    /// [squeezed](Shrink::Squeeze). The label is then measured no wider than the space it is offered, unless even
    /// the ellipsis doesn't fit. The full text stays its accessible name.
    pub fn ellipsize(mut self) -> Self {
        self.overflow = TextOverflow::Ellipsis;
        self
    }
    /// Creates the label node.
    pub fn build(self, gui: &mut Gui) -> WidgetId<Label> {
        let mut label = Label::new(gui.font_system(), self.font, self.align, self.text);
        label.text.set_overflow(self.overflow);
        label.color = self.color;
        self.node.build_widget(gui, label)
    }
}
impl Builder for LabelBuilder<'_> {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}

/// Text, measured and drawn with the theme's fonts in the foreground color where it is drawn (unless it has a color
/// role): the theme's foreground, or what a widget around it set, such as a disabled button's dimmed color.
///
/// The text wraps to the width its node is given, breaking a word only if it is wider than that on its own, or with
/// [`LabelBuilder::ellipsize`], ends in an ellipsis where it doesn't fit. The label's measured size is the size of its
/// text.
///
/// Create one with [`Label::builder`].
pub struct Label {
    font_system: FontSystem,
    text: TextLayout,
    /// The font role of the text.
    font: FontRole,
    /// Hidden from assistive technology, because the widget it is in reports its text another way.
    pub(crate) accessibility_hidden: bool,
    /// Says something went wrong: assistive technology reads it as soon as it shows.
    pub(crate) alert: bool,
    /// The color role the text is drawn in, instead of the foreground.
    color: Option<ColorRole>,
}

impl Label {
    /// A builder for a label showing `text` in [`FontRole::BODY`], aligned to the start of the line.
    pub fn builder(text: &str) -> LabelBuilder<'_> {
        LabelBuilder::new(text)
    }
    /// A label widget. The text is drawn in the font role `font`, which is resolved when the label is measured.
    fn new(font_system: &FontSystem, font: FontRole, align: TextAlign, text: &str) -> Self {
        let mut layout = TextLayout::new(text);
        layout.set_align(align);
        Label {
            font_system: font_system.clone(),
            text: layout,
            font,
            accessibility_hidden: false,
            alert: false,
            color: None,
        }
    }

    /// The size of the text as it will be drawn, after the last layout.
    #[cfg(test)]
    pub(crate) fn drawn_size(&mut self) -> PhysicalSize {
        self.text.size()
    }

    /// How far from the start of the label's box its first line starts, after the last layout.
    #[cfg(test)]
    pub(crate) fn line_start(&self) -> f32 {
        self.text.lines().next().map_or(0.0, |line| line.rect.min.x)
    }

    /// The text, without the styles of its spans. Lines are separated by newlines. This is the whole text, even
    /// where it is [shortened](Self::is_shortened).
    pub fn text(&self) -> String {
        self.text.text().to_string()
    }
    /// Whether the text is shown shortened, ending in an ellipsis, since the last layout (see
    /// [`LabelBuilder::ellipsize`]).
    pub fn is_shortened(&self) -> bool {
        self.text.is_shortened()
    }
    /// Whether the text is `text`, as plain text: [`set_text`](Self::set_text) would change nothing.
    pub(crate) fn has_plain_text(&self, text: &str) -> bool {
        self.text.is_plain_text(text)
    }
    /// Whether the text is that of `spans`, in their styles: [`set_rich_text`](Self::set_rich_text) would change
    /// nothing.
    fn has_rich_text(&self, spans: &[(&str, SpanStyle)]) -> bool {
        self.text.is_rich_text(spans)
    }
    /// Replaces the text with plain text. The caller requests layout, because the label can't reach its [`Gui`].
    pub(crate) fn set_text(&mut self, text: &str) {
        self.text.set_text(text);
    }
    /// The color role the text is drawn in, or `None` for the foreground color where it is drawn.
    pub fn color(&self) -> Option<ColorRole> {
        self.color
    }
    /// Draws the text in the color the theme gives `role`, or with `None`, in the foreground color where it is drawn.
    pub(crate) fn set_color(&mut self, role: Option<ColorRole>) {
        self.color = role;
    }
    /// Replaces the text with spans that each have a style of their own. The caller requests layout, as after
    /// [`set_text`](Self::set_text).
    pub(crate) fn set_rich_text<'s>(&mut self, spans: impl IntoIterator<Item = (&'s str, SpanStyle)>) {
        self.text.set_rich_text(spans);
    }
}
impl Widget for Label {
    fn theme_changed(&mut self, theme: &Theme) {
        // Shape the text again, with the new theme's fonts and font sizes.
        self.font_system = theme.font_system().clone();
        self.text.invalidate();
    }
    fn measure(&mut self, available_space: PhysicalSizeLimit, context: &mut LayoutContext) -> PhysicalSize {
        if available_space.is_empty() {
            return PhysicalSize::zero();
        }
        let font = crate::theme::font(context.theme(), self.font);
        self.text
            .layout(&self.font_system, font, context.scale(), available_space.width.bound())
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        if self.alert {
            node.set_role(accessibility::accesskit::Role::Alert);
            node.set_live(accessibility::accesskit::Live::Assertive);
            // Only a label is named by its value.
            node.set_label(self.text());
        } else {
            node.set_role(accessibility::accesskit::Role::Label);
        }
        node.set_value(self.text());
        if self.accessibility_hidden {
            node.set_hidden();
        }
    }
    /// While the text is shortened, the whole text.
    fn tooltip(&self) -> Option<String> {
        self.is_shortened().then(|| self.text())
    }
    fn layout(&mut self, area: &Area, _context: &mut LayoutContext) {
        // Break lines at the final width, as `measure` did. The measured width is rounded up, so text laid out at its
        // measured size breaks the same way it was measured.
        self.text.break_lines(Some(area.content_rect.width()));
    }
    fn draw(&mut self, context: &mut DrawContext) {
        let area = context.area();
        let renderer = context.renderer();
        let color = self
            .color
            .map_or(renderer.foreground(), |role| renderer.text_color(role));
        renderer.draw_text(&self.text, area.content_rect.origin, color);
    }
}
impl WidgetId<Label> {
    /// The text, without the styles of its spans. Lines are separated by newlines. This is the whole text, even where
    /// the label [shortens](LabelBuilder::ellipsize) it. Empty if the label has been deleted.
    pub fn text(&self, gui: &Gui) -> String {
        gui.get_widget(*self).map(|label| label.text()).unwrap_or_default()
    }
    /// Replaces the text, and requests layout, since the text's size may change. Does nothing if the label already
    /// shows `text` as plain text, so an app can set it from its state in every frame without laying out again, or if
    /// the label has been deleted.
    pub fn set_text(&self, gui: &mut Gui, text: &str) {
        if gui.get_widget(*self).is_none_or(|label| label.has_plain_text(text)) {
            return;
        }
        if let Some(label) = gui.get_widget_mut(*self) {
            label.set_text(text);
            gui.request_layout(*self);
        }
    }
    /// Shows what `text` says of the app's state, from now on: see [`Gui::follow_state`]. `text` returns a `String`, or
    /// a `&'static str`.
    ///
    /// ```no_run
    /// # use frit::*;
    /// # struct Document { is_changed: bool }
    /// # fn example(gui: &mut Gui) {
    /// let status = Label::builder("").build(gui);
    /// status.follow(gui, |document: &Document| {
    ///     if document.is_changed {
    ///         "There are unsaved changes."
    ///     } else {
    ///         ""
    ///     }
    /// });
    /// # }
    /// ```
    pub fn follow<A: 'static, S: AsRef<str>>(&self, gui: &mut Gui, text: impl Fn(&A) -> S + 'static) {
        let id = *self;
        gui.follow_state(id, move |gui, state| id.set_text(gui, text(state).as_ref()));
    }
    /// The color role the text is drawn in, or `None` for the foreground color where it is drawn. `None` too if the
    /// label has been deleted.
    pub fn color(&self, gui: &Gui) -> Option<ColorRole> {
        gui.get_widget(*self).and_then(|label| label.color())
    }
    /// Draws the text in the color the theme gives `role`, or with `None`, in the foreground color where it is drawn,
    /// as [`LabelBuilder::color`] does. Does nothing if it is already, or if the label has been deleted.
    pub fn set_color(&self, gui: &mut Gui, role: Option<ColorRole>) {
        if gui.get_widget(*self).is_none_or(|label| label.color() == role) {
            return;
        }
        if let Some(label) = gui.get_widget_mut(*self) {
            label.set_color(role);
        }
    }
    /// Replaces the text with spans that each have a style of their own, such as a weight or code. The rest of the text
    /// has the label's font role and color. For text with links, use a [`Paragraph`]. Requests
    /// layout, as [`set_text`](Self::set_text) does. Does nothing if the label already shows these spans, or if it has
    /// been deleted.
    pub fn set_rich_text<'s>(&self, gui: &mut Gui, spans: impl IntoIterator<Item = (&'s str, SpanStyle)>) {
        let spans: Vec<(&str, SpanStyle)> = spans.into_iter().collect();
        if gui.get_widget(*self).is_none_or(|label| label.has_rich_text(&spans)) {
            return;
        }
        if let Some(label) = gui.get_widget_mut(*self) {
            label.set_rich_text(spans);
            gui.request_layout(*self);
        }
    }
}
