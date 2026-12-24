//! An editor of Markdown: the text on one side, and what it shows on the other, which follows each key.
//!
//! Run it with:
//!
//! ```sh
//! cargo run -p frit-markdown --example markdown
//! ```
//!
//! Open (Ctrl+O) shows a file. Play (Ctrl+P) lets the text arrive piece by piece, as an answer from a server would:
//! what is shown already stays as it is, so it can be selected and scrolled meanwhile.

use std::time::Duration;

use frit::*;
use frit_markdown::{Markdown, MarkdownExt};
use frit_winit::{App, AppContext, WindowOptions};

/// How often a piece of the text arrives while it is played.
const INTERVAL: Duration = Duration::from_millis(30);
/// How many characters a piece has.
const PIECE: usize = 6;

struct Notes {
    text: String,
    /// How many bytes of the text have arrived, while it is played.
    arrived: Option<usize>,
    /// What the line at the bottom says.
    status: String,
}

impl Notes {
    fn shown_text(&self) -> &str {
        &self.text[..self.arrived.unwrap_or(self.text.len())]
    }
    fn set_text(&mut self, text: String) {
        self.text = text;
        self.arrived = None;
    }
    /// Lets the next piece arrive, if the text is played.
    fn receive(&mut self) {
        if let Some(arrived) = self.arrived {
            let rest = self.text[arrived..].char_indices();
            self.arrived = rest.map(|(index, _)| arrived + index).nth(PIECE);
        }
    }
}

fn build_gui(gui: &mut Gui) -> NodeId {
    // It fills its pane, and scrolls once the text doesn't fit.
    let source = TextField::builder("Markdown")
        .multi_line(3)
        .code()
        .build(gui, |mut context, text| context.app::<Notes>().set_text(text));
    source.follow(gui, |notes: &Notes| notes.text.clone());

    // Opening a link is up to the app. This one goes to the sections of the text, and only says where others lead.
    let markdown = Markdown::builder("").build(gui, |mut context, address| {
        let markdown = context.widget();
        let status = match address.strip_prefix('#') {
            Some(name) if markdown.reveal_section(context.gui(), name) => format!("Went to {address}"),
            Some(_) => format!("There is no section {address}"),
            None => format!("Opened {address}"),
        };
        context.app::<Notes>().status = status;
    });
    markdown.follow(gui, |notes: &Notes| notes.shown_text().to_string());
    // Its text can be selected as that of one document.
    let document = Document::builder("Preview").child(markdown).build(gui);
    let preview = ScrollArea::builder().child(document).vertical_scroll().build(gui);
    let panes = Splitter::builder("Markdown", source, preview)
        .pane_width(380)
        .pane_height(200)
        .grow()
        .build(gui);
    let status = Label::builder("").color(ColorRole::FOREGROUND_DIM).build(gui);
    status.follow(gui, |notes: &Notes| notes.status.clone());

    let open = Command::builder("Open")
        .icon(IconRole::DOCUMENT_OPEN)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::O))
        .build(gui, |mut context| {
            FileDialog::open_builder("Open")
                .filter("Markdown", &["*.md"])
                .show(context.gui(), |mut context, path| {
                    let Some(path) = path else {
                        return;
                    };
                    let notes = context.app::<Notes>();
                    match std::fs::read_to_string(&path) {
                        Ok(text) => notes.set_text(text),
                        Err(error) => notes.status = format!("Couldn't open {}: {error}", path.display()),
                    }
                });
        });
    let play = Command::builder("Play")
        .icon(IconRole::VIEW_REFRESH)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::P))
        .build(gui, |mut context| context.app::<Notes>().arrived = Some(0));
    gui.set_app_actions([open, play]);
    Gui::column()
        .gap(MetricRole::SPACING_UNRELATED)
        .child(panes)
        .child(status)
        .build(gui)
}

impl App for Notes {
    type Message = ();

    fn start(&mut self, context: &mut AppContext<Self>) {
        let options = WindowOptions::new("Markdown Example").size(LogicalSize::new(960, 640));
        context.open_window(&options, build_gui);
        context.add_timer(INTERVAL, |notes, _| {
            notes.receive();
            Some(INTERVAL)
        });
    }
    fn message(&mut self, _context: &mut AppContext<Self>, (): ()) {}
}

fn main() {
    let text = std::env::args().nth(1).map(std::fs::read_to_string);
    let text = text.unwrap_or_else(|| Ok(include_str!("sample.md").to_string()));
    let notes = Notes {
        text: text.expect("the file can be read"),
        arrived: None,
        status: "Open a link to see where it leads.".to_string(),
    };
    frit_winit::run_app(Themes::built_in(), notes);
}
