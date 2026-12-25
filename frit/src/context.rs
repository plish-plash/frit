//! The contexts that [`Widget`] methods get: what a widget can see and do while it is laid out, handles input or draws.
//!
//! Each context bundles the arguments a group of methods share, so that later additions reach widgets without changing
//! every widget's signature.

use std::rc::Rc;

use crate::{render::GuiRenderer, *};

/// What [`Widget::measure`] and [`Widget::layout`] get besides the available space or the area: the scale factor and
/// the theme.
pub struct LayoutContext {
    scale: ScaleFactor,
    theme: Rc<Theme>,
}

impl LayoutContext {
    pub(crate) fn new(scale: ScaleFactor, theme: Rc<Theme>) -> Self {
        LayoutContext { scale, theme }
    }
    /// The scale factor the tree is laid out at. Convert the widget's own logical sizes, such as a font size, with
    /// [`ToPhysical`] at this scale.
    pub fn scale(&self) -> ScaleFactor {
        self.scale
    }
    /// The theme the widget will be drawn with.
    pub fn theme(&self) -> &Theme {
        &self.theme
    }
}

/// What [`Widget::input`], [`Widget::wheel`] and [`Widget::accessibility_action`] get besides the event: the widget's
/// area and the theme, and the [`EventExecutor`] that the widget queues events and requests on.
///
/// The requests apply to the widget handling the event. Queued events run after dispatch, when the host calls
/// [`EventExecutor::execute`].
pub struct InputContext<'a> {
    area: &'a Area,
    executor: &'a mut EventExecutor,
    theme: &'a Theme,
    focus_within: bool,
}

impl<'a> InputContext<'a> {
    pub(crate) fn new(area: &'a Area, executor: &'a mut EventExecutor, theme: &'a Theme, focus_within: bool) -> Self {
        InputContext {
            area,
            executor,
            theme,
            focus_within,
        }
    }
    /// The widget's area, in the same coordinates as the pointer in [`GuiInput`].
    pub fn area(&self) -> &'a Area {
        self.area
    }
    /// Whether the widget, or a widget inside it, has keyboard focus, for any kind of event. (For key events,
    /// [`GuiInput::focus_within`] also says whether the event is being routed along the focus.)
    pub fn focus_within(&self) -> bool {
        self.focus_within
    }
    /// The theme the widget is drawn with.
    pub fn theme(&self) -> &'a Theme {
        self.theme
    }
    /// Queues `event`, raised by this widget, with `param`. See [`EventExecutor::queue`].
    ///
    /// # Panics
    ///
    /// Panics if `W` is a widget type other than this widget's: a widget may only raise its own events.
    pub fn queue<P: 'static, W: 'static>(&mut self, event: &EventFn<P, W>, param: P) {
        self.executor.queue(event, param);
    }
    /// Runs `command`, as a control that offers it does when activated. Its handler runs after input dispatch, if the
    /// command is still enabled then. If it asks for input first ([`CommandBuilder::build_form`]), its form opens
    /// below this widget. See [`Command`].
    pub fn run_command(&mut self, command: CommandId) {
        let source = (self.executor.current).map_or(CommandSource::Shortcut, |widget| CommandSource::Node(widget.node));
        self.executor.queue_command_from(command, source);
    }
    /// Asks for a new frame, because the widget's appearance changed.
    pub fn request_redraw(&mut self) {
        self.executor.request_redraw();
    }
    /// Asks for layout, because the widget's measured size may have changed. Layout implies a redraw.
    pub fn request_layout(&mut self) {
        self.executor.request_layout();
    }
    /// Asks for the widget's [`reveal_rect`](Widget::reveal_rect), such as a text field's caret, to be scrolled into
    /// view in the scroll areas around it, after the next layout.
    pub fn request_reveal(&mut self) {
        self.executor.request_reveal();
    }
    /// Asks the host to do something with the window the GUI is in, such as to start moving it while a title bar is
    /// dragged. See [`WindowRequest`].
    pub fn request_window(&mut self, request: WindowRequest) {
        self.executor.request_window(request);
    }
    /// Asks for the widget's [`timer`](Widget::timer) to be called once, after `delay`, replacing a timer it asked
    /// for before. See [`Widget::timer`].
    pub fn request_timer(&mut self, delay: std::time::Duration) {
        self.executor.request_timer(delay);
    }
    /// Captures the pointer with the press of a button other than the primary one, which this widget is consuming,
    /// until that button is released, for a widget that is dragged with the middle button too, as a 3D view is. A press
    /// of the primary button always captures, without this.
    ///
    /// Leave the secondary button alone: its press opens the context menu. Does nothing for another event than a press,
    /// if the widget doesn't consume it, or if the pointer is captured already.
    pub fn capture_pointer(&mut self) {
        self.executor.capture = self.executor.current.map(|widget| widget.node);
    }
    /// Starts dragging `data` from this widget, which has captured the pointer with a press of the primary button and
    /// seen it move at least [`drag_distance`](Self::drag_distance) since. `alternative` is the command that does the
    /// same without a pointer, and the drag starts only if it is enabled. See [`Gui::start_drag`].
    pub fn start_drag(&mut self, alternative: CommandId, data: DragData) {
        self.executor.request_drag(alternative, data);
    }
    /// How far the pointer moves from a press before it is a drag rather than a click, in physical pixels. See
    /// [`Gui::drag_distance`].
    pub fn drag_distance(&self) -> f32 {
        Gui::drag_distance_at(self.area.scale)
    }
}

/// What [`Widget::draw`] gets: the renderer to draw with, the widget's area, and the foreground color for text and
/// icons.
pub struct DrawContext<'r, 'a> {
    node: NodeId,
    renderer: &'r mut GuiRenderer<'a>,
    area: &'r Area,
}

impl<'r, 'a> DrawContext<'r, 'a> {
    pub(crate) fn new(node: NodeId, renderer: &'r mut GuiRenderer<'a>, area: &'r Area) -> Self {
        DrawContext { node, renderer, area }
    }
    /// Asks for the widget's [`timer`](Widget::timer) to be called once, after `delay`, replacing a timer it asked for
    /// before, for a widget that moves by itself while it is shown, such as a progress bar for a task of unknown
    /// length: its `timer` requests a redraw, and it asks again when it is drawn.
    ///
    /// Nothing is asked for if the widget is scrolled out of view, and a widget that isn't shown isn't drawn, so it
    /// doesn't wake the app while nobody sees it. It is drawn again, and can go on, when it comes back into view. It is
    /// drawn whenever anything else changes too, which would put off a timer of a fixed delay for as long as the
    /// changes go on, so work out where it is from the time, and ask for what is left until it next moves.
    pub fn request_timer(&mut self, delay: std::time::Duration) {
        if self.renderer.shows(self.area.border_rect()) {
            let at = web_time::Instant::now() + delay;
            self.renderer.timers.push((self.node, at));
        }
    }
    /// The widget's area. Draw within it.
    pub fn area(&self) -> &'r Area {
        self.area
    }
    /// Whether the widget lost the focus to a modal popup, such as its context menu, and gets it back when that closes.
    /// What it shows only while it has the focus should stay if the popup may be about it: what is selected in a text,
    /// which its menu copies, but not a caret.
    pub fn gets_focus_back(&self) -> bool {
        self.renderer.returns_focus.contains(&self.node)
    }
    /// The renderer, which draws quads and text and holds the theme.
    pub fn renderer(&mut self) -> &mut GuiRenderer<'a> {
        self.renderer
    }
    /// The theme to draw with.
    pub fn theme(&self) -> &Theme {
        self.renderer.theme()
    }
    /// The scale factor the GUI is drawn at.
    pub fn scale(&self) -> ScaleFactor {
        self.renderer.scale()
    }
    /// The color the theme gives `role`, falling back along its name.
    ///
    /// # Panics
    ///
    /// Panics if `role` is neither built in nor one of the app's roles ([`Gui::set_roles`]), nor falls back to one.
    pub fn color(&self, role: ColorRole) -> Rgba {
        self.renderer.color(role)
    }
    /// The color of text and icons here: the theme's foreground, unless a widget around this one set another.
    pub fn foreground(&self) -> Rgba {
        self.renderer.foreground
    }
    /// Sets the color of text and icons for the widget's children, such as the label of a button, usually to what
    /// [`draw_visual`](Self::draw_visual) returned. It applies until the widget's children are drawn.
    pub fn set_foreground(&mut self, color: Rgba) {
        self.renderer.foreground = color;
    }
    /// Says that the widget's children are drawn on a highlight, such as a hovered menu item or a selected row, where
    /// text in [`ColorRole::FOREGROUND_DIM`] and [`ColorRole::LINK`] is drawn in the foreground instead: these colors
    /// are only readable on the theme's ordinary backgrounds. It applies until the widget's children are drawn.
    pub fn set_highlighted(&mut self, highlighted: bool) {
        self.renderer.highlighted = highlighted;
    }
    /// Draws `role` in `state` over `rect`, and returns the foreground color for what is drawn on it. See
    /// [`GuiRenderer::draw_visual`].
    ///
    /// # Panics
    ///
    /// Panics if `role` is neither built in nor one of the app's roles ([`Gui::set_roles`]), nor falls back to one.
    pub fn draw_visual(&mut self, role: VisualRole, state: VisualState, rect: PhysicalRect) -> Rgba {
        self.renderer.draw_visual(role, state, rect)
    }
    /// Draws the icon `role` at its own size in the middle of `rect`, in the foreground color. See
    /// [`GuiRenderer::draw_icon`].
    pub fn draw_icon(&mut self, role: IconRole, rect: PhysicalRect) {
        self.renderer.draw_icon(role, rect)
    }
    /// Draws `role` in `state` over `rect`, joined to its neighbors on the `joined` sides, and returns the foreground
    /// color for what is drawn on it. See [`GuiRenderer::draw_visual_joined`].
    ///
    /// # Panics
    ///
    /// Panics if `role` is neither built in nor one of the app's roles ([`Gui::set_roles`]), nor falls back to one.
    pub fn draw_visual_joined(
        &mut self,
        role: VisualRole,
        state: VisualState,
        rect: PhysicalRect,
        joined: Sides,
    ) -> Rgba {
        self.renderer.draw_visual_joined(role, state, rect, joined)
    }
}

/// What [`Widget::focus_changed`] and [`Widget::dismissed`] get: a way to queue events, such as a field committing its
/// text when it loses the focus.
///
/// Focus can change during input, in an event handler or from app code, so the events are kept by the [`Gui`] and run
/// with the next events the host runs with [`EventExecutor::execute`]: in the same `execute` if the focus changed
/// while routing input or in a handler.
pub struct FocusContext<'a> {
    executor: &'a mut EventExecutor,
}

impl<'a> FocusContext<'a> {
    pub(crate) fn new(executor: &'a mut EventExecutor) -> Self {
        FocusContext { executor }
    }
    /// Queues `event`, raised by this widget, with `param`. See [`EventExecutor::queue`].
    ///
    /// # Panics
    ///
    /// Panics if `W` is a widget type other than this widget's: a widget may only raise its own events.
    pub fn queue<P: 'static, W: 'static>(&mut self, event: &EventFn<P, W>, param: P) {
        self.executor.queue(event, param);
    }
    /// Asks for the widget's [`timer`](Widget::timer) to be called once, after `delay`, replacing a timer it asked
    /// for before, such as a text field's caret starting to blink when it gains the focus.
    pub fn request_timer(&mut self, delay: std::time::Duration) {
        self.executor.request_timer(delay);
    }
}
