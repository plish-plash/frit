//! List views: the same items as rows and as a grid, side by side in a splitter, with commands that add an item and
//! remove the selected ones, and notes below them in another splitter.
//!
//! Run it with:
//!
//! ```sh
//! cargo run -p silica-winit --example list
//! ```
//!
//! It shows how to:
//! - build a list from items of the app's own type, with a function that makes each item's content;
//! - select several items with Ctrl+click (Command+click on macOS), Shift+click and the arrow keys;
//! - lay out a list as a grid, which fits as many items to a row as the width allows (resize the window);
//! - change the items through the list's handle, which keeps the selection on the same items;
//! - put an app-wide command in the app action bar, and commands on the selected items in the list's selection action
//!   bar, enabled while something is selected, with a split button for a command and its variation, and show a command
//!   whose icon is clear enough as the icon alone;
//! - activate an item with a double-click or Enter;
//! - drag the selected planets into the notes, which inserts their names where they are dropped, with Copy (Ctrl+C) and
//!   paste as the keyboard's way to do the same;
//! - share the space between two panes with a splitter, side by side or stacked;
//! - frame lists that stand among other controls with a panel.

use silica_app::WindowOptions;
use silica_gui::*;
use silica_winit::run;

/// The names the list starts with.
const PLANETS: [&str; 8] = [
    "Mercury", "Venus", "Earth", "Mars", "Jupiter", "Saturn", "Uranus", "Neptune",
];

/// The app's state: how many items it has added, to name the next one.
#[derive(Default)]
struct App {
    added: usize,
}

/// The text of planets copied or dragged out of the list: their names, one to a line.
fn names_text(names: &[&String]) -> String {
    names.iter().map(|name| name.as_str()).collect::<Vec<_>>().join("\n")
}

fn build_gui(gui: &mut Gui) -> NodeId {
    let status = Label::builder("Select some planets. Ctrl+click and Shift+click select several.").build(gui);
    // Each item's content is built by the function given to the builder, here a label with the item's name. The list
    // puts it in a row that draws the selection.
    let rows = ListView::multiple_builder("Planets", |gui, name: &String| Label::builder(name).build(gui).into())
        .items(PLANETS.map(String::from))
        .grow()
        .on_activated(move |mut context, index| {
            let list = context.widget();
            let gui = context.gui();
            let name = list.item(gui, index).unwrap_or_default();
            status.set_text(gui, &format!("Opened {name}."));
        })
        .build(gui, move |mut context, selected| {
            let text = format!("{} selected.", selected.len());
            status.set_text(context.gui(), &text);
        });
    // The same items as a grid of equal cells, centered, at least 24 grid units wide.
    let grid = ListView::builder("Planet grid", |gui, name: &String| {
        Label::builder(name).align(TextAlign::Center).build(gui).into()
    })
    .items(PLANETS.map(String::from))
    .layout(ListLayout::Grid { cell_width: 24 })
    .grow()
    .build(gui, move |mut context, index| {
        let list = context.widget();
        let gui = context.gui();
        let name = list.item(gui, index).unwrap_or_default();
        status.set_text(gui, &format!("{name} selected in the grid."));
    });

    // Adding acts on the app, so it goes in the app action bar, which shows it as its icon in the title bar or along
    // the top of the window. Its handler changes the lists through their handles. It makes something new, so its
    // command has the create role, which colors its button.
    let add = Command::builder("Add Planet")
        .icon(IconRole::LIST_ADD)
        .role(CommandRole::CREATE)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::N))
        .build(gui, move |mut context| {
            let app = context.app::<App>();
            app.added += 1;
            let name = format!("Planet {}", app.added);
            let gui = context.gui();
            let len = rows.len(gui);
            rows.insert(gui, len, name.clone());
            grid.insert(gui, len, name);
        });
    gui.set_app_actions([add]);
    // Removing acts on the selected items, so it goes in the list's selection action bar, above the list, which
    // enables it only while something is selected. It is destructive, so its command has the delete role, and its
    // button is red.
    let remove = Command::builder("Remove")
        .icon(IconRole::EDIT_DELETE)
        .role(CommandRole::DELETE)
        .shortcut(Shortcut::new(Modifiers::NONE, Key::Delete))
        .build(gui, move |mut context| {
            let gui = context.gui();
            // From the last, so that the indices still to remove don't move.
            for index in rows.selected_indices(gui).into_iter().rev() {
                rows.remove(gui, index);
                grid.remove(gui, index);
            }
            status.set_text(gui, "Removed.");
        });
    // Removing the other planets is a variation of Remove, so the two share a split button: Remove runs when the button
    // is clicked, and the arrow beside it lists Remove Others.
    let remove_others = Command::builder("Remove Others")
        .role(CommandRole::DELETE)
        .build(gui, move |mut context| {
            let gui = context.gui();
            for index in (0..rows.len(gui)).rev() {
                if !rows.is_index_selected(gui, index) {
                    rows.remove(gui, index);
                    grid.remove(gui, index);
                }
            }
            status.set_text(gui, "Removed the others.");
        });
    // Copy puts the selected planets' names on the clipboard, to paste in the notes. Dragging them onto the notes does
    // the same with the pointer, and Copy is how to do it from the keyboard: a list's items can be dragged only with
    // such a command. Its icon says what it does as well as its name, so its button shows the icon alone, with the name
    // as its tooltip and accessible name (menus still show both).
    let copy = Command::builder("Copy")
        .icon_only(IconRole::EDIT_COPY)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::C))
        .build(gui, move |mut context| {
            let gui = context.gui();
            let names: Vec<String> = rows
                .selected_indices(gui)
                .into_iter()
                .filter_map(|index| rows.item(gui, index))
                .collect();
            let text = names_text(&names.iter().collect::<Vec<_>>());
            gui.clipboard().set_text(&text);
        });
    rows.set_selection_actions(gui, [copy.into(), ActionBarItem::split(remove, [remove_others])]);
    rows.set_drag(gui, copy, |names| DragData::new().with_text(names_text(names)));

    // A splitter between the lists: drag the divider, or just beside it (or focus it and use the arrow keys), to share
    // the width. The rows keep their width when the window is resized, like a sidebar.
    let lists = Splitter::builder("Planet list", rows, grid)
        .pane_width(240)
        .grow()
        .build(gui);
    // Below the lists, a field for notes, in a splitter whose panes are stacked: drag its divider to share the height.
    // The notes keep their height when the window is resized, and the lists take the change. Text fields take dropped
    // text, such as planets dragged from the list.
    let notes = TextField::builder("Notes")
        .multi_line(3)
        .text("Notes about the planets")
        .build(gui, |_, _| {});
    let panes = Splitter::builder("Notes", lists, notes)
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
    run(options, Themes::built_in(), App::default(), build_gui);
}
