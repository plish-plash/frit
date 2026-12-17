//! Disabled nodes: inherited by their descendants, and kept out of focus, input and assistive technology's actions.

use super::*;
use crate::accessibility::{
    access_id,
    accesskit::{Action, ActionRequest, TreeId},
};

/// A text field and a slider in a container, laid out as the root, and the container.
fn settings_gui(gui: &mut Gui) -> (NodeId, WidgetId<TextField>, WidgetId<Slider>) {
    let field = TextField::builder("Name").build(gui, |_, _| {});
    let slider = Slider::builder("Volume", 0.0..=1.0).build(gui, |_, _| {});
    let group = NodeBuilder::new()
        .modify_style(|style| style.direction = Direction::Column)
        .child(field)
        .child(slider)
        .build(gui);
    column_gui(gui, &[group]);
    (group, field, slider)
}

#[test]
fn a_disabled_container_disables_what_is_inside() {
    let mut gui = test_gui();
    let (group, field, slider) = settings_gui(&mut gui);
    gui.set_enabled(group, false);
    assert!(!gui.is_enabled(group) && !gui.is_enabled(field) && !gui.is_enabled(slider));

    // Clicks and Tab don't focus anything inside, and typing changes nothing.
    click(&mut gui, field);
    assert_eq!(gui.focused(), None);
    send(&mut gui, tap(Key::Tab));
    assert_eq!(gui.focused(), None);
    send(&mut gui, InputEvent::Text("x".to_string()));
    assert_eq!(field.text(&gui), "");

    // Enabling the container enables them again; a node disabled itself stays disabled.
    gui.set_enabled(slider, false);
    gui.set_enabled(group, true);
    assert!(gui.is_enabled(field) && !gui.is_enabled(slider));
    click(&mut gui, field);
    assert_eq!(gui.focused(), Some(field.into()));
}

#[test]
fn disabling_takes_the_focus_and_the_capture() {
    let mut gui = test_gui();
    let (group, field, slider) = settings_gui(&mut gui);
    click(&mut gui, field);
    assert_eq!(gui.focused(), Some(field.into()));
    // Pressing the slider captures the pointer, and focuses it.
    let center = gui.area(slider).unwrap().content_rect.center();
    send(&mut gui, InputEvent::MouseMotion(center));
    send(&mut gui, press());
    assert_eq!(gui.captured, Some(slider.into()));
    gui.set_enabled(group, false);
    assert_eq!(gui.focused(), None);
    assert_eq!(gui.captured, None);
    // The drag doesn't move it.
    let value = slider.value(&gui);
    send(&mut gui, InputEvent::MouseMotion(center + PhysicalVector::new(40, 0)));
    send(&mut gui, release());
    assert_eq!(slider.value(&gui), value);
}

#[test]
fn assistive_technology_sees_disabled_widgets_without_actions() {
    let mut gui = test_gui();
    let (_, _, slider) = settings_gui(&mut gui);
    let slider_node = |gui: &mut Gui| {
        let update = gui.accessibility_tree();
        update
            .nodes
            .into_iter()
            .find(|(id, _)| *id == access_id(slider.into()))
            .unwrap()
            .1
    };
    assert!(slider_node(&mut gui).supports_action(Action::Increment));
    gui.set_enabled(slider, false);
    let node = slider_node(&mut gui);
    assert!(node.is_disabled());
    assert!(!node.supports_action(Action::Increment) && !node.supports_action(Action::Focus));
    // A request from an older tree is ignored.
    let executor = gui.handle_accessibility_action(&ActionRequest {
        action: Action::Increment,
        target_tree: TreeId::ROOT,
        target_node: access_id(slider.into()),
        data: None,
    });
    executor.execute(&mut gui, &mut ());
    assert_eq!(slider.value(&gui), 0.0);
}

#[test]
fn builders_start_disabled() {
    let mut gui = test_gui();
    let field = TextField::builder("Name").enabled(false).build(&mut gui, |_, _| {});
    let group = NodeBuilder::new().enabled(false).build(&mut gui);
    assert!(!gui.is_enabled(field) && !gui.is_enabled(group));
}
