use std::{
    cell::{Cell, RefCell},
    ops::Range,
};

use crate::{accessibility::accesskit, selectable_text::SharedText, *};

/// A part of a [`Paragraph`]'s text: plain or styled text, or a link that stands for an `L`, a value of the app's that
/// says what it leads to.
///
/// Text converts into one: a `&str` or `String`, or either with a [`SpanStyle`]. The spans follow each other as they
/// are, so the spaces between words are in them.
#[derive(Clone, Debug, PartialEq)]
pub struct Span<L> {
    pieces: Vec<(String, SpanStyle)>,
    link: Option<L>,
}

impl<L> Span<L> {
    /// Text in `style`.
    pub fn styled(text: impl Into<String>, style: SpanStyle) -> Self {
        Span {
            pieces: vec![(text.into(), style)],
            link: None,
        }
    }
    /// Code, such as a command or a name in a program (see [`SpanStyle::code`]).
    pub fn code(text: impl Into<String>) -> Self {
        Self::styled(text, SpanStyle::code())
    }
    /// A link that shows `text` and leads to `target`, which the paragraph's handler gets when it is opened. Say in the
    /// text what it leads to ("the guide", rather than "here"), since assistive technology lists links by their text.
    pub fn link(text: impl Into<String>, target: L) -> Self {
        Self::rich_link([(text, SpanStyle::default())], target)
    }
    /// One link of several pieces of text that each have a style, such as code in the name of what it leads to. Links
    /// have the theme's color, so the styles' colors are ignored.
    pub fn rich_link<S: Into<String>>(pieces: impl IntoIterator<Item = (S, SpanStyle)>, target: L) -> Self {
        let pieces = pieces.into_iter().map(|(text, style)| {
            let color = Some(ColorRole::LINK);
            (text.into(), SpanStyle { color, ..style })
        });
        Span {
            pieces: pieces.collect(),
            link: Some(target),
        }
    }
}
impl<L> From<&str> for Span<L> {
    fn from(text: &str) -> Self {
        Span::styled(text, SpanStyle::default())
    }
}
impl<L> From<String> for Span<L> {
    fn from(text: String) -> Self {
        Span::styled(text, SpanStyle::default())
    }
}
impl<L, S: Into<String>> From<(S, SpanStyle)> for Span<L> {
    fn from((text, style): (S, SpanStyle)) -> Self {
        Span::styled(text, style)
    }
}

/// How deep in a text the section is that a heading starts (see [`ParagraphBuilder::heading`]): the title of the whole
/// text is an [`H1`](Self::H1), that of a section in it an [`H2`](Self::H2), that of a part of the section an
/// [`H3`](Self::H3), and so on. Don't skip levels for a smaller font: users of assistive technology find their way
/// through a text by them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HeadingLevel {
    /// The title of the text, in [`FontRole::TITLE`].
    H1,
    /// A section, in [`FontRole::HEADING`].
    H2,
    /// A part of a section, in [`FontRole::SUBHEADING`], as are the levels below it.
    H3,
    /// The fourth level.
    H4,
    /// The fifth level.
    H5,
    /// The sixth level.
    H6,
}

impl HeadingLevel {
    fn font(self) -> FontRole {
        match self {
            HeadingLevel::H1 => FontRole::TITLE,
            HeadingLevel::H2 => FontRole::HEADING,
            _ => FontRole::SUBHEADING,
        }
    }
    /// From 1 to 6.
    fn number(self) -> usize {
        self as usize + 1
    }
}

/// What a [`Link`] shares with its [`Paragraph`], which lays out its text.
struct LinkText {
    /// The text of the link.
    name: String,
    /// Where it is in the paragraph's text, in bytes.
    range: Range<usize>,
    /// The parts of the lines it is on, in the coordinates of the paragraph's area, after the last layout.
    rects: Vec<PhysicalRect>,
}

type LinkTexts = Rc<RefCell<Vec<LinkText>>>;

/// Text with links in it, or text to be read rather than to name something: a paragraph of a document, a message, or
/// a sentence that leads somewhere. For the name of a control or a status, use a [`Label`].
///
/// A link stands for a value of the app's type `L`, which the paragraph's handler gets when the link is opened. What
/// opening means is the app's: showing another page, or giving a web address to the desktop.
///
/// Links are drawn in [`ColorRole::LINK`], underlined. A click opens one, and so does Enter while it has the keyboard
/// focus: each link is a stop of its own for Tab, in the order of the text. Assistive technology reads the paragraph
/// with each link in its place.
///
/// In a [`Document`], the text can be selected and copied, together with that of the paragraphs around it. A drag that
/// starts on a link selects too, rather than opening it.
///
/// The heading of a section of the text is a paragraph too, built with [`heading`](ParagraphBuilder::heading), which
/// spaces it from the section before. The title of a part of the interface, such as a panel, is a [`Label`].
///
/// Create one with [`Paragraph::builder`].
pub struct Paragraph<L> {
    font_system: FontSystem,
    text: SelectableText,
    font: FontRole,
    heading: Option<HeadingLevel>,
    color: Option<ColorRole>,
    /// The text that is shown, with the index of its link if it is one's.
    pieces: Vec<Piece>,
    links: LinkTexts,
    /// What each link leads to. In a cell, so that replacing them, which changes nothing that is seen, doesn't ask for
    /// a frame.
    targets: RefCell<Vec<L>>,
    /// Opens the link at an index.
    open: EventFn<usize>,
    on_open: EventFn<L, Paragraph<L>>,
    /// The link that was pressed and where, while the click on it may still open it.
    pressed: Option<(usize, PhysicalPoint)>,
    /// Selects from the point where a link was pressed that is dragged.
    drag: EventFn<LinkDrag>,
    /// Whether a drag from a link selects text.
    selecting: bool,
}

/// A drag that started on a link: where it was pressed, and where the pointer is now.
#[derive(Clone, Copy)]
struct LinkDrag {
    from: PhysicalPoint,
    to: PhysicalPoint,
}

/// Text in one style, and the index of the link it is in.
#[derive(Clone, Debug, PartialEq)]
struct Piece {
    text: String,
    style: SpanStyle,
    link: Option<usize>,
}

impl<L: Clone + 'static> Paragraph<L> {
    /// A builder for a paragraph of `spans`, in [`FontRole::BODY`].
    pub fn builder(spans: impl IntoIterator<Item = Span<L>>) -> ParagraphBuilder<L> {
        ParagraphBuilder {
            node: NodeBuilder::new().modify_style(|style| style.layout = Layout::Stack),
            spans: spans.into_iter().collect(),
            font: FontRole::BODY,
            heading: None,
            color: None,
            align: TextAlign::Start,
        }
    }
    /// The link at `pointer`, if there is one.
    fn link_at(&self, pointer: PhysicalPoint) -> Option<usize> {
        let links = self.links.borrow();
        links
            .iter()
            .position(|link| link.rects.iter().any(|rect| rect.contains(pointer)))
    }
    /// Keeps `pieces`, with links to `targets`, whose text the caller shows.
    fn set_pieces(&mut self, pieces: Vec<Piece>, targets: Vec<L>) {
        let mut links: Vec<LinkText> = Vec::new();
        let mut end = 0;
        for piece in &pieces {
            let start = end;
            end += piece.text.len();
            match piece.link {
                Some(index) if index < links.len() => {
                    links[index].name.push_str(&piece.text);
                    links[index].range.end = end;
                }
                Some(_) => links.push(LinkText {
                    name: piece.text.clone(),
                    range: start..end,
                    rects: Vec::new(),
                }),
                None => {}
            }
        }
        self.pieces = pieces;
        self.links.replace(links);
        self.targets.replace(targets);
    }
}
impl<L: Clone + 'static> Widget for Paragraph<L> {
    fn framing(&self) -> Framing {
        match self.heading {
            Some(_) => Framing::Heading,
            None => Framing::Content,
        }
    }
    fn theme_changed(&mut self, theme: &Theme) {
        self.font_system = theme.font_system().clone();
        self.text.invalidate();
    }
    fn measure(&mut self, available_space: PhysicalSizeLimit, context: &mut LayoutContext) -> PhysicalSize {
        let font = crate::theme::font(context.theme(), self.font);
        self.text.measure(&self.font_system, font, available_space, context)
    }
    fn layout(&mut self, area: &Area, _context: &mut LayoutContext) {
        self.text.layout(area);
        for link in self.links.borrow_mut().iter_mut() {
            link.rects = text_rects(&self.text.text(), link.range.clone(), area);
        }
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let link = self.link_at(input.pointer).filter(|_| !input.blocked);
        match input.event {
            InputKind::PointerDown { .. } if input.event.is_primary_down() => {
                self.pressed = link.map(|link| (link, input.pointer));
                self.selecting = false;
            }
            _ if !input.captured => {}
            InputKind::PointerMove => {
                // A press that moves away is a drag, which selects text in a document.
                if let Some((_, at)) = self.pressed
                    && (input.pointer - at).to_f32().length() >= context.drag_distance()
                {
                    self.pressed = None;
                    context.queue(
                        &self.drag,
                        LinkDrag {
                            from: at,
                            to: input.pointer,
                        },
                    );
                }
            }
            _ if input.event.is_primary_up() => {
                self.selecting = false;
                if let Some((pressed, _)) = self.pressed.take()
                    && self.link_at(input.pointer) == Some(pressed)
                {
                    context.queue(&self.open, pressed);
                }
            }
            _ => {}
        }
        // Consuming the pointer shows its cursor: over a link, and over text that can be selected. The rest of the text
        // lets it through, and presses always go to the document.
        let moved = matches!(input.event, InputKind::PointerMove);
        let over_link = link.is_some() && (input.event.is_primary_down() || moved);
        let over_text = moved && self.text.is_in_document() && input.pointer_over(context.area().content_rect);
        if over_link || over_text || (input.captured && input.event.is_pointer()) {
            InputAction::Block
        } else {
            InputAction::Pass
        }
    }
    fn cursor(&self, pointer: PhysicalPoint, _area: &Area) -> CursorIcon {
        if !self.selecting && self.link_at(pointer).is_some() {
            CursorIcon::Pointer
        } else if self.selecting || self.text.is_in_document() {
            CursorIcon::Text
        } else {
            CursorIcon::Default
        }
    }
    fn draw(&mut self, context: &mut DrawContext) {
        self.text.draw(context, self.color);
    }
    fn selectable_text(&self) -> Option<&SelectableText> {
        Some(&self.text)
    }
    fn accessibility(&self, node: &mut accesskit::Node, context: &mut accessibility::AccessibilityContext) {
        match self.heading {
            Some(level) => {
                node.set_role(accesskit::Role::Heading);
                node.set_level(level.number());
            }
            None => node.set_role(accesskit::Role::Paragraph),
        }
        // The links are nodes already. The text before, between and after them goes in its place.
        let links = self.links.borrow();
        let mut start = 0;
        let mut index = 0;
        let layout = self.text.text();
        let text = layout.text();
        let ends = links.iter().map(|link| link.range.clone());
        for link in ends.chain(std::iter::once(text.len()..text.len())) {
            if link.start > start {
                let mut run = accesskit::Node::new(accesskit::Role::Label);
                run.set_value(&text[start..link.start]);
                if let Some(bounds) = bounds(&text_rects(&layout, start..link.start, context.area())) {
                    run.set_bounds(context.bounds(bounds));
                }
                self.text.shared().add_runs(start..link.start, |line, origin| {
                    let id = context.add_node(line.access_node(origin, context));
                    run.push_child(id);
                    id
                });
                context.insert_child(index, run);
                index += 1;
            }
            start = link.end;
            index += 1;
        }
    }
}

/// Where `range` of `text`, drawn in the content box of `area`, is shown, in whole pixels.
fn text_rects(text: &TextLayout, range: Range<usize>, area: &Area) -> Vec<PhysicalRect> {
    let origin = area.content_rect.origin.to_vector();
    (text.range_rects(range).into_iter())
        .map(|rect| rect.round_out().to_i32().to_rect().translate(origin))
        .collect()
}
/// The smallest rectangle around `rects`, or `None` if there are none.
fn bounds(rects: &[PhysicalRect]) -> Option<PhysicalRect> {
    rects.iter().copied().reduce(|a, b| a.union(&b))
}

impl<L: Clone + 'static> WidgetId<Paragraph<L>> {
    /// The text, without the styles of its spans. Empty if the paragraph has been deleted.
    pub fn text(&self, gui: &Gui) -> String {
        (gui.get_widget(*self)).map_or_else(String::new, |paragraph| paragraph.text.text().text().to_string())
    }
    /// Replaces the text, and requests layout, since its size may change. A link that has the keyboard focus keeps it
    /// if there is still one at its place among the links, so text can be added at the end while the user reads, and so
    /// does what the user selected in a [`Document`], unless its text changes. If the text is what is shown already,
    /// only what its links lead to is replaced. Does nothing if the paragraph has been deleted.
    pub fn set_spans(&self, gui: &mut Gui, spans: impl IntoIterator<Item = Span<L>>) {
        let Some(paragraph) = gui.get_widget(*self) else {
            return;
        };
        let mut pieces = Vec::new();
        let mut targets = Vec::new();
        for span in spans {
            // A link without text couldn't be seen, but could be focused.
            if span.pieces.iter().all(|(text, _)| text.is_empty()) {
                continue;
            }
            let link = span.link.map(|target| {
                targets.push(target);
                targets.len() - 1
            });
            pieces.extend(
                (span.pieces.into_iter())
                    .filter(|(text, _)| !text.is_empty())
                    .map(|(text, style)| Piece { text, style, link }),
            );
        }
        if paragraph.pieces == pieces {
            paragraph.targets.replace(targets);
            return;
        }
        let (texts, open) = (paragraph.links.clone(), paragraph.open.clone());
        let text = paragraph.text.shared().clone();
        let count = targets.len();
        text.change(gui, |text| {
            text.set_rich_text(pieces.iter().map(|piece| (piece.text.as_str(), piece.style)))
        });
        if let Some(paragraph) = gui.get_widget_mut(*self) {
            paragraph.set_pieces(pieces, targets);
        }
        for link in gui.children(*self).to_vec().into_iter().skip(count) {
            gui.delete(link);
        }
        for index in gui.children(*self).len()..count {
            let link = Link {
                index,
                text: text.clone(),
                texts: texts.clone(),
                open: open.clone(),
            };
            let link = NodeBuilder::new().build_widget(gui, link);
            gui.add_child(*self, link);
        }
        gui.request_layout(*self);
    }
    /// Shows the text that `spans` makes of the app's state, from now on: see [`Gui::follow_state`].
    pub fn follow<A: 'static, S: IntoIterator<Item = Span<L>>>(
        &self,
        gui: &mut Gui,
        spans: impl Fn(&A) -> S + 'static,
    ) {
        let id = *self;
        gui.follow_state(id, move |gui, state| id.set_spans(gui, spans(state)));
    }
    /// Selects text as `drag` says, if the paragraph is in a document.
    fn drag(&self, gui: &mut Gui, drag: LinkDrag) {
        let id = NodeId::from(*self);
        let around = std::iter::successors(gui.parent(id), |node| gui.parent(*node));
        let document = around.into_iter().find_map(|node| gui.widget_id::<Document>(node));
        if let Some(document) = document {
            document.drag_inside(gui, id, drag.from, drag.to);
            if let Some(paragraph) = gui.get_widget_mut(*self) {
                paragraph.selecting = true;
            }
        }
    }
    /// Focuses the link at `index` and queues the app's handler with what it leads to.
    fn open(&self, context: &mut EventContext, index: usize) {
        let gui = context.gui();
        let Some(paragraph) = gui.get_widget(*self) else {
            return;
        };
        let target = paragraph.targets.borrow().get(index).cloned();
        let on_open = paragraph.on_open.clone();
        if let Some(target) = target {
            if let Some(link) = gui.children(*self).get(index).copied() {
                gui.set_focus(link);
            }
            context.executor().queue_from(*self, &on_open, target);
        }
    }
}

/// A link of a [`Paragraph`], for the keyboard and assistive technology: a node over the whole paragraph that doesn't
/// take the pointer. The paragraph lays it out and draws it with the rest of its text, and handles clicks.
struct Link {
    /// Its place among the paragraph's links.
    index: usize,
    /// The paragraph's text.
    text: Rc<SharedText>,
    texts: LinkTexts,
    open: EventFn<usize>,
}

impl Link {
    /// The parts of the lines it is on.
    fn rects(&self) -> Vec<PhysicalRect> {
        let texts = self.texts.borrow();
        texts.get(self.index).map_or(Vec::new(), |link| link.rects.clone())
    }
}
impl Widget for Link {
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        if input.focused && input.event.key().is_some_and(|key| key.is_first_press(Key::Enter)) {
            context.queue(&self.open, self.index);
            return InputAction::Block;
        }
        InputAction::Pass
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn focusable(&self) -> bool {
        true
    }
    fn focus_rect(&self, area: &Area, theme: &Theme) -> PhysicalRect {
        bounds(&self.focus_rects(area, theme)).unwrap_or(area.border_rect())
    }
    fn focus_rects(&self, area: &Area, theme: &Theme) -> Vec<PhysicalRect> {
        // The ring is inside the rectangle, so this makes room for it beside the text, but no more, since other text,
        // such as a comma, can follow at once.
        let space = (theme.grid() / 2).to_physical(area.scale);
        self.rects().iter().map(|rect| rect.inflate(space, 0)).collect()
    }
    fn reveal_rect(&self, area: &Area) -> PhysicalRect {
        self.rects().first().copied().unwrap_or(area.content_rect)
    }
    fn accessibility(&self, node: &mut accesskit::Node, context: &mut accessibility::AccessibilityContext) {
        node.set_role(accesskit::Role::Link);
        if let Some(link) = self.texts.borrow().get(self.index) {
            node.set_label(link.name.as_str());
            if let Some(bounds) = bounds(&link.rects) {
                node.set_bounds(context.bounds(bounds));
            }
            self.text.add_runs(link.range.clone(), |line, origin| {
                context.add_child(line.access_node(origin, context))
            });
        }
        node.add_action(accesskit::Action::Click);
    }
    fn accessibility_action(&mut self, request: &accesskit::ActionRequest, context: &mut InputContext) -> bool {
        let clicked = request.action == accesskit::Action::Click;
        if clicked {
            context.queue(&self.open, self.index);
        }
        clicked
    }
}

/// Builds a [`Paragraph`]. Create one with [`Paragraph::builder`].
///
/// ```no_run
/// # use frit::*;
/// #[derive(Clone)]
/// enum Page {
///     Guide,
/// }
/// # struct App;
/// # impl App { fn show(&mut self, page: Page) {} }
/// # fn example(gui: &mut Gui) {
/// Paragraph::builder([
///     "Read ".into(),
///     Span::link("the guide", Page::Guide),
///     " or run ".into(),
///     Span::code("cargo doc"),
///     ".".into(),
/// ])
/// .build(gui, |mut context, page| context.app::<App>().show(page));
/// # }
/// ```
#[must_use]
pub struct ParagraphBuilder<L> {
    node: NodeBuilder,
    spans: Vec<Span<L>>,
    font: FontRole,
    heading: Option<HeadingLevel>,
    color: Option<ColorRole>,
    align: TextAlign,
}

impl<L: Clone + 'static> ParagraphBuilder<L> {
    /// Sets the font role of the text, such as [`FontRole::SMALL`], which gives its size, line height and weight. The
    /// default is [`FontRole::BODY`]. A [heading](Self::heading) has the font of its level instead.
    pub fn font(mut self, font: FontRole) -> Self {
        self.font = font;
        self
    }
    /// Makes it the heading of a section at `level`: what is below it in its column, up to the next heading of that
    /// level or above. It has the font of its level, and assistive technology can go from one heading to the next.
    ///
    /// A heading starts something new, so it has more space above it than what else is in the column
    /// ([`MetricRole::SPACING_SECTION`], if the column's gap is smaller), unless it comes first
    /// ([`Framing::Heading`]).
    pub fn heading(mut self, level: HeadingLevel) -> Self {
        self.heading = Some(level);
        self
    }
    /// Draws the text in the color the theme gives `role`, instead of the foreground color. Links keep theirs.
    pub fn color(mut self, role: ColorRole) -> Self {
        self.color = Some(role);
        self
    }
    /// Sets the horizontal alignment. The default is [`TextAlign::Start`].
    pub fn align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }
    /// Creates the paragraph. `on_open` is called with what a link leads to when it is opened.
    pub fn build<F>(self, gui: &mut Gui, on_open: F) -> WidgetId<Paragraph<L>>
    where
        F: Fn(EventContext<Paragraph<L>>, L) + 'static,
    {
        let id = Rc::new(Cell::new(None::<WidgetId<Paragraph<L>>>));
        let mut text = TextLayout::new("");
        text.set_align(self.align);
        let paragraph = Paragraph {
            font_system: gui.font_system().clone(),
            text: SelectableText::new(text),
            font: self.heading.map_or(self.font, HeadingLevel::font),
            heading: self.heading,
            color: self.color,
            pieces: Vec::new(),
            links: LinkTexts::default(),
            targets: RefCell::default(),
            open: {
                let id = id.clone();
                EventFn::new(move |mut context, index| {
                    if let Some(paragraph) = id.get() {
                        paragraph.open(&mut context, index);
                    }
                })
            },
            on_open: EventFn::new(on_open),
            pressed: None,
            drag: {
                let id = id.clone();
                EventFn::new(move |mut context, drag| {
                    if let Some(paragraph) = id.get() {
                        paragraph.drag(context.gui(), drag);
                    }
                })
            },
            selecting: false,
        };
        let paragraph = self.node.build_widget(gui, paragraph);
        id.set(Some(paragraph));
        paragraph.set_spans(gui, self.spans);
        paragraph
    }
}
impl<L> Builder for ParagraphBuilder<L> {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
