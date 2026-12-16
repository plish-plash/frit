//! What a GUI asks of the window it is in (to be moved, maximized, minimized or closed, for the title bar that a
//! backend draws when the desktop doesn't), the app action bar, and the frame a backend puts around the app's content
//! to show them ([`WindowFrame`]).

use crate::*;

/// Something a widget asks the window its GUI is in to do, which only the host can: the window belongs to the desktop.
/// Widgets ask with [`InputContext::request_window`], event handlers with [`Gui::request_window`], and the host takes
/// the requests as [`HostRequest::Window`]s, with [`Gui::take_host_requests`].
///
/// A [`TitleBar`] asks for these. A host that doesn't decorate windows itself can ignore them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WindowRequest {
    /// Start moving the window with the pointer, as when its title bar is dragged. The compositor moves it until the
    /// button that was pressed last is released, so this is only asked while a button is held.
    Move,
    /// Maximize the window, or return it to its size before if it is maximized.
    ToggleMaximized,
    /// Minimize the window.
    Minimize,
    /// Close the window, as the desktop's close button would: the app is asked first.
    Close,
    /// Show the desktop's window menu (move, resize, always on top, ...) at a point, in the root surface's coordinates,
    /// as when the title bar is clicked with the secondary button.
    ShowMenu(PhysicalPoint),
}

impl Gui {
    /// Asks the host to do something with the window, such as to close it. Widgets ask during input with
    /// [`InputContext::request_window`]; this is for event handlers, such as a title bar's close button.
    pub fn request_window(&mut self, request: WindowRequest) {
        self.request_host(HostRequest::Window(request));
    }
    /// Sets the commands of the app action bar: a few app-wide actions, such as New, Open and Save, which the desktop
    /// backends show at the start of the title bar they draw, before the title, or at the start of a bar along the top
    /// of the window where they draw none (DESIGN.md, principle 12). Each shows its command's icon alone where it has
    /// one, named by the command. Pass `[]` for none, the default.
    ///
    /// At most [`ActionBar::MAX_APP_ACTIONS`] commands, so that it stays a few common actions; more doesn't compile:
    ///
    /// ```compile_fail
    /// # use silica_gui::*;
    /// # let mut gui = Gui::new(std::rc::Rc::new(Theme::light()));
    /// # let command = Command::builder("New").build(&mut gui, |_| {});
    /// gui.set_app_actions([command; 5]);
    /// ```
    ///
    /// Embedded hosts show it themselves if they want it, through a [`WindowFrame`].
    pub fn set_app_actions<const N: usize>(&mut self, commands: [CommandId; N]) {
        const {
            assert!(
                N <= ActionBar::MAX_APP_ACTIONS,
                "the app action bar holds a few commands"
            )
        };
        self.app_actions = commands.to_vec();
    }
    /// The commands of the app action bar (see [`set_app_actions`](Self::set_app_actions)).
    pub fn app_actions(&self) -> &[CommandId] {
        &self.app_actions
    }
}

/// What a desktop backend puts around the app's content: the app action bar, and, when the desktop doesn't draw the
/// window's decorations, a frame with a [`TitleBar`].
///
/// - **Decorated** (client-side decorations): a [`SurfaceRole::WINDOW`], or a [`SurfaceRole::WINDOW_INACTIVE`] while
///   the window isn't the active one, with the title bar above the content, and the app action bar at the start of the
///   title bar, before the title.
/// - **Undecorated**, with app actions: the app action bar along the top of the window, at its start, above the
///   content, [`MetricRole::WINDOW_PADDING`] from the window's edges and from the content.
/// - **Undecorated**, without: the content alone.
///
/// When it needs a node of its own, it puts it around the GUI's root, as the top of the tree, and the root stays the
/// app's: [`Gui::set_root`] puts a new root in the old one's place in the frame. Create one after setting the app's
/// root, and call [`update`](Self::update) after the app may have changed its root or its app actions.
pub struct WindowFrame {
    /// The app's root, as the frame last saw it.
    content: NodeId,
    /// Whether the content grew before it was put in the frame, which makes it grow.
    content_grew: bool,
    /// The frame's node, while there is one.
    node: Option<NodeId>,
    titlebar: Option<WidgetId<TitleBar>>,
    title: String,
    decorated: bool,
    /// Whether the window is the active one.
    active: bool,
    /// The app actions shown.
    actions: Vec<CommandId>,
}

impl WindowFrame {
    /// A frame around `gui`'s root, undecorated, for an active window titled `title`, showing the app's actions if it
    /// has any.
    pub fn new(gui: &mut Gui, title: &str) -> Self {
        let content = gui.root();
        let mut frame = WindowFrame {
            content,
            content_grew: gui.get_style(content).is_some_and(|style| style.grow),
            node: None,
            titlebar: None,
            title: title.to_string(),
            decorated: false,
            active: true,
            actions: Vec::new(),
        };
        frame.update(gui);
        frame
    }
    /// The app's root, inside the frame.
    pub fn content(&self) -> NodeId {
        self.content
    }
    /// The frame's node, which is the top of the GUI's tree, or the content if the frame has no node of its own.
    pub fn node(&self) -> NodeId {
        self.node.unwrap_or(self.content)
    }
    /// The title bar, while the frame is decorated.
    pub fn titlebar(&self) -> Option<WidgetId<TitleBar>> {
        self.titlebar
    }
    /// Changes the title the title bar shows.
    pub fn set_title(&mut self, gui: &mut Gui, title: &str) {
        self.title = title.to_string();
        if let Some(titlebar) = self.titlebar {
            titlebar.set_title(gui, title);
        }
    }
    /// Shows or hides the title bar, as the desktop draws the window's decorations or doesn't. A new title bar shows
    /// every window control and isn't maximized: set them on [`titlebar`](Self::titlebar). Returns whether it changed.
    pub fn set_decorated(&mut self, gui: &mut Gui, decorated: bool) -> bool {
        self.follow_root(gui);
        if decorated == self.decorated {
            return false;
        }
        self.decorated = decorated;
        self.rebuild(gui);
        true
    }
    /// Shows whether the window is the active one, as the desktop says, if the frame is decorated: the frame and the
    /// title bar of an inactive window are drawn in the theme's inactive looks. Its size doesn't change.
    pub fn set_active(&mut self, gui: &mut Gui, active: bool) {
        if active != self.active {
            self.active = active;
            self.show_active(gui);
        }
    }
    /// Draws the frame and the title bar, if there are any, for whether the window is the active one.
    fn show_active(&self, gui: &mut Gui) {
        let (Some(node), Some(titlebar)) = (self.node, self.titlebar) else {
            return;
        };
        let surface = if self.active {
            SurfaceRole::WINDOW
        } else {
            SurfaceRole::WINDOW_INACTIVE
        };
        gui.set_surface(node, Some(surface));
        titlebar.set_active(gui, self.active);
    }
    /// The least width of the window, in whole logical pixels, at which its title bar shows every window control, with
    /// the app actions in their "…" menu: the least a backend should let the user resize the window to. In a narrower
    /// window, as a tiling desktop may make it, the title bar drops controls, but never the close button. Zero while
    /// the frame isn't decorated. It depends on the theme, the scale, the app actions and the controls shown.
    ///
    /// This measures the GUI, which is laid out again before it is next drawn.
    pub fn min_width(&self, gui: &mut Gui) -> u32 {
        let (Some(node), Some(titlebar)) = (self.node, self.titlebar) else {
            return 0;
        };
        let titlebar = titlebar.min_width(gui);
        // The title bar extends over the frame's padding with its margin, which its width includes.
        let scale = gui.scale_factor();
        let frame = &gui.nodes[node];
        let around = frame.border.to_physical(scale).horizontal() + frame.padding.to_physical(scale).horizontal();
        ((titlebar + around).max(0) as f32 / scale.get()).ceil() as u32
    }
    /// Takes the root `gui` has now as the content, and shows the app actions it has now. Returns whether either
    /// changed, and with them perhaps the size the frame and its content ask for.
    pub fn update(&mut self, gui: &mut Gui) -> bool {
        let content_changed = self.follow_root(gui);
        if gui.app_actions() == self.actions.as_slice() {
            return content_changed;
        }
        self.actions = gui.app_actions().to_vec();
        match self.titlebar {
            Some(titlebar) => titlebar.set_actions(gui, &self.actions),
            None => self.rebuild(gui),
        }
        true
    }
    /// Takes the GUI's root as the content if the app changed it, which [`Gui::set_root`] already put in the frame.
    /// Returns whether it changed.
    fn follow_root(&mut self, gui: &mut Gui) -> bool {
        if gui.root() == self.content {
            return false;
        }
        // The previous content, if it was swapped out rather than deleted, grows as it did before it was framed.
        gui.modify_style(self.content, |style| style.grow = self.content_grew);
        self.content = gui.root();
        self.content_grew = gui.get_style(self.content).is_some_and(|style| style.grow);
        if self.node.is_some_and(|node| gui.get_style(node).is_none()) {
            // The GUI was cleared, and the frame with it: build it again.
            self.node = None;
            self.titlebar = None;
            gui.set_window_frame(None);
            self.rebuild(gui);
        } else if self.node.is_some() {
            gui.modify_style(self.content, |style| style.grow = true);
        }
        true
    }
    /// Builds the frame again around the content, for whether it is decorated and the app actions.
    fn rebuild(&mut self, gui: &mut Gui) {
        if let Some(node) = self.node.take() {
            // The content is the top of the tree again before it leaves the frame, so that it stays shown.
            gui.set_window_frame(None);
            gui.remove_child(node, self.content);
            gui.modify_style(self.content, |style| style.grow = self.content_grew);
            gui.delete(node);
            self.titlebar = None;
        }
        if !self.decorated && self.actions.is_empty() {
            return;
        }
        let top = if self.decorated {
            let titlebar = TitleBar::builder(&self.title).build(gui);
            titlebar.set_actions(gui, &self.actions);
            self.titlebar = Some(titlebar);
            NodeId::from(titlebar)
        } else {
            // Along the top, where the title bar would have them, at its start, padded from the window's edges as the
            // content is.
            let node = ActionBar::node_builder().metric_style(MetricStyle::new().gap(MetricRole::SPACING_RELATED));
            let items: Vec<ActionBarItem> = self.actions.iter().copied().map(ActionBarItem::from).collect();
            ActionBar::build_kind(gui, node, ActionBarKind::App, &items).into()
        };
        gui.modify_style(self.content, |style| style.grow = true);
        let mut node = NodeBuilder::new().modify_style(|style| style.direction = Direction::Column);
        if self.decorated {
            // The frame is the window's border, padded by `window.padding`; the title bar extends over the padding.
            node = node.surface(SurfaceRole::WINDOW);
        } else {
            // The window pads the app action bar and the content, and they are as far apart.
            node = node.metric_style(MetricStyle::new().gap(MetricRole::WINDOW_PADDING));
        }
        let node = node.child(top).child(self.content).build(gui);
        gui.set_window_frame(Some(node));
        self.node = Some(node);
        self.show_active(gui);
    }
}
