//! What [`run_app`](crate::run_app) runs: the app, its window, and the event loop that drives them.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use frit::{
    CursorIcon, DragData, DragKind, EventExecutor, FileDialogId, Gui, HostCapabilities, HostRequest, InputEvent,
    InputPurpose, KeyInput, KeyboardEvent as _, Limit, NodeId, PhysicalPoint, PhysicalRect, PhysicalSizeLimit,
    TextInput, Themes, Variant, WindowFrame, render::GuiResources,
};
use frit_app::{App, AppContext, Backend, Capabilities, MessageSender, TimerFn, TimerId, WindowId, WindowOptions};
use frit_wgpu::TargetSize;
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy},
    keyboard::ModifiersState,
    window::{ImePurpose, Window, WindowAttributes},
};

use crate::{SystemClipboard, input_events, surface::Surface, winit_cursor};

/// The variant of a winit theme.
fn variant(theme: winit::window::Theme) -> Variant {
    match theme {
        winit::window::Theme::Light => Variant::Light,
        winit::window::Theme::Dark => Variant::Dark,
    }
}

/// The system's light or dark preference for `window`, or light if the platform doesn't say.
fn system_variant(window: &Window) -> Variant {
    window.theme().map_or(Variant::Light, variant)
}

/// The winit attributes of a window opened with `options`.
fn window_attributes(options: &WindowOptions) -> WindowAttributes {
    let logical = |size: frit::LogicalSize| LogicalSize::new(size.width.max(1) as u32, size.height.max(1) as u32);
    let mut attributes = Window::default_attributes()
        .with_title(options.title.clone())
        .with_resizable(options.resizable);
    if let Some(size) = options.size {
        attributes = attributes.with_inner_size(logical(size));
    }
    if let Some(size) = options.min_size {
        attributes = attributes.with_min_inner_size(logical(size));
    }
    attributes = attributes.with_maximized(options.maximized);
    #[cfg(any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    if let Some(app_id) = &options.app_id {
        use winit::platform::{wayland::WindowAttributesExtWayland, x11::WindowAttributesExtX11};
        attributes = WindowAttributesExtWayland::with_name(attributes, app_id, "");
        attributes = WindowAttributesExtX11::with_name(attributes, app_id, "");
    }
    attributes
}

/// The size, in physical pixels, that `gui`'s tree takes at its scale when nothing limits it: the size of a window
/// fitted to its content. Rounded to whole logical pixels, which is what windows are sized in.
fn fitted_size(gui: &mut Gui, scale: f64) -> PhysicalSize<u32> {
    let measured = gui.measure_root(PhysicalSizeLimit::new(Limit::Unbounded, Limit::Unbounded));
    let logical = |physical: i32| (physical as f64 / scale).ceil().max(1.0);
    LogicalSize::new(logical(measured.width), logical(measured.height)).to_physical(scale)
}

/// Asks for `window`'s size to be `size`, which a window that can't be resized keeps: it becomes the minimum and the
/// maximum, which winit doesn't change when it is resized. Returns the new size if the window took it at once.
fn request_size(window: &Window, size: PhysicalSize<u32>) -> Option<PhysicalSize<u32>> {
    if !window.is_resizable() {
        window.set_min_inner_size(Some(size));
        window.set_max_inner_size(Some(size));
    }
    window.request_inner_size(size)
}

/// The activation token the program was started with (the desktop's launcher, or another app, gives one so that the
/// window may take the focus), removed from the environment so that programs this one starts don't use it.
#[cfg(any(
    target_os = "linux",
    target_os = "dragonfly",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd"
))]
fn with_activation_token(event_loop: &ActiveEventLoop, attributes: WindowAttributes) -> WindowAttributes {
    use winit::platform::startup_notify::{
        EventLoopExtStartupNotify, WindowAttributesExtStartupNotify, reset_activation_token_env,
    };
    match event_loop.read_token_from_env() {
        Some(token) => {
            reset_activation_token_env();
            attributes.with_activation_token(token)
        }
        None => attributes,
    }
}
#[cfg(not(any(
    target_os = "linux",
    target_os = "dragonfly",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd"
)))]
fn with_activation_token(_: &ActiveEventLoop, attributes: WindowAttributes) -> WindowAttributes {
    attributes
}

/// What the event loop's user events carry: AccessKit's events, the app's messages, and what the user chose in a file
/// dialog.
pub(crate) enum UserEvent<M> {
    AccessKit(accesskit_winit::Event),
    App(M),
    FileDialog(FileDialogId, Vec<std::path::PathBuf>),
}

impl<M> From<accesskit_winit::Event> for UserEvent<M> {
    fn from(event: accesskit_winit::Event) -> Self {
        UserEvent::AccessKit(event)
    }
}

/// A window that shows a GUI.
///
/// The fields are in drop order: the program may crash on exit if the window is dropped before its surface.
struct AppWindow {
    id: WindowId,
    gui: Gui,
    resources: GuiResources,
    surface: Surface<Window>,
    accessibility: accesskit_winit::Adapter,
    window: Arc<Window>,
    cursor: CursorIcon,
    /// The text input last given to the platform's input method, while it is enabled.
    ime: Option<TextInput>,
    /// The size the window was last fitted to its content, if it was opened without a size. While the window still
    /// has that size, it is fitted again when its GUI changes size, and when the scale changes, since text doesn't
    /// scale exactly.
    fitted: Option<PhysicalSize<u32>>,
    /// What is around the app's content: the app action bar, along the top, while the app has app actions.
    frame: WindowFrame,
}

impl AppWindow {
    /// Creates the window, connects it to AccessKit and the GPU, and builds its GUI.
    fn new<M: Send + 'static>(
        event_loop: &ActiveEventLoop,
        options: &WindowOptions,
        proxy: EventLoopProxy<UserEvent<M>>,
        themes: &Themes,
        id: WindowId,
        build: Box<dyn FnOnce(&mut Gui) -> NodeId + '_>,
    ) -> Self {
        // AccessKit must be connected to the window before it is first shown, and a window without a size is fitted
        // to its GUI before then too.
        let attributes = with_activation_token(event_loop, window_attributes(options).with_visible(false));
        let window = Arc::new(event_loop.create_window(attributes).unwrap());
        let accessibility = accesskit_winit::Adapter::with_event_loop_proxy(event_loop, &window, proxy);

        let mut gui = Gui::new(themes.get(system_variant(&window)).clone());
        gui.set_roles(themes.roles())
            .expect("`Themes::with_roles` checked that every theme has the roles");
        gui.set_scale_factor(window.scale_factor() as f32);
        gui.set_clipboard(Box::new(SystemClipboard::new()));
        gui.set_host_capabilities(HostCapabilities {
            file_dialogs: true,
            ..Default::default()
        });
        // Until the platform says that it has the focus.
        gui.set_window_active(window.has_focus());
        let root = build(&mut gui);
        gui.set_root(root);
        let frame = WindowFrame::new(&mut gui, &options.title);
        // A window that can't be resized keeps the size it is fitted to.
        let fitted = options
            .size
            .is_none()
            .then(|| fitted_size(&mut gui, window.scale_factor()));
        let requested = fitted.and_then(|fitted| request_size(&window, fitted));
        window.set_visible(true);
        // Some platforms resize the window later, and say so with `Resized`.
        let size = requested.unwrap_or_else(|| window.inner_size());
        let size = TargetSize::new(size.width, size.height);
        let surface = Surface::new(Box::new(event_loop.owned_display_handle()), window.clone(), size);
        let resources = GuiResources::new(surface.gpu(), surface.surface_format());
        let mut app_window = AppWindow {
            id,
            gui,
            resources,
            surface,
            accessibility,
            window,
            cursor: CursorIcon::Default,
            ime: None,
            fitted,
            frame,
        };
        // Some platforms never send an initial `Resized` (X11 without a window manager, for example), so the initial
        // size is applied here.
        app_window.resize(size);
        app_window.window.request_redraw();
        app_window
    }
    fn resize(&mut self, size: TargetSize) {
        self.surface.resize(size);
        self.gui
            .set_root_area(PhysicalRect::new(PhysicalPoint::origin(), size.to_i32().cast_unit()));
        self.resources.resize(size);
    }
    /// Fits the window to its GUI again if the GUI changed while the window still has the size it was fitted to.
    fn refit(&mut self) {
        let Some(fitted) = self.fitted else {
            return;
        };
        if !self.gui.needs_layout() || self.window.inner_size() != fitted {
            return;
        }
        let size = fitted_size(&mut self.gui, self.window.scale_factor());
        if size == fitted {
            return;
        }
        self.fitted = Some(size);
        // Some platforms resize the window later, and say so with `Resized`.
        if let Some(size) = request_size(&self.window, size) {
            self.resize(TargetSize::new(size.width, size.height));
        }
    }
    /// After the GUI may have changed, shows its app actions, fits the window to it, applies the cursor and the input
    /// method, and asks for a frame if it needs one.
    fn update(&mut self) {
        self.frame.update(&mut self.gui);
        self.refit();
        if self.gui.cursor() != self.cursor {
            self.cursor = self.gui.cursor();
            self.window.set_cursor(winit_cursor(self.cursor));
        }
        self.update_ime();
        if self.gui.needs_redraw() {
            self.window.request_redraw();
        }
    }
    /// Enables the platform's input method while a text field has the focus, and tells it where the caret is and
    /// whether a password is typed.
    fn update_ime(&mut self) {
        let input = self.gui.text_input();
        if input == self.ime {
            return;
        }
        match input {
            Some(TextInput { area, purpose }) => {
                // The purpose first, so that an input method enabled for a password starts in that mode.
                if self.ime.map(|ime| ime.purpose) != Some(purpose) {
                    self.window.set_ime_purpose(match purpose {
                        InputPurpose::Normal => ImePurpose::Normal,
                        InputPurpose::Password => ImePurpose::Password,
                    });
                }
                if self.ime.is_none() {
                    self.window.set_ime_allowed(true);
                }
                self.window.set_ime_cursor_area(
                    PhysicalPosition::new(area.min_x(), area.min_y()),
                    PhysicalSize::new(area.width().max(1) as u32, area.height().max(1) as u32),
                );
            }
            None => self.window.set_ime_allowed(false),
        }
        self.ime = input;
    }
    /// Draws a frame and presents it, then gives assistive technology the new tree.
    fn render(&mut self) {
        self.gui.prepare(self.surface.gpu(), &mut self.resources);
        let (gui, resources, window) = (&self.gui, &self.resources, &self.window);
        let presented = self.surface.present(
            gui.background_color(),
            |pass| gui.render(resources, pass),
            || window.pre_present_notify(),
        );
        if !presented {
            self.window.request_redraw();
            return;
        }
        // Layout may have moved the caret.
        self.update_ime();
        let gui = &self.gui;
        self.accessibility.update_if_active(|| gui.accessibility_tree());
    }
}

/// The state the app's callbacks change through their [`AppContext`]: everything but the app.
struct Shared<A: App> {
    themes: Themes,
    proxy: EventLoopProxy<UserEvent<A::Message>>,
    /// The app's window. This backend has at most one.
    window: Option<AppWindow>,
    /// The number of the next window's id.
    next_id: u64,
    /// The app's pending timers, by number.
    timers: BTreeMap<u64, AppTimer<A>>,
    next_timer: u64,
    exit: bool,
}

/// One of the app's timers.
struct AppTimer<A: App> {
    /// When it is due next.
    due: Instant,
    /// Its callback, which is taken out while it runs.
    callback: Option<TimerFn<A>>,
}

impl<A: App> Shared<A> {
    /// When the next of the app's timers is due, if any is pending.
    fn next_timer(&self) -> Option<Instant> {
        self.timers.values().map(|timer| timer.due).min()
    }
}

/// The backend the app's callbacks see: the shared state, and the event loop to open windows on.
struct Context<'a, A: App> {
    event_loop: &'a ActiveEventLoop,
    shared: &'a mut Shared<A>,
}

impl<A: App> Backend<A> for Context<'_, A> {
    fn open_window(
        &mut self,
        options: &WindowOptions,
        build: Box<dyn FnOnce(&mut Gui) -> NodeId + '_>,
    ) -> Option<WindowId> {
        if self.shared.window.is_some() {
            return None;
        }
        let id = WindowId::from_raw(self.shared.next_id);
        self.shared.next_id += 1;
        let shared = &mut *self.shared;
        let window = AppWindow::new(
            self.event_loop,
            options,
            shared.proxy.clone(),
            &shared.themes,
            id,
            build,
        );
        shared.window = Some(window);
        Some(id)
    }
    fn close_window(&mut self, window: WindowId) {
        if self.shared.window.as_ref().is_some_and(|open| open.id == window) {
            self.shared.window = None;
        }
    }
    fn windows(&self) -> Vec<WindowId> {
        self.shared.window.iter().map(|window| window.id).collect()
    }
    fn gui(&mut self, window: WindowId) -> Option<&mut Gui> {
        self.shared
            .window
            .as_mut()
            .filter(|open| open.id == window)
            .map(|open| &mut open.gui)
    }
    fn set_title(&mut self, window: WindowId, title: &str) {
        if let Some(open) = self.shared.window.as_ref().filter(|open| open.id == window) {
            open.window.set_title(title);
        }
    }
    fn set_maximized(&mut self, window: WindowId, maximized: bool) {
        if let Some(open) = self.shared.window.as_ref().filter(|open| open.id == window) {
            open.window.set_maximized(maximized);
        }
    }
    fn set_fullscreen(&mut self, window: WindowId, fullscreen: bool) {
        if let Some(open) = self.shared.window.as_ref().filter(|open| open.id == window) {
            open.window
                .set_fullscreen(fullscreen.then_some(winit::window::Fullscreen::Borderless(None)));
        }
    }
    fn sender(&self) -> MessageSender<A::Message> {
        let proxy = Mutex::new(self.shared.proxy.clone());
        MessageSender::new(move |message| {
            let proxy = proxy.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            proxy
                .send_event(UserEvent::App(message))
                .map_err(|closed| match closed.0 {
                    UserEvent::App(message) => message,
                    UserEvent::AccessKit(_) | UserEvent::FileDialog(..) => {
                        unreachable!("only the app's message was sent")
                    }
                })
        })
    }
    fn add_timer(&mut self, delay: Duration, callback: TimerFn<A>) -> TimerId {
        let number = self.shared.next_timer;
        self.shared.next_timer += 1;
        let timer = AppTimer {
            due: Instant::now() + delay,
            callback: Some(callback),
        };
        self.shared.timers.insert(number, timer);
        TimerId::from_raw(number)
    }
    fn cancel_timer(&mut self, timer: TimerId) -> bool {
        self.shared.timers.remove(&timer.into_raw()).is_some()
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }
    fn exit(&mut self) {
        self.shared.exit = true;
    }
}

/// The event loop's handler: it starts the app when the event loop starts, and passes it and its window the events.
pub(crate) struct Runner<A: App> {
    app: A,
    shared: Shared<A>,
    started: bool,
    modifiers: ModifiersState,
    /// The files dropped on the window since the event loop last waited: winit reports each file of a drop on its
    /// own, and they are dropped together once the loop is about to wait.
    dropped_files: Vec<PathBuf>,
}

impl<A: App> Runner<A> {
    pub fn new(themes: Themes, proxy: EventLoopProxy<UserEvent<A::Message>>, app: A) -> Self {
        Runner {
            app,
            shared: Shared {
                themes,
                proxy,
                window: None,
                next_id: 1,
                timers: BTreeMap::new(),
                next_timer: 0,
                exit: false,
            },
            started: false,
            modifiers: ModifiersState::empty(),
            dropped_files: Vec::new(),
        }
    }
    /// Calls the app back with a context, then applies what it changed: redraws the window if its GUI needs it, and
    /// exits if the app asked to or has no window left.
    fn call(&mut self, event_loop: &ActiveEventLoop, f: impl FnOnce(&mut A, &mut AppContext<A>)) {
        let mut context = Context {
            event_loop,
            shared: &mut self.shared,
        };
        f(&mut self.app, &mut AppContext::new(&mut context));
        // The app may have changed its state, which the GUI shows, and what it did to the GUI outside its handlers may
        // have queued events, such as to open a popover.
        if let Some(window) = self.shared.window.as_mut() {
            window.gui.state_changed();
            if window.gui.has_queued_events() {
                self.app.execute(EventExecutor::new(), &mut window.gui);
            }
        }
        self.update(event_loop);
    }
    /// Calls the app's timers that are due at `now`, each once, in the order they were added.
    fn run_timers(&mut self, event_loop: &ActiveEventLoop, now: Instant) {
        let due: Vec<u64> = (self.shared.timers.iter())
            .filter(|(_, timer)| timer.due <= now)
            .map(|(number, _)| *number)
            .collect();
        for number in due {
            // An earlier timer's callback may have cancelled it.
            let Some(mut callback) = self
                .shared
                .timers
                .get_mut(&number)
                .and_then(|timer| timer.callback.take())
            else {
                continue;
            };
            let mut next = None;
            self.call(event_loop, |app, context| next = callback(app, context));
            // Cancelled from its callback, the timer was forgotten already.
            match (next, self.shared.timers.get_mut(&number)) {
                (Some(next), Some(timer)) => {
                    timer.due = Instant::now() + next;
                    timer.callback = Some(callback);
                }
                _ => {
                    self.shared.timers.remove(&number);
                }
            }
        }
    }
    /// Runs the events that input in the window raised, then applies what they changed, as [`call`](Self::call) does.
    fn execute(&mut self, event_loop: &ActiveEventLoop, executor: EventExecutor) {
        if let Some(window) = self.shared.window.as_mut() {
            self.app.execute(executor, &mut window.gui);
        }
        self.update(event_loop);
    }
    fn update(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(window) = self.shared.window.as_mut() {
            // The window has winit's decorations and no popup surfaces, dialog windows or drags of its own, so file
            // dialogs are all it is asked for.
            for request in window.gui.take_host_requests() {
                if let HostRequest::FileDialog(request) = request {
                    crate::file_dialog::show(&window.window, request, self.shared.proxy.clone());
                }
            }
            window.update();
        }
        let exit_requested = self
            .shared
            .window
            .as_ref()
            .is_some_and(|window| window.gui.exit_requested());
        if self.shared.exit || exit_requested || self.shared.window.is_none() {
            self.shared.window = None;
            event_loop.exit();
        }
    }
}

impl<A: App> ApplicationHandler<UserEvent<A::Message>> for Runner<A> {
    /// Calls the app's timers and the widget timers that are due, and waits for the next one, or for input.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if !self.dropped_files.is_empty()
            && let Some(window) = self.shared.window.as_mut()
        {
            let files = std::mem::take(&mut self.dropped_files);
            // A platform that reports no hover before the drop still drops on the window's target.
            if !window.gui.is_dragging() {
                window.gui.drag_enter([DragKind::Files]);
                window.gui.drag_anywhere();
            }
            let executor = window.gui.drag_drop(DragData::new().with_files(files));
            self.execute(event_loop, executor);
        }
        let now = Instant::now();
        self.run_timers(event_loop, now);
        if let Some(window) = self.shared.window.as_mut()
            && window.gui.next_timer().is_some_and(|at| at <= now)
        {
            let executor = window.gui.handle_timers(now);
            self.execute(event_loop, executor);
        }
        let widgets = self.shared.window.as_ref().and_then(|window| window.gui.next_timer());
        let next = [widgets, self.shared.next_timer()].into_iter().flatten().min();
        event_loop.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if !self.started {
            self.started = true;
            self.call(event_loop, |app, context| app.start(context));
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent<A::Message>) {
        match event {
            UserEvent::App(message) => self.call(event_loop, |app, context| app.message(context, message)),
            UserEvent::FileDialog(id, paths) => {
                if let Some(window) = self.shared.window.as_mut() {
                    let executor = window.gui.respond_to_file_dialog(id, paths);
                    self.execute(event_loop, executor);
                }
            }
            UserEvent::AccessKit(event) => {
                let Some(window) = self.shared.window.as_mut() else {
                    return;
                };
                match event.window_event {
                    accesskit_winit::WindowEvent::InitialTreeRequested => {
                        let gui = &window.gui;
                        window.accessibility.update_if_active(|| gui.accessibility_tree());
                    }
                    accesskit_winit::WindowEvent::ActionRequested(request) => {
                        let executor = window.gui.handle_accessibility_action(&request);
                        self.execute(event_loop, executor);
                    }
                    accesskit_winit::WindowEvent::AccessibilityDeactivated => {}
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: winit::window::WindowId, event: WindowEvent) {
        let Some(window) = self.shared.window.as_mut() else {
            return;
        };
        window.accessibility.process_event(&window.window, &event);
        let id = window.id;
        match &event {
            WindowEvent::CloseRequested => self.call(event_loop, |app, context| app.close_requested(context, id)),
            WindowEvent::Resized(size) => {
                window.resize(TargetSize::new(size.width, size.height));
                window.window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged {
                scale_factor,
                inner_size_writer,
            } => {
                window.gui.set_scale_factor(*scale_factor as f32);
                // A window still at the size it was fitted to is fitted again; winit keeps the logical size of others.
                if window.fitted.is_some_and(|fitted| fitted == window.window.inner_size()) {
                    let fitted = fitted_size(&mut window.gui, *scale_factor);
                    if inner_size_writer.clone().request_inner_size(fitted).is_ok() {
                        window.fitted = Some(fitted);
                    }
                }
                window.window.request_redraw();
            }
            WindowEvent::ThemeChanged(theme) => {
                let theme = self.shared.themes.get(variant(*theme)).clone();
                // `Themes::with_roles` checked every theme, so this doesn't fail. If it did, the current theme stays.
                if let Err(error) = window.gui.set_theme(theme) {
                    log::error!("{error}");
                }
                window.window.request_redraw();
            }
            WindowEvent::RedrawRequested => window.render(),
            // winit says only that files are over the window, not where, so the window's one target for files takes
            // them (`Gui::drag_anywhere`). It reports no drags of text, and none at all on Wayland.
            WindowEvent::HoveredFile(_) => {
                if !window.gui.is_dragging() {
                    window.gui.drag_enter([DragKind::Files]);
                    window.gui.drag_anywhere();
                    window.update();
                }
            }
            WindowEvent::HoveredFileCancelled => {
                window.gui.drag_leave();
                window.update();
            }
            WindowEvent::DroppedFile(path) => self.dropped_files.push(path.clone()),
            // winit doesn't say when the clipboard changes, which other apps do while they have the focus.
            WindowEvent::Focused(focused) => {
                window.gui.set_window_active(*focused);
                if *focused {
                    window.gui.clipboard_changed();
                }
                window.update();
            }
            _ => {
                // Kept for the key events that follow, and passed on to the GUI for the pointer events.
                if let WindowEvent::ModifiersChanged(modifiers) = &event {
                    self.modifiers = modifiers.state();
                }
                for input in input_events(&event, self.modifiers) {
                    let Some(window) = self.shared.window.as_mut() else {
                        return;
                    };
                    let (executor, unhandled) = window.gui.handle_input(input);
                    self.execute(event_loop, executor);
                    // Keys no widget used go to the app.
                    if let Some(InputEvent::Keyboard(keyboard)) = unhandled
                        && let Some(key) = keyboard.key()
                    {
                        let key = KeyInput {
                            key,
                            modifiers: keyboard.modifiers(),
                            pressed: keyboard.is_pressed(),
                            repeat: keyboard.is_repeat(),
                        };
                        self.call(event_loop, |app, context| app.unhandled_key(context, id, key));
                    }
                }
            }
        }
    }
}
