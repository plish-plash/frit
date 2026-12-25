//! Drag and drop: what a drag carries, the nodes that accept drops, and the drag in progress.

use std::{
    any::{Any, TypeId},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use euclid::Vector2D;
use web_time::Instant;

use crate::{render::ScrollRegion, *};

/// A kind of data a drag can carry, which a drop target accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DragKind {
    /// Plain text.
    Text,
    /// Files, as their paths.
    Files,
    /// A value of the app's own type, by its [`TypeId`]: only a drag that starts in the same app carries one.
    Value(TypeId),
}

/// What a drag carries: text, files, a value of the app's own type, or several of them, so that each place it can be
/// dropped takes the one it understands (planets dragged from a list carry themselves for another list, and their
/// names for a text field).
///
/// Build one with [`new`](Self::new) and the `with_` methods, and read what it carries with [`text`](Self::text),
/// [`files`](Self::files) and [`value`](Self::value):
///
/// ```
/// # use frit::*;
/// let data = DragData::new().with_value(3_u32).with_text("Mars");
/// assert_eq!(data.text(), Some("Mars"));
/// assert_eq!(data.value::<u32>(), Some(&3));
/// assert_eq!(data.files(), None);
/// ```
#[derive(Clone, Default)]
pub struct DragData {
    text: Option<String>,
    files: Option<Vec<PathBuf>>,
    value: Option<(TypeId, Rc<dyn Any>)>,
}

impl std::fmt::Debug for DragData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DragData")
            .field("text", &self.text)
            .field("files", &self.files)
            .field("value", &self.value.as_ref().map(|(type_id, _)| type_id))
            .finish()
    }
}

impl DragData {
    /// A drag that carries nothing yet: add what it carries with the `with_` methods.
    pub fn new() -> Self {
        DragData::default()
    }
    /// Carries `text` too, replacing any text before.
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }
    /// Carries the files at `paths` too, replacing any files before.
    pub fn with_files(mut self, paths: impl IntoIterator<Item = PathBuf>) -> Self {
        self.files = Some(paths.into_iter().collect());
        self
    }
    /// Carries `value` too, of the app's own type, which only a drop target for that type accepts, replacing any value
    /// before.
    pub fn with_value<T: Clone + 'static>(mut self, value: T) -> Self {
        self.value = Some((TypeId::of::<T>(), Rc::new(value)));
        self
    }
    /// The kinds of data it carries.
    pub fn kinds(&self) -> Vec<DragKind> {
        let mut kinds = Vec::new();
        if let Some((type_id, _)) = &self.value {
            kinds.push(DragKind::Value(*type_id));
        }
        if self.files.is_some() {
            kinds.push(DragKind::Files);
        }
        if self.text.is_some() {
            kinds.push(DragKind::Text);
        }
        kinds
    }
    /// The text it carries, if any.
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }
    /// The files it carries, if any.
    pub fn files(&self) -> Option<&[PathBuf]> {
        self.files.as_deref()
    }
    /// The value of type `T` it carries, if any.
    pub fn value<T: 'static>(&self) -> Option<&T> {
        self.value.as_ref()?.1.downcast_ref()
    }
}

/// How a drop target hands what was dropped to its handler.
type Deliver = Rc<dyn Fn(&mut EventExecutor, &DragData)>;

/// Whether a drop target accepts drops now.
type Condition = Rc<dyn Fn(&Gui) -> bool>;

/// What a node accepts when something is dragged onto it, and what it does with it. Set one with
/// [`Builder::drop_target`] or [`Gui::set_drop_target`].
///
/// A drop target accepts one kind of data, and its handler gets that data, typed. It also names the command that does
/// the same as a drop without a pointer, such as Add Files for a list that files can be dropped onto, or that pastes
/// what was copied: dragging is never the only way to do something (DESIGN.md, principle 7). The target accepts drops
/// only while that command is enabled. One that pastes files ([`CommandBuilder::build_file_paste`]) counts as enabled
/// even with none on the clipboard, unless the app disabled it, since a drop brings its own.
#[derive(Clone)]
pub struct DropTarget {
    kind: DragKind,
    alternative: CommandId,
    deliver: Deliver,
    condition: Option<Condition>,
}

impl DropTarget {
    /// Accepts text, which `on_drop` gets. `alternative` is the command that does the same from the keyboard.
    pub fn text<F>(alternative: CommandId, on_drop: F) -> Self
    where
        F: Fn(EventContext, String) + 'static,
    {
        let on_drop = EventFn::new(on_drop);
        DropTarget {
            kind: DragKind::Text,
            alternative,
            deliver: Rc::new(move |executor, data| {
                if let Some(text) = data.text() {
                    executor.queue(&on_drop, text.to_string());
                }
            }),
            condition: None,
        }
    }
    /// Accepts files, whose paths `on_drop` gets. `alternative` is the command that does the same from the keyboard,
    /// such as one that pastes files ([`CommandBuilder::build_file_paste`]) or opens a file dialog.
    pub fn files<F>(alternative: CommandId, on_drop: F) -> Self
    where
        F: Fn(EventContext, Vec<PathBuf>) + 'static,
    {
        let on_drop = EventFn::new(on_drop);
        DropTarget {
            kind: DragKind::Files,
            alternative,
            deliver: Rc::new(move |executor, data| {
                if let Some(files) = data.files() {
                    executor.queue(&on_drop, files.to_vec());
                }
            }),
            condition: None,
        }
    }
    /// Accepts values of the app's own type `T`, which `on_drop` gets. `alternative` is the command that does the same
    /// from the keyboard.
    pub fn value<T, F>(alternative: CommandId, on_drop: F) -> Self
    where
        T: Clone + 'static,
        F: Fn(EventContext, T) + 'static,
    {
        let on_drop = EventFn::new(on_drop);
        DropTarget {
            kind: DragKind::Value(TypeId::of::<T>()),
            alternative,
            deliver: Rc::new(move |executor, data| {
                if let Some(value) = data.value::<T>() {
                    executor.queue(&on_drop, value.clone());
                }
            }),
            condition: None,
        }
    }
    /// Accepts drops only while `condition` holds too, replacing a condition given before. It is asked while something
    /// is dragged over the node and when it is dropped, so the ring shows only where a drop does something: a folder
    /// doesn't take files that are in it already, for example.
    pub fn only_if(mut self, condition: impl Fn(&Gui) -> bool + 'static) -> Self {
        self.condition = Some(Rc::new(condition));
        self
    }
    /// Accepts drops only while `condition` holds too, beside the condition it has.
    pub(crate) fn also_only_if(self, condition: impl Fn(&Gui) -> bool + 'static) -> Self {
        match self.condition.clone() {
            Some(before) => self.only_if(move |gui| before(gui) && condition(gui)),
            None => self.only_if(condition),
        }
    }
    /// The kind of data it accepts.
    pub fn kind(&self) -> DragKind {
        self.kind
    }
    /// The command that does the same as a drop from the keyboard.
    pub fn alternative(&self) -> CommandId {
        self.alternative
    }
}

/// A drag in progress, over the root's surface.
pub(crate) struct DragState {
    /// The kinds of data it carries.
    kinds: Vec<DragKind>,
    /// What it carries, for a drag that started in this GUI. A drag from elsewhere brings its data when it is dropped.
    data: Option<DragData>,
    /// The node under the pointer that accepts the drag, and the kind it takes.
    target: Option<(NodeId, DragKind)>,
    /// Whether the host doesn't know where the drag is (see [`Gui::drag_anywhere`]).
    anywhere: bool,
    /// The widget under the pointer that opens if the drag is held over it ([`Widget::opens_for_drag`]), and when.
    opening: Option<(NodeId, Instant)>,
    /// The scrolling that the drag does, held near the edge of something that scrolls.
    scrolling: Option<EdgeScroll>,
}

impl DragState {
    /// A drag of `kinds` of data that isn't over anything yet, with the `data` itself if it started in this GUI.
    fn new(kinds: Vec<DragKind>, data: Option<DragData>) -> Self {
        DragState {
            kinds,
            data,
            target: None,
            anywhere: false,
            opening: None,
            scrolling: None,
        }
    }
}

/// When a drag held near the edge of something that scrolls scrolls it.
struct EdgeScroll {
    /// When it scrolls next.
    due: Instant,
    /// When it last scrolled, if it has.
    last: Option<Instant>,
}

impl Gui {
    /// Makes `node` accept drops of what `target` accepts, or stops it accepting drops with `None`, and requests a
    /// redraw. Does nothing if the node has been deleted. Builders set it with [`Builder::drop_target`].
    ///
    /// While something that the target accepts is dragged over the node, or over a node inside it that accepts nothing
    /// itself, the theme draws a ring around it ([`VisualRole::DROP`], shaped like the node's focus indicator), and
    /// releasing it there drops it. A disabled node, or one whose target's [alternative](DropTarget::alternative)
    /// command is disabled, accepts nothing.
    pub fn set_drop_target(&mut self, node: impl Into<NodeId>, target: Option<DropTarget>) {
        let node = node.into();
        if !self.nodes.contains_key(node) {
            return;
        }
        match target {
            Some(target) => {
                self.tables.drop_targets.insert(node, target);
            }
            None => {
                self.tables.drop_targets.remove(node);
            }
        }
        self.needs_redraw = true;
    }
    /// `node`'s drop target, if it has one (see [`set_drop_target`](Self::set_drop_target)).
    pub fn drop_target(&self, node: impl Into<NodeId>) -> Option<&DropTarget> {
        self.tables.drop_targets.get(node.into())
    }

    /// Starts dragging `data`, while the primary button is held on a widget that captured the pointer: from then until
    /// the button is released, the pointer carries `data` rather than operating widgets, the node under it that accepts
    /// it shows a ring, and releasing it there drops it. Escape, or releasing it where nothing accepts it, cancels the
    /// drag. Widgets start drags with [`InputContext::start_drag`] once the pointer has moved [far
    /// enough](Self::drag_distance) from the press; this is for handlers.
    ///
    /// `alternative` is the command that does the same without a pointer, such as Copy for dragging items out of a list
    /// to paste elsewhere: dragging is never the only way to do something (DESIGN.md, principle 7). Nothing happens if
    /// it is disabled, if no widget has captured the pointer with the primary button, or if a drag is already in
    /// progress. The widget the drag starts from, and the nodes around it, don't accept it: dropping something back
    /// where it came from does nothing.
    ///
    /// The GUI runs the drag itself, inside the window, unless the host runs drags
    /// ([`HostCapabilities::platform_drags`]), which lets them leave the window.
    pub fn start_drag(&mut self, alternative: CommandId, data: DragData) {
        let held = self.captured.is_some() && self.capture_button == PointerButton::Primary;
        if self.drag.is_some() || !held || !alternative.is_enabled(self) {
            return;
        }
        // The widget that started the drag no longer follows the pointer, and nothing shows hover while it drags.
        self.drag_source = self.captured.take();
        self.clear_hover();
        self.hide_tooltip();
        if self.host.platform_drags {
            self.request_host(HostRequest::Drag(data));
            return;
        }
        self.drag = Some(DragState::new(data.kinds(), Some(data)));
        self.update_drag_target();
    }
    /// How far the pointer moves from a press before a widget treats it as a drag rather than a click, in physical
    /// pixels at the current scale.
    pub fn drag_distance(&self) -> f32 {
        Self::drag_distance_at(self.scale)
    }
    /// [`drag_distance`](Self::drag_distance) at `scale`.
    pub(crate) fn drag_distance_at(scale: ScaleFactor) -> f32 {
        DRAG_DISTANCE * scale.get()
    }
    /// Whether a drag that started in this GUI is in progress.
    pub(crate) fn dragging_inside(&self) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.data.is_some())
    }
    /// Whether something is being dragged over the GUI, from inside it or from elsewhere.
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }
    /// The node that would take the drag in progress if it were dropped now, if any: the one the ring is drawn around.
    pub fn drag_target(&self) -> Option<NodeId> {
        self.drag.as_ref()?.target.map(|(node, _)| node)
    }
    /// The kind of data that the node which would take the drag in progress accepts, if one would: what
    /// [`drag_motion`](Self::drag_motion) returned, unless something else is under the drag since, because the content
    /// scrolled or a tree's item expanded there. A host that told the drag's source what is accepted asks again after
    /// [`prepare`](Self::prepare), and tells it if that changed.
    pub fn drag_accepts(&self) -> Option<DragKind> {
        self.drag.as_ref()?.target.map(|(_, kind)| kind)
    }
    /// Cancels the drag in progress, if any: nothing is dropped.
    pub fn cancel_drag(&mut self) {
        if self.drag.take().is_some() {
            self.cursor = CursorIcon::Default;
            self.needs_redraw = true;
        }
    }

    /// Tells the GUI that a drag from elsewhere (another app, or the platform's own drag of this GUI's data) entered
    /// the root's surface, carrying `kinds` of data. Hosts call [`drag_motion`](Self::drag_motion) next, and end the
    /// drag with [`drag_leave`](Self::drag_leave) or [`drag_drop`](Self::drag_drop). Ignored while a drag that started
    /// in this GUI is in progress.
    pub fn drag_enter(&mut self, kinds: impl IntoIterator<Item = DragKind>) {
        if self.drag.as_ref().is_some_and(|drag| drag.data.is_some()) {
            return;
        }
        self.hide_tooltip();
        self.drag = Some(DragState::new(kinds.into_iter().collect(), None));
    }
    /// Moves the drag from elsewhere to `point`, in the coordinates of [`set_root_area`](Self::set_root_area), and
    /// returns the kind of data the node there accepts, if any: the host tells the source it accepts that kind, and
    /// asks for it when the drag is dropped.
    pub fn drag_motion(&mut self, point: PhysicalPoint) -> Option<DragKind> {
        self.drag.as_ref()?;
        self.pointer = point;
        self.pointer_surface = None;
        self.pointer_inside = true;
        if let Some(drag) = &mut self.drag {
            drag.anywhere = false;
        }
        self.update_drag_target();
        self.drag_accepts()
    }
    /// Places the drag from elsewhere over the window when the host can't tell where in it the drag is, as winit
    /// reports only that files are over the window, and returns the kind of data its target accepts, if any: the
    /// target is the one node in the window that accepts it, so that a drop goes where the ring shows. If several do,
    /// it is the one that holds all the others, such as a list whose folders take files too. Without one, the drag
    /// isn't accepted anywhere, since the user couldn't choose. A widget that takes the drop is told it was dropped in
    /// its middle.
    pub fn drag_anywhere(&mut self) -> Option<DragKind> {
        let kinds = self.drag.as_ref()?.kinds.clone();
        let mut accepting = Vec::new();
        if !self.popups.iter().any(|popup| popup.modal) {
            self.collect_accepting(self.top_node(), &kinds, &mut accepting);
        }
        // They are in tree order, so one that holds the others is the first.
        let target = (accepting.first().copied())
            .filter(|(first, _)| accepting.iter().all(|(node, _)| self.is_inside(*node, *first)));
        let drag = self.drag.as_mut()?;
        drag.anywhere = true;
        drag.opening = None;
        drag.scrolling = None;
        if drag.target != target {
            drag.target = target;
            self.needs_redraw = true;
        }
        target.map(|(_, kind)| kind)
    }
    /// Adds the shown nodes in `id`'s subtree that accept one of `kinds` to `accepting`, with the kind each takes.
    fn collect_accepting(&self, id: NodeId, kinds: &[DragKind], accepting: &mut Vec<(NodeId, DragKind)>) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        if node.area.hidden || node.style.visibility != Visibility::Visible {
            return;
        }
        if let Some(kind) = self.accepted_kind(id, kinds) {
            accepting.push((id, kind));
        }
        for child in self.children.get(id).map(Vec::as_slice).unwrap_or_default() {
            self.collect_accepting(*child, kinds, accepting);
        }
    }
    /// Ends the drag from elsewhere without a drop: it left the surface, or was cancelled.
    pub fn drag_leave(&mut self) {
        if self.drag.as_ref().is_some_and(|drag| drag.data.is_none()) {
            self.pointer_inside = false;
            self.cancel_drag();
        }
    }
    /// Drops the drag from elsewhere where it last moved, with the data the host read from its source (at least the
    /// kind [`drag_motion`](Self::drag_motion) returned), and returns the events the drop raised, which the host runs
    /// with [`EventExecutor::execute`]. Nothing is dropped if nothing there accepts `data`.
    pub fn drag_drop(&mut self, data: DragData) -> EventExecutor {
        let mut executor = EventExecutor::new();
        if let Some(drag) = self.drag.take_if(|drag| drag.data.is_none()) {
            self.deliver_drop(&drag, &data, &mut executor);
            self.drag_source = None;
            self.cursor = CursorIcon::Default;
            self.needs_redraw = true;
        }
        executor
    }

    /// Tells the GUI that the drag the host ran for it ([`HostRequest::Drag`]) is over, wherever it was dropped or
    /// cancelled. Until then, the widget the drag started from and the nodes around it don't take it back, so without
    /// this they would refuse a drag from elsewhere that comes next.
    pub fn drag_ended(&mut self) {
        self.drag_source = None;
    }

    /// Routes an input event during a drag that started in this GUI: the pointer moves the drag, releasing the primary
    /// button drops it and Escape cancels it. Widgets see pointer events blocked, and no other events. Everything is
    /// consumed.
    pub(crate) fn drag_input(&mut self, kind: &InputKind) -> EventExecutor {
        let mut executor = EventExecutor::new();
        match kind {
            InputKind::PointerMove | InputKind::PointerLeave => self.update_drag_target(),
            InputKind::PointerUp {
                button: PointerButton::Primary,
            } => {
                if let Some(drag) = self.drag.take()
                    && let Some(data) = &drag.data
                {
                    self.deliver_drop(&drag, data, &mut executor);
                }
                self.drag_source = None;
                self.needs_redraw = true;
                self.cursor = CursorIcon::Default;
            }
            InputKind::Key(key) if key.is_first_press(Key::Escape) => {
                self.cancel_drag();
                self.drag_source = None;
            }
            _ => {}
        }
        executor
    }
    /// Gives `data` to the target of `drag`, if it accepts it.
    fn deliver_drop(&mut self, drag: &DragState, data: &DragData, executor: &mut EventExecutor) {
        let Some((id, kind)) = drag.target else {
            return;
        };
        if !data.kinds().contains(&kind) || self.accepted_kind(id, &[kind]).is_none() {
            return;
        }
        if let Some(target) = self.tables.drop_targets.get(id) {
            (target.deliver)(executor, data);
        } else {
            let region = self.region_of(id);
            let focus_within = self.focus_ancestors().contains(&id);
            let node = &mut self.nodes[id];
            if let Some(widget) = node.widget.as_mut() {
                executor.current = Some(CurrentWidget::of(id, widget.as_ref()));
                let mut context = InputContext::new(&node.area, executor, &self.theme, focus_within);
                // Where the host doesn't know, the drop is in the middle of the widget.
                let point = if drag.anywhere {
                    node.area.content_rect.center()
                } else {
                    self.pointer - region.offset
                };
                widget.accept_drop(data, point, &mut context);
                executor.current = None;
            }
        }
        executor.take_events(&mut self.deferred);
        executor.apply_requests(self);
    }
    /// After a layout or scrolling: finds what is under the drag in progress now, though the pointer hasn't moved.
    pub(crate) fn content_moved_under_drag(&mut self) {
        if self.drag.as_ref().is_some_and(|drag| !drag.anywhere) {
            self.update_drag_target();
        }
    }
    /// Finds the node under the pointer that accepts the drag in progress, the cursor that shows whether it can be
    /// dropped there, and whether the drag opens or scrolls something if it is held there.
    fn update_drag_target(&mut self) {
        let Some(kinds) = self.drag.as_ref().map(|drag| drag.kinds.clone()) else {
            return;
        };
        let under = self.node_under_drag();
        let target = self.drop_target_at(under, &kinds);
        let opening = self.opening_at(under);
        let scrolls = self.edge_scroll_at(under).is_some();
        let drag = self.drag.as_mut().unwrap();
        if drag.opening.map(|(node, _)| node) != opening {
            drag.opening = opening.map(|node| (node, Instant::now() + OPEN_DELAY));
        }
        if !scrolls {
            drag.scrolling = None;
        } else if drag.scrolling.is_none() {
            drag.scrolling = Some(EdgeScroll {
                due: Instant::now() + SCROLL_DELAY,
                last: None,
            });
        }
        if drag.target != target {
            drag.target = target;
            self.needs_redraw = true;
        }
        self.cursor = if target.is_some() {
            CursorIcon::Copy
        } else {
            CursorIcon::NoDrop
        };
    }
    /// The topmost node under the pointer, for a drag. Only the root's tree takes drops.
    fn node_under_drag(&self) -> Option<NodeId> {
        if !self.pointer_inside || self.pointer_surface.is_some() || self.popups.iter().any(|popup| popup.modal) {
            return None;
        }
        self.node_at(self.top_node(), self.base_region(self.top_node()), self.pointer)
    }
    /// The node that accepts one of `kinds`, with the kind it takes: `under`, or the nearest of its ancestors that
    /// does.
    fn drop_target_at(&self, under: Option<NodeId>, kinds: &[DragKind]) -> Option<(NodeId, DragKind)> {
        std::iter::successors(under, |id| self.parents.get(*id).copied())
            .find_map(|id| Some((id, self.accepted_kind(id, kinds)?)))
    }
    /// The widget that opens if a drag is held over `under`: its own or its nearest ancestor's, but not one that the
    /// drag started from.
    fn opening_at(&self, under: Option<NodeId>) -> Option<NodeId> {
        std::iter::successors(under, |id| self.parents.get(*id).copied()).find(|id| {
            let widget = self.nodes[*id].widget.as_ref();
            widget.is_some_and(|widget| widget.opens_for_drag())
                && self.is_enabled(*id)
                && !self.drag_source.is_some_and(|source| self.is_inside(source, *id))
        })
    }
    /// When the widget that a drag is held over opens, if one does.
    pub(crate) fn open_for_drag_due(&self) -> Option<Instant> {
        self.drag.as_ref()?.opening.map(|(_, at)| at)
    }
    /// Opens the widget that a drag was held over, if it is due at `now`.
    pub(crate) fn open_due_for_drag(&mut self, now: Instant, executor: &mut EventExecutor) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        let Some((id, _)) = drag.opening.take_if(|(_, at)| *at <= now) else {
            return;
        };
        if let Some(node) = self.nodes.get_mut(id)
            && let Some(widget) = node.widget.as_mut()
        {
            executor.current = Some(CurrentWidget::of(id, widget.as_ref()));
            widget.open_for_drag(&mut InputContext::new(&node.area, executor, &self.theme, false));
            executor.current = None;
        }
    }
    /// What a drag held over `under` scrolls, and how fast: the nearest widget that scrolls, its own or an ancestor's,
    /// near whose edge the pointer is and that can scroll further that way. The speed is in pixels per second, positive
    /// toward the start, like a [`WheelDelta`].
    fn edge_scroll_at(&self, under: Option<NodeId>) -> Option<(NodeId, Vector2D<f32, Physical>)> {
        std::iter::successors(under, |id| self.parents.get(*id).copied()).find_map(|id| {
            let area = &self.nodes[id].area;
            let content = self.nodes[id].widget.as_ref()?.scrolled_content(area)?;
            let view = area.content_rect;
            let offset = content.origin - view.origin;
            let point = self.pointer - self.region_of(id).offset;
            if !view.contains(point) || !self.is_enabled(id) {
                return None;
            }
            let axis = |point: i32, start: i32, end: i32, offset: i32, content: i32| {
                let length = end - start;
                let zone = (SCROLL_ZONE * area.scale.get()).min(length as f32 / 4.0);
                // How near the edge, from 0 at the zone's inner end to 1 at the edge.
                let nearness = |distance: i32| 1.0 - distance as f32 / zone;
                let (to_start, to_end) = (nearness(point - start), nearness(end - point));
                let speed = |nearness: f32| {
                    let (slow, fast) = SCROLL_SPEED;
                    (slow + (fast - slow) * nearness) * area.scale.get()
                };
                if to_start > 0.0 && offset < 0 {
                    speed(to_start)
                } else if to_end > 0.0 && content + offset > length {
                    -speed(to_end)
                } else {
                    0.0
                }
            };
            let content = content.size;
            let speed = Vector2D::new(
                axis(point.x, view.min_x(), view.max_x(), offset.x, content.width),
                axis(point.y, view.min_y(), view.max_y(), offset.y, content.height),
            );
            (speed != Vector2D::zero()).then_some((id, speed))
        })
    }
    /// When a drag held near the edge of something that scrolls scrolls it next, if it does.
    pub(crate) fn scroll_for_drag_due(&self) -> Option<Instant> {
        self.drag.as_ref()?.scrolling.as_ref().map(|scrolling| scrolling.due)
    }
    /// Scrolls what a drag is held near the edge of, if it is due at `now`, as far as the time since it last did says.
    pub(crate) fn scroll_due_for_drag(&mut self, now: Instant, executor: &mut EventExecutor) {
        if self.scroll_for_drag_due().is_none_or(|due| due > now) {
            return;
        }
        let Some((id, speed)) = self.edge_scroll_at(self.node_under_drag()) else {
            // Something else is there now.
            self.update_drag_target();
            return;
        };
        if let Some(scrolling) = self.drag.as_mut().and_then(|drag| drag.scrolling.as_mut()) {
            // A late timer doesn't make it jump.
            let elapsed = (scrolling.last).map_or(SCROLL_INTERVAL, |last| (now - last).min(SCROLL_INTERVAL * 4));
            *scrolling = EdgeScroll {
                due: now + SCROLL_INTERVAL,
                last: Some(now),
            };
            let node = &mut self.nodes[id];
            if let Some(widget) = node.widget.as_mut() {
                executor.current = Some(CurrentWidget::of(id, widget.as_ref()));
                let mut context = InputContext::new(&node.area, executor, &self.theme, false);
                widget.wheel(WheelDelta::Pixels(speed * elapsed.as_secs_f32()), &mut context);
                executor.current = None;
            }
        }
        self.content_moved_under_drag();
    }
    /// The kind of `kinds` that `id` accepts, if it accepts one: its drop target's, or its widget's
    /// ([`Widget::drop_kind`]). A disabled node accepts nothing, nor does the node the drag started from or one around
    /// it.
    fn accepted_kind(&self, id: NodeId, kinds: &[DragKind]) -> Option<DragKind> {
        if !self.is_enabled(id) || self.drag_source.is_some_and(|source| self.is_inside(source, id)) {
            return None;
        }
        if let Some(target) = self.tables.drop_targets.get(id) {
            let accepts = kinds.contains(&target.kind)
                && target.alternative.is_enabled_by_app(self)
                && target.condition.as_ref().is_none_or(|condition| condition(self));
            return accepts.then_some(target.kind);
        }
        self.nodes[id].widget.as_ref()?.drop_kind(kinds)
    }
    /// The topmost node under `point` in `id`'s subtree, seen through `region`: the last child, deepest first, whose
    /// border box holds it and whose widget [covers](Widget::covers) it.
    fn node_at(&self, id: NodeId, region: ScrollRegion, point: PhysicalPoint) -> Option<NodeId> {
        let node = self.nodes.get(id)?;
        if node.area.hidden || node.style.visibility != Visibility::Visible || !region.contains(point) {
            return None;
        }
        if let Some(children) = self.children.get(id) {
            let child_region = Self::child_region(node, region);
            if let Some(hit) = children
                .iter()
                .rev()
                .find_map(|child| self.node_at(*child, child_region, point))
            {
                return Some(hit);
            }
        }
        let point = point - region.offset;
        let covers = node.area.border_rect().contains(point)
            && (node.widget.as_ref()).is_none_or(|widget| widget.covers(point, &node.area, &self.theme));
        covers.then_some(id)
    }
    /// The node the drop ring is drawn around: the drag's target, if it is shown.
    pub(crate) fn drop_indicator(&self) -> Option<NodeId> {
        self.drag_target().filter(|id| self.is_shown(*id))
    }
}

/// How far the pointer moves from a press before it is a drag, in logical pixels.
const DRAG_DISTANCE: f32 = 4.0;

/// How long something dragged is held over a widget before the widget opens ([`Widget::opens_for_drag`]): long enough
/// that dragging across it doesn't.
const OPEN_DELAY: Duration = Duration::from_millis(700);

/// How near the edge of something that scrolls a drag scrolls it, in logical pixels: about a row. It is at most a
/// quarter of the view's length, so that a short one has room to drop something.
const SCROLL_ZONE: f32 = 32.0;

/// How long a drag is held near an edge before it scrolls: long enough that dragging something in or out across the
/// edge doesn't.
const SCROLL_DELAY: Duration = Duration::from_millis(250);

/// How often a drag held near an edge scrolls.
const SCROLL_INTERVAL: Duration = Duration::from_millis(16);

/// How fast a drag scrolls where the zone begins and at the edge itself, in logical pixels per second.
const SCROLL_SPEED: (f32, f32) = (120.0, 900.0);

/// The drop ring role matching a focus indicator role, so that the ring has the shape the node's focus indicator has.
pub(crate) fn drop_role(focus_role: VisualRole) -> VisualRole {
    if focus_role == VisualRole::FOCUS_SQUARE_FIELD {
        VisualRole::DROP_SQUARE_FIELD
    } else if focus_role == VisualRole::FOCUS_SQUARE {
        VisualRole::DROP_SQUARE
    } else {
        VisualRole::DROP
    }
}
