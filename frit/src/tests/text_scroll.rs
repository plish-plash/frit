//! Multi-line text fields with less space than their text: how high they are, their scrollbar, and what scrolls them.

use std::time::Duration;

use web_time::Instant;

use super::*;

const SIZE: PhysicalSize = PhysicalSize::new(300, 200);

/// Lines from 0 to `count`.
fn lines(count: usize) -> String {
    (0..count).map(|line| line.to_string()).collect::<Vec<_>>().join("\n")
}
/// A field that fills a window of [`SIZE`], showing `text`.
fn editor(gui: &mut Gui, text: &str) -> WidgetId<TextField> {
    let field = TextField::builder("Notes")
        .multi_line(2)
        .text(text)
        .grow()
        .build(gui, |_, _| {});
    show(gui, Gui::column().child(field));
    field
}
fn show(gui: &mut Gui, root: LayoutBuilder) {
    let root = root.build(gui);
    gui.set_root(root);
    gui.set_root_area(PhysicalRect::from_size(SIZE));
    gui.layout();
}
/// The scrollbar's border box, if it is shown.
fn scrollbar(gui: &Gui, field: WidgetId<TextField>) -> Option<PhysicalRect> {
    let area = gui.area(gui.children(field)[0]).unwrap();
    (!area.hidden).then(|| area.border_rect())
}
/// How far the text is scrolled.
fn scrolled(gui: &Gui, field: WidgetId<TextField>) -> i32 {
    let area = gui.area(field).unwrap();
    let content = gui.get_widget(field).unwrap().scrolled_content(area);
    content.map_or(0, |content| area.content_rect.min_y() - content.min_y())
}
/// Whether the line of the caret is in view, all of it.
fn caret_in_view(gui: &Gui, field: WidgetId<TextField>) -> bool {
    let area = gui.area(field).unwrap();
    let caret = gui.get_widget(field).unwrap().text_input_area(area).unwrap();
    area.content_rect.contains_rect(&caret)
}
fn height(gui: &Gui, node: impl Into<NodeId>) -> i32 {
    gui.area(node).unwrap().border_rect().height()
}
fn type_text(gui: &mut Gui, text: &str) {
    send(gui, InputEvent::Text(text.to_string()));
    gui.layout();
}

#[test]
fn a_field_that_fits_has_no_scrollbar() {
    let mut gui = test_gui();
    let field = editor(&mut gui, &lines(3));
    assert_eq!(height(&gui, field), SIZE.height);
    assert_eq!(scrollbar(&gui, field), None);
    // The wheel is left for what is around it, and so are the keys that scroll.
    gui.set_focus(field);
    send(&mut gui, motion(20, 20));
    send(&mut gui, wheel_down(1.0));
    assert_eq!(scrolled(&gui, field), 0);
    let (_, unhandled) = send(&mut gui, tap(Key::PageDown));
    assert!(unhandled.is_some());

    // It gets one with its text, and loses it.
    field.set_text(&mut gui, &lines(50));
    gui.layout();
    assert!(scrollbar(&gui, field).is_some());
    field.set_text(&mut gui, "a");
    gui.layout();
    assert_eq!(scrollbar(&gui, field), None);
}

#[test]
fn the_scrollbar_is_along_the_edge_of_the_frame() {
    let mut gui = padded_gui();
    let field = editor(&mut gui, &lines(50));
    // The field fills the window, so its frame merges with the window's edges, and the scrollbar is at them.
    assert_eq!(gui.area(field).unwrap().border_rect(), PhysicalRect::from_size(SIZE));
    let bar = scrollbar(&gui, field).unwrap();
    assert_eq!((bar.min_y(), bar.max_x(), bar.max_y()), (0, SIZE.width, SIZE.height));

    // A long line wraps beside it.
    field.set_text(&mut gui, &"word ".repeat(500));
    gui.layout();
    gui.set_focus(field);
    send(&mut gui, key(Modifiers::COMMAND, Key::A));
    let area = gui.area(field).unwrap().content_rect;
    let selected = gui.get_widget(field).unwrap().highlights(area, true);
    let right = selected.iter().map(|(rect, _)| rect.max_x()).max().unwrap();
    assert!(
        right <= bar.min_x(),
        "{right} is under the scrollbar at {}",
        bar.min_x()
    );
}

#[test]
fn a_field_grows_as_far_as_there_is_space() {
    let mut gui = test_gui();
    let field = TextField::builder("Notes").multi_line(2).build(&mut gui, |_, _| {});
    let below = Label::builder("Below").build(&mut gui);
    show(&mut gui, Gui::column().child(field).child(below));
    let two_lines = height(&gui, field);
    field.set_text(&mut gui, &lines(4));
    gui.layout();
    let four_lines = height(&gui, field);
    assert!(two_lines < four_lines && scrollbar(&gui, field).is_none());
    // It leaves room for what is below it.
    field.set_text(&mut gui, &lines(50));
    gui.layout();
    assert!(scrollbar(&gui, field).is_some());
    let label = gui.area(below).unwrap();
    assert!(!label.hidden && label.border_rect().max_y() <= SIZE.height);
    assert!(height(&gui, field) > four_lines);

    // Up to a height of its own.
    let mut gui = test_gui();
    let field = TextField::builder("Notes")
        .multi_line(1)
        .max_height(10)
        .text(&lines(50))
        .build(&mut gui, |_, _| {});
    show(&mut gui, Gui::column().child(field));
    assert_eq!(gui.area(field).unwrap().content_rect.height(), 10 * gui.theme().grid());
    assert!(scrollbar(&gui, field).is_some());
}

#[test]
fn a_field_in_a_scroll_area_leaves_scrolling_to_it() {
    let mut gui = test_gui();
    let field = TextField::builder("Notes")
        .multi_line(2)
        .text(&lines(50))
        .build(&mut gui, |_, _| {});
    let area = ScrollArea::builder()
        .vertical_scroll()
        .child(field)
        .grow()
        .build(&mut gui);
    show(&mut gui, Gui::column().child(area));
    assert!(height(&gui, field) > SIZE.height);
    assert_eq!(scrollbar(&gui, field), None);
    send(&mut gui, motion(50, 50));
    send(&mut gui, wheel_down(1.0));
    assert!(area.scroll(&gui, Axis::Vertical) > 0.0);
}

#[test]
fn the_caret_stays_in_view() {
    let mut gui = test_gui();
    let field = editor(&mut gui, &lines(50));
    // The text starts at its start, though the caret is at its end, until the user goes there.
    assert_eq!(scrolled(&gui, field), 0);
    assert!(!caret_in_view(&gui, field));
    gui.set_focus(field);
    gui.layout();
    assert!(caret_in_view(&gui, field));
    let end = scrolled(&gui, field);
    assert!(end > 0);

    for _ in 0..3 {
        send(&mut gui, tap(Key::Enter));
        gui.layout();
        assert!(caret_in_view(&gui, field));
    }
    assert!(scrolled(&gui, field) > end);
    send(&mut gui, key(Modifiers::COMMAND, Key::Home));
    assert_eq!(scrolled(&gui, field), 0);

    // Text pasted, undone and set by the app.
    gui.clipboard().set_text(&lines(30));
    send(&mut gui, key(Modifiers::COMMAND, Key::V));
    gui.layout();
    assert!(caret_in_view(&gui, field) && scrolled(&gui, field) > 0);
    send(&mut gui, key(Modifiers::COMMAND, Key::Z));
    gui.layout();
    assert!(caret_in_view(&gui, field));
    assert_eq!(scrolled(&gui, field), 0);
    field.set_selection(&mut gui, 60..60);
    assert!(caret_in_view(&gui, field) && scrolled(&gui, field) > 0);
    field.set_text(&mut gui, &lines(80));
    gui.layout();
    assert!(caret_in_view(&gui, field));
    // Without the focus, it is another text, shown from its start.
    gui.clear_focus();
    field.set_text(&mut gui, &lines(70));
    gui.layout();
    assert_eq!(scrolled(&gui, field), 0);
}

#[test]
fn scrolling_away_from_the_caret() {
    let mut gui = test_gui();
    let field = editor(&mut gui, &lines(50));
    gui.set_focus(field);
    send(&mut gui, key(Modifiers::COMMAND, Key::Home));
    send(&mut gui, motion(50, 50));
    send(&mut gui, wheel_down(2.0));
    let offset = scrolled(&gui, field);
    assert_eq!(offset, 2 * ScrollArea::LINE_HEIGHT as i32);
    assert!(!caret_in_view(&gui, field));
    // Laying out again leaves it there, also with less space.
    gui.set_root_area(PhysicalRect::from_size(PhysicalSize::new(300, 150)));
    gui.layout();
    assert_eq!(scrolled(&gui, field), offset);
    // The next thing typed is seen.
    type_text(&mut gui, "a");
    assert!(caret_in_view(&gui, field));

    // Dragging the scrollbar scrolls, and leaves the caret and the focus.
    let before = gui.get_widget(field).unwrap().text_input_area(gui.area(field).unwrap());
    let bar = scrollbar(&gui, field).unwrap();
    send(&mut gui, motion(bar.center().x, bar.min_y() + 5));
    assert_eq!(gui.cursor(), CursorIcon::Default);
    send(&mut gui, press());
    send(&mut gui, motion(bar.center().x, bar.max_y()));
    send(&mut gui, release());
    let end = scrolled(&gui, field);
    assert!(end > offset);
    let after = gui.get_widget(field).unwrap().text_input_area(gui.area(field).unwrap());
    assert_eq!(before.unwrap().min_y() - end, after.unwrap().min_y());
    assert_eq!(gui.focused(), Some(field.into()));
}

#[test]
fn pages() {
    let mut gui = test_gui();
    let field = editor(&mut gui, &lines(50));
    gui.set_focus(field);
    send(&mut gui, key(Modifiers::COMMAND, Key::Home));
    send(&mut gui, tap(Key::PageDown));
    let page = scrolled(&gui, field);
    assert!((SIZE.height / 2..SIZE.height).contains(&page), "{page}");
    assert!(caret_in_view(&gui, field));
    // The caret moved as far, so typing goes there.
    type_text(&mut gui, "x");
    assert!(field.text(&gui).lines().position(|line| line.contains('x')).unwrap() > 5);
    send(&mut gui, tap(Key::PageUp));
    assert_eq!(scrolled(&gui, field), 0);
    for _ in 0..10 {
        send(&mut gui, key(Modifiers::SHIFT, Key::PageDown));
    }
    send(&mut gui, key(Modifiers::COMMAND, Key::C));
    let copied = gui.clipboard().text().unwrap();
    // To the last line, at the same place along it.
    assert!(copied.lines().count() > 45 && copied.ends_with("\n48\n4"), "{copied:?}");
}

#[test]
fn a_selection_held_past_the_edge_goes_on() {
    let mut gui = test_gui();
    let field = editor(&mut gui, &lines(50));
    let run = |gui: &mut Gui| {
        gui.handle_timers(Instant::now() + Duration::from_secs(1))
            .execute(gui, &mut ());
        gui.layout();
    };
    send(&mut gui, motion(20, 50));
    send(&mut gui, press());
    send(&mut gui, motion(20, SIZE.height + 10));
    let mut last = scrolled(&gui, field);
    for _ in 0..3 {
        run(&mut gui);
        assert!(scrolled(&gui, field) > last);
        last = scrolled(&gui, field);
    }
    // Back inside, it stops, and so it does once it is released.
    send(&mut gui, motion(20, 50));
    let inside = scrolled(&gui, field);
    run(&mut gui);
    assert_eq!(scrolled(&gui, field), inside);
    send(&mut gui, motion(20, SIZE.height + 10));
    send(&mut gui, release());
    let released = scrolled(&gui, field);
    run(&mut gui);
    assert_eq!(scrolled(&gui, field), released);
}

#[test]
fn text_dragged_to_the_edge_scrolls_the_field() {
    let mut gui = test_gui();
    let field = editor(&mut gui, &lines(50));
    gui.drag_enter([DragKind::Text]);
    gui.drag_motion(PhysicalPoint::new(50, 100));
    let mut now = Instant::now();
    let mut wait = |gui: &mut Gui| {
        for _ in 0..60 {
            now += Duration::from_millis(16);
            gui.handle_timers(now).execute(gui, &mut ());
            gui.layout();
        }
    };
    wait(&mut gui);
    assert_eq!(scrolled(&gui, field), 0);
    gui.drag_motion(PhysicalPoint::new(50, SIZE.height - 4));
    wait(&mut gui);
    assert!(scrolled(&gui, field) > 0);
}

#[test]
fn an_edit_lays_the_text_out_once() {
    // With and without a scrollbar.
    for count in [3, 50] {
        let mut gui = test_gui();
        let field = editor(&mut gui, &lines(count));
        gui.set_focus(field);
        let generation = |gui: &Gui| gui.get_widget(field).unwrap().editor.generation();
        let before = generation(&gui);
        send(&mut gui, InputEvent::Text("a".to_string()));
        let edited = generation(&gui);
        assert!(edited != before);
        assert!(gui.needs_layout());
        gui.layout();
        assert!(generation(&gui) == edited, "{count} lines were laid out again");
        // A new width does lay it out again.
        gui.set_root_area(PhysicalRect::from_size(PhysicalSize::new(200, 200)));
        gui.layout();
        assert!(generation(&gui) != edited);
    }
}
