//! Tables: a list view's columns, its header, sorting and resizing.

use std::{cell::RefCell, rc::Rc};

use super::*;
use crate::accessibility::{access_id, accesskit::Role};

/// A name and a number, in a group.
type Item = (&'static str, i32, bool);

const ITEMS: [Item; 5] = [
    ("pear", 30, false),
    ("apple", 10, false),
    ("zoo", 0, true),
    ("fig", 20, false),
    ("bar", 0, true),
];

fn columns() -> [Column<Item>; 3] {
    [
        Column::text("Name", |item: &Item| item.0.to_string())
            .width(120)
            .grow()
            .sort_by(|a, b| a.0.cmp(b.0)),
        Column::text("Number", |item: &Item| item.1.to_string())
            .width(120)
            .align_end()
            .sort_by(|a, b| a.1.cmp(&b.1)),
        Column::text("Kind", |item: &Item| if item.2 { "group" } else { "item" }.to_string()).width(120),
    ]
}

/// `list` as the root of a laid-out GUI, `width` by `height` logical pixels.
fn show<M: 'static>(gui: &mut Gui, list: WidgetId<ListView<Item, M>>, width: i32, height: i32) {
    let root = Gui::column().child(list).build(gui);
    resize(gui, list, width, height);
    gui.set_root(root);
    gui.layout();
}
fn resize<M: 'static>(gui: &mut Gui, list: WidgetId<ListView<Item, M>>, width: i32, height: i32) {
    gui.set_fixed_size(list, FixedSize::new(Some(width), Some(height)));
    gui.layout();
}
fn names<M: 'static>(gui: &Gui, list: WidgetId<ListView<Item, M>>) -> Vec<&'static str> {
    (0..list.len(gui))
        .map(|index| list.item(gui, index).unwrap().0)
        .collect()
}
fn headings<M: 'static>(gui: &Gui, list: WidgetId<ListView<Item, M>>) -> Vec<NodeId> {
    gui.get_widget(list).unwrap().headings()
}
/// The left and right of each of `nodes`.
fn spans(gui: &Gui, nodes: &[NodeId]) -> Vec<(i32, i32)> {
    (nodes.iter())
        .map(|node| gui.area(*node).unwrap().border_rect())
        .map(|rect| (rect.min_x(), rect.max_x()))
        .collect()
}
fn widths(spans: &[(i32, i32)]) -> Vec<i32> {
    spans.iter().map(|(left, right)| right - left).collect()
}

#[test]
fn cells_line_up_with_the_headings() {
    let mut gui = test_gui();
    let list = ListView::table_builder("Items", columns())
        .items(ITEMS)
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 500, 300);
    let shown = spans(&gui, &headings(&gui, list));
    let total = shown[2].1 - shown[0].0;
    // The growing column takes what the others leave.
    assert_eq!(widths(&shown), [total - 240, 120, 120]);
    for index in 0..ITEMS.len() {
        let row = gui.get_widget(list).unwrap().row(index);
        assert_eq!(spans(&gui, gui.children(row)), shown);
    }
    // Too narrow, the growing column keeps its width, the others share what is left, and the table never overflows.
    resize(&mut gui, list, 330, 300);
    let narrow = spans(&gui, &headings(&gui, list));
    let narrow_widths = widths(&narrow);
    assert_eq!(narrow_widths[0], 120);
    assert!((narrow_widths[1] - narrow_widths[2]).abs() <= 1 && narrow_widths[2] < 120);
    let row = gui.get_widget(list).unwrap().row(0);
    assert_eq!(spans(&gui, gui.children(row)), narrow);
    // With room again, they are as wide as before.
    resize(&mut gui, list, 500, 300);
    assert_eq!(spans(&gui, &headings(&gui, list)), shown);
}

#[test]
fn columns_without_room_are_left_out() {
    let mut gui = test_gui();
    let list = ListView::table_builder("Items", columns())
        .items(ITEMS)
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 500, 300);
    let nodes = headings(&gui, list);
    let wide = spans(&gui, &nodes);
    send(&mut gui, tap(Key::Tab));
    send(&mut gui, tap(Key::End));
    for _ in 0..2 {
        send(&mut gui, tap(Key::ArrowRight));
    }
    assert_eq!(gui.focused(), Some(nodes[2]));
    // The last goes first, with its cells.
    resize(&mut gui, list, 240, 300);
    let hidden = |gui: &Gui, nodes: &[NodeId]| -> Vec<bool> {
        (nodes.iter()).map(|node| gui.area(*node).unwrap().hidden).collect()
    };
    assert_eq!(hidden(&gui, &nodes), [false, false, true]);
    let row = gui.get_widget(list).unwrap().row(0);
    assert_eq!(hidden(&gui, gui.children(row)), [false, false, true]);
    // The focus goes to the nearest heading, which moves the divider between the two that are left.
    assert_eq!(gui.focused(), Some(nodes[1]));
    let shift = Modifiers {
        shift: true,
        ..Modifiers::NONE
    };
    let before = widths(&spans(&gui, &nodes[..2]));
    send(&mut gui, key(shift, Key::ArrowLeft));
    gui.layout();
    let after = widths(&spans(&gui, &nodes[..2]));
    assert_eq!(after, [before[0] - Splitter::KEY_STEP, before[1] + Splitter::KEY_STEP]);
    assert_eq!(list.column_widths(&gui)[2], 120);
    // With room, it is back.
    list.set_column_widths(&mut gui, [120, 120]);
    resize(&mut gui, list, 500, 300);
    assert_eq!(spans(&gui, &nodes), wide);
}

#[test]
fn clicking_a_heading_sorts_and_keeps_the_selection() {
    let mut gui = test_gui();
    let sorts = Rc::new(RefCell::new(Vec::new()));
    let list = {
        let sorts = sorts.clone();
        ListView::multiple_table_builder("Items", columns())
            .items(ITEMS)
            .group_order(|a, b| b.2.cmp(&a.2))
            .selected_indices([0, 2])
            .on_sorted(move |_, sort| sorts.borrow_mut().push(sort))
            .build(&mut gui, |_, _| panic!("the selection doesn't change"))
    };
    show(&mut gui, list, 500, 300);
    let selected = |gui: &Gui| -> Vec<&str> {
        let names = names(gui, list);
        list.selected_indices(gui)
            .into_iter()
            .map(|index| names[index])
            .collect()
    };
    let headings = headings(&gui, list);
    click(&mut gui, headings[0]);
    assert_eq!(names(&gui, list), ["bar", "zoo", "apple", "fig", "pear"]);
    assert_eq!(selected(&gui), ["zoo", "pear"]);
    // Again, the other way, with the groups still first.
    click(&mut gui, headings[0]);
    assert_eq!(names(&gui, list), ["zoo", "bar", "pear", "fig", "apple"]);
    // Another column starts ascending, and equal items stay as they were.
    click(&mut gui, headings[1]);
    assert_eq!(names(&gui, list), ["zoo", "bar", "apple", "fig", "pear"]);
    assert_eq!(selected(&gui), ["zoo", "pear"]);
    let expected = [Sort::ascending(0), Sort::descending(0), Sort::ascending(1)];
    assert_eq!(*sorts.borrow(), expected);
    // A column without an order does nothing.
    click(&mut gui, headings[2]);
    assert_eq!(list.sort(&gui), Some(Sort::ascending(1)));
    // The rows moved with their items.
    gui.layout();
    let row = gui.get_widget(list).unwrap().row(2);
    let label = gui.children(gui.children(row)[0])[0];
    let label = WidgetId::<Label>(label, std::marker::PhantomData);
    assert_eq!(gui.get_widget(label).unwrap().text(), "apple");
}

#[test]
fn changes_to_a_sorted_list() {
    let mut gui = test_gui();
    let list = ListView::builder("Items", |gui, item: &Item| Label::builder(item.0).build(gui).into())
        .columns(columns())
        .items(ITEMS)
        .sort(Sort::descending(1))
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 500, 300);
    assert_eq!(names(&gui, list), ["pear", "fig", "apple", "zoo", "bar"]);
    list.insert(&mut gui, 0, ("kiwi", 15, false));
    list.set_selected_index(&mut gui, Some(0));
    list.sort_items(&mut gui);
    assert_eq!(names(&gui, list), ["pear", "fig", "kiwi", "apple", "zoo", "bar"]);
    assert_eq!(list.selected_index(&gui), Some(2));
    // Switching the layout keeps the order and the selection, and shows the header only with a table.
    for layout in [ListLayout::Table, ListLayout::Grid { cell_width: 60 }, ListLayout::Rows] {
        list.set_layout(&mut gui, layout);
        gui.layout();
        let header = gui.parent(headings(&gui, list)[0]).unwrap();
        assert_eq!(gui.area(header).unwrap().hidden, layout != ListLayout::Table);
        assert_eq!(list.selected_index(&gui), Some(2));
    }
    list.set_items(&mut gui, [("a", 1, false), ("b", 2, false)]);
    assert_eq!(names(&gui, list), ["b", "a"]);
}

#[test]
fn dragging_a_divider_resizes_the_columns_beside_it() {
    let mut gui = test_gui();
    let resized = Rc::new(RefCell::new(Vec::new()));
    let list = {
        let resized = resized.clone();
        ListView::table_builder("Items", columns())
            .items(ITEMS)
            .on_sorted(|_, _| panic!("not a click on a heading"))
            .on_columns_resized(move |_, widths| resized.borrow_mut().push(widths))
            .build(&mut gui, |_, _| {})
    };
    show(&mut gui, list, 500, 300);
    let nodes = headings(&gui, list);
    let before = spans(&gui, &nodes);
    let y = gui.area(nodes[0]).unwrap().border_rect().center().y;
    // The divider follows the pointer, from just beside it, and what it isn't beside stays.
    send(&mut gui, motion(before[1].0 + 1, y));
    assert_eq!(gui.cursor(), CursorIcon::ResizeHorizontal);
    send(&mut gui, press());
    send(&mut gui, motion(before[1].0 - 19, y));
    gui.layout();
    let after = spans(&gui, &nodes);
    assert_eq!(
        after,
        [
            (before[0].0, before[0].1 - 20),
            (before[1].0 - 20, before[1].1),
            before[2]
        ]
    );
    assert!(resized.borrow().is_empty());
    send(&mut gui, release());
    assert_eq!(*resized.borrow(), [[120, 140, 120]]);
    let row = gui.get_widget(list).unwrap().row(0);
    assert_eq!(spans(&gui, gui.children(row)), after);
    // The app can put them back.
    list.set_column_widths(&mut gui, [120, 120, 120, 7]);
    gui.layout();
    assert_eq!(spans(&gui, &nodes), before);
}

#[test]
fn the_header_works_from_the_keyboard() {
    let mut gui = test_gui();
    let list = ListView::table_builder("Items", columns())
        .items(ITEMS)
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 500, 300);
    let nodes = headings(&gui, list);
    // One stop for Tab, before the rows.
    send(&mut gui, tap(Key::Tab));
    assert_eq!(gui.focused(), Some(nodes[0]));
    send(&mut gui, tap(Key::ArrowRight));
    assert_eq!(gui.focused(), Some(nodes[1]));
    send(&mut gui, tap(Key::Enter));
    assert_eq!(list.sort(&gui), Some(Sort::ascending(1)));
    let before = widths(&spans(&gui, &nodes));
    let shift = Modifiers {
        shift: true,
        ..Modifiers::NONE
    };
    send(&mut gui, key(shift, Key::ArrowRight));
    gui.layout();
    let step = Splitter::KEY_STEP;
    let after = widths(&spans(&gui, &nodes));
    assert_eq!(after, [before[0], before[1] + step, before[2] - step]);
    send(&mut gui, tap(Key::Tab));
    assert_eq!(gui.focused(), Some(gui.get_widget(list).unwrap().content()));
    send(&mut gui, key(shift, Key::Tab));
    assert_eq!(gui.focused(), Some(nodes[1]));
}

#[test]
fn rows_under_the_header_dont_see_the_pointer() {
    let mut gui = test_gui();
    let list = ListView::table_builder("Items", columns())
        .items((0..50).map(|number| ("item", number, false)))
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 500, 200);
    list.reveal_item(&mut gui, 30);
    gui.layout();
    let heading = headings(&gui, list)[0];
    click(&mut gui, heading);
    assert_eq!(list.selected_index(&gui), None);
    assert_eq!(list.sort(&gui), Some(Sort::ascending(0)));
}

#[test]
fn assistive_technology_sees_a_grid() {
    let mut gui = test_gui();
    let list = ListView::table_builder("Items", columns())
        .items(ITEMS)
        .sort(Sort::descending(0))
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 500, 300);
    let tree = gui.accessibility_tree();
    let node = |id: NodeId| &tree.nodes.iter().find(|(other, _)| *other == access_id(id)).unwrap().1;
    let view = gui.get_widget(list).unwrap();
    let grid = node(view.content());
    assert_eq!((grid.role(), grid.label()), (Role::Grid, Some("Items")));
    assert_eq!((grid.row_count(), grid.column_count()), (Some(5), Some(3)));
    let row = node(view.row(1));
    assert_eq!((row.role(), row.row_index()), (Role::Row, Some(1)));
    assert_eq!(row.label(), Some("pear 30 item"));
    let cell = node(gui.children(view.row(1))[1]);
    assert_eq!((cell.role(), cell.column_index()), (Role::GridCell, Some(1)));
    let heading = node(view.headings()[0]);
    assert_eq!((heading.role(), heading.label()), (Role::ColumnHeader, Some("Name")));
    assert_eq!(heading.description(), Some("Sorted descending"));
}

#[test]
#[should_panic(expected = "needs columns")]
fn a_table_needs_columns() {
    let mut gui = test_gui();
    let list = ListView::builder("Items", |gui, item: &Item| Label::builder(item.0).build(gui).into())
        .build(&mut gui, |_, _| {});
    list.set_layout(&mut gui, ListLayout::Table);
}

#[test]
fn updated_items_are_sorted() {
    let mut gui = test_gui();
    let list = ListView::table_builder("Items", columns())
        .items(ITEMS)
        .sort(Sort::ascending(0))
        .build(&mut gui, |_, _| {});
    show(&mut gui, list, 500, 300);
    list.set_selected_index(&mut gui, Some(3));
    assert_eq!(names(&gui, list), ["apple", "bar", "fig", "pear", "zoo"]);
    list.update_items(
        &mut gui,
        [("pear", 5, false), ("fig", 20, false), ("ant", 1, false)],
        |item| item.0,
    );
    gui.layout();
    assert_eq!(names(&gui, list), ["ant", "fig", "pear"]);
    assert_eq!(list.selected_index(&gui), Some(2));
    let numbers: Vec<String> = (0..3)
        .map(|index| gui.children(gui.get_widget(list).unwrap().row(index))[1])
        .map(|cell| gui.name_or_text(gui.children(cell)[0]))
        .collect();
    assert_eq!(numbers, ["1", "20", "5"]);
    // In the same order as they are sorted in, they are the same items.
    draw(&mut gui);
    list.update_items(
        &mut gui,
        [("fig", 20, false), ("pear", 5, false), ("ant", 1, false)],
        |item| item.0,
    );
    assert!(!gui.needs_redraw() && !gui.needs_layout());
}
