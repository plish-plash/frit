//! The cross-platform desktop backend of frit, on winit: [`run_app`] runs an [`App`] written
//! against the API it shares with `frit-wayland`, and [`run`] opens a window that shows a GUI, for apps without
//! messages or windows of their own.
//!
//! It owns the window, the event loop and the wgpu device, and connects the GUI to the platform: input (including input
//! methods), the cursor, the system clipboard (and on Linux the primary selection) and accessibility (through
//! AccessKit). A window opened without a size is fitted to its GUI. It has no platform-specific code of its own, so it
//! runs wherever winit does, with one window: popups, such as menus and dropdown lists, stay inside it. Apps that
//! should feel native on Linux use `frit-wayland` instead.
//!
//! Drags stay inside the window, since winit can't start the platform's drags. Files dropped from other apps (on X11,
//! Windows and macOS: winit reports none on Wayland) go to the window's one drop target for files, or the one the
//! others are inside, since winit doesn't say where in the window they are
//! ([`Gui::drag_anywhere`](frit::Gui::drag_anywhere)).
//!
//! Hosts that own their window and render loop, such as a game engine, use `frit` directly instead (see
//! ARCHITECTURE.md, Embedding). If they are built on winit, they can still use this crate's conversions from winit
//! events ([`input_events`], [`winit_cursor`]) and its [`SystemClipboard`]; the `embed` example shows one. Those take
//! winit's types, so the host uses the version of winit this crate does, re-exported as [`winit`], and a release that
//! moves to an incompatible one is a breaking release (see [`frit`], Versions).
//!
//! The types of that API ([`App`], [`AppContext`], [`WindowOptions`], ...) are re-exported from `frit-app`, so an app
//! needs only `frit` and this crate.
//!
//! # Example
//!
//! ```no_run
//! use frit::*;
//! use frit_winit::WindowOptions;
//!
//! fn main() {
//!     frit_winit::run(WindowOptions::new("Hello"), Themes::built_in(), (), |gui| {
//!         let label = Label::builder("Hello, world!").build(gui);
//!         Gui::row().child(label).build(gui)
//!     });
//! }
//! ```

#![warn(missing_docs)]

mod app;
mod clipboard;
mod file_dialog;
mod input;
mod surface;

use frit::{Gui, NodeId, Themes};
use frit_app::SingleWindow;
/// The API apps are written against, from `frit-app`: the same types in each backend, so apps don't need that
/// crate.
pub use frit_app::{App, AppContext, Capabilities, MessageSender, TimerId, WindowId, WindowOptions, install_logger};
/// The windowing library, whose events and types [`input_events`] and [`winit_cursor`] take and return.
pub use winit;

pub use crate::{clipboard::*, input::*};

/// Runs `app` until it exits: until its last window closes, or a callback calls
/// [`AppContext::exit`] or an event handler [`Gui::request_exit`].
///
/// Its windows are drawn with `themes`: one theme, such as [`Theme::light`](frit::Theme::light), or a light and a
/// dark one, such as [`Themes::built_in`], which follow the system's preference and switch when it changes (where the
/// platform reports it; light otherwise). Frames are drawn only when something changed, not continuously.
///
/// Set `FRIT_THEME=light` or `FRIT_THEME=dark` to use only that theme of a pair ([`frit_app::theme_override`]).
///
/// The app can have one window at a time, and its popups stay inside it. Unless the program installed a logger, the
/// default one is installed ([`install_logger`]).
///
/// # Panics
///
/// Panics if the event loop, a window or the GPU device can't be created.
pub fn run_app<A: App>(themes: impl Into<Themes>, app: A) {
    install_logger();
    let event_loop = winit::event_loop::EventLoop::with_user_event().build().unwrap();
    let themes = frit_app::theme_override(themes.into());
    let mut runner = app::Runner::new(themes, event_loop.create_proxy(), app);
    event_loop.run_app(&mut runner).unwrap();
}

/// Opens a window with `options` that shows a GUI, and runs until the window is closed or a handler calls
/// [`Gui::request_exit`]. For apps without messages or windows of their own; others implement
/// [`App`] and use [`run_app`].
///
/// The GUI is drawn with `themes`, as in [`run_app`]. `state` is the app state, which event handlers reach with
/// [`EventContext::app`](frit::EventContext::app); pass `()` if the app has none. `build` builds the tree and
/// returns the root node.
///
/// # Panics
///
/// Panics if the event loop, the window or the GPU device can't be created.
pub fn run<S: 'static>(
    options: WindowOptions,
    themes: impl Into<Themes>,
    state: S,
    build: impl FnOnce(&mut Gui) -> NodeId + 'static,
) {
    run_app(themes, SingleWindow::new(options, state, build));
}
