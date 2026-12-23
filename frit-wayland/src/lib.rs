//! The native Linux desktop backend of frit, on Wayland: [`run_app`] runs an [`App`] written against the API it
//! shares with `frit-winit`, and [`run`] opens a window that shows a GUI, for apps without messages or windows of their
//! own. The same app runs on `frit-winit` by calling its `run_app` instead.
//!
//! It speaks Wayland directly (through smithay-client-toolkit, on a calloop event loop), so it can do what winit
//! can't:
//!
//! - **Popups on surfaces of their own** (`xdg_popup`): menus and dropdown lists extend past their window, placed by
//!   the compositor so that they stay on screen.
//! - **Several windows** (`xdg_toplevel`), which belong to their parent window and can block it while they are open
//!   ([`WindowOptions::parent`], with `xdg-dialog-v1`). Without a size, a window fits its GUI.
//! - **The clipboard and the primary selection** through `wl_data_device` and the primary selection protocol, as a
//!   focused app should use them: selected text can be pasted with a middle click. Files go between it and file
//!   managers, copied or cut (marked for GNOME's and other GTK file managers, and KDE's). A sandboxed app (Flatpak)
//!   gets only the paths, which it may have no access to.
//! - **Desktop protocols:** being activated with the token the app was started with (`xdg-activation`), and tokens for
//!   the programs it starts ([`Wayland::request_activation_token`]); a window's handle for another program's dialog, or
//!   another program's window as a parent (`xdg-foreign`: [`Wayland::export_window`], [`Wayland::set_foreign_parent`]);
//!   and window icons ([`Wayland::set_window_icon`]).
//! - **Shell surfaces**, an extension that only this backend has: layer surfaces for panels, launchers and
//!   notifications ([`Wayland::create_layer_surface`]), which can be sized to fit their GUI, and lock surfaces for lock
//!   screens ([`Wayland::lock`]). An app reaches them through [`WaylandExt::wayland`], and a [`ShellApp`] run with
//!   [`run_shell`] is told about outputs and the lock.
//!
//! As `frit-winit` does, it draws with wgpu, takes keyboard, pointer and wheel input, input methods
//! (`zwp_text_input_v3`), cursor shapes (`wp_cursor_shape_v1`, or the cursor theme), fractional scales
//! (`wp_fractional_scale_v1` with `wp_viewporter`, or integer buffer scales) and key repeat, gives assistive
//! technology the accessibility tree (AccessKit's Unix adapter), and follows the desktop's light or dark preference
//! (from the XDG desktop portal). It also follows the desktop's icon theme (the portal's `org.gnome.desktop.interface`
//! `icon-theme` setting): its symbolic icons are drawn in place of the theme's, which remain for any icon it lacks
//! (see [`IconProvider`](frit::IconProvider)). An app that shows the icons of apps installed while it runs, such as a
//! panel, has them looked up again with [`Wayland::reload_icons`].
//!
//! Windows have server-side decorations when the compositor offers them, and draw their own otherwise (GNOME): a frame
//! and a [`TitleBar`](frit::TitleBar) from the theme, which move, maximize and resize the window. Set
//! `FRIT_DECORATIONS=client` to ask for client-side decorations on a compositor that has server-side ones.
//!
//! Drag and drop goes through the compositor (`wl_data_device`): what is dragged out of a GUI can be dropped on
//! another window or app, as text, files (`text/uri-list`) or, between the app's own windows, the app's own values, and
//! text and files dragged from other apps can be dropped on a GUI.
//!
//! Input from more than one seat isn't fully supported [yet](https://github.com/plish-plash/frit/issues/11).
//!
//! On platforms without Wayland, the crate is empty.
//!
//! The types of the API apps are written against ([`App`], [`AppContext`], [`WindowOptions`], ...) are re-exported from
//! `frit-app`, so an app needs only `frit` and this crate.
//!
//! The types for outputs and layer surfaces ([`WlOutput`], [`OutputInfo`], [`Layer`], [`Anchor`],
//! [`KeyboardInteractivity`]) are re-exported from `wayland-client` and `smithay-client-toolkit`, so a release that
//! moves to an incompatible version of one of those is a breaking release (see [`frit`], Versions).
//!
//! # Example
//!
//! ```no_run,ignore-windows,ignore-apple
//! use frit_wayland::WindowOptions;
//! use frit::*;
//!
//! fn main() {
//!     frit_wayland::run(WindowOptions::new("Hello"), Themes::built_in(), (), |gui| {
//!         let label = Label::builder("Hello, world!").build(gui);
//!         Gui::row().child(label).build(gui)
//!     });
//! }
//! ```

#![warn(missing_docs)]
#![cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "netbsd",
    target_os = "openbsd"
))]

mod accessibility;
mod clipboard;
mod drag;
mod file_chooser;
mod files;
mod gpu;
mod handlers;
mod icon_theme;
mod input;
mod portal;
mod protocols;
mod runtime;
mod window;

use frit::{FixedSize, Gui, LogicalSideOffsets, LogicalSize, NodeId, Themes};
use frit_app::SingleWindow;
/// The API apps are written against, from `frit-app`: the same types in each backend, so apps don't need that
/// crate.
pub use frit_app::{App, AppContext, Capabilities, MessageSender, TimerId, WindowId, WindowOptions, install_logger};
pub use smithay_client_toolkit::{
    output::OutputInfo,
    shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer},
};
pub use wayland_client::protocol::wl_output::WlOutput;

use crate::runtime::Hooks;
pub use crate::runtime::Wayland;

/// Runs `app` until it exits: until its last window closes, or a callback calls
/// [`AppContext::exit`] or an event handler [`Gui::request_exit`].
///
/// Its windows are drawn with `themes`: one theme, such as [`Theme::light`](frit::Theme::light), or a light and a
/// dark one, such as [`Themes::built_in`], which follow the desktop's preference and switch when it changes (light if
/// the desktop has no XDG desktop portal). Frames are drawn only when something changed, not continuously.
///
/// Set `FRIT_THEME=light` or `FRIT_THEME=dark` to use only that theme of a pair ([`frit_app::theme_override`]).
///
/// Unless the program installed a logger, the default one is installed ([`install_logger`]). The
/// `XDG_ACTIVATION_TOKEN` the app was started with, which activates its first window, is removed from the environment,
/// so call this before starting threads that read the environment.
///
/// # Panics
///
/// Panics if there is no Wayland compositor, it lacks `xdg_wm_base`, or the GPU device can't be created.
pub fn run_app<A: App>(themes: impl Into<Themes>, app: A) {
    runtime::run(themes.into(), app, Hooks::plain());
}

/// Opens a window with `options` that shows a GUI, and runs until the window is closed or a handler calls
/// [`Gui::request_exit`]. For apps without messages or windows of their own; others implement [`App`] and use
/// [`run_app`].
///
/// The GUI is drawn with `themes`, as in [`run_app`]. `state` is the app state, which event handlers reach with
/// [`EventContext::app`](frit::EventContext::app); pass `()` if the app has none. `build` builds the tree and
/// returns the root node.
///
/// # Panics
///
/// Panics as [`run_app`] does.
pub fn run<S: 'static>(
    options: WindowOptions,
    themes: impl Into<Themes>,
    state: S,
    build: impl FnOnce(&mut Gui) -> NodeId + 'static,
) {
    run_app(themes, SingleWindow::new(options, state, build));
}

/// Runs a [`ShellApp`] until it calls [`AppContext::exit`] or an event handler
/// [`Gui::request_exit`]. Unlike [`run_app`], the app doesn't exit when it has no window, since a notification server
/// or a lock screen often has none. Otherwise as [`run_app`].
pub fn run_shell<A: ShellApp>(themes: impl Into<Themes>, app: A) {
    let hooks = Hooks {
        output_added: A::output_added,
        output_removed: A::output_removed,
        surface_closed: A::surface_closed,
        lock_changed: A::lock_changed,
        exit_without_windows: false,
    };
    runtime::run(themes.into(), app, hooks);
}

/// A desktop shell program, such as a panel, a launcher, a notification server or a lock screen: an [`App`] that is
/// told about outputs, about shell surfaces the compositor closed and about the session lock. Run it with
/// [`run_shell`]. Its shell surfaces come from [`WaylandExt::wayland`].
pub trait ShellApp: App {
    /// An output (a monitor) was connected, once its details have arrived, so [`Wayland::output_info`] has them. Also
    /// called before [`App::start`] for each output present then whose details have arrived, and later for the
    /// others. A lock screen covers it with [`Wayland::create_lock_surface`]. The default does nothing.
    fn output_added(&mut self, context: &mut AppContext<Self>, output: &WlOutput) {
        let _ = (context, output);
    }
    /// An output was disconnected. The shell surfaces on it are closed. The default does nothing.
    fn output_removed(&mut self, context: &mut AppContext<Self>, output: &WlOutput) {
        let _ = (context, output);
    }
    /// The compositor closed a layer surface, for example because its output went away, or a lock surface's output went
    /// away while the session is locked. Its id is no longer valid. The
    /// default does nothing.
    fn surface_closed(&mut self, context: &mut AppContext<Self>, surface: WindowId) {
        let _ = (context, surface);
    }
    /// The session lock changed state after [`Wayland::lock`] or [`Wayland::unlock`]. The default does nothing.
    fn lock_changed(&mut self, context: &mut AppContext<Self>, state: LockState) {
        let _ = (context, state);
    }
}

/// Reaches this backend's extension from an [`AppContext`].
pub trait WaylandExt<A: App> {
    /// What this backend offers beyond the shared app API, or `None` if the app runs on another backend.
    fn wayland(&mut self) -> Option<&mut Wayland<A>>;
}

impl<A: App> WaylandExt<A> for AppContext<'_, A> {
    fn wayland(&mut self) -> Option<&mut Wayland<A>> {
        self.extension()
    }
}

/// Whether a layer surface reserves space along the edge it is anchored to (its exclusive zone), so that windows and
/// other layer surfaces don't cover it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExclusiveZone {
    /// Reserves nothing, and keeps out of the space other surfaces reserve.
    None,
    /// Reserves nothing, and may cover the space other surfaces reserve, as a full-screen overlay does.
    IgnoreOthers,
    /// Reserves the surface's own size away from its edge (the height of a panel along the top or bottom edge, the
    /// width of one along a side), following it when the surface is sized to fit its GUI. Reserves nothing unless the
    /// surface is anchored to exactly one edge, or to one edge and both edges beside it.
    OwnSize,
}

/// The state of the session lock, reported to [`ShellApp::lock_changed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockState {
    /// The compositor confirmed the lock: every output now shows only lock surfaces.
    Locked,
    /// The lock was refused (another program holds it) or has ended. The lock surfaces are gone.
    Finished,
}

/// How a layer surface is placed. Create one with [`new`](Self::new). See the `wlr-layer-shell` protocol for the exact
/// meaning of each field.
///
/// ```ignore-windows,ignore-apple
/// use frit_wayland::{Anchor, ExclusiveZone, Layer, LayerOptions};
///
/// // A panel along the top of the output, as high as its GUI, which windows don't cover.
/// let options = LayerOptions::new(Layer::Top, "myapp-panel")
///     .anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT)
///     .exclusive_zone(ExclusiveZone::OwnSize);
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct LayerOptions {
    /// The layer: `Top` for panels, `Overlay` for launchers, notifications and on-screen displays.
    pub layer: Layer,
    /// The edges the surface is attached to. Anchoring to two opposite edges stretches it along that axis.
    pub anchor: Anchor,
    /// The width and height in logical pixels, each of which may be `None`: then an axis along which the surface is
    /// anchored at both ends is stretched between them, and another is sized to fit the GUI, and to fit it again
    /// whenever its size changes.
    pub size: FixedSize,
    /// Whether the surface reserves space along its edge, so that windows don't cover it.
    pub exclusive_zone: ExclusiveZone,
    /// Margins from the anchored edges, in logical pixels. The sides that aren't anchored have none.
    pub margin: LogicalSideOffsets,
    /// Whether the surface takes the keyboard focus: `Exclusive` for a launcher, `None` for a panel.
    /// With [`KeyboardInteractivity::None`], the surface still takes the keyboard while a modal popup of it is open,
    /// such as a dropdown's list or a popover, and gives it back when that closes.
    pub keyboard: KeyboardInteractivity,
    /// A name that compositors match their rules on (Niri's `layer-rule`s), such as `myapp-panel`.
    pub namespace: String,
    /// Whether the surface shows what is behind it wherever its GUI draws nothing, rather than the theme's background
    /// color: for a surface of separate parts, such as a stack of notification bubbles, whose root has no surface
    /// role and whose parts each have one (such as [`SurfaceRole::POPUP`](frit::SurfaceRole::POPUP)). The
    /// pointer goes through the transparent parts to what is shown there ([`Gui::input_region`] says which they are).
    /// Where the GPU can't make the surface transparent (wgpu's GL backend), it is filled with the background color
    /// and takes the pointer everywhere.
    pub transparent: bool,
}

impl LayerOptions {
    /// A surface on `layer` with the given namespace, anchored nowhere (centered), sized to fit its GUI, taking no
    /// keyboard input, and opaque.
    pub fn new(layer: Layer, namespace: impl Into<String>) -> Self {
        LayerOptions {
            layer,
            anchor: Anchor::empty(),
            size: FixedSize::new(None, None),
            exclusive_zone: ExclusiveZone::None,
            margin: LogicalSideOffsets::zero(),
            keyboard: KeyboardInteractivity::None,
            namespace: namespace.into(),
            transparent: false,
        }
    }
    /// Sets the edges the surface is attached to (see [`anchor`](Self::anchor)).
    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = anchor;
        self
    }
    /// Sets the width and height, in logical pixels.
    pub fn size(mut self, size: LogicalSize) -> Self {
        self.size = FixedSize::new(Some(size.width), Some(size.height));
        self
    }
    /// Sets the width alone, in logical pixels, such as that of a panel stretched along a side of the output.
    pub fn width(mut self, width: i32) -> Self {
        self.size.width = Some(width);
        self
    }
    /// Sets the height alone, in logical pixels, such as that of a panel stretched along the top of the output.
    pub fn height(mut self, height: i32) -> Self {
        self.size.height = Some(height);
        self
    }
    /// Sets whether the surface reserves space along its edge. The default is [`ExclusiveZone::None`].
    pub fn exclusive_zone(mut self, zone: ExclusiveZone) -> Self {
        self.exclusive_zone = zone;
        self
    }
    /// Sets the margins from the anchored edges, in logical pixels.
    pub fn margin(mut self, margin: LogicalSideOffsets) -> Self {
        self.margin = margin;
        self
    }
    /// Sets whether the surface takes the keyboard focus (see [`keyboard`](Self::keyboard)). The default is
    /// [`KeyboardInteractivity::None`].
    pub fn keyboard(mut self, keyboard: KeyboardInteractivity) -> Self {
        self.keyboard = keyboard;
        self
    }
    /// Sets whether the surface shows what is behind it where its GUI draws nothing (see
    /// [`transparent`](Self::transparent)). The default is `false`.
    pub fn transparent(mut self, transparent: bool) -> Self {
        self.transparent = transparent;
        self
    }
}
