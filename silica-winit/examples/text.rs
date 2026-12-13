//! Several long paragraphs in a scroll area with a vertical scrollbar, after a line in many scripts.
//!
//! Run it with:
//!
//! ```sh
//! cargo run -p silica-winit --example text
//! ```
//!
//! The built-in fonts (Inter) cover Latin, Greek and Cyrillic. With system fonts, the characters they lack are drawn
//! in fonts from the system, loaded as they are needed:
//!
//! ```sh
//! cargo run -p silica-winit --example text --features system
//! ```
//!
//! With the `complex-scripts` feature too, lines in Thai, Khmer, Lao and Myanmar text break between words.
//!
//! Open (Ctrl+O) shows another text file in place of the paragraphs. So does dropping a file on the window from a
//! file manager, on X11, Windows and macOS (winit reports no file drops on Wayland): Open is its keyboard alternative.

use std::path::{Path, PathBuf};

use silica_app::WindowOptions;
use silica_gui::*;
use silica_winit::run;

/// Text in several scripts, and symbols and emoji, most of which the built-in fonts lack.
const SCRIPTS: &str = "Καλημέρα · Здравствуйте · こんにちは · 你好 · 안녕하세요 · مرحبا · नमस्ते · สวัสดี · ✓ ★ ♫ ∑ · 🎉🙂";

/// Shows the text of the file at `path` in `label`, or why it can't.
fn show_file(gui: &mut Gui, label: WidgetId<Label>, path: &Path) {
    let text = match std::fs::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) => format!("Couldn't open {}: {error}", path.display()),
    };
    label.set_text(gui, &text);
}

fn build_gui(gui: &mut Gui) -> NodeId {
    let scripts = Label::builder(SCRIPTS).font(FontRole::HEADING).build(gui);
    // Vertically, the scroll area measures its content unbounded, so the label can be as tall as its text. The text
    // wraps to the window's width.
    let label = Label::builder(include_str!("ipsum.txt")).build(gui);
    // The builder returns the scroll area's frame, holding the content and the scrollbar. It is the root, so it fills
    // the window, and its frame merges with the window's edges. It pads its content, which scrolls with the padding.
    let content = Gui::column()
        .gap(MetricRole::SPACING_UNRELATED)
        .child(scripts)
        .child(label)
        .build(gui);
    // Open asks for a file in the platform's file dialog, and shows it in place of the paragraphs.
    let open = Command::builder("Open")
        .icon(IconRole::DOCUMENT_OPEN)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::O))
        .build(gui, move |mut context| {
            FileDialog::open_builder("Open")
                .filter("Text files", &["*.txt", "*.md", "*.rs"])
                .show(context.gui(), move |mut context, path| {
                    if let Some(path) = path {
                        show_file(context.gui(), label, &path);
                    }
                });
        });
    gui.set_app_actions([open]);
    // A file dropped on the scroll area is shown too. Dropping files does what Open does, so Open is the drop target's
    // keyboard alternative.
    ScrollArea::builder()
        .child(content)
        .vertical_scroll()
        .drop_target(DropTarget::files(open, move |mut context, paths: Vec<PathBuf>| {
            if let Some(path) = paths.first() {
                show_file(context.gui(), label, path);
            }
        }))
        .build(gui)
        .into()
}

fn main() {
    let options = WindowOptions::new("Text Example").size(LogicalSize::new(640, 480));
    // With the `system` feature, the app connects to the system's fonts, and the built-in themes use them for the
    // characters their own fonts lack. Without it, those characters are drawn as boxes.
    #[cfg(feature = "system")]
    let system_fonts = Some(SystemFonts::new());
    #[cfg(not(feature = "system"))]
    let system_fonts = None;
    run(options, Themes::built_in_with(system_fonts.as_ref()), (), build_gui);
}
