//! Spin boxes: stepping, committing what is typed, the wheel, the focus indicator and accessibility.

use std::{cell::RefCell, rc::Rc};

use super::*;
use crate::accessibility::{
    access_id,
    accesskit::{Action, ActionRequest, Role, TreeId},
};

/// A spin box built from `builder`, followed by a button for the focus to move to, in a laid-out GUI, and the values it
/// reported.
fn spin_gui(gui: &mut Gui, builder: SpinBoxBuilder) -> (WidgetId<SpinBox>, Rc<RefCell<Vec<f64>>>) {
    let values = Rc::new(RefCell::new(Vec::new()));
    let spin = {
        let values = values.clone();
        builder.build(gui, move |_, value| values.borrow_mut().push(value))
    };
    let root = NodeBuilder::new()
        .modify_style(|style| {
            style.direction = Direction::Column;
            style.cross_align = Align::Start;
        })
        .child(spin)
        .child(Button::builder("After").build(gui, |_| {}))
        .build(gui);
    gui.set_root(root);
    gui.layout();
    (spin, values)
}

/// The spin box's text field, and its up and down buttons.
fn parts(gui: &Gui, spin: WidgetId<SpinBox>) -> (WidgetId<TextField>, NodeId, NodeId) {
    let children = gui.children(spin);
    let field = WidgetId(children[0], std::marker::PhantomData);
    let buttons = gui.children(children[1]);
    (field, buttons[0], buttons[1])
}

fn typed(gui: &mut Gui, text: &str) {
    for c in text.chars() {
        send(gui, InputEvent::Text(c.to_string()));
    }
}

#[test]
fn buttons_and_keys_step_within_the_range() {
    let mut gui = test_gui();
    let (spin, values) = spin_gui(&mut gui, SpinBox::builder("Count", 0.0..=50.0).value(10.0));
    let (field, up, down) = parts(&gui, spin);
    assert_eq!(field.text(&gui), "10");
    // The buttons split the field's height, and aren't Tab stops.
    let (up_rect, down_rect) = (
        gui.get_area(up).unwrap().content_rect,
        gui.get_area(down).unwrap().content_rect,
    );
    assert_eq!(up_rect.max_y(), down_rect.min_y());
    assert_eq!(up_rect.height(), down_rect.height());
    assert_eq!(up_rect.width(), metric(&gui, MetricRole::SPIN_BUTTON_WIDTH));

    click(&mut gui, up);
    click(&mut gui, down);
    click(&mut gui, down);
    assert_eq!(*values.borrow(), [11.0, 10.0, 9.0]);
    assert_eq!(field.text(&gui), "9");
    // The keys step the value while the field has the focus: Page Up and Page Down by ten steps.
    click(&mut gui, field);
    send(&mut gui, tap(Key::ArrowUp));
    send(&mut gui, tap(Key::PageUp));
    assert_eq!(spin.value(&gui), 20.0);
    send(&mut gui, tap(Key::PageUp));
    send(&mut gui, tap(Key::PageUp));
    send(&mut gui, tap(Key::PageUp));
    assert_eq!(spin.value(&gui), 50.0, "clamped to the range");
    // At the end of the range, stepping further doesn't change the value or call the handler.
    let count = values.borrow().len();
    send(&mut gui, tap(Key::ArrowUp));
    assert_eq!(values.borrow().len(), count);
}

#[test]
fn typing_is_committed_on_enter_or_when_the_focus_leaves() {
    let mut gui = test_gui();
    let (spin, values) = spin_gui(&mut gui, SpinBox::builder("Count", 0.0..=50.0).value(10.0));
    let (field, _, _) = parts(&gui, spin);
    click(&mut gui, field);
    send(&mut gui, key(Modifiers::COMMAND, Key::A));
    typed(&mut gui, "42");
    // Typing alone doesn't commit.
    assert!(values.borrow().is_empty());
    send(&mut gui, tap(Key::Enter));
    assert_eq!(*values.borrow(), [42.0]);
    // Something that isn't a number is replaced by the value before.
    send(&mut gui, key(Modifiers::COMMAND, Key::A));
    typed(&mut gui, "abc");
    send(&mut gui, tap(Key::Enter));
    assert_eq!(field.text(&gui), "42");
    assert_eq!(values.borrow().len(), 1);
    // Leaving the field commits, clamped to the range.
    send(&mut gui, key(Modifiers::COMMAND, Key::A));
    typed(&mut gui, "99");
    send(&mut gui, tap(Key::Tab));
    assert_eq!(*values.borrow(), [42.0, 50.0]);
    assert_eq!(field.text(&gui), "50");
    // Stepping starts from what is typed.
    click(&mut gui, field);
    send(&mut gui, key(Modifiers::COMMAND, Key::A));
    typed(&mut gui, "30");
    send(&mut gui, tap(Key::ArrowDown));
    assert_eq!(spin.value(&gui), 29.0);
}

#[test]
fn focus_lost_from_app_code_commits_with_the_next_events() {
    let mut gui = test_gui();
    let (spin, values) = spin_gui(&mut gui, SpinBox::builder("Count", 0.0..=50.0));
    let (field, _, _) = parts(&gui, spin);
    click(&mut gui, field);
    typed(&mut gui, "7");
    // The app moves the focus away outside input. The commit runs with the next events the host runs.
    gui.clear_focus();
    assert!(values.borrow().is_empty());
    EventExecutor::new().execute(&mut gui, &mut ());
    assert_eq!(*values.borrow(), [7.0]);
}

#[test]
fn values_are_rounded_to_the_decimals() {
    let mut gui = test_gui();
    let (spin, values) = spin_gui(
        &mut gui,
        SpinBox::builder("Opacity", 0.0..=1.0).value(0.5).step(0.05).decimals(2),
    );
    let (field, up, _) = parts(&gui, spin);
    assert_eq!(field.text(&gui), "0.50");
    click(&mut gui, up);
    assert_eq!(field.text(&gui), "0.55");
    click(&mut gui, field);
    send(&mut gui, key(Modifiers::COMMAND, Key::A));
    typed(&mut gui, "0.333");
    send(&mut gui, tap(Key::Enter));
    assert_eq!(*values.borrow(), [0.55, 0.33]);
    // Setting the value from the app doesn't call the handler.
    spin.set_value(&mut gui, 2.0);
    assert_eq!((spin.value(&gui), field.text(&gui)), (1.0, "1.00".to_string()));
    assert_eq!(values.borrow().len(), 2);
}

#[test]
fn the_wheel_steps_only_while_focused() {
    let mut gui = test_gui();
    let (spin, _) = spin_gui(&mut gui, SpinBox::builder("Count", 0.0..=50.0).value(10.0));
    let (field, _, _) = parts(&gui, spin);
    let center = gui.get_area(field).unwrap().content_rect.center();
    send(&mut gui, InputEvent::MouseMotion(center));
    send(&mut gui, wheel_down(1.0));
    assert_eq!(spin.value(&gui), 10.0, "not focused");
    click(&mut gui, field);
    send(&mut gui, wheel_down(2.0));
    assert_eq!(spin.value(&gui), 8.0);
}

#[test]
fn the_focus_indicator_frames_the_whole_spin_box() {
    let mut gui = test_gui();
    let (spin, _) = spin_gui(&mut gui, SpinBox::builder("Count", 0.0..=50.0));
    let (field, _, _) = parts(&gui, spin);
    send(&mut gui, tap(Key::Tab));
    assert_eq!(gui.focused(), Some(field.into()));
    assert_eq!(gui.focus_indicator(), Some(spin.into()));
}

#[test]
fn assistive_technology_sees_a_spin_button() {
    let mut gui = test_gui();
    let (spin, values) = spin_gui(&mut gui, SpinBox::builder("Count", 0.0..=50.0).value(10.0));
    let update = gui.accessibility_tree();
    let node = update
        .nodes
        .iter()
        .find(|(id, _)| *id == access_id(spin.into()))
        .map(|(_, node)| node)
        .unwrap();
    assert_eq!(
        (node.role(), node.label(), node.numeric_value()),
        (Role::SpinButton, Some("Count"), Some(10.0))
    );
    assert_eq!(
        (node.min_numeric_value(), node.max_numeric_value()),
        (Some(0.0), Some(50.0))
    );
    // The buttons are hidden: the spin box handles the actions that step it.
    let (_, up, _) = parts(&gui, spin);
    assert!(
        update
            .nodes
            .iter()
            .find(|(id, _)| *id == access_id(up))
            .is_none_or(|(_, node)| node.is_hidden())
    );
    let executor = gui.handle_accessibility_action(&ActionRequest {
        action: Action::Increment,
        target_tree: TreeId::ROOT,
        target_node: access_id(spin.into()),
        data: None,
    });
    executor.execute(&mut gui, &mut ());
    assert_eq!(*values.borrow(), [11.0]);
}
