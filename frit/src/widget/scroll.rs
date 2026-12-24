use std::{cell::Cell, rc::Rc};

use euclid::{BoolVector2D, Vector2D};

use crate::*;

/// The scroll position of a [`ScrollArea`], shared with its scrollbars, and the sizes they need.
pub(crate) struct ScrollState {
    position: Cell<Vector2D<f64, Physical>>,
    pub(super) view: Cell<PhysicalSize>,
    pub(super) content: Cell<PhysicalSize>,
}

impl ScrollState {
    /// The state of an area scrolled to the start.
    pub fn new() -> Self {
        ScrollState {
            position: Cell::default(),
            view: Cell::default(),
            content: Cell::default(),
        }
    }
    /// The thickness of a scrollbar, in physical pixels.
    pub fn bar_width(context: &LayoutContext) -> i32 {
        let width = context.theme().metric(MetricRole::SCROLLBAR_WIDTH).unwrap_or(0.0);
        (width.round() as i32).to_physical(context.scale())
    }
    /// The scroll position on each axis, from 0 (start) to 1 (end).
    pub fn position(&self) -> Vector2D<f64, Physical> {
        self.position.get()
    }
    /// Sets the scroll position on one axis, clamped to 0 (start) to 1 (end).
    pub fn set_position(&self, position: f64, vertical: bool) {
        let mut scroll = self.position.get();
        if vertical {
            scroll.y = position.clamp(0.0, 1.0);
        } else {
            scroll.x = position.clamp(0.0, 1.0);
        }
        self.position.set(scroll);
    }
}

/// Content larger than the space it is shown in, with scrollbars, each shown only while the content doesn't fit along
/// its axis.
///
/// It is a region with a [`SurfaceRole::PANEL`] frame (DESIGN.md, Surfaces and borders): where it reaches the borders
/// of the window, a tab page or a splitter's pane, it extends to them and its frame merges with theirs, so a scroll
/// area filling a pane draws no frame of its own, and one among other controls keeps its frame. Its content is padded
/// inside the frame by [`MetricRole::PANEL_PADDING`], and the padding scrolls with it.
///
/// The scroll area is the frame. Inside it, a viewport offsets and clips the content, beside the scrollbars. The scroll
/// position is a fraction from 0 to 1 along each axis, shared with the scrollbars. The mouse wheel scrolls it when the
/// pointer is over the viewport, and so does something dragged that is held near its edge. The viewport is focusable
/// when its content doesn't fit, and while it or a widget inside it has the focus, the arrow keys scroll it by lines,
/// Page Up and Page Down by pages, and Home and End to either end. Create one with [`ScrollArea::builder`], and scroll
/// it from the app with [`set_scroll`](WidgetId::<ScrollArea>::set_scroll).
pub struct ScrollArea {
    scroll: Rc<ScrollState>,
}

impl ScrollArea {
    /// How far one line of a mouse wheel scrolls, in logical pixels.
    pub const LINE_HEIGHT: f32 = 48.0;

    /// A builder for a scroll area without scrollbars yet: add one or both.
    pub fn builder() -> ScrollAreaBuilder {
        ScrollAreaBuilder {
            node: NodeBuilder::new(),
            horizontal: false,
            vertical: false,
            prefer_wrapping: false,
            fit_height: false,
            for_list: false,
            unpadded: false,
        }
    }
}
impl Widget for ScrollArea {
    fn framing(&self) -> Framing {
        Framing::Region
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        // The viewport and the scrollbars cover the frame, so clicks don't fall through it to what is behind.
        if input.event.is_pointer() && input.pointer_over(context.area().border_rect()) {
            InputAction::Block
        } else {
            InputAction::Pass
        }
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
}

/// The viewport of a [`ScrollArea`], inside its frame, or of a menu: it offsets and clips the content, and takes the
/// wheel and the scrolling keys.
pub(crate) struct Viewport {
    scroll: Rc<ScrollState>,
    kind: ViewportKind,
}

/// What a [`Viewport`] scrolls.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViewportKind {
    /// Any content.
    Area,
    /// The rows of a list view: not focusable itself (the list inside it is), and the focus indicator goes around it
    /// while the list has the focus.
    List,
    /// The items of a menu, which have the focus. The keys are the menu's, and move it.
    Menu,
}

impl Viewport {
    /// A viewport, sharing its scroll position with `scroll`. Its style must set [`Style::overflow`] on the scrolled
    /// axes.
    #[cfg(test)]
    pub(crate) fn new(scroll: Rc<ScrollState>) -> Self {
        Viewport {
            scroll,
            kind: ViewportKind::Area,
        }
    }
}
impl Viewport {
    /// Builds a viewport that shows `content` in a column and scrolls along the axes in `overflow`, offering the
    /// content its own size first along those in `fits` ([`Style::overflow_fits`]). Returns it and then its scrollbars,
    /// which are the children for a node with [`Layout::Scroll`], and the state they share.
    pub(crate) fn build(
        gui: &mut Gui,
        kind: ViewportKind,
        overflow: BoolVector2D,
        fits: BoolVector2D,
        content: Vec<NodeId>,
    ) -> (Vec<NodeId>, Rc<ScrollState>) {
        let scroll = Rc::new(ScrollState::new());
        let viewport = NodeBuilder::new()
            .modify_style(|style| {
                style.direction = Direction::Column;
                style.overflow = overflow;
                style.overflow_fits = fits;
                style.grow = true;
            })
            .children(content)
            .build_widget(
                gui,
                Viewport {
                    scroll: scroll.clone(),
                    kind,
                },
            );
        let mut parts = vec![viewport.into()];
        for (scrolls, vertical) in [(overflow.y, true), (overflow.x, false)] {
            if scrolls {
                let scrollbar = Slider::new_scrollbar(vertical, scroll.clone());
                parts.push(NodeBuilder::new().build_widget(gui, scrollbar).into());
            }
        }
        (parts, scroll)
    }
}
impl Widget for Viewport {
    fn layout(&mut self, area: &Area, _context: &mut LayoutContext) {
        self.scroll.view.set(area.content_rect.size);
        self.scroll.content.set(area.children_size);
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let area = context.area();
        if input.focus_within
            && self.kind != ViewportKind::Menu
            && let Some(key) = input.event.key()
        {
            return if self.scroll_by_key(key, area) {
                context.request_redraw();
                InputAction::Block
            } else {
                InputAction::Pass
            };
        }
        // The viewport is the topmost widget under the pointer where no content covers it, so the wheel reaches it.
        if input.event.is_pointer() && input.pointer_over(area.content_rect) {
            InputAction::Block
        } else {
            InputAction::Pass
        }
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn focus_role(&self) -> VisualRole {
        VisualRole::FOCUS_SQUARE
    }
    fn focusable(&self) -> bool {
        let (view, content) = (self.scroll.view.get(), self.scroll.content.get());
        self.kind == ViewportKind::Area && (content.width > view.width || content.height > view.height)
    }
    fn shows_focus_for_descendants(&self) -> bool {
        self.kind == ViewportKind::List
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        use accessibility::accesskit::{Action, Role};
        // A menu's items are the menu's, whatever is between them.
        node.set_role(match self.kind {
            ViewportKind::Menu => Role::GenericContainer,
            _ => Role::ScrollView,
        });
        let range = (self.scroll.content.get() - self.scroll.view.get()).max(PhysicalSize::zero());
        let position = self.scroll.position();
        if range.height > 0 {
            node.set_scroll_y(position.y * range.height as f64);
            node.set_scroll_y_min(0.0);
            node.set_scroll_y_max(range.height as f64);
            node.add_action(Action::ScrollUp);
            node.add_action(Action::ScrollDown);
        }
        if range.width > 0 {
            node.set_scroll_x(position.x * range.width as f64);
            node.set_scroll_x_min(0.0);
            node.set_scroll_x_max(range.width as f64);
            node.add_action(Action::ScrollLeft);
            node.add_action(Action::ScrollRight);
        }
    }
    fn accessibility_action(
        &mut self,
        request: &accessibility::accesskit::ActionRequest,
        context: &mut InputContext,
    ) -> bool {
        use accessibility::accesskit::{Action, ActionData, ScrollUnit};
        let area = context.area();
        let page = matches!(request.data, Some(ActionData::ScrollUnit(ScrollUnit::Page)));
        // The same as the keys that scroll that way.
        let key = match (request.action, page) {
            (Action::ScrollUp, false) => Key::ArrowUp,
            (Action::ScrollUp, true) => Key::PageUp,
            (Action::ScrollDown, false) => Key::ArrowDown,
            (Action::ScrollDown, true) => Key::PageDown,
            (Action::ScrollLeft, _) => Key::ArrowLeft,
            (Action::ScrollRight, _) => Key::ArrowRight,
            _ => return false,
        };
        let key = KeyInput {
            key,
            modifiers: Modifiers::NONE,
            pressed: true,
            repeat: false,
        };
        let scrolled = self.scroll_by_key(&key, area);
        if scrolled {
            context.request_redraw();
        }
        scrolled
    }
    fn scroll_offset(&self, area: &Area) -> Option<PhysicalVector> {
        // How far the content can move: zero on an axis where it fits.
        let range = (area.content_rect.size.to_vector() - area.children_size.to_vector()).min(PhysicalVector::zero());
        // Rounded, so that a position worked out from an offset gives that offset again.
        Some(self.scroll.position().component_mul(range.to_f64()).round().to_i32())
    }
    fn scroll_to_reveal(&mut self, rect: PhysicalRect, area: &Area) -> bool {
        let view = area.content_rect;
        let range = (area.children_size - view.size).max(PhysicalSize::zero());
        let offset = self.scroll_offset(area).unwrap_or_default();
        let mut scrolled = false;
        // On each axis: the new offset that shows `start..end` in `view_start..view_end`, moving as little as possible
        // and preferring the start when it doesn't fit,
        // unless it fills the view already.
        let axis = |start: i32, end: i32, view_start: i32, view_end: i32, offset: i32| {
            if start + offset <= view_start && end + offset >= view_end {
                // It fills the view already, so that is as much of it as fits.
                offset
            } else if start + offset < view_start || end - start > view_end - view_start {
                view_start - start
            } else if end + offset > view_end {
                view_end - end
            } else {
                offset
            }
        };
        let targets = [
            (
                axis(rect.min_x(), rect.max_x(), view.min_x(), view.max_x(), offset.x),
                offset.x,
                range.width,
                false,
            ),
            (
                axis(rect.min_y(), rect.max_y(), view.min_y(), view.max_y(), offset.y),
                offset.y,
                range.height,
                true,
            ),
        ];
        for (target, current, range, vertical) in targets {
            if target != current && range > 0 {
                self.scroll.set_position(-target as f64 / range as f64, vertical);
                scrolled = true;
            }
        }
        scrolled
    }
    fn wheel(&mut self, delta: WheelDelta, context: &mut InputContext) -> bool {
        let area = context.area();
        let pixels = delta.pixels(area.scale);
        let range = (area.children_size - area.content_rect.size).max(PhysicalSize::zero());
        let mut scrolled = false;
        for (delta, range, vertical) in [(pixels.x, range.width, false), (pixels.y, range.height, true)] {
            if delta != 0.0 && range > 0 {
                let position = self.scroll.position();
                let current = if vertical { position.y } else { position.x };
                // Positive deltas move the content toward its start.
                self.scroll
                    .set_position(current - delta as f64 / range as f64, vertical);
                scrolled = true;
            }
        }
        if scrolled {
            context.request_redraw();
        }
        scrolled
    }
}
impl Viewport {
    /// Scrolls for a key press, if it is one of the scrolling keys and the content can scroll that way. Returns
    /// whether it was.
    fn scroll_by_key(&mut self, key: &KeyInput, area: &Area) -> bool {
        let line = ScrollArea::LINE_HEIGHT.to_physical(area.scale);
        let page = (area.content_rect.height() as f32 - line).max(line);
        let range = (area.children_size - area.content_rect.size).max(PhysicalSize::zero());
        let position = self.scroll.position();
        // A change in pixels on one axis, or a position to jump to.
        let (vertical, change) = if key.is_press(Key::ArrowUp) {
            (true, Some(-line))
        } else if key.is_press(Key::ArrowDown) {
            (true, Some(line))
        } else if key.is_press(Key::ArrowLeft) {
            (false, Some(-line))
        } else if key.is_press(Key::ArrowRight) {
            (false, Some(line))
        } else if key.is_press(Key::PageUp) {
            (true, Some(-page))
        } else if key.is_press(Key::PageDown) {
            (true, Some(page))
        } else if key.is_press(Key::Home) {
            (true, None)
        } else if key.is_press(Key::End) {
            (true, Some(f32::INFINITY))
        } else {
            return false;
        };
        let (range, current) = if vertical {
            (range.height, position.y)
        } else {
            (range.width, position.x)
        };
        if range <= 0 {
            return false;
        }
        let target = match change {
            Some(pixels) => current + pixels as f64 / range as f64,
            None => 0.0,
        };
        self.scroll.set_position(target, vertical);
        true
    }
}
impl WidgetId<ScrollArea> {
    /// The scroll position along `axis`, as a fraction of how far the content can scroll: 0 at the start (the top or
    /// the left), 1 at the end. Zero if the area has been deleted.
    pub fn scroll(&self, gui: &Gui, axis: Axis) -> f64 {
        gui.get_widget(*self).map_or(0.0, |area| {
            let position = area.scroll.position();
            match axis {
                Axis::Horizontal => position.x,
                Axis::Vertical => position.y,
            }
        })
    }
    /// Scrolls along `axis` to `scroll`, a fraction from 0 (the start) to 1 (the end), clamped. The scrollbar follows.
    /// Does nothing if the area has been deleted.
    pub fn set_scroll(&self, gui: &mut Gui, axis: Axis, scroll: f64) {
        if self.scroll(gui, axis) != scroll.clamp(0.0, 1.0)
            && let Some(area) = gui.get_widget_mut(*self)
        {
            area.scroll.set_position(scroll, axis == Axis::Vertical);
        }
    }
}

/// Builds a [`ScrollArea`] with one or two scrollbars. Create one with [`ScrollArea::builder`].
///
/// The builder's style is the scroll area's, the frame, which is the node placed in the parent: its size, margin and
/// whether it grows include the scrollbars while they are shown. Along each axis it scrolls, it is at least
/// [`MetricRole::CONTROL_HEIGHT`] long, so that a scrollbar's handle fits. The builder arranges what is inside the
/// frame with a [`Layout::Scroll`], so the style's layout is replaced. The viewport fills the frame, and stacks
/// the builder's children (the scrolled content) in a padded column; for any other arrangement, give it one child
/// arranged as you like.
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui, long_text: &str) -> WidgetId<ScrollArea> {
/// let text = Label::builder(long_text).build(gui);
/// ScrollArea::builder()
///     .child(text)
///     .vertical_scroll()
///     .build(gui)
/// # }
/// ```
#[must_use]
pub struct ScrollAreaBuilder {
    /// The frame, which holds the scrolled content's children until `build` moves them into the scroll area.
    node: NodeBuilder,
    horizontal: bool,
    vertical: bool,
    prefer_wrapping: bool,
    fit_height: bool,
    for_list: bool,
    /// Whether the content pads itself.
    unpadded: bool,
}

impl ScrollAreaBuilder {
    /// Makes it the scroll area of a list view: not focusable itself, with the focus indicator around it while the
    /// list inside it has the focus.
    pub(crate) fn for_list(mut self) -> Self {
        self.for_list = true;
        self.unpadded = true;
        self
    }
    /// Makes the scroll area as tall as its content, such as a list's rows, as far as there is space, with `fit`.
    pub(crate) fn fit_height(mut self, fit: bool) -> Self {
        self.fit_height = fit;
        self
    }
    /// Leaves the padding to the content, which then fills the frame: for a widget whose parts have padding of their
    /// own, such as the cells of a table, with lines between them that reach the frame.
    pub fn unpadded(mut self) -> Self {
        self.unpadded = true;
        self
    }
    /// Scrolls horizontally, with a scrollbar below the content.
    ///
    /// The content has all the width it asks for, so its text isn't wrapped, as lines of code shouldn't be. For
    /// content that can be narrower, such as a table of text, use [`prefer_wrapping`](Self::prefer_wrapping) too.
    pub fn horizontal_scroll(mut self) -> Self {
        self.horizontal = true;
        self
    }
    /// Offers the content the width of the scroll area first, so that its text wraps, and scrolls horizontally only
    /// for what still doesn't fit, such as a grid whose [columns](Columns::Fitted) can't be narrower. The scroll area is
    /// then as wide as its content where that fits without wrapping, and otherwise as wide as the space it has.
    ///
    /// Does nothing without [`horizontal_scroll`](Self::horizontal_scroll).
    pub fn prefer_wrapping(mut self) -> Self {
        self.prefer_wrapping = true;
        self
    }
    /// Scrolls vertically, with a scrollbar to the right of the content.
    pub fn vertical_scroll(mut self) -> Self {
        self.vertical = true;
        self
    }
    /// Creates the scroll area: the frame, with the viewport and the scrollbars inside it.
    ///
    /// # Panics
    ///
    /// Panics if no scrollbar was added.
    pub fn build(self, gui: &mut Gui) -> WidgetId<ScrollArea> {
        self.build_parts(gui).0
    }
    /// Builds like [`build`](Self::build), and also returns the state shared with the scrollbars.
    pub(crate) fn build_parts(mut self, gui: &mut Gui) -> (WidgetId<ScrollArea>, Rc<ScrollState>) {
        assert!(self.horizontal || self.vertical, "no scrollbars");
        let parent = self.node.take_parent();
        let mut content = self.node.take_children();
        // The content is padded inside the frame, in a column that scrolls with it. A list's rows fill it.
        if !self.unpadded {
            let padded = NodeBuilder::new()
                .modify_style(|style| style.direction = Direction::Column)
                .metric_style(MetricStyle::new().padding(MetricRole::PANEL_PADDING))
                .children(content)
                .build(gui);
            content = vec![padded];
        }
        let (horizontal, vertical) = (self.horizontal, self.vertical);
        let kind = if self.for_list {
            ViewportKind::List
        } else {
            ViewportKind::Area
        };
        // The viewport, then its scrollbars, which the layout shows only while the content doesn't fit, and measures
        // the content in the space they leave (text wraps beside a vertical scrollbar, for example).
        let overflow = BoolVector2D {
            x: horizontal,
            y: vertical,
        };
        let fits = BoolVector2D {
            x: self.prefer_wrapping,
            y: self.fit_height,
        };
        let (parts, scroll) = Viewport::build(gui, kind, overflow, fits, content);
        // At least as long as a scrollbar's shortest handle along each scrolled axis, whether its scrollbar is shown or
        // not, so that one always fits.
        let frame = self
            .node
            .surface(SurfaceRole::PANEL)
            .metric_style(MetricStyle {
                min_width: horizontal.then_some(MetricRole::CONTROL_HEIGHT),
                min_height: vertical.then_some(MetricRole::CONTROL_HEIGHT),
                ..MetricStyle::new()
            })
            .modify_style(|style| style.layout = Layout::Scroll)
            .children(parts)
            .build_widget(gui, ScrollArea { scroll: scroll.clone() });
        if let Some(parent) = parent {
            gui.add_child(parent, frame);
        }
        (frame, scroll)
    }
}

impl Builder for ScrollAreaBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
/// The children are the scrolled content.
impl ContainerBuilder for ScrollAreaBuilder {}
