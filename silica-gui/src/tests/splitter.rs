//! Splitters: dragging the divider, grabbing it beside its line, clamping, the keyboard, vertical splitters and what
//! assistive technology reads.

use std::{cell::RefCell, rc::Rc};

use super::*;
use crate::accessibility::{
    access_id,
    accesskit::{self, Role},
};

/// The positions a splitter's handler reported.
type Moved = Rc<RefCell<Vec<i32>>>;

/// A splitter 400 by 200 logical pixels as the root of a laid-out GUI, built from `builder` with two empty panes, the
/// second a panel, which takes the pointer. Returns it, its panes, the grip where the divider is grabbed (and focused),
/// and the positions its handler reported.
fn splitter_gui(
    gui: &mut Gui,
    builder: impl FnOnce(NodeId, NodeId) -> SplitterBuilder,
) -> (WidgetId<Splitter>, NodeId, NodeId, NodeId, Moved) {
    let first = gui.create_node(Style {
        min_size: Size::new(40, 40),
        ..Default::default()
    });
    let second = Gui::column().surface(SurfaceRole::PANEL).build(gui);
    let moved = Rc::new(RefCell::new(Vec::new()));
    let splitter = {
        let moved = moved.clone();
        builder(first, second)
            .modify_style(|style| {
                style.min_size = Size::new(400, 200);
                style.max_size = Size::new(400, 200).into();
            })
            .on_moved(move |_, position| moved.borrow_mut().push(position))
            .build(gui)
    };
    gui.set_root(splitter);
    gui.layout();
    let grip = gui.children(splitter)[1];
    (splitter, first, second, grip, moved)
}

/// The divider's line in `splitter`, between its panes.
fn line(gui: &Gui, splitter: WidgetId<Splitter>) -> PhysicalRect {
    let panes = gui.children(splitter)[0];
    gui.get_area(gui.children(panes)[1]).unwrap().content_rect
}

/// The length of `splitter`'s content box along its axis, which the panes and the line share.
fn length(gui: &Gui, splitter: WidgetId<Splitter>, vertical: bool) -> i32 {
    let content = gui.get_area(splitter).unwrap().content_rect;
    if vertical { content.height() } else { content.width() }
}

#[test]
fn dragging_the_divider_resizes_the_panes() {
    let mut gui = test_gui();
    let (splitter, first, second, _, moved) = splitter_gui(&mut gui, |first, second| {
        Splitter::builder("Sidebar", first, second).position(100)
    });
    assert_eq!(gui.get_area(first).unwrap().content_rect.width(), 100);
    let width = metric(&gui, MetricRole::SEPARATOR_WIDTH);
    let length = length(&gui, splitter, false);
    // The second pane takes the rest.
    assert_eq!(
        gui.get_area(second).unwrap().border_rect().width(),
        length - 100 - width
    );
    // Grabbed beside its line, the divider keeps the spot that was grabbed under the pointer.
    let rect = line(&gui, splitter);
    send(&mut gui, motion(rect.min_x() - 2, 100));
    send(&mut gui, press());
    send(&mut gui, motion(rect.min_x() + 48, 120));
    gui.layout();
    assert_eq!(gui.get_area(first).unwrap().content_rect.width(), 150);
    assert!(moved.borrow().is_empty(), "the handler waits for the end of the drag");
    send(&mut gui, release());
    assert_eq!(*moved.borrow(), [150]);
    assert_eq!(splitter.position(&gui), Some(150));
    // Dragged past either end, it stops where both panes still fit.
    let drag_to = |gui: &mut Gui, x: i32| {
        gui.layout();
        let center = line(gui, splitter).center();
        send(gui, InputEvent::MouseMotion(center));
        send(gui, press());
        send(gui, motion(x, 100));
        send(gui, release());
    };
    drag_to(&mut gui, 1000);
    assert_eq!(splitter.position(&gui), Some(length - width));
    drag_to(&mut gui, -100);
    assert_eq!(splitter.position(&gui), Some(0));
}

#[test]
fn the_divider_is_grabbed_over_the_panes_beside_it() {
    let mut gui = test_gui();
    let (splitter, _, _, _, moved) = splitter_gui(&mut gui, |first, second| {
        Splitter::builder("Sidebar", first, second).position(100)
    });
    let grab = metric(&gui, MetricRole::SPLITTER_GRAB);
    let rect = line(&gui, splitter);
    // Over the second pane, which takes the pointer, but within the zone, the divider takes it first.
    send(&mut gui, motion(rect.max_x() + grab - 1, 100));
    assert_eq!(gui.cursor(), CursorIcon::ResizeHorizontal);
    send(&mut gui, press());
    send(&mut gui, motion(rect.max_x() + grab + 19, 100));
    send(&mut gui, release());
    assert_eq!(*moved.borrow(), [120]);
    // Past the zone, the pane has the pointer.
    gui.layout();
    let rect = line(&gui, splitter);
    send(&mut gui, motion(rect.max_x() + grab + 1, 100));
    assert_eq!(gui.cursor(), CursorIcon::default());
    send(&mut gui, press());
    send(&mut gui, motion(rect.max_x() + 60, 100));
    send(&mut gui, release());
    assert_eq!(*moved.borrow(), [120]);
}

#[test]
fn without_a_position_the_first_pane_has_its_natural_size() {
    let mut gui = test_gui();
    let (splitter, first, _, _, _) =
        splitter_gui(&mut gui, |first, second| Splitter::builder("Sidebar", first, second));
    assert_eq!(splitter.position(&gui), None);
    assert_eq!(gui.get_area(first).unwrap().content_rect.width(), 40);
    // The pointer over the divider shows that it resizes.
    let center = line(&gui, splitter).center();
    send(&mut gui, InputEvent::MouseMotion(center));
    assert_eq!(gui.cursor(), CursorIcon::ResizeHorizontal);
}

#[test]
fn the_keyboard_moves_the_divider() {
    let mut gui = test_gui();
    let (splitter, _, _, grip, moved) = splitter_gui(&mut gui, |first, second| {
        Splitter::builder("Sidebar", first, second).position(100)
    });
    send(&mut gui, tap(Key::Tab));
    assert_eq!(gui.focused(), Some(grip));
    send(&mut gui, tap(Key::ArrowRight));
    send(&mut gui, tap(Key::ArrowLeft));
    send(&mut gui, tap(Key::ArrowLeft));
    send(&mut gui, tap(Key::Home));
    let step = Splitter::KEY_STEP;
    assert_eq!(*moved.borrow(), [100 + step, 100, 100 - step, 0]);
    send(&mut gui, tap(Key::End));
    assert_eq!(
        splitter.position(&gui),
        Some(length(&gui, splitter, false) - metric(&gui, MetricRole::SEPARATOR_WIDTH))
    );
}

#[test]
fn vertical_splitters_stack_the_panes() {
    let mut gui = test_gui();
    let (splitter, first, second, _, _) = splitter_gui(&mut gui, |first, second| {
        Splitter::builder("Preview", first, second).vertical(true).position(60)
    });
    let (first, second) = (
        gui.get_area(first).unwrap().content_rect,
        gui.get_area(second).unwrap().border_rect(),
    );
    assert_eq!((first.height(), first.width()), (60, length(&gui, splitter, false)));
    assert_eq!(
        second.min_y(),
        first.max_y() + metric(&gui, MetricRole::SEPARATOR_WIDTH)
    );
    let center = line(&gui, splitter).center();
    send(&mut gui, InputEvent::MouseMotion(center));
    assert_eq!(gui.cursor(), CursorIcon::ResizeVertical);
}

#[test]
fn the_second_pane_can_keep_its_size() {
    let mut gui = test_gui();
    let (splitter, first, second, _, moved) = splitter_gui(&mut gui, |first, second| {
        Splitter::builder("Preview", first, second)
            .sized_pane(SplitPane::Second)
            .position(100)
    });
    assert_eq!(gui.get_area(second).unwrap().border_rect().width(), 100);
    let width = metric(&gui, MetricRole::SEPARATOR_WIDTH);
    // Resized, the splitter keeps the second pane's size, and the first takes the change.
    gui.modify_style(splitter, |style| {
        style.min_size = Size::new(300, 200);
        style.max_size = Size::new(300, 200).into();
    });
    gui.layout();
    let length = length(&gui, splitter, false);
    assert_eq!(gui.get_area(second).unwrap().border_rect().width(), 100);
    assert_eq!(gui.get_area(first).unwrap().border_rect().width(), length - 100 - width);
    // Dragged right, the divider makes the second pane smaller.
    let center = line(&gui, splitter).center();
    send(&mut gui, InputEvent::MouseMotion(center));
    send(&mut gui, press());
    send(&mut gui, motion(center.x + 30, center.y));
    send(&mut gui, release());
    assert_eq!(*moved.borrow(), [70]);
    // The arrow keys move the divider, and End takes it to the right, where the second pane is empty.
    send(&mut gui, tap(Key::Tab));
    send(&mut gui, tap(Key::ArrowLeft));
    assert_eq!(splitter.position(&gui), Some(70 + Splitter::KEY_STEP));
    send(&mut gui, tap(Key::End));
    assert_eq!(splitter.position(&gui), Some(0));
    send(&mut gui, tap(Key::Home));
    assert_eq!(splitter.position(&gui), Some(length - width));
}

#[test]
fn assistive_technology_sees_a_splitter() {
    let mut gui = test_gui();
    let (_, _, _, grip, moved) = splitter_gui(&mut gui, |first, second| {
        Splitter::builder("Sidebar", first, second).position(100)
    });
    let update = gui.accessibility_tree();
    let node = update
        .nodes
        .iter()
        .find(|(id, _)| *id == access_id(grip))
        .map(|(_, node)| node)
        .unwrap();
    assert_eq!(
        (node.role(), node.label(), node.numeric_value()),
        (Role::Splitter, Some("Sidebar"), Some(100.0))
    );
    let executor = gui.handle_accessibility_action(&accesskit::ActionRequest {
        action: accesskit::Action::Increment,
        target_tree: accesskit::TreeId::ROOT,
        target_node: access_id(grip),
        data: None,
    });
    executor.execute(&mut gui, &mut ());
    assert_eq!(*moved.borrow(), [100 + Splitter::KEY_STEP]);
}

#[test]
fn panes_take_drops_under_the_grip() {
    let mut gui = test_gui();
    let (first, second) = (TextField::builder("First"), TextField::builder("Second"));
    let first = first.build(&mut gui, |_, _| {});
    let second = second.build(&mut gui, |_, _| {});
    let splitter = Splitter::builder("Panes", first, second)
        .position(200)
        .grow()
        .build(&mut gui);
    column_gui(&mut gui, &[splitter.into()]);
    gui.drag_enter([DragKind::Text]);
    for pane in [NodeId::from(first), second.into()] {
        let center = gui.get_area(pane).unwrap().border_rect().center();
        gui.drag_motion(center);
        assert_eq!(gui.drag_target(), Some(pane));
    }
    // Not where the divider would be grabbed.
    let edge = gui.get_area(first).unwrap().border_rect();
    gui.drag_motion(PhysicalPoint::new(edge.max_x() - 1, edge.center().y));
    assert_eq!(gui.drag_target(), None);
}
