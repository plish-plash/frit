//! Forms: labels from the controls' names, the columns, and clicking a label.

use super::*;
use crate::accessibility::{access_id, accesskit::Role};

/// The text of the label in a form's label cell.
fn label_text(gui: &Gui, cell: NodeId) -> String {
    let label: WidgetId<Label> = WidgetId(gui.children(cell)[0], std::marker::PhantomData);
    gui.get_widget(label).unwrap().text()
}

#[test]
fn labels_are_the_controls_names_and_controls_line_up() {
    let mut gui = test_gui();
    let field = TextField::builder("Display name").build(&mut gui, |_, _| {});
    let slider = Slider::builder("Volume", 0.0..=1.0).build(&mut gui, |_, _| {});
    let value = Label::builder("50%").build(&mut gui);
    let check = Button::checkbox_builder("Check for updates").build(&mut gui, |_, _| {});
    let form = Form::builder()
        .row(field)
        .row_with(slider, value)
        .unlabeled(check)
        .build(&mut gui);
    column_gui(&mut gui, &[form.into()]);

    let cells = gui.children(form);
    assert_eq!(cells.len(), 6);
    assert_eq!(label_text(&gui, cells[0]), "Display name");
    assert_eq!(label_text(&gui, cells[2]), "Volume");
    assert!(gui.children(cells[4]).is_empty(), "a check box's row has no label");
    // The controls' cells start at the same x, after the widest label, and each control at the start of its cell.
    let x = |gui: &Gui, node: NodeId| gui.get_area(node).unwrap().content_rect.min_x();
    assert_eq!(x(&gui, cells[1]), x(&gui, cells[3]));
    assert_eq!(x(&gui, cells[1]), x(&gui, cells[5]));
    assert_eq!(x(&gui, cells[1]), x(&gui, slider.into()));
    assert_eq!(x(&gui, cells[1]), x(&gui, check.into()));
    assert!(x(&gui, cells[1]) > gui.get_area(cells[2]).unwrap().content_rect.max_x());
    // What follows a control is in its cell, after it.
    assert_eq!(gui.get_parent(value), Some(cells[3]));
    assert!(x(&gui, value.into()) > x(&gui, slider.into()));

    // Each control keeps its name, and its label says that it labels it.
    let update = gui.accessibility_tree();
    let access = |id: NodeId| {
        update
            .nodes
            .iter()
            .find(|(node, _)| *node == access_id(id))
            .map(|(_, node)| node)
            .unwrap()
    };
    let field_node = access(field.into());
    assert_eq!(field_node.label(), Some("Display name"));
    assert_eq!(field_node.labelled_by(), [access_id(gui.children(cells[0])[0])]);
    assert_eq!(access(slider.into()).role(), Role::Slider);
    assert_eq!(access(slider.into()).label(), Some("Volume"));
}

#[test]
fn clicking_a_label_focuses_its_control() {
    let mut gui = test_gui();
    let field = TextField::builder("Display name").build(&mut gui, |_, _| {});
    let spin = SpinBox::builder("Copies", 1.0..=10.0).build(&mut gui, |_, _| {});
    let password = TextField::password_builder("Password").build(&mut gui, |_, _| {});
    let form = Form::builder().row(field).row(spin).row(password).build(&mut gui);
    column_gui(&mut gui, &[form.into()]);
    let cells = gui.children(form).to_vec();

    click(&mut gui, cells[0]);
    assert_eq!(gui.focused(), Some(field.into()));
    click(&mut gui, cells[4]);
    assert_eq!(gui.focused(), Some(password.into()));
    // A spin box isn't focusable itself: its text field takes the focus.
    click(&mut gui, cells[2]);
    let focused = gui.focused().unwrap();
    assert_eq!(gui.get_parent(focused), Some(spin.into()));
    assert!(
        gui.get_widget::<TextField>(WidgetId(focused, std::marker::PhantomData))
            .is_some()
    );
}

#[test]
fn names_can_be_replaced_but_not_removed() {
    let mut gui = test_gui();
    let field = TextField::builder("Display name").build(&mut gui, |_, _| {});
    assert_eq!(gui.name(field), Some("Display name"));
    gui.set_name(field, "Full name");
    assert_eq!(gui.name(field), Some("Full name"));
    gui.delete(field);
    assert_eq!(gui.name(field), None);
}
