//! The accessibility tree, and actions requested by assistive technology.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use super::*;
use crate::accessibility::{
    access_id,
    accesskit::{Action, ActionData, ActionRequest, Node as AccessNode, Role, Toggled, TreeId, TreeUpdate},
};

/// The nodes of a tree update by id.
fn nodes(update: &TreeUpdate) -> HashMap<u64, &AccessNode> {
    update.nodes.iter().map(|(id, node)| (id.0, node)).collect()
}

fn node<'a>(nodes: &'a HashMap<u64, &AccessNode>, id: impl Into<NodeId>) -> &'a AccessNode {
    nodes[&access_id(id.into()).0]
}

fn request(action: Action, target: impl Into<NodeId>, data: Option<ActionData>) -> ActionRequest {
    ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: access_id(target.into()),
        data,
    }
}

/// Performs an accessibility action and runs its events.
fn act(gui: &mut Gui, request: ActionRequest) {
    let executor = gui.handle_accessibility_action(&request);
    executor.execute(gui, &mut ());
}

fn column(gui: &mut Gui, children: &[NodeId]) -> NodeId {
    let root = NodeBuilder::new()
        .modify_style(|style| {
            style.direction = Direction::Column;
            style.cross_align = Align::Start;
        })
        .children(children.iter().copied())
        .build(gui);
    gui.set_root(root);
    gui.layout();
    root
}

#[test]
fn a_selected_content_button_is_current() {
    use crate::accessibility::accesskit::AriaCurrent;
    let mut gui = test_gui();
    let active = Button::content_builder("Terminal")
        .selected(true)
        .build(&mut gui, |_| {});
    let other = Button::content_builder("Editor").build(&mut gui, |_| {});
    column(&mut gui, &[active.into(), other.into()]);
    let update = gui.accessibility_tree();
    let nodes = nodes(&update);
    let active = node(&nodes, active);
    assert_eq!(active.role(), Role::Button);
    assert_eq!(active.aria_current(), Some(AriaCurrent::True));
    // Buttons aren't selectable or toggled to assistive technology.
    assert_eq!(active.is_selected(), None);
    assert_eq!(active.toggled(), None);
    assert_eq!(node(&nodes, other).aria_current(), None);
}

#[test]
fn widgets_report_roles_names_and_state() {
    let mut gui = test_gui();
    let label = Label::builder("Settings").build(&mut gui);
    let save = Button::builder("Save").build(&mut gui, |_| {});
    let alignment = SegmentedControl::builder("Alignment", [(0, "Left"), (1, "Right")])
        .selected_index(1)
        .build(&mut gui, |_, _| {});
    let style = SegmentedControl::multiple_builder("Style", [(0, "Bold")])
        .selected_indices([0])
        .build(&mut gui, |_, _, _| {});
    let updates = Button::checkbox_builder("Check for updates").build(&mut gui, |_, _| {});
    let volume = Slider::builder("Volume", 0.0..=1.0).build(&mut gui, |_, _| {});
    volume.set_value(&mut gui, 0.25);
    let language = DropdownButton::builder("Language", [(1, "English"), (2, "Deutsch")])
        .selected_index(1)
        .build(&mut gui, |_, _| {});
    let disabled = Button::builder("Delete").enabled(false).build(&mut gui, |_| {});
    let root = column(
        &mut gui,
        &[
            label.into(),
            save.into(),
            alignment.into(),
            style.into(),
            updates.into(),
            volume.into(),
            language.into(),
            disabled.into(),
        ],
    );
    let update = gui.accessibility_tree();
    let nodes = nodes(&update);

    // The window holds the root.
    let window = nodes[&update.focus.0];
    assert_eq!(window.role(), Role::Window);
    assert_eq!(window.children(), [access_id(root)]);

    assert_eq!(node(&nodes, label).role(), Role::Label);
    assert_eq!(node(&nodes, label).value(), Some("Settings"));
    // A button is named after the label inside it.
    let save = node(&nodes, save);
    assert_eq!((save.role(), save.label()), (Role::Button, Some("Save")));
    assert!(save.supports_action(Action::Click) && save.supports_action(Action::Focus));
    // A single-selection segmented control is a radio group of radio buttons, each named by its label.
    let group = node(&nodes, alignment);
    assert_eq!((group.role(), group.label()), (Role::RadioGroup, Some("Alignment")));
    let right = node(&nodes, gui.children(alignment)[1]);
    assert_eq!(
        (right.role(), right.label(), right.toggled()),
        (Role::RadioButton, Some("Right"), Some(Toggled::True))
    );
    // With multiple selection, it is a group of toggle buttons.
    assert_eq!(node(&nodes, style).role(), Role::Group);
    let bold = node(&nodes, gui.children(style)[0]);
    assert_eq!((bold.role(), bold.toggled()), (Role::Button, Some(Toggled::True)));
    let updates = node(&nodes, updates);
    assert_eq!(
        (updates.role(), updates.label(), updates.toggled()),
        (Role::CheckBox, Some("Check for updates"), Some(Toggled::False))
    );
    let volume = node(&nodes, volume);
    assert_eq!(
        (volume.role(), volume.label(), volume.numeric_value()),
        (Role::Slider, Some("Volume"), Some(0.25))
    );
    // A dropdown is named by its name, and its value is the selected option.
    let language = node(&nodes, language);
    assert_eq!(
        (language.role(), language.label(), language.value()),
        (Role::ComboBox, Some("Language"), Some("Deutsch"))
    );
    assert_eq!(language.is_expanded(), Some(false));
    let disabled = node(&nodes, disabled);
    assert!(disabled.is_disabled() && !disabled.supports_action(Action::Click));
    assert!(!disabled.supports_action(Action::Focus));
}

#[test]
fn tree_follows_focus_visibility_and_popups() {
    let mut gui = test_gui();
    let a = Button::builder("A").build(&mut gui, |_| {});
    let hidden = Button::builder("Hidden").build(&mut gui, |_| {});
    gui.modify_style(hidden, |style| style.visibility = Visibility::Collapsed);
    let popup = Label::builder("Popup").build(&mut gui);
    column(&mut gui, &[a.into(), hidden.into()]);
    let anchor = anchor_at(&mut gui, 100, 100);
    gui.add_popup(popup, anchor, false);
    gui.set_focus(a);
    let update = gui.accessibility_tree();
    let nodes = nodes(&update);
    assert_eq!(update.focus, access_id(a.into()));
    assert!(!nodes.contains_key(&access_id(hidden.into()).0));
    // Popups are children of the window, after the root.
    let window = nodes[&update.tree.as_ref().unwrap().root.0];
    assert_eq!(window.children()[1], access_id(popup.into()));
    // Bounds are the content box, in physical pixels.
    let bounds = node(&nodes, popup).bounds().unwrap();
    assert_eq!((bounds.x0, bounds.y0), (100.0, 100.0));
}

#[test]
fn bounds_follow_scrolling() {
    let mut gui = test_gui();
    let filler = gui.create_node(Style {
        min_size: Size::new(10, 1000),
        ..Default::default()
    });
    let last = Label::builder("Last").build(&mut gui);
    let size = Size::new(200, 100);
    let container = ScrollArea::builder()
        .modify_style(|style| {
            style.min_size = size;
            style.max_size = size.into();
        })
        .child(filler)
        .child(last)
        .vertical_scroll()
        .build(&mut gui);
    column(&mut gui, &[container.into()]);
    let laid_out = gui.get_area(last).unwrap().content_rect;
    container.set_scroll(&mut gui, Axis::Vertical, 1.0);
    let update = gui.accessibility_tree();
    let nodes = nodes(&update);
    let bounds = node(&nodes, last).bounds().unwrap();
    assert!(
        bounds.y0 < laid_out.min_y() as f64,
        "the label is drawn moved up, and reported where it is drawn"
    );
    // The viewport, inside the frame and around the column that pads the content, is the scroll view.
    let padded = gui.get_parent(last).unwrap();
    let area = node(&nodes, gui.get_parent(padded).unwrap());
    assert_eq!(area.role(), Role::ScrollView);
    assert!(area.scroll_y().unwrap() > 0.0);
    assert!(area.supports_action(Action::ScrollUp));
}

#[test]
fn actions_do_what_the_widgets_do() {
    let mut gui = test_gui();
    let clicks = Rc::new(Cell::new(0));
    let button = {
        let clicks = clicks.clone();
        Button::builder("OK").build(&mut gui, move |_| clicks.set(clicks.get() + 1))
    };
    let checkbox = Button::checkbox_builder("Check").build(&mut gui, |_, _| {});
    let values = Rc::new(RefCell::new(Vec::new()));
    let slider = {
        let values = values.clone();
        Slider::builder("Value", 0.0..=1.0).build(&mut gui, move |_, value| values.borrow_mut().push(value))
    };
    column(&mut gui, &[button.into(), checkbox.into(), slider.into()]);

    act(&mut gui, request(Action::Click, button, None));
    assert_eq!(clicks.get(), 1);
    act(&mut gui, request(Action::Click, checkbox, None));
    assert!(checkbox.toggled(&gui));
    act(&mut gui, request(Action::Focus, slider, None));
    assert_eq!(gui.focused(), Some(slider.into()));
    act(&mut gui, request(Action::Increment, slider, None));
    act(
        &mut gui,
        request(Action::SetValue, slider, Some(ActionData::NumericValue(0.75))),
    );
    assert_eq!(*values.borrow(), [0.05, 0.75]);
    // A deleted node is ignored.
    gui.delete(button);
    act(&mut gui, request(Action::Click, button, None));
    assert_eq!(clicks.get(), 1);
}

#[test]
fn dropdown_expands_from_assistive_technology() {
    let mut gui = test_gui();
    let dropdown = DropdownButton::builder("Choice", [(1, "One"), (2, "Two")]).build(&mut gui, |_, _| {});
    column(&mut gui, &[dropdown.into()]);
    act(&mut gui, request(Action::Expand, dropdown, None));
    assert_eq!(gui.popups.len(), 1);
    let update = gui.accessibility_tree();
    let nodes = nodes(&update);
    assert_eq!(node(&nodes, dropdown).is_expanded(), Some(true));
    let menu = node(&nodes, gui.popups[0].node);
    assert_eq!(menu.role(), Role::Menu);
    let item = node(&nodes, gui.children[gui.popups[0].node][1]);
    assert_eq!((item.role(), item.label()), (Role::MenuItem, Some("Two")));
    // The focus moved into the menu.
    assert_eq!(update.focus, access_id(gui.children[gui.popups[0].node][0]));
}
