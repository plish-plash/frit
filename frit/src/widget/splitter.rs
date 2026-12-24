use std::{cell::Cell, rc::Rc};

use crate::*;

/// Two panes side by side (or stacked), with a divider between them that the user drags to share the space.
///
/// The splitter is a region with a panel's frame (DESIGN.md, Surfaces and borders). The divider is a line as thin as a
/// separator, and it can be grabbed anywhere along it, a few pixels to either side ([`MetricRole::SPLITTER_GRAB`]),
/// over the panes, which show the [`VisualRole::SPLITTER`] look while the pointer is there.
///
/// - **The sized pane** keeps its size when the splitter is resized, as a sidebar does, and the other takes the rest.
///   It is the first by default, or the second ([`SplitterBuilder::sized_pane`]), as a preview pane on the right is. It
///   has a [width](SplitterBuilder::pane_width) for when the panes are side by side and a
///   [height](SplitterBuilder::pane_height) for when they are stacked, in logical pixels, and its natural size until it
///   is given one or the divider is moved.
/// - **The other pane** keeps at least its own minimum size ([`Builder::min_width`], [`Builder::min_height`]): the
///   divider stops there, and where there is too little space, the sized pane is smaller until there is more.
/// - **The direction** can follow the splitter's shape ([`SplitDirection::Automatic`]).
/// - **The sized pane can be hidden** with the divider ([`set_pane_shown`](WidgetId::set_pane_shown)), and has the size
///   it had when it is shown again. The other pane then takes the whole splitter.
///
/// The splitter gives the sized pane a fixed size along its axis ([`Gui::set_fixed_size`]), and sets whether each pane
/// grows, shrinks and is visible.
///
/// The divider is focusable, after both panes in Tab order, since it is over them: the arrow keys along its axis move
/// it by [`Splitter::KEY_STEP`], and Home and End to either end. Assistive technology sees a splitter whose
/// value is the first pane's size, whichever is the sized pane, so that increasing it moves the divider right or
/// down. Create one with [`Splitter::builder`].
pub struct Splitter {
    nodes: SplitNodes,
    direction: SplitDirection,
    /// The sized pane's size side by side and stacked, where it has been given one.
    width: Option<i32>,
    height: Option<i32>,
    pane_shown: bool,
    state: Rc<SplitState>,
    on_moved: Option<EventFn<PaneSize, Splitter>>,
}

/// The nodes of a [`Splitter`].
#[derive(Clone, Copy)]
struct SplitNodes {
    /// The pane that keeps its size, and the other.
    sized: NodeId,
    rest: NodeId,
    /// The row or column of the panes and the divider.
    panes: NodeId,
    divider: NodeId,
    grip: WidgetId<Grip>,
}

/// The geometry a splitter shares with its divider and grip, at the last layout.
struct SplitState {
    /// Which pane keeps its size.
    sized_pane: SplitPane,
    /// The panes are stacked, one above the other.
    stacked: Cell<bool>,
    /// The splitter's content box.
    content: Cell<PhysicalRect>,
    /// The divider's line.
    divider: Cell<PhysicalRect>,
    /// The least size of the pane that takes the rest, along the splitter's axis.
    rest_min: Cell<i32>,
    scale: Cell<ScaleFactor>,
}

impl SplitState {
    /// Where the divider can be grabbed: its line, and [`MetricRole::SPLITTER_GRAB`] to either side of it, across the
    /// whole splitter.
    fn zone(&self, theme: &Theme) -> PhysicalRect {
        let grab = theme.metric(MetricRole::SPLITTER_GRAB).unwrap_or(0.0).round() as i32;
        let grab = grab.to_physical(self.scale.get());
        let line = self.divider.get();
        let offsets = if self.stacked.get() {
            PhysicalSideOffsets::new(grab, 0, grab, 0)
        } else {
            PhysicalSideOffsets::new(0, grab, 0, grab)
        };
        line.outer_rect(offsets)
    }
    /// The length of `rect` along the splitter's axis.
    fn length(&self, rect: PhysicalRect) -> i32 {
        if self.stacked.get() {
            rect.height()
        } else {
            rect.width()
        }
    }
    /// Where `point` is along the splitter's axis.
    fn along(&self, point: PhysicalPoint) -> i32 {
        if self.stacked.get() { point.y } else { point.x }
    }
    /// The size of the first pane now, in logical pixels.
    fn first_size(&self) -> i32 {
        let pixels = self.along(self.divider.get().origin) - self.along(self.content.get().origin);
        self.to_logical(pixels)
    }
    /// The largest the first pane can be, in logical pixels: the splitter less the divider.
    fn max_size(&self) -> i32 {
        let pixels = self.length(self.content.get()) - self.length(self.divider.get());
        self.to_logical(pixels).max(0)
    }
    /// The least and the most the first pane can be, in logical pixels, so that the pane that takes the rest has its
    /// minimum size.
    fn first_range(&self) -> (i32, i32) {
        let max = self.max_size();
        let most = self.most_sized();
        match self.sized_pane {
            SplitPane::First => (0, most),
            SplitPane::Second => (max - most, max),
        }
    }
    /// The most the sized pane can be, in logical pixels.
    fn most_sized(&self) -> i32 {
        (self.max_size() - self.to_logical(self.rest_min.get())).max(0)
    }
    fn to_logical(&self, pixels: i32) -> i32 {
        (pixels as f32 / self.scale.get().get()).round() as i32
    }
}

/// One of a [`Splitter`]'s two panes: the one that keeps its size when the splitter is resized
/// ([`SplitterBuilder::sized_pane`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SplitPane {
    /// The first pane: on the left, or at the top.
    #[default]
    First,
    /// The second pane: on the right, or at the bottom.
    Second,
}

/// How a [`Splitter`]'s panes are arranged ([`SplitterBuilder::direction`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum SplitDirection {
    /// The first pane is on the left, and the divider is vertical.
    #[default]
    SideBySide,
    /// The first pane is at the top, and the divider is horizontal.
    Stacked,
    /// The panes are stacked while the splitter is taller than it is wide, and side by side otherwise, for a window
    /// that is wide or tall. The panes stay the same nodes when it changes, with what is scrolled, selected and focused
    /// in them. It doesn't change while the divider is being dragged.
    ///
    /// The splitter's own size shouldn't depend on how its panes are arranged, so let it [grow](Builder::grow).
    Automatic,
}

/// The size of a [`Splitter`]'s sized pane, in logical pixels: what the user changed by moving the divider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneSize {
    /// Its width, while the panes are side by side.
    Width(i32),
    /// Its height, while they are stacked.
    Height(i32),
}

/// A move of a splitter's divider, queued by its grip. Moves are along the splitter's axis, whichever pane keeps its
/// size: a positive one moves the divider right or down.
#[derive(Clone, Copy, Debug)]
enum Move {
    /// Dragged so that the first pane is this many physical pixels.
    Drag(i32),
    /// Moved by this many logical pixels, from the keyboard.
    By(i32),
    /// Moved to make the first pane this many logical pixels.
    To(i32),
    /// Moved as far right or down as it goes.
    End,
    /// A drag ended.
    Done,
}

impl Splitter {
    /// How far the arrow keys move the divider, in logical pixels.
    pub const KEY_STEP: i32 = 16;

    /// A builder for a splitter named `name`, with `first` and `second` side by side. `name` is what assistive
    /// technology reads for the divider, such as what the first pane is. The panes must be detached.
    pub fn builder(name: &str, first: impl Into<NodeId>, second: impl Into<NodeId>) -> SplitterBuilder {
        SplitterBuilder {
            node: NodeBuilder::new(),
            name: name.to_string(),
            first: first.into(),
            second: second.into(),
            direction: SplitDirection::SideBySide,
            sized_pane: SplitPane::First,
            width: None,
            height: None,
            pane_shown: true,
            on_moved: None,
        }
    }
}
impl Widget for Splitter {
    fn framing(&self) -> Framing {
        Framing::Region
    }
    fn layout(&mut self, area: &Area, _context: &mut LayoutContext) {
        self.state.content.set(area.content_rect);
        self.state.scale.set(area.scale);
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
}
impl WidgetId<Splitter> {
    /// The width in logical pixels of the sized pane (the first, unless the builder chose the
    /// [second](SplitterBuilder::sized_pane)) while the panes are side by side. It is less where there isn't room for it.
    /// `None` if it has its natural width, or if the splitter has been deleted.
    pub fn pane_width(&self, gui: &Gui) -> Option<i32> {
        gui.get_widget(*self)?.width
    }
    /// The height in logical pixels of the sized pane while the panes are stacked, as
    /// [`pane_width`](Self::pane_width) is its width.
    pub fn pane_height(&self, gui: &Gui) -> Option<i32> {
        gui.get_widget(*self)?.height
    }
    /// Sets the width in logical pixels that the sized pane has while the panes are side by side, without calling the
    /// handler. Does nothing if the splitter has been deleted.
    pub fn set_pane_width(&self, gui: &mut Gui, width: i32) {
        self.set_pane_size(gui, PaneSize::Width(width));
    }
    /// Sets the height in logical pixels that the sized pane has while the panes are stacked, without calling the
    /// handler. Does nothing if the splitter has been deleted.
    pub fn set_pane_height(&self, gui: &mut Gui, height: i32) {
        self.set_pane_size(gui, PaneSize::Height(height));
    }
    /// Whether the panes are stacked rather than side by side, which changes with the splitter's shape if its direction
    /// is [`SplitDirection::Automatic`]. `false` if the splitter has been deleted.
    pub fn is_stacked(&self, gui: &Gui) -> bool {
        (gui.get_widget(*self)).is_some_and(|splitter| splitter.state.stacked.get())
    }
    /// Whether the sized pane is shown. `false` if the splitter has been deleted.
    pub fn is_pane_shown(&self, gui: &Gui) -> bool {
        gui.get_widget(*self).is_some_and(|splitter| splitter.pane_shown)
    }
    /// Shows or hides the sized pane and the divider. Hidden, the pane keeps its size for when it is shown again, the
    /// other pane takes the whole splitter, and the focus moves there if it was in the hidden pane or on the divider.
    /// Does nothing if the splitter has been deleted.
    ///
    /// A list in the other pane keeps what is in view in place, so that a pane can open for the row that was just
    /// clicked. Scroll to the row ([`reveal_item`](Self::reveal_item)) if the pane may cover it.
    pub fn set_pane_shown(&self, gui: &mut Gui, shown: bool) {
        if self.is_pane_shown(gui) == shown {
            return;
        }
        let Some(splitter) = gui.get_widget_mut(*self) else {
            return;
        };
        splitter.pane_shown = shown;
        let nodes = splitter.nodes;
        if !shown {
            if let Some(focused) = gui.focused()
                && (focused == nodes.grip.into() || is_inside(gui, focused, nodes.sized))
            {
                gui.clear_focus();
                gui.set_focus_within(nodes.rest);
            }
            if let Some(grip) = gui.get_widget_mut(nodes.grip) {
                (grip.grab, grip.hovered) = (None, false);
            }
        }
        let visibility = if shown {
            Visibility::Visible
        } else {
            Visibility::Collapsed
        };
        for node in [nodes.sized, nodes.divider, nodes.grip.into()] {
            gui.set_visibility(node, visibility);
        }
    }
    fn set_pane_size(&self, gui: &mut Gui, size: PaneSize) {
        let Some(splitter) = gui.get_widget(*self) else {
            return;
        };
        let (width, height) = match size {
            PaneSize::Width(width) => (Some(width.max(0)), splitter.height),
            PaneSize::Height(height) => (splitter.width, Some(height.max(0))),
        };
        if (width, height) == (splitter.width, splitter.height) {
            return;
        }
        if let Some(splitter) = gui.get_widget_mut(*self) {
            (splitter.width, splitter.height) = (width, height);
        }
        self.apply_pane_size(gui);
    }
    /// Gives the sized pane the size it has in the direction the panes are in now.
    fn apply_pane_size(&self, gui: &mut Gui) {
        if let Some(splitter) = gui.get_widget(*self) {
            let size = if splitter.state.stacked.get() {
                FixedSize::new(None, splitter.height)
            } else {
                FixedSize::new(splitter.width, None)
            };
            gui.set_fixed_size(splitter.nodes.sized, size);
        }
    }
    /// After a layout: turns the panes to fit the splitter's shape, if its direction is automatic, and learns the least
    /// size of the pane that takes the rest.
    fn laid_out(&self, gui: &mut Gui) {
        let Some(splitter) = gui.get_widget(*self) else {
            return;
        };
        let (nodes, state) = (splitter.nodes, splitter.state.clone());
        if splitter.direction == SplitDirection::Automatic
            && gui.pointer_capture() != Some(nodes.grip.into())
            && let Some(rect) = gui.area(*self).map(Area::border_rect)
        {
            let stacked = rect.height() > rect.width();
            if state.stacked.replace(stacked) != stacked {
                gui.modify_style(nodes.panes, |style| style.direction = pane_direction(stacked));
                self.apply_pane_size(gui);
                // The divider isn't under the pointer any more.
                if let Some(grip) = gui.get_widget_mut(nodes.grip) {
                    grip.hovered = false;
                }
            }
        }
        let min = gui.min_size(nodes.rest);
        state
            .rest_min
            .set(if state.stacked.get() { min.height } else { min.width });
    }
    /// Applies `movement`, as far as both panes fit, and returns the new size and the handler to call if the move is
    /// finished.
    fn apply(&self, gui: &mut Gui, movement: Move) -> Option<(PaneSize, Option<EventFn<PaneSize, Splitter>>)> {
        let splitter = gui.get_widget(*self)?;
        let state = splitter.state.clone();
        let max = state.max_size();
        let (least, most) = state.first_range();
        // Moves are of the first pane's size, which is the sized pane's, or the rest of the splitter.
        let flip = |size: i32| match state.sized_pane {
            SplitPane::First => size,
            SplitPane::Second => max - size,
        };
        let stacked = state.stacked.get();
        let size = if stacked { splitter.height } else { splitter.width };
        // Where there isn't room for that size, the divider moves from where it is.
        let current = size.map_or_else(|| state.first_size(), flip).clamp(least, most);
        let on_moved = splitter.on_moved.clone();
        let target = match movement {
            Move::Drag(pixels) => state.to_logical(pixels),
            Move::By(delta) => current + delta,
            Move::To(first) => first,
            Move::End => max,
            Move::Done => current,
        };
        let size = flip(target.clamp(least, most));
        let size = if stacked {
            PaneSize::Height(size)
        } else {
            PaneSize::Width(size)
        };
        self.set_pane_size(gui, size);
        let finished = !matches!(movement, Move::Drag(_));
        Some((size, on_moved.filter(|_| finished)))
    }
}

/// The direction of the panes' container.
fn pane_direction(stacked: bool) -> Direction {
    if stacked { Direction::Column } else { Direction::Row }
}

/// Whether `node` is `ancestor` or inside it.
fn is_inside(gui: &Gui, node: NodeId, ancestor: NodeId) -> bool {
    node == ancestor || (gui.children(ancestor).iter()).any(|child| is_inside(gui, node, *child))
}

/// The line between a [`Splitter`]'s panes, which takes its place in their row or column. The [`Grip`] over the panes
/// draws it, after its own look.
struct Divider {
    state: Rc<SplitState>,
}

impl Widget for Divider {
    fn framing(&self) -> Framing {
        Framing::Line
    }
    fn layout(&mut self, area: &Area, _context: &mut LayoutContext) {
        self.state.divider.set(area.content_rect);
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
}

/// Where a [`Splitter`]'s divider is grabbed: a node over the whole splitter, after the panes, so that it sees the
/// pointer before them, which takes the pointer only in the zone around the divider's line. It is the divider for the
/// keyboard and assistive technology too.
struct Grip {
    state: Rc<SplitState>,
    movement: EventFn<Move>,
    /// Where along the divider's line it was grabbed, while it is being dragged.
    grab: Option<i32>,
    hovered: bool,
}

impl Widget for Grip {
    fn covers(&self, pointer: PhysicalPoint, _area: &Area, theme: &Theme) -> bool {
        self.state.zone(theme).contains(pointer)
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let rect = self.state.zone(context.theme());
        let over = !input.blocked && input.pointer_over(rect);
        if over != self.hovered {
            self.hovered = over;
            context.request_redraw();
        }
        let state = &self.state;
        if let Some(grab) = self.grab
            && input.captured
        {
            if input.event.is_primary_up() {
                self.grab = None;
                context.queue(&self.movement, Move::Done);
                context.request_redraw();
            } else if matches!(input.event, InputKind::PointerMove) {
                let first = state.along(input.pointer) - grab - state.along(state.content.get().origin);
                context.queue(&self.movement, Move::Drag(first));
            }
            return InputAction::Block;
        }
        if input.event.is_primary_down() && over {
            self.grab = Some(state.along(input.pointer) - state.along(state.divider.get().origin));
            context.request_redraw();
            return InputAction::Block;
        }
        // Consuming the pointer over the zone makes its resize cursor show, and keeps the panes under it from showing
        // their hover.
        if over && matches!(input.event, InputKind::PointerMove) {
            return InputAction::Block;
        }
        if input.focused
            && let Some(key) = input.event.key()
        {
            let (back, forward) = if state.stacked.get() {
                (Key::ArrowUp, Key::ArrowDown)
            } else {
                (Key::ArrowLeft, Key::ArrowRight)
            };
            let movement = if key.is_press(back) {
                Some(Move::By(-Splitter::KEY_STEP))
            } else if key.is_press(forward) {
                Some(Move::By(Splitter::KEY_STEP))
            } else if key.is_press(Key::Home) {
                Some(Move::To(0))
            } else if key.is_press(Key::End) {
                Some(Move::End)
            } else {
                None
            };
            if let Some(movement) = movement {
                context.queue(&self.movement, movement);
                return InputAction::Block;
            }
        }
        InputAction::Pass
    }
    fn draw(&mut self, context: &mut DrawContext) {
        let interaction = match (self.grab, self.hovered) {
            (Some(_), _) => Interaction::Press,
            (None, true) => Interaction::Hover,
            _ => Interaction::Normal,
        };
        let zone = self.state.zone(context.theme());
        context.draw_visual(VisualRole::SPLITTER, VisualState::new(interaction, false), zone);
        // The line, like a separator, over the zone's look.
        let color = context.color(ColorRole::SEPARATOR);
        context.renderer().draw_theme_quad(render::Quad {
            rect: self.state.divider.get().to_box2d(),
            uv: GuiRenderer::UV_WHITE,
            color,
        });
    }
    fn focusable(&self) -> bool {
        true
    }
    fn focus_role(&self) -> VisualRole {
        VisualRole::FOCUS_SQUARE
    }
    fn focus_rect(&self, _area: &Area, theme: &Theme) -> PhysicalRect {
        self.state.zone(theme)
    }
    fn cursor(&self, _pointer: PhysicalPoint, _area: &Area) -> CursorIcon {
        if self.state.stacked.get() {
            CursorIcon::ResizeVertical
        } else {
            CursorIcon::ResizeHorizontal
        }
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        use accessibility::accesskit::{Action, Orientation, Role};
        node.set_role(Role::Splitter);
        // A divider between stacked panes is horizontal.
        node.set_orientation(if self.state.stacked.get() {
            Orientation::Horizontal
        } else {
            Orientation::Vertical
        });
        node.set_numeric_value(self.state.first_size() as f64);
        let (least, most) = self.state.first_range();
        node.set_min_numeric_value(least as f64);
        node.set_max_numeric_value(most as f64);
        node.set_numeric_value_step(Splitter::KEY_STEP as f64);
        node.add_action(Action::Increment);
        node.add_action(Action::Decrement);
        node.add_action(Action::SetValue);
    }
    fn accessibility_action(
        &mut self,
        request: &accessibility::accesskit::ActionRequest,
        context: &mut InputContext,
    ) -> bool {
        use accessibility::accesskit::{Action, ActionData};
        let movement = match (request.action, &request.data) {
            (Action::Increment, _) => Move::By(Splitter::KEY_STEP),
            (Action::Decrement, _) => Move::By(-Splitter::KEY_STEP),
            (Action::SetValue, Some(ActionData::NumericValue(value))) => Move::To(value.round() as i32),
            _ => return false,
        };
        context.queue(&self.movement, movement);
        true
    }
}

/// Builds a [`Splitter`]. Create one with [`Splitter::builder`].
///
/// The builder's style is the splitter's. The builder arranges the panes and the divider, so the style's layout is
/// replaced; the sized pane doesn't grow and the other does. Give the splitter a size, or
/// [`Style::grow`], so that there is space to share.
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui, sidebar: NodeId, content: NodeId) -> WidgetId<Splitter> {
/// Splitter::builder("Sidebar", sidebar, content)
///     .pane_width(200)
///     .grow()
///     .build(gui)
/// # }
/// ```
///
/// A preview pane at the right of a wide window and at the bottom of a tall one, hidden until there is something to
/// show. The app remembers the sizes the user gave it:
///
/// ```no_run
/// # use frit::*;
/// # fn save(key: &str, size: i32) {}
/// # fn example(gui: &mut Gui, content: NodeId, preview: NodeId) {
/// let splitter = Splitter::builder("Preview", content, preview)
///     .direction(SplitDirection::Automatic)
///     .sized_pane(SplitPane::Second)
///     .pane_width(240)
///     .pane_height(180)
///     .pane_shown(false)
///     .on_moved(|_, size| match size {
///         PaneSize::Width(width) => save("preview width", width),
///         PaneSize::Height(height) => save("preview height", height),
///     })
///     .grow()
///     .build(gui);
/// // Later, when something is selected:
/// splitter.set_pane_shown(gui, true);
/// # }
/// ```
#[must_use]
pub struct SplitterBuilder {
    node: NodeBuilder,
    name: String,
    first: NodeId,
    second: NodeId,
    direction: SplitDirection,
    sized_pane: SplitPane,
    width: Option<i32>,
    height: Option<i32>,
    pane_shown: bool,
    on_moved: Option<EventFn<PaneSize, Splitter>>,
}

impl SplitterBuilder {
    /// Chooses whether the panes are side by side (the default), stacked, or whichever fits the splitter's shape.
    pub fn direction(mut self, direction: SplitDirection) -> Self {
        self.direction = direction;
        self
    }
    /// Chooses the pane that keeps its size when the splitter is resized, and that can be hidden. The default is the
    /// first, as for a sidebar on the left; the second suits a preview pane on the right or at the bottom.
    pub fn sized_pane(mut self, pane: SplitPane) -> Self {
        self.sized_pane = pane;
        self
    }
    /// Sets the width in logical pixels of the pane that keeps its size ([`sized_pane`](Self::sized_pane)), while the
    /// panes are side by side. The default is its natural width.
    pub fn pane_width(mut self, width: i32) -> Self {
        self.width = Some(width.max(0));
        self
    }
    /// Sets the height in logical pixels of the pane that keeps its size ([`sized_pane`](Self::sized_pane)), while the
    /// panes are stacked. The default is its natural height.
    pub fn pane_height(mut self, height: i32) -> Self {
        self.height = Some(height.max(0));
        self
    }
    /// Sets whether the pane that keeps its size is shown at first, as it is by default. Show or hide it later with
    /// [`set_pane_shown`](WidgetId::set_pane_shown).
    pub fn pane_shown(mut self, shown: bool) -> Self {
        self.pane_shown = shown;
        self
    }
    /// Calls `on_moved` with the new size of the pane that keeps its size, each time the user finishes moving the
    /// divider: at the end of a drag, or after each key. Use it to remember the size, for example, which is the width
    /// or the height, whichever way the panes were then.
    pub fn on_moved<F>(mut self, on_moved: F) -> Self
    where
        F: Fn(EventContext<Splitter>, PaneSize) + 'static,
    {
        self.on_moved = Some(EventFn::new(on_moved));
        self
    }
    /// Creates the splitter.
    ///
    /// # Panics
    ///
    /// Panics if a pane already has a parent.
    pub fn build(self, gui: &mut Gui) -> WidgetId<Splitter> {
        let (sized, rest) = match self.sized_pane {
            SplitPane::First => (self.first, self.second),
            SplitPane::Second => (self.second, self.first),
        };
        let stacked = self.direction == SplitDirection::Stacked;
        let state = Rc::new(SplitState {
            sized_pane: self.sized_pane,
            stacked: Cell::new(stacked),
            content: Cell::new(PhysicalRect::zero()),
            divider: Cell::new(PhysicalRect::zero()),
            rest_min: Cell::new(0),
            scale: Cell::new(ScaleFactor::identity()),
        });
        // The splitter decides one pane's size, as far as there is room, and the other takes the rest.
        gui.modify_style(sized, |style| (style.grow, style.shrink) = (false, Shrink::Squeeze));
        gui.modify_style(rest, |style| style.grow = true);
        // The panes and the divider are in a row (or column) inside the frame, with the grip over them.
        let divider = NodeBuilder::new()
            .metric_style(MetricStyle::square(MetricRole::SEPARATOR_WIDTH))
            .build_widget(gui, Divider { state: state.clone() });
        let panes = NodeBuilder::new()
            .modify_style(|style| style.direction = pane_direction(stacked))
            .child(self.first)
            .child(divider)
            .child(self.second)
            .build(gui);
        let movement = Rc::new(Cell::new(None::<WidgetId<Splitter>>));
        let grip = NodeBuilder::new().name(&self.name).build_widget(
            gui,
            Grip {
                state: state.clone(),
                movement: {
                    let splitter = movement.clone();
                    EventFn::new(move |mut context, movement| {
                        if let Some(splitter) = splitter.get()
                            && let Some((size, Some(on_moved))) = splitter.apply(context.gui(), movement)
                        {
                            context.executor().queue_from(splitter, &on_moved, size);
                        }
                    })
                },
                grab: None,
                hovered: false,
            },
        );
        let splitter = self
            .node
            .surface(SurfaceRole::PANEL)
            .modify_style(|style| style.layout = Layout::Stack)
            .metric_style(MetricStyle::new().padding(MetricRole::PANEL_PADDING))
            .build_widget(
                gui,
                Splitter {
                    nodes: SplitNodes {
                        sized,
                        rest,
                        panes,
                        divider: divider.into(),
                        grip,
                    },
                    direction: self.direction,
                    width: self.width,
                    height: self.height,
                    pane_shown: true,
                    state,
                    on_moved: self.on_moved,
                },
            );
        movement.set(Some(splitter));
        gui.add_child(splitter, panes);
        gui.add_child(splitter, grip);
        splitter.apply_pane_size(gui);
        splitter.set_pane_shown(gui, self.pane_shown);
        // On the panes, since the splitter's own handler is the app's to set.
        gui.set_after_layout(panes, move |gui| splitter.laid_out(gui));
        splitter
    }
}
impl Builder for SplitterBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
