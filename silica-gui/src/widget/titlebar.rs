use std::{cell::Cell, rc::Rc};

use crate::*;

/// How far the pointer must move while pressed on a title bar before the window starts moving, in logical pixels, so
/// that a click (or the first click of a double click) doesn't move it.
const DRAG_THRESHOLD: f32 = 4.0;

/// Which buttons a [`TitleBar`] shows: what the desktop lets the window do. A compositor that can't minimize windows
/// (such as a tiling one) gets no minimize button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowControls {
    /// The minimize button.
    pub minimize: bool,
    /// The maximize button, which restores a maximized window.
    pub maximize: bool,
    /// The close button.
    pub close: bool,
}

impl WindowControls {
    /// Every button.
    pub const ALL: WindowControls = WindowControls {
        minimize: true,
        maximize: true,
        close: true,
    };
}

impl Default for WindowControls {
    fn default() -> Self {
        WindowControls::ALL
    }
}

/// The title bar that a backend draws for a window when the desktop doesn't draw one (client-side decorations): the
/// app action bar, the window's title, centered, and buttons to minimize, maximize and close it.
///
/// It is drawn as a [`SurfaceRole::TITLEBAR`], with the title in [`FontRole::HEADING`] and the buttons as
/// [`VisualRole::BUTTON_TITLEBAR`], so it follows the theme, and assistive technology sees a title bar named by the
/// title. What the window does is the host's: the title bar asks for it with [`WindowRequest`]s. Dragging it moves the
/// window, a double click maximizes or restores it, and a click with the secondary button shows the desktop's window
/// menu.
///
/// The title is centered on the whole title bar where it can be, and otherwise kept clear of the buttons on either side
/// by [`MetricRole::SPACING_UNRELATED`]. A title that doesn't fit there ends in an ellipsis: the title bar's measured
/// width doesn't include it, so a window sized to its content isn't widened by its title.
///
/// In a title bar too narrow for the rest, the app actions drop into a "…" menu, the last first, then the "…" goes,
/// then the minimize button and then the maximize button, so that the window can be closed from its title bar for as
/// long as there is room for one button. [`WindowFrame::min_width`] is how wide a window must be for its "…" and every
/// button.
///
/// While the window isn't the active one ([`set_active`](WidgetId::set_active)), the title is in
/// [`ColorRole::FOREGROUND_DIM`], and the title bar and its buttons are drawn as [`SurfaceRole::TITLEBAR_INACTIVE`] and
/// [`VisualRole::BUTTON_TITLEBAR_INACTIVE`].
///
/// The app action bar goes at the start, before the title ([`Gui::set_app_actions`]); apps can't put anything else in
/// it.
///
/// Create one with [`TitleBar::builder`]. Apps don't: the backend puts it above the app's content, with a
/// [`WindowFrame`].
pub struct TitleBar {
    title: WidgetId<TitleText>,
    minimize: WidgetId<Button<WindowControl>>,
    maximize: WidgetId<Button<WindowControl>>,
    close: WidgetId<Button<WindowControl>>,
    maximize_icon: WidgetId<Icon>,
    /// The app action bar, while there are app actions.
    actions: Option<NodeId>,
    /// The title bar's border box at the last layout, which the title is centered on.
    bounds: Rc<Cell<PhysicalRect>>,
    /// Where the primary button was pressed, until it is released or the window starts moving.
    press: Option<PhysicalPoint>,
}

impl TitleBar {
    /// A builder for a title bar showing `title`, with every button.
    pub fn builder(title: &str) -> TitleBarBuilder {
        TitleBarBuilder {
            node: NodeBuilder::new()
                .name(title)
                .surface(SurfaceRole::TITLEBAR)
                .modify_style(|style| style.cross_align = Align::Center)
                .metric_style(MetricStyle {
                    padding: Some(MetricRole::TITLEBAR_PADDING),
                    ..Default::default()
                }),
            title: title.to_string(),
            controls: WindowControls::ALL,
        }
    }
}

impl Widget for TitleBar {
    fn framing(&self) -> Framing {
        Framing::Region
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let area = context.area();
        let over = !input.blocked && input.pointer_over(area.border_rect());
        match input.event {
            InputKind::PointerDown {
                button: PointerButton::Primary,
                clicks,
            } if over => {
                // Every second click is a double click, so that clicking on quickly maximizes and restores in turn.
                if clicks % 2 == 0 {
                    self.press = None;
                    context.request_window(WindowRequest::ToggleMaximized);
                } else {
                    self.press = Some(input.pointer);
                }
                InputAction::Block
            }
            InputKind::PointerDown {
                button: PointerButton::Secondary,
                ..
            } if over => {
                context.request_window(WindowRequest::ShowMenu(input.pointer));
                InputAction::Block
            }
            InputKind::PointerMove if input.captured => {
                if let Some(press) = self.press
                    && (input.pointer - press).to_f32().length() >= DRAG_THRESHOLD * area.scale.get()
                {
                    self.press = None;
                    context.request_window(WindowRequest::Move);
                }
                InputAction::Block
            }
            InputKind::PointerUp { .. } if input.captured => {
                self.press = None;
                InputAction::Block
            }
            _ => InputAction::Pass,
        }
    }
    fn layout(&mut self, area: &Area, _context: &mut LayoutContext) {
        // Before the title's own layout, which follows its parent's.
        self.bounds.set(area.border_rect());
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(accessibility::accesskit::Role::TitleBar);
    }
}

impl WidgetId<TitleBar> {
    /// Changes the title. Does nothing if the title bar has been deleted.
    pub fn set_title(&self, gui: &mut Gui, title: &str) {
        let Some(bar) = gui.get_widget(*self) else {
            return;
        };
        let text = bar.title;
        gui.set_name(*self, title);
        if let Some(text) = gui.get_widget_mut(text) {
            text.set_text(title);
            gui.request_layout(*self);
        }
    }
    /// Shows whether the window is maximized: the maximize button becomes a restore button. Does nothing if the title
    /// bar has been deleted.
    pub fn set_maximized(&self, gui: &mut Gui, maximized: bool) {
        let Some(bar) = gui.get_widget(*self) else {
            return;
        };
        let (button, icon) = (bar.maximize, bar.maximize_icon);
        let (name, role) = if maximized {
            ("Restore", IconRole::WINDOW_RESTORE)
        } else {
            ("Maximize", IconRole::WINDOW_MAXIMIZE)
        };
        gui.set_name(button, name);
        icon.set_icon(gui, role);
    }
    /// Shows whether the window is the active one, the one the desktop gives the keyboard, as a new title bar's is.
    /// Does nothing if the title bar has been deleted.
    pub fn set_active(&self, gui: &mut Gui, active: bool) {
        let Some(bar) = gui.get_widget(*self) else {
            return;
        };
        let (title, buttons) = (bar.title, [bar.minimize, bar.maximize, bar.close]);
        if gui.get_widget(title).is_none_or(|title| title.active == active) {
            return;
        }
        if let Some(title) = gui.get_widget_mut(title) {
            title.active = active;
        }
        let (surface, button_role) = if active {
            (SurfaceRole::TITLEBAR, VisualRole::BUTTON_TITLEBAR)
        } else {
            (SurfaceRole::TITLEBAR_INACTIVE, VisualRole::BUTTON_TITLEBAR_INACTIVE)
        };
        gui.set_surface(*self, Some(surface));
        for button in buttons {
            button.set_visual_role(gui, button_role);
        }
    }
    /// Its width with every button shown and the app actions in their "…" menu, in physical pixels, its margin
    /// included. Zero if the title bar has been deleted.
    pub(crate) fn min_width(&self, gui: &mut Gui) -> i32 {
        let unbounded = PhysicalSizeLimit::new(Limit::Unbounded, Limit::Unbounded);
        let Some(actions) = gui.get_widget(*self).map(|bar| bar.actions) else {
            return 0;
        };
        let width = gui.measure_node(*self, unbounded).width;
        let Some(actions) = actions else {
            return width;
        };
        // Alone, an action narrower than the "…" stays instead of it.
        let natural = gui.measure_node(actions, unbounded).width;
        let least = gui.measure_node(actions, PhysicalSizeLimit::new(Limit::Max(0), Limit::Unbounded));
        width - natural + least.width.min(natural)
    }
    /// Shows the app action bar with `commands` at the start, before the title, or none if it is empty.
    pub(crate) fn set_actions(&self, gui: &mut Gui, commands: &[CommandId]) {
        let Some(bar) = gui.get_widget_mut(*self) else {
            return;
        };
        if let Some(node) = bar.actions.take() {
            gui.delete(node);
        }
        if commands.is_empty() {
            return;
        }
        let items: Vec<ActionBarItem> = commands.iter().copied().map(ActionBarItem::from).collect();
        // Down to its "…", and the first thing to go when not even that fits.
        let node = ActionBar::node_builder().modify_style(|style| style.shrink = Shrink::SqueezeOrDrop(0));
        let actions = ActionBar::build_kind(gui, node, ActionBarKind::App, &items);
        gui.insert_child(*self, 0, actions);
        if let Some(bar) = gui.get_widget_mut(*self) {
            bar.actions = Some(actions.into());
        }
    }
    /// Shows only the buttons in `controls`. Does nothing if the title bar has been deleted.
    pub fn set_controls(&self, gui: &mut Gui, controls: WindowControls) {
        let Some(bar) = gui.get_widget(*self) else {
            return;
        };
        let buttons = [
            (bar.minimize, controls.minimize),
            (bar.maximize, controls.maximize),
            (bar.close, controls.close),
        ];
        for (button, shown) in buttons {
            let visibility = if shown {
                Visibility::Visible
            } else {
                Visibility::Collapsed
            };
            if gui.visibility(button).is_some_and(|current| current != visibility) {
                gui.set_visibility(button, visibility);
            }
        }
    }
}

/// Builds a [`TitleBar`]. Create one with [`TitleBar::builder`].
#[must_use]
pub struct TitleBarBuilder {
    node: NodeBuilder,
    title: String,
    controls: WindowControls,
}

impl TitleBarBuilder {
    /// Shows only the buttons in `controls`. The default is [`WindowControls::ALL`].
    pub fn controls(mut self, controls: WindowControls) -> Self {
        self.controls = controls;
        self
    }
    /// Creates the title bar.
    pub fn build(self, gui: &mut Gui) -> WidgetId<TitleBar> {
        let bounds = Rc::new(Cell::new(PhysicalRect::zero()));
        let title = NodeBuilder::new()
            .grow()
            .build_widget(gui, TitleText::new(gui.font_system(), &self.title, bounds.clone()));
        // The title is a group of its own, apart from the buttons on either side.
        let space = |gui: &mut Gui| -> NodeId {
            NodeBuilder::new()
                .metric_style(MetricStyle {
                    min_width: Some(MetricRole::SPACING_UNRELATED),
                    ..Default::default()
                })
                .build(gui)
        };
        let (before, after) = (space(gui), space(gui));
        let control = |gui: &mut Gui, name: &str, icon: IconRole, request: WindowRequest| {
            let button = Button::window_control_builder(name)
                .build(gui, move |mut context| context.gui().request_window(request));
            let icon = Icon::builder(icon).build(gui);
            gui.add_child(button, icon);
            (button, icon)
        };
        let (minimize, _) = control(gui, "Minimize", IconRole::WINDOW_MINIMIZE, WindowRequest::Minimize);
        let (maximize, maximize_icon) = control(
            gui,
            "Maximize",
            IconRole::WINDOW_MAXIMIZE,
            WindowRequest::ToggleMaximized,
        );
        let (close, _) = control(gui, "Close", IconRole::WINDOW_CLOSE, WindowRequest::Close);
        // After the app actions, and never the close button.
        gui.modify_style(minimize, |style| style.shrink = Shrink::SqueezeOrDrop(1));
        gui.modify_style(maximize, |style| style.shrink = Shrink::SqueezeOrDrop(2));
        let bar = self.node.build_widget(
            gui,
            TitleBar {
                title,
                minimize,
                maximize,
                close,
                maximize_icon,
                actions: None,
                bounds,
                press: None,
            },
        );
        for child in [
            before,
            title.into(),
            after,
            minimize.into(),
            maximize.into(),
            close.into(),
        ] {
            gui.add_child(bar, child);
        }
        bar.set_controls(gui, self.controls);
        bar
    }
}
impl Builder for TitleBarBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}

/// A title bar's title: one line, centered on the title bar where it fits, ending in an ellipsis if it doesn't fit at
/// all, and measured as zero wide so that it never widens the title bar. Hidden from assistive technology, since the
/// title bar is named by it.
struct TitleText {
    /// The title bar's border box, which the title is centered on.
    bounds: Rc<Cell<PhysicalRect>>,
    font_system: FontSystem,
    /// The title, which ends in an ellipsis where it doesn't fit.
    text: TextLayout,
    /// Whether the window is the active one; otherwise the title is dim.
    active: bool,
}

impl TitleText {
    fn new(font_system: &FontSystem, title: &str, bounds: Rc<Cell<PhysicalRect>>) -> Self {
        let mut text = TextLayout::new(title);
        text.set_overflow(TextOverflow::Ellipsis);
        TitleText {
            bounds,
            font_system: font_system.clone(),
            text,
            active: true,
        }
    }
    /// Shows the title, `title`, in place of the one shown.
    fn set_text(&mut self, title: &str) {
        self.text.set_text(title);
    }
}

/// Where a title `width` wide starts: centered on the title bar `bar`, or moved toward the middle of the title's own
/// space `space` as far as it takes to fit in it, and at its start if it doesn't fit at all.
pub(crate) fn title_x(bar: PhysicalRect, space: PhysicalRect, width: i32) -> i32 {
    let centered = bar.center().x - width / 2;
    centered.min(space.max_x() - width).max(space.min_x())
}

impl Widget for TitleText {
    fn theme_changed(&mut self, theme: &Theme) {
        self.font_system = theme.font_system().clone();
        self.text.invalidate();
    }
    fn measure(&mut self, _available_space: PhysicalSizeLimit, context: &mut LayoutContext) -> PhysicalSize {
        let font = crate::theme::font(context.theme(), FontRole::HEADING);
        let size = self.text.layout(&self.font_system, font, context.scale(), None);
        PhysicalSize::new(0, size.height)
    }
    fn layout(&mut self, area: &Area, _context: &mut LayoutContext) {
        self.text.break_lines(Some(area.content_rect.width()));
    }
    fn draw(&mut self, context: &mut DrawContext) {
        let rect = context.area().content_rect;
        let text = &self.text;
        let x = title_x(self.bounds.get(), rect, text.size().width);
        let origin = PhysicalPoint::new(x, rect.min_y() + (rect.height() - text.size().height) / 2);
        let renderer = context.renderer();
        let color = if self.active {
            renderer.foreground()
        } else {
            renderer.text_color(ColorRole::FOREGROUND_DIM)
        };
        // Even the ellipsis alone may not fit, and part of one would look like a mistake.
        if text.size().width <= rect.width() {
            renderer.draw_text(text, origin, color);
        }
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_hidden();
    }
}
