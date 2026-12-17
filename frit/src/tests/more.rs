//! The "…" button of a row that drops what doesn't fit: what its menu lists, and popups and focus of what is dropped.

use super::*;

/// Lays out `bar` in a window `width` pixels wide.
fn lay_out(gui: &mut Gui, width: i32) {
    gui.set_area(PhysicalRect::new(
        PhysicalPoint::origin(),
        PhysicalSize::new(width, 600),
    ));
    gui.layout();
}

/// The names of the children of `row` that are shown, in order.
fn shown(gui: &Gui, row: impl Into<NodeId>) -> Vec<String> {
    let shown = gui.children(row.into()).iter();
    let shown = shown.filter(|child| !gui.get_area(**child).unwrap().hidden);
    shown.map(|child| gui.name_or_text(*child)).collect()
}

/// Opens the menu of `row`'s "…" button, its last child, and returns the names of its items and their nodes.
fn open_menu(gui: &mut Gui, row: impl Into<NodeId>) -> (Vec<String>, Vec<NodeId>) {
    let more = *gui.children(row.into()).last().unwrap();
    click(gui, more);
    let items = gui.children(gui.popups.last().unwrap().node).to_vec();
    (items.iter().map(|item| gui.name_or_text(*item)).collect(), items)
}

/// A command named `name` that logs its name.
fn command(gui: &mut Gui, name: &'static str, log: &Rc<RefCell<Vec<&'static str>>>) -> CommandId {
    let log = log.clone();
    Command::builder(name).build(gui, move |_| log.borrow_mut().push(name))
}

#[test]
fn a_toolbar_drops_its_last_items_into_a_menu() {
    let mut gui = test_gui();
    let log = Rc::default();
    let [cut, copy, save, export, print] =
        ["Cut", "Copy", "Save", "Export", "Print"].map(|name| command(&mut gui, name, &log));
    let bar = ActionBar::builder()
        .commands([cut, copy])
        .split(save, [export])
        .command(print)
        .popover(PopoverButton::builder("View"), |mut context| {
            Button::builder("Inside").build(context.gui(), |_| {})
        })
        .build(&mut gui);
    column_gui(&mut gui, &[bar.into()]);
    lay_out(&mut gui, 800);
    let more = *gui.children(bar).last().unwrap();
    assert!(gui.get_area(more).unwrap().hidden, "everything fits");

    lay_out(&mut gui, 160);
    assert_eq!(shown(&gui, bar), ["Cut", "More"]);
    print.set_enabled(&mut gui, false);
    let (names, items) = open_menu(&mut gui, bar);
    // A split button's variations are listed after its command.
    assert_eq!(names, ["Copy", "Save", "Export", "Print", "View"]);
    assert!(gui.enabled(items[0]) && !gui.enabled(items[3]));
    click(&mut gui, items[2]);
    assert_eq!(*log.borrow(), ["Export"]);
    assert!(gui.popups.is_empty());

    // A popover opens below the "…", which gets the focus back from it.
    let (_, items) = open_menu(&mut gui, bar);
    click(&mut gui, items[4]);
    assert_eq!(gui.popups.len(), 1);
    let below = gui.get_area(gui.popups[0].node).unwrap().border_rect().min_y();
    assert_eq!(below, gui.get_area(more).unwrap().border_rect().max_y());
    assert_eq!(gui.popup_anchor(gui.popups[0].node), gui.node_anchor(more));
    send(&mut gui, tap(Key::Escape));
    assert_eq!(gui.focused(), Some(more));
}

#[test]
fn a_toolbar_in_a_row_makes_room() {
    let mut gui = test_gui();
    let log = Rc::default();
    let commands = ["Cut", "Copy", "Paste"].map(|name| command(&mut gui, name, &log));
    let bar = ActionBar::builder().commands(commands).build(&mut gui);
    let search = TextField::builder("Search").build(&mut gui, |_, _| {});
    let row = Gui::row().children([bar.into(), search.into()]).build(&mut gui);
    column_gui(&mut gui, &[row]);
    lay_out(&mut gui, 400);
    assert_eq!(shown(&gui, bar), ["Cut", "More"]);
    assert!(gui.get_area(search).unwrap().border_rect().max_x() <= 400);
}

#[test]
fn a_form_of_a_dropped_command_opens_below_the_more_button() {
    let mut gui = test_gui();
    let key = Shortcut::new(Modifiers::NONE, Key::F2);
    let rename = Command::builder("Rename").shortcut(key).build_form(
        &mut gui,
        |mut context| {
            let field = TextField::builder("Name").build(context.gui(), |_, _| {});
            (field, ())
        },
        |_, ()| Ok(()),
    );
    let log = Rc::default();
    let cut = command(&mut gui, "Cut", &log);
    let bar = ActionBar::builder().commands([cut, rename]).build(&mut gui);
    column_gui(&mut gui, &[bar.into()]);
    lay_out(&mut gui, 150);
    let more = *gui.children(bar).last().unwrap();
    let anchor = gui.node_anchor(more);
    // From its shortcut, with nothing focused.
    send(&mut gui, tap(Key::F2));
    assert_eq!(gui.popup_anchor(gui.popups[0].node), anchor);
    send(&mut gui, tap(Key::Escape));
    // From the menu.
    let (names, items) = open_menu(&mut gui, bar);
    assert_eq!(names, ["Rename"]);
    click(&mut gui, items[0]);
    assert_eq!(gui.popup_anchor(gui.popups[0].node), anchor);
}

#[test]
fn the_focus_follows_what_is_dropped() {
    let mut gui = test_gui();
    let log = Rc::default();
    let commands = ["Cut", "Copy", "Paste"].map(|name| command(&mut gui, name, &log));
    let bar = ActionBar::builder().commands(commands).build(&mut gui);
    column_gui(&mut gui, &[bar.into()]);
    lay_out(&mut gui, 800);
    let children = gui.children(bar).to_vec();
    gui.set_focus(children[2]);
    lay_out(&mut gui, 160);
    assert_eq!(gui.focused(), Some(children[3]));
    lay_out(&mut gui, 800);
    assert_eq!(gui.focused(), Some(children[2]));
}

#[test]
fn a_row_lists_the_buttons_it_dropped_by_name() {
    let mut gui = test_gui();
    let activated = Rc::new(RefCell::new(Vec::new()));
    let row = Gui::row().build(&mut gui);
    for title in ["Terminal", "Report", "Editor"] {
        let log = activated.clone();
        let label = Label::builder("shown in the button").build(&mut gui);
        Button::content_builder(title)
            .shrink(Shrink::SqueezeOrDrop(u8::from(title == "Editor")))
            .min_width(25)
            .child(label)
            .parent(row)
            .build(&mut gui, move |_| log.borrow_mut().push(title));
    }
    // A check box is a setting, which a menu doesn't offer.
    Button::checkbox_builder("Setting")
        .shrink(Shrink::Drop(0))
        .parent(row)
        .build(&mut gui, |_, _| {});
    MoreButton::builder("More windows").parent(row).build(&mut gui);
    column_gui(&mut gui, &[row]);
    lay_out(&mut gui, 150);
    assert_eq!(shown(&gui, row), ["Editor", "More windows"]);
    let (names, items) = open_menu(&mut gui, row);
    assert_eq!(names, ["Terminal", "Report"]);
    click(&mut gui, items[1]);
    assert_eq!(*activated.borrow(), ["Report"]);
}
