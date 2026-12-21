//! A table of files, as in a file manager's details view, which can also be shown as a plain list or a grid.
//!
//! Run it with:
//!
//! ```sh
//! cargo run -p frit-winit --example table
//! ```
//!
//! It shows how to:
//! - give a list view columns: what their cells show, which of them can be sorted by, and which takes the space the
//!   others leave;
//! - keep folders before files, whichever column the list is sorted by;
//! - switch one list between a table, rows and a grid, which keeps the selection, the order and the commands;
//! - add an item to a sorted list, and put it in its place;
//! - hear how the user sorted the list and resized the columns, to remember it;
//! - show the selected file's details in a pane beside the list, or below it in a tall window, only while one file is
//!   selected. The pane follows the list's selection, so it is right however the selection changed: by the user, or by
//!   the app, which adds a file and selects it.

use std::cmp::Ordering;

use frit::*;
use frit_app::WindowOptions;
use frit_winit::run;

/// A file or a folder, with made-up details.
#[derive(Clone, PartialEq)]
struct File {
    name: String,
    folder: bool,
    /// In kilobytes.
    size: u64,
    /// In days before today.
    age: u32,
}

impl File {
    fn new(name: &str, size: u64, age: u32) -> Self {
        File {
            name: name.to_string(),
            folder: false,
            size,
            age,
        }
    }
    fn folder(name: &str, age: u32) -> Self {
        File {
            folder: true,
            ..Self::new(name, 0, age)
        }
    }
    fn kind(&self) -> &'static str {
        match self.name.rsplit_once('.') {
            _ if self.folder => "Folder",
            Some((_, "md" | "txt")) => "Text document",
            Some((_, "png" | "jpg")) => "Picture",
            Some((_, "ogg")) => "Audio",
            _ => "File",
        }
    }
    fn size_text(&self) -> String {
        match self.size {
            _ if self.folder => String::new(),
            size if size >= 1000 => format!("{}.{} MB", size / 1000, size / 100 % 10),
            size => format!("{size} KB"),
        }
    }
    fn age_text(&self) -> String {
        match self.age {
            0 => "Today".to_string(),
            1 => "Yesterday".to_string(),
            days => format!("{days} days ago"),
        }
    }
    fn by_name(a: &File, b: &File) -> Ordering {
        a.name.to_lowercase().cmp(&b.name.to_lowercase())
    }
}

/// The files the list starts with, and enough photos that it scrolls.
fn files() -> Vec<File> {
    let mut files = vec![
        File::folder("Music", 40),
        File::folder("Documents", 2),
        File::folder("Old projects", 700),
        File::new("notes.md", 4, 0),
        File::new("Letter to the council about the crossing.txt", 12, 9),
        File::new("voice memo.ogg", 2350, 1),
        File::new("README", 2, 365),
    ];
    files.extend((1..=200).map(|number| {
        File::new(
            &format!("photo {number:03}.jpg"),
            900 + number * 37 % 4100,
            (number * 13 % 90) as u32,
        )
    }));
    files
}

/// A page, for files, and a folder. An app for the Linux desktop would show the icon theme's.
const FILE_SVG: &[u8] = br##"<svg width="16" height="16" xmlns="http://www.w3.org/2000/svg">
  <path d="M3.5,1.5 H10 L12.5,4 V14.5 H3.5 Z" fill="#fafafa" stroke="#888"/>
</svg>"##;
const FOLDER_SVG: &[u8] = br##"<svg width="16" height="16" xmlns="http://www.w3.org/2000/svg">
  <path d="M1.5,3.5 H6 L7.5,5 H14.5 V13.5 H1.5 Z" fill="#e8c46a" stroke="#a08440"/>
</svg>"##;

/// A function that builds a file's icon and name: the first column's cell, and the whole row when the files are shown
/// as rows. The images are parsed once, and every row shows the same ones.
fn name_cell() -> impl Fn(&mut Gui, &File) -> NodeId + Clone {
    let file_icon = Image::from_svg(FILE_SVG).expect("a valid SVG");
    let folder_icon = Image::from_svg(FOLDER_SVG).expect("a valid SVG");
    move |gui, file| {
        let image = if file.folder { &folder_icon } else { &file_icon };
        let icon = Picture::decorative_builder(image.clone()).build(gui);
        let name = Label::builder(&file.name).ellipsize().grow().build(gui);
        Gui::row()
            .gap(MetricRole::SPACING_RELATED)
            .cross_align(Align::Center)
            .grow()
            .child(icon)
            .child(name)
            .build(gui)
    }
}

/// How many files the app has added, to name the next one.
#[derive(Default)]
struct App {
    added: usize,
}

fn build_gui(gui: &mut Gui) -> NodeId {
    let status = Label::builder("Click a heading to sort, and drag between two to resize.").build(gui);
    let name_cell = name_cell();
    // A cell's content comes from a function that builds it, or just from its text. A column is sorted by a comparison
    // of the items, not of what its cells show: "900 KB" comes before "1.2 MB".
    let columns = [
        Column::new("Name", name_cell.clone())
            .width(50)
            .grow()
            .sort_by(File::by_name),
        Column::text("Size", File::size_text)
            .align_end()
            .sort_by(|a: &File, b| a.size.cmp(&b.size)),
        Column::text("Modified", File::age_text)
            .width(30)
            .sort_by(|a: &File, b| b.age.cmp(&a.age)),
        Column::text("Kind", |file: &File| file.kind().to_string()).width(32),
    ];
    // The details of the selected file.
    let details =
        [FontRole::HEADING, FontRole::BODY, FontRole::BODY].map(|font| Label::builder("").font(font).build(gui));
    let pane = Gui::column()
        .gap(MetricRole::SPACING_RELATED)
        .children(details.map(NodeId::from))
        .build(gui);
    let list = ListView::multiple_builder("Files", name_cell)
        .columns(columns)
        .layout(ListLayout::Table)
        .items(files())
        .group_order(|a, b| b.folder.cmp(&a.folder))
        .sort(Sort::ascending(0))
        .on_sorted(move |mut context, sort| {
            // An app would save this, and the widths below, with its settings.
            status.set_text(
                context.gui(),
                &format!("Sorted by column {}, {:?}.", sort.column, sort.direction),
            );
        })
        .on_columns_resized(move |mut context, widths| {
            status.set_text(context.gui(), &format!("The columns are {widths:?} pixels wide."));
        })
        // Columns need some room: the details pane gives way for it.
        .min_width(50)
        .min_height(40)
        .build(gui, move |mut context, selected| {
            status.set_text(context.gui(), &format!("{} selected.", selected.len()));
        });
    // At the right of a wide window, and at the bottom of a tall one, with a size for each.
    let splitter = Splitter::builder("Details", list, pane)
        .direction(SplitDirection::Automatic)
        .sized_pane(SplitPane::Second)
        .pane_width(180)
        .pane_height(120)
        .pane_shown(false)
        .on_moved(move |mut context, size| {
            status.set_text(context.gui(), &format!("The details pane's size is {size:?}."));
        })
        .grow()
        .build(gui);
    // The pane is shown only while one file is selected, and changes only when another one is.
    let selected = move |gui: &Gui| match list.selected_indices(gui).as_slice() {
        [index] => Some(*index),
        _ => None,
    };
    gui.follow_changes(
        pane,
        move |gui, _: &App| list.item(gui, selected(gui)?),
        move |gui, _, file: &Option<File>| {
            splitter.set_pane_shown(gui, file.is_some());
            if let Some(file) = file {
                let texts = [&file.name, file.kind(), &file.age_text()];
                for (label, text) in details.into_iter().zip(texts) {
                    label.set_text(gui, text);
                }
            }
            // The pane may have opened over the file.
            if let Some(index) = selected(gui) {
                list.reveal_item(gui, index);
            }
        },
    );

    let add = Command::builder("Add File")
        .icon(IconRole::LIST_ADD)
        .role(CommandRole::CREATE)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::N))
        .build(gui, move |mut context| {
            let app = context.app::<App>();
            app.added += 1;
            let file = File::new(&format!("new file {}.txt", app.added), 1, 0);
            let gui = context.gui();
            // It goes at the end, and then to its place. The selection stays on it as it moves.
            let end = list.len(gui);
            list.insert(gui, end, file);
            list.set_selected_indices(gui, [end]);
            list.sort_items(gui);
            if let Some(index) = list.selected_indices(gui).first() {
                list.reveal_item(gui, *index);
            }
        });
    gui.set_app_actions([add]);

    // One list in each of its layouts.
    let layouts = [
        (ListLayout::Table, "Table"),
        (ListLayout::Rows, "Rows"),
        (ListLayout::Grid { cell_width: 40 }, "Grid"),
    ];
    let layout = SegmentedControl::builder("View", layouts).build(gui, move |mut context, layout| {
        list.set_layout(context.gui(), layout);
    });
    let top = Gui::row()
        .gap(MetricRole::SPACING_RELATED)
        .cross_align(Align::Center)
        .child(Label::builder("View as").build(gui))
        .child(layout)
        .build(gui);
    Gui::column()
        .gap(MetricRole::SPACING_UNRELATED)
        .child(top)
        .child(splitter)
        .child(status)
        .build(gui)
}

fn main() {
    let options = WindowOptions::new("Table Example").size(LogicalSize::new(680, 480));
    run(options, Themes::built_in(), App::default(), build_gui);
}
