use std::{cell::Cell, rc::Rc};

use crate::*;

/// Two panes side by side (or stacked), with a divider between them that the user drags to share the space.
///
/// The splitter is a region with a panel's frame (DESIGN.md, Surfaces and borders). The divider is a line as thin as a
/// separator, and it can be grabbed anywhere along it, a few pixels to either side ([`MetricRole::SPLITTER_GRAB`]),
/// over the panes, which show the [`VisualRole::SPLITTER`] look while the pointer is there. One pane keeps its size
/// when the splitter is resized, as a sidebar does, and the other takes the rest: the first by default, or the second
/// ([`SplitterBuilder::sized_pane`]), as a preview pane on the right does. The splitter's position is the size of that
/// pane in logical pixels. Without a position, the pane has its natural size until the divider is moved. The splitter
/// gives it a fixed size along its axis ([`Gui::set_fixed_size`]), and sets whether each pane grows.
///
/// The divider is focusable, after both panes in Tab order, since it is over them: the arrow keys along its axis move
/// it by [`Splitter::KEY_STEP`], and Home and End to either end. Assistive technology sees a splitter whose
/// value is the first pane's size, whichever pane keeps its size, so that increasing it moves the divider right or
/// down. Create one with [`Splitter::builder`].
pub struct Splitter {
    /// The pane that keeps its size, whose size is the position.
    sized: NodeId,
    /// Which pane that is.
    sized_pane: SplitPane,
    position: Option<i32>,
    state: Rc<SplitState>,
    on_moved: Option<EventFn<i32, Splitter>>,
}

/// The geometry a splitter shares with its divider and grip, at the last layout.
struct SplitState {
    /// The panes are stacked, one above the other.
    vertical: bool,
    /// The splitter's content box.
    content: Cell<PhysicalRect>,
    /// The divider's line.
    divider: Cell<PhysicalRect>,
    scale: Cell<ScaleFactor>,
}

impl SplitState {
    /// Where the divider can be grabbed: its line, and [`MetricRole::SPLITTER_GRAB`] to either side of it, across the
    /// whole splitter.
    fn zone(&self, theme: &Theme) -> PhysicalRect {
        let grab = theme.metric(MetricRole::SPLITTER_GRAB).unwrap_or(0.0).round() as i32;
        let grab = grab.to_physical(self.scale.get());
        let line = self.divider.get();
        let offsets = if self.vertical {
            PhysicalSideOffsets::new(grab, 0, grab, 0)
        } else {
            PhysicalSideOffsets::new(0, grab, 0, grab)
        };
        line.outer_rect(offsets)
    }
    /// The length of `rect` along the splitter's axis.
    fn length(&self, rect: PhysicalRect) -> i32 {
        if self.vertical { rect.height() } else { rect.width() }
    }
    /// Where `point` is along the splitter's axis.
    fn along(&self, point: PhysicalPoint) -> i32 {
        if self.vertical { point.y } else { point.x }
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
            vertical: false,
            sized_pane: SplitPane::First,
            position: None,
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
    /// The size of the pane that keeps its size (the first, unless the builder chose the
    /// [second](SplitterBuilder::sized_pane)) in logical pixels, or `None` if the divider hasn't been moved or placed and
    /// the pane has its natural size. `None` if the splitter has been deleted.
    pub fn position(&self, gui: &Gui) -> Option<i32> {
        gui.get_widget(*self)?.position
    }
    /// Moves the divider so that the pane that keeps its size is `position` logical pixels, without calling the
    /// handler. Does nothing if the splitter has been deleted.
    pub fn set_position(&self, gui: &mut Gui, position: i32) {
        let Some(splitter) = gui.get_widget_mut(*self) else {
            return;
        };
        let position = position.max(0);
        splitter.position = Some(position);
        let (sized, vertical) = (splitter.sized, splitter.state.vertical);
        let size = if vertical {
            FixedSize::new(None, Some(position))
        } else {
            FixedSize::new(Some(position), None)
        };
        gui.set_fixed_size(sized, size);
    }
    /// Applies `movement`, clamped so that both panes fit, and returns the new position and the handler to call if the
    /// move is finished.
    fn apply(&self, gui: &mut Gui, movement: Move) -> Option<(i32, Option<EventFn<i32, Splitter>>)> {
        let splitter = gui.get_widget(*self)?;
        let state = splitter.state.clone();
        let max = state.max_size();
        // Moves are of the first pane's size, which the position is, or the rest of the splitter.
        let flip = |size: i32| match splitter.sized_pane {
            SplitPane::First => size,
            SplitPane::Second => max - size,
        };
        let current = splitter.position.map_or_else(|| state.first_size(), flip);
        let on_moved = splitter.on_moved.clone();
        let target = match movement {
            Move::Drag(pixels) => state.to_logical(pixels),
            Move::By(delta) => current + delta,
            Move::To(first) => first,
            Move::End => max,
            Move::Done => current,
        };
        let position = flip(target.clamp(0, max));
        self.set_position(gui, position);
        let finished = !matches!(movement, Move::Drag(_));
        Some((position, on_moved.filter(|_| finished)))
    }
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
            let (back, forward) = if state.vertical {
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
        if self.state.vertical {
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
        node.set_orientation(if self.state.vertical {
            Orientation::Horizontal
        } else {
            Orientation::Vertical
        });
        node.set_numeric_value(self.state.first_size() as f64);
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(self.state.max_size() as f64);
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
/// replaced; the pane that keeps its size doesn't grow and the other does. Give the splitter a size, or
/// [`Style::grow`], so that there is space to share.
///
/// ```no_run
/// # use silica_gui::*;
/// # fn example(gui: &mut Gui, sidebar: NodeId, content: NodeId) -> WidgetId<Splitter> {
/// Splitter::builder("Sidebar", sidebar, content)
///     .position(200)
///     .grow()
///     .build(gui)
/// # }
/// ```
///
/// A preview pane on the right keeps its width, and the content on the left takes the rest:
///
/// ```no_run
/// # use silica_gui::*;
/// # fn example(gui: &mut Gui, content: NodeId, preview: NodeId) -> WidgetId<Splitter> {
/// Splitter::builder("Preview", content, preview)
///     .sized_pane(SplitPane::Second)
///     .position(240)
///     .grow()
///     .build(gui)
/// # }
/// ```
#[must_use]
pub struct SplitterBuilder {
    node: NodeBuilder,
    name: String,
    first: NodeId,
    second: NodeId,
    vertical: bool,
    sized_pane: SplitPane,
    position: Option<i32>,
    on_moved: Option<EventFn<i32, Splitter>>,
}

impl SplitterBuilder {
    /// Stacks the panes, the first above the second, with a horizontal divider. The default is side by side, the first
    /// on the left.
    pub fn vertical(mut self, vertical: bool) -> Self {
        self.vertical = vertical;
        self
    }
    /// Chooses the pane that keeps its size when the splitter is resized, whose size is the position. The default is
    /// the first, as for a sidebar on the left; the second suits a preview pane on the right or a pane at the bottom.
    pub fn sized_pane(mut self, pane: SplitPane) -> Self {
        self.sized_pane = pane;
        self
    }
    /// Places the divider so that the pane that keeps its size ([`sized_pane`](Self::sized_pane)) is `position`
    /// logical pixels. The default is that pane's natural size.
    pub fn position(mut self, position: i32) -> Self {
        self.position = Some(position);
        self
    }
    /// Calls `on_moved` with the new position (the size of the pane that keeps its size), in logical pixels, each time
    /// the user finishes moving the divider: at the end of a drag, or after each key. Use it to remember the position,
    /// for example.
    pub fn on_moved<F>(mut self, on_moved: F) -> Self
    where
        F: Fn(EventContext<Splitter>, i32) + 'static,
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
        let vertical = self.vertical;
        let (sized, rest) = match self.sized_pane {
            SplitPane::First => (self.first, self.second),
            SplitPane::Second => (self.second, self.first),
        };
        let state = Rc::new(SplitState {
            vertical,
            content: Cell::new(PhysicalRect::zero()),
            divider: Cell::new(PhysicalRect::zero()),
            scale: Cell::new(ScaleFactor::identity()),
        });
        // The panes and the divider are in a row (or column) inside the frame, with the grip over them.
        let splitter = self
            .node
            .surface(SurfaceRole::PANEL)
            .modify_style(|style| style.layout = Layout::Stack)
            .metric_style(MetricStyle::new().padding(MetricRole::PANEL_PADDING))
            .build_widget(
                gui,
                Splitter {
                    sized,
                    sized_pane: self.sized_pane,
                    position: None,
                    state: state.clone(),
                    on_moved: self.on_moved,
                },
            );
        let movement = EventFn::<Move>::new(move |mut context, movement| {
            if let Some((position, Some(on_moved))) = splitter.apply(context.gui(), movement) {
                context.executor().queue_from(splitter, &on_moved, position);
            }
        });
        let divider = NodeBuilder::new()
            .metric_style(MetricStyle::square(MetricRole::SEPARATOR_WIDTH))
            .build_widget(gui, Divider { state: state.clone() });
        // The splitter decides one pane's size, and the other takes the rest.
        gui.modify_style(sized, |style| style.grow = false);
        gui.modify_style(rest, |style| style.grow = true);
        let panes = NodeBuilder::new()
            .modify_style(|style| style.direction = if vertical { Direction::Column } else { Direction::Row })
            .child(self.first)
            .child(divider)
            .child(self.second)
            .build(gui);
        let grip = NodeBuilder::new().name(&self.name).build_widget(
            gui,
            Grip {
                state,
                movement,
                grab: None,
                hovered: false,
            },
        );
        gui.add_child(splitter, panes);
        gui.add_child(splitter, grip);
        if let Some(position) = self.position {
            splitter.set_position(gui, position);
        }
        splitter
    }
}
impl Builder for SplitterBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
