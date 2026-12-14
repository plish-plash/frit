//! Group boxes: the heading above the panel, the content's spacing, and what assistive technology reads.

use super::*;
use crate::accessibility::{access_id, accesskit::Role};

/// A group box titled "Layout" with two buttons, at the top left of a laid-out GUI, its heading and panel, and the
/// buttons.
fn group_gui(gui: &mut Gui) -> (WidgetId<GroupBox>, NodeId, NodeId, [WidgetId<Button>; 2]) {
    let a = Button::builder("A").build(gui, |_| {});
    let b = Button::builder("B").build(gui, |_| {});
    let group = GroupBox::builder("Layout").child(a).child(b).build(gui);
    column_gui(gui, &[group.into()]);
    let children = gui.children(group);
    (group, children[0], children[1], [a, b])
}

#[test]
fn the_heading_is_above_the_panel() {
    let mut gui = padded_gui();
    let (group, heading, panel, [a, b]) = group_gui(&mut gui);
    assert_eq!(gui.get_parent(a), Some(panel));
    let related = metric(&gui, MetricRole::SPACING_RELATED);
    let group_rect = gui.get_area(group).unwrap().content_rect;
    let heading_rect = gui.get_area(heading).unwrap().border_rect();
    let panel_area = gui.get_area(panel).unwrap();
    // The heading is at the group box's start, and the panel, with its whole frame, below it.
    assert_eq!(heading_rect.origin, group_rect.origin);
    assert_eq!(panel_area.border_rect().min_y(), heading_rect.max_y() + related);
    assert_eq!(panel_area.border_rect().min_x(), group_rect.min_x());
    assert_eq!(open_sides(&gui, panel), Sides::NONE);
    // The widgets are stacked inside the panel, padded by it.
    let padding = metric(&gui, MetricRole::PANEL_PADDING);
    let (a_rect, b_rect) = (
        gui.get_area(a).unwrap().border_rect(),
        gui.get_area(b).unwrap().border_rect(),
    );
    assert_eq!(
        a_rect.origin,
        panel_area.background_rect.origin + PhysicalVector::new(padding, padding)
    );
    assert_eq!(b_rect.min_y() - a_rect.max_y(), related);
}

#[test]
fn assistive_technology_sees_a_group_named_by_its_title() {
    let mut gui = test_gui();
    let (group, heading, _, _) = group_gui(&mut gui);
    group.set_title(&mut gui, "Appearance");
    let update = gui.accessibility_tree();
    let node = |id: NodeId| {
        update
            .nodes
            .iter()
            .find(|(node, _)| *node == access_id(id))
            .map(|(_, node)| node)
    };
    let group_node = node(group.into()).unwrap();
    assert_eq!(
        (group_node.role(), group_node.label()),
        (Role::Group, Some("Appearance"))
    );
    // The heading only repeats the name, so it is hidden.
    assert!(node(heading).is_none_or(|node| node.is_hidden()));
    assert_eq!(
        gui.get_widget(WidgetId::<Label>(heading, std::marker::PhantomData))
            .unwrap()
            .text(),
        "Appearance"
    );
}
