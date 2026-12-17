//! Context menus: opening them with the secondary button, the Menu key and assistive technology, one on a list, and a
//! text field's own.

use std::{cell::RefCell, rc::Rc};

use super::*;
use crate::accessibility::{
    access_id,
    accesskit::{Action, ActionRequest, TreeId},
};

/// The names of the commands that ran, in order.
type RunLog = Rc<RefCell<Vec<&'static str>>>;

/// Commands named `names`, each logging its name when it runs.
fn commands<const N: usize>(gui: &mut Gui, names: [&'static str; N]) -> ([CommandId; N], RunLog) {
    let log = RunLog::default();
    let commands = names.map(|name| {
        let log = log.clone();
        Command::builder(name).build(gui, move |_| log.borrow_mut().push(name))
    });
    (commands, log)
}

fn secondary(pressed: bool) -> Event {
    InputEvent::MouseButton(Mouse {
        button: PointerButton::Secondary,
        pressed,
    })
}

/// Moves the pointer to the center of `node` and clicks the secondary button there.
fn right_click(gui: &mut Gui, node: impl Into<NodeId>) -> PhysicalPoint {
    let center = gui.get_area(node.into()).unwrap().content_rect.center();
    right_click_at(gui, center);
    center
}

/// Moves the pointer to `point` and clicks the secondary button there.
fn right_click_at(gui: &mut Gui, point: PhysicalPoint) {
    send(gui, InputEvent::MouseMotion(point));
    send(gui, secondary(true));
    send(gui, secondary(false));
}

/// The open menu, laid out, and its items.
fn open_menu(gui: &mut Gui) -> (NodeId, Vec<NodeId>) {
    let menu = gui.popups.last().expect("a menu is open").node;
    gui.layout();
    (menu, gui.children(menu).to_vec())
}

/// A focusable button with a context menu of Cut and Copy, laid out.
fn button_gui(gui: &mut Gui) -> (WidgetId<Button>, [CommandId; 2], RunLog) {
    let ([cut, copy], log) = commands(gui, ["Cut", "Copy"]);
    let button = Button::builder("Item").build(gui, |_| {});
    gui.set_context_menu(button, [cut, copy]);
    column_gui(gui, &[button.into()]);
    (button, [cut, copy], log)
}

#[test]
fn the_secondary_button_opens_the_menu_at_the_pointer() {
    let mut gui = test_gui();
    let (button, _, log) = button_gui(&mut gui);
    let pointer = right_click(&mut gui, button);
    let (menu, items) = open_menu(&mut gui);
    assert_eq!(
        gui.get_area(menu).unwrap().border_rect().origin,
        pointer + PhysicalVector::new(0, 1)
    );
    assert_eq!(items.len(), 2);
    click(&mut gui, items[1]);
    assert_eq!(*log.borrow(), ["Copy"]);
    assert!(gui.popups.is_empty());
    // The primary button doesn't open it.
    click(&mut gui, button);
    assert!(gui.popups.is_empty());
}

#[test]
fn the_menu_key_opens_the_menu_below_the_focused_widget() {
    let mut gui = test_gui();
    let (button, _, log) = button_gui(&mut gui);
    // Without the focus, the key does nothing.
    send(&mut gui, key(Modifiers::NONE, Key::ContextMenu));
    assert!(gui.popups.is_empty());
    gui.set_focus(button);
    send(&mut gui, key(Modifiers::NONE, Key::ContextMenu));
    let (menu, items) = open_menu(&mut gui);
    let below = gui.get_area(button).unwrap().border_rect().max_y();
    assert_eq!(gui.get_area(menu).unwrap().border_rect().min_y(), below);
    // The focus is on the first item.
    assert_eq!(gui.focused(), Some(items[0]));
    send(&mut gui, key(Modifiers::NONE, Key::Escape));
    assert!(gui.popups.is_empty() && log.borrow().is_empty());
    assert_eq!(gui.focused(), Some(button.into()));
    // So does Shift+F10.
    send(&mut gui, key(Modifiers::SHIFT, Key::F10));
    assert_eq!(gui.popups.len(), 1);
}

#[test]
fn a_text_field_opens_its_own_menu_and_no_menu_while_disabled() {
    let mut gui = test_gui();
    let ([cut], _) = commands(&mut gui, ["Cut"]);
    let field = TextField::builder("Field").build(&mut gui, |_, _| {});
    let button = Button::builder("Item").build(&mut gui, |_| {});
    let column = NodeBuilder::new()
        .modify_style(|style| style.direction = Direction::Column)
        .children([field.into(), button.into()])
        .build(&mut gui);
    gui.set_context_menu(column, [cut]);
    column_gui(&mut gui, &[column]);
    // The text field opens its own menu, not the column's.
    gui.set_focus(field);
    send(&mut gui, key(Modifiers::NONE, Key::ContextMenu));
    let (_, items) = open_menu(&mut gui);
    assert_eq!(items.len(), 6);
    send(&mut gui, key(Modifiers::NONE, Key::Escape));
    assert_eq!(gui.focused(), Some(field.into()));
    // A button inside the column opens the column's menu.
    right_click(&mut gui, button);
    assert_eq!(gui.popups.len(), 1);
    send(&mut gui, key(Modifiers::NONE, Key::Escape));
    gui.set_enabled(column, false);
    right_click(&mut gui, button);
    assert!(gui.popups.is_empty());
    // Deleting the node deletes its menu.
    gui.delete(column);
    assert!(gui.context_menu(column).is_empty());
}

#[test]
fn assistive_technology_can_open_the_menu() {
    let mut gui = test_gui();
    let (button, _, _) = button_gui(&mut gui);
    let update = gui.accessibility_tree();
    let (_, node) = update
        .nodes
        .iter()
        .find(|(id, _)| *id == access_id(button.into()))
        .unwrap();
    assert!(node.supports_action(Action::ShowContextMenu));
    let request = ActionRequest {
        action: Action::ShowContextMenu,
        target_tree: TreeId::ROOT,
        target_node: access_id(button.into()),
        data: None,
    };
    gui.handle_accessibility_action(&request).execute(&mut gui, &mut ());
    assert_eq!(gui.popups.len(), 1);
}

#[test]
fn a_lists_context_menu_acts_on_the_row_under_the_pointer() {
    let mut gui = test_gui();
    let ([remove], log) = commands(&mut gui, ["Remove"]);
    let list = ListView::multiple_builder("Items", |gui: &mut Gui, name: &String| {
        Label::builder(name).build(gui).into()
    })
    .items(["A", "B", "C"].map(String::from))
    .build(&mut gui, |_, _| {});
    list.set_selection_actions(&mut gui, [remove]);
    // The selection actions aren't the list's context menu, which would repeat them, until the app makes them one.
    assert!(gui.context_menu_owner(gui.get_widget(list).unwrap().row(0)).is_none());
    gui.set_context_menu(list, [remove]);
    gui.modify_style(list, |style| {
        style.min_size = Size::new(200, 200);
        style.max_size = Size::new(200, 200).into();
    });
    column_gui(&mut gui, &[list.into()]);
    let row = |gui: &Gui, index| gui.get_widget(list).unwrap().row(index);
    list.set_selected_indices(&mut gui, [0, 1]);
    // A row in the selection keeps it.
    let second = row(&gui, 1);
    right_click(&mut gui, second);
    assert_eq!(list.selected_indices(&gui), [0, 1]);
    let (_, items) = open_menu(&mut gui);
    assert!(gui.enabled(items[0]));
    send(&mut gui, key(Modifiers::NONE, Key::Escape));
    // A row outside it is selected alone, before the menu opens, so its commands are enabled.
    list.set_selected_indices(&mut gui, []);
    let third = row(&gui, 2);
    right_click(&mut gui, third);
    assert_eq!(list.selected_indices(&gui), [2]);
    let (_, items) = open_menu(&mut gui);
    click(&mut gui, items[0]);
    assert_eq!(*log.borrow(), ["Remove"]);
    // The Menu key opens it below the current row.
    send(&mut gui, key(Modifiers::NONE, Key::ContextMenu));
    let (menu, _) = open_menu(&mut gui);
    let below = gui.get_area(third).unwrap().border_rect().max_y();
    assert_eq!(gui.get_area(menu).unwrap().border_rect().min_y(), below);
}

/// Whether each item of the open menu is enabled, and its name.
fn items_enabled(gui: &mut Gui) -> Vec<(String, bool)> {
    let (_, items) = open_menu(gui);
    (items.iter())
        .map(|item| (gui.name(*item).unwrap().to_string(), gui.enabled(*item)))
        .collect()
}

#[test]
fn a_text_fields_menu_edits_its_text() {
    let mut gui = test_gui();
    let field = TextField::builder("Field").text("one two").build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[field.into()]);
    // The secondary button focuses the field and puts the caret where it is pressed, so there is nothing to cut.
    right_click(&mut gui, field);
    let names = ["Undo", "Redo", "Cut", "Copy", "Paste", "Select All"].map(String::from);
    let enabled = [false, false, false, false, true, true];
    assert_eq!(
        items_enabled(&mut gui),
        names.into_iter().zip(enabled).collect::<Vec<_>>()
    );
    let (_, items) = open_menu(&mut gui);
    click(&mut gui, items[5]);
    assert!(gui.popups.is_empty());
    // The focus goes back to the field, which the press focused.
    assert_eq!(gui.focused(), Some(field.into()));
    // A press in the selection, on the text's first character, keeps it, for the menu to act on.
    let content = gui.get_area(field).unwrap().content_rect;
    right_click_at(&mut gui, content.origin + PhysicalVector::new(2, content.height() / 2));
    let (_, items) = open_menu(&mut gui);
    assert!(gui.enabled(items[2]) && gui.enabled(items[3]));
    click(&mut gui, items[3]);
    assert_eq!(gui.clipboard().text().as_deref(), Some("one two"));
    // Cut, then undo it, from the menu the Menu key opens.
    send(&mut gui, key(Modifiers::NONE, Key::ContextMenu));
    let (_, items) = open_menu(&mut gui);
    click(&mut gui, items[2]);
    assert_eq!(field.text(&gui), "");
    send(&mut gui, key(Modifiers::NONE, Key::ContextMenu));
    let (_, items) = open_menu(&mut gui);
    assert!(gui.enabled(items[0]) && !gui.enabled(items[5]));
    click(&mut gui, items[0]);
    assert_eq!(field.text(&gui), "one two");
    // Paste puts the clipboard's text in place of the selection, which undoing restored.
    send(&mut gui, key(Modifiers::NONE, Key::ContextMenu));
    let (_, items) = open_menu(&mut gui);
    gui.clipboard().set_text("three");
    click(&mut gui, items[4]);
    assert_eq!(field.text(&gui), "three");
    // The commands are the field's, deleted with it.
    let commands = gui.context_menu(field).to_vec();
    gui.delete(field);
    assert!(commands.iter().all(|command| command.name(&gui).is_none()));
}

#[test]
fn a_password_fields_menu_cant_copy() {
    let mut gui = test_gui();
    let field = TextField::password_builder("Password")
        .text("secret")
        .build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[field.into()]);
    gui.set_focus(field);
    send(&mut gui, key(Modifiers::COMMAND, Key::A));
    send(&mut gui, key(Modifiers::NONE, Key::ContextMenu));
    let enabled: Vec<bool> = items_enabled(&mut gui)
        .into_iter()
        .map(|(_, enabled)| enabled)
        .collect();
    assert_eq!(enabled, [false, false, false, false, true, true]);
}

#[test]
fn widget_shortcuts_leave_window_shortcuts_to_the_window() {
    let mut gui = test_gui();
    // Each field has a Copy with Ctrl+C, as does the app, which would panic if they were all the window's.
    let ([copy], log) = commands(&mut gui, ["Copy"]);
    let copy_shortcut = Shortcut::new(Modifiers::COMMAND, Key::C);
    let app_copy = Command::builder("Copy").shortcut(copy_shortcut).build(&mut gui, {
        let log = log.clone();
        move |_| log.borrow_mut().push("App Copy")
    });
    let first = TextField::builder("First").text("one").build(&mut gui, |_, _| {});
    let second = TextField::builder("Second").build(&mut gui, |_, _| {});
    let button = Button::command_builder(copy).build(&mut gui);
    column_gui(&mut gui, &[first.into(), second.into(), button.into()]);
    let field_copy = gui.context_menu(first)[3];
    assert_eq!(field_copy.shortcut(&gui), Some(copy_shortcut));
    // In a field, Ctrl+C copies its text.
    gui.set_focus(first);
    send(&mut gui, key(Modifiers::COMMAND, Key::A));
    send(&mut gui, key(Modifiers::COMMAND, Key::C));
    assert_eq!(gui.clipboard().text().as_deref(), Some("one"));
    assert!(log.borrow().is_empty());
    // Elsewhere it runs the app's command.
    gui.set_focus(button);
    send(&mut gui, key(Modifiers::COMMAND, Key::C));
    assert_eq!(*log.borrow(), ["App Copy"]);
    assert!(app_copy.is_enabled(&gui));
}
