//! Long lists: a log of 100,000 messages of different lengths, and a grid of as many cells, whose width can be changed.
//! A list has rows only for the items in view, so both open at once, however long they are.
//!
//! Run it with:
//!
//! ```sh
//! cargo run -p silica-winit --example long_lists
//! ```
//!
//! It shows how to:
//! - show items whose rows differ in height;
//! - scroll a list to an item, with the selection on it;
//! - keep a log scrolled to its end while messages are added: scroll it there first;
//! - give a grid the least width of its cells, and change it.

use silica_app::WindowOptions;
use silica_gui::*;
use silica_winit::run;

const COUNT: usize = 100_000;

/// The text of a message: from one to a few lines long.
fn message(index: usize) -> String {
    let detail = "and something to say about it, ".repeat(index * 7 % 5);
    format!("{index}: something happened, {detail}as it does.")
}

fn build_gui(gui: &mut Gui) -> NodeId {
    // Rows are built when they come into view, and any number of times, so the function only shows its item.
    let log = ListView::builder("Log", |gui, text: &String| Label::builder(text).build(gui).into())
        .items((0..COUNT).map(message))
        .grow()
        .build(gui, |_, _| {});
    // Cells are at least this many grid units wide, and share what is left of each line.
    const CELL_WIDTH: i32 = 20;
    let grid = ListView::builder("Numbers", |gui, number: &usize| {
        let icon = Icon::builder(IconRole::EDIT_COPY).build(gui);
        let name = Label::builder(&number.to_string()).ellipsize().build(gui);
        Gui::column()
            .cross_align(Align::Center)
            .gap(MetricRole::SPACING_RELATED)
            .child(icon)
            .child(name)
            .build(gui)
    })
    .items(0..COUNT)
    .layout(ListLayout::Grid { cell_width: CELL_WIDTH })
    .grow()
    .build(gui, |_, _| {});

    let add = Command::builder("Add Message").build(gui, move |mut context| {
        let gui = context.gui();
        let len = log.len(gui);
        log.insert(gui, len, message(len));
    });
    // Selecting an item from code doesn't scroll to it, so the list is asked to show it too.
    let middle = Command::builder("Show the Middle").build(gui, move |mut context| {
        let gui = context.gui();
        let middle = log.len(gui) / 2;
        log.set_selected_index(gui, Some(middle));
        log.reveal_item(gui, middle);
        grid.set_selected_index(gui, Some(COUNT / 2));
        grid.reveal_item(gui, COUNT / 2);
    });
    let actions = ActionBar::builder().command(add).command(middle).build(gui);
    let width = Slider::builder("Cell width", 12.0..=60.0)
        .value(CELL_WIDTH as f64)
        .grow()
        .build(gui, move |mut context, width| {
            let cell_width = width.round() as i32;
            grid.set_layout(context.gui(), ListLayout::Grid { cell_width });
        });
    let bar = Gui::row()
        .gap(MetricRole::SPACING_UNRELATED)
        .child(actions)
        .child(width)
        .build(gui);
    let lists = Splitter::builder("Log", log, grid).pane_width(300).grow().build(gui);
    Gui::column()
        .gap(MetricRole::SPACING_UNRELATED)
        .child(bar)
        .child(lists)
        .build(gui)
}

fn main() {
    let options = WindowOptions::new("Long Lists").size(LogicalSize::new(640, 480));
    run(options, Themes::built_in(), (), build_gui);
}
