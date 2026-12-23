use std::{cell::Cell, time::Duration};

use super::scroll::Viewport;
use crate::{
    accessibility::accesskit::{self, TextPosition, TextSelection},
    selectable_text::{DocumentSelection, Motion, Position, SharedText, Unit},
    *,
};

/// How often a selection is extended, scrolling to where it goes, while the pointer is held outside the view.
pub(super) const HOLD_INTERVAL: Duration = Duration::from_millis(50);

/// Something to read, whose text the user can select and copy: a message, a page of help, an answer in a conversation.
///
/// It is a column of whatever it holds. The text of each [`Paragraph`] in it, however deep, is selected as one text:
/// with the pointer, by dragging from anywhere in the document (a double click selects words, and a triple click
/// lines), and from the keyboard, with Ctrl+A and then Shift and the arrow keys. Copying it (Ctrl+C, or Copy in its
/// context menu) copies plain text, with each paragraph on a line of its own, and those side by side in a row or a
/// grid separated by tabs. On Linux, it becomes the primary selection too.
///
/// Labels in it aren't selected, since they name things rather than say something, and its controls and links work as
/// they do elsewhere. Use a document of its own for each thing that is read on its own, such as each message of a
/// conversation in a [`Feed`]: a selection stays in one document.
///
/// It is one stop for Tab, before the links and controls in it. Its selection shows while it has the keyboard focus, or
/// its context menu does.
/// Create one with [`Document::builder`].
pub struct Document {
    selection: Rc<DocumentSelection>,
    /// What the drag in progress, or the last one, started with, which stays selected as it is extended.
    origin: Option<Origin>,
    /// Where Up and Down go along each line, in the document's coordinates, while they are pressed in a row.
    column: Option<i32>,
    /// The drag that extends the selection, if there is one.
    drag: Option<Drag>,
    /// Whether the pointer is over the document, or something in it.
    entered: bool,
    copy: Option<CommandId>,
    act: EventFn<Act>,
}

/// What a drag started with.
#[derive(Clone)]
struct Origin {
    start: Position,
    end: Position,
    unit: Unit,
}

/// A drag that extends the selection.
#[derive(Clone, Copy)]
struct Drag {
    /// Where the pointer is, in the coordinates of the top of the tree, which stay the same as the document scrolls.
    pointer: PhysicalPoint,
    /// Whether another widget captured the pointer: a paragraph whose link it started on, or a scroll area.
    elsewhere: bool,
    /// Whether the timer is running.
    timer: bool,
}

/// Something the user does with the selection, for the handler that has the [`Gui`]. Points are in the document's
/// coordinates.
#[derive(Clone, Debug)]
enum Act {
    /// The pointer moved onto the document.
    Enter,
    /// The primary button was pressed: a new selection, or the end of the one there is with Shift.
    Press {
        point: PhysicalPoint,
        clicks: u32,
        extend: bool,
        /// Whether something in the document used the press.
        taken: bool,
    },
    /// The pointer was moved while it was held.
    Drag(PhysicalPoint),
    /// The pointer is still held.
    Hold,
    /// It was released.
    Release,
    /// The secondary button was pressed, which opens the context menu.
    Menu {
        point: PhysicalPoint,
        /// Whether something in the document used the press.
        taken: bool,
    },
    Move(Motion),
    Copy,
    SelectAll,
    /// Assistive technology chose a selection.
    Select(TextSelection),
}

impl Document {
    /// A builder for a document named `name`, which assistive technology reads for it, with nothing in it yet. Add
    /// [`Paragraph`]s and other widgets with [`child`](ContainerBuilder::child).
    pub fn builder(name: &str) -> DocumentBuilder {
        DocumentBuilder {
            node: NodeBuilder::new()
                .modify_style(|style| style.direction = Direction::Column)
                .name(name),
        }
    }
    /// What `key` does, if the document uses it.
    fn key(&self, key: &KeyInput, focused: bool) -> Option<Act> {
        if !key.pressed {
            return None;
        }
        let base = Modifiers {
            shift: false,
            ..key.modifiers
        };
        if base == Modifiers::COMMAND && !key.modifiers.shift {
            return match key.key {
                Key::A => Some(Act::SelectAll),
                // With nothing to copy, it may be the app's shortcut.
                Key::C if focused && !self.selection.is_empty() => Some(Act::Copy),
                _ => None,
            };
        }
        // Without Shift, the keys scroll.
        if !focused || !key.modifiers.shift || self.selection.ends().is_none() {
            return None;
        }
        let word = base == Modifiers::WORD;
        let plain = base == Modifiers::NONE;
        let motion = match key.key {
            Key::ArrowLeft if plain || word => Motion::Left { word },
            Key::ArrowRight if plain || word => Motion::Right { word },
            Key::ArrowUp if plain => Motion::Up,
            Key::ArrowDown if plain => Motion::Down,
            Key::Home if plain => Motion::LineStart,
            Key::End if plain => Motion::LineEnd,
            Key::Home if base == Modifiers::COMMAND => Motion::DocumentStart,
            Key::End if base == Modifiers::COMMAND => Motion::DocumentEnd,
            _ => return None,
        };
        Some(Act::Move(motion))
    }
    /// Asks for the timer, if it isn't running already: moving the pointer doesn't put it off.
    fn hold(&mut self, context: &mut InputContext) {
        if let Some(drag) = self.drag.as_mut().filter(|drag| !drag.timer) {
            drag.timer = true;
            context.request_timer(HOLD_INTERVAL);
        }
    }
}
impl Widget for Document {
    fn framing(&self) -> Framing {
        Framing::Transparent
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let over = input.pointer_over(context.area().background_rect);
        match &input.event {
            InputKind::Key(key) if input.focus_within && !input.blocked => {
                let Some(act) = self.key(key, input.focused) else {
                    return InputAction::Pass;
                };
                context.queue(&self.act, act);
                InputAction::Block
            }
            InputKind::PointerDown { button, clicks } => {
                self.drag = None;
                let taken = input.taken_inside;
                let act = match button {
                    _ if !over && !taken => return InputAction::Pass,
                    PointerButton::Primary => Act::Press {
                        point: input.pointer,
                        clicks: *clicks,
                        extend: input.modifiers.shift,
                        taken,
                    },
                    PointerButton::Secondary => Act::Menu {
                        point: input.pointer,
                        taken,
                    },
                    _ => return InputAction::Pass,
                };
                context.queue(&self.act, act);
                InputAction::Block
            }
            InputKind::PointerMove => {
                let entered = over || input.taken_inside;
                if entered && !self.entered {
                    context.queue(&self.act, Act::Enter);
                }
                self.entered = entered;
                // The document sees the moves of a drag that another widget captured blocked.
                if self.drag.is_some_and(|drag| input.captured || drag.elsewhere) {
                    context.queue(&self.act, Act::Drag(input.pointer));
                    self.hold(context);
                } else {
                    self.drag = None;
                }
                if over || input.captured {
                    InputAction::Block
                } else {
                    InputAction::Pass
                }
            }
            event if event.is_primary_up() => {
                if self.drag.take().is_some() {
                    context.queue(&self.act, Act::Release);
                }
                if input.captured {
                    InputAction::Block
                } else {
                    InputAction::Pass
                }
            }
            event if event.is_pointer() && input.captured => InputAction::Block,
            _ => InputAction::Pass,
        }
    }
    fn timer(&mut self, context: &mut InputContext) {
        if let Some(drag) = &mut self.drag {
            drag.timer = false;
            context.queue(&self.act, Act::Hold);
            self.hold(context);
        }
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn cursor(&self, _pointer: PhysicalPoint, _area: &Area) -> CursorIcon {
        CursorIcon::Text
    }
    fn focusable(&self) -> bool {
        true
    }
    fn focus_changed(&mut self, focused: bool, _context: &mut FocusContext) {
        self.selection.focused.set(focused);
    }
    fn focus_rect(&self, area: &Area, theme: &Theme) -> PhysicalRect {
        // Beside the text rather than on it, in the space that containers leave around it.
        let space = theme.grid().to_physical(area.scale);
        area.content_rect.inflate(space, space)
    }
    fn reveal_rect(&self, area: &Area) -> PhysicalRect {
        // Where the user was, if there is a selection, for the context menu too.
        match self.selection.ends() {
            Some((_, focus)) => focus.text.caret_rect(focus.text.refreshed(focus.cursor)),
            None => area.content_rect,
        }
    }
    fn accessibility(&self, node: &mut accesskit::Node, _context: &mut accessibility::AccessibilityContext) {
        node.set_role(accesskit::Role::Document);
        node.add_action(accesskit::Action::SetTextSelection);
        let place = |position: Position| {
            let index = position.text.refreshed(position.cursor).index();
            position.text.access_position(index)
        };
        if let Some((anchor, focus)) = self.selection.ends()
            && let (Some(anchor), Some(focus)) = (place(anchor), place(focus))
        {
            node.set_text_selection(TextSelection { anchor, focus });
        }
    }
    fn accessibility_action(&mut self, request: &accesskit::ActionRequest, context: &mut InputContext) -> bool {
        match (request.action, &request.data) {
            (accesskit::Action::SetTextSelection, Some(accesskit::ActionData::SetTextSelection(selection))) => {
                context.queue(&self.act, Act::Select(*selection));
                true
            }
            _ => false,
        }
    }
}

type Texts = Vec<(NodeId, Rc<SharedText>)>;

/// Adds the selectable texts in `node` that are shown to `texts`, in order.
fn add_texts(gui: &Gui, node: NodeId, texts: &mut Texts) {
    let shown = gui.visibility(node) == Some(Visibility::Visible) && gui.area(node).is_some_and(|area| !area.hidden);
    if !shown {
        return;
    }
    if let Some(text) = gui.selectable_text(node) {
        texts.push((node, text.shared().clone()));
    }
    for child in gui.children(node) {
        // One inside another has a selection of its own.
        if gui.widget_id::<Document>(*child).is_none() {
            add_texts(gui, *child, texts);
        }
    }
}
/// The nodes around `node`, the nearest first.
fn around(gui: &Gui, node: NodeId) -> impl Iterator<Item = NodeId> {
    std::iter::successors(gui.parent(node), |node| gui.parent(*node))
}
/// How far `value` is from the nearest of `start..end`.
fn distance(value: i32, start: i32, end: i32) -> i32 {
    (start - value).max(value - (end - 1)).max(0)
}
/// The point nearest `point` that is no further outside `rect` than `space`.
fn clamp(point: PhysicalPoint, rect: PhysicalRect, space: i32) -> PhysicalPoint {
    let rect = rect.inflate(space, space);
    PhysicalPoint::new(
        point.x.clamp(rect.min_x(), (rect.max_x() - 1).max(rect.min_x())),
        point.y.clamp(rect.min_y(), (rect.max_y() - 1).max(rect.min_y())),
    )
}

/// `point`, or if it is closer than `edge` to a side of `view`, at least `space` outside it there.
fn push_out(point: PhysicalPoint, view: PhysicalRect, edge: i32, space: i32) -> PhysicalPoint {
    let axis = |value: i32, start: i32, end: i32| {
        if value >= end - edge {
            value.max(end + space)
        } else if value < start + edge {
            value.min(start - space)
        } else {
            value
        }
    };
    PhysicalPoint::new(
        axis(point.x, view.min_x(), view.max_x()),
        axis(point.y, view.min_y(), view.max_y()),
    )
}

impl WidgetId<Document> {
    /// The text the user has selected, as copying it gives it, or `None` if there is none. For an app's own command
    /// that does something with it, such as looking it up.
    pub fn selected_text(&self, gui: &Gui) -> Option<String> {
        let selection = &gui.get_widget(*self)?.selection;
        if selection.is_empty() {
            return None;
        }
        let mut text = String::new();
        let mut previous = None;
        for (node, part) in selection.parts() {
            if let Some(previous) = previous.replace(node) {
                text.push(if side_by_side(gui, previous, node) { '\t' } else { '\n' });
            }
            text.push_str(&part);
        }
        Some(text)
    }
    /// Selects from `from` to `to`, in the coordinates of `node`, which is inside the document and captured the
    /// pointer, and on as the pointer moves: for a paragraph, whose link was pressed and then dragged.
    pub(crate) fn drag_inside(&self, gui: &mut Gui, node: NodeId, from: PhysicalPoint, to: PhysicalPoint) {
        let Some(offset) = gui.scroll_offset(node, *self) else {
            return;
        };
        self.press(gui, from + offset, Unit::Character, false, true);
        self.act(gui, Act::Drag(to + offset));
        gui.set_focus(*self);
    }
    /// Whether the pointer was captured by a scroll area in the document, which takes every press over it, though it
    /// does nothing with it.
    fn is_scroll_area_pressed(&self, gui: &Gui) -> bool {
        let captured = gui.pointer_capture();
        captured.is_some_and(|node| {
            gui.widget_id::<Viewport>(node).is_some() && around(gui, node).any(|node| node == (*self).into())
        })
    }
    fn act(&self, gui: &mut Gui, act: Act) {
        match act {
            Act::Enter => {
                for (_, text) in self.texts(gui) {
                    text.in_document.set(true);
                }
            }
            Act::Press { taken: true, .. } if !self.is_scroll_area_pressed(gui) => {}
            Act::Press {
                point,
                clicks,
                extend,
                taken,
            } => {
                let unit = match clicks {
                    1 => Unit::Character,
                    2 => Unit::Word,
                    _ => Unit::Line,
                };
                self.press(gui, point, unit, extend && clicks == 1, taken);
                gui.set_focus(*self);
            }
            Act::Drag(point) => {
                let pointer = self.at_top(gui, point);
                if let Some(drag) = gui.get_widget_mut(*self).and_then(|document| document.drag.as_mut()) {
                    drag.pointer = pointer;
                    self.extend(gui, false);
                }
            }
            Act::Hold => self.extend(gui, true),
            Act::Release => self.set_primary(gui),
            Act::Menu { point, taken } => {
                // What used it may have a context menu of its own, but not if it is a scroll area around some text.
                let on_text =
                    |(node, _): &(NodeId, _)| gui.shown_rect(*node, *self).is_some_and(|rect| rect.contains(point));
                if taken && !self.texts(gui).iter().any(on_text) {
                    return;
                }
                let hit = self.hit(gui, point);
                if let Some((position, _)) = hit.filter(|(position, point)| !position.text.is_selected_at(*point)) {
                    self.select(gui, position.clone(), position);
                }
                gui.set_focus(*self);
            }
            Act::Move(motion) => self.move_end(gui, motion),
            Act::Copy => {
                if let Some(text) = self.selected_text(gui) {
                    gui.clipboard().set_text(&text);
                }
            }
            Act::SelectAll => {
                let texts = self.texts(gui);
                if let (Some(first), Some(last)) = (texts.first(), texts.last()) {
                    let position = |(node, text): &(NodeId, Rc<SharedText>), cursor| Position {
                        node: *node,
                        text: text.clone(),
                        cursor,
                    };
                    self.select(gui, position(first, first.1.start()), position(last, last.1.end()));
                    self.set_primary(gui);
                }
                gui.set_focus(*self);
            }
            Act::Select(TextSelection { anchor, focus }) => {
                let texts = self.texts(gui);
                let position = |place: &TextPosition| {
                    texts.iter().find_map(|(node, text)| {
                        Some(Position {
                            node: *node,
                            text: text.clone(),
                            cursor: text.cursor_at(place)?,
                        })
                    })
                };
                if let (Some(anchor), Some(focus)) = (position(&anchor), position(&focus)) {
                    self.select(gui, anchor, focus);
                    self.set_primary(gui);
                    self.reveal_end(gui);
                }
            }
        }
    }
    /// The texts of the document that are shown, in order.
    fn texts(&self, gui: &Gui) -> Texts {
        let mut texts = Texts::new();
        add_texts(gui, (*self).into(), &mut texts);
        texts
    }
    /// The top of the tree the document is in.
    fn top(&self, gui: &Gui) -> NodeId {
        around(gui, (*self).into()).last().unwrap_or((*self).into())
    }
    /// How far the scroll areas around the document have moved it.
    fn offset(&self, gui: &Gui) -> PhysicalVector {
        gui.scroll_offset(*self, self.top(gui)).unwrap_or_default()
    }
    fn at_top(&self, gui: &Gui, point: PhysicalPoint) -> PhysicalPoint {
        point + self.offset(gui)
    }
    /// How far outside a view a point can be, for scrolling to it at a speed the user can follow.
    fn reach(gui: &Gui) -> i32 {
        let line = crate::theme::font(gui.theme(), FontRole::BODY).line_height;
        (line * 2.0).to_physical(gui.scale_factor()).round() as i32
    }
    /// The place in the text at `point`, in the document's coordinates, or the nearest one, and the point in the
    /// coordinates of its node. `None` if there is no text.
    fn hit(&self, gui: &Gui, point: PhysicalPoint) -> Option<(Position, PhysicalPoint)> {
        let texts = self.texts(gui);
        let places = texts
            .iter()
            .filter_map(|(node, text)| Some((node, text, gui.shown_rect(*node, *self)?)));
        // The nearest line, and then the nearest text on it, as cells beside each other are.
        let (node, text, rect) = places.min_by_key(|(_, _, rect)| {
            (
                distance(point.y, rect.min_y(), rect.max_y()),
                distance(point.x, rect.min_x(), rect.max_x()),
            )
        })?;
        let point = clamp(point, rect, Self::reach(gui)) - gui.scroll_offset(*node, *self)?;
        let position = Position {
            node: *node,
            text: text.clone(),
            cursor: text.unit_at(point, Unit::Character).0,
        };
        Some((position, point))
    }
    /// Starts a selection of the `unit` at `point`, in the document's coordinates, or moves the end of the one there
    /// is, and drags it from there.
    fn press(&self, gui: &mut Gui, point: PhysicalPoint, unit: Unit, extend: bool, elsewhere: bool) {
        let Some((position, local)) = self.hit(gui, point) else {
            return;
        };
        let pointer = self.at_top(gui, point);
        let ends = gui.get_widget(*self).and_then(|document| document.selection.ends());
        let origin = match ends.filter(|_| extend) {
            Some((anchor, _)) => Origin {
                start: anchor.clone(),
                end: anchor,
                unit,
            },
            None => {
                let (start, end) = position.text.unit_at(local, unit);
                Origin {
                    start: Position {
                        cursor: start,
                        ..position.clone()
                    },
                    end: Position {
                        cursor: end,
                        ..position
                    },
                    unit,
                }
            }
        };
        if let Some(document) = gui.get_widget_mut(*self) {
            document.origin = Some(origin);
            document.drag = Some(Drag {
                pointer,
                elsewhere,
                timer: false,
            });
        }
        self.extend(gui, false);
    }
    /// Extends the selection from what the drag started with to where the pointer is. If the pointer is `held` out of
    /// view, or at the edge of it, which may be the edge of the screen, it scrolls there.
    fn extend(&self, gui: &mut Gui, held: bool) {
        let Some((drag, origin)) = gui
            .get_widget(*self)
            .and_then(|document| Some((document.drag?, document.origin.clone()?)))
        else {
            return;
        };
        let top = self.top(gui);
        let view = gui.shown_rect(*self, top);
        let reach = Self::reach(gui);
        let edge = gui.drag_distance().ceil() as i32;
        let pointer = match view {
            Some(view) if held => push_out(drag.pointer, view, edge, reach / 2),
            _ => drag.pointer,
        };
        let pointer = view.map_or(pointer, |view| clamp(pointer, view, reach));
        let Some((position, local)) = self.hit(gui, pointer - self.offset(gui)) else {
            return;
        };
        let (start, end) = position.text.unit_at(local, origin.unit);
        let texts = self.texts(gui);
        let place = |node: NodeId, cursor: parley::Cursor| {
            let index = texts.iter().position(|(text, _)| *text == node);
            (index, cursor.index())
        };
        let node = position.node;
        let (anchor, focus) = if place(node, start) < place(origin.start.node, origin.start.cursor) {
            (origin.end, start)
        } else if place(node, end) > place(origin.end.node, origin.end.cursor) {
            (origin.start, end)
        } else {
            // Inside what it started with.
            (origin.start, origin.end.cursor)
        };
        let focus = Position {
            cursor: focus,
            ..position
        };
        self.select(gui, anchor, focus);
        // A line that is only partly in view isn't scrolled to until the pointer leaves the view.
        let in_view = gui.shown_rect(node, top).is_some_and(|rect| rect.contains(pointer));
        if held && !in_view {
            self.reveal_end(gui);
        }
    }
    /// Selects from `anchor` to `focus`.
    fn select(&self, gui: &mut Gui, anchor: Position, focus: Position) {
        let texts = self.texts(gui);
        if let Some(document) = gui.get_widget_mut(*self) {
            document.column = None;
            document.selection.select(&texts, anchor, focus);
        }
        self.enable_commands(gui);
    }
    /// Scrolls to the end of the selection that moves.
    fn reveal_end(&self, gui: &mut Gui) {
        if let Some((_, focus)) = gui.get_widget(*self).and_then(|document| document.selection.ends()) {
            gui.reveal_part(focus.node, focus.text.caret_rect(focus.cursor));
        }
    }
    /// Moves the end of the selection as a key says.
    fn move_end(&self, gui: &mut Gui, motion: Motion) {
        let Some(document) = gui.get_widget(*self) else {
            return;
        };
        let Some((anchor, focus)) = document.selection.ends() else {
            return;
        };
        let column = document.column;
        let texts = self.texts(gui);
        let Some(index) = texts.iter().position(|(node, _)| *node == focus.node) else {
            return;
        };
        let cursor = focus.text.refreshed(focus.cursor);
        let at = |index: usize, cursor| {
            let (node, text) = &texts[index];
            Position {
                node: *node,
                text: text.clone(),
                cursor,
            }
        };
        let last = texts.len() - 1;
        let mut kept_column = None;
        let focus = match motion {
            Motion::DocumentStart => at(0, texts[0].1.start()),
            Motion::DocumentEnd => at(last, texts[last].1.end()),
            Motion::Up | Motion::Down => {
                let down = motion == Motion::Down;
                let offset = |node: NodeId| gui.scroll_offset(node, *self).unwrap_or_default();
                let caret = (focus.text.caret_rect(cursor)).translate(offset(focus.node));
                let x = column.unwrap_or(caret.min_x());
                kept_column = Some(x);
                // Every line past this one, whichever text it is in: the nearest one down or up, and then across.
                let lines = (texts.iter().enumerate()).flat_map(|(index, (node, text))| {
                    let offset = offset(*node);
                    (text.lines().into_iter()).map(move |line| (index, line.translate(offset)))
                });
                let past = lines.filter(|(_, line)| {
                    let middle = line.center().y;
                    if down {
                        middle > caret.max_y()
                    } else {
                        middle < caret.min_y()
                    }
                });
                let nearest = past.min_by_key(|(_, line)| {
                    (
                        (line.center().y - caret.center().y).abs(),
                        distance(x, line.min_x(), line.max_x()),
                    )
                });
                match nearest {
                    Some((index, line)) => {
                        let (node, text) = &texts[index];
                        let point = PhysicalPoint::new(x, line.center().y) - offset(*node);
                        at(index, text.unit_at(point, Unit::Character).0)
                    }
                    None if down => at(last, texts[last].1.end()),
                    None => at(0, texts[0].1.start()),
                }
            }
            _ => {
                let moved = focus.text.moved(cursor, motion);
                let sideways = matches!(motion, Motion::Left { .. } | Motion::Right { .. });
                if !sideways || moved.index() != cursor.index() {
                    at(index, moved)
                } else if cursor.index() == 0 && (index > 0 && matches!(motion, Motion::Left { .. })) {
                    at(index - 1, texts[index - 1].1.end())
                } else if cursor.index() == 0 && focus.text.end().index() > 0 {
                    // The start of the document, or of text that is read from the right.
                    match index.checked_sub(1) {
                        Some(previous) => at(previous, texts[previous].1.end()),
                        None => focus,
                    }
                } else if index < last {
                    at(index + 1, texts[index + 1].1.start())
                } else {
                    focus
                }
            }
        };
        self.select(gui, anchor, focus);
        if let Some(document) = gui.get_widget_mut(*self) {
            document.column = kept_column;
            // Shift and a click go on from here too.
            document.origin = None;
        }
        self.set_primary(gui);
        self.reveal_end(gui);
    }
    /// Makes what is selected the primary selection, once it is made.
    fn set_primary(&self, gui: &mut Gui) {
        if let Some(text) = self.selected_text(gui) {
            gui.clipboard().set_primary_text(&text);
        }
    }
    /// Enables Copy in the context menu while there is something to copy.
    pub(crate) fn enable_commands(&self, gui: &mut Gui) {
        let Some(document) = gui.get_widget(*self) else {
            return;
        };
        let enabled = !document.selection.is_empty();
        if let Some(copy) = document.copy
            && copy.is_enabled(gui) != enabled
        {
            copy.set_enabled(gui, enabled);
        }
    }
}

/// Whether `node` is on the same line as `previous`, the text before it: beside it in a row, or in the same row of a
/// grid.
fn side_by_side(gui: &Gui, previous: NodeId, node: NodeId) -> bool {
    let path = |node: NodeId| -> Vec<NodeId> { std::iter::once(node).chain(around(gui, node)).collect() };
    let (previous, node) = (path(previous), path(node));
    // The nearest container of both, and the nodes in it that each is in.
    let mut common = None;
    for (a, b) in previous.iter().rev().zip(node.iter().rev()) {
        if a != b {
            let index = |child| common.and_then(|parent| gui.children(parent).iter().position(|node| node == child));
            let (Some(style), Some(a), Some(b)) =
                (common.and_then(|parent: NodeId| gui.style(parent)), index(a), index(b))
            else {
                return false;
            };
            let in_rows = matches!(style.direction, Direction::Row | Direction::RowReverse);
            return match style.layout {
                Layout::Box => in_rows,
                Layout::Grid(
                    Columns::Fixed(count) | Columns::Fitted { columns: count, .. } | Columns::Equal(count),
                ) => in_rows && a / count == b / count,
                Layout::Grid(Columns::Custom) => in_rows,
                Layout::Grid(Columns::Fill) | Layout::Stack | Layout::Scroll => false,
            };
        }
        common = Some(*a);
    }
    false
}

/// Builds a [`Document`]. Create one with [`Document::builder`].
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui, open: fn(EventContext<Paragraph<&'static str>>, &'static str)) {
/// let title = Paragraph::builder(["What's new".into()])
///     .heading(HeadingLevel::H1)
///     .build(gui, open);
/// let body = Paragraph::builder(["Text can be selected. See ".into(), Span::link("the guide", "guide")])
///     .build(gui, open);
/// Document::builder("Release notes")
///     .gap(MetricRole::SPACING_RELATED)
///     .child(title)
///     .child(body)
///     .build(gui);
/// # }
/// ```
#[must_use]
pub struct DocumentBuilder {
    node: NodeBuilder,
}

impl DocumentBuilder {
    /// Separates what is in the document by the metric `role`, such as [`MetricRole::SPACING_RELATED`]. Without it,
    /// they touch.
    pub fn gap(mut self, role: MetricRole) -> Self {
        self.node = self.node.metric_style(MetricStyle::new().gap(role));
        self
    }
    /// Creates the document.
    ///
    /// # Panics
    ///
    /// Panics if a child already has a parent.
    pub fn build(self, gui: &mut Gui) -> WidgetId<Document> {
        let id = Rc::new(Cell::new(None::<WidgetId<Document>>));
        let selection = Rc::<DocumentSelection>::default();
        let document = Document {
            selection: selection.clone(),
            origin: None,
            column: None,
            drag: None,
            entered: false,
            copy: None,
            act: {
                let id = id.clone();
                EventFn::new(move |mut context, act| {
                    if let Some(document) = id.get() {
                        document.act(context.gui(), act);
                    }
                })
            },
        };
        let document = self.node.build_widget(gui, document);
        id.set(Some(document));
        selection.document.set(Some(document));
        // The commands are the document's own, deleted with it, and its keys run them, not the window.
        let copy = Command::builder("Copy")
            .icon(IconRole::EDIT_COPY)
            .widget_shortcut(Shortcut::new(Modifiers::COMMAND, Key::C))
            .owner(document)
            .enabled(false)
            .build(gui, move |mut context| document.act(context.gui(), Act::Copy));
        let select_all = Command::builder("Select All")
            .icon(IconRole::EDIT_SELECT_ALL)
            .widget_shortcut(Shortcut::new(Modifiers::COMMAND, Key::A))
            .owner(document)
            .build(gui, move |mut context| document.act(context.gui(), Act::SelectAll));
        gui.set_context_menu(document, [copy, select_all]);
        if let Some(document) = gui.get_widget_mut(document) {
            document.copy = Some(copy);
        }
        document
    }
}
impl Builder for DocumentBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
/// The children are what is in the document, from the top.
impl ContainerBuilder for DocumentBuilder {}
