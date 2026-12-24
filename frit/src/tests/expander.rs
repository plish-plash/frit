//! Expanders: showing and hiding the content, from the pointer, the keyboard, a drag and assistive technology, and how
//! they are framed.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use super::*;
use crate::accessibility::{
    access_id,
    accesskit::{Action, ActionRequest, Role, TreeId},
};

type Toggles = Rc<RefCell<Vec<bool>>>;

/// An expander titled "Output" with a button in it and one in its heading, as wide as the GUI, and what its handler
/// got.
fn expander_gui(gui: &mut Gui) -> (WidgetId<Expander>, WidgetId<Button>, WidgetId<Button>, Toggles) {
    let toggles = Toggles::default();
    let log = toggles.clone();
    let inside = Button::builder("Inside").build(gui, |_| {});
    let stop = Button::builder("Stop").build(gui, |_| {});
    let expander = Expander::builder("Output")
        .status(stop)
        .child(inside)
        .build(gui, move |_, expanded| log.borrow_mut().push(expanded));
    let root = Gui::column().child(expander).build(gui);
    gui.set_root(root);
    gui.layout();
    (expander, inside, stop, toggles)
}
fn heading(gui: &Gui, expander: WidgetId<Expander>) -> NodeId {
    gui.get_widget(expander).unwrap().heading_and_content().0
}

#[test]
fn a_click_anywhere_in_the_heading_toggles() {
    let mut gui = padded_gui();
    let (expander, inside, stop, toggles) = expander_gui(&mut gui);
    let collapsed = gui.area(expander).unwrap().border_rect();
    assert!(!expander.is_expanded(&gui));
    let heading = heading(&gui, expander);
    click(&mut gui, heading);
    gui.layout();
    assert!(expander.is_expanded(&gui));
    assert_eq!(gui.focused(), Some(heading));
    // The heading stays where it is, and the content is below it.
    let expanded = gui.area(expander).unwrap().border_rect();
    assert_eq!(expanded.origin, collapsed.origin);
    assert!(expanded.height() > collapsed.height());
    assert!(gui.area(inside).unwrap().border_rect().min_y() >= collapsed.max_y());
    // The corner of the row, outside the heading's own node.
    let corner = PhysicalPoint::new(collapsed.max_x() - 3, collapsed.min_y() + 3);
    assert!(!gui.area(heading).unwrap().border_rect().contains(corner));
    for event in [InputEvent::MouseMotion(corner), press(), release()] {
        send(&mut gui, event);
    }
    assert!(!expander.is_expanded(&gui));
    // The button in the row uses its own clicks.
    click(&mut gui, stop);
    assert_eq!(*toggles.borrow(), [true, false]);
}

#[test]
fn the_keyboard_toggles_and_the_focus_stays_in_view() {
    let mut gui = padded_gui();
    let (expander, inside, stop, toggles) = expander_gui(&mut gui);
    let heading = heading(&gui, expander);
    // What is hidden isn't a stop for Tab.
    for next in [heading, stop.into(), heading] {
        send(&mut gui, tap(Key::Tab));
        assert_eq!(gui.focused(), Some(next));
    }
    send(&mut gui, tap(Key::Enter));
    assert!(expander.is_expanded(&gui));
    assert!(gui.is_focus_visible());
    send(&mut gui, tap(Key::Tab));
    send(&mut gui, tap(Key::Tab));
    assert_eq!(gui.focused(), Some(inside.into()));
    // The app hides what has the focus.
    expander.set_expanded(&mut gui, false);
    gui.layout();
    assert_eq!(gui.focused(), Some(heading));
    assert!(gui.is_focus_visible());
    send(&mut gui, tap(Key::Space));
    send(&mut gui, key_up(Key::Space));
    assert!(expander.is_expanded(&gui));
    assert_eq!(*toggles.borrow(), [true, true]);
}

#[test]
fn it_follows_the_state_and_setters_do_nothing_for_the_same() {
    let mut gui = padded_gui();
    let (expander, ..) = expander_gui(&mut gui);
    expander.follow(&mut gui, |shown: &Cell<bool>| shown.get());
    let state = Cell::new(true);
    gui.state_changed();
    EventExecutor::new().execute(&mut gui, &mut { state });
    assert!(expander.is_expanded(&gui));
    draw(&mut gui);
    expander.set_expanded(&mut gui, true);
    expander.set_title(&mut gui, "Output");
    assert!(!gui.needs_redraw() && !gui.needs_layout());
    expander.set_title(&mut gui, "Result");
    assert_eq!(expander.title(&gui), "Result");
    assert_eq!(gui.name(heading(&gui, expander)), Some("Result"));
}

#[test]
fn expanders_one_below_the_other_share_a_line() {
    let mut gui = padded_gui();
    let mut expander = |title| Expander::builder(title).build(&mut gui, |_, _| {});
    let (first, second) = (expander("One"), expander("Two"));
    let label = Label::builder("Before").build(&mut gui);
    let root = Gui::column()
        .gap(MetricRole::SPACING_RELATED)
        .child(label)
        .child(first)
        .child(second)
        .build(&mut gui);
    gui.set_root(root);
    gui.layout();
    let rect = |id: WidgetId<Expander>| gui.area(id).unwrap().border_rect();
    assert_eq!(rect(second).min_y(), rect(first).max_y());
    assert!(open_sides(&gui, second).top);
    assert!(!open_sides(&gui, first).bottom);
}

#[test]
fn a_long_title_is_shortened_before_the_status() {
    let mut gui = padded_gui();
    let status = Label::builder("Done").build(&mut gui);
    let expander = Expander::builder(&"A long title ".repeat(30))
        .status(status)
        .build(&mut gui, |_, _| {});
    let root = Gui::column().child(expander).build(&mut gui);
    gui.set_root(root);
    gui.layout();
    let frame = gui.area(expander).unwrap().border_rect();
    let status = gui.area(status).unwrap().border_rect();
    let padding = metric(&gui, MetricRole::PANEL_PADDING);
    assert!(frame.max_x() <= 800);
    assert_eq!(status.max_x(), frame.max_x() - padding);
    assert!(status.width() > 0);

    // So is one with code in it.
    let command = "cargo test ".repeat(30);
    expander.set_rich_title(
        &mut gui,
        [("Ran ", SpanStyle::default()), (&command, SpanStyle::code())],
    );
    gui.layout();
    assert_eq!(gui.area(expander).unwrap().border_rect(), frame);
    assert_eq!(expander.title(&gui), format!("Ran {command}"));
}

#[test]
fn assistive_technology_sees_a_button_that_expands() {
    let mut gui = padded_gui();
    let (expander, _, _, toggles) = expander_gui(&mut gui);
    let heading = heading(&gui, expander);
    let perform = |gui: &mut Gui, action| {
        let request = ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: access_id(heading),
            data: None,
        };
        gui.handle_accessibility_action(&request).execute(gui, &mut ());
        let update = gui.accessibility_tree();
        let (_, node) = (update.nodes.into_iter())
            .find(|(id, _)| *id == access_id(heading))
            .unwrap();
        assert_eq!((node.role(), node.label()), (Role::Button, Some("Output")));
        node.is_expanded()
    };
    assert_eq!(perform(&mut gui, Action::Expand), Some(true));
    assert_eq!(perform(&mut gui, Action::Expand), Some(true));
    assert_eq!(perform(&mut gui, Action::Click), Some(false));
    assert_eq!(perform(&mut gui, Action::Collapse), Some(false));
    assert_eq!(*toggles.borrow(), [true, false]);
}

#[test]
fn a_drag_held_over_the_heading_expands_it() {
    let mut gui = padded_gui();
    let (expander, ..) = expander_gui(&mut gui);
    let heading = heading(&gui, expander);
    let center = gui.area(heading).unwrap().border_rect().center();
    // Held over it again, once it is expanded, it does nothing.
    for _ in 0..2 {
        gui.drag_enter([DragKind::Text]);
        gui.drag_motion(center);
        if let Some(due) = gui.next_timer() {
            gui.handle_timers(due).execute(&mut gui, &mut ());
            gui.layout();
        }
        assert!(expander.is_expanded(&gui));
        gui.drag_leave();
    }
}

#[test]
fn a_title_can_have_code_in_it() {
    let mut gui = padded_gui();
    let (expander, ..) = expander_gui(&mut gui);
    let heading = heading(&gui, expander);
    let (read, code) = (SpanStyle::default(), SpanStyle::code());
    let spans = [("Read ", read), ("src/main.rs", code)];
    expander.set_rich_title(&mut gui, spans);
    assert!(gui.needs_layout());
    assert_eq!(expander.title(&gui), "Read src/main.rs");
    assert_eq!(gui.name(heading), Some("Read src/main.rs"));
    draw(&mut gui);
    // The same spans change nothing, and the same text in other ones does.
    expander.set_rich_title(&mut gui, spans);
    assert!(!gui.needs_layout() && !gui.needs_redraw());
    expander.set_rich_title(&mut gui, [("Read src/main.rs", code)]);
    assert!(gui.needs_layout());
    draw(&mut gui);
    // A plain title takes the styles away.
    expander.set_title(&mut gui, "Read src/main.rs");
    assert!(gui.needs_layout());
    expander.set_title(&mut gui, "Output");
    expander.set_rich_title(&mut gui, []);
    assert_eq!(expander.title(&gui), "");
}
