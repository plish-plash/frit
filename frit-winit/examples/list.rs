//! A list view: a log of 100,000 messages, with notes below it to collect messages in.
//!
//! Run it with:
//!
//! ```sh
//! cargo run -p frit-winit --example list
//! ```
//!
//! It shows how to:
//! - build a list from items of the app's own type, with a function that makes each item's content, here in rich text;
//! - show any number of items, whose rows differ in height: only the rows in view are built, so the list opens at once;
//! - select several items with Ctrl+click (Command+click on macOS), Shift+click and the arrow keys;
//! - put commands on the selected items in the list's selection action bar, where they are enabled while something is
//!   selected, with a split button for a command and its variation;
//! - drag the selected items into a text field, with Copy and Paste as the keyboard's way to do the same;
//! - change the items through the list's handle, and scroll to one: a list scrolled to its end stays there as items are
//!   added;
//! - stack two panes in a splitter, so that dragging the line between them shares the height.
//!
//! The `table` example shows the other ways to lay out a list: a table with columns, and a grid.

use frit::*;
use frit_app::WindowOptions;
use frit_winit::run;

/// What happens in the log, over and over.
const EVENTS: [&str; 7] = [
    "Opened notes.md.",
    "Saved notes.md.",
    "The server didn't answer, so changes are kept on this computer until it does.",
    "Connected.",
    "Sent 3 changes to the server.",
    "Another computer changed notes.md at the same time. Both versions were kept, the other one in a file beside it, so \
     that nothing is lost.",
    "Closed notes.md.",
];

/// A message in the log.
#[derive(Clone)]
struct Message {
    number: usize,
    text: &'static str,
}

impl Message {
    fn new(number: usize) -> Self {
        Message {
            number,
            text: EVENTS[number % EVENTS.len()],
        }
    }
    /// The content of the message's row. Rows are built when they come into view, and any number of times, so this only
    /// shows the message.
    fn row(gui: &mut Gui, message: &Message) -> NodeId {
        let label = Label::builder("").build(gui);
        let number = format!("{}  ", message.number);
        let dim = SpanStyle::color(ColorRole::FOREGROUND_DIM);
        label.set_rich_text(gui, [(number.as_str(), dim), (message.text, SpanStyle::default())]);
        label.into()
    }
}

/// The text of messages copied or dragged out of the log: one to a line.
fn messages_text<'a>(messages: impl IntoIterator<Item = &'a Message>) -> String {
    (messages.into_iter())
        .map(|message| format!("{}  {}\n", message.number, message.text))
        .collect()
}

/// The app's state: the number of the next message.
struct App {
    next: usize,
}

fn build_gui(gui: &mut Gui) -> NodeId {
    let status = Label::builder("Select messages, and drag them into the notes below.").build(gui);
    let log = ListView::multiple_builder("Log", Message::row)
        .items((1..=100_000).map(Message::new))
        .grow()
        .build(gui, move |mut context, selected| {
            status.set_text(context.gui(), &format!("{} selected.", selected.len()));
        });
    let selected_messages = move |gui: &Gui| -> Vec<Message> {
        let selected = log.selected_indices(gui);
        selected.into_iter().filter_map(|index| log.item(gui, index)).collect()
    };

    // Commands on the selected items go in the list's selection action bar, above the list.
    //
    // Copy puts the messages on the clipboard, to paste in the notes. Dragging them there does the same with the
    // pointer, and Copy is how to do it from the keyboard: a list's items can be dragged only with such a command. Its
    // icon is clear without its name, so its button shows the icon alone, with the name as its tooltip.
    let copy = Command::builder("Copy")
        .icon_only(IconRole::EDIT_COPY)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::C))
        .build(gui, move |mut context| {
            let gui = context.gui();
            let text = messages_text(&selected_messages(gui));
            gui.clipboard().set_text(&text);
        });
    log.set_drag(gui, copy, |messages| {
        DragData::new().with_text(messages_text(messages.iter().copied()))
    });
    // Removing is destructive, so its command has the delete role, and its button is red.
    let remove = Command::builder("Remove")
        .icon(IconRole::EDIT_DELETE)
        .role(CommandRole::DELETE)
        .shortcut(Shortcut::new(Modifiers::NONE, Key::Delete))
        .build(gui, move |mut context| {
            let gui = context.gui();
            let Some(first) = log.selected_indices(gui).first().copied() else {
                return;
            };
            // Any number of messages can be selected, so the list gets the ones that stay, all at once, rather than
            // removing each (`remove`). It stays scrolled to about the same place.
            let kept: Vec<Message> = (0..log.len(gui))
                .filter(|index| !log.is_index_selected(gui, *index))
                .filter_map(|index| log.item(gui, index))
                .collect();
            log.set_items(gui, kept);
            status.set_text(gui, "Removed.");
            // The message after them is selected, so that the keyboard goes on from there.
            if let Some(last) = log.len(gui).checked_sub(1) {
                log.set_selected_indices(gui, [first.min(last)]);
            }
        });
    // Removing the other messages is a variation of Remove, so the two share a split button: Remove runs when the
    // button is clicked, and the arrow beside it lists Remove Others.
    let remove_others = Command::builder("Remove Others")
        .role(CommandRole::DELETE)
        .build(gui, move |mut context| {
            let gui = context.gui();
            let kept = selected_messages(gui);
            log.set_items(gui, kept);
            status.set_text(gui, "Removed the others.");
        });
    log.set_selection_actions(gui, [copy.into(), ActionBarItem::split(remove, [remove_others])]);

    // Commands on the whole log act on the app, so they go in the app action bar, along the top of the window (or in
    // the title bar, where the backend draws it).
    let add = Command::builder("Add Message")
        .icon(IconRole::LIST_ADD)
        .role(CommandRole::CREATE)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::N))
        .build(gui, move |mut context| {
            let app = context.app::<App>();
            let message = Message::new(app.next);
            app.next += 1;
            let gui = context.gui();
            status.set_text(gui, &format!("Added message {}.", message.number));
            log.insert(gui, log.len(gui), message);
        });
    let latest = Command::builder("Show Latest").build(gui, move |mut context| {
        let gui = context.gui();
        if let Some(last) = log.len(gui).checked_sub(1) {
            log.reveal_item(gui, last);
        }
    });
    gui.set_app_actions([add, latest]);

    // Text fields take dropped text, such as messages dragged from the log.
    let notes = TextField::builder("Notes").multi_line(3).build(gui, |_, _| {});
    // The notes keep their height when the window is resized, and the log takes the change.
    let panes = Splitter::builder("Notes", log, notes)
        .direction(SplitDirection::Stacked)
        .sized_pane(SplitPane::Second)
        .pane_height(120)
        .grow()
        .build(gui);
    Gui::column()
        .gap(MetricRole::SPACING_UNRELATED)
        .child(panes)
        .child(status)
        .build(gui)
}

fn main() {
    let options = WindowOptions::new("List Example").size(LogicalSize::new(640, 480));
    run(options, Themes::built_in(), App { next: 100_001 }, build_gui);
}
