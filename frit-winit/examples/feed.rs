//! A feed: a conversation of thousands of messages, with answers that arrive word by word.
//!
//! Run it with:
//!
//! ```sh
//! cargo run -p frit-winit --example feed
//! ```
//!
//! It shows how to:
//! - show items to read, which hold text to select, links and buttons, rather than items to select, as a list view
//!   does;
//! - keep the items in the app's state, and have the feed follow it: handlers only change the state;
//! - show an item that changes in the widgets it has, so that the text selected in it, the focus and what is expanded
//!   stay while more text arrives;
//! - keep in the item what should last when it scrolls out of view, such as whether its details are shown;
//! - follow the end while the user doesn't scroll away from it, and go there when they send something.

use std::{rc::Rc, time::Duration};

use frit::*;
use frit_winit::{App, AppContext, WindowOptions};

/// How often a word of an answer arrives.
const WORD_INTERVAL: Duration = Duration::from_millis(40);

const ANSWER: &str = "A feed shows items to read. Only those in view and some around them have widgets, so a long \
    conversation opens as fast as a short one.\n\nWhile this answer arrives, the feed stays at its end. Scroll up, and \
    it stays where you are instead; scroll back, and it follows the end again. Text you select stays selected as more \
    is added, and the message you select it in stays in place.\n\nThe details below are part of the item. Whether they \
    are shown is kept in the app's state, so it lasts when the message is out of view.";
const DETAILS: &str = "Read 3 files.\nFound 12 places to change.\nChanged them, and ran the tests: all of them passed.";

/// Something in the conversation.
#[derive(Clone, PartialEq, Eq)]
struct Entry {
    id: usize,
    kind: Kind,
}

#[derive(Clone, PartialEq, Eq)]
enum Kind {
    Question(String),
    Answer {
        text: String,
        details_shown: bool,
    },
    /// Asks the user for a permission, with what they chose.
    Request {
        allowed: Option<bool>,
    },
}

/// The app's state. The entries are shared with the feed, so that comparing and copying them all is fast.
struct Chat {
    entries: Vec<Rc<Entry>>,
    /// The rest of the answer that is arriving, the last word first.
    arriving: Vec<&'static str>,
}

impl Chat {
    fn new() -> Self {
        let mut chat = Chat {
            entries: Vec::new(),
            arriving: Vec::new(),
        };
        for number in 1..=1000 {
            chat.add(Kind::Question(format!("Question {number}: what is a feed for?")));
            // Answers of different lengths.
            let paragraphs: Vec<&str> = ANSWER
                .split(
                    "

",
                )
                .take(number % 3 + 1)
                .collect();
            chat.add(Kind::Answer {
                text: paragraphs.join("\n\n"),
                details_shown: false,
            });
        }
        chat
    }
    /// Entries are only added at the end, so an entry's ID is its index.
    fn add(&mut self, kind: Kind) {
        let id = self.entries.len();
        self.entries.push(Rc::new(Entry { id, kind }));
    }
    fn change(&mut self, id: usize, change: impl FnOnce(&mut Kind)) {
        change(&mut Rc::make_mut(&mut self.entries[id]).kind);
    }
    fn ask(&mut self, question: String) {
        self.add(Kind::Question(question));
        self.add(Kind::Request { allowed: None });
    }
    fn answer_request(&mut self, id: usize, allowed: bool) {
        self.change(id, |kind| *kind = Kind::Request { allowed: Some(allowed) });
        if allowed {
            self.add(Kind::Answer {
                text: String::new(),
                details_shown: false,
            });
            self.arriving = ANSWER.split_inclusive(' ').rev().collect();
        }
    }
    /// Adds the next word to the last answer.
    fn receive_word(&mut self) {
        let Some(word) = self.arriving.pop() else {
            return;
        };
        let last = self
            .entries
            .iter()
            .rposition(|entry| matches!(entry.kind, Kind::Answer { .. }));
        if let Some(id) = last {
            self.change(id, |kind| {
                if let Kind::Answer { text, .. } = kind {
                    text.push_str(word);
                }
            });
        }
    }
}

/// The text of a message, to select and copy.
fn document(gui: &mut Gui, name: &str, text: &str) -> (WidgetId<Document>, WidgetId<Paragraph<()>>) {
    let paragraph = Paragraph::builder([Span::from(text)]).build(gui, |_, _| {});
    let document = Document::builder(name).child(paragraph).build(gui);
    (document, paragraph)
}

fn build_entry(gui: &mut Gui, entry: &Rc<Entry>) -> FeedItem<Rc<Entry>> {
    let id = entry.id;
    let column = Gui::column().gap(MetricRole::SPACING_RELATED);
    match &entry.kind {
        Kind::Question(question) => {
            let heading = Label::builder("You").font(FontRole::HEADING).build(gui);
            let (document, _) = document(gui, "Question", question);
            let question = column.child(heading).child(document).build(gui);
            // Each question starts a new part of the conversation, so there is more space above it than between other
            // items: an empty node, and the gap below it.
            let space = Gui::column().build(gui);
            let node = Gui::column()
                .gap(MetricRole::SPACING_UNRELATED)
                .child(space)
                .child(question)
                .build(gui);
            // A question doesn't change, so it doesn't say how to show that.
            node.into()
        }
        Kind::Answer { text, details_shown } => {
            let (document, paragraph) = document(gui, "Answer", text);
            let output = Label::builder(DETAILS).font(FontRole::CODE).build(gui);
            let status = Label::builder("Done").color(ColorRole::FOREGROUND_DIM).build(gui);
            // The feed deletes items out of view, so whether the details are shown is kept in the entry.
            let details = Expander::builder("Tests")
                .status(status)
                .expanded(*details_shown)
                .child(output)
                .build(gui, move |mut context, shown| {
                    context.app::<Chat>().change(id, |kind| {
                        if let Kind::Answer { details_shown, .. } = kind {
                            *details_shown = shown;
                        }
                    });
                });
            // A title is plain text, or spans that each have a style, such as a command in the code font.
            details.set_rich_title(
                gui,
                [
                    ("Ran ", SpanStyle::default()),
                    ("cargo test --workspace", SpanStyle::code()),
                ],
            );
            let node = column.child(document).child(details).build(gui);
            // Words arrive many times a second. They are added to the paragraph there is.
            FeedItem::new(node).on_change(move |gui, entry: &Rc<Entry>| {
                if let Kind::Answer { text, details_shown } = &entry.kind {
                    paragraph.set_spans(gui, [Span::from(&**text)]);
                    details.set_expanded(gui, *details_shown);
                }
            })
        }
        // Once it is answered, it shows something else, so it is built again.
        Kind::Request { allowed: None } => {
            let label = Label::builder("May I read your files to answer that?").build(gui);
            let mut button = |label, allowed| {
                Button::builder(label).build(gui, move |mut context| {
                    context.app::<Chat>().answer_request(id, allowed);
                })
            };
            let (allow, deny) = (button("Allow", true), button("Deny", false));
            let buttons = Gui::row()
                .gap(MetricRole::SPACING_RELATED)
                .child(allow)
                .child(deny)
                .build(gui);
            column.child(label).child(buttons).build(gui).into()
        }
        Kind::Request { allowed: Some(allowed) } => {
            let text = if *allowed {
                "You allowed it."
            } else {
                "You didn't allow it."
            };
            Label::builder(text).color(ColorRole::FOREGROUND_DIM).build(gui).into()
        }
    }
}

fn build_gui(gui: &mut Gui) -> NodeId {
    let feed = Feed::builder("Conversation", build_entry)
        .follow_end()
        .grow()
        .build(gui);
    gui.follow_state(feed, move |gui, chat: &Chat| {
        feed.update_items(gui, chat.entries.iter().cloned(), |entry| &entry.id);
    });
    let prompt = TextField::builder("Ask")
        // Enter sends the question, and Shift+Enter starts a new line in it.
        .multi_line(1)
        // It grows with a long question, up to 8 lines, and then scrolls, so that it leaves room for the feed.
        .max_height(40)
        .on_submit(move |mut context, question| {
            if question.is_empty() {
                return;
            }
            context.app::<Chat>().ask(question);
            let field = context.widget();
            field.set_text(context.gui(), "");
            // Wherever the user was reading, they want to see the answer.
            feed.scroll_to_end(context.gui());
        })
        .build(gui, |_, _| {});
    let form = Form::builder().row(prompt).build(gui);
    Gui::column()
        .gap(MetricRole::SPACING_UNRELATED)
        .child(feed)
        .child(form)
        .build(gui)
}

impl App for Chat {
    type Message = ();

    fn start(&mut self, context: &mut AppContext<Self>) {
        let options = WindowOptions::new("Feed Example").size(LogicalSize::new(560, 520));
        context.open_window(&options, build_gui);
        context.add_timer(WORD_INTERVAL, |chat, _| {
            chat.receive_word();
            Some(WORD_INTERVAL)
        });
    }
    fn message(&mut self, _context: &mut AppContext<Self>, (): ()) {}
}

fn main() {
    frit_winit::run_app(Themes::built_in(), Chat::new());
}
