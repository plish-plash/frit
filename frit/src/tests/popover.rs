//! Popover buttons, and commands that ask for input in a form.

use std::cell::Cell;

use super::*;

/// A popover button alone in the GUI, whose content is a spin box and a dropdown, and what the spin box committed.
fn popover_gui(gui: &mut Gui) -> (WidgetId<PopoverButton>, Rc<RefCell<Vec<f64>>>) {
    let values = Rc::new(RefCell::new(Vec::new()));
    let log = values.clone();
    let button = PopoverButton::builder("View").build(gui, move |mut context| {
        let gui = context.gui();
        let log = log.clone();
        let spin = SpinBox::builder("Size", 0.0..=100.0).build(gui, move |_, value| log.borrow_mut().push(value));
        let sort = DropdownButton::builder("Sort", [(1, "Name"), (2, "Size")]).build(gui, |_, _| {});
        Gui::column().children([spin.into(), sort.into()]).build(gui)
    });
    column_gui(gui, &[button.into()]);
    gui.layout();
    (button, values)
}

/// The node of the topmost popup.
fn top_popup(gui: &Gui) -> NodeId {
    gui.popups.last().expect("a popup is open").node
}

fn typed(gui: &mut Gui, text: &str) {
    send(gui, InputEvent::Text(text.to_string()));
}

#[test]
fn a_popover_opens_below_its_button_and_closes() {
    let mut gui = test_gui();
    let (button, _) = popover_gui(&mut gui);
    let nodes = gui.nodes.len();
    for close in [
        // Escape, pressing the button again, and app code.
        (|gui: &mut Gui, _| drop(send(gui, tap(Key::Escape)))) as fn(&mut Gui, WidgetId<PopoverButton>),
        |gui, button| click(gui, button),
        |gui, button| {
            button.close(gui);
            assert!(gui.has_queued_events());
            EventExecutor::new().execute(gui, &mut ());
        },
    ] {
        click(&mut gui, button);
        assert!(button.is_open(&gui));
        let popup = top_popup(&gui);
        let (below, above) = (gui.area(popup).unwrap(), gui.area(button).unwrap());
        assert_eq!(below.border_rect().min_y(), above.border_rect().max_y());
        assert!(
            gui.is_inside(gui.focused().unwrap(), popup),
            "the focus is in the popover"
        );
        close(&mut gui, button);
        assert!(!button.is_open(&gui));
        assert!(gui.popups.is_empty());
        assert_eq!(gui.focused(), Some(button.into()));
        assert_eq!(gui.nodes.len(), nodes, "the content is deleted");
    }
}

#[test]
fn closing_a_popover_commits_what_was_typed() {
    let mut gui = test_gui();
    let (button, values) = popover_gui(&mut gui);
    click(&mut gui, button);
    // The field's text is selected, so typing replaces it.
    typed(&mut gui, "42");
    send(&mut gui, tap(Key::Escape));
    assert_eq!(*values.borrow(), [42.0]);
}

#[test]
fn a_dropdown_in_a_popover_closes_alone() {
    let mut gui = test_gui();
    let (button, _) = popover_gui(&mut gui);
    click(&mut gui, button);
    let popover = top_popup(&gui);
    let content = gui.children(popover)[0];
    let dropdown = gui.children(content)[1];
    click(&mut gui, dropdown);
    assert_eq!(gui.popups.len(), 2);
    send(&mut gui, tap(Key::Escape));
    assert_eq!(gui.popups.len(), 1);
    assert_eq!(gui.focused(), Some(dropdown));
    // The host dismissing the popover closes both.
    click(&mut gui, dropdown);
    gui.dismiss_popup(popover).execute(&mut gui, &mut ());
    assert!(gui.popups.is_empty() && !button.is_open(&gui));
    assert!(gui.area(popover).is_none());
}

#[test]
fn a_popover_of_details_takes_the_focus() {
    let mut gui = test_gui();
    let button = PopoverButton::icon_builder("Network", IconRole::VIEW_REFRESH)
        .build(&mut gui, |mut context| Label::builder("Connected").build(context.gui()));
    column_gui(&mut gui, &[button.into()]);
    assert_eq!(gui.tooltip(button), Some("Network"));
    // Opened by app code, outside a handler.
    button.open(&mut gui);
    assert!(!button.is_open(&gui));
    EventExecutor::new().execute(&mut gui, &mut ());
    let popup = top_popup(&gui);
    assert_eq!(gui.focused(), Some(popup));
    assert_eq!(gui.name(popup), Some("Network"));
    // Deleting the button closes it.
    gui.delete(button);
    EventExecutor::new().execute(&mut gui, &mut ());
    assert!(gui.popups.is_empty() && gui.area(popup).is_none());
}

#[test]
fn a_popover_opens_at_its_size_on_a_surface_of_its_own() {
    let mut gui = padded_gui();
    gui.set_host_capabilities(HostCapabilities {
        popup_surfaces: true,
        ..Default::default()
    });
    let (button, _) = popover_gui(&mut gui);
    click(&mut gui, button);
    // Until the popup is placed it isn't in the accessibility tree, and neither is the focus in it.
    let tree = gui.accessibility_tree();
    assert!(tree.nodes.iter().any(|(id, _)| *id == tree.focus));
    gui.layout();
    let events = popup_events(&mut gui);
    assert!(
        matches!(events[..], [PopupEvent::Opened { .. }]),
        "its padding is in its first size: {events:?}"
    );
}

/// The names a form was confirmed with.
type Names = Rc<RefCell<Vec<String>>>;

/// A rename command, shown in the action bar of a list, that refuses the name "taken", and the names it was given.
fn rename_gui(gui: &mut Gui) -> (CommandId, WidgetId<ListView<String>>, Names) {
    let names = Rc::new(RefCell::new(Vec::new()));
    let log = names.clone();
    let rename = Command::builder("Rename")
        .shortcut(Shortcut::new(Modifiers::NONE, Key::F2))
        .build_form(
            gui,
            |mut context| {
                let name = TextField::builder("Name").text("old").build(context.gui(), |_, _| {});
                (name, name)
            },
            move |mut context, name| {
                let name = name.text(context.gui());
                if name == "taken" {
                    return Err("That name is taken.".to_string());
                }
                log.borrow_mut().push(name);
                Ok(())
            },
        );
    let list = ListView::builder("Files", |gui, item: &String| Label::builder(item).build(gui).into())
        .items(["a".to_string(), "b".to_string(), "c".to_string()])
        .min_height(100)
        .build(gui, |_, _| {});
    list.set_selection_actions(gui, [rename]);
    column_gui(gui, &[list.into()]);
    gui.layout();
    (rename, list, names)
}

/// The button of a command.
fn control(gui: &Gui, command: CommandId) -> NodeId {
    gui.shown_control(command).expect("the command has a button")
}

#[test]
fn a_form_command_asks_before_it_acts() {
    let mut gui = test_gui();
    let (rename, list, names) = rename_gui(&mut gui);
    assert_eq!(rename.offered_name(&gui).as_deref(), Some("Rename…"));
    let button = control(&gui, rename);
    assert_eq!(gui.name(button), Some("Rename"));
    click(&mut gui, button);
    assert!(gui.popups.is_empty(), "it is disabled without a selection");

    list.set_selected_index(&mut gui, Some(1));
    click(&mut gui, button);
    let popup = top_popup(&gui);
    let top = |gui: &Gui, node| gui.node_anchor(node).unwrap().1.min_y();
    assert_eq!(top(&gui, popup), gui.node_anchor(button).unwrap().1.max_y());
    assert!(gui.default_button().is_some());
    // Refused: it stays open, says why, and the field has the focus again.
    let field = gui.focused();
    typed(&mut gui, "taken");
    send(&mut gui, tap(Key::Enter));
    assert_eq!(top_popup(&gui), popup);
    assert_eq!(gui.focused(), field);
    let error = gui.children(popup)[1];
    assert_eq!(gui.style(error).unwrap().visibility, Visibility::Visible);
    assert!(names.borrow().is_empty());
    // Accepted: it closes.
    for _ in 0.."taken".len() {
        send(&mut gui, tap(Key::Backspace));
    }
    typed(&mut gui, "new");
    send(&mut gui, tap(Key::Enter));
    assert!(gui.popups.is_empty());
    assert_eq!(*names.borrow(), ["new"]);
    assert_eq!(gui.default_button(), None);
    // Escape cancels.
    click(&mut gui, button);
    send(&mut gui, tap(Key::Escape));
    assert!(gui.popups.is_empty());
    assert_eq!(names.borrow().len(), 1);
}

#[test]
fn a_form_opens_where_its_command_was_run() {
    let mut gui = test_gui();
    let (rename, list, _) = rename_gui(&mut gui);
    // From the shortcut, below the list's current row.
    click(&mut gui, list);
    assert!(list.selected_index(&gui).is_some());
    let row = gui.reveal_anchor(gui.focused().unwrap()).unwrap().1;
    send(&mut gui, tap(Key::F2));
    let opened = gui.node_anchor(top_popup(&gui)).unwrap().1;
    assert_eq!(opened.min_y(), row.max_y());
    send(&mut gui, tap(Key::Escape));
    // From a context menu, where the menu was.
    gui.set_context_menu(list, [rename]);
    send(&mut gui, InputEvent::MouseMotion(row.center()));
    for pressed in [true, false] {
        send(
            &mut gui,
            InputEvent::MouseButton(Mouse {
                button: PointerButton::Secondary,
                pressed,
            }),
        );
    }
    let menu = top_popup(&gui);
    let at = gui.popup_anchor(menu).unwrap();
    let item = menu_items(&gui, menu)[0];
    click(&mut gui, item);
    assert_ne!(top_popup(&gui), menu);
    assert_eq!(gui.popup_anchor(top_popup(&gui)), Some(at));
    // Disabling the command closes its form.
    rename.set_enabled(&mut gui, false);
    EventExecutor::new().execute(&mut gui, &mut ());
    assert!(gui.popups.is_empty());
}

#[test]
fn enter_in_a_spin_box_commits_and_confirms_its_form() {
    let mut gui = test_gui();
    let line = Rc::new(Cell::new(0.0));
    let result = line.clone();
    let go = Command::builder("Go to Line").build_form(
        &mut gui,
        |mut context| {
            let line = SpinBox::builder("Line", 1.0..=500.0).build(context.gui(), |_, _| {});
            (line, line)
        },
        move |mut context, line| {
            result.set(line.value(context.gui()));
            // A dialog closes the form first, and keeps its own default button.
            Dialog::message_builder("Done", "Went there.").show(context.gui(), |_, _| {});
            Ok(())
        },
    );
    let button = Button::command_builder(go).build(&mut gui);
    column_gui(&mut gui, &[button.into()]);
    click(&mut gui, button);
    typed(&mut gui, "123");
    send(&mut gui, tap(Key::Enter));
    assert_eq!(line.get(), 123.0);
    assert_eq!(gui.popups.len(), 1);
    assert!(gui.default_button().is_some());
    send(&mut gui, tap(Key::Enter));
    assert!(gui.popups.is_empty());
    assert_eq!(gui.default_button(), None);
}

/// What a form that asks for an app was confirmed with. It refuses "b".
fn open_with_gui(gui: &mut Gui, role: Option<CommandRole>) -> Names {
    let names = Names::default();
    let log = names.clone();
    let mut command = Command::builder("Open With");
    if let Some(role) = role {
        command = command.role(role);
    }
    let open = command.build_form(
        gui,
        |mut context| {
            let list = ListView::builder("Apps", |gui, item: &String| Label::builder(item).build(gui).into())
                .items(["a", "b", "c"].map(String::from))
                .selected_index(0)
                .fit_height()
                .max_height(150)
                .build(context.gui(), |_, _| {});
            (list, list)
        },
        move |mut context, list| {
            let gui = context.gui();
            let name = list
                .selected_index(gui)
                .and_then(|index| list.item(gui, index))
                .unwrap();
            if name == "b" {
                return Err("It can't open this.".to_string());
            }
            log.borrow_mut().push(name);
            Ok(())
        },
    );
    let button = Button::command_builder(open).build(gui);
    column_gui(gui, &[button.into()]);
    click(gui, button);
    gui.layout();
    names
}

/// Double-clicks the item at `index` of the list in the form that is open.
fn double_click_item(gui: &mut Gui, index: usize) {
    let list = gui.children(top_popup(gui))[0];
    let list = gui.widget_id::<ListView<String>>(list).unwrap();
    let row = gui.get_widget(list).unwrap().row(index);
    click(gui, row);
    click(gui, row);
}

#[test]
fn choosing_an_item_confirms_a_form() {
    let mut gui = test_gui();
    let names = open_with_gui(&mut gui, None);
    // The list has the focus when the form opens. Refused, the form stays open and the list has the focus again.
    let focused = gui.focused();
    send(&mut gui, tap(Key::ArrowDown));
    send(&mut gui, tap(Key::Enter));
    assert!(names.borrow().is_empty());
    let error = gui.children(top_popup(&gui))[1];
    assert_eq!(gui.style(error).unwrap().visibility, Visibility::Visible);
    assert_eq!(gui.focused(), focused);
    send(&mut gui, tap(Key::ArrowDown));
    send(&mut gui, tap(Key::Enter));
    assert!(gui.popups.is_empty());
    assert_eq!(*names.borrow(), ["c"]);

    let names = open_with_gui(&mut gui, None);
    double_click_item(&mut gui, 1);
    assert_eq!(gui.popups.len(), 1);
    double_click_item(&mut gui, 2);
    assert!(gui.popups.is_empty());
    assert_eq!(*names.borrow(), ["c"]);

    // A destructive action isn't done without its button.
    let names = open_with_gui(&mut gui, Some(CommandRole::DELETE));
    send(&mut gui, tap(Key::Enter));
    double_click_item(&mut gui, 2);
    assert_eq!(gui.popups.len(), 1);
    assert!(names.borrow().is_empty());
}

#[test]
fn a_toolbar_holds_popover_buttons() {
    let mut gui = test_gui();
    let copy = Command::builder("Copy").build(&mut gui, |_| {});
    let bar = ActionBar::builder()
        .popover(PopoverButton::builder("View"), |mut context| {
            Label::builder("Options").build(context.gui())
        })
        .command(copy)
        .build(&mut gui);
    column_gui(&mut gui, &[bar.into()]);
    let view = gui.children(bar)[0];
    assert_eq!(gui.name(view), Some("View"));
    click(&mut gui, view);
    assert_eq!(gui.popups.len(), 1);
}

#[test]
fn a_text_field_in_a_popup_has_its_context_menu() {
    let mut gui = test_gui();
    let (rename, list, _) = rename_gui(&mut gui);
    list.set_selected_index(&mut gui, Some(0));
    let button = control(&gui, rename);
    click(&mut gui, button);
    send(&mut gui, tap(Key::ContextMenu));
    assert_eq!(gui.popups.len(), 2);
    send(&mut gui, tap(Key::Escape));
    assert_eq!(gui.popups.len(), 1);
}

#[test]
fn a_popover_keeps_the_selection_the_app_chose() {
    for (range, expected) in [(None, "x"), (Some(0..6), "x.pdf"), (Some(0..0), "xreport.pdf")] {
        let mut gui = test_gui();
        let field: Rc<Cell<Option<WidgetId<TextField>>>> = Rc::default();
        let built = field.clone();
        let button = PopoverButton::builder("Name").build(&mut gui, move |mut context| {
            let mut builder = TextField::builder("Name").text("report.pdf");
            if let Some(range) = range.clone() {
                builder = builder.selection(range);
            }
            let field = builder.build(context.gui(), |_, _| {});
            built.set(Some(field));
            field
        });
        column_gui(&mut gui, &[button.into()]);
        gui.layout();
        click(&mut gui, button);
        typed(&mut gui, "x");
        assert_eq!(field.get().unwrap().text(&gui), expected);
    }
}
