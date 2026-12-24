//! Tree views: expanding and collapsing with the pointer and the keyboard, the selection, loading on demand, changing
//! the items, long trees, dropping on items, and what assistive technology reads.

use std::{cell::RefCell, rc::Rc, time::Duration};

use web_time::Instant;

use super::*;
use crate::accessibility::{
    access_id,
    accesskit::{Action, ActionRequest, Role, TreeId},
};

type Tree<M = SingleSelection> = WidgetId<TreeView<String, M>>;

#[allow(clippy::ptr_arg)]
fn label_row(gui: &mut Gui, name: &String) -> NodeId {
    Label::builder(name).build(gui).into()
}

/// The items of the test trees: a holds b, which holds c, and d; e is empty.
struct Ids {
    a: TreeItemId,
    b: TreeItemId,
    c: TreeItemId,
    d: TreeItemId,
    e: TreeItemId,
}

fn fill<M: 'static>(gui: &mut Gui, tree: Tree<M>) -> Ids {
    let mut insert = |parent, name: &str| tree.insert(gui, parent, name.to_string());
    let a = insert(None, "a");
    let b = insert(Some(a), "b");
    let c = insert(Some(b), "c");
    let d = insert(Some(a), "d");
    let e = insert(None, "e");
    Ids { a, b, c, d, e }
}

/// `tree` as the root of a laid-out GUI, `height` logical pixels tall.
fn show<M: 'static>(gui: &mut Gui, tree: Tree<M>, height: i32) {
    let root = Gui::column().child(tree).build(gui);
    gui.set_fixed_size(tree, FixedSize::new(Some(200), Some(height)));
    gui.set_root(root);
    gui.layout();
}

/// The names of the items shown, from the top.
fn shown<M: 'static>(gui: &Gui, tree: Tree<M>) -> String {
    let shown = gui.get_widget(tree).unwrap().shown();
    shown.into_iter().map(|id| tree.item(gui, id).unwrap()).collect()
}
fn row<M: 'static>(gui: &Gui, tree: Tree<M>, id: TreeItemId) -> NodeId {
    gui.get_widget(tree).unwrap().row(id).unwrap()
}
/// Clicks the arrow of `id`, which is just before the item's content.
fn click_arrow<M: 'static>(gui: &mut Gui, tree: Tree<M>, id: TreeItemId) {
    gui.layout();
    let content = gui.children(row(gui, tree, id))[1];
    let rect = gui.area(content).unwrap().border_rect();
    let arrow = PhysicalPoint::new(rect.min_x() - 4, rect.center().y);
    send(gui, InputEvent::MouseMotion(arrow));
    send(gui, press());
    send(gui, release());
    gui.layout();
}

#[test]
fn arrows_and_keys_expand_and_collapse() {
    let mut gui = test_gui();
    let selected = Rc::new(RefCell::new(Vec::new()));
    let tree = {
        let selected = selected.clone();
        TreeView::builder("Tree", label_row).build(&mut gui, move |_, id| selected.borrow_mut().push(id))
    };
    let Ids { a, b, c, d, .. } = fill(&mut gui, tree);
    show(&mut gui, tree, 300);
    assert_eq!(shown(&gui, tree), "ae");
    // The arrow leaves the selection alone.
    click_arrow(&mut gui, tree, a);
    assert_eq!(shown(&gui, tree), "abde");
    assert_eq!(tree.selected_item(&gui), None);
    // The items inside are indented, by the same for each level.
    click_arrow(&mut gui, tree, b);
    let left = |id| {
        let content = gui.children(row(&gui, tree, id))[1];
        gui.area(content).unwrap().content_rect.min_x()
    };
    assert!(left(b) > left(a));
    assert_eq!(left(c) - left(b), left(b) - left(a));
    assert_eq!(left(d), left(b));

    // An item that has nothing inside it has no arrow: the place for one is part of the row.
    click_arrow(&mut gui, tree, d);
    assert_eq!(tree.selected_item(&gui), Some(d));
    // Left goes to the item around it, then collapses it, and Right does the opposite.
    for key in [Key::ArrowLeft, Key::ArrowLeft] {
        send(&mut gui, tap(key));
    }
    assert_eq!((shown(&gui, tree).as_str(), tree.selected_item(&gui)), ("ae", Some(a)));
    send(&mut gui, tap(Key::ArrowRight));
    // b is still expanded.
    assert_eq!(
        (shown(&gui, tree).as_str(), tree.selected_item(&gui)),
        ("abcde", Some(a))
    );
    send(&mut gui, tap(Key::ArrowRight));
    send(&mut gui, tap(Key::ArrowRight));
    assert_eq!(tree.selected_item(&gui), Some(c));
    assert_eq!(*selected.borrow(), [d, a, b, c]);
    // Enter expands and collapses, without a handler for it. An item with nothing inside it does nothing.
    send(&mut gui, tap(Key::Enter));
    send(&mut gui, tap(Key::ArrowUp));
    send(&mut gui, tap(Key::Enter));
    assert_eq!(shown(&gui, tree), "abde");
    send(&mut gui, tap(Key::Enter));
    assert_eq!(shown(&gui, tree), "abcde");
}

#[test]
fn collapsing_selects_the_item_instead_of_those_inside_it() {
    let mut gui = test_gui();
    let selections = Rc::new(RefCell::new(Vec::new()));
    let tree = {
        let selections = selections.clone();
        TreeView::multiple_builder("Tree", label_row).build(&mut gui, move |_, ids| selections.borrow_mut().push(ids))
    };
    let Ids { a, b, c, d, e } = fill(&mut gui, tree);
    show(&mut gui, tree, 300);
    // Selecting an item shows it.
    tree.set_selected_items(&mut gui, [c, d, e]);
    assert_eq!(shown(&gui, tree), "abcde");
    assert_eq!(tree.selected_items(&gui), [c, d, e]);
    click_arrow(&mut gui, tree, b);
    assert_eq!(tree.selected_items(&gui), [b, d, e]);
    click_arrow(&mut gui, tree, a);
    assert_eq!(tree.selected_items(&gui), [a, e]);
    // The handler hears of it, and of nothing when the selection stays.
    click_arrow(&mut gui, tree, a);
    assert_eq!(*selections.borrow(), [vec![b, d, e], vec![a, e]]);
    // From code, it isn't called.
    tree.set_selected_items(&mut gui, [d]);
    tree.set_expanded(&mut gui, a, false);
    assert!(tree.is_item_selected(&gui, a) && !tree.is_item_selected(&gui, d));
    assert_eq!(selections.borrow().len(), 2);
}

#[test]
fn items_inside_are_added_when_one_is_expanded() {
    let mut gui = test_gui();
    let expanded = Rc::new(RefCell::new(Vec::new()));
    let tree = {
        let expanded = expanded.clone();
        TreeView::builder("Tree", label_row)
            .on_expanded(move |mut context, id| {
                expanded.borrow_mut().push(id);
                let tree = context.widget();
                let gui = context.gui();
                if tree.children(gui, Some(id)).is_empty() {
                    let name = tree.item(gui, id).unwrap();
                    let items = tree.extend(gui, Some(id), [format!("{name}1"), format!("{name}2")]);
                    tree.set_has_children(gui, items[0], true);
                }
            })
            .build(&mut gui, |_, _| {})
    };
    let x = tree.insert(&mut gui, None, "x".to_string());
    tree.set_has_children(&mut gui, x, true);
    show(&mut gui, tree, 300);
    click_arrow(&mut gui, tree, x);
    assert_eq!(shown(&gui, tree), "xx1x2");
    // Expanding from code asks for them too, with the next events, and again for an item that has them.
    let x1 = tree.children(&gui, Some(x))[0];
    tree.set_expanded(&mut gui, x1, true);
    assert!(gui.has_queued_events());
    EventExecutor::new().execute(&mut gui, &mut ());
    assert_eq!(shown(&gui, tree), "xx1x11x12x2");
    click_arrow(&mut gui, tree, x);
    click_arrow(&mut gui, tree, x);
    assert_eq!(*expanded.borrow(), [x, x1, x]);

    // There turned out to be none: no arrow, so Right doesn't expand it.
    let x11 = tree.children(&gui, Some(x1))[0];
    tree.set_has_children(&mut gui, x11, false);
    tree.set_selected_item(&mut gui, Some(x11));
    gui.set_focus(gui.get_widget(tree).unwrap().content());
    send(&mut gui, tap(Key::ArrowRight));
    assert!(!tree.is_expanded(&gui, x11));
}

#[test]
fn items_are_inserted_moved_and_removed() {
    let mut gui = test_gui();
    let tree = TreeView::builder("Tree", label_row).build(&mut gui, |_, _| {});
    let Ids { a, b, c, d, e } = fill(&mut gui, tree);
    show(&mut gui, tree, 300);
    tree.set_selected_item(&mut gui, Some(c));
    // After everything that shows inside the one before it.
    let f = tree.insert_at(&mut gui, Some(a), 1, "f".to_string());
    assert_eq!(shown(&gui, tree), "abcfde");
    assert_eq!(tree.children(&gui, Some(a)), [b, f, d]);

    // Moving takes what is inside along, and the selection.
    assert!(tree.move_item(&mut gui, b, None, 2));
    assert_eq!(shown(&gui, tree), "afdebc");
    assert_eq!(tree.selected_item(&gui), Some(c));
    assert!(tree.move_item(&mut gui, a, Some(b), 0));
    assert_eq!(shown(&gui, tree), "ebafdc");
    // Not into itself, or something inside it.
    assert!(!tree.move_item(&mut gui, b, Some(b), 0));
    assert!(!tree.move_item(&mut gui, b, Some(d), 0));
    // Into a collapsed item, which is selected instead.
    assert!(tree.move_item(&mut gui, b, Some(e), 0));
    assert_eq!((shown(&gui, tree).as_str(), tree.selected_item(&gui)), ("e", Some(e)));
    // The rows that are built are those of the items shown, in order.
    gui.layout();
    let content = gui.get_widget(tree).unwrap().content();
    assert_eq!(gui.children(content), [row(&gui, tree, e)]);

    // Removing an item removes what is inside it, and its id does nothing from then on.
    tree.set_selected_item(&mut gui, Some(a));
    assert_eq!(shown(&gui, tree), "ebafdc");
    assert_eq!(tree.remove(&mut gui, a), Some("a".to_string()));
    assert_eq!((shown(&gui, tree).as_str(), tree.len(&gui)), ("ebc", 3));
    assert_eq!(tree.selected_item(&gui), None);
    assert!(!tree.contains(&gui, d));
    let none = tree.insert(&mut gui, Some(a), "g".to_string());
    assert!(!tree.contains(&gui, none) && tree.len(&gui) == 3);
    tree.set_item(&mut gui, a, "g".to_string());
    tree.set_item(&mut gui, c, "h".to_string());
    assert_eq!(shown(&gui, tree), "ebh");
    tree.clear(&mut gui);
    gui.layout();
    assert!(tree.is_empty(&gui) && gui.children(content).is_empty());
}

#[test]
fn a_long_tree_builds_the_rows_in_view() {
    let mut gui = test_gui();
    let tree = TreeView::builder("Tree", label_row).build(&mut gui, |_, _| {});
    let top = tree.extend(&mut gui, None, (0..100).map(|index| format!("top {index}")));
    for id in &top {
        tree.extend(&mut gui, Some(*id), (0..1000).map(|index| format!("item {index}")));
    }
    show(&mut gui, tree, 300);
    let content = gui.get_widget(tree).unwrap().content();
    let built = |gui: &Gui| gui.children(content).len();
    // Where a row is below the top of the view.
    let y = |gui: &Gui, id| {
        let viewport = gui.parent(content).unwrap();
        let area = gui.area(viewport).unwrap();
        let offset = gui.nodes[viewport]
            .widget
            .as_ref()
            .unwrap()
            .scroll_offset(area)
            .unwrap();
        gui.area(row(gui, tree, id)).unwrap().border_rect().min_y() + offset.y - area.content_rect.min_y()
    };
    // Scrolled to the end, expanding the last item leaves it where it is, with what is inside it below.
    let last = top[99];
    tree.reveal_item(&mut gui, last);
    gui.layout();
    let before = y(&gui, last);
    assert!(before > 200);
    click_arrow(&mut gui, tree, last);
    assert_eq!(y(&gui, last), before);
    assert!(built(&gui) < 200, "{} rows", built(&gui));
    // Going to an item far into another expands that and scrolls to it.
    let item = tree.children(&gui, Some(top[50]))[700];
    tree.reveal_item(&mut gui, item);
    gui.layout();
    assert!((0..300).contains(&y(&gui, item)));
    assert!(built(&gui) < 200, "{} rows", built(&gui));
    // Collapsing with the keyboard goes back to the item around it.
    tree.set_selected_item(&mut gui, Some(item));
    gui.set_focus(content);
    send(&mut gui, tap(Key::ArrowLeft));
    send(&mut gui, tap(Key::ArrowLeft));
    gui.layout();
    assert_eq!(tree.selected_item(&gui), Some(top[50]));
    assert!((0..300).contains(&y(&gui, top[50])));
}

#[test]
fn items_take_drops_and_expand_for_them() {
    let mut gui = test_gui();
    let move_to = Command::builder("Move To").build(&mut gui, |_| {});
    let tree = TreeView::builder("Tree", label_row).build(&mut gui, |_, _| {});
    let Ids { a, b, c, d, e } = fill(&mut gui, tree);
    tree.set_drag(&mut gui, move_to, |items| DragData::new().with_value(items[0].0));
    // e takes nothing.
    tree.set_item_drop_targets(&mut gui, move |to, name| {
        let target = DropTarget::value(move_to, move |mut context, id: TreeItemId| {
            tree.move_item(context.gui(), id, Some(to), 0);
        });
        (name != "e").then_some(target)
    });
    show(&mut gui, tree, 300);
    tree.set_expanded(&mut gui, a, true);
    gui.layout();
    let over = |gui: &mut Gui, id| {
        let center = gui.area(row(gui, tree, id)).unwrap().content_rect.center();
        send(gui, InputEvent::MouseMotion(center));
        gui.drag_target()
    };
    let wait = |gui: &mut Gui, time| {
        gui.handle_timers(Instant::now() + time).execute(gui, &mut ());
        gui.layout();
    };
    // Drag d over b, which expands when it is held there, but not at once.
    over(&mut gui, d);
    send(&mut gui, press());
    over(&mut gui, e);
    assert!(gui.is_dragging());
    assert_eq!(gui.drag_target(), None);
    assert_eq!(over(&mut gui, b), Some(row(&gui, tree, b)));
    wait(&mut gui, Duration::ZERO);
    assert_eq!(shown(&gui, tree), "abde");
    wait(&mut gui, Duration::from_secs(1));
    assert_eq!(shown(&gui, tree), "abcde");
    assert_eq!(gui.next_timer(), None);
    assert_eq!(over(&mut gui, c), Some(row(&gui, tree, c)));
    send(&mut gui, release());
    assert_eq!(tree.parent(&gui, d), Some(c));
    gui.layout();

    // An item can't be dropped on itself, or on what is inside it, but something from elsewhere can.
    over(&mut gui, b);
    send(&mut gui, press());
    assert_eq!(over(&mut gui, a), Some(row(&gui, tree, a)));
    assert_eq!(over(&mut gui, c), None);
    send(&mut gui, tap(Key::Escape));
    send(&mut gui, release());
    gui.drag_enter([DragKind::Value(std::any::TypeId::of::<TreeItemId>())]);
    let center = gui.area(row(&gui, tree, c)).unwrap().content_rect.center();
    assert!(gui.drag_motion(center).is_some());
}

#[test]
fn assistive_technology_sees_a_tree() {
    let mut gui = test_gui();
    let tree = TreeView::builder("Folders", label_row).build(&mut gui, |_, _| {});
    let Ids { a, b, d, e, .. } = fill(&mut gui, tree);
    tree.set_expanded(&mut gui, a, true);
    show(&mut gui, tree, 300);
    let node = |gui: &mut Gui, id: NodeId| {
        let update = gui.accessibility_tree();
        let found = update.nodes.into_iter().find(|(node, _)| *node == access_id(id));
        found.unwrap().1
    };
    let content = gui.get_widget(tree).unwrap().content();
    let root = node(&mut gui, content);
    assert_eq!((root.role(), root.label()), (Role::Tree, Some("Folders")));
    let expected = [
        (a, 0, 0, Some(true)),
        (b, 1, 0, Some(false)),
        (d, 1, 1, None),
        (e, 0, 1, None),
    ];
    for (id, level, position, expanded) in expected {
        let row = row(&gui, tree, id);
        let row = node(&mut gui, row);
        assert_eq!(row.role(), Role::TreeItem);
        assert_eq!(
            (row.level(), row.position_in_set(), row.is_expanded()),
            (Some(level), Some(position), expanded)
        );
        assert_eq!(row.supports_action(Action::Collapse), expanded == Some(true));
        assert_eq!(row.supports_action(Action::Expand), expanded == Some(false));
    }
    let request = ActionRequest {
        action: Action::Expand,
        target_tree: TreeId::ROOT,
        target_node: access_id(row(&gui, tree, b)),
        data: None,
    };
    gui.handle_accessibility_action(&request).execute(&mut gui, &mut ());
    assert_eq!(shown(&gui, tree), "abcde");
}

#[test]
fn the_app_gives_a_tree_the_focus() {
    let mut gui = test_gui();
    let tree = TreeView::builder("Tree", label_row).build(&mut gui, |_, _| {});
    let ids = fill(&mut gui, tree);
    show(&mut gui, tree, 300);
    tree.set_selected_item(&mut gui, Some(ids.a));
    gui.set_focus(tree);
    send(&mut gui, tap(Key::ArrowDown));
    assert_eq!(tree.selected_item(&gui), Some(ids.e));
}

#[test]
fn enter_on_an_item_with_none_inside_it_presses_the_default_button() {
    let mut gui = test_gui();
    let tree = TreeView::builder("Tree", label_row).build(&mut gui, |_, _| {});
    let ids = fill(&mut gui, tree);
    let presses = Rc::new(RefCell::new(0));
    let count = presses.clone();
    let open = Button::builder("Open").build(&mut gui, move |_| *count.borrow_mut() += 1);
    column_gui(&mut gui, &[tree.into(), open.into()]);
    gui.set_default_button(Some(open));
    gui.set_focus(tree);
    // One with others inside it expands.
    tree.set_selected_item(&mut gui, Some(ids.a));
    send(&mut gui, tap(Key::Enter));
    assert!(tree.is_expanded(&gui, ids.a));
    assert_eq!(*presses.borrow(), 0);
    tree.set_selected_item(&mut gui, Some(ids.e));
    send(&mut gui, tap(Key::Enter));
    assert_eq!(*presses.borrow(), 1);
}
