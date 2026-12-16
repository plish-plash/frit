//! Drag and drop: dragging a list's items onto a text field or a drop target, cancelling, the keyboard alternative's
//! command, and drags from elsewhere.

use std::{cell::RefCell, path::PathBuf, rc::Rc};

use super::*;

/// A list of planets that can be dragged as their names, with Copy as the alternative, above a text field and a panel.
struct DragGui {
    gui: Gui,
    list: WidgetId<ListView<String, MultipleSelection>>,
    field: WidgetId<TextField>,
    panel: NodeId,
    copy: CommandId,
}

fn drag_gui() -> DragGui {
    let mut gui = test_gui();
    let copy = Command::builder("Copy").build(&mut gui, |_| {});
    let list = ListView::multiple_builder("Planets", |gui, name: &String| Label::builder(name).build(gui).into())
        .items(["Mercury", "Venus", "Earth"].map(String::from))
        .modify_style(|style| style.min_size = Size::new(200, 150))
        .build(&mut gui, |_, _| {});
    list.set_drag(&mut gui, copy, |names| {
        DragData::new()
            .with_value(names.iter().map(|name| name.to_string()).collect::<Vec<_>>())
            .with_text(names.iter().map(|name| name.as_str()).collect::<Vec<_>>().join(", "))
    });
    let field = TextField::builder("Notes").build(&mut gui, |_, _| {});
    let panel = NodeBuilder::new()
        .surface(SurfaceRole::PANEL)
        .modify_style(|style| style.min_size = Size::new(200, 50))
        .build(&mut gui);
    column_gui(&mut gui, &[list.into(), field.into(), panel]);
    DragGui {
        gui,
        list,
        field,
        panel,
        copy,
    }
}

fn center(gui: &Gui, node: impl Into<NodeId>) -> PhysicalPoint {
    gui.get_area(node.into()).unwrap().content_rect.center()
}

/// Moves the pointer to the center of `node`.
fn move_to(gui: &mut Gui, node: impl Into<NodeId>) {
    let point = center(gui, node);
    send(gui, InputEvent::MouseMotion(point));
}

/// Presses on the item at `index` and moves the pointer far enough to drag it.
fn start_dragging(gui: &mut Gui, list: WidgetId<ListView<String, MultipleSelection>>, index: usize) {
    let row = center(gui, gui.get_widget(list).unwrap().row(index));
    send(gui, InputEvent::MouseMotion(row));
    send(gui, press());
    send(gui, InputEvent::MouseMotion(row + PhysicalVector::new(0, 10)));
}

#[test]
fn dragging_items_onto_a_text_field_inserts_their_text() {
    let DragGui {
        mut gui, list, field, ..
    } = drag_gui();
    list.set_selected_indices(&mut gui, [0, 2]);
    // Pressing a selected row keeps the selection, so the drag carries both items.
    start_dragging(&mut gui, list, 2);
    assert!(gui.is_dragging());
    assert_eq!(list.selected_indices(&gui), [0, 2]);
    assert_eq!(gui.drag_target(), None);
    assert_eq!(gui.cursor(), CursorIcon::NoDrop);

    move_to(&mut gui, field);
    assert_eq!(gui.drag_target(), Some(field.into()));
    assert_eq!(gui.cursor(), CursorIcon::Copy);
    send(&mut gui, release());
    assert!(!gui.is_dragging());
    assert_eq!(field.text(&gui), "Mercury, Earth");
    assert_eq!(gui.cursor(), CursorIcon::Default);
}

#[test]
fn a_click_on_a_selected_row_without_a_drag_selects_it_alone() {
    let DragGui { mut gui, list, .. } = drag_gui();
    list.set_selected_indices(&mut gui, [0, 2]);
    let row = gui.get_widget(list).unwrap().row(2);
    click(&mut gui, row);
    assert!(!gui.is_dragging());
    assert_eq!(list.selected_indices(&gui), [2]);
}

#[test]
fn escape_or_a_release_where_nothing_accepts_cancels() {
    let DragGui {
        mut gui,
        list,
        field,
        panel,
        ..
    } = drag_gui();
    start_dragging(&mut gui, list, 1);
    move_to(&mut gui, field);
    send(&mut gui, tap(Key::Escape));
    assert!(!gui.is_dragging());
    send(&mut gui, release());
    assert_eq!(field.text(&gui), "");

    // The panel accepts nothing, so releasing over it drops nothing.
    start_dragging(&mut gui, list, 1);
    move_to(&mut gui, panel);
    assert_eq!(gui.drag_target(), None);
    send(&mut gui, release());
    assert!(!gui.is_dragging());
    assert_eq!(field.text(&gui), "");
}

#[test]
fn a_drop_target_takes_its_kind_while_its_alternative_is_enabled() {
    let DragGui {
        mut gui,
        list,
        panel,
        copy,
        ..
    } = drag_gui();
    let paste = Command::builder("Paste").build(&mut gui, |_| {});
    let dropped = Rc::new(RefCell::new(Vec::new()));
    let sink = dropped.clone();
    gui.set_drop_target(
        panel,
        Some(DropTarget::value(paste, move |_, names: Vec<String>| {
            sink.borrow_mut().extend(names)
        })),
    );
    start_dragging(&mut gui, list, 1);
    move_to(&mut gui, panel);
    assert_eq!(gui.drag_target(), Some(panel));
    send(&mut gui, release());
    assert_eq!(*dropped.borrow(), ["Venus"]);

    // Without its alternative command, the panel accepts nothing.
    paste.set_enabled(&mut gui, false);
    start_dragging(&mut gui, list, 1);
    move_to(&mut gui, panel);
    assert_eq!(gui.drag_target(), None);
    send(&mut gui, release());

    // Without the list's alternative command, its items can't be dragged.
    copy.set_enabled(&mut gui, false);
    start_dragging(&mut gui, list, 1);
    assert!(!gui.is_dragging());
    send(&mut gui, release());
}

#[test]
fn a_drag_from_elsewhere_drops_what_the_host_reads() {
    let DragGui {
        mut gui, field, panel, ..
    } = drag_gui();
    let open = Command::builder("Open").build(&mut gui, |_| {});
    let dropped = Rc::new(RefCell::new(Vec::new()));
    let sink = dropped.clone();
    gui.set_drop_target(
        panel,
        Some(DropTarget::files(open, move |_, files| sink.borrow_mut().extend(files))),
    );
    gui.drag_enter([DragKind::Files]);
    // The text field takes only text.
    assert_eq!(gui.drag_motion(center(&gui, field)), None);
    assert_eq!(gui.drag_motion(center(&gui, panel)), Some(DragKind::Files));
    gui.drag_drop(DragData::new().with_files([PathBuf::from("/tmp/a.txt")]))
        .execute(&mut gui, &mut ());
    assert!(!gui.is_dragging());
    assert_eq!(*dropped.borrow(), [PathBuf::from("/tmp/a.txt")]);

    gui.drag_enter([DragKind::Text]);
    assert_eq!(gui.drag_motion(center(&gui, field)), Some(DragKind::Text));
    gui.drag_leave();
    assert!(!gui.is_dragging());
}

#[test]
fn a_host_that_runs_drags_takes_them_and_they_dont_drop_back_on_their_source() {
    let DragGui {
        mut gui,
        list,
        panel,
        copy,
        ..
    } = drag_gui();
    gui.set_host_capabilities(HostCapabilities {
        platform_drags: true,
        ..Default::default()
    });
    let dropped = Rc::new(RefCell::new(Vec::new()));
    for node in [NodeId::from(list), panel] {
        let sink = dropped.clone();
        gui.set_drop_target(
            node,
            Some(DropTarget::text(copy, move |_, text| sink.borrow_mut().push(text))),
        );
    }
    start_dragging(&mut gui, list, 1);
    // The host runs the drag, so the GUI doesn't, and the press is the host's from then.
    assert!(!gui.is_dragging());
    let data = platform_drag(&mut gui).expect("a drag for the host");
    assert_eq!(data.text(), Some("Venus"));
    assert_eq!(platform_drag(&mut gui).map(|data| data.kinds()), None);

    // It comes back as a drag from elsewhere, which the list it came from doesn't take.
    gui.drag_enter(data.kinds());
    assert_eq!(gui.drag_motion(center(&gui, list)), None);
    assert_eq!(gui.drag_motion(center(&gui, panel)), Some(DragKind::Text));
    gui.drag_drop(data).execute(&mut gui, &mut ());
    assert_eq!(*dropped.borrow(), ["Venus"]);

    // Once one that was dropped elsewhere is over, the list takes what is dragged to it from there.
    start_dragging(&mut gui, list, 1);
    platform_drag(&mut gui).expect("a drag for the host");
    gui.drag_ended();
    gui.drag_enter([DragKind::Text]);
    assert_eq!(gui.drag_motion(center(&gui, list)), Some(DragKind::Text));
}

#[test]
fn a_drag_whose_position_is_unknown_goes_to_the_only_target() {
    let DragGui {
        mut gui, list, panel, ..
    } = drag_gui();
    let open = Command::builder("Open").build(&mut gui, |_| {});
    let dropped = Rc::new(RefCell::new(Vec::new()));
    let sink = dropped.clone();
    let target = DropTarget::files(open, move |_, files| sink.borrow_mut().extend(files));
    gui.set_drop_target(panel, Some(target.clone()));
    gui.drag_enter([DragKind::Files]);
    assert_eq!(gui.drag_anywhere(), Some(DragKind::Files));
    assert_eq!(gui.drag_target(), Some(panel));
    gui.drag_drop(DragData::new().with_files([PathBuf::from("/tmp/a.txt")]))
        .execute(&mut gui, &mut ());
    assert_eq!(*dropped.borrow(), [PathBuf::from("/tmp/a.txt")]);

    // With two targets, the user couldn't choose, so neither takes it.
    list.set_drop_target(&mut gui, Some(target));
    gui.drag_enter([DragKind::Files]);
    assert_eq!(gui.drag_anywhere(), None);
    gui.drag_leave();
}
