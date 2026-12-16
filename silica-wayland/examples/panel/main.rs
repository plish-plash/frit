//! A desktop shell program on `silica-wayland`: a panel along the top of each output, and a notification bubble, on
//! layer surfaces.
//!
//! - The panel stretches across the output, and is as tall as its GUI, which is the space it reserves
//!   ([`ExclusiveZone::OwnSize`](silica_wayland::ExclusiveZone::OwnSize)). Its dropdown list opens below it, past the
//!   panel, on a surface of its own.
//! - Its content is a `bar` surface of the app's own, from a theme extension, drawn like a title bar and padded like
//!   one (by its `bar.padding` metric, `titlebar.padding`) rather than by `window.padding`, which is too much for a
//!   thin strip at the edge of the screen.
//! - A button for each window (made-up ones), with its app's icon from the icon theme and its title, shares the space
//!   between the dropdown and the clock: when the titles don't fit, the buttons are squeezed
//!   ([`Shrink::SqueezeOrDrop`](silica_gui::Shrink::SqueezeOrDrop)), the longest first, and their titles end in an
//!   ellipsis. Those that don't fit even then are dropped, and a [`MoreButton`](silica_gui::MoreButton) lists them. The
//!   active window's button is selected
//!   ([`set_selected`](silica_gui::WidgetId::<silica_gui::Button<silica_gui::ContentButton>>::set_selected)), and
//!   clicking another makes it the active one.
//! - The volume opens a popover of controls below the panel. The panel takes no keyboard focus, so that clicking it
//!   leaves the focus where it was, but it has the keyboard while the popover or the dropdown list is open.
//! - "Notify" opens a bubble in the top right corner, sized to fit its text, which closes when clicked or after five
//!   seconds, on a timer of the backend's.
//! - The clock is updated every second by a timer.
//! - It runs with `run_shell`, so it is told about outputs and doesn't exit when it has no surface.
//!
//! Run it with `cargo run -p silica-wayland --example panel` under a compositor with `wlr-layer-shell`, such as sway.

// Wayland exists only on Linux and the BSDs.
#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "netbsd",
    target_os = "openbsd"
))]
mod demo;

fn main() {
    #[cfg(any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    demo::main();
}
