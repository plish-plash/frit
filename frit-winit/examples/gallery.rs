//! A showcase of the built-in widgets, on three pages:
//!
//! - **Controls**: buttons, and what their colors mean, choices, and values;
//! - **Text**: text fields, and the sizes of text;
//! - **Lists**: a tree, breadcrumbs and a table, in the panes of a splitter. They show the same things, so going
//!   somewhere in one takes the others there.
//!
//! The line at the bottom says what the last control used did.
//!
//! Run it with:
//!
//! ```sh
//! cargo run -p frit-winit --example gallery
//! ```
//!
//! The other examples show what there is too little room for here: `settings` is a more realistic app, and `icons`,
//! `list`, `table`, `tree` and `text` each show one kind of widget in full.

use std::{cell::Cell, rc::Rc};

use frit::*;
use frit_winit::{WindowOptions, run};

/// The label at the bottom of the window, which each handler changes. Handlers capture this id (it is `Copy`) and
/// change the label through the `Gui` they are given.
type Status = WidgetId<Label>;

/// Builds the tree bottom-up: each builder returns the id of its node, which is passed to its parent's `child`.
fn build_gui(gui: &mut Gui) -> NodeId {
    let status = Label::builder("Try the controls: each one says here what it did.")
        .ellipsize()
        .build(gui);
    let controls = controls_page(gui, status);
    let text = text_page(gui, status);
    let lists = lists_page(gui, status);
    // A tab bar always comes with its panel, which shows the active tab's page. It is as large as the largest page, so
    // the window keeps its size when the tab changes.
    let tabs = TabView::builder()
        .page("Controls", controls)
        .page("Text", text)
        .page("Lists", lists)
        .grow()
        .build(gui);
    Gui::column()
        .gap(MetricRole::SPACING_UNRELATED)
        .child(tabs)
        .child(status)
        .build(gui)
}

/// A page of groups, one above the other. Nothing here is a length: the theme spaces a layout by what each space
/// separates, and pads the panels.
fn page() -> LayoutBuilder {
    Gui::column().gap(MetricRole::SPACING_SECTION)
}

fn controls_page(gui: &mut Gui, status: Status) -> NodeId {
    let buttons = buttons(gui, status);
    let choices = choices(gui, status);
    let values = values(gui, status);
    // It grows, so the panels in it extend to the bottom of the page, where their frames merge with the page's.
    let row = Gui::row()
        .gap(MetricRole::SPACING_UNRELATED)
        .grow()
        .child(choices)
        .child(values)
        .build(gui);
    page().child(buttons).child(row).build(gui)
}

/// Push buttons, and the controls that look like them because they work like them.
fn buttons(gui: &mut Gui, status: Status) -> WidgetId<GroupBox> {
    let normal = Button::builder("Normal").grow().build(gui, move |mut context| {
        status.set_text(context.gui(), "Pressed Normal.");
    });
    // The default button, which Enter triggers, is a property of the window, so there is one.
    let default = Button::builder("Default").grow().build(gui, move |mut context| {
        status.set_text(context.gui(), "Pressed Default.");
    });
    gui.set_default_button(Some(default));
    let disabled = Button::builder("Disabled").grow().enabled(false).build(gui, |_| {});
    // Settings that don't need to be in view all the time go in a popover. They apply as they change.
    let view = PopoverButton::builder("View").build(gui, move |mut context| {
        let gui = context.gui();
        let zoom = Slider::builder("Zoom", 50.0..=200.0)
            .value(100.0)
            .step(1.0)
            .show_value(|zoom| format!("{zoom}%"))
            // Lengths in styles are in the theme's grid units: 40 units are 160 pixels in the built-in themes.
            .min_width(40)
            .build(gui, move |mut context, zoom| {
                status.set_text(context.gui(), &format!("Zoomed to {zoom}%."));
            });
        let columns = SpinBox::builder("Columns", 1.0..=8.0).build(gui, move |mut context, columns| {
            status.set_text(context.gui(), &format!("Columns: {columns}."));
        });
        Form::builder().row(zoom).row(columns).build(gui)
    });
    let first = Gui::row()
        .gap(MetricRole::SPACING_RELATED)
        .child(normal)
        .child(default)
        .child(disabled)
        .child(save_button(gui, status))
        .child(view)
        .build(gui);

    // Buttons are gray, but those of a command with a role, for the few actions worth telling apart at a glance, take
    // its color: making something new, sending something out of the app, a risky action and a destructive one.
    let command = |gui: &mut Gui, name: &'static str, role| {
        Command::builder(name).role(role).build(gui, move |mut context| {
            status.set_text(context.gui(), &format!("Ran {name}."));
        })
    };
    let create = command(gui, "Create", CommandRole::CREATE);
    let send = command(gui, "Send", CommandRole::SEND);
    let overwrite = command(gui, "Overwrite", CommandRole::WARNING);
    // A destructive action asks first, and Enter doesn't confirm it.
    let delete = Command::builder("Delete")
        .role(CommandRole::DELETE)
        .build(gui, move |mut context| {
            Dialog::confirmation_builder("Delete the Gallery?", "This can't be undone.", "Delete")
                .destructive()
                .show(context.gui(), move |mut context, response| {
                    let text = match response {
                        DialogResponse::Confirmed => "Deleted, or it would be if there were anything to delete.",
                        _ => "Didn't delete.",
                    };
                    status.set_text(context.gui(), text);
                });
        });
    let commands = [create, send, overwrite, delete];
    let second = Gui::row()
        .gap(MetricRole::SPACING_RELATED)
        // Each grows, so they share the width.
        .children(commands.map(|command| NodeId::from(Button::command_builder(command).grow().build(gui))))
        .build(gui);
    GroupBox::builder("Buttons").child(first).child(second).build(gui)
}

/// A split button, which runs its command, and whose arrow lists variations of it, each a command too.
fn save_button(gui: &mut Gui, status: Status) -> WidgetId<SplitButton> {
    let save = Command::builder("Save")
        .icon(IconRole::DOCUMENT_SAVE)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::S))
        .build(gui, move |mut context| status.set_text(context.gui(), "Saved."));
    // Save As asks where to save in the platform's file dialog. Its icon isn't built in, so without an icon theme that
    // has it, it falls back to Save's.
    let save_as = Command::builder("Save As")
        .icon(IconRole::DOCUMENT_SAVE_AS)
        .shortcut(Shortcut::new(Modifiers::COMMAND.with(Modifiers::SHIFT), Key::S))
        .build(gui, move |mut context| {
            FileDialog::save_builder("Save As")
                .file_name("Untitled.txt")
                .filter("Text", &["*.txt"])
                .show(context.gui(), move |mut context, path| {
                    let text = match path {
                        Some(path) => format!("Saved as {}.", path.display()),
                        None => "Didn't save.".to_string(),
                    };
                    status.set_text(context.gui(), &text);
                });
        });
    let export = Command::builder("Export").build(gui, move |mut context| {
        status.set_text(context.gui(), "Exported.");
    });
    SplitButton::builder(save).variations([save_as, export]).build(gui)
}

/// Controls for choosing among options, and a check box, for what is on or off.
fn choices(gui: &mut Gui, status: Status) -> WidgetId<GroupBox> {
    // Each option comes with its label, so an app's own type works, and it doesn't need to be displayable.
    let languages = [
        ("en", "English"),
        ("de", "Deutsch"),
        ("fr", "Français"),
        ("pl", "Polski"),
    ];
    let language = DropdownButton::builder("Language", languages).build(gui, move |mut context, code| {
        status.set_text(context.gui(), &format!("Language: {code}."));
    });
    // Segmented controls show a few options at once. With single selection, one is selected, like radio buttons; with
    // multiple selection, each is on or off on its own.
    let alignments = ["Left", "Center", "Right"].map(|alignment| (alignment, alignment));
    let alignment = SegmentedControl::builder("Alignment", alignments).build(gui, move |mut context, alignment| {
        status.set_text(context.gui(), &format!("Alignment: {alignment}."));
    });
    let styles = ["Bold", "Italic", "Underline"].map(|style| (style, style));
    let style = SegmentedControl::multiple_builder("Style", styles)
        .selected_indices([0])
        .build(gui, move |mut context, style, selected| {
            let state = if selected { "on" } else { "off" };
            status.set_text(context.gui(), &format!("{style} is {state}."));
        });
    // Narrow segments are as small as icon buttons, for short labels.
    let workspace = SegmentedControl::builder("Workspace", [(1, "1"), (2, "2"), (3, "3"), (4, "4")])
        .narrow()
        .build(gui, move |mut context, number| {
            status.set_text(context.gui(), &format!("Workspace: {number}."));
        });
    let grid = Button::checkbox_builder("Show the grid")
        .toggled(true)
        .build(gui, move |mut context, on| {
            let text = if on {
                "The grid is shown."
            } else {
                "The grid is hidden."
            };
            status.set_text(context.gui(), text);
        });
    // A form labels each control with its name. A check box has a label of its own, which toggles it when clicked.
    let form = Form::builder()
        .row(language)
        .row(alignment)
        .row(style)
        .row(workspace)
        .unlabeled(grid)
        .build(gui);
    GroupBox::builder("Choices").child(form).build(gui)
}

/// Controls for numbers, and a progress bar, which shows one.
fn values(gui: &mut Gui, status: Status) -> WidgetId<GroupBox> {
    // A spin box's handler gets each value the user commits: with Enter, by leaving the field, or with the arrows.
    let quantity = SpinBox::builder("Quantity", 0.0..=100.0)
        .value(42.0)
        .build(gui, move |mut context, value| {
            status.set_text(context.gui(), &format!("Quantity: {value}."));
        });
    // The slider moves the progress bar. It shows its value beside its track.
    let progress = ProgressBar::builder("Progress").value(0.4).grow().build(gui);
    let amount = Slider::builder("Amount", 0.0..=1.0)
        .value(0.4)
        .show_value(|amount| format!("{:.0}%", amount * 100.0))
        .grow()
        .min_width(50)
        .build(gui, move |mut context, value| {
            let gui = context.gui();
            status.set_text(gui, &format!("Amount: {:.0}%.", value * 100.0));
            progress.set_value(gui, value);
        });
    // The check box makes the progress bar one for a task of unknown length, which moves by itself. The amount doesn't
    // apply then, so the slider is disabled. Any node can be, with everything inside it.
    let unknown = Button::checkbox_builder("Of unknown length").build(gui, move |mut context, on| {
        let gui = context.gui();
        gui.set_enabled(amount, !on);
        if on {
            progress.set_indeterminate(gui);
            status.set_text(gui, "It isn't known how long it takes.");
        } else {
            progress.set_value(gui, amount.value(gui));
            status.set_text(gui, "It is known how long it takes.");
        }
    });
    let form = Form::builder().row(quantity).row(amount).row(progress).build(gui);
    // What few people need is in an expander, which shows it when its heading is clicked.
    let advanced = Expander::builder("Advanced").child(unknown).build(gui, |_, _| {});
    GroupBox::builder("Values")
        .grow()
        .child(form)
        .child(advanced)
        .build(gui)
}

fn text_page(gui: &mut Gui, status: Status) -> NodeId {
    // A text field's handler gets the new text on every change, and `on_submit` gets it on Enter.
    let name = TextField::builder("Name")
        .text("Ada")
        .on_submit(move |mut context, text| status.set_text(context.gui(), &format!("Submitted {text:?}.")))
        .build(gui, move |mut context, text| {
            status.set_text(context.gui(), &format!("Name: {text}."));
        });
    // A password field shows a mask for each character, and its text can't be copied.
    let password = TextField::password_builder("Password").build(gui, move |mut context, text| {
        let count = text.chars().count();
        status.set_text(context.gui(), &format!("The password has {count} characters."));
    });
    let account = TextField::builder("Account")
        .text("ada@example.com")
        .enabled(false)
        .build(gui, |_, _| {});
    // Code, such as a command, is in the theme's code font, in fields and labels, and in spans of other text.
    let command = TextField::builder("Command")
        .code()
        .text("cargo run")
        .build(gui, move |mut context, command| {
            let spans = [
                ("Enter would run ", SpanStyle::default()),
                (command.as_str(), SpanStyle::code()),
                (" if this did anything.", SpanStyle::default()),
            ];
            status.set_rich_text(context.gui(), spans);
        });
    let form = (Form::builder().row(name).row(password).row(account).row(command)).build(gui);
    let fields = GroupBox::builder("Fields").child(form).build(gui);

    // Text sizes come only from the theme's roles, so text that means the same is the same size everywhere.
    let sizes = GroupBox::builder("Type Scale")
        .grow()
        .child(Label::builder("Title").font(FontRole::TITLE).build(gui))
        .child(Label::builder("Heading").font(FontRole::HEADING).build(gui))
        .child(Label::builder("Body").build(gui))
        .child(Label::builder("Small").font(FontRole::SMALL).build(gui))
        .child(Label::builder("let code = 0;").font(FontRole::CODE).build(gui))
        .build(gui);
    let top = Gui::row()
        .gap(MetricRole::SPACING_UNRELATED)
        .child(fields)
        .child(sizes)
        .build(gui);

    let notes = TextField::builder("Notes")
        .multi_line(5)
        .grow()
        .text("Lines of text wrap where the field ends, and scroll when there are too many of them.")
        .build(gui, |_, _| {});
    // Segmented controls and sliders can be vertical too. A vertical slider has its least value at the bottom.
    let size = SegmentedControl::builder("Size", [(12, "Small"), (16, "Medium"), (20, "Large")])
        .vertical()
        .selected_index(1)
        .build(gui, move |mut context, size| {
            status.set_text(context.gui(), &format!("Size: {size}."));
        });
    let zoom = Slider::builder("Zoom", 50.0..=200.0)
        .vertical()
        .value(100.0)
        .step(1.0)
        .show_value(|zoom| format!("{zoom}%"))
        .build(gui, move |mut context, zoom| {
            status.set_text(context.gui(), &format!("Zoomed to {zoom}%."));
        });
    let row = Gui::row()
        .gap(MetricRole::SPACING_UNRELATED)
        .grow()
        .child(notes)
        .child(size)
        .child(zoom)
        .build(gui);
    let lines = GroupBox::builder("Several Lines").grow().child(row).build(gui);

    // A paragraph is text with links in it, each standing for a value of the app's own: here, what the status shows.
    let help = Paragraph::builder([
        "Text can have ".into(),
        ("weights", SpanStyle::weight(600)).into(),
        ", ".into(),
        ("italics", SpanStyle::italic()).into(),
        ", ".into(),
        ("corrections", SpanStyle::strikethrough()).into(),
        " and code, such as ".into(),
        Span::code("cargo doc --open"),
        ", which shows ".into(),
        Span::link("frit's documentation", "the documentation"),
        " and ".into(),
        Span::rich_link(
            [
                ("the source of ", SpanStyle::default()),
                ("Paragraph", SpanStyle::code()),
            ],
            "the source",
        ),
        ".".into(),
    ])
    .build(gui, move |mut context, target| {
        status.set_text(context.gui(), &format!("This would open {target}."));
    });
    let select = Paragraph::builder([
        "Drag over this text to select it, through both paragraphs, or press Ctrl+A in it.".into(),
    ])
    .build(gui, |_, _: &str| {});
    // Without a limit, the window would open as wide as the longest paragraph is on one line.
    let text = Document::builder("About Text")
        .gap(MetricRole::SPACING_RELATED)
        .max_width(160)
        .child(help)
        .child(select)
        .build(gui);
    page().child(top).child(lines).child(text).build(gui)
}

/// The Sun, a planet or a moon.
struct Body {
    name: &'static str,
    /// The name of the body it orbits, or an empty one for the Sun.
    orbits: &'static str,
    /// The color of its picture: a color that is content, which the theme has no say in.
    color: &'static str,
    /// In kilometers.
    diameter: u32,
    /// How long an orbit takes, in days.
    period: f64,
}

impl Body {
    const fn new(name: &'static str, orbits: &'static str, color: &'static str, diameter: u32, period: f64) -> Self {
        Body {
            name,
            orbits,
            color,
            diameter,
            period,
        }
    }
    /// What orbits it, of the bodies listed here.
    fn satellites(&self) -> impl Iterator<Item = &'static Body> {
        BODIES.iter().filter(|body| body.orbits == self.name)
    }
    fn diameter_text(&self) -> String {
        format!("{} km", thousands(self.diameter))
    }
    /// The period, with a decimal if it is short.
    fn period_text(&self) -> String {
        match self.period {
            days if days < 1000.0 => format!("{days:.1} days"),
            days => format!("{} days", thousands(days as u32)),
        }
    }
}

/// The Sun, the planets, and their largest moons.
static BODIES: [Body; 24] = [
    Body::new("Sun", "", "#f5b83d", 1_391_400, 0.0),
    Body::new("Mercury", "Sun", "#9a8f86", 4_879, 88.0),
    Body::new("Venus", "Sun", "#d9b26f", 12_104, 224.7),
    Body::new("Earth", "Sun", "#4a86c5", 12_756, 365.2),
    Body::new("Moon", "Earth", "#a8a8a8", 3_475, 27.3),
    Body::new("Mars", "Sun", "#c1603a", 6_792, 687.0),
    Body::new("Jupiter", "Sun", "#c99b6d", 142_984, 4_331.0),
    Body::new("Io", "Jupiter", "#d8c24a", 3_643, 1.8),
    Body::new("Europa", "Jupiter", "#b7a68c", 3_122, 3.6),
    Body::new("Ganymede", "Jupiter", "#8f8578", 5_268, 7.2),
    Body::new("Callisto", "Jupiter", "#6f665c", 4_821, 16.7),
    Body::new("Saturn", "Sun", "#d6bd84", 120_536, 10_747.0),
    Body::new("Tethys", "Saturn", "#b5b5b0", 1_062, 1.9),
    Body::new("Dione", "Saturn", "#aaa7a0", 1_123, 2.7),
    Body::new("Rhea", "Saturn", "#a09c95", 1_527, 4.5),
    Body::new("Titan", "Saturn", "#d39a3f", 5_150, 15.9),
    Body::new("Iapetus", "Saturn", "#7d7267", 1_469, 79.3),
    Body::new("Uranus", "Sun", "#8fc9cf", 51_118, 30_589.0),
    Body::new("Ariel", "Uranus", "#a9a49c", 1_158, 2.5),
    Body::new("Umbriel", "Uranus", "#76726c", 1_169, 4.1),
    Body::new("Titania", "Uranus", "#a0968c", 1_578, 8.7),
    Body::new("Oberon", "Uranus", "#8d8078", 1_523, 13.5),
    Body::new("Neptune", "Sun", "#4467c4", 49_528, 59_800.0),
    Body::new("Triton", "Neptune", "#b9a7a0", 2_707, 5.9),
];

/// `number` with commas between its thousands.
fn thousands(number: u32) -> String {
    match number {
        0..1000 => number.to_string(),
        _ => format!("{},{:03}", thousands(number / 1000), number % 1000),
    }
}

/// A body's picture and name: a tree's row, and a cell of the table's first column.
fn body_row(gui: &mut Gui, body: &&'static Body) -> NodeId {
    let svg = format!(
        r#"<svg width="16" height="16" xmlns="http://www.w3.org/2000/svg">
  <circle cx="8" cy="8" r="6" fill="{}"/>
</svg>"#,
        body.color
    );
    let image = Image::from_svg(svg.as_bytes()).expect("a valid SVG");
    // The name beside it says what it is, so assistive technology skips the picture.
    let picture = Picture::decorative_builder(image).build(gui);
    let name = Label::builder(body.name).ellipsize().grow().build(gui);
    Gui::row()
        .gap(MetricRole::SPACING_RELATED)
        .cross_align(Align::Center)
        .grow()
        .child(picture)
        .child(name)
        .build(gui)
}

/// The widgets that show one body and what orbits it: the body selected in the tree is the last of the breadcrumbs, and
/// its satellites are in the table.
#[derive(Clone, Copy)]
struct Lists {
    status: Status,
    tree: WidgetId<TreeView<&'static Body>>,
    location: WidgetId<Breadcrumbs<TreeItemId>>,
    table: WidgetId<ListView<&'static Body, MultipleSelection>>,
    back: CommandId,
}

impl Lists {
    /// Shows the body `id` in each of them. None of these calls a handler, since handlers are for what the user does.
    fn go_to(&self, gui: &mut Gui, id: TreeItemId) {
        let Some(body) = self.tree.item(gui, id) else {
            return;
        };
        let mut path = vec![(id, body.name)];
        while let Some(parent) = self.tree.parent(gui, path[0].0) {
            let name = self.tree.item(gui, parent).map_or("", |body| body.name);
            path.insert(0, (parent, name));
        }
        self.back.set_enabled(gui, path.len() > 1);
        self.location.set_items(gui, path);
        self.tree.set_selected_item(gui, Some(id));
        self.tree.reveal_item(gui, id);
        self.table.set_items(gui, body.satellites());
        self.table.sort_items(gui);
        self.status.set_text(gui, &format!("Showing {}.", body.name));
    }
}

fn lists_page(gui: &mut Gui, status: Status) -> NodeId {
    // A handler in each widget changes the others, so it looks them up when it runs: they are all built by then.
    let lists = Rc::new(Cell::new(None::<Lists>));
    let shared = lists.clone();
    let go_to = move |gui: &mut Gui, id: TreeItemId| {
        if let Some(lists) = shared.get() {
            lists.go_to(gui, id);
        }
    };

    // An item of a tree is added inside another by its id.
    let tree = TreeView::builder("Bodies", body_row).build(gui, {
        let go_to = go_to.clone();
        move |mut context, id| go_to(context.gui(), id)
    });
    let sun = tree.insert(gui, None, &BODIES[0]);
    for planet in BODIES[0].satellites() {
        let id = tree.insert(gui, Some(sun), planet);
        tree.extend(gui, Some(id), planet.satellites());
    }
    tree.set_expanded(gui, sun, true);

    // Breadcrumbs: a path, whose items after the first are dropped into a menu where there is no room for them.
    let location = Breadcrumbs::builder("Location", [(sun, BODIES[0].name)])
        .grow()
        .build(gui, {
            let go_to = go_to.clone();
            move |mut context, id| go_to(context.gui(), id)
        });
    // Back works anywhere in the window, with the mouse's back button too. Its button is an icon alone, so the
    // command's name and shortcut are its tooltip.
    let back = Command::builder("Back")
        .icon_only(IconRole::GO_PREVIOUS)
        .shortcut(Shortcut::new(Modifiers::ALT, Key::ArrowLeft))
        .pointer_button(PointerButton::Back)
        .enabled(false)
        .build(gui, {
            let go_to = go_to.clone();
            move |mut context| {
                let gui = context.gui();
                if let [.., previous, _] = location.items(gui)[..] {
                    go_to(gui, previous);
                }
            }
        });
    let top = Gui::row()
        .gap(MetricRole::SPACING_RELATED)
        .child(Button::command_builder(back).build(gui))
        .child(location)
        .build(gui);

    // A table is a list view with columns. One that says how to compare its items can be sorted by.
    let columns = [
        Column::new("Name", body_row)
            .width(32)
            .grow()
            .sort_by(|a: &&Body, b| a.name.cmp(b.name)),
        Column::text("Diameter", |body: &&Body| body.diameter_text())
            .width(30)
            .align_end()
            .sort_by(|a: &&Body, b| a.diameter.cmp(&b.diameter)),
        Column::text("Orbit", |body: &&Body| body.period_text())
            .width(30)
            .align_end()
            .sort_by(|a: &&Body, b| a.period.total_cmp(&b.period)),
    ];
    let table = ListView::multiple_table_builder("Satellites", columns)
        .items(BODIES[0].satellites())
        .sort(Sort::ascending(2))
        // With a double-click or Enter.
        .on_activated(move |mut context, index| {
            let table = context.widget();
            let gui = context.gui();
            let body = table.item(gui, index);
            let satellites = tree.children(gui, tree.selected_item(gui));
            let id = (satellites.into_iter()).find(|id| tree.item(gui, *id).map(|b| b.name) == body.map(|b| b.name));
            if let Some(id) = id {
                go_to(gui, id);
            }
        })
        // Room for every planet, and the bar above them. A list scrolls, so it asks for little room itself.
        .min_height(91)
        .grow()
        .build(gui, move |mut context, selected| {
            status.set_text(context.gui(), &format!("{} selected.", selected.len()));
        });
    // Commands on the selected items are in a bar above the list, enabled while something is selected.
    let copy = Command::builder("Copy")
        .icon(IconRole::EDIT_COPY)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::C))
        .build(gui, move |mut context| {
            let gui = context.gui();
            let selected = table.selected_indices(gui);
            let names: Vec<&str> = (selected.iter())
                .filter_map(|index| Some(table.item(gui, *index)?.name))
                .collect();
            gui.clipboard().set_text(&names.join("\n"));
            status.set_text(gui, &format!("Copied {}.", names.join(", ")));
        });
    table.set_selection_actions(gui, [copy]);

    tree.set_selected_item(gui, Some(sun));
    lists.set(Some(Lists {
        status,
        tree,
        location,
        table,
        back,
    }));
    let satellites = Gui::column()
        .gap(MetricRole::SPACING_UNRELATED)
        .child(top)
        .child(table)
        .build(gui);
    // Dragging the divider shares the width between the panes. The splitter fills the page, so its frame and the
    // lists' merge with the page's.
    Splitter::builder("Bodies", tree, satellites)
        .pane_width(200)
        .grow()
        .build(gui)
        .into()
}

fn main() {
    let options = WindowOptions::new("Frit Gallery");
    run(options, Themes::built_in(), (), build_gui);
}
