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
    let center = gui.get_area(row(&gui, list, 1)).unwrap().content_rect.center();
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
fn activate_on_click() {
    let mut gui = test_gui();
    let activated = Rc::new(RefCell::new(Vec::new()));
    let list = {
        let activated = activated.clone();
        ListView::builder("Places", label_row)
            .items(names(5))
            .activate_on_click(true)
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
    let center = gui.get_area(row(&gui, list, 3)).unwrap().content_rect.center();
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
        .layout(ListLayout::Grid)
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 300, 300);
    // The cells share the width, as many to a row as fit.
    let first = gui.get_area(row(&gui, list, 0)).unwrap().background_rect;
    let second = gui.get_area(row(&gui, list, 1)).unwrap().background_rect;
    assert_eq!(first.min_y(), second.min_y());
    let per_row = (0..7)
        .take_while(|index| gui.get_area(row(&gui, list, *index)).unwrap().background_rect.min_y() == first.min_y())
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
    let viewport = gui.get_parent(gui.get_widget(list).unwrap().content()).unwrap();
    let area = WidgetId::<ScrollArea>(gui.get_parent(viewport).unwrap(), std::marker::PhantomData);
    assert_eq!(area.scroll(&gui, Axis::Vertical), 1.0);
    // Page Up moves up by about the list's height.
    send(&mut gui, tap(Key::PageUp));
    let selected = list.selected_index(&gui).unwrap();
    assert!(selected < 39 && selected > 20, "{selected}");
}

#[test]
fn revealing_an_item_scrolls_to_it() {
    for layout in [ListLayout::Rows, ListLayout::Grid] {
        let mut gui = test_gui();
        let list = ListView::builder("Items", label_row)
            .items(names(80))
            .layout(layout)
            .build(&mut gui, |_, _| {});
        show(&mut gui, list, 300, 150);
        let viewport = gui.get_parent(gui.get_widget(list).unwrap().content()).unwrap();
        // Lays out the list, and checks that the whole row of the item at `index` is in view.
        let assert_shown = |gui: &mut Gui, index: usize| {
            gui.layout();
            let view = gui.get_area(viewport).unwrap().content_rect;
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
