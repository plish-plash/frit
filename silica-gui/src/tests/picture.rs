//! Icons, pictures and buttons with icons: their sizes, and what assistive technology reads.

use super::*;
use crate::accessibility::{
    access_id,
    accesskit::{self, Role},
};

/// `node` as the root of a laid-out GUI, at most `width` logical pixels wide. Returns the root.
fn show(gui: &mut Gui, node: impl Into<NodeId>, width: i32) -> NodeId {
    let root = NodeBuilder::new()
        .modify_style(|style| {
            style.cross_align = Align::Start;
            style.max_size.width = Limit::Max(width);
        })
        .child(node.into())
        .build(gui);
    gui.set_root(root);
    gui.layout();
    root
}

/// What assistive technology sees for `node`, if anything.
fn access_node(update: &accesskit::TreeUpdate, node: impl Into<NodeId>) -> Option<&accesskit::Node> {
    let id = access_id(node.into());
    update.nodes.iter().find(|(node, _)| *node == id).map(|(_, node)| node)
}

#[test]
fn icons_are_square_and_decorative() {
    let mut gui = test_gui();
    let icon = Icon::builder(IconRole::EDIT_FIND).build(&mut gui);
    show(&mut gui, icon, 400);
    let size = metric(&gui, MetricRole::ICON_SIZE);
    assert_eq!(
        gui.get_area(icon).unwrap().content_rect.size,
        PhysicalSize::new(size, size)
    );
    let update = gui.accessibility_tree();
    assert!(access_node(&update, icon).is_none_or(|node| node.is_hidden()));
    // Every icon role the built-in themes promise is there.
    for role in IconRole::BUILT_IN {
        assert!(gui.theme().icon(*role).is_some(), "{role:?}");
    }
}

#[test]
fn pictures_have_their_natural_size_and_shrink_to_fit() {
    let mut gui = test_gui();
    let picture = Picture::builder(Bitmap::new(40, 20), "A test pattern").build(&mut gui);
    let root = show(&mut gui, picture, 400);
    let size = |gui: &Gui| gui.get_area(picture).unwrap().content_rect.size;
    assert_eq!(size(&gui), PhysicalSize::new(40, 20));
    // Offered half the width, it keeps its proportions.
    gui.modify_style(root, |style| style.max_size.width = Limit::Max(20));
    gui.layout();
    assert_eq!(size(&gui), PhysicalSize::new(20, 10));
    // A new image may have another size.
    gui.modify_style(root, |style| style.max_size.width = Limit::Max(400));
    picture.set_image(&mut gui, Bitmap::new(10, 10));
    gui.layout();
    assert_eq!(size(&gui), PhysicalSize::new(10, 10));
}

#[test]
fn svg_pictures_have_their_declared_size_scaled_and_sizes_can_be_set() {
    let mut gui = test_gui();
    let svg = br#"<svg width="32" height="16" xmlns="http://www.w3.org/2000/svg"><rect width="32" height="16"/></svg>"#;
    let picture = Picture::decorative_builder(Image::from_svg(svg).unwrap()).build(&mut gui);
    show(&mut gui, picture, 400);
    let size = |gui: &Gui| gui.get_area(picture).unwrap().content_rect.size;
    assert_eq!(size(&gui), PhysicalSize::new(32, 16));
    gui.set_scale_factor(1.5);
    gui.layout();
    assert_eq!(size(&gui), PhysicalSize::new(48, 24));
    // A size in grid units replaces the image's.
    gui.set_scale_factor(1.0);
    picture.set_size(&mut gui, Some(Size::new(2, 3)));
    gui.layout();
    let grid = gui.theme().grid();
    assert_eq!(size(&gui), PhysicalSize::new(2 * grid, 3 * grid));
    picture.set_size(&mut gui, None);
    gui.layout();
    assert_eq!(size(&gui), PhysicalSize::new(32, 16));
}

#[test]
fn pictures_are_read_by_their_alt_text_unless_decorative() {
    let mut gui = test_gui();
    let picture = Picture::builder(Bitmap::new(4, 4), "A test pattern").build(&mut gui);
    let decorative = Picture::decorative_builder(Bitmap::new(4, 4)).build(&mut gui);
    let row = NodeBuilder::new().child(picture).child(decorative).build(&mut gui);
    show(&mut gui, row, 400);
    let update = gui.accessibility_tree();
    let node = access_node(&update, picture).unwrap();
    assert_eq!((node.role(), node.label()), (Role::Image, Some("A test pattern")));
    assert!(access_node(&update, decorative).is_none_or(|node| node.is_hidden()));
}

#[test]
fn buttons_show_icons() {
    let mut gui = test_gui();
    let delete = Button::icon_builder("Delete", IconRole::EDIT_DELETE).build(&mut gui, |_| {});
    let open = Button::builder("Open")
        .icon(IconRole::DOCUMENT_OPEN)
        .build(&mut gui, |_| {});
    let row = NodeBuilder::new().child(delete).child(open).build(&mut gui);
    show(&mut gui, row, 400);
    // An icon-only button is a square, the control height on each side.
    let control = metric(&gui, MetricRole::CONTROL_HEIGHT);
    assert_eq!(
        gui.get_area(delete).unwrap().content_rect.size,
        PhysicalSize::new(control, control)
    );
    // A labeled button shows the icon before the label, and is named by the label.
    let children = button_content(&gui, open);
    assert!(
        gui.get_widget(WidgetId::<Icon>(children[0], std::marker::PhantomData))
            .is_some()
    );
    let update = gui.accessibility_tree();
    assert_eq!(access_node(&update, delete).unwrap().label(), Some("Delete"));
    assert_eq!(access_node(&update, open).unwrap().label(), Some("Open"));
}
