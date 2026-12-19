//! The default button: the one Enter triggers, which is a property of the window rather than a role.

use std::{cell::Cell, rc::Rc};

use super::*;

/// A push button that counts its clicks.
fn counting_button(gui: &mut Gui, label: &str) -> (WidgetId<Button>, Rc<Cell<u32>>) {
    let clicks = Rc::new(Cell::new(0));
    let button = {
        let clicks = clicks.clone();
        Button::builder(label).build(gui, move |_| clicks.set(clicks.get() + 1))
    };
    (button, clicks)
}

#[test]
fn enter_triggers_the_default_button_unless_something_uses_it() {
    let mut gui = test_gui();
    let (save, saves) = counting_button(&mut gui, "Save");
    let name = TextField::builder("Name").build(&mut gui, |_, _| {});
    let notes = TextField::builder("Notes").multi_line(3).build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[name.into(), notes.into(), save.into()]);
    gui.set_default_button(Some(save));
    assert_eq!(gui.default_button(), Some(save));

    // With nothing focused, and in a single-line field that doesn't use Enter, Enter triggers it.
    send(&mut gui, tap(Key::Enter));
    click(&mut gui, name);
    send(&mut gui, tap(Key::Enter));
    assert_eq!(saves.get(), 2);
    // A multi-line field uses Enter for a new line, and Shift+Enter isn't Enter.
    click(&mut gui, notes);
    send(&mut gui, tap(Key::Enter));
    send(&mut gui, key(Modifiers::SHIFT, Key::Enter));
    assert_eq!(saves.get(), 2);
    assert_eq!(notes.text(&gui), "\n");
    // A disabled default button isn't triggered.
    click(&mut gui, name);
    gui.set_enabled(save, false);
    send(&mut gui, tap(Key::Enter));
    assert_eq!(saves.get(), 2);
}

#[test]
fn there_is_one_default_button() {
    let mut gui = test_gui();
    let (ok, oks) = counting_button(&mut gui, "OK");
    let (apply, applies) = counting_button(&mut gui, "Apply");
    column_gui(&mut gui, &[ok.into(), apply.into()]);
    gui.set_default_button(Some(ok));
    gui.set_default_button(Some(apply));
    send(&mut gui, tap(Key::Enter));
    assert_eq!((oks.get(), applies.get()), (0, 1));
    gui.set_default_button(None);
    send(&mut gui, tap(Key::Enter));
    assert_eq!(gui.default_button(), None);
    assert_eq!(applies.get(), 1);
}

#[test]
#[should_panic(expected = "the default button's role can't be destructive")]
fn a_delete_button_cant_be_the_default() {
    let mut gui = test_gui();
    let command = Command::builder("Delete")
        .role(CommandRole::DELETE)
        .build(&mut gui, |_| {});
    let delete = Button::command_builder(command).build(&mut gui);
    gui.set_default_button(Some(delete));
}

#[test]
fn the_default_button_is_named_by_its_label() {
    use crate::accessibility::{access_id, accesskit::Role};
    let mut gui = test_gui();
    let (ok, _) = counting_button(&mut gui, "OK");
    column_gui(&mut gui, &[ok.into()]);
    gui.set_default_button(Some(ok));
    gui.layout();
    let tree = gui.accessibility_tree();
    let id = access_id(ok.into());
    let (_, node) = tree.nodes.iter().find(|(node, _)| *node == id).unwrap();
    assert_eq!(node.role(), Role::DefaultButton);
    assert_eq!(node.label(), Some("OK"));
}
