//! Commands: their shortcuts, the buttons built from them, and being enabled and disabled.

use std::{cell::Cell, rc::Rc};

use super::*;
use crate::accessibility::{access_id, accesskit::Role};

const SAVE: Shortcut = Shortcut::new(Modifiers::COMMAND, Key::S);

/// A Save command that counts how often it runs.
fn save_command(gui: &mut Gui) -> (CommandId, Rc<Cell<u32>>) {
    let runs = Rc::new(Cell::new(0));
    let command = {
        let runs = runs.clone();
        Command::builder("Save")
            .icon(IconRole::DOCUMENT_SAVE)
            .shortcut(SAVE)
            .build(gui, move |_| runs.set(runs.get() + 1))
    };
    (command, runs)
}

#[test]
fn a_shortcut_runs_its_command() {
    let mut gui = test_gui();
    let (_, runs) = save_command(&mut gui);
    gui.layout();
    // No control shows the command, and the pointer hasn't entered the window.
    let (_, unhandled) = send(&mut gui, key(Modifiers::COMMAND, Key::S));
    assert_eq!((runs.get(), unhandled), (1, None));
    // Repeats of the held key don't run it again, and the modifiers must match exactly.
    send(&mut gui, key_repeat(Key::S));
    send(&mut gui, key(Modifiers::NONE, Key::S));
    send(&mut gui, key(Modifiers::COMMAND.with(Modifiers::SHIFT), Key::S));
    assert_eq!(runs.get(), 1);
}

#[test]
fn a_button_built_from_a_command_shows_and_runs_it() {
    let mut gui = test_gui();
    let (command, runs) = save_command(&mut gui);
    let button = Button::command_builder(command).build(&mut gui);
    column_gui(&mut gui, &[button.into()]);
    // The command's icon, then a label with its name.
    assert_eq!(button_content(&gui, button).len(), 2);
    click(&mut gui, button);
    assert_eq!(runs.get(), 1);
    // Assistive technology hears its name and shortcut.
    let update = gui.accessibility_tree();
    let (_, node) = update
        .nodes
        .iter()
        .find(|(id, _)| *id == access_id(button.into()))
        .unwrap();
    assert_eq!((node.role(), node.label()), (Role::Button, Some("Save")));
    assert_eq!(node.keyboard_shortcut(), Some(SAVE.to_string().as_str()));
}

#[test]
fn a_disabled_command_disables_its_buttons_and_shortcut() {
    let mut gui = test_gui();
    let (command, runs) = save_command(&mut gui);
    let button = Button::command_builder(command).build(&mut gui);
    column_gui(&mut gui, &[button.into()]);
    command.set_enabled(&mut gui, false);
    assert!(!command.is_enabled(&gui) && !gui.is_enabled(button));
    click(&mut gui, button);
    send(&mut gui, key(Modifiers::COMMAND, Key::S));
    assert_eq!(runs.get(), 0);
    command.set_enabled(&mut gui, true);
    assert!(gui.is_enabled(button));
    click(&mut gui, button);
    send(&mut gui, key(Modifiers::COMMAND, Key::S));
    assert_eq!(runs.get(), 2);
}

#[test]
fn a_command_disabled_after_it_was_queued_doesnt_run() {
    let mut gui = test_gui();
    let (command, runs) = save_command(&mut gui);
    gui.layout();
    let (executor, _) = gui.handle_input(key(Modifiers::COMMAND, Key::S));
    command.set_enabled(&mut gui, false);
    executor.execute(&mut gui, &mut ());
    assert_eq!(runs.get(), 0);
}

#[test]
fn shortcuts_dont_run_commands_under_a_modal_popup() {
    let mut gui = test_gui();
    let (_, runs) = save_command(&mut gui);
    let popup = NodeBuilder::new().build(&mut gui);
    gui.layout();
    gui.add_popup(popup, PopupAnchor::Pointer, true);
    send(&mut gui, key(Modifiers::COMMAND, Key::S));
    assert_eq!(runs.get(), 0);
    gui.remove_popup(popup);
    send(&mut gui, key(Modifiers::COMMAND, Key::S));
    assert_eq!(runs.get(), 1);
}

#[test]
fn the_back_button_runs_its_command_over_any_widget() {
    let mut gui = test_gui();
    let runs = Rc::new(Cell::new(0));
    let back = {
        let runs = runs.clone();
        Command::builder("Back")
            .pointer_button(PointerButton::Back)
            .build(&mut gui, move |_| runs.set(runs.get() + 1))
    };
    let field = TextField::builder("Name").build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[field.into()]);
    let press_side = |button| InputEvent::MouseButton(Mouse { button, pressed: true });
    let center = gui.area(field).unwrap().content_rect.center();
    send(&mut gui, InputEvent::MouseMotion(center));
    let cursor = gui.cursor();
    let (_, unhandled) = send(&mut gui, press_side(PointerButton::Back));
    assert_eq!((runs.get(), unhandled), (1, None));
    // It isn't a press of the field.
    assert_eq!((gui.cursor(), gui.focused()), (cursor, None));
    send(&mut gui, press_side(PointerButton::Forward));
    assert_eq!(runs.get(), 1);
    // Not in the middle of a drag, such as selecting text.
    send(&mut gui, press());
    send(&mut gui, press_side(PointerButton::Back));
    send(&mut gui, release());
    assert_eq!(runs.get(), 1);
    // Nor under a modal popup.
    let popup = NodeBuilder::new().build(&mut gui);
    gui.add_popup(popup, PopupAnchor::Pointer, true);
    send(&mut gui, press_side(PointerButton::Back));
    gui.remove_popup(popup);
    assert_eq!(runs.get(), 1);
    // While it is disabled, the host can use the button.
    back.set_enabled(&mut gui, false);
    send(&mut gui, InputEvent::MouseOut);
    let (_, unhandled) = send(&mut gui, press_side(PointerButton::Back));
    assert_eq!((runs.get(), unhandled), (1, Some(press_side(PointerButton::Back))));
}

#[test]
#[should_panic(expected = "only Back and Forward")]
fn a_command_cant_run_on_the_primary_button() {
    let _ = Command::builder("Open").pointer_button(PointerButton::Primary);
}

#[test]
#[should_panic(expected = "both run on the mouse button")]
fn two_commands_cant_share_a_mouse_button() {
    let mut gui = test_gui();
    for name in ["Back", "Undo"] {
        (Command::builder(name).pointer_button(PointerButton::Back)).build(&mut gui, |_| {});
    }
}

#[test]
#[should_panic(expected = "both have the shortcut")]
fn two_commands_cant_share_a_shortcut() {
    let mut gui = test_gui();
    save_command(&mut gui);
    Command::builder("Export").shortcut(SAVE).build(&mut gui, |_| {});
}

#[test]
fn shortcuts_show_as_the_platform_writes_them() {
    let shortcut = Shortcut::new(Modifiers::CTRL.with(Modifiers::SHIFT), Key::PageUp);
    let expected = if cfg!(target_os = "macos") {
        "⌃⇧Page Up"
    } else {
        "Ctrl+Shift+Page Up"
    };
    assert_eq!(shortcut.to_string(), expected);
    assert_eq!(Shortcut::key(Key::Delete).to_string(), "Delete");
}

#[test]
fn owned_commands_are_deleted_with_their_owner() {
    let mut gui = test_gui();
    let bubble = Gui::column().build(&mut gui);
    let runs = Rc::new(Cell::new(0));
    let command = {
        let runs = runs.clone();
        Command::builder("Reply")
            .shortcut(SAVE)
            .owner(bubble)
            .build(&mut gui, move |_| runs.set(runs.get() + 1))
    };
    let button = Button::command_builder(command).parent(bubble).build(&mut gui);
    let root = Gui::column().child(bubble).build(&mut gui);
    gui.set_root(root);
    gui.set_app_actions([command]);
    gui.set_context_menu(root, [command]);
    gui.layout();
    send(&mut gui, key(Modifiers::COMMAND, Key::S));
    assert_eq!(runs.get(), 1);

    gui.delete(bubble);
    assert_eq!(command.name(&gui), None);
    assert!(gui.get_widget(button).is_none());
    assert!(gui.app_actions().is_empty());
    assert!(gui.context_menu(root).is_empty());
    // Its shortcut is free again.
    let (_, unhandled) = send(&mut gui, key(Modifiers::COMMAND, Key::S));
    assert!(unhandled.is_some());
    save_command(&mut gui);
}

#[test]
fn an_icon_keeps_its_distance_from_the_edge_beside_a_long_label() {
    let mut gui = test_gui();
    let runs = Rc::new(Cell::new(0));
    let command = {
        let runs = runs.clone();
        Command::builder("Save the document under another name, in another folder")
            .icon(IconRole::DOCUMENT_SAVE)
            .build(&mut gui, move |_| runs.set(runs.get() + 1))
    };
    let button = Button::command_builder(command).build(&mut gui);
    column_gui(&mut gui, &[button.into()]);
    let icon = gui.children(button)[0];
    let button_area = gui.area(button).unwrap();
    let icon_rect = gui.area(icon).unwrap().content_rect;
    // The button's padding is around the icon too, not only the label.
    let left = gui.theme().metric_sides(MetricRole::BUTTON_PADDING).unwrap().sides[3];
    assert!(left > 0.0);
    assert!(icon_rect.origin.x - button_area.background_rect.origin.x >= left as i32);
    // The padding is part of the button: drawn, and clicked.
    let edge = button_area.border_rect().origin + PhysicalSize::new(1, button_area.border_rect().height() / 2);
    send(&mut gui, InputEvent::MouseMotion(edge));
    send(&mut gui, press());
    send(&mut gui, release());
    assert_eq!(runs.get(), 1);
}

#[test]
fn a_new_name_shows_in_every_control() {
    let mut gui = test_gui();
    let (undo, _) = save_command(&mut gui);
    let zoom = Command::builder("Zoom")
        .icon_only(IconRole::ZOOM_IN)
        .build(&mut gui, |_| {});
    let rename = Command::builder("Rename").build_form(
        &mut gui,
        |mut context| (Gui::column().build(context.gui()), ()),
        |_, ()| Ok(()),
    );
    let button = Button::command_builder(undo).build(&mut gui);
    let explained = Button::command_builder(undo).tooltip("My own").build(&mut gui);
    let split = SplitButton::builder(undo).variation(zoom).build(&mut gui);
    let icon = Button::command_builder(zoom).build(&mut gui);
    let form = Button::command_builder(rename).build(&mut gui);
    column_gui(
        &mut gui,
        &[button.into(), explained.into(), split.into(), icon.into(), form.into()],
    );
    draw(&mut gui);
    let &[main, arrow] = gui.children(split) else { panic!() };

    undo.set_name(&mut gui, "Undo Delete");
    assert!(gui.needs_layout);
    assert_eq!(undo.name(&gui), Some("Undo Delete"));
    assert_eq!(button.label(&gui), "Undo Delete");
    let tooltip = format!("Undo Delete ({SAVE})");
    assert_eq!(gui.tooltip(button), Some(tooltip.as_str()));
    assert_eq!(explained.label(&gui), "Undo Delete");
    assert_eq!(gui.tooltip(explained), Some("My own"));
    assert_eq!(gui.widget_id::<Button>(main).unwrap().label(&gui), "Undo Delete");
    assert_eq!(gui.name(arrow), Some("More options for Undo Delete"));

    // It is one of the split button's variations, which don't name the arrow.
    zoom.set_name(&mut gui, "Zoom In");
    assert_eq!((gui.name(icon), gui.tooltip(icon)), (Some("Zoom In"), Some("Zoom In")));
    assert_eq!(icon.label(&gui), "");
    assert_eq!(gui.name(arrow), Some("More options for Undo Delete"));

    rename.set_name(&mut gui, "Move");
    assert_eq!((form.label(&gui).as_str(), gui.name(form)), ("Move…", Some("Move")));

    // The same name changes nothing, and neither does naming after a control was deleted.
    draw(&mut gui);
    undo.set_name(&mut gui, "Undo Delete");
    assert!(!gui.needs_layout && !gui.needs_redraw());
    gui.delete(button);
    undo.set_name(&mut gui, "Undo Move");
    assert_eq!(explained.label(&gui), "Undo Move");
}
