//! An app with several windows on `frit-wayland`: a long dropdown list that extends past its window, a text field
//! whose title goes to the window manager, windows that open more windows, a list of files with a context menu, and a
//! modal dialog that blocks the window it belongs to and grows when it shows its details.
//!
//! - Event handlers can't open windows, so they send the app messages, which `App::message` acts on through the
//!   `AppContext`.
//! - New Window (Ctrl+N) is a command in the app action bar, in the title bar or along the top of the window.
//! - Add Files (Ctrl+O) is one of the file list's own actions, above it, after those on the selected files. It asks for
//!   files in the desktop's file dialog, through its portal.
//! - Delete (Delete) is a selection action of the file list, above it, and in the context menu the app gives the list:
//!   right-click a file, or press the Menu key or Shift+F10. Like the dropdown list, the menu can extend past the
//!   window. It asks for confirmation in a `Dialog`, which the backend shows in a modal window. (It only takes them off
//!   the list.)
//! - Rename (F2), another selection action, asks for the name in a form, a popover below its button or the file. It
//!   stays open and says why if the name can't be used. View opens a popover with the list's settings, whose dropdown
//!   list is a popup opened from a popup.
//! - Drag files out of the list to a file manager, a text editor or another window, or drop files onto it from a file
//!   manager, or onto a folder in it (which only prints them). Held near the top or bottom, they scroll it. Copy
//!   (Ctrl+C) and Cut (Ctrl+X), selection actions, put them on the clipboard, where a file manager can paste them, and
//!   Paste (Ctrl+V), one of the list's own actions, adds the files that are there and prints whether they were copied
//!   or cut. (It only lists them, so files cut from a file manager stay where they are.)
//! - Selected text in the field is the primary selection: paste it into another app with a middle click.
//! - Escape cancels a dialog, or quits from a window.
//!
//! Run it with `cargo run -p frit-wayland --example windows`. The same app runs on `frit-winit` by calling its
//! `run_app`, with one window and the dropdown list kept inside it.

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
