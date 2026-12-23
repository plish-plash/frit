//! The backend's state, the event loop, and how input and Wayland events reach the GUIs and the app.

use std::{
    any::Any,
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::Mutex,
    time::{Duration, Instant},
};

use accesskit::ActionRequest;
use calloop::{
    EventLoop, LoopHandle, RegistrationToken,
    channel::{self, Event},
    timer::{TimeoutAction, Timer},
};
use frit::{
    Bitmap, DialogId, DialogRequest, DialogResponse, EventExecutor, FileDialogId, FileDialogRequest, Gui,
    HostCapabilities, HostRequest, IconProvider, InputPurpose, KeyInput, Limit, NodeId, PhysicalSizeLimit, PopupEvent,
    PopupPlacement, PopupSide, Themes, Variant, WindowRequest,
};
use frit_app::{App, AppContext, Backend, Capabilities, MessageSender, TimerFn, TimerId, WindowId, WindowOptions};
use smithay_client_toolkit::{
    activation::{ActivationState, RequestData},
    compositor::{CompositorState, FrameCallbackData},
    data_device_manager::DataDeviceManagerState,
    output::{OutputInfo, OutputState},
    primary_selection::PrimarySelectionManagerState,
    reexports::calloop_wayland_source::WaylandSource,
    registry::RegistryState,
    seat::{
        SeatState,
        pointer::{self, ThemedPointer},
    },
    session_lock::{SessionLock, SessionLockState},
    shell::{
        WaylandSurface,
        wlr_layer::{Anchor, KeyboardInteractivity, LayerShell},
        xdg::{XdgPositioner, XdgShell, XdgSurface, popup::Popup, window::WindowDecorations},
    },
    shm::{Shm, slot::SlotPool},
};
use wayland_client::{
    Connection, Proxy, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_keyboard::WlKeyboard, wl_output::WlOutput, wl_seat::WlSeat, wl_shm, wl_surface::WlSurface},
};
use wayland_protocols::{
    wp::text_input::zv3::client::zwp_text_input_v3::{self, ContentHint, ContentPurpose, ZwpTextInputV3},
    xdg::shell::client::{
        xdg_positioner::{Anchor as PopupAnchorEdge, ConstraintAdjustment, Gravity},
        xdg_toplevel::ResizeEdge,
    },
};

use crate::{
    ExclusiveZone, LayerOptions, LockState,
    clipboard::{Selections, SharedSelections, WaylandClipboard},
    gpu::GpuContext,
    input::{self, InputEvent, MouseButtonEvent},
    protocols::{ExportData, NoEvents, Protocols, SurfaceScale},
    window::{AppWindow, PopupSurface, Role},
};

/// Events for the UI thread from the backend's other threads.
pub(crate) enum Internal {
    /// Assistive technology wants a window's whole tree.
    InitialTree(WindowId),
    /// Assistive technology asks for an action in a window.
    Action(WindowId, ActionRequest),
    /// The desktop's light or dark preference changed.
    Variant(Variant),
    /// The desktop's icon theme changed: its name, or `None` for no icon theme.
    IconTheme(Option<String>),
    /// What the user chose in a window's file dialog: nothing if they cancelled.
    FileDialog(WindowId, FileDialogId, Vec<std::path::PathBuf>),
}

/// The icons of the desktop's icon theme `name`, or `None` without one, or if it isn't installed.
fn system_icons(name: Option<&str>) -> Option<Rc<dyn IconProvider>> {
    let icons = crate::icon_theme::SystemIcons::new(name?)?;
    Some(Rc::new(icons))
}

/// What a [`ShellApp`](crate::ShellApp) adds to an [`App`]: the callbacks for outputs, closed shell surfaces and the
/// session lock, and whether the app stays without windows. A plain `App` has none of them.
pub(crate) struct Hooks<A: App> {
    pub output_added: fn(&mut A, &mut AppContext<A>, &WlOutput),
    pub output_removed: fn(&mut A, &mut AppContext<A>, &WlOutput),
    pub surface_closed: fn(&mut A, &mut AppContext<A>, WindowId),
    pub lock_changed: fn(&mut A, &mut AppContext<A>, LockState),
    /// Whether the app exits when its last window closes.
    pub exit_without_windows: bool,
}

impl<A: App> Hooks<A> {
    pub fn plain() -> Self {
        Hooks {
            output_added: |_, _, _| {},
            output_removed: |_, _, _| {},
            surface_closed: |_, _, _| {},
            lock_changed: |_, _, _| {},
            exit_without_windows: true,
        }
    }
}

/// A callback that gets the app, a context, and a result that came later.
type Callback<A, T> = Box<dyn FnOnce(&mut A, &mut AppContext<A>, T)>;

/// The text input object (`zwp_text_input_v3`), and the input method's changes until it says they are done.
pub(crate) struct TextInputState {
    input: ZwpTextInputV3,
    /// The surface that has text input focus.
    surface: Option<WlSurface>,
    preedit: Option<(String, i32, i32)>,
    commit: Option<String>,
    /// Whether the GUI shows a preedit, which must be cleared if the input method ends it.
    showing_preedit: bool,
}

impl Drop for TextInputState {
    fn drop(&mut self) {
        self.input.destroy();
    }
}

/// The frit-wayland backend: everything an app's callbacks can reach through its
/// [`AppContext`](frit_app::AppContext), and what the backend adds, which they reach with
/// [`WaylandExt::wayland`](crate::WaylandExt::wayland): shell surfaces, outputs, timers, activation tokens and
/// `xdg-foreign`.
pub struct Wayland<A: App> {
    pub(crate) conn: Connection,
    pub(crate) qh: QueueHandle<Runtime<A>>,
    loop_handle: LoopHandle<'static, Runtime<A>>,
    pub(crate) registry: RegistryState,
    pub(crate) seats: SeatState,
    pub(crate) outputs: OutputState,
    compositor: CompositorState,
    xdg_shell: XdgShell,
    pub(crate) shm: Shm,
    layer_shell: Option<LayerShell>,
    lock_state: SessionLockState,
    pub(crate) lock: Option<SessionLock>,
    pub(crate) activation: Option<ActivationState>,
    pub(crate) protocols: Protocols,
    pub(crate) gpu: GpuContext,
    themes: Themes,
    pub(crate) variant: Variant,
    /// The icons of the desktop's icon theme, which every GUI draws before its theme's: `None` if the desktop has no
    /// icon theme, or it isn't installed.
    icons: Option<Rc<dyn IconProvider>>,
    /// The name of the desktop's icon theme, whether or not it is installed, to load it again.
    icon_theme: Option<String>,
    /// The open windows, in the order they opened.
    pub(crate) windows: Vec<AppWindow>,
    next_id: u64,
    sender: MessageSender<A::Message>,
    internal: channel::Sender<Internal>,
    pub(crate) selections: SharedSelections<A>,
    pub(crate) keyboard: Option<WlKeyboard>,
    pub(crate) pointer: Option<ThemedPointer>,
    pub(crate) text_input: Option<TextInputState>,
    /// The seat input comes from, and the serial of its latest key or button press, which activation tokens, popup
    /// grabs and selections cite.
    pub(crate) seat: Option<WlSeat>,
    pub(crate) last_serial: Option<u32>,
    pub(crate) keyboard_focus: Option<WindowId>,
    /// The window the pointer is over, and the popup if it is over one of the window's popups.
    pub(crate) pointer_focus: Option<(WindowId, Option<NodeId>)>,
    /// The drag over one of the windows, if any.
    pub(crate) drag_over: Option<crate::drag::DragOver>,
    /// The cursor last set, while the pointer is over a window.
    pub(crate) cursor: Option<pointer::CursorIcon>,
    /// The window whose resize border the pointer is on, and the edge it grabs there.
    pub(crate) pointer_edge: Option<(WindowId, ResizeEdge)>,
    pub(crate) modifiers: frit::Modifiers,
    /// The token the app was started with (`XDG_ACTIVATION_TOKEN`), which its first window is activated with.
    activation_token: Option<String>,
    pub(crate) token_callbacks: HashMap<u64, Callback<A, Option<String>>>,
    next_token_request: u64,
    /// The app's pending timers, by number, with their sources in the event loop.
    timers: HashMap<u64, RegistrationToken>,
    next_timer: u64,
    /// The timer whose callback is running. Cancelling it only forgets it, and it stops when its callback returns: its
    /// source can't be removed while it is dispatching.
    running_timer: Option<u64>,
    pub(crate) export_callbacks: Vec<(WindowId, Callback<A, Option<String>>)>,
    icon_pool: Option<SlotPool>,
    next_reposition: u32,
    pub(crate) exit: bool,
}

/// The app and the backend: what calloop and Wayland dispatch events to.
pub(crate) struct Runtime<A: App> {
    pub(crate) app: A,
    pub(crate) state: Wayland<A>,
    pub(crate) hooks: Hooks<A>,
    pub(crate) started: bool,
    /// The outputs the app was told about.
    announced_outputs: Vec<WlOutput>,
}

/// Connects to the compositor and runs `app` until it exits.
pub(crate) fn run<A: App>(themes: Themes, app: A, hooks: Hooks<A>) {
    frit_app::install_logger();
    let themes = frit_app::theme_override(themes);
    let activation_token = std::env::var("XDG_ACTIVATION_TOKEN").ok();
    if activation_token.is_some() {
        // SAFETY: the app is starting, before the backend starts any thread. The token is for this process only, so
        // that the programs it starts don't use it.
        unsafe { std::env::remove_var("XDG_ACTIVATION_TOKEN") };
    }
    let conn = Connection::connect_to_env().expect("not running under a Wayland compositor");
    let (globals, mut event_queue) =
        registry_queue_init::<Runtime<A>>(&conn).expect("failed to read the Wayland registry");
    let qh = event_queue.handle();
    let mut event_loop: EventLoop<'static, Runtime<A>> = EventLoop::try_new().expect("failed to create the event loop");
    let loop_handle = event_loop.handle();

    let (sender, messages) = channel::channel();
    loop_handle
        .insert_source(messages, |event, _, runtime: &mut Runtime<A>| {
            if let Event::Msg(message) = event {
                runtime.call(|app, context| app.message(context, message));
            }
        })
        .expect("failed to add the message channel");
    let (internal, internal_events) = channel::channel();
    loop_handle
        .insert_source(internal_events, |event, _, runtime: &mut Runtime<A>| {
            if let Event::Msg(event) = event {
                runtime.internal(event);
            }
        })
        .expect("failed to add the internal channel");
    let settings = crate::portal::follow_settings(internal.clone());

    let sender = Mutex::new(sender);
    let selections = Rc::new(RefCell::new(Selections::new(
        &conn,
        &qh,
        DataDeviceManagerState::bind(&globals, &qh).ok(),
        PrimarySelectionManagerState::bind(&globals, &qh).ok(),
    )));
    let state = Wayland {
        conn: conn.clone(),
        qh: qh.clone(),
        loop_handle: loop_handle.clone(),
        registry: RegistryState::new(&globals),
        seats: SeatState::new(&globals, &qh),
        outputs: OutputState::new(&globals, &qh),
        compositor: CompositorState::bind(&globals, &qh).expect("the compositor lacks wl_compositor"),
        xdg_shell: XdgShell::bind(&globals, &qh).expect("the compositor lacks xdg_wm_base"),
        shm: Shm::bind(&globals, &qh).expect("the compositor lacks wl_shm"),
        layer_shell: LayerShell::bind(&globals, &qh).ok(),
        lock_state: SessionLockState::new(&globals, &qh),
        lock: None,
        activation: ActivationState::bind(&globals, &qh).ok(),
        protocols: Protocols::bind(&globals, &qh),
        gpu: GpuContext::new(&conn),
        themes,
        variant: settings.variant,
        icons: system_icons(settings.icon_theme.as_deref()),
        icon_theme: settings.icon_theme,
        windows: Vec::new(),
        next_id: 1,
        sender: MessageSender::new(move |message| {
            let sender = sender.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            sender.send(message).map_err(|error| error.0)
        }),
        internal,
        selections,
        keyboard: None,
        pointer: None,
        text_input: None,
        seat: None,
        last_serial: None,
        keyboard_focus: None,
        pointer_focus: None,
        drag_over: None,
        cursor: None,
        pointer_edge: None,
        modifiers: frit::Modifiers::NONE,
        activation_token,
        token_callbacks: HashMap::new(),
        next_token_request: 0,
        timers: HashMap::new(),
        next_timer: 0,
        running_timer: None,
        export_callbacks: Vec::new(),
        icon_pool: None,
        next_reposition: 0,
        exit: false,
    };
    let mut runtime = Runtime {
        app,
        state,
        hooks,
        started: false,
        announced_outputs: Vec::new(),
    };

    // Learn the outputs and seats before starting the app: the first roundtrip binds them, and the second gets their
    // details. They are roundtrips of the queue rather than the connection, which dispatch the events they read:
    // events read but left in the queue would wait until something else woke the loop.
    for _ in 0..2 {
        event_queue
            .roundtrip(&mut runtime)
            .expect("failed to dispatch Wayland events");
    }
    WaylandSource::new(conn.clone(), event_queue)
        .insert(loop_handle)
        .expect("failed to add the Wayland source");
    event_loop
        .dispatch(Duration::ZERO, &mut runtime)
        .expect("failed to dispatch events");

    // Outputs whose details haven't arrived yet are announced when they do, by `new_output`.
    for output in runtime.state.outputs() {
        if runtime.state.output_info(&output).is_some() {
            runtime.output_added(output);
        }
    }
    runtime.started = true;
    runtime.call(|app, context| app.start(context));

    while !runtime.state.exit {
        runtime.run_timers();
        runtime.draw_all();
        runtime.update_drag();
        // A window that wanted a frame but got none (its surface was being reconfigured) tries again soon.
        let retry = runtime
            .state
            .windows
            .iter()
            .any(|window| window.configured && !window.frame_pending && window.gui.needs_redraw());
        let retry = retry.then_some(Duration::from_millis(16));
        // Without input, the loop wakes when the next widget timer is due.
        let now = Instant::now();
        let timer = (runtime.state.windows.iter())
            .filter_map(|window| window.gui.next_timer())
            .min()
            .map(|at| at.saturating_duration_since(now));
        let timeout = match (retry, timer) {
            (Some(retry), Some(timer)) => Some(retry.min(timer)),
            (retry, timer) => retry.or(timer),
        };
        event_loop
            .dispatch(timeout, &mut runtime)
            .expect("failed to dispatch events");
        let emptied = runtime.state.selections.borrow_mut().check_emptied();
        if emptied {
            runtime.update();
        }
    }
    // The windows go before the connection is flushed, so that the compositor sees them close.
    runtime.state.windows.clear();
    let _ = conn.flush();
}

impl<A: App> Runtime<A> {
    /// Calls the app back with a context, then applies what it changed.
    pub(crate) fn call(&mut self, f: impl FnOnce(&mut A, &mut AppContext<A>)) {
        f(&mut self.app, &mut AppContext::new(&mut self.state));
        // The app may have changed its state, which the GUIs show.
        for window in &mut self.state.windows {
            window.gui.state_changed();
        }
        self.run_queued_events();
        self.update();
    }
    /// Runs the events queued outside input, such as what the app did to a GUI outside its handlers to open a popover,
    /// and has every window show the app's state after another window's handlers may have changed it.
    fn run_queued_events(&mut self) {
        /// The most rounds, so that windows whose handlers go on changing the state for each other can't stop the app.
        const ROUNDS: usize = 10;
        for _ in 0..ROUNDS {
            let windows = &mut self.state.windows;
            let handled: Vec<WindowId> = (windows.iter_mut())
                .filter_map(|window| window.gui.take_handled().then_some(window.id))
                .collect();
            for window in windows.iter_mut() {
                if handled.iter().any(|id| *id != window.id) {
                    window.gui.state_changed();
                }
            }
            if !windows.iter().any(|window| window.gui.has_queued_events()) {
                break;
            }
            for window in windows {
                if window.gui.has_queued_events() {
                    self.app.execute(EventExecutor::new(), &mut window.gui);
                }
            }
        }
    }
    /// Tells the app about `output`, unless it was told already. smithay-client-toolkit reports outputs when their
    /// details arrive, so an output whose details hadn't arrived when the app started is announced then.
    pub(crate) fn output_added(&mut self, output: WlOutput) {
        if !self.announced_outputs.contains(&output) {
            self.announced_outputs.push(output.clone());
            let added = self.hooks.output_added;
            self.call(|app, context| added(app, context, &output));
        }
    }
    pub(crate) fn output_removed(&mut self, output: WlOutput) {
        // The compositor closes the layer surfaces on it, but not a lock surface.
        if let Some(surface) = self.state.lock_surface_on(&output) {
            self.state.remove(surface);
            let closed = self.hooks.surface_closed;
            self.call(|app, context| closed(app, context, surface));
        }
        if let Some(index) = self.announced_outputs.iter().position(|announced| *announced == output) {
            self.announced_outputs.remove(index);
            let removed = self.hooks.output_removed;
            self.call(|app, context| removed(app, context, &output));
        }
    }
    /// Calls the widget timers that are due, in every window.
    fn run_timers(&mut self) {
        let now = Instant::now();
        let due: Vec<WindowId> = (self.state.windows.iter())
            .filter(|window| window.gui.next_timer().is_some_and(|at| at <= now))
            .map(|window| window.id)
            .collect();
        for id in due {
            if let Some(window) = self.state.window_mut(id) {
                let executor = window.gui.handle_timers(now);
                self.execute(id, executor);
            }
        }
    }
    /// Runs the events a window's GUI raised, then applies what they changed.
    pub(crate) fn execute(&mut self, window: WindowId, executor: EventExecutor) {
        if let Some(window) = self.state.windows.iter_mut().find(|open| open.id == window) {
            self.app.execute(executor, &mut window.gui);
        }
        self.run_queued_events();
        self.update();
    }
    /// After the app or the GUIs may have changed: tells the GUIs if the clipboard did, gives popups their surfaces,
    /// applies the cursor and the input method, and decides whether the app exits.
    pub(crate) fn update(&mut self) {
        let clipboard_changed = self.state.selections.borrow_mut().take_changed();
        if clipboard_changed {
            for window in &mut self.state.windows {
                window.gui.clipboard_changed();
            }
        }
        self.handle_host_requests();
        self.state.update_cursor();
        self.state.update_text_input();
        if self.state.windows.iter().any(|window| window.gui.exit_requested()) {
            self.state.exit = true;
        }
        if self.started && self.hooks.exit_without_windows && self.state.windows.is_empty() {
            self.state.exit = true;
        }
    }

    /// Does what the windows' GUIs asked of the backend, in the order each asked: gives popups their surfaces, does
    /// what a title bar asked of its window, opens and closes dialogs' windows, shows file dialogs and starts drags.
    fn handle_host_requests(&mut self) {
        let mut requests = Vec::new();
        for window in &mut self.state.windows {
            let id = window.id;
            requests.extend(window.gui.take_host_requests().into_iter().map(|request| (id, request)));
        }
        for (id, request) in requests {
            match request {
                HostRequest::Popup(event) => self.state.popup_event(id, event),
                HostRequest::Window(request) => self.window_request(id, request),
                HostRequest::OpenDialog(request) => self.open_dialog(id, request),
                HostRequest::DialogResponse(response) => {
                    if let Some(dialog) = self.state.window(id).and_then(|window| window.shows_dialog) {
                        self.answer_dialog(id, dialog, response);
                    }
                }
                HostRequest::FileDialog(request) => self.state.show_file_dialog(id, request),
                HostRequest::Drag(data) => self.state.start_drag(id, data),
            }
        }
    }
    /// Does what the GUI of window `id` asked of it, such as a title bar's close button.
    fn window_request(&mut self, id: WindowId, request: WindowRequest) {
        match request {
            WindowRequest::Close => self.close_requested(id),
            request => {
                if self.state.window_request(id, request) {
                    // The compositor takes the press that started the move, and its release, so the GUI is told the
                    // press ended.
                    let release = MouseButtonEvent {
                        button: input::BTN_LEFT,
                        pressed: false,
                    };
                    self.input(id, None, vec![InputEvent::MouseButton(release)]);
                }
            }
        }
    }

    /// The user asked to close a window: the app decides, unless it is a dialog's window, which closing cancels.
    pub(crate) fn close_requested(&mut self, id: WindowId) {
        match self.state.window(id).and_then(|window| window.shows_dialog) {
            Some(dialog) => self.answer_dialog(id, dialog, DialogResponse::Cancelled),
            None => self.call(|app, context| app.close_requested(context, id)),
        }
    }
    /// Opens a window for the dialog that the GUI of window `parent` showed, modal for that window.
    fn open_dialog(&mut self, parent: WindowId, request: DialogRequest) {
        let mut options = WindowOptions::new(request.dialog.title());
        options.parent = Some(parent);
        options.modal = true;
        options.resizable = false;
        options.app_id = self.state.window(parent).and_then(|window| window.app_id.clone());
        let dialog = request.dialog;
        if let Some(window) = self.state.open_window(&options, Box::new(move |gui| dialog.build(gui))) {
            let window = self.state.window_mut(window).expect("the window just opened");
            window.shows_dialog = Some((parent, request.id));
        }
    }
    /// Closes the window `id` of a dialog, and gives `response` to the window that showed it.
    fn answer_dialog(&mut self, id: WindowId, (parent, dialog): (WindowId, DialogId), response: DialogResponse) {
        self.state.remove(id);
        if let Some(window) = self.state.window_mut(parent) {
            let executor = window.gui.respond_to_dialog(dialog, response);
            self.execute(parent, executor);
        }
    }

    /// Draws every configured window whose GUI changed and isn't waiting for a frame callback.
    fn draw_all(&mut self) {
        let state = &mut self.state;
        for index in 0..state.windows.len() {
            state.windows[index].update_frame(&state.gpu);
            state.refit(index);
            let window = &mut state.windows[index];
            if !window.configured || window.frame_pending || !window.gui.needs_redraw() {
                continue;
            }
            let wl_surface = window.wl_surface().clone();
            wl_surface.frame(&state.qh, FrameCallbackData(wl_surface.clone()));
            window.frame_pending = window.draw(&mut state.gpu, &state.compositor);
        }
        // Layout may have moved popups and the caret.
        self.handle_host_requests();
        self.state.update_text_input();
    }

    fn internal(&mut self, event: Internal) {
        match event {
            Internal::InitialTree(id) => {
                if let Some(window) = self.state.window_mut(id) {
                    window.update_accessibility();
                }
            }
            Internal::Action(id, request) => {
                if let Some(window) = self.state.window_mut(id) {
                    let executor = window.gui.handle_accessibility_action(&request);
                    self.execute(id, executor);
                }
            }
            Internal::FileDialog(id, dialog, paths) => {
                if let Some(window) = self.state.window_mut(id) {
                    let executor = window.gui.respond_to_file_dialog(dialog, paths);
                    self.execute(id, executor);
                }
            }
            Internal::Variant(variant) => {
                self.state.variant = variant;
                let theme = self.state.themes.get(variant).clone();
                for window in &mut self.state.windows {
                    // `Themes::with_roles` checked every theme, so this doesn't fail. If it did, the theme stays.
                    if let Err(error) = window.gui.set_theme(theme.clone()) {
                        log::error!("{error}");
                    }
                }
            }
            Internal::IconTheme(name) => {
                self.state.icon_theme = name;
                self.state.reload_icons();
            }
        }
    }

    /// Routes input events to a window's GUI (or the popup's surface `popup` of it), runs what its widgets raised, and
    /// gives the app the keys they didn't use.
    pub(crate) fn input(&mut self, id: WindowId, popup: Option<NodeId>, events: Vec<InputEvent>) {
        for event in events {
            // A window that a modal window belongs to gets no input until it closes, except what clears its state.
            let blocked = self
                .state
                .windows
                .iter()
                .any(|window| window.parent == Some(id) && window.modal);
            if blocked && !matches!(event, InputEvent::MouseOut | InputEvent::ModifiersChanged(_)) {
                continue;
            }
            let Some(window) = self.state.window_mut(id) else {
                return;
            };
            let (executor, unhandled) = match popup {
                Some(node) => window.gui.handle_popup_input(node, event),
                None => window.gui.handle_input(event),
            };
            self.execute(id, executor);
            let dialog = self
                .state
                .window(id)
                .is_some_and(|window| window.shows_dialog.is_some());
            if let Some(InputEvent::Keyboard(keyboard)) = unhandled
                && let Some(key) = keyboard.key
                && !dialog
            {
                let key = KeyInput {
                    key,
                    modifiers: keyboard.modifiers,
                    pressed: keyboard.pressed,
                    repeat: keyboard.repeat,
                };
                self.call(|app, context| app.unhandled_key(context, id, key));
            }
        }
    }
    /// Sends events to every window, such as a change of the modifiers, which every GUI keeps.
    pub(crate) fn input_all(&mut self, event: impl Fn() -> InputEvent) {
        let ids: Vec<WindowId> = self.state.windows.iter().map(|window| window.id).collect();
        for id in ids {
            self.input(id, None, vec![event()]);
        }
    }

    /// A surface's preferred fractional scale changed.
    pub(crate) fn preferred_scale(&mut self, wl_surface: &WlSurface, scale: f64) {
        let state = &mut self.state;
        if let Some(window) = state
            .windows
            .iter_mut()
            .find(|window| window.wl_surface() == wl_surface)
            && window.scale != scale
        {
            window.set_scale(scale, &state.gpu);
        }
    }
    /// A window's `xdg-foreign` handle arrived.
    pub(crate) fn window_exported(&mut self, id: WindowId, handle: String) {
        if let Some(window) = self.state.window_mut(id) {
            window.export_handle = Some(handle.clone());
            for request in std::mem::take(&mut window.waiting_file_dialogs) {
                crate::file_chooser::show(id, request, Some(handle.clone()), self.state.internal.clone());
            }
        }
        let callbacks = std::mem::take(&mut self.state.export_callbacks);
        let (ready, waiting): (Vec<_>, Vec<_>) = callbacks.into_iter().partition(|(window, _)| *window == id);
        self.state.export_callbacks = waiting;
        for (_, then) in ready {
            let handle = handle.clone();
            self.call(|app, context| then(app, context, Some(handle)));
        }
    }

    /// An event of the text input object: focus, or the input method's text.
    pub(crate) fn text_input_event(&mut self, event: zwp_text_input_v3::Event) {
        let Some(text_input) = &mut self.state.text_input else {
            return;
        };
        match event {
            zwp_text_input_v3::Event::Enter { surface } => {
                text_input.surface = Some(surface);
                // Text input is disabled on entering a surface; enable it again if a field has the focus.
                for window in &mut self.state.windows {
                    window.ime = None;
                }
                self.state.update_text_input();
            }
            zwp_text_input_v3::Event::Leave { .. } => {
                let surface = text_input.surface.take();
                let clear = std::mem::take(&mut text_input.showing_preedit);
                if let Some((id, _)) = surface.and_then(|surface| self.state.find(&surface)) {
                    if let Some(window) = self.state.window_mut(id) {
                        window.ime = None;
                    }
                    if clear {
                        self.input(
                            id,
                            None,
                            vec![InputEvent::Preedit {
                                text: String::new(),
                                cursor: None,
                            }],
                        );
                    }
                }
            }
            zwp_text_input_v3::Event::PreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => text_input.preedit = Some((text.unwrap_or_default(), cursor_begin, cursor_end)),
            zwp_text_input_v3::Event::CommitString { text } => text_input.commit = text,
            zwp_text_input_v3::Event::Done { .. } => {
                // In the protocol's order: the old preedit goes, the committed text is inserted, and the new preedit is
                // shown.
                let mut events = Vec::new();
                if let Some(text) = text_input.commit.take() {
                    events.push(InputEvent::Text(text));
                }
                match text_input.preedit.take() {
                    Some((text, begin, end)) if !text.is_empty() => {
                        let cursor = (begin >= 0 && end >= 0).then_some((begin as usize, end as usize));
                        events.push(InputEvent::Preedit { text, cursor });
                        text_input.showing_preedit = true;
                    }
                    _ if text_input.showing_preedit => {
                        events.push(InputEvent::Preedit {
                            text: String::new(),
                            cursor: None,
                        });
                        text_input.showing_preedit = false;
                    }
                    _ => {}
                }
                if let Some((id, _)) = text_input.surface.clone().and_then(|surface| self.state.find(&surface)) {
                    self.input(id, None, events);
                }
            }
            _ => {}
        }
    }
}

impl<A: App> Wayland<A> {
    pub(crate) fn window_mut(&mut self, id: WindowId) -> Option<&mut AppWindow> {
        self.windows.iter_mut().find(|window| window.id == id)
    }
    pub(crate) fn window(&self, id: WindowId) -> Option<&AppWindow> {
        self.windows.iter().find(|window| window.id == id)
    }
    /// The window `wl_surface` belongs to, and the popup if it is a popup's.
    pub(crate) fn find(&self, wl_surface: &WlSurface) -> Option<(WindowId, Option<NodeId>)> {
        self.windows
            .iter()
            .find_map(|window| window.owns(wl_surface).map(|popup| (window.id, popup)))
    }
    pub(crate) fn loop_handle(&self) -> LoopHandle<'static, Runtime<A>> {
        self.loop_handle.clone()
    }
    pub(crate) fn create_surface(&self) -> WlSurface {
        self.compositor.create_surface(&self.qh)
    }
    fn next_window_id(&mut self) -> WindowId {
        let id = WindowId::from_raw(self.next_id);
        self.next_id += 1;
        id
    }
    /// A GUI with the current theme, the desktop's icons and the system clipboard, whose root `build` builds.
    fn new_gui(&self, build: impl FnOnce(&mut Gui) -> NodeId, popup_surfaces: bool) -> Gui {
        let mut gui = Gui::new(self.themes.get(self.variant).clone());
        gui.set_roles(self.themes.roles())
            .expect("`Themes::with_roles` checked that every theme has the roles");
        gui.set_clipboard(Box::new(WaylandClipboard(self.selections.clone())));
        gui.set_icon_provider(self.icons.clone());
        gui.set_host_capabilities(HostCapabilities {
            popup_surfaces,
            dialog_windows: true,
            file_dialogs: true,
            // The compositor runs drags, so that they can leave the window, if it has a data device.
            platform_drags: self.selections.borrow().data_manager.is_some(),
        });
        // Until the keyboard enters its surface.
        gui.set_window_active(false);
        let root = build(&mut gui);
        gui.set_root(root);
        gui
    }
    /// Adds a window with `gui` on the surface of `role`.
    fn insert(&mut self, id: WindowId, role: Role, gui: Gui, logical_size: (u32, u32), scale: f64) -> &mut AppWindow {
        let scale_objects = SurfaceScale::new(&self.protocols, &self.qh, role.wl_surface(), true);
        let accessibility = crate::accessibility::adapter(id, &self.internal);
        let window = AppWindow::new(
            id,
            role,
            gui,
            &mut self.gpu,
            scale_objects,
            accessibility,
            logical_size,
            scale,
        );
        self.windows.push(window);
        self.windows.last_mut().expect("a window was just added")
    }
    /// Removes a window, with the windows of the dialogs it showed, and forgets that it had the focus.
    fn remove(&mut self, id: WindowId) {
        let dialogs: Vec<WindowId> = (self.windows.iter())
            .filter(|window| window.shows_dialog.is_some_and(|(parent, _)| parent == id))
            .map(|window| window.id)
            .collect();
        for dialog in dialogs {
            self.remove(dialog);
        }
        self.windows.retain(|window| window.id != id);
        if self.keyboard_focus == Some(id) {
            self.keyboard_focus = None;
        }
        if self.pointer_focus.is_some_and(|(window, _)| window == id) {
            self.pointer_focus = None;
            self.cursor = None;
        }
    }
    /// Calls `then` with `value` soon, from the event loop, for a request that can't be made.
    fn call_soon<T: 'static>(&mut self, value: T, then: Callback<A, T>) {
        let mut pending = Some((value, then));
        Backend::add_timer(
            self,
            Duration::ZERO,
            Box::new(move |app, context| {
                if let Some((value, then)) = pending.take() {
                    then(app, context, value);
                }
                None
            }),
        );
    }

    /// The scale of `output`, for a surface on it until the compositor says which scale it prefers.
    fn output_scale(&self, output: Option<&WlOutput>) -> f64 {
        output
            .and_then(|output| self.outputs.info(output))
            .map_or(1.0, |info| info.scale_factor as f64)
    }

    /// Fits a window fitted to its GUI to it again if the GUI changed: a layer surface asks for its new size, and an
    /// ordinary window takes it while it still has the size it was fitted to (not resized by the user, maximized,
    /// fullscreen or tiled).
    fn refit(&mut self, index: usize) {
        let window = &mut self.windows[index];
        if window.fit_content == (false, false) || !window.gui.needs_layout() {
            return;
        }
        match (&window.role, &window.layer_options) {
            (Role::Layer(layer), Some(options)) => {
                let (layer, options) = (layer.clone(), options.clone());
                let size = window.fitted_size();
                if size != window.logical_size {
                    // Along an axis that isn't fitted it asks for what its options say again, not for the size it was
                    // given: 0 stretches it between its anchors, also when the output changes size.
                    let (fit_width, fit_height) = window.fit_content;
                    let (width, height) = options.requested_size();
                    let size = (
                        if fit_width { size.0 } else { width },
                        if fit_height { size.1 } else { height },
                    );
                    options.apply(&layer, size, window.layer_keyboard());
                    layer.commit();
                }
            }
            (Role::Toplevel(_), _) => {
                let state = window.toplevel_state;
                if !window.configured
                    || state.maximized
                    || state.fullscreen
                    || state.tiled
                    || window.logical_size != window.default_size
                    || window.fitted_size() == window.default_size
                {
                    return;
                }
                window.update_default_size();
                window.logical_size = window.default_size;
                window.reconfigure(&self.gpu);
            }
            _ => {}
        }
    }

    /// Does what the GUI of window `id` asks for a popup: gives a new popup a surface, moves or closes it.
    fn popup_event(&mut self, id: WindowId, event: PopupEvent) {
        let Some(index) = self.windows.iter().position(|window| window.id == id) else {
            return;
        };
        {
            match event {
                PopupEvent::Opened {
                    popup,
                    placement,
                    modal,
                } => {
                    if self.open_popup(index, popup, placement, modal).is_none() {
                        self.windows[index].gui.refuse_popup(popup);
                    }
                }
                PopupEvent::Moved { popup, placement } => {
                    let window = &self.windows[index];
                    if let Some(surface) = window.popups.iter().find(|surface| surface.node == popup)
                        && surface.popup.xdg_popup().version() >= 3
                        && let Some(positioner) = self.positioner(&placement, window)
                    {
                        self.next_reposition = self.next_reposition.wrapping_add(1);
                        surface.popup.reposition(&positioner, self.next_reposition);
                    }
                }
                PopupEvent::Closed { popup } => {
                    let window = &mut self.windows[index];
                    window.popups.retain(|surface| surface.node != popup);
                    let modal = window.popups.iter().any(|surface| surface.modal);
                    window.take_keyboard_for_popups(modal);
                }
            }
        }
    }
    /// An `xdg_positioner` for `placement`, in `window`.
    fn positioner(&self, placement: &PopupPlacement, window: &AppWindow) -> Option<XdgPositioner> {
        let factor = window.scale;
        let positioner = XdgPositioner::new(&self.xdg_shell).ok()?;
        let floor = |physical: i32| (physical as f64 / factor).floor() as i32;
        let ceil = |physical: i32| ((physical as f64 / factor).ceil() as i32).max(1);
        let mut rect = placement.anchor_rect;
        // The anchor of a popup of the window is relative to its geometry, inside the resize border.
        if placement.parent.is_none() {
            rect.origin -= window.geometry_offset();
        }
        positioner.set_size(ceil(placement.size.width), ceil(placement.size.height));
        positioner.set_anchor_rect(
            floor(rect.min_x()),
            floor(rect.min_y()),
            ceil(rect.width()),
            ceil(rect.height()),
        );
        positioner.set_gravity(Gravity::BottomRight);
        let resize = ConstraintAdjustment::SlideX
            | ConstraintAdjustment::SlideY
            | ConstraintAdjustment::ResizeX
            | ConstraintAdjustment::ResizeY;
        match placement.side {
            PopupSide::Below => {
                positioner.set_anchor(PopupAnchorEdge::BottomLeft);
                positioner.set_constraint_adjustment(resize | ConstraintAdjustment::FlipY);
            }
            PopupSide::Beside => {
                positioner.set_anchor(PopupAnchorEdge::TopRight);
                positioner.set_constraint_adjustment(resize | ConstraintAdjustment::FlipX);
            }
        }
        Some(positioner)
    }
    /// Gives a popup of the window at `index` a surface of its own. `None` if it can't have one: it is then drawn
    /// inside its parent surface.
    fn open_popup(&mut self, index: usize, node: NodeId, placement: PopupPlacement, modal: bool) -> Option<()> {
        let window = &self.windows[index];
        let parent = match placement.parent {
            Some(parent) => Some(
                window
                    .popups
                    .iter()
                    .find(|surface| surface.node == parent)?
                    .popup
                    .xdg_surface()
                    .clone(),
            ),
            None => match &window.role {
                Role::Toplevel(toplevel) => Some(toplevel.xdg_surface().clone()),
                Role::Layer(_) => None,
                Role::Lock(..) => return None,
            },
        };
        let positioner = self.positioner(&placement, window)?;
        let wl_surface = self.compositor.create_surface(&self.qh);
        let popup = Popup::from_surface(parent.as_ref(), &positioner, &self.qh, wl_surface, &self.xdg_shell).ok()?;
        if parent.is_none()
            && let Role::Layer(layer) = &window.role
        {
            layer.get_popup(popup.xdg_popup());
        }
        if modal {
            self.windows[index].take_keyboard_for_popups(true);
        }
        if modal && let (Some(seat), Some(serial)) = (&self.seat, self.last_serial) {
            popup.xdg_popup().grab(seat, serial);
        }
        // A popup that takes no input, a tooltip, lets the pointer through to the window below.
        if !self.windows[index].gui.popup_takes_input(node)
            && let Ok(region) = smithay_client_toolkit::compositor::Region::new(&self.compositor)
        {
            popup.wl_surface().set_input_region(Some(region.wl_region()));
        }
        let scale = SurfaceScale::new(&self.protocols, &self.qh, popup.wl_surface(), false);
        popup.wl_surface().commit();
        let of_window = placement.parent.is_none();
        self.windows[index]
            .popups
            .push(PopupSurface::new(node, popup, scale, of_window, modal));
        Some(())
    }

    /// Sets the cursor of the window the pointer is over, if its GUI changed it.
    pub(crate) fn update_cursor(&mut self) {
        let Some((id, _)) = self.pointer_focus else {
            return;
        };
        let Some(cursor) = self.window(id).map(|window| window.gui.cursor()) else {
            return;
        };
        let cursor = match self.pointer_edge {
            Some((window, edge)) if window == id => input::resize_cursor(edge),
            _ => input::cursor_icon(cursor),
        };
        if self.cursor != Some(cursor)
            && let Some(pointer) = &self.pointer
        {
            if let Err(error) = pointer.set_cursor(&self.conn, cursor) {
                log::debug!("can't set the cursor: {error}");
            }
            self.cursor = Some(cursor);
        }
    }
    /// Does what a window's GUI asked of it, except closing it, which the app is asked about. Returns whether the
    /// compositor took the press in progress, to move the window.
    fn window_request(&mut self, id: WindowId, request: WindowRequest) -> bool {
        let Some(window) = self.window(id) else {
            return false;
        };
        let Role::Toplevel(toplevel) = &window.role else {
            return false;
        };
        let press = self.seat.as_ref().zip(self.last_serial);
        match request {
            WindowRequest::Move => {
                if let Some((seat, serial)) = press {
                    toplevel.move_(seat, serial);
                    return true;
                }
            }
            WindowRequest::ToggleMaximized if window.resizable => {
                if window.toplevel_state.maximized {
                    toplevel.unset_maximized();
                } else {
                    toplevel.set_maximized();
                }
            }
            WindowRequest::Minimize => toplevel.set_minimized(),
            WindowRequest::ShowMenu(point) => {
                if let Some((seat, serial)) = press {
                    // The menu's position is relative to the window's geometry, in logical pixels.
                    let point = point - window.geometry_offset();
                    let logical = |physical: i32| (physical as f64 / window.scale).round() as i32;
                    toplevel.show_window_menu(seat, serial, (logical(point.x), logical(point.y)));
                }
            }
            _ => {}
        }
        false
    }
    /// Enables the input method while a text field has the focus in the window with text input focus, and tells it
    /// where the caret is and whether a password is typed. While a popup has a grab, the surface with the text input
    /// focus may be the popup's or still the window's, and the caret is given relative to whichever it is.
    pub(crate) fn update_text_input(&mut self) {
        let Some(text_input) = &self.text_input else {
            return;
        };
        let Some((id, popup)) = text_input.surface.as_ref().and_then(|surface| self.find(surface)) else {
            return;
        };
        let input = text_input.input.clone();
        let Some(window) = self.window_mut(id) else {
            return;
        };
        let wanted = match popup {
            Some(popup) => window.gui.popup_text_input(popup),
            None => window.gui.text_input(),
        };
        if wanted == window.ime {
            return;
        }
        match wanted {
            Some(text_input) => {
                if window.ime.is_none() {
                    input.enable();
                }
                let (hint, purpose) = match text_input.purpose {
                    InputPurpose::Normal => (ContentHint::None, ContentPurpose::Normal),
                    InputPurpose::Password => (
                        ContentHint::SensitiveData | ContentHint::HiddenText,
                        ContentPurpose::Password,
                    ),
                };
                input.set_content_type(hint, purpose);
                let scale = window.scale;
                let area = text_input.area;
                let logical = |physical: i32| (physical as f64 / scale).round() as i32;
                input.set_cursor_rectangle(
                    logical(area.min_x()),
                    logical(area.min_y()),
                    logical(area.width()).max(1),
                    logical(area.height()).max(1),
                );
            }
            None => input.disable(),
        }
        input.commit();
        window.ime = wanted;
    }
    /// Gets the text input object for `seat`, if there is none yet.
    pub(crate) fn add_text_input(&mut self, seat: &WlSeat) {
        if self.text_input.is_none()
            && let Some(manager) = &self.protocols.text_input
        {
            self.text_input = Some(TextInputState {
                input: manager.get_text_input(seat, &self.qh, crate::protocols::TextInputData),
                surface: None,
                preedit: None,
                commit: None,
                showing_preedit: false,
            });
        }
    }

    // The extension: what apps on this backend can do beyond `AppContext`.

    /// The connected outputs (monitors).
    pub fn outputs(&self) -> Vec<WlOutput> {
        self.outputs.outputs().collect()
    }
    /// What the compositor said about an output: its name (`DP-1`), mode, scale and logical position.
    pub fn output_info(&self, output: &WlOutput) -> Option<OutputInfo> {
        self.outputs.info(output)
    }
    /// Creates a layer surface (`wlr-layer-shell`), such as a panel or an overlay, on `output` (or the compositor's
    /// choice), with a GUI whose root `build` builds. Like a window, it has a [`WindowId`], so the app reaches its GUI
    /// with [`AppContext::gui`] and closes it with [`AppContext::close_window`]; popups opened in it can extend past
    /// it. It isn't a window for the app to exit after, though: a [`ShellApp`](crate::ShellApp) exits only when it
    /// asks to.
    ///
    /// Nothing is shown until the compositor configures the surface, usually within one round trip. Returns `None`,
    /// without calling `build`, if the compositor doesn't support `wlr-layer-shell` (sway, Niri and KDE do; GNOME
    /// doesn't).
    pub fn create_layer_surface(
        &mut self,
        options: &LayerOptions,
        output: Option<&WlOutput>,
        build: impl FnOnce(&mut Gui) -> NodeId,
    ) -> Option<WindowId> {
        let layer_shell = self.layer_shell.as_ref()?;
        let wl_surface = self.compositor.create_surface(&self.qh);
        let layer = layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            options.layer,
            Some(options.namespace.clone()),
            output,
        );
        let id = self.next_window_id();
        let gui = self.new_gui(build, true);
        let scale = self.output_scale(output);
        let window = self.insert(id, Role::Layer(layer.clone()), gui, options.requested_size(), scale);
        window.wants_keyboard = options.keyboard != KeyboardInteractivity::None;
        window.fit_content = options.fit_content();
        window.layer_options = Some(options.clone());
        let size = window.fitted_size();
        window.logical_size = size;
        if let Some(window) = self.windows.iter_mut().find(|window| window.id == id) {
            window.set_transparent(&self.gpu, options.transparent);
        }
        options.apply(&layer, size, options.keyboard);
        // The first commit, without a buffer, asks for the first configure.
        layer.commit();
        Some(id)
    }
    /// Changes a layer surface's placement: its size, exclusive zone or keyboard interactivity (for example, a launcher
    /// that takes the keyboard only while it is open), or whether it is transparent. The layer and namespace can't
    /// change. Does nothing for other windows or closed ones.
    pub fn update_layer_surface(&mut self, id: WindowId, options: &LayerOptions) {
        let Some(window) = self.windows.iter_mut().find(|window| window.id == id) else {
            return;
        };
        let Role::Layer(layer) = &window.role else {
            return;
        };
        let layer = layer.clone();
        window.wants_keyboard = options.keyboard != KeyboardInteractivity::None;
        window.fit_content = options.fit_content();
        window.layer_options = Some(options.clone());
        window.set_transparent(&self.gpu, options.transparent);
        window.logical_size = options.requested_size();
        let size = window.fitted_size();
        options.apply(&layer, size, window.layer_keyboard());
        layer.commit();
    }
    /// Locks the session (`ext-session-lock`), with a lock surface on every output whose GUI `build` builds.
    ///
    /// [`ShellApp::lock_changed`](crate::ShellApp::lock_changed) says whether the compositor confirmed the lock.
    /// Returns the lock surfaces, in the order `build` was called, or `None` if the compositor doesn't support the
    /// protocol or the session is already locked by this app.
    ///
    /// An output connected later has no lock surface, and the compositor shows nothing on it until the app adds one
    /// with [`create_lock_surface`](Self::create_lock_surface).
    pub fn lock(&mut self, mut build: impl FnMut(&mut Gui, &WlOutput) -> NodeId) -> Option<Vec<WindowId>> {
        if self.lock.is_some() {
            return None;
        }
        let lock = self.lock_state.lock(&self.qh).ok()?;
        let mut ids = Vec::new();
        for output in self.outputs() {
            ids.push(self.insert_lock_surface(&lock, &output, |gui| build(gui, &output)));
        }
        self.lock = Some(lock);
        Some(ids)
    }
    /// Adds a lock surface on `output`, whose GUI's root `build` builds, while this app has the session locked, for an
    /// output connected since [`lock`](Self::lock). Call it from
    /// [`ShellApp::output_added`](crate::ShellApp::output_added), for every output, whether or not the session is
    /// locked:
    ///
    /// ```no_run,ignore-windows,ignore-apple
    /// # use frit::*;
    /// # use frit_wayland::{App, AppContext};
    /// # use frit_wayland::*;
    /// # struct LockScreen;
    /// # impl App for LockScreen {
    /// #     type Message = ();
    /// #     fn start(&mut self, _: &mut AppContext<Self>) {}
    /// # }
    /// # fn build_lock_screen(gui: &mut Gui) -> NodeId { Gui::column().build(gui) }
    /// impl ShellApp for LockScreen {
    ///     fn output_added(&mut self, context: &mut AppContext<Self>, output: &WlOutput) {
    ///         if let Some(wayland) = context.wayland() {
    ///             wayland.create_lock_surface(output, build_lock_screen);
    ///         }
    ///     }
    /// }
    /// ```
    ///
    /// Returns `None`, without calling `build`, if this app hasn't locked the session or `output` has a lock surface
    /// already. When an output goes, its lock surface is closed
    /// ([`ShellApp::surface_closed`](crate::ShellApp::surface_closed)).
    pub fn create_lock_surface(
        &mut self,
        output: &WlOutput,
        build: impl FnOnce(&mut Gui) -> NodeId,
    ) -> Option<WindowId> {
        let lock = self.lock.clone()?;
        if self.lock_surface_on(output).is_some() {
            return None;
        }
        Some(self.insert_lock_surface(&lock, output, build))
    }
    /// The lock surface on `output`, if it has one.
    fn lock_surface_on(&self, output: &WlOutput) -> Option<WindowId> {
        (self.windows.iter())
            .find(|window| matches!(&window.role, Role::Lock(_, covered) if covered == output))
            .map(|window| window.id)
    }
    fn insert_lock_surface(
        &mut self,
        lock: &SessionLock,
        output: &WlOutput,
        build: impl FnOnce(&mut Gui) -> NodeId,
    ) -> WindowId {
        let wl_surface = self.compositor.create_surface(&self.qh);
        let surface = lock.create_lock_surface(wl_surface, output, &self.qh);
        let id = self.next_window_id();
        let gui = self.new_gui(build, false);
        let scale = self.output_scale(Some(output));
        self.insert(id, Role::Lock(surface, output.clone()), gui, (0, 0), scale);
        id
    }
    /// Unlocks the session (after the user authenticated) and closes the lock surfaces.
    pub fn unlock(&mut self) {
        if let Some(lock) = self.lock.take() {
            lock.unlock();
        }
        let locks: Vec<WindowId> = self
            .windows
            .iter()
            .filter(|window| matches!(window.role, Role::Lock(..)))
            .map(|window| window.id)
            .collect();
        for id in locks {
            self.remove(id);
        }
        // The compositor must see the unlock even if the app exits next.
        let _ = self.conn.flush();
    }
    /// Asks the compositor for an `xdg-activation` token for a program the app starts, and calls `then` with it. Pass
    /// the token to the new process as `XDG_ACTIVATION_TOKEN`: compositors that prevent focus stealing give the new
    /// window the focus only with a valid token.
    ///
    /// The request cites `window` and the latest key or button press, so make it while handling that input, and keep
    /// the window open until `then` runs. `then` gets `None` if the compositor doesn't support the protocol.
    pub fn request_activation_token(
        &mut self,
        window: Option<WindowId>,
        app_id: Option<&str>,
        then: impl FnOnce(&mut A, &mut AppContext<A>, Option<String>) + 'static,
    ) {
        let Some(activation) = &self.activation else {
            self.call_soon(None, Box::new(then));
            return;
        };
        let request = self.next_token_request;
        self.next_token_request += 1;
        let surface = window
            .and_then(|id| self.window(id))
            .map(|window| window.wl_surface().clone());
        activation.request_token(
            &self.qh,
            RequestData {
                app_id: app_id.map(str::to_owned),
                seat_and_serial: self.seat.clone().zip(self.last_serial),
                surface,
                udata: request,
            },
        );
        self.token_callbacks.insert(request, Box::new(then));
    }
    /// Exports `window` (`xdg-foreign`), so that another program can make its own window belong to it, and calls
    /// `then` with the handle to give that program. A portal's dialog is parented to the app that opened it this way.
    /// The handle is valid until the window closes. `then` gets `None` if the window is closed or isn't an ordinary
    /// window, or the compositor doesn't support the protocol.
    pub fn export_window(
        &mut self,
        window: WindowId,
        then: impl FnOnce(&mut A, &mut AppContext<A>, Option<String>) + 'static,
    ) {
        if let Some(handle) = self.window(window).and_then(|open| open.export_handle.clone()) {
            self.call_soon(Some(handle), Box::new(then));
            return;
        }
        if self.export(window) {
            self.export_callbacks.push((window, Box::new(then)));
        } else {
            self.call_soon(None, Box::new(then));
        }
    }
    /// Exports `window` through `xdg-foreign`, unless it was already: [`Runtime::window_exported`] gets the handle.
    /// Returns `false` if it can't be: the window is closed or isn't an ordinary window, or the compositor doesn't
    /// support the protocol.
    fn export(&mut self, window: WindowId) -> bool {
        let exporter = self.protocols.exporter.clone();
        let qh = self.qh.clone();
        match (self.window_mut(window), exporter) {
            (Some(open), Some(exporter)) if matches!(open.role, Role::Toplevel(_)) => {
                if open.exported.is_none() {
                    open.exported = Some(exporter.export_toplevel(open.wl_surface(), &qh, ExportData(window)));
                }
                true
            }
            _ => false,
        }
    }
    /// Shows the file dialog the GUI of window `id` asked for, through the portal, belonging to its window: at once if
    /// the window was exported, or once it is.
    fn show_file_dialog(&mut self, id: WindowId, request: FileDialogRequest) {
        let handle = self.window(id).and_then(|window| window.export_handle.clone());
        if handle.is_none() && self.export(id) {
            if let Some(window) = self.window_mut(id) {
                window.waiting_file_dialogs.push(request);
            }
        } else {
            crate::file_chooser::show(id, request, handle, self.internal.clone());
        }
    }
    /// Makes `window` belong to another program's window, by the `handle` that program exported (`xdg-foreign`), as a
    /// dialog belongs to its parent, and block it if `modal` (`xdg-dialog-v1`, where the compositor supports it), as
    /// a portal's dialog blocks the app that opened it. Returns whether it could: `false` if the window is closed or
    /// isn't an ordinary window, or the compositor doesn't support `xdg-foreign`.
    pub fn set_foreign_parent(&mut self, window: WindowId, handle: &str, modal: bool) -> bool {
        let importer = self.protocols.importer.clone();
        let dialog_manager = self.protocols.dialog.clone();
        let qh = self.qh.clone();
        match (self.window_mut(window), importer) {
            (Some(open), Some(importer)) => {
                let Role::Toplevel(toplevel) = &open.role else {
                    return false;
                };
                let imported = importer.import_toplevel(handle.to_string(), &qh, NoEvents);
                imported.set_parent_of(open.wl_surface());
                if let Some(old) = open.imported.replace(imported) {
                    old.destroy();
                }
                if modal && open.dialog.is_none() {
                    open.dialog =
                        dialog_manager.map(|manager| manager.get_xdg_dialog(toplevel.xdg_toplevel(), &qh, NoEvents));
                }
                if let Some(dialog) = &open.dialog {
                    if modal {
                        dialog.set_modal();
                    } else {
                        dialog.unset_modal();
                    }
                }
                true
            }
            _ => false,
        }
    }
    /// Looks the icons of the desktop's icon theme up again, in every window, after some were installed, updated or
    /// removed: icons, and the pictures named with [`PictureBuilder::named`](frit::PictureBuilder::named), those shown
    /// already included. Otherwise what was found, or wasn't, is kept until the user chooses another icon theme.
    ///
    /// For apps that run for a long time and show the icons of other apps, such as a desktop's panel, which know when
    /// apps are installed, for example by watching the directories of desktop entries. An app's files are installed one
    /// after another, so wait until a second or so after the last change. Call it only when something may have changed:
    /// it reads what is drawn from the file system again, and looking for a name that isn't there takes several
    /// milliseconds.
    pub fn reload_icons(&mut self) {
        self.icons = system_icons(self.icon_theme.as_deref());
        for window in &mut self.windows {
            window.gui.set_icon_provider(self.icons.clone());
        }
    }
    /// Sets the icon the window manager shows for `window` (`xdg-toplevel-icon`): the icon theme's icon `name`, or
    /// `images` of different sizes (square, gamma-encoded), the best of which is used if the theme lacks it. Apps
    /// with a desktop file rarely need this: their icon comes from it, by their app ID. Returns whether it could:
    /// `false` if the window is closed or isn't an ordinary window, or the compositor doesn't support the protocol.
    pub fn set_window_icon(&mut self, window: WindowId, name: Option<&str>, images: &[Bitmap]) -> bool {
        let Some(manager) = self.protocols.icon.clone() else {
            return false;
        };
        if !self
            .window(window)
            .is_some_and(|open| matches!(open.role, Role::Toplevel(_)))
        {
            return false;
        }
        let icon = manager.create_icon(&self.qh, NoEvents);
        if let Some(name) = name {
            icon.set_name(name.to_string());
        }
        let mut buffers = Vec::new();
        for image in images {
            let (width, height) = (image.width() as i32, image.height() as i32);
            if width != height || width == 0 {
                continue;
            }
            let pool = match &mut self.icon_pool {
                Some(pool) => pool,
                None => match SlotPool::new((width * height * 4) as usize, &self.shm) {
                    Ok(pool) => self.icon_pool.insert(pool),
                    Err(_) => break,
                },
            };
            let Ok((buffer, canvas)) = pool.create_buffer(width, height, width * 4, wl_shm::Format::Argb8888) else {
                continue;
            };
            // Premultiplied BGRA, as `wl_shm`'s ARGB8888 is in memory.
            for (pixel, rgba) in canvas
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(image.data().as_chunks::<4>().0)
            {
                let alpha = rgba[3] as u32;
                let premultiply = |channel: u8| ((channel as u32 * alpha + 127) / 255) as u8;
                *pixel = [
                    premultiply(rgba[2]),
                    premultiply(rgba[1]),
                    premultiply(rgba[0]),
                    rgba[3],
                ];
            }
            icon.add_buffer(buffer.wl_buffer(), 1);
            buffers.push(buffer);
        }
        let Some(open) = self.window_mut(window) else {
            return false;
        };
        let Role::Toplevel(toplevel) = &open.role else {
            return false;
        };
        manager.set_icon(toplevel.xdg_toplevel(), Some(&icon));
        icon.destroy();
        open.icon_buffers = buffers;
        true
    }
}

impl<A: App> Backend<A> for Wayland<A> {
    fn open_window(
        &mut self,
        options: &WindowOptions,
        build: Box<dyn FnOnce(&mut Gui) -> NodeId + '_>,
    ) -> Option<WindowId> {
        let id = self.next_window_id();
        let mut gui = self.new_gui(build, true);
        let wl_surface = self.compositor.create_surface(&self.qh);
        // Server-side decorations, unless the compositor has none or prefers the window's own, or the user asks for
        // frit's.
        let decorations = if std::env::var_os("FRIT_DECORATIONS").is_some_and(|value| value == "client") {
            WindowDecorations::ClientOnly
        } else {
            WindowDecorations::RequestServer
        };
        let toplevel = self.xdg_shell.create_window(wl_surface, decorations, &self.qh);
        toplevel.set_title(options.title.clone());
        if let Some(app_id) = &options.app_id {
            toplevel.set_app_id(app_id.clone());
        }
        let logical = |size: frit::LogicalSize| (size.width.max(1) as u32, size.height.max(1) as u32);
        // Without a size, the window fits its GUI, measured at scale 1, where physical pixels are logical.
        let size = options.size.map(logical).unwrap_or_else(|| {
            let content = gui.measure_root(PhysicalSizeLimit::new(Limit::Unbounded, Limit::Unbounded));
            (content.width.max(1) as u32, content.height.max(1) as u32)
        });
        if options.maximized {
            toplevel.set_maximized();
        }
        let parent = options.parent.and_then(|parent| match &self.window(parent)?.role {
            Role::Toplevel(parent) => Some(parent.clone()),
            _ => None,
        });
        let dialog = match (&parent, &self.protocols.dialog) {
            (Some(parent), dialog_manager) => {
                toplevel.set_parent(Some(parent));
                dialog_manager.as_ref().filter(|_| options.modal).map(|manager| {
                    let dialog = manager.get_xdg_dialog(toplevel.xdg_toplevel(), &self.qh, NoEvents);
                    dialog.set_modal();
                    dialog
                })
            }
            (None, _) => None,
        };
        let token = self.activation_token.take();
        let window = self.insert(id, Role::Toplevel(toplevel.clone()), gui, size, 1.0);
        window.fit_content = (options.size.is_none(), options.size.is_none());
        window.content_size = options.size.map(logical);
        window.min_size = options.min_size.map(logical);
        window.title = options.title.clone();
        window.app_id = options.app_id.clone();
        window.resizable = options.resizable;
        window.add_frame(&options.title);
        window.update_default_size();
        window.parent = parent.is_some().then_some(options.parent).flatten();
        window.modal = window.parent.is_some() && options.modal;
        window.dialog = dialog;
        // The first commit, without a buffer, asks for the first configure.
        toplevel.commit();
        if let (Some(token), Some(activation)) = (token, &self.activation) {
            activation.activate::<Runtime<A>>(toplevel.wl_surface(), token);
        }
        Some(id)
    }
    fn close_window(&mut self, window: WindowId) {
        self.remove(window);
    }
    fn windows(&self) -> Vec<WindowId> {
        (self.windows.iter())
            .filter(|window| window.shows_dialog.is_none())
            .map(|window| window.id)
            .collect()
    }
    fn gui(&mut self, window: WindowId) -> Option<&mut Gui> {
        self.window_mut(window).map(|window| &mut window.gui)
    }
    fn set_title(&mut self, window: WindowId, title: &str) {
        if let Some(window) = self.window_mut(window) {
            window.set_title(title);
        }
    }
    fn set_maximized(&mut self, window: WindowId, maximized: bool) {
        if let Some(Role::Toplevel(toplevel)) = self.window(window).map(|window| &window.role) {
            if maximized {
                toplevel.set_maximized();
            } else {
                toplevel.unset_maximized();
            }
        }
    }
    fn set_fullscreen(&mut self, window: WindowId, fullscreen: bool) {
        if let Some(Role::Toplevel(toplevel)) = self.window(window).map(|window| &window.role) {
            if fullscreen {
                toplevel.set_fullscreen(None);
            } else {
                toplevel.unset_fullscreen();
            }
        }
    }
    fn sender(&self) -> MessageSender<A::Message> {
        self.sender.clone()
    }
    fn add_timer(&mut self, delay: Duration, mut callback: TimerFn<A>) -> TimerId {
        let number = self.next_timer;
        self.next_timer += 1;
        let token = self
            .loop_handle
            .insert_source(Timer::from_duration(delay), move |_, _, runtime| {
                runtime.state.running_timer = Some(number);
                let mut next = None;
                runtime.call(|app, context| next = callback(app, context));
                runtime.state.running_timer = None;
                // Cancelled from its callback, the timer was forgotten already.
                match next.filter(|_| runtime.state.timers.contains_key(&number)) {
                    Some(next) => TimeoutAction::ToDuration(next),
                    None => {
                        runtime.state.timers.remove(&number);
                        TimeoutAction::Drop
                    }
                }
            })
            .expect("failed to add a timer");
        self.timers.insert(number, token);
        TimerId::from_raw(number)
    }
    fn cancel_timer(&mut self, timer: TimerId) -> bool {
        let number = timer.into_raw();
        let Some(token) = self.timers.remove(&number) else {
            return false;
        };
        if self.running_timer != Some(number) {
            self.loop_handle.remove(token);
        }
        true
    }
    fn capabilities(&self) -> Capabilities {
        let mut capabilities = Capabilities::default();
        capabilities.multiple_windows = true;
        capabilities.popup_surfaces = true;
        capabilities
    }
    fn exit(&mut self) {
        self.exit = true;
    }
    fn extension(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

impl LayerOptions {
    /// Along which axes the surface is sized to fit its GUI: those without a size that aren't anchored at both ends.
    fn fit_content(&self) -> (bool, bool) {
        (
            self.size.width.is_none() && !self.anchor.contains(Anchor::LEFT | Anchor::RIGHT),
            self.size.height.is_none() && !self.anchor.contains(Anchor::TOP | Anchor::BOTTOM),
        )
    }
    /// The size as the protocol has it: 0 along an axis without one, which stretches the surface along it.
    fn requested_size(&self) -> (u32, u32) {
        let length = |length: Option<i32>| length.map_or(0, |length| length.max(1) as u32);
        (length(self.size.width), length(self.size.height))
    }
    /// Gives `layer` these options, with its size fitted to its GUI and how it takes the keyboard now.
    pub(crate) fn apply(
        &self,
        layer: &smithay_client_toolkit::shell::wlr_layer::LayerSurface,
        size: (u32, u32),
        keyboard: KeyboardInteractivity,
    ) {
        layer.set_anchor(self.anchor);
        layer.set_size(size.0, size.1);
        let one_of = |a: Anchor, b: Anchor| self.anchor.contains(a) != self.anchor.contains(b);
        let zone = match self.exclusive_zone {
            ExclusiveZone::None => 0,
            ExclusiveZone::IgnoreOthers => -1,
            ExclusiveZone::OwnSize if one_of(Anchor::TOP, Anchor::BOTTOM) => size.1 as i32,
            ExclusiveZone::OwnSize if one_of(Anchor::LEFT, Anchor::RIGHT) => size.0 as i32,
            ExclusiveZone::OwnSize => 0,
        };
        layer.set_exclusive_zone(zone);
        let margin = self.margin;
        layer.set_margin(margin.top, margin.right, margin.bottom, margin.left);
        layer.set_keyboard_interactivity(keyboard);
    }
}

#[cfg(test)]
mod tests {
    use frit::LogicalSize;

    use super::*;
    use crate::Layer;

    #[test]
    fn a_layer_surface_without_a_size_is_stretched_or_fits_its_gui() {
        let options = LayerOptions::new(Layer::Top, "test");
        assert_eq!(options.fit_content(), (true, true));
        assert_eq!(options.requested_size(), (0, 0));

        // Stretched along the top, and as high as its GUI.
        let panel = options.clone().anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
        assert_eq!(panel.fit_content(), (false, true));
        let panel = panel.height(32);
        assert_eq!(panel.fit_content(), (false, false));
        assert_eq!(panel.requested_size(), (0, 32));

        let side = options
            .clone()
            .anchor(Anchor::LEFT | Anchor::TOP | Anchor::BOTTOM)
            .width(200);
        assert_eq!(side.fit_content(), (false, false));
        assert_eq!(side.requested_size(), (200, 0));

        let launcher = options.size(LogicalSize::new(560, 440));
        assert_eq!(launcher.fit_content(), (false, false));
        assert_eq!(launcher.requested_size(), (560, 440));
    }
    #[test]
    fn a_layer_surfaces_size_is_never_zero() {
        // The protocol takes 0 as no size, which is an error along an axis that isn't anchored at both ends.
        let options = LayerOptions::new(Layer::Top, "test").size(LogicalSize::new(0, -5));
        assert_eq!(options.requested_size(), (1, 1));
    }
}
