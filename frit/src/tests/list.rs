//! List views: selecting with the pointer and the keyboard, activating, grids, changing the items, scrolling to the
//! current item, and what assistive technology reads.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use super::*;
use crate::accessibility::{access_id, accesskit::Role};

/// The labels of `count` items, "Item 0" and on.
fn names(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("Item {index}")).collect()
}

/// A row builder for a list of names: a label. It takes `&String`, the `&T` of a `ListView<String>`.
#[allow(clippy::ptr_arg)]
fn label_row(gui: &mut Gui, name: &String) -> NodeId {
    Label::builder(name).build(gui).into()
}

/// `list` as the root of a laid-out GUI, `width` by `height` logical pixels.
fn show(gui: &mut Gui, list: impl Into<NodeId>, width: i32, height: i32) {
    let list = list.into();
    let size = Size::new(width, height);
    gui.modify_style(list, |style| {
        style.min_size = size;
        style.max_size = size.into();
    });
    let root = NodeBuilder::new()
        .modify_style(|style| style.cross_align = Align::Start)
        .child(list)
        .build(gui);
    gui.set_root(root);
    gui.layout();
}

/// The row of the item at `index`.
fn row<T: 'static, M: 'static>(gui: &Gui, list: WidgetId<ListView<T, M>>, index: usize) -> NodeId {
    gui.get_widget(list).unwrap().row(index)
}

/// Holds `modifiers`, as the host reports when modifier keys are pressed and released.
fn hold(gui: &mut Gui, modifiers: Modifiers) {
    let (_, unhandled) = send(gui, InputEvent::ModifiersChanged(modifiers));
    // Widgets don't see it, so it is given back to the host.
    assert_eq!(unhandled, Some(InputEvent::ModifiersChanged(modifiers)));
}

#[test]
fn single_selection_follows_clicks_and_keys() {
    let mut gui = test_gui();
    let selected = Rc::new(RefCell::new(Vec::new()));
    let activated = Rc::new(RefCell::new(Vec::new()));
    let list = {
        let (selected, activated) = (selected.clone(), activated.clone());
        ListView::builder("Items", label_row)
            .items(names(5))
            .on_activated(move |_, index| activated.borrow_mut().push(index))
            .build(&mut gui, move |_, index| selected.borrow_mut().push(index))
    };
    show(&mut gui, list, 200, 300);
    assert_eq!(list.selected_index(&gui), None);
    let target = row(&gui, list, 2);
    click(&mut gui, target);
    assert_eq!(list.selected_index(&gui), Some(2));
    // A click focuses the list, and the keys move the selection from there.
    send(&mut gui, tap(Key::ArrowDown));
    send(&mut gui, tap(Key::End));
    send(&mut gui, tap(Key::ArrowUp));
    assert_eq!(*selected.borrow(), [2, 3, 4, 3]);
    // Enter, or a second click on the same item, activates it.
    send(&mut gui, tap(Key::Enter));
    let center = gui.area(row(&gui, list, 1)).unwrap().content_rect.center();
    send(&mut gui, InputEvent::MouseMotion(center));
    for _ in 0..2 {
        send(&mut gui, press());
        send(&mut gui, release());
    }
    assert_eq!(*activated.borrow(), [3, 1]);
    // Selecting from the app doesn't call the handler.
    list.set_selected_index(&mut gui, Some(0));
    assert_eq!(list.selected_index(&gui), Some(0));
    assert_eq!(selected.borrow().len(), 5);
}

#[test]
fn the_app_gives_a_list_the_focus() {
    let mut gui = test_gui();
    let list = ListView::builder("Items", label_row).build(&mut gui, |_, _| {});
    let delete = Command::builder("Delete").build(&mut gui, |_| {});
    list.set_selection_actions(&mut gui, [delete]);
    show(&mut gui, list, 200, 300);
    // Without items there is nothing for the keys to do.
    gui.set_focus(list);
    assert_eq!(gui.focused(), None);
    // The rows get it, not the action bar above them, and the keys go on from the selected item.
    list.set_items(&mut gui, names(5));
    list.set_selected_index(&mut gui, Some(2));
    let content = gui.get_widget(list).unwrap().content();
    for focus in [Gui::set_focus, Gui::set_focus_from_keyboard, Gui::set_focus_within] {
        gui.clear_focus();
        focus(&mut gui, list);
        assert_eq!(gui.focused(), Some(content));
    }
    send(&mut gui, tap(Key::ArrowDown));
    assert_eq!(list.selected_index(&gui), Some(3));
}

#[test]
fn activate_on_click() {
    let mut gui = test_gui();
    let activated = Rc::new(RefCell::new(Vec::new()));
    let list = {
        let activated = activated.clone();
        ListView::builder("Places", label_row)
            .items(names(5))
            .activate_on_click()
            .on_activated(move |_, index| activated.borrow_mut().push(index))
            .build(&mut gui, |_, _| {})
    };
    show(&mut gui, list, 200, 300);
    // A click selects and activates the item.
    let target = row(&gui, list, 2);
    click(&mut gui, target);
    assert_eq!(list.selected_index(&gui), Some(2));
    assert_eq!(*activated.borrow(), [2]);
    // A double-click activates it once.
    let target = row(&gui, list, 1);
    click(&mut gui, target);
    click(&mut gui, target);
    assert_eq!(*activated.borrow(), [2, 1]);
    // Releasing elsewhere, or clicking with a modifier, only selects.
    let center = gui.area(row(&gui, list, 3)).unwrap().content_rect.center();
    send(&mut gui, InputEvent::MouseMotion(center));
    send(&mut gui, press());
    send(&mut gui, InputEvent::MouseMotion(PhysicalPoint::new(500, 500)));
    send(&mut gui, release());
    hold(&mut gui, Modifiers::SHIFT);
    let target = row(&gui, list, 4);
    click(&mut gui, target);
    assert_eq!(list.selected_index(&gui), Some(4));
    assert_eq!(*activated.borrow(), [2, 1]);
}

#[test]
fn a_double_click_is_of_one_item() {
    let mut gui = test_gui();
    let activated = Rc::new(RefCell::new(Vec::new()));
    let list = {
        let activated = activated.clone();
        ListView::builder("Files", label_row)
            .items(names(5))
            .on_activated(move |_, index| activated.borrow_mut().push(index))
            .build(&mut gui, |_, _| {})
    };
    show(&mut gui, list, 200, 300);
    let target = row(&gui, list, 1);
    click(&mut gui, target);
    // Another item is under the pointer by the second press.
    list.remove(&mut gui, 0);
    gui.layout();
    send(&mut gui, press());
    send(&mut gui, release());
    assert_eq!(list.selected_index(&gui), Some(1));
    assert!(activated.borrow().is_empty());
    // A press of that one again is its second.
    send(&mut gui, press());
    send(&mut gui, release());
    assert_eq!(*activated.borrow(), [1]);
}

#[test]
fn multiple_selection_with_modifiers() {
    let mut gui = test_gui();
    let selections = Rc::new(RefCell::new(Vec::new()));
    let list = {
        let selections = selections.clone();
        ListView::multiple_builder("Items", label_row)
            .items(names(6))
            .build(&mut gui, move |_, indices| selections.borrow_mut().push(indices))
    };
    show(&mut gui, list, 200, 300);
    let target = row(&gui, list, 1);
    click(&mut gui, target);
    hold(&mut gui, Modifiers::COMMAND);
    let target = row(&gui, list, 3);
    click(&mut gui, target);
    hold(&mut gui, Modifiers::SHIFT);
    let target = row(&gui, list, 5);
    click(&mut gui, target);
    hold(&mut gui, Modifiers::NONE);
    // Command+click added 3, and Shift+click selected from it to 5.
    assert_eq!(*selections.borrow(), [vec![1], vec![1, 3], vec![3, 4, 5]]);
    // Shift with an arrow key extends from the anchor; Space adds or removes the current item; Command+A selects all.
    send(&mut gui, key(Modifiers::SHIFT, Key::ArrowUp));
    assert_eq!(list.selected_indices(&gui), [3, 4]);
    // Command with an arrow key moves without selecting: from 4, past the selected 3, to 2.
    send(&mut gui, key(Modifiers::COMMAND, Key::ArrowUp));
    send(&mut gui, key(Modifiers::COMMAND, Key::ArrowUp));
    send(&mut gui, tap(Key::Space));
    assert_eq!(list.selected_indices(&gui), [2, 3, 4]);
    send(&mut gui, key(Modifiers::COMMAND, Key::A));
    assert_eq!(list.selected_indices(&gui), [0, 1, 2, 3, 4, 5]);
}

#[test]
fn multiple_selection_set_one_item_at_a_time() {
    let mut gui = test_gui();
    let calls = Rc::new(Cell::new(0));
    let list = {
        let calls = calls.clone();
        ListView::multiple_builder("Items", label_row)
            .items(names(4))
            .selected_indices([0])
            .build(&mut gui, move |_, _| calls.set(calls.get() + 1))
    };
    show(&mut gui, list, 200, 300);
    // Selecting one item leaves the others as they are, and doesn't call the handler.
    list.set_index_selected(&mut gui, 2, true);
    assert!(list.is_index_selected(&gui, 0) && list.is_index_selected(&gui, 2));
    list.set_index_selected(&mut gui, 0, false);
    assert_eq!(list.selected_indices(&gui), [2]);
    assert_eq!(calls.get(), 0);
    // Shift+Down goes on from the item selected last.
    let content = gui.get_widget(list).unwrap().content();
    gui.set_focus(content);
    send(&mut gui, key(Modifiers::SHIFT, Key::ArrowDown));
    assert_eq!(list.selected_indices(&gui), [2, 3]);
}

#[test]
fn modifiers_apply_only_while_held() {
    let mut gui = test_gui();
    let list = ListView::multiple_builder("Items", label_row)
        .items(names(4))
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 200, 300);
    let (first, last) = (row(&gui, list, 0), row(&gui, list, 3));
    click(&mut gui, first);
    hold(&mut gui, Modifiers::SHIFT);
    hold(&mut gui, Modifiers::NONE);
    // Shift was released before the click, so it selects only the item clicked.
    click(&mut gui, last);
    assert_eq!(list.selected_indices(&gui), [3]);
}

#[test]
fn grid_keys_move_in_two_dimensions() {
    let mut gui = test_gui();
    let list = ListView::builder("Items", label_row)
        .items(names(7))
        .layout(ListLayout::Grid { cell_width: 60 })
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 300, 300);
    // The cells share the width, as many to a row as fit.
    let first = gui.area(row(&gui, list, 0)).unwrap().background_rect;
    let second = gui.area(row(&gui, list, 1)).unwrap().background_rect;
    assert_eq!(first.min_y(), second.min_y());
    let per_row = (0..7)
        .take_while(|index| gui.area(row(&gui, list, *index)).unwrap().background_rect.min_y() == first.min_y())
        .count();
    assert!(per_row > 1 && per_row < 7, "{per_row} items per row");
    let target = row(&gui, list, 0);
    click(&mut gui, target);
    send(&mut gui, tap(Key::ArrowRight));
    assert_eq!(list.selected_index(&gui), Some(1));
    // Down goes to the item below, in the next row.
    send(&mut gui, tap(Key::ArrowDown));
    assert_eq!(list.selected_index(&gui), Some(1 + per_row));
    send(&mut gui, tap(Key::ArrowLeft));
    assert_eq!(list.selected_index(&gui), Some(per_row));
}

#[test]
fn changing_items_keeps_the_selection_on_them() {
    let mut gui = test_gui();
    let list = ListView::multiple_builder("Items", label_row)
        .items(names(4))
        .selected_indices([1, 3])
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 200, 300);
    list.insert(&mut gui, 0, "New".to_string());
    assert_eq!(list.selected_indices(&gui), [2, 4]);
    assert_eq!(list.item(&gui, 0).as_deref(), Some("New"));
    assert_eq!(list.remove(&mut gui, 2).as_deref(), Some("Item 1"));
    assert_eq!(list.selected_indices(&gui), [3]);
    // Clicks after the change find the right item.
    gui.layout();
    let target = row(&gui, list, 1);
    click(&mut gui, target);
    assert_eq!(list.selected_indices(&gui), [1]);
    list.set_item(&mut gui, 1, "Changed".to_string());
    let label = gui.children(row(&gui, list, 1))[0];
    assert_eq!(
        gui.get_widget(WidgetId::<Label>(label, std::marker::PhantomData))
            .unwrap()
            .text(),
        "Changed"
    );
    list.set_items(&mut gui, names(2));
    assert_eq!((list.len(&gui), list.selected_indices(&gui)), (2, vec![]));
}

#[test]
fn many_items_are_inserted_and_removed_at_once() {
    let mut gui = test_gui();
    let list = ListView::multiple_builder("Items", label_row)
        .items(names(8))
        .selected_indices([1, 4, 6])
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 200, 300);
    list.insert_items(&mut gui, 2, ["New 0".to_string(), "New 1".to_string()]);
    assert_eq!(list.len(&gui), 10);
    assert_eq!(list.item(&gui, 3).as_deref(), Some("New 1"));
    assert_eq!(list.selected_indices(&gui), [1, 6, 8]);
    // In any order, an index given twice removed once, and returned in the order they were in.
    let removed = list.remove_items(&mut gui, [9, 2, 6, 3, 2]);
    assert_eq!(removed, ["New 0", "New 1", "Item 4", "Item 7"]);
    assert_eq!(
        (0..list.len(&gui))
            .filter_map(|index| list.item(&gui, index))
            .collect::<Vec<_>>(),
        ["Item 0", "Item 1", "Item 2", "Item 3", "Item 5", "Item 6"]
    );
    assert_eq!(list.selected_indices(&gui), [1, 5]);
    // The usual case: removing the selected items. The keyboard goes to the item after the last one.
    let selected = list.selected_indices(&gui);
    assert_eq!(list.remove_items(&mut gui, selected), ["Item 1", "Item 6"]);
    assert_eq!(list.selected_indices(&gui), Vec::<usize>::new());
    assert!(list.remove_items(&mut gui, []).is_empty());
    list.insert_items(&mut gui, 0, []);
    assert_eq!(list.len(&gui), 4);
    // Clicks after the change find the right item.
    gui.layout();
    let target = row(&gui, list, 3);
    click(&mut gui, target);
    assert_eq!(list.selected_indices(&gui), [3]);
    assert_eq!(list.item(&gui, 3).as_deref(), Some("Item 5"));
}

#[test]
fn moving_to_an_item_scrolls_it_into_view() {
    let mut gui = test_gui();
    let list = ListView::builder("Items", label_row)
        .items(names(40))
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 200, 150);
    let target = row(&gui, list, 0);
    click(&mut gui, target);
    send(&mut gui, tap(Key::End));
    gui.layout();
    // The scroll area followed the current item to the end.
    let viewport = gui.parent(gui.get_widget(list).unwrap().content()).unwrap();
    let area = WidgetId::<ScrollArea>(gui.parent(viewport).unwrap(), std::marker::PhantomData);
    assert_eq!(area.scroll(&gui, Axis::Vertical), 1.0);
    // Page Up moves up by about the list's height.
    send(&mut gui, tap(Key::PageUp));
    let selected = list.selected_index(&gui).unwrap();
    assert!(selected < 39 && selected > 20, "{selected}");
}

#[test]
fn revealing_an_item_scrolls_to_it() {
    for layout in [ListLayout::Rows, ListLayout::Grid { cell_width: 60 }] {
        let mut gui = test_gui();
        let list = ListView::builder("Items", label_row)
            .items(names(80))
            .layout(layout)
            .build(&mut gui, |_, _| {});
        show(&mut gui, list, 300, 150);
        let viewport = gui.parent(gui.get_widget(list).unwrap().content()).unwrap();
        // Lays out the list, and checks that the whole row of the item at `index` is in view.
        let assert_shown = |gui: &mut Gui, index: usize| {
            gui.layout();
            let view = gui.area(viewport).unwrap().content_rect;
            let (_, rect) = gui.node_anchor(row(gui, list, index)).unwrap();
            assert!(view.contains_rect(&rect), "{layout:?}: {rect:?} in {view:?}");
        };
        list.reveal_item(&mut gui, 60);
        assert_shown(&mut gui, 60);
        // Before the layout that places a new item.
        list.insert(&mut gui, 80, "New".to_string());
        list.reveal_item(&mut gui, 80);
        assert_shown(&mut gui, 80);
        list.set_items(&mut gui, names(100));
        list.reveal_item(&mut gui, 0);
        assert_shown(&mut gui, 0);
        assert_eq!((gui.focused(), list.selected_index(&gui)), (None, None));
    }
}

#[test]
fn a_revealed_item_stays_in_view_when_the_view_shrinks() {
    let mut gui = test_gui();
    let list = ListView::builder("Items", label_row)
        .items(names(1000))
        .build(&mut gui, |_, _| {});
    list.reveal_item(&mut gui, 700);
    let root = Gui::column().child(list).build(&mut gui);
    gui.set_root(root);
    let resize = |gui: &mut Gui, height| {
        gui.set_fixed_size(list, FixedSize::new(Some(200), Some(height)));
        gui.layout();
    };
    // As when a window first gets less room than it asked for.
    resize(&mut gui, 600);
    assert!(items_in_view(&gui, list).contains(&700));
    resize(&mut gui, 300);
    assert!(items_in_view(&gui, list).contains(&700));
    // Not once the user has scrolled.
    resize(&mut gui, 600);
    let center = view(&gui, list).center();
    send(&mut gui, InputEvent::MouseMotion(center));
    send(&mut gui, wheel_down(5.0));
    gui.layout();
    let first = items_in_view(&gui, list).start;
    resize(&mut gui, 100);
    assert_eq!(items_in_view(&gui, list).start, first);
}

#[test]
fn keys_with_alt_are_left_to_the_app() {
    let mut gui = test_gui();
    let list = ListView::builder("Items", label_row)
        .items(names(5))
        .selected_index(2)
        .build(&mut gui, |_, _| panic!("the selection doesn't change"));
    show(&mut gui, list, 200, 300);
    gui.set_focus(gui.get_widget(list).unwrap().content());
    let alt = Modifiers {
        alt: true,
        ..Modifiers::NONE
    };
    let (_, unhandled) = send(&mut gui, key(alt, Key::ArrowUp));
    assert!(unhandled.is_some());
}

#[test]
fn assistive_technology_sees_a_list_box() {
    let mut gui = test_gui();
    let list = ListView::multiple_builder("Items", label_row)
        .items(names(3))
        .selected_indices([1])
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 200, 300);
    let content = gui.get_widget(list).unwrap().content();
    let update = gui.accessibility_tree();
    let node = |id: NodeId| {
        update
            .nodes
            .iter()
            .find(|(node, _)| *node == access_id(id))
            .map(|(_, node)| node)
    };
    let list_box = node(content).unwrap();
    assert_eq!((list_box.role(), list_box.label()), (Role::ListBox, Some("Items")));
    assert!(list_box.is_multiselectable());
    let option = node(row(&gui, list, 1)).unwrap();
    assert_eq!(
        (option.role(), option.label(), option.is_selected()),
        (Role::ListBoxOption, Some("Item 1"), Some(true))
    );
}

#[test]
#[should_panic(expected = "list index 3 is out of range for 3 items")]
fn removing_past_the_end_panics() {
    let mut gui = test_gui();
    let list = ListView::builder("Items", label_row)
        .items(names(3))
        .build(&mut gui, |_, _| {});
    list.remove(&mut gui, 3);
}

#[test]
#[should_panic(expected = "list index 3 is out of range for 3 items")]
fn removing_items_past_the_end_panics() {
    let mut gui = test_gui();
    let list = ListView::builder("Items", label_row)
        .items(names(3))
        .build(&mut gui, |_, _| {});
    list.remove_items(&mut gui, [0, 3]);
}

/// The part of a long list that is in view.
fn view<T: 'static, M: 'static>(gui: &Gui, list: WidgetId<ListView<T, M>>) -> PhysicalRect {
    let viewport = gui.parent(gui.get_widget(list).unwrap().content()).unwrap();
    gui.area(viewport).unwrap().content_rect
}
/// Where the row of the item at `index` is shown, if it is built.
fn shown_at<T: 'static, M: 'static>(gui: &Gui, list: WidgetId<ListView<T, M>>, index: usize) -> Option<PhysicalRect> {
    let row = gui.get_widget(list).unwrap().built_row(index)?;
    Some(gui.node_anchor(row).unwrap().1)
}
/// Which items of a long list are in view, checking that nothing but rows is: the rows cover the view from the first
/// to the last, without gaps.
fn items_in_view<M: 'static>(gui: &Gui, list: WidgetId<ListView<String, M>>) -> std::ops::Range<usize> {
    let view = view(gui, list);
    let shown: Vec<(usize, PhysicalRect)> = (0..list.len(gui))
        .filter_map(|index| Some((index, shown_at(gui, list, index)?)))
        .filter(|(_, rect)| rect.max_y() > view.min_y() && rect.min_y() < view.max_y())
        .collect();
    for pair in shown.windows(2) {
        assert_eq!(pair[0].0 + 1, pair[1].0, "a row in view isn't built");
        assert_eq!(pair[0].1.max_y(), pair[1].1.min_y());
    }
    let (first, last) = (shown.first().unwrap(), shown.last().unwrap());
    assert!(
        first.1.min_y() <= view.min_y(),
        "nothing is shown at the top: {first:?} in {view:?}"
    );
    assert!(
        last.1.max_y() >= view.max_y(),
        "nothing is shown at the bottom: {last:?} in {view:?}"
    );
    first.0..last.0 + 1
}
fn scroll_area<M: 'static>(gui: &Gui, list: WidgetId<ListView<String, M>>) -> WidgetId<ScrollArea> {
    let viewport = gui.parent(gui.get_widget(list).unwrap().content()).unwrap();
    WidgetId(gui.parent(viewport).unwrap(), std::marker::PhantomData)
}
/// How many rows of `list` are built.
fn built<M: 'static>(gui: &Gui, list: WidgetId<ListView<String, M>>) -> usize {
    let list = gui.get_widget(list).unwrap();
    (0..10_000).filter(|index| list.built_row(*index).is_some()).count()
}

/// A row as tall as its item's text is long, so that no two in a row are the same height.
#[allow(clippy::ptr_arg)]
fn uneven_row(gui: &mut Gui, name: &String) -> NodeId {
    let number: i32 = name.rsplit(' ').next().unwrap().parse().unwrap_or(0);
    let label = Label::builder(name).build(gui);
    let height = 20 + number * 7 % 50;
    NodeBuilder::new().min_height(height).child(label).build(gui)
}

#[test]
fn a_long_list_builds_the_rows_in_view() {
    for uneven in [false, true] {
        let mut gui = test_gui();
        let list = ListView::builder("Items", if uneven { uneven_row } else { label_row })
            .items(names(10_000))
            .build(&mut gui, |_, _| {});
        show(&mut gui, list, 200, 300);
        let area = scroll_area(&gui, list);
        assert_eq!(items_in_view(&gui, list).start, 0);
        for position in [0.25, 0.2501, 0.9, 0.9999, 1.0, 0.0] {
            area.set_scroll(&mut gui, Axis::Vertical, position);
            gui.layout();
            let shown = items_in_view(&gui, list);
            assert!(
                (shown.start as f64 - position * 10_000.0).abs() < 400.0,
                "{shown:?} at {position}"
            );
            assert!(built(&gui, list) < 150, "{} rows are built", built(&gui, list));
            assert!(!gui.needs_layout());
        }
        // Scrolling by the wheel moves what is shown by as much, whatever the heights of the rows that come into view.
        area.set_scroll(&mut gui, Axis::Vertical, 0.5);
        gui.layout();
        send(&mut gui, InputEvent::MouseMotion(PhysicalPoint::new(50, 50)));
        for _ in 0..100 {
            let marker = items_in_view(&gui, list).end - 1;
            let before = shown_at(&gui, list, marker).unwrap().min_y();
            send(
                &mut gui,
                InputEvent::MouseWheel(WheelDelta::Pixels(euclid::vec2(0.0, -90.0))),
            );
            gui.layout();
            items_in_view(&gui, list);
            let moved = shown_at(&gui, list, marker).unwrap().min_y() - before;
            assert!((moved + 90).abs() <= 1, "{moved}");
        }
        // The last item ends at the bottom.
        list.reveal_item(&mut gui, 9_999);
        gui.layout();
        assert_eq!(items_in_view(&gui, list).end, 10_000);
        assert_eq!(shown_at(&gui, list, 9_999).unwrap().max_y(), view(&gui, list).max_y());
        list.reveal_item(&mut gui, 5_000);
        gui.layout();
        assert_eq!(shown_at(&gui, list, 5_000).unwrap().min_y(), view(&gui, list).min_y());
    }
}

#[test]
fn changes_out_of_view_leave_what_is_in_view_in_place() {
    let mut gui = test_gui();
    let list = ListView::builder("Items", uneven_row)
        .items(names(1_000))
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 200, 300);
    list.reveal_item(&mut gui, 500);
    gui.layout();
    let before = shown_at(&gui, list, 500);
    for _ in 0..200 {
        list.insert(&mut gui, 10, "New 3".to_string());
    }
    gui.layout();
    assert_eq!(shown_at(&gui, list, 700), before);
    list.remove(&mut gui, 10);
    list.remove(&mut gui, 900);
    gui.layout();
    assert_eq!(shown_at(&gui, list, 699), before);
    assert_eq!(list.item(&gui, 699).as_deref(), Some("Item 500"));
    // Scrolled to the end, it stays there as items are added, as in a log.
    let area = scroll_area(&gui, list);
    area.set_scroll(&mut gui, Axis::Vertical, 1.0);
    gui.layout();
    for _ in 0..200 {
        let end = list.len(&gui);
        list.insert(&mut gui, end, "New 5".to_string());
    }
    gui.layout();
    assert_eq!(items_in_view(&gui, list).end, list.len(&gui));
    assert!(built(&gui, list) < 150);
}

#[test]
fn removing_many_items_leaves_what_is_in_view_in_place() {
    let mut gui = test_gui();
    let list = ListView::multiple_builder("Items", uneven_row)
        .items(names(100_000))
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 200, 300);
    list.reveal_item(&mut gui, 50_000);
    gui.layout();
    let before = shown_at(&gui, list, 50_000);
    // Every other item out of view, before and after it, all at once rather than in time that grows with the square.
    let removed: Vec<usize> = (0..100_000)
        .filter(|index| index % 2 == 1 && !(49_900..50_100).contains(index))
        .collect();
    let count = removed.len();
    list.set_selected_indices(&mut gui, removed.iter().copied());
    let selected = list.selected_indices(&gui);
    assert_eq!(list.remove_items(&mut gui, selected).len(), count);
    gui.layout();
    let moved = 50_000 - 24_950;
    assert_eq!(list.item(&gui, moved).as_deref(), Some("Item 50000"));
    assert_eq!(shown_at(&gui, list, moved), before);
    assert_eq!(list.len(&gui), 100_000 - count);
    items_in_view(&gui, list);
}

#[test]
fn keys_move_through_a_long_list() {
    let mut gui = test_gui();
    let list = ListView::builder("Items", uneven_row)
        .items(names(5_000))
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 200, 300);
    let target = row(&gui, list, 0);
    click(&mut gui, target);
    let mut last = 0;
    for key in [
        Key::PageDown,
        Key::PageDown,
        Key::End,
        Key::PageUp,
        Key::ArrowUp,
        Key::Home,
    ] {
        send(&mut gui, tap(key));
        gui.layout();
        let selected = list.selected_index(&gui).unwrap();
        assert_ne!(selected, last);
        let rect = shown_at(&gui, list, selected).unwrap();
        assert!(view(&gui, list).contains_rect(&rect), "{key:?}");
        last = selected;
    }
    assert_eq!(last, 0);
    // The row the keyboard is at stays built out of view, where assistive technology finds it, and the keys go on from
    // it.
    let area = scroll_area(&gui, list);
    area.set_scroll(&mut gui, Axis::Vertical, 0.5);
    gui.layout();
    let current = row(&gui, list, 0);
    let content = gui.get_widget(list).unwrap().content();
    let update = gui.accessibility_tree();
    let node = |id: NodeId| &update.nodes.iter().find(|(node, _)| *node == access_id(id)).unwrap().1;
    assert_eq!(node(content).active_descendant(), Some(access_id(current)));
    assert_eq!(node(content).size_of_set(), Some(5_000));
    assert_eq!(node(current).position_in_set(), Some(0));
    send(&mut gui, tap(Key::ArrowDown));
    gui.layout();
    assert_eq!(list.selected_index(&gui), Some(1));
    assert!(view(&gui, list).contains_rect(&shown_at(&gui, list, 1).unwrap()));
}

#[test]
fn a_pressed_row_stays_while_the_list_scrolls() {
    let mut gui = test_gui();
    let activated = Rc::new(Cell::new(None));
    let log = activated.clone();
    let list = ListView::builder("Items", label_row)
        .items(names(5_000))
        .on_activated(move |_, index| log.set(Some(index)))
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 200, 300);
    let pressed = row(&gui, list, 3);
    let center = shown_at(&gui, list, 3).unwrap().center();
    send(&mut gui, InputEvent::MouseMotion(center));
    send(&mut gui, press());
    list.set_selected_index(&mut gui, Some(4_000));
    list.reveal_item(&mut gui, 4_000);
    gui.layout();
    assert_eq!(gui.pointer_capture(), Some(pressed));
    assert_eq!(gui.get_widget(list).unwrap().built_row(3), Some(pressed));
    send(&mut gui, release());
    list.reveal_item(&mut gui, 2_000);
    gui.layout();
    assert_eq!(gui.get_widget(list).unwrap().built_row(3), None);
}

#[test]
fn a_long_grid_fits_its_cells_to_the_width() {
    let mut gui = test_gui();
    // On one line, so that every cell is as tall however narrow it is.
    let cell = |gui: &mut Gui, name: &String| Label::builder(name).ellipsize().build(gui).into();
    let list = ListView::builder("Items", cell)
        .items(names(5_000))
        .layout(ListLayout::Grid { cell_width: 60 })
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 300, 300);
    let columns = |gui: &Gui, first: usize| {
        let top = shown_at(gui, list, first).unwrap().min_y();
        (first..)
            .take_while(|index| shown_at(gui, list, *index).is_some_and(|rect| rect.min_y() == top))
            .count()
    };
    let four = columns(&gui, 0);
    assert_eq!(four, 4);
    // The cells fill the line, all as wide, with the same space around them.
    let (first, last) = (shown_at(&gui, list, 0).unwrap(), shown_at(&gui, list, 3).unwrap());
    let view_rect = view(&gui, list);
    assert!((first.width() - last.width()).abs() <= 1 && first.width() >= 60);
    assert_eq!(first.min_x() - view_rect.min_x(), view_rect.max_x() - last.max_x());
    list.reveal_item(&mut gui, 2_001);
    gui.layout();
    // Narrower cells: more of them, with the same item still in view.
    list.set_layout(&mut gui, ListLayout::Grid { cell_width: 45 });
    gui.layout();
    assert!(view(&gui, list).contains_rect(&shown_at(&gui, list, 2_001).unwrap()));
    let more = (0..8).map(|first| columns(&gui, 2_000 + first)).max().unwrap();
    assert!(more > 4, "{more}");
    // Zooming back and forth ends where it began.
    list.set_layout(&mut gui, ListLayout::Grid { cell_width: 60 });
    gui.layout();
    let start = shown_at(&gui, list, 2_001);
    for cell_width in [45, 100, 250, 60] {
        list.set_layout(&mut gui, ListLayout::Grid { cell_width });
        gui.layout();
    }
    assert_eq!(shown_at(&gui, list, 2_001), start);
    list.set_layout(&mut gui, ListLayout::Grid { cell_width: 45 });
    gui.layout();
    // Inserting moves the cells after it along.
    list.insert(&mut gui, 1_990, "New".to_string());
    gui.layout();
    assert_eq!(list.item(&gui, 2_002).as_deref(), Some("Item 2001"));
    let label = gui.children(row(&gui, list, 2_002))[0];
    assert_eq!(gui.name_or_text(label), "Item 2001");
    // And back to rows.
    list.set_layout(&mut gui, ListLayout::Rows);
    gui.layout();
    items_in_view(&gui, list);
    assert!(shown_at(&gui, list, 2_002).is_some());
}

#[test]
fn a_scale_change_keeps_the_place() {
    let mut gui = test_gui();
    let list = ListView::builder("Items", label_row)
        .items(names(5_000))
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 200, 200);
    list.reveal_item(&mut gui, 3_000);
    gui.layout();
    let first = items_in_view(&gui, list).start;
    gui.set_scale_factor(1.5);
    gui.layout();
    assert_eq!(items_in_view(&gui, list).start, first);
}

#[test]
fn a_grid_as_wide_as_its_content_is_a_cell_wide() {
    // The content of the second is wider than the cells asked for, and doesn't wrap.
    for cell_width in [60, 45] {
        let mut gui = test_gui();
        let list = ListView::builder("Items", label_row)
            .items(names(30))
            .layout(ListLayout::Grid { cell_width })
            .build(&mut gui, |_, _| {});
        column_gui(&mut gui, &[list.into()]);
        let width = |gui: &Gui| {
            gui.area(gui.get_widget(list).unwrap().content())
                .unwrap()
                .content_rect
                .width()
        };
        for _ in 0..3 {
            gui.request_layout(list);
            gui.layout();
            assert_eq!(width(&gui), cell_width);
        }
        // Given more width, it has more columns.
        gui.modify_style(list, |style| style.min_size.width = 400);
        gui.layout();
        assert!(width(&gui) > 300);
        let top = |index| shown_at(&gui, list, index).unwrap().min_y();
        assert_eq!(top(0), top(3));
    }
}

/// An item with an ID, by which an updated list knows it.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    id: u32,
    name: String,
}
impl Entry {
    fn new(id: u32, name: &str) -> Self {
        Entry {
            id,
            name: name.to_string(),
        }
    }
}
fn entry_list(gui: &mut Gui, ids: impl IntoIterator<Item = u32>) -> WidgetId<ListView<Entry, MultipleSelection>> {
    let items = ids.into_iter().map(|id| Entry::new(id, &format!("Entry {id}")));
    let list = ListView::multiple_builder("Entries", |gui, entry: &Entry| {
        Label::builder(&entry.name).build(gui).into()
    })
    .items(items)
    .build(gui, |_, _| panic!("updating doesn't call the handler"));
    show(gui, list, 200, 300);
    list
}
fn ids(gui: &Gui, list: WidgetId<ListView<Entry, MultipleSelection>>) -> Vec<u32> {
    (0..list.len(gui))
        .map(|index| list.item(gui, index).unwrap().id)
        .collect()
}

#[test]
fn updating_the_items_keeps_the_selection_and_the_rows() {
    let mut gui = test_gui();
    let list = entry_list(&mut gui, 0..6);
    list.set_selected_indices(&mut gui, [1, 3, 4]);
    draw(&mut gui);
    let rows: Vec<NodeId> = (0..6).map(|index| row(&gui, list, index)).collect();

    // The same items change nothing.
    let same: Vec<Entry> = (0..6).map(|index| list.item(&gui, index).unwrap()).collect();
    list.update_items(&mut gui, same, |entry| &entry.id);
    assert!(!gui.needs_redraw() && !gui.needs_layout());

    // 1 is gone, 3 has another name, 5 moved to the start, and 6 is new.
    let mut items: Vec<Entry> = [5, 0, 6, 2, 3, 4]
        .into_iter()
        .map(|id| Entry::new(id, &format!("Entry {id}")))
        .collect();
    items[4].name = "Renamed".to_string();
    list.update_items(&mut gui, items, |entry| &entry.id);
    gui.layout();
    assert_eq!(ids(&gui, list), [5, 0, 6, 2, 3, 4]);
    assert_eq!(list.selected_indices(&gui), [4, 5]);
    // Items that are still there keep their rows, the one that changed with new content, in the new order.
    for (index, old) in [(0, 5), (1, 0), (3, 2), (4, 3), (5, 4)] {
        assert_eq!(row(&gui, list, index), rows[old]);
    }
    let label = gui.children(row(&gui, list, 4))[0];
    assert_eq!(gui.name_or_text(label), "Renamed");
    let tops: Vec<i32> = (0..6)
        .map(|index| shown_at(&gui, list, index).unwrap().min_y())
        .collect();
    assert!(tops.is_sorted(), "{tops:?}");

    // Everything can go, and come back.
    list.update_items(&mut gui, [], |entry| &entry.id);
    gui.layout();
    assert!(list.is_empty(&gui) && list.selected_indices(&gui).is_empty());
    list.update_items(&mut gui, [Entry::new(1, "Entry 1")], |entry| &entry.id);
    gui.layout();
    assert_eq!(ids(&gui, list), [1]);
    assert!(list.selected_indices(&gui).is_empty());
}

#[test]
fn items_with_the_same_key_are_told_apart_by_their_order() {
    let mut gui = test_gui();
    let list = entry_list(&mut gui, [1, 1, 2]);
    list.set_selected_indices(&mut gui, [1]);
    let items = [2, 1, 1, 1].map(|id| Entry::new(id, &format!("Entry {id}")));
    list.update_items(&mut gui, items, |entry| &entry.id);
    gui.layout();
    assert_eq!(list.selected_indices(&gui), [2]);
}

#[test]
fn updating_a_long_list_keeps_what_is_in_view_in_place() {
    let mut gui = test_gui();
    let list = entry_list(&mut gui, 0..2_000);
    // Coming from below, it is at the top of the view.
    list.reveal_item(&mut gui, 1_999);
    gui.layout();
    list.reveal_item(&mut gui, 1_000);
    list.set_selected_indices(&mut gui, [1_000]);
    gui.layout();
    let before = shown_at(&gui, list, 1_000);
    // Filtered, with the item in view among those left.
    let entry = |id: u32| Entry::new(id, &format!("Entry {id}"));
    list.update_items(&mut gui, (0..2_000).filter(|id| id % 4 == 0).map(entry), |entry| {
        &entry.id
    });
    gui.layout();
    assert_eq!(list.selected_indices(&gui), [250]);
    assert_eq!(shown_at(&gui, list, 250), before);
    let all_in_view = |gui: &Gui| {
        let rows = (0..list.len(gui)).filter_map(|index| shown_at(gui, list, index));
        let shown: Vec<PhysicalRect> = rows
            .filter(|rect| rect.max_y() > view(gui, list).min_y() && rect.min_y() < view(gui, list).max_y())
            .collect();
        assert!(shown.first().unwrap().min_y() <= view(gui, list).min_y());
        assert!(shown.last().unwrap().max_y() >= view(gui, list).max_y());
        assert!(shown.windows(2).all(|pair| pair[0].max_y() == pair[1].min_y()));
    };
    all_in_view(&gui);
    // And back, in another order.
    list.update_items(&mut gui, (0..2_000).rev().map(entry), |entry| &entry.id);
    gui.layout();
    assert_eq!(list.selected_indices(&gui), [999]);
    assert_eq!(shown_at(&gui, list, 999), before);
    all_in_view(&gui);
    // The item in view is gone: those after it take its place.
    list.update_items(&mut gui, (0..500).map(entry), |entry| &entry.id);
    gui.layout();
    all_in_view(&gui);
    assert!(list.selected_indices(&gui).is_empty());
}

#[test]
fn updating_a_grid_moves_its_cells() {
    let mut gui = test_gui();
    let list = entry_list(&mut gui, 0..200);
    list.set_layout(&mut gui, ListLayout::Grid { cell_width: 60 });
    list.set_selected_indices(&mut gui, [7]);
    gui.layout();
    let entry = |id: u32| Entry::new(id, &format!("Entry {id}"));
    list.update_items(&mut gui, (5..150).rev().map(entry), |entry| &entry.id);
    gui.layout();
    assert_eq!(list.selected_indices(&gui), [142]);
    list.update_items(&mut gui, (6..150).map(entry), |entry| &entry.id);
    gui.layout();
    assert_eq!(list.selected_indices(&gui), [1]);
    let first = shown_at(&gui, list, 0).unwrap();
    let second = shown_at(&gui, list, 1).unwrap();
    assert_eq!(first.min_y(), second.min_y());
    assert!(first.max_x() <= second.min_x());
}

/// The heights of a list's frame and of its content, and whether its scrollbar is shown.
fn heights(gui: &Gui, list: WidgetId<ListView<String>>) -> (i32, i32, bool) {
    let content = gui.get_widget(list).unwrap().content();
    let viewport = gui.parent(content).unwrap();
    let frame = gui.parent(viewport).unwrap();
    let scrollbar = *gui.children(frame).last().unwrap();
    (
        gui.area(frame).unwrap().border_rect().height(),
        gui.area(content).unwrap().measured_size.height,
        !gui.area(scrollbar).unwrap().dropped,
    )
}

#[test]
fn a_list_as_tall_as_its_items() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let mut gui = padded_gui();
        gui.set_scale_factor(scale);
        gui.set_root_area(PhysicalRect::new(
            PhysicalPoint::origin(),
            PhysicalSize::new(1600, 1200),
        ));
        let list = ListView::builder("Apps", label_row)
            .items(names(2))
            .fit_height()
            .max_height(200)
            .build(&mut gui, |_, _| {});
        let above = Label::builder("Apps").build(&mut gui);
        column_gui(&mut gui, &[above.into(), list.into()]);
        gui.layout();
        let border = gui.theme().surface_border(SurfaceRole::PANEL).unwrap();
        let border = border[0].to_physical(ScaleFactor::new(scale)) + border[2].to_physical(ScaleFactor::new(scale));
        // Every item, with no gap below the last.
        let (two, rows, scrollbar) = heights(&gui, list);
        assert!(rows > 0 && !scrollbar, "{two} {rows} {scrollbar} {border} at {scale}");
        assert_eq!(two, rows + border, "at {scale}");
        // It follows its items.
        list.insert(&mut gui, 2, "Another".to_string());
        gui.layout();
        assert_eq!(heights(&gui, list), (rows / 2 * 3 + border, rows / 2 * 3, false));
        // Up to its maximum height, where it scrolls.
        list.set_items(&mut gui, names(500));
        gui.layout();
        let (many, rows, scrollbar) = heights(&gui, list);
        assert!(scrollbar && rows > many);
        assert_eq!(many, 200.to_physical(ScaleFactor::new(scale)));
        list.set_items(&mut gui, names(2));
        gui.layout();
        assert_eq!(heights(&gui, list).0, two);
    }
}

#[test]
fn a_list_as_tall_as_its_items_makes_room() {
    let mut gui = test_gui();
    let list = ListView::builder("Items", label_row)
        .items(names(100))
        .fit_height()
        .build(&mut gui, |_, _| {});
    let delete = Command::builder("Delete").build(&mut gui, |_| {});
    list.set_selection_actions(&mut gui, [delete]);
    let below = Button::builder("OK").build(&mut gui, |_| {});
    column_gui(&mut gui, &[list.into(), below.into()]);
    gui.layout();
    // The button below it is at the bottom of the window, and the list, with its action bar, has the rest.
    assert_eq!(gui.area(below).unwrap().border_rect().max_y(), 600);
    assert!(heights(&gui, list).2);
    // With few items, it is as tall as they and the action bar are.
    list.set_items(&mut gui, names(2));
    gui.layout();
    let (frame, rows, scrollbar) = heights(&gui, list);
    assert!(!scrollbar && frame >= rows);
    let content = gui.get_widget(list).unwrap().content();
    let bottom = gui.area(content).unwrap().border_rect().max_y();
    assert!(gui.area(below).unwrap().border_rect().min_y() - bottom < 10);
}
