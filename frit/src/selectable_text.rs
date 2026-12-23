//! Text that a [`Document`] lets the user select, and the selection, which runs through the texts of a document.

use std::{
    cell::{Cell, Ref, RefCell},
    ops::Range,
    rc::Rc,
};

use parley::{Affinity, Cursor, Selection};

use crate::{
    accessibility::{
        AccessibilityContext,
        accesskit::{Node as AccessNode, NodeId as AccessId, TextPosition},
    },
    render::Quad,
    text_runs::{TextRun, position_in_runs, text_runs},
    *,
};

/// The text of a widget that shows text to be read, such as a [`Paragraph`], which a [`Document`] around the widget
/// lets the user select. The widget keeps it, returns it from [`Widget::selectable_text`], and lays it out and draws it
/// with these methods, which draw the selection too. Outside a document, it is text like any other.
///
/// ```no_run
/// # use frit::*;
/// /// Text in the font for code.
/// struct Listing {
///     text: SelectableText,
///     font_system: FontSystem,
/// }
/// impl Widget for Listing {
///     fn measure(
///         &mut self,
///         space: PhysicalSizeLimit,
///         context: &mut LayoutContext,
///     ) -> PhysicalSize {
///         let font = context.theme().font(FontRole::CODE).unwrap();
///         self.text.measure(&self.font_system, font, space, context)
///     }
///     fn layout(&mut self, area: &Area, _: &mut LayoutContext) {
///         self.text.layout(area);
///     }
///     fn draw(&mut self, context: &mut DrawContext) {
///         self.text.draw(context, None);
///     }
///     fn selectable_text(&self) -> Option<&SelectableText> {
///         Some(&self.text)
///     }
///     fn accessibility(
///         &self,
///         node: &mut accessibility::accesskit::Node,
///         context: &mut accessibility::AccessibilityContext,
///     ) {
///         node.set_role(accessibility::accesskit::Role::Paragraph);
///         self.text.accessibility(context);
///     }
/// }
/// ```
pub struct SelectableText {
    shared: Rc<SharedText>,
}

impl SelectableText {
    /// Text to lay out and draw as `text`.
    pub fn new(text: TextLayout) -> Self {
        let shared = SharedText {
            text: RefCell::new(text),
            origin: Cell::default(),
            selected: RefCell::default(),
            in_document: Cell::default(),
            runs: RefCell::default(),
        };
        SelectableText {
            shared: Rc::new(shared),
        }
    }
    /// The text as it was last laid out.
    pub fn text(&self) -> Ref<'_, TextLayout> {
        self.shared.text.borrow()
    }
    /// Changes the text with `change`. The caller requests layout.
    ///
    /// If some of the text is selected, it stays selected if it is the same: text can be added after a selection that
    /// ends here. Otherwise nothing in the document is selected any more.
    pub fn change(&self, gui: &mut Gui, change: impl FnOnce(&mut TextLayout)) {
        self.shared.change(gui, change);
    }
    /// Has the text shaped again when it is measured next, after the theme's fonts changed.
    pub fn invalidate(&self) {
        self.shared.text.borrow_mut().invalidate();
    }
    /// Lays the text out in `font`, no wider than `available_space`, and returns its size, for [`Widget::measure`].
    pub fn measure(
        &self,
        font_system: &FontSystem,
        font: Font,
        available_space: PhysicalSizeLimit,
        context: &LayoutContext,
    ) -> PhysicalSize {
        if available_space.is_empty() {
            return PhysicalSize::zero();
        }
        let mut text = self.shared.text.borrow_mut();
        text.layout(font_system, font, context.scale(), available_space.width.bound())
    }
    /// Breaks the text into the lines that are drawn in the content box of `area`, for [`Widget::layout`].
    pub fn layout(&self, area: &Area) {
        self.shared
            .text
            .borrow_mut()
            .break_lines(Some(area.content_rect.width()));
        self.shared.origin.set(area.content_rect.origin);
    }
    /// Draws the text where it was laid out, in the color of `role`, or the foreground color if that is `None`, and
    /// what is selected on [`ColorRole::SELECTION`], if the document has the focus or its context menu is open.
    pub fn draw(&self, context: &mut DrawContext, role: Option<ColorRole>) {
        let text = self.text();
        let origin = self.shared.origin.get();
        let renderer = context.renderer();
        let color = |renderer: &GuiRenderer| role.map_or(renderer.foreground(), |role| renderer.text_color(role));
        renderer.draw_text(&text, origin, color(renderer));
        let selected = self.shared.selected.borrow();
        let Some(selected) = selected.as_ref().filter(|selected| {
            let document = selected.selection.document.get();
            // Its context menu has the focus while it is open, and copies what is selected.
            let returns = document.is_some_and(|document| renderer.returns_focus.contains(&document.into()));
            selected.selection.focused.get() || returns
        }) else {
            return;
        };
        // Drawn again over the selection's color, in the colors that can be read on it.
        let highlighted = std::mem::replace(&mut renderer.highlighted, true);
        let fill = renderer.color(ColorRole::SELECTION);
        for rect in self.shared.selection_rects(&selected.range) {
            renderer.push_scroll_area(rect, PhysicalVector::zero());
            renderer.draw_theme_quad(Quad {
                rect: rect.to_box2d(),
                uv: GuiRenderer::UV_WHITE,
                color: fill,
            });
            renderer.draw_text(&text, origin, color(renderer));
            renderer.pop_scroll_area();
        }
        renderer.highlighted = highlighted;
    }
    /// Describes the text to assistive technology, for [`Widget::accessibility`]: adds it to the widget's node, by
    /// line, so that it can be read by character and word, and selected.
    pub fn accessibility(&self, context: &mut AccessibilityContext) {
        let length = self.text().text().len();
        self.shared.add_runs(0..length, |run, origin| {
            let node = run.access_node(origin, context);
            context.add_child(node)
        });
    }
    /// Whether the text can be selected, since it is in a [`Document`], so that the widget shows [`CursorIcon::Text`]
    /// over it. It is known once the pointer is over the document.
    pub fn is_in_document(&self) -> bool {
        self.shared.in_document.get()
    }
    pub(crate) fn shared(&self) -> &Rc<SharedText> {
        &self.shared
    }
    /// Forgets the nodes that [`accessibility`](Self::accessibility) added to the last tree.
    pub(crate) fn forget_runs(&self) {
        self.shared.runs.borrow_mut().clear();
    }
    /// Tells assistive technology which of the text's runs, all of which are in `nodes`, are on the same line: those of
    /// a paragraph's links and the text around them are in nodes of their own.
    pub(crate) fn join_lines(&self, nodes: &mut [(AccessId, AccessNode)]) {
        let mut runs = self.shared.runs.borrow_mut();
        runs.sort_by_key(|(_, run)| run.range.start);
        let mut change = |id: AccessId, change: &dyn Fn(&mut AccessNode)| {
            // They were added last.
            if let Some((_, node)) = nodes.iter_mut().rev().find(|(node, _)| *node == id) {
                change(node);
            }
        };
        for ((before, first), (after, second)) in runs.iter().zip(runs.iter().skip(1)) {
            if first.line == second.line {
                change(*before, &|node| node.set_next_on_line(*after));
                change(*after, &|node| node.set_previous_on_line(*before));
            }
        }
    }
}
impl Drop for SelectableText {
    fn drop(&mut self) {
        // The widget was deleted, and what was selected isn't there any more.
        let selection = (self.shared.selected.borrow().as_ref()).map(|selected| selected.selection.clone());
        if let Some(selection) = selection {
            selection.clear();
        }
    }
}

/// The text of a [`SelectableText`], which the document whose selection it is in keeps too.
pub(crate) struct SharedText {
    text: RefCell<TextLayout>,
    /// The text's top left corner, in the coordinates of the widget's area.
    origin: Cell<PhysicalPoint>,
    selected: RefCell<Option<Selected>>,
    /// Whether the document it is in has seen it.
    pub in_document: Cell<bool>,
    /// The text runs in the last accessibility tree, and their nodes.
    runs: RefCell<Vec<(AccessId, TextRun)>>,
}

/// The part of a text that is selected. It is empty where a selection only starts or ends beside the text.
struct Selected {
    range: Range<usize>,
    selection: Rc<DocumentSelection>,
}

/// How far a key moves the end of a selection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Motion {
    Left { word: bool },
    Right { word: bool },
    Up,
    Down,
    LineStart,
    LineEnd,
    DocumentStart,
    DocumentEnd,
}

/// What a drag selects by, as the clicks it starts with say.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Unit {
    Character,
    Word,
    /// A line as line breaks in the text make it, not as it is wrapped.
    Line,
}

impl SharedText {
    pub fn text(&self) -> Ref<'_, TextLayout> {
        self.text.borrow()
    }
    /// See [`SelectableText::change`].
    pub fn change(self: &Rc<Self>, gui: &mut Gui, change: impl FnOnce(&mut TextLayout)) {
        let selection = (self.selected.borrow().as_ref()).map(|selected| {
            let before = self.text().text().to_string();
            (selected.range.clone(), selected.selection.clone(), before)
        });
        change(&mut self.text.borrow_mut());
        let Some((range, selection, before)) = selection else {
            return;
        };
        let same = {
            let text = self.text();
            // The selection goes on in the next text, so what is added here would be in it.
            let ends_here = (selection.texts.borrow().last()).is_some_and(|(_, last)| Rc::ptr_eq(last, self));
            text.text() == before || (ends_here && text.text().get(..range.end) == before.get(..range.end))
        };
        if !same {
            selection.clear();
            if let Some(document) = selection.document.get() {
                document.enable_commands(gui);
            }
        }
    }
    pub fn start(&self) -> Cursor {
        Cursor::from_byte_index(self.text().parley(), 0, Affinity::Downstream)
    }
    pub fn end(&self) -> Cursor {
        Cursor::from_byte_index(self.text().parley(), usize::MAX, Affinity::Upstream)
    }
    /// `cursor` in the text as it is now.
    pub fn refreshed(&self, cursor: Cursor) -> Cursor {
        cursor.refresh(self.text().parley())
    }
    /// `point`, in the coordinates of the widget's area, relative to the text.
    fn local(&self, point: PhysicalPoint) -> (f32, f32) {
        let point = point - self.origin.get();
        (point.x as f32, point.y as f32)
    }
    /// The start and the end of the `unit` of text at `point`, in the coordinates of the widget's area, or nearest it.
    pub fn unit_at(&self, point: PhysicalPoint, unit: Unit) -> (Cursor, Cursor) {
        let text = self.text();
        let layout = text.parley();
        let (x, y) = self.local(point);
        let selection = match unit {
            Unit::Character => Selection::from_point(layout, x, y),
            Unit::Word => Selection::word_from_point(layout, x, y),
            Unit::Line => Selection::hard_line_from_point(layout, x, y),
        };
        (selection.anchor(), selection.focus())
    }
    /// Where `cursor` is moved along a line by `motion`, which stays in the text.
    pub fn moved(&self, cursor: Cursor, motion: Motion) -> Cursor {
        let text = self.text();
        let layout = text.parley();
        let selection = Selection::from(cursor);
        let moved = match motion {
            Motion::Left { word: false } => return cursor.previous_visual(layout),
            Motion::Left { word: true } => return cursor.previous_visual_word(layout),
            Motion::Right { word: false } => return cursor.next_visual(layout),
            Motion::Right { word: true } => return cursor.next_visual_word(layout),
            Motion::LineStart => selection.line_start(layout, false),
            Motion::LineEnd => selection.line_end(layout, false),
            Motion::Up | Motion::Down | Motion::DocumentStart | Motion::DocumentEnd => selection,
        };
        moved.focus()
    }
    /// Where a caret at `cursor` would be, as high as its line, in the coordinates of the widget's area.
    pub fn caret_rect(&self, cursor: Cursor) -> PhysicalRect {
        let caret = cursor.geometry(self.text().parley(), 1.0);
        let min = PhysicalPoint::new(caret.x0.floor() as i32, caret.y0.floor() as i32);
        let size = PhysicalSize::new(1, (caret.y1 - caret.y0).ceil() as i32);
        PhysicalRect::new(min, size).translate(self.origin.get().to_vector())
    }
    /// The lines of the text, from the top, in the coordinates of the widget's area.
    pub fn lines(&self) -> Vec<PhysicalRect> {
        let origin = self.origin.get().to_vector();
        (self.text().lines())
            .map(|line| line.rect.round().to_i32().to_rect().translate(origin))
            .collect()
    }
    /// What the selection covers of `range`, in the coordinates of the widget's area.
    fn selection_rects(&self, range: &Range<usize>) -> Vec<PhysicalRect> {
        let text = self.text();
        let layout = text.parley();
        let selection = Selection::new(
            Cursor::from_byte_index(layout, range.start, Affinity::Downstream),
            Cursor::from_byte_index(layout, range.end, Affinity::Upstream),
        );
        let origin = self.origin.get();
        (selection.geometry(layout).into_iter())
            .map(|(rect, _)| {
                let min = PhysicalPoint::new(rect.x0.floor() as i32, rect.y0.floor() as i32);
                let max = PhysicalPoint::new(rect.x1.ceil() as i32, rect.y1.ceil() as i32);
                PhysicalRect::new(min, (max - min).to_size()).translate(origin.to_vector())
            })
            .collect()
    }
    /// Whether `point`, in the coordinates of the widget's area, is on selected text.
    pub fn is_selected_at(&self, point: PhysicalPoint) -> bool {
        let selected = self.selected.borrow();
        (selected.as_ref())
            .is_some_and(|selected| (self.selection_rects(&selected.range).iter()).any(|rect| rect.contains(point)))
    }
    /// Describes `range` of the text to assistive technology, as runs that `add` adds, given where the text is.
    pub fn add_runs(&self, range: Range<usize>, mut add: impl FnMut(&TextRun, (f32, f32)) -> AccessId) {
        let text = self.text();
        let length = text.text().len();
        let origin = self.origin.get().to_f32().to_tuple();
        let ends = range.end == length;
        let mut runs = text_runs(text.parley(), text.text(), range);
        if ends && let Some(last) = runs.last_mut() {
            // Otherwise a screen reader would read the next paragraph as part of this one.
            last.end_paragraph();
        }
        let mut added = self.runs.borrow_mut();
        for run in runs {
            added.push((add(&run, origin), run));
        }
    }
    /// The place of `index` in the last accessibility tree.
    pub fn access_position(&self, index: usize) -> Option<TextPosition> {
        let runs = self.runs.borrow();
        let (run, character_index) = position_in_runs(runs.iter().map(|(_, run)| run), index)?;
        let node = runs[run].0;
        Some(TextPosition { node, character_index })
    }
    /// The place in the text that `position` of the last accessibility tree is, if it is in this text.
    pub fn cursor_at(&self, position: &TextPosition) -> Option<Cursor> {
        let runs = self.runs.borrow();
        let (_, run) = runs.iter().find(|(id, _)| *id == position.node)?;
        let index = run.index_of(position.character_index);
        Some(Cursor::from_byte_index(
            self.text().parley(),
            index,
            Affinity::Downstream,
        ))
    }
}

/// A place in the text of a document: one end of its selection.
#[derive(Clone)]
pub(crate) struct Position {
    /// The node whose text it is in.
    pub node: NodeId,
    pub text: Rc<SharedText>,
    pub cursor: Cursor,
}

/// The selection of a [`Document`], shared with the texts it covers, which draw it.
#[derive(Default)]
pub(crate) struct DocumentSelection {
    /// The document, once it is built.
    pub document: Cell<Option<WidgetId<Document>>>,
    /// Whether the document has the keyboard focus. The selection shows only then, and while a popup it gets the
    /// focus back from is open.
    pub focused: Cell<bool>,
    /// Where the selection was started and where it was extended to. They are in the same place while nothing is
    /// selected, but the user clicked, so that it can be extended from there.
    ends: RefCell<Option<(Position, Position)>>,
    /// The texts from one end to the other, in the order of the document.
    texts: RefCell<Vec<(NodeId, Rc<SharedText>)>>,
}

impl DocumentSelection {
    /// The start and the end that moves.
    pub fn ends(&self) -> Option<(Position, Position)> {
        self.ends.borrow().clone()
    }
    /// Selects nothing.
    pub fn clear(&self) {
        self.ends.take();
        for (_, text) in self.texts.take() {
            text.selected.take();
        }
    }
    /// Selects from `anchor` to `focus` in `texts`, those of the document in order. Selects nothing if either isn't in
    /// one of them.
    pub fn select(self: &Rc<Self>, texts: &[(NodeId, Rc<SharedText>)], anchor: Position, focus: Position) {
        self.clear();
        let place = |position: &Position| texts.iter().position(|(node, _)| *node == position.node);
        let (Some(anchor_text), Some(focus_text)) = (place(&anchor), place(&focus)) else {
            return;
        };
        let anchor_place = (anchor_text, anchor.cursor.index());
        let focus_place = (focus_text, focus.cursor.index());
        let (start, end) = (anchor_place.min(focus_place), anchor_place.max(focus_place));
        let selected = &texts[start.0..=end.0];
        for (index, (_, text)) in (start.0..).zip(selected) {
            let from = if index == start.0 { start.1 } else { 0 };
            let to = if index == end.0 {
                end.1
            } else {
                text.text().text().len()
            };
            text.selected.replace(Some(Selected {
                range: from..to,
                selection: self.clone(),
            }));
        }
        self.texts.replace(selected.to_vec());
        self.ends.replace(Some((anchor, focus)));
    }
    /// The selected part of each text it covers, with its node, in order.
    pub fn parts(&self) -> Vec<(NodeId, String)> {
        (self.texts.borrow().iter())
            .map(|(node, text)| {
                let selected = text.selected.borrow();
                let range = selected.as_ref().map_or(0..0, |selected| selected.range.clone());
                (*node, text.text().text()[range].to_string())
            })
            .collect()
    }
    /// Whether nothing is selected.
    pub fn is_empty(&self) -> bool {
        let texts = self.texts.borrow();
        texts.len() < 2
            && texts.iter().all(|(_, text)| {
                let selected = text.selected.borrow();
                (selected.as_ref()).is_none_or(|selected| selected.range.is_empty())
            })
    }
}
