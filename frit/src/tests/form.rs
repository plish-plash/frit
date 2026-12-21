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
    let x = |gui: &Gui, node: NodeId| gui.area(node).unwrap().content_rect.min_x();
    assert_eq!(x(&gui, cells[1]), x(&gui, cells[3]));
    assert_eq!(x(&gui, cells[1]), x(&gui, cells[5]));
    assert_eq!(x(&gui, cells[1]), x(&gui, slider.into()));
    assert_eq!(x(&gui, cells[1]), x(&gui, check.into()));
    assert!(x(&gui, cells[1]) > gui.area(cells[2]).unwrap().content_rect.max_x());
    // What follows a control is in its cell, after it.
    assert_eq!(gui.parent(value), Some(cells[3]));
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
    assert_eq!(gui.parent(focused), Some(spin.into()));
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

#[test]
fn reset_buttons_line_up_and_reset_their_controls() {
    let mut gui = test_gui();
    let mut state = (5.0, false);
    let slider = Slider::builder("Volume", 0.0..=10.0)
        .build(&mut gui, |mut context, volume| context.app::<(f64, bool)>().0 = volume);
    slider.follow(&mut gui, |state: &(f64, bool)| state.0);
    let long = Label::builder("Louder than it has to be").build(&mut gui);
    let check = Button::checkbox_builder("Mute").build(&mut gui, |mut context, on| {
        context.app::<(f64, bool)>().1 = on;
    });
    check.follow(&mut gui, |state: &(f64, bool)| state.1);
    let password = TextField::password_builder("Password").build(&mut gui, |_, _| {});
    let status = ["Changed", "Default", "Not set"].map(|text| Label::builder(text).build(&mut gui));
    let form = Form::builder()
        .row(FormRow::new(slider).after(long).status(status[0]).reset(
            |state: &(f64, bool)| state.0 != 1.0,
            |mut context| context.app::<(f64, bool)>().0 = 1.0,
        ))
        .row(FormRow::unlabeled(check).status(status[1]).reset(
            |state: &(f64, bool)| state.1,
            |mut context| context.app::<(f64, bool)>().1 = false,
        ))
        .row(FormRow::new(password).status(status[2]))
        .build(&mut gui);
    column_gui(&mut gui, &[form.into()]);
    EventExecutor::new().execute(&mut gui, &mut state);
    gui.layout();

    let cells = gui.children(form).to_vec();
    assert_eq!(cells.len(), 9);
    assert_eq!(gui.children(cells[8]), [status[2].into()]);
    let (volume, mute) = (gui.children(cells[2])[1], gui.children(cells[5])[1]);
    assert_eq!(gui.name(volume), Some("Reset Volume"));
    assert_eq!(gui.name(mute), Some("Reset Mute"));
    // At the form's end, whatever the rows hold.
    let right = |node: NodeId| gui.area(node).unwrap().border_rect().max_x();
    assert_eq!(right(volume), right(form.into()));
    assert_eq!(right(mute), right(form.into()));
    // Each status is beside its button, whatever its length, and at the end without one.
    let left = |node: NodeId| gui.area(node).unwrap().border_rect().min_x();
    let gap = metric(&gui, MetricRole::SPACING_RELATED);
    assert_eq!(right(status[0].into()) + gap, left(volume));
    assert_eq!(right(status[1].into()) + gap, left(mute));
    assert_eq!(right(status[2].into()), right(form.into()));
    // Only what isn't the default can be reset.
    assert!(gui.is_enabled(volume) && !gui.is_enabled(mute));

    // Reset, the button has nothing left to do, so the focus goes to the control.
    gui.set_focus_from_keyboard(volume);
    for event in [tap(Key::Space), key_up(Key::Space)] {
        let (executor, _) = gui.handle_input(event);
        executor.execute(&mut gui, &mut state);
    }
    assert_eq!((state.0, slider.value(&gui)), (1.0, 1.0));
    assert!(!gui.is_enabled(volume));
    assert_eq!(gui.focused(), Some(slider.into()));
}
