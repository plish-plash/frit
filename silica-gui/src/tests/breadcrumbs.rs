//! Breadcrumbs: dropping the items that don't fit, the menu of those dropped, and going back.

use super::*;

/// The text of the label inside `node`, a segment or menu item.
fn label_text(gui: &Gui, node: NodeId) -> String {
    gui.children(node)
        .iter()
        .find_map(|child| gui.get_widget(WidgetId::<Label>(*child, std::marker::PhantomData)))
        .unwrap()
        .text()
}

/// Breadcrumbs from `/` to `/home/ada/projects/silica/silica-gui/src`, in a column `width` pixels wide, and the items
/// the handler was called with.
fn breadcrumbs(gui: &mut Gui, width: i32) -> (WidgetId<Breadcrumbs<usize>>, Rc<RefCell<Vec<usize>>>) {
    let selected = Rc::new(RefCell::new(Vec::new()));
    let seen = selected.clone();
    let folders = ["Computer", "home", "ada", "projects", "silica", "silica-gui", "src"];
    let crumbs = Breadcrumbs::builder("Location", folders.into_iter().enumerate())
        .build(gui, move |_, item| seen.borrow_mut().push(item));
    gui.set_area(PhysicalRect::new(
        PhysicalPoint::origin(),
        PhysicalSize::new(width, 600),
    ));
    let root = NodeBuilder::new()
        .modify_style(|style| {
            style.direction = Direction::Column;
            style.cross_align = Align::Start;
        })
        .child(crumbs)
        .build(gui);
    gui.set_root(root);
    gui.layout();
    (crumbs, selected)
}

/// The labels of `crumbs`' segments that are shown, in order, with "…" for the ellipsis segment.
fn shown(gui: &Gui, crumbs: WidgetId<Breadcrumbs<usize>>) -> Vec<String> {
    gui.children(crumbs)
        .iter()
        .filter(|segment| !gui.get_area(**segment).unwrap().hidden)
        .map(|segment| label_text(gui, *segment))
        .collect()
}

#[test]
fn everything_shows_when_it_fits() {
    let mut gui = test_gui();
    let (crumbs, _) = breadcrumbs(&mut gui, 800);
    assert_eq!(
        shown(&gui, crumbs),
        ["Computer", "home", "ada", "projects", "silica", "silica-gui", "src"]
    );
    assert_eq!(crumbs.current(&gui), Some(6));
    // The current item is drawn selected.
    let segments = &gui.get_widget(crumbs).unwrap().segments;
    let on: Vec<bool> = segments.iter().map(|segment| segment.is_on(&gui)).collect();
    assert_eq!(on, [false, false, false, false, false, false, true]);
}

#[test]
fn items_after_the_first_are_dropped_and_listed_in_a_menu() {
    let mut gui = test_gui();
    let (crumbs, selected) = breadcrumbs(&mut gui, 300);
    let shown = shown(&gui, crumbs);
    // The first item, the ellipsis, then the deepest items that fit, whole.
    assert_eq!(shown[..2], ["Computer", "…"]);
    assert_eq!(shown.last().unwrap(), "src");
    assert!(shown.len() < 8);
    let right = gui
        .children(crumbs)
        .iter()
        .map(|segment| gui.get_area(*segment).unwrap());
    let right = right
        .filter(|area| !area.hidden)
        .map(|area| area.border_rect().max_x())
        .max();
    assert!(right.unwrap() <= 300);

    // The ellipsis lists the dropped items in order, and choosing one goes back to it.
    let more = gui.children(crumbs)[1];
    click(&mut gui, more);
    let menu = gui.popups[0].node;
    let items: Vec<String> = gui.children(menu).iter().map(|item| label_text(&gui, *item)).collect();
    let dropped = 8 - shown.len();
    assert_eq!(items, ["home", "ada", "projects", "silica", "silica-gui"][..dropped]);
    let home = gui.children(menu)[0];
    click(&mut gui, home);
    assert!(gui.popups.is_empty());
    assert_eq!(*selected.borrow(), [1]);
    assert_eq!(crumbs.items(&gui), [0, 1]);
    gui.layout();
    assert_eq!(self::shown(&gui, crumbs), ["Computer", "home"]);
}

#[test]
fn activating_an_earlier_item_goes_back_to_it() {
    let mut gui = test_gui();
    let (crumbs, selected) = breadcrumbs(&mut gui, 800);
    // The current item does nothing.
    let current = gui.children(crumbs)[7];
    click(&mut gui, current);
    assert!(selected.borrow().is_empty());

    let ada = gui.children(crumbs)[3];
    click(&mut gui, ada);
    assert_eq!(*selected.borrow(), [2]);
    assert_eq!(crumbs.current(&gui), Some(2));
    gui.layout();
    assert_eq!(shown(&gui, crumbs), ["Computer", "home", "ada"]);

    // The app opens another folder.
    crumbs.set_items(&mut gui, [(0, "Computer"), (1, "home"), (2, "ada"), (7, "Music")]);
    gui.layout();
    assert_eq!(shown(&gui, crumbs), ["Computer", "home", "ada", "Music"]);
    assert!(selected.borrow().len() == 1);
}
