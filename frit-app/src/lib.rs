//! The API frit's desktop apps are written against, which the desktop backends implement: `frit-winit`, for simple
//! cross-platform apps with one window, and `frit-wayland`, for apps that should feel native on Linux. An app picks
//! its backend when it starts, by calling that backend's `run_app`, and can move from one backend to the other without
//! being rewritten.
//!
//! Both backends re-export what apps use of this crate, so an app depends only on `frit` and its backend, and takes
//! these types from there (`frit_winit::WindowOptions`). This crate itself is for libraries that work with either
//! backend, and for writing another one.
//!
//! An app implements [`App`]. Its callbacks get an [`AppContext`], through which they open and close windows, reach
//! each window's [`Gui`], and get a [`MessageSender`], with which other threads (and event handlers) send the app
//! messages, and start timers ([`AppContext::add_timer`]). What a backend can't do degrades rather than fails, and
//! [`AppContext::capabilities`] says what it can.
//!
//! Event handlers run with the app as their state ([`EventContext::app`](frit::EventContext::app)), but they can't
//! reach the `AppContext`: a handler that needs to open a window sends the app a message.
//!
//! What a window shows can follow the app ([`Gui::follow_state`](frit::Gui::follow_state)): after every callback, and
//! after event handlers of any window ran, each window shows the app's state again. So callbacks and handlers only have
//! to change the app.
//!
//! Apps without messages or windows of their own can use a backend's simpler `run`, which runs a [`SingleWindow`].
//!
//! # Example
//!
//! An app whose worker thread counts, and which quits on Escape:
//!
//! ```no_run
//! use frit::*;
//! use frit_app::{App, AppContext, WindowId, WindowOptions};
//!
//! struct Counter {
//!     count: u32,
//! }
//!
//! impl App for Counter {
//!     type Message = u32;
//!
//!     fn start(&mut self, context: &mut AppContext<Self>) {
//!         context.open_window(&WindowOptions::new("Counter"), |gui| {
//!             let label = Label::builder("").build(gui);
//!             // The label shows the count from now on, whatever changes it.
//!             label.follow(gui, |counter: &Counter| counter.count.to_string());
//!             label.into()
//!         });
//!         let sender = context.sender();
//!         std::thread::spawn(move || {
//!             for count in 1.. {
//!                 std::thread::sleep(std::time::Duration::from_secs(1));
//!                 if sender.send(count).is_err() {
//!                     break;
//!                 }
//!             }
//!         });
//!     }
//!     fn message(&mut self, _context: &mut AppContext<Self>, count: u32) {
//!         self.count = count;
//!     }
//!     fn unhandled_key(
//!         &mut self,
//!         context: &mut AppContext<Self>,
//!         _window: WindowId,
//!         key: KeyInput,
//!     ) {
//!         if key.is_first_press(Key::Escape) {
//!             context.exit();
//!         }
//!     }
//! }
//! ```

#![warn(missing_docs)]

use std::{any::Any, convert::Infallible, fmt, sync::Arc, time::Duration};

use frit::{EventExecutor, Gui, KeyInput, LogicalSize, NodeId, Themes, Variant};

/// A desktop app, which a backend runs (`frit_winit::run_app` or `frit_wayland::run_app`).
///
/// Every callback runs on the UI thread, between events. The app is also the state that event handlers reach with
/// [`EventContext::app`](frit::EventContext::app).
pub trait App: Sized + 'static {
    /// Messages to the app, from other threads and from event handlers (see [`AppContext::sender`]). Use
    /// [`Infallible`] for an app that gets none.
    type Message: Send + 'static;

    /// Called once, when the backend is ready. Open the app's first window here ([`AppContext::open_window`]): the app
    /// exits when its last window closes.
    fn start(&mut self, context: &mut AppContext<Self>);
    /// A message arrived from a [`MessageSender`]. The default does nothing.
    fn message(&mut self, context: &mut AppContext<Self>, message: Self::Message) {
        let _ = (context, message);
    }
    /// A key event that no widget in `window` used, such as Escape with nothing to close, or a shortcut that no button
    /// has. Releases are included; check [`KeyInput::is_press`]. The default does nothing.
    fn unhandled_key(&mut self, context: &mut AppContext<Self>, window: WindowId, key: KeyInput) {
        let _ = (context, window, key);
    }
    /// The user asked to close `window`, with its close button or a shortcut of the platform. The default closes it.
    fn close_requested(&mut self, context: &mut AppContext<Self>, window: WindowId) {
        context.close_window(window);
    }
    /// Runs the events that input in a window raised, with the state that event handlers reach with
    /// [`EventContext::app`](frit::EventContext::app). The default passes the app itself; override it only to
    /// give handlers, and what [follows](frit::Gui::follow_state) the state, something else, such as one of the app's
    /// fields.
    fn execute(&mut self, executor: EventExecutor, gui: &mut Gui) {
        executor.execute(gui, self);
    }
}

/// What an [`App`]'s callbacks can do: open and close windows, reach their GUIs, send messages and exit. A backend
/// creates one for each callback.
pub struct AppContext<'a, A: App> {
    backend: &'a mut dyn Backend<A>,
}

impl<'a, A: App> AppContext<'a, A> {
    /// A context over `backend`, for backends to pass to the app's callbacks.
    pub fn new(backend: &'a mut dyn Backend<A>) -> Self {
        AppContext { backend }
    }
    /// Opens a window with `options`, whose GUI's root `build` builds. Returns `None`, without calling `build`, if the
    /// backend can't open another window ([`Capabilities::multiple_windows`]).
    ///
    /// The window may show only after the next events are handled, but its GUI exists at once, so the app can change it
    /// through [`gui`](Self::gui), such as to focus a field.
    pub fn open_window(&mut self, options: &WindowOptions, build: impl FnOnce(&mut Gui) -> NodeId) -> Option<WindowId> {
        self.backend.open_window(options, Box::new(build))
    }
    /// Closes `window`. Does nothing if it is already closed. When the last window closes, the app exits.
    pub fn close_window(&mut self, window: WindowId) {
        self.backend.close_window(window);
    }
    /// The open windows, in the order they were opened.
    pub fn windows(&self) -> Vec<WindowId> {
        self.backend.windows()
    }
    /// The GUI of `window`, to change it outside event handlers (on a message, for example). The backend draws a new
    /// frame if the GUI needs one afterwards. `None` if the window is closed.
    pub fn gui(&mut self, window: WindowId) -> Option<&mut Gui> {
        self.backend.gui(window)
    }
    /// Sets `window`'s title. Does nothing if the window is closed.
    pub fn set_title(&mut self, window: WindowId, title: &str) {
        self.backend.set_title(window, title);
    }
    /// Maximizes `window`, or gives it back its size. The window manager may refuse. Does nothing if the window is
    /// closed.
    pub fn set_maximized(&mut self, window: WindowId, maximized: bool) {
        self.backend.set_maximized(window, maximized);
    }
    /// Makes `window` fill its screen without decorations, or ends that. The window manager may refuse. Does nothing if
    /// the window is closed.
    pub fn set_fullscreen(&mut self, window: WindowId, fullscreen: bool) {
        self.backend.set_fullscreen(window, fullscreen);
    }
    /// A sender of messages to [`App::message`], for other threads and for event handlers.
    pub fn sender(&self) -> MessageSender<A::Message> {
        self.backend.sender()
    }
    /// Calls `callback` on the UI thread after `delay`, then again after each duration it returns, until it returns
    /// `None` or the timer is cancelled ([`cancel_timer`](Self::cancel_timer)). Returns the timer, to cancel it, such as
    /// when what it was for is replaced or closed.
    ///
    /// A timer that has fired may run late, while the UI thread handles other events, but never early.
    pub fn add_timer(
        &mut self,
        delay: Duration,
        callback: impl FnMut(&mut A, &mut AppContext<A>) -> Option<Duration> + 'static,
    ) -> TimerId {
        self.backend.add_timer(delay, Box::new(callback))
    }
    /// Stops `timer`, so that its callback isn't called again, and forgets it at once. Returns whether it was pending:
    /// `false` if it had already finished (its callback returned `None`) or was cancelled before. A timer can cancel
    /// itself from its callback, which then isn't called again, whatever it returns.
    pub fn cancel_timer(&mut self, timer: TimerId) -> bool {
        self.backend.cancel_timer(timer)
    }
    /// What the backend can do.
    pub fn capabilities(&self) -> Capabilities {
        self.backend.capabilities()
    }
    /// Closes every window and ends the app, after the current callback.
    pub fn exit(&mut self) {
        self.backend.exit();
    }
    /// The backend's own state, if it is a `T`: for backends that offer more than this API, such as `frit-wayland`'s
    /// shell surfaces, through a function of their own that calls this. `None` on another backend.
    pub fn extension<T: 'static>(&mut self) -> Option<&mut T> {
        self.backend.extension()?.downcast_mut()
    }
}

/// What a backend implements for [`AppContext`]. Apps use `AppContext`, whose methods document what each of these
/// does.
pub trait Backend<A: App> {
    /// See [`AppContext::open_window`].
    fn open_window(
        &mut self,
        options: &WindowOptions,
        build: Box<dyn FnOnce(&mut Gui) -> NodeId + '_>,
    ) -> Option<WindowId>;
    /// See [`AppContext::close_window`].
    fn close_window(&mut self, window: WindowId);
    /// See [`AppContext::windows`].
    fn windows(&self) -> Vec<WindowId>;
    /// See [`AppContext::gui`].
    fn gui(&mut self, window: WindowId) -> Option<&mut Gui>;
    /// See [`AppContext::set_title`].
    fn set_title(&mut self, window: WindowId, title: &str);
    /// See [`AppContext::set_maximized`].
    fn set_maximized(&mut self, window: WindowId, maximized: bool);
    /// See [`AppContext::set_fullscreen`].
    fn set_fullscreen(&mut self, window: WindowId, fullscreen: bool);
    /// See [`AppContext::sender`].
    fn sender(&self) -> MessageSender<A::Message>;
    /// See [`AppContext::add_timer`].
    fn add_timer(&mut self, delay: Duration, callback: TimerFn<A>) -> TimerId;
    /// See [`AppContext::cancel_timer`].
    fn cancel_timer(&mut self, timer: TimerId) -> bool;
    /// See [`AppContext::capabilities`].
    fn capabilities(&self) -> Capabilities;
    /// See [`AppContext::exit`].
    fn exit(&mut self);
    /// See [`AppContext::extension`]. The default is `None`, for a backend with nothing more to offer.
    fn extension(&mut self) -> Option<&mut dyn Any> {
        None
    }
}

/// Identifies a window of an app. Ids aren't reused after a window closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowId(u64);

impl WindowId {
    /// The id with this number, for backends, which must give each window a different one.
    pub fn from_raw(raw: u64) -> Self {
        WindowId(raw)
    }
    /// The id's number.
    pub fn into_raw(self) -> u64 {
        self.0
    }
}

/// A timer's callback ([`AppContext::add_timer`]): it returns when to be called again, or `None` to finish.
pub type TimerFn<A> = Box<dyn FnMut(&mut A, &mut AppContext<A>) -> Option<Duration>>;

/// Identifies a timer of an app ([`AppContext::add_timer`]). Ids aren't reused after a timer finishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TimerId(u64);

impl TimerId {
    /// The id with this number, for backends, which must give each timer a different one.
    pub fn from_raw(raw: u64) -> Self {
        TimerId(raw)
    }
    /// The id's number.
    pub fn into_raw(self) -> u64 {
        self.0
    }
}

/// How to open a window: its title and size. Create one with [`new`](Self::new).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct WindowOptions {
    /// The title, which the window manager shows.
    pub title: String,
    /// The size of the window's content, in logical pixels, or `None` to fit the window to its GUI: the size the tree
    /// takes when nothing limits it. While the window still has the size it was fitted to (the user hasn't resized it,
    /// and it isn't maximized, fullscreen or tiled), it is fitted again when its GUI changes size or the scale
    /// changes, so a dialog grows when it shows more.
    pub size: Option<LogicalSize>,
    /// The smallest size the user can resize the window's content to, in logical pixels, or `None` for no minimum.
    pub min_size: Option<LogicalSize>,
    /// Whether the user can resize the window.
    pub resizable: bool,
    /// Whether the window opens maximized.
    pub maximized: bool,
    /// The app's ID, which the window manager uses to find its desktop file (and so its name and icon) and to group
    /// its windows: the desktop file's name without `.desktop`, by convention a reverse domain name such as
    /// `org.example.Stopwatch`. Usually the same for every window of the app. `None` for none; backends that can't
    /// set it ignore it.
    pub app_id: Option<String>,
    /// The window this one belongs to, such as the main window for a dialog: the window manager keeps it above its
    /// parent. Ignored if the parent is closed.
    pub parent: Option<WindowId>,
    /// Whether the window blocks its parent until it closes, as a modal dialog does. The backend doesn't send the
    /// parent input in the meantime, and tells the window manager (Wayland's `xdg-dialog-v1`), which may draw it
    /// attached to its parent. Ignored without a parent.
    pub modal: bool,
}

impl WindowOptions {
    /// A resizable window titled `title`, fitted to its GUI.
    pub fn new(title: impl Into<String>) -> Self {
        WindowOptions {
            title: title.into(),
            size: None,
            min_size: None,
            resizable: true,
            maximized: false,
            app_id: None,
            parent: None,
            modal: false,
        }
    }
    /// Sets the size of the window's content, in logical pixels.
    pub fn size(mut self, size: LogicalSize) -> Self {
        self.size = Some(size);
        self
    }
    /// Sets the smallest size the user can resize the window's content to, in logical pixels.
    pub fn min_size(mut self, size: LogicalSize) -> Self {
        self.min_size = Some(size);
        self
    }
    /// Sets whether the user can resize the window. The default is `true`.
    pub fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }
    /// Sets whether the window opens maximized. The default is `false`.
    pub fn maximized(mut self, maximized: bool) -> Self {
        self.maximized = maximized;
        self
    }
    /// Sets the app's ID (see [`app_id`](Self::app_id)).
    pub fn app_id(mut self, app_id: impl Into<String>) -> Self {
        self.app_id = Some(app_id.into());
        self
    }
    /// Makes the window belong to `parent`, and block it if `modal` (see [`parent`](Self::parent) and
    /// [`modal`](Self::modal)).
    pub fn parent(mut self, parent: WindowId, modal: bool) -> Self {
        self.parent = Some(parent);
        self.modal = modal;
        self
    }
}

/// What a backend can do, from [`AppContext::capabilities`]. What it can't do degrades rather than fails.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Capabilities {
    /// Whether the app can have more than one window. Without it, [`AppContext::open_window`] returns `None` while a
    /// window is open.
    pub multiple_windows: bool,
    /// Whether popups, such as menus and dropdown lists, can extend past their window, on surfaces of their own.
    /// Without it, they are kept inside the window.
    pub popup_surfaces: bool,
}

/// Sends messages to an [`App`] from any thread, waking its UI thread. Get one from [`AppContext::sender`], and clone
/// it for each thread or event handler that needs one.
pub struct MessageSender<M>(Arc<dyn Fn(M) -> Result<(), M> + Send + Sync>);

impl<M> MessageSender<M> {
    /// A sender that sends with `send`, for backends. `send` gives the message back if the app has exited.
    pub fn new(send: impl Fn(M) -> Result<(), M> + Send + Sync + 'static) -> Self {
        MessageSender(Arc::new(send))
    }
    /// Sends `message` to [`App::message`].
    ///
    /// # Errors
    ///
    /// Gives the message back if the app has exited.
    pub fn send(&self, message: M) -> Result<(), M> {
        (self.0)(message)
    }
}
impl<M> Clone for MessageSender<M> {
    fn clone(&self) -> Self {
        MessageSender(self.0.clone())
    }
}
impl<M> fmt::Debug for MessageSender<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MessageSender")
    }
}

/// A function that builds a window's GUI and returns its root.
type BuildFn = Box<dyn FnOnce(&mut Gui) -> NodeId>;

/// The app behind a backend's simple `run`: one window, whose event handlers get state of the app's own rather than the
/// app. It exits when the window closes.
pub struct SingleWindow<S> {
    options: WindowOptions,
    state: S,
    build: Option<BuildFn>,
}

impl<S: 'static> SingleWindow<S> {
    /// An app that opens a window with `options`, whose GUI's root `build` builds, and whose event handlers get `state`
    /// ([`EventContext::app`](frit::EventContext::app)).
    pub fn new(options: WindowOptions, state: S, build: impl FnOnce(&mut Gui) -> NodeId + 'static) -> Self {
        SingleWindow {
            options,
            state,
            build: Some(Box::new(build)),
        }
    }
}

impl<S: 'static> App for SingleWindow<S> {
    type Message = Infallible;

    fn start(&mut self, context: &mut AppContext<Self>) {
        if let Some(build) = self.build.take() {
            context.open_window(&self.options, build);
        }
    }
    fn execute(&mut self, executor: EventExecutor, gui: &mut Gui) {
        executor.execute(gui, &mut self.state);
    }
}

/// Applies the `FRIT_THEME` environment variable to `themes`: `light` or `dark` uses only the pair's theme of that
/// variant, whatever the system prefers, to check how an app looks in both. Without it (or with another value, which is
/// logged), `themes` are kept. Backends call this when they start an app.
pub fn theme_override(themes: Themes) -> Themes {
    let Some(value) = std::env::var_os("FRIT_THEME") else {
        return themes;
    };
    match value.to_str() {
        Some("light") => themes.only(Variant::Light),
        Some("dark") => themes.only(Variant::Dark),
        _ => {
            log::warn!("FRIT_THEME should be `light` or `dark`, not {value:?}");
            themes
        }
    }
}

/// Installs the logger every app gets, unless the program installed one first: warnings and errors on stderr, or
/// whatever the `RUST_LOG` environment variable asks for (`RUST_LOG=info`, `RUST_LOG=frit=debug`). So frit's
/// own messages, such as a layout overflowing, and the app's appear without setup. Backends call this when they start
/// an app; a program that logs something before that calls it first, and one that wants its own logger installs that.
pub fn install_logger() {
    let env = env_logger::Env::default().default_filter_or("warn");
    // Fails only if a logger is already installed, which is then kept.
    let _ = env_logger::Builder::from_env(env).try_init();
}
