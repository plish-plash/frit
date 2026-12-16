//! Splitters: dragging the divider, grabbing it beside its line, clamping, the keyboard, stacked panes, the automatic
//! direction, hiding a pane and what assistive technology reads.

use std::{cell::RefCell, rc::Rc};

use super::*;
use crate::accessibility::{
    access_id,
    accesskit::{self, Role},
};

/// The sizes a splitter's handler reported.
type Moved = Rc<RefCell<Vec<PaneSize>>>;

/// `widths` as a splitter's handler reports them.
fn pane_widths<const N: usize>(widths: [i32; N]) -> [PaneSize; N] {
    widths.map(PaneSize::Width)
}

/// A splitter 400 by 200 logical pixels as the root of a laid-out GUI, built from `builder` with two empty panes, the
/// second a panel, which takes the pointer. Returns it, its panes, the grip where the divider is grabbed (and focused),
/// and the sizes its handler reported.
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
            .on_moved(move |_, size| moved.borrow_mut().push(size))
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
        Splitter::builder("Sidebar", first, second).pane_width(100)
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
    assert_eq!(*moved.borrow(), pane_widths([150]));
    assert_eq!(splitter.pane_width(&gui), Some(150));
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
    assert_eq!(splitter.pane_width(&gui), Some(length - width));
    drag_to(&mut gui, -100);
    assert_eq!(splitter.pane_width(&gui), Some(0));
}

#[test]
fn the_divider_is_grabbed_over_the_panes_beside_it() {
    let mut gui = test_gui();
    let (splitter, _, _, _, moved) = splitter_gui(&mut gui, |first, second| {
        Splitter::builder("Sidebar", first, second).pane_width(100)
    });
    let grab = metric(&gui, MetricRole::SPLITTER_GRAB);
    let rect = line(&gui, splitter);
    // Over the second pane, which takes the pointer, but within the zone, the divider takes it first.
    send(&mut gui, motion(rect.max_x() + grab - 1, 100));
    assert_eq!(gui.cursor(), CursorIcon::ResizeHorizontal);
    send(&mut gui, press());
    send(&mut gui, motion(rect.max_x() + grab + 19, 100));
    send(&mut gui, release());
    assert_eq!(*moved.borrow(), pane_widths([120]));
    // Past the zone, the pane has the pointer.
    gui.layout();
    let rect = line(&gui, splitter);
    send(&mut gui, motion(rect.max_x() + grab + 1, 100));
    assert_eq!(gui.cursor(), CursorIcon::default());
    send(&mut gui, press());
    send(&mut gui, motion(rect.max_x() + 60, 100));
    send(&mut gui, release());
    assert_eq!(*moved.borrow(), pane_widths([120]));
}

#[test]
fn without_a_width_the_first_pane_has_its_natural_size() {
    let mut gui = test_gui();
    let (splitter, first, _, _, _) =
        splitter_gui(&mut gui, |first, second| Splitter::builder("Sidebar", first, second));
    assert_eq!(splitter.pane_width(&gui), None);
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
        Splitter::builder("Sidebar", first, second).pane_width(100)
    });
    send(&mut gui, tap(Key::Tab));
    assert_eq!(gui.focused(), Some(grip));
    send(&mut gui, tap(Key::ArrowRight));
    send(&mut gui, tap(Key::ArrowLeft));
    send(&mut gui, tap(Key::ArrowLeft));
    send(&mut gui, tap(Key::Home));
    let step = Splitter::KEY_STEP;
    assert_eq!(*moved.borrow(), pane_widths([100 + step, 100, 100 - step, 0]));
    send(&mut gui, tap(Key::End));
    assert_eq!(
        splitter.pane_width(&gui),
        Some(length(&gui, splitter, false) - metric(&gui, MetricRole::SEPARATOR_WIDTH))
    );
}

#[test]
fn stacked_splitters_stack_the_panes() {
    let mut gui = test_gui();
    let (splitter, first, second, _, _) = splitter_gui(&mut gui, |first, second| {
        Splitter::builder("Preview", first, second)
            .direction(SplitDirection::Stacked)
            .pane_height(60)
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
            .pane_width(100)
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
    assert_eq!(*moved.borrow(), pane_widths([70]));
    // The arrow keys move the divider, and End takes it to the right, where the second pane is empty.
    send(&mut gui, tap(Key::Tab));
    send(&mut gui, tap(Key::ArrowLeft));
    assert_eq!(splitter.pane_width(&gui), Some(70 + Splitter::KEY_STEP));
    send(&mut gui, tap(Key::End));
    assert_eq!(splitter.pane_width(&gui), Some(0));
    // Home takes it to the left, as far as the first pane's minimum width.
    send(&mut gui, tap(Key::Home));
    assert_eq!(splitter.pane_width(&gui), Some(length - width - 40));
}

#[test]
fn assistive_technology_sees_a_splitter() {
    let mut gui = test_gui();
    let (_, _, _, grip, moved) = splitter_gui(&mut gui, |first, second| {
        Splitter::builder("Sidebar", first, second).pane_width(100)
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
    assert_eq!(*moved.borrow(), pane_widths([100 + Splitter::KEY_STEP]));
}

#[test]
fn panes_take_drops_under_the_grip() {
    let mut gui = test_gui();
    let (first, second) = (TextField::builder("First"), TextField::builder("Second"));
    let first = first.build(&mut gui, |_, _| {});
    let second = second.build(&mut gui, |_, _| {});
    let splitter = Splitter::builder("Panes", first, second)
        .pane_width(200)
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

/// Lays `gui` out in a window `width` by `height`.
fn resize(gui: &mut Gui, width: i32, height: i32) {
    gui.set_area(PhysicalRect::from_size(PhysicalSize::new(width, height)));
    gui.layout();
}

/// A splitter that fills the window, with a list of 50 items and a preview pane that keeps its size, built with
/// `modify`. Returns it, the list, the pane, and the sizes its handler reported.
fn preview_gui(
    gui: &mut Gui,
    modify: impl FnOnce(SplitterBuilder) -> SplitterBuilder,
) -> (WidgetId<Splitter>, WidgetId<ListView<String>>, NodeId, Moved) {
    let list = ListView::builder("Items", |gui: &mut Gui, name: &String| {
        Label::builder(name).build(gui).into()
    })
    .items((0..50).map(|index| format!("Item {index}")))
    .min_width(20)
    .min_height(20)
    .build(gui, |_, _| {});
    let preview = Gui::column().build(gui);
    let moved = Rc::new(RefCell::new(Vec::new()));
    let builder = Splitter::builder("Preview", list, preview)
        .sized_pane(SplitPane::Second)
        .pane_width(220)
        .pane_height(150);
    let splitter = {
        let moved = moved.clone();
        (modify(builder).on_moved(move |_, size| moved.borrow_mut().push(size))).build(gui)
    };
    gui.set_root(splitter);
    (splitter, list, preview, moved)
}

#[test]
fn an_automatic_splitter_follows_its_shape() {
    let mut gui = test_gui();
    let (splitter, _, preview, moved) = preview_gui(&mut gui, |builder| builder.direction(SplitDirection::Automatic));
    let size = |gui: &Gui| gui.get_area(preview).unwrap().border_rect().size;
    // One layout is enough, however often the shape changes. A square is side by side.
    for _ in 0..2 {
        resize(&mut gui, 600, 400);
        assert_eq!((splitter.is_stacked(&gui), size(&gui).width), (false, 220));
        resize(&mut gui, 400, 600);
        assert_eq!((splitter.is_stacked(&gui), size(&gui).height), (true, 150));
        assert_eq!(size(&gui).width, length(&gui, splitter, false));
    }
    resize(&mut gui, 500, 500);
    assert!(!splitter.is_stacked(&gui));
    // Each direction keeps its own size, and the handler says which one the user changed.
    let grip = gui.children(splitter)[1];
    gui.set_focus(grip);
    send(&mut gui, tap(Key::ArrowLeft));
    resize(&mut gui, 400, 600);
    send(&mut gui, tap(Key::ArrowDown));
    let step = Splitter::KEY_STEP;
    assert_eq!(
        *moved.borrow(),
        [PaneSize::Width(220 + step), PaneSize::Height(150 - step)]
    );
    assert_eq!(splitter.pane_width(&gui), Some(220 + step));
    // It turns only once a drag ends.
    gui.layout();
    let center = line(&gui, splitter).center();
    send(&mut gui, InputEvent::MouseMotion(center));
    send(&mut gui, press());
    resize(&mut gui, 600, 400);
    assert!(splitter.is_stacked(&gui));
    send(&mut gui, release());
    gui.layout();
    assert!(!splitter.is_stacked(&gui));
}

#[test]
fn turning_leaves_a_list_where_it_was() {
    let mut gui = test_gui();
    let (splitter, list, _, _) = preview_gui(&mut gui, |builder| builder.direction(SplitDirection::Automatic));
    resize(&mut gui, 400, 600);
    list.reveal_item(&mut gui, 5);
    gui.layout();
    // Stacked in the new height, the list would be too short to show the item without scrolling.
    resize(&mut gui, 600, 350);
    assert!(!splitter.is_stacked(&gui));
    let top = gui.get_widget(list).unwrap().row(0);
    assert!(gui.reveal_anchor(top).unwrap().1.min_y() >= 0);
}

#[test]
fn a_hidden_pane_leaves_the_whole_splitter_to_the_other() {
    let mut gui = test_gui();
    let (splitter, list, preview, _) = preview_gui(&mut gui, |builder| builder.pane_shown(false));
    let button = Button::builder("Open").build(&mut gui, |_| {});
    gui.add_child(preview, button);
    resize(&mut gui, 600, 400);
    let width = |gui: &Gui, node: NodeId| gui.get_area(node).unwrap().border_rect().width();
    let whole = width(&gui, splitter.into());
    assert_eq!(width(&gui, list.into()), whole);
    // Nothing is left of the divider to grab or to focus.
    send(&mut gui, motion(600 - 220, 200));
    assert_eq!(gui.cursor(), CursorIcon::default());
    for _ in 0..3 {
        send(&mut gui, tap(Key::Tab));
        assert_eq!(gui.focused(), gui.focusable_in(list.into()).first().copied());
    }
    // It comes back at its size, and hiding it again takes the focus out of it.
    splitter.set_pane_shown(&mut gui, true);
    gui.layout();
    assert_eq!(width(&gui, preview), 220);
    for focused in [NodeId::from(button), gui.children(splitter)[1]] {
        gui.set_focus(focused);
        assert_eq!(gui.focused(), Some(focused));
        splitter.set_pane_shown(&mut gui, false);
        assert_eq!(gui.focused(), gui.focusable_in(list.into()).first().copied());
        gui.layout();
        splitter.set_pane_shown(&mut gui, true);
        gui.layout();
    }
}

#[test]
fn the_other_pane_keeps_its_minimum_size() {
    let mut gui = test_gui();
    let (splitter, list, preview, _) = preview_gui(&mut gui, |builder| builder);
    let width = |gui: &Gui, node: NodeId| gui.get_area(node).unwrap().border_rect().width();
    resize(&mut gui, 600, 400);
    let least = gui.min_size(list).width;
    let line_width = metric(&gui, MetricRole::SEPARATOR_WIDTH);
    // The pane gives way where there is no room for it, and has its size again where there is.
    resize(&mut gui, 200, 400);
    let space = length(&gui, splitter, false) - line_width;
    assert_eq!(gui.get_area(preview).unwrap().border_rect().width(), space - least);
    assert_eq!(splitter.pane_width(&gui), Some(220));
    // The divider moves from where it is, and stops there.
    let grip = gui.children(splitter)[1];
    gui.set_focus(grip);
    send(&mut gui, tap(Key::ArrowRight));
    assert_eq!(splitter.pane_width(&gui), Some(space - least - Splitter::KEY_STEP));
    send(&mut gui, tap(Key::Home));
    assert_eq!(splitter.pane_width(&gui), Some(space - least));
    splitter.set_pane_width(&mut gui, 220);
    resize(&mut gui, 600, 400);
    assert_eq!(width(&gui, preview), 220);
}

#[test]
fn a_pane_that_opens_leaves_the_clicked_row_in_place() {
    for (direction, lines) in [
        (SplitDirection::Stacked, 0.0),
        (SplitDirection::Stacked, 5.0),
        (SplitDirection::Stacked, 500.0),
        (SplitDirection::SideBySide, 500.0),
    ] {
        let mut gui = test_gui();
        let (splitter, list, _, _) = preview_gui(&mut gui, |builder| builder.direction(direction).pane_shown(false));
        resize(&mut gui, 400, 400);
        send(&mut gui, motion(100, 100));
        send(&mut gui, wheel_down(lines));
        gui.layout();
        send(&mut gui, press());
        send(&mut gui, release());
        let clicked = list.selected_index(&gui).unwrap();
        let top = |gui: &Gui| {
            let row = gui.get_widget(list).unwrap().row(clicked);
            gui.reveal_anchor(row).unwrap().1.min_y()
        };
        let before = top(&gui);
        for shown in [true, false] {
            splitter.set_pane_shown(&mut gui, shown);
            gui.layout();
            assert_eq!(top(&gui), before, "{direction:?}, scrolled by {lines}");
        }
    }
}
