//! A push button's label: knowing it and changing it.

use super::*;
use crate::accessibility::access_id;

/// The width of `button` after laying out, and the name assistive technology reads for it.
fn width_and_name(gui: &mut Gui, button: WidgetId<Button>) -> (i32, String) {
    gui.layout();
    let update = gui.accessibility_tree();
    let id = access_id(button.into());
    let (_, node) = update.nodes.iter().find(|(node, _)| *node == id).unwrap();
    let width = gui.area(button).unwrap().border_rect().width();
    (width, node.label().unwrap_or_default().to_string())
}

#[test]
fn a_push_buttons_label_is_replaced_and_renames_it() {
    let mut gui = test_gui();
    let plain = Button::builder("Connect").build(&mut gui, |_| {});
    let with_icon = Button::builder("Connect")
        .icon(IconRole::EDIT_DELETE)
        .build(&mut gui, |_| {});
    let root = Gui::column()
        .cross_align(Align::Start)
        .child(plain)
        .child(with_icon)
        .build(&mut gui);
    gui.set_root(root);
    for button in [plain, with_icon] {
        let (before, name) = width_and_name(&mut gui, button);
        assert_eq!(name, "Connect");
        assert!(!gui.needs_layout());
        button.set_label(&mut gui, "Disconnect from the server");
        assert!(gui.needs_layout());
        let (after, name) = width_and_name(&mut gui, button);
        assert_eq!(name, "Disconnect from the server");
        assert!(after > before, "the button grows with its label: {before} to {after}");
    }
}

#[test]
fn a_buttons_label_is_known_and_setting_it_again_lays_nothing_out() {
    let mut gui = test_gui();
    let button = Button::builder("Connect").build(&mut gui, |_| {});
    let save = Command::builder("Save").build(&mut gui, |_| {});
    let command_button = Button::command_builder(save).build(&mut gui);
    column_gui(&mut gui, &[button.into(), command_button.into()]);
    gui.layout();
    assert_eq!(button.label(&gui), "Connect");
    assert_eq!(command_button.label(&gui), "Save");
    button.set_label(&mut gui, "Connect");
    assert!(!gui.needs_layout());
    button.set_label(&mut gui, "Disconnect");
    assert_eq!(button.label(&gui), "Disconnect");
    assert!(gui.needs_layout());
}

#[test]
fn setting_a_labels_text_again_lays_nothing_out() {
    let mut gui = test_gui();
    let label = Label::builder("Saved").build(&mut gui);
    column_gui(&mut gui, &[label.into()]);
    gui.layout();
    label.set_text(&mut gui, "Saved");
    assert!(!gui.needs_layout());
    // Rich text with the same characters is replaced by plain text.
    label.set_rich_text(&mut gui, [("Saved", SpanStyle::default())]);
    gui.layout();
    label.set_text(&mut gui, "Saved");
    assert!(gui.needs_layout());
}

#[test]
fn a_deleted_buttons_label_cant_be_changed() {
    let mut gui = test_gui();
    let button = Button::builder("Connect").build(&mut gui, |_| {});
    gui.delete(button);
    button.set_label(&mut gui, "Disconnect");
    assert_eq!(button.label(&gui), "");
}

#[test]
#[should_panic(expected = "shows the command's name")]
fn a_command_buttons_label_is_its_commands_name() {
    let mut gui = test_gui();
    let save = Command::builder("Save").build(&mut gui, |_| {});
    let button = Button::command_builder(save).build(&mut gui);
    button.set_label(&mut gui, "Store");
}
