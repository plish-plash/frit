//! Documents: selecting text across paragraphs with the pointer, the keyboard and assistive technology, and copying it.

use super::*;
use crate::accessibility::{
    access_id,
    accesskit::{
        Action, ActionData, ActionRequest, Node as AccessNode, NodeId as AccessId, Role, TextSelection, TreeId,
    },
};

type Text = WidgetId<Paragraph<&'static str>>;

fn text(gui: &mut Gui, text: &str) -> Text {
    Paragraph::builder([Span::from(text)]).build(gui, |_, _| {})
}
/// A document of `children`, 10 pixels apart, in a column.
fn document(gui: &mut Gui, children: &[NodeId]) -> WidgetId<Document> {
    let document = Document::builder("Page")
        .gap(MetricRole::SPACING_RELATED)
        .children(children.iter().copied())
        .build(gui);
    column_gui(gui, &[document.into()]);
    document
}
/// "One two" above "three four" above "five".
fn page() -> (Gui, WidgetId<Document>, [Text; 3]) {
    let mut gui = test_gui();
    let texts = ["One two", "three four", "five"].map(|content| text(&mut gui, content));
    let document = document(&mut gui, &texts.map(NodeId::from));
    (gui, document, texts)
}
/// Where the character at `index` of `node`'s text starts, halfway down its line, in the root's coordinates.
fn at(gui: &Gui, node: impl Into<NodeId>, index: usize) -> PhysicalPoint {
    let node = node.into();
    let text = gui.selectable_text(node).unwrap().shared();
    let layout = text.text();
    let cursor = parley::Cursor::from_byte_index(layout.parley(), index, parley::Affinity::Downstream);
    drop(layout);
    let rect = text.caret_rect(cursor);
    PhysicalPoint::new(rect.min_x() + 1, rect.center().y) + gui.scroll_offset(node, gui.root()).unwrap()
}
fn drag(gui: &mut Gui, from: PhysicalPoint, to: PhysicalPoint) {
    send(gui, InputEvent::MouseMotion(from));
    send(gui, press());
    send(gui, InputEvent::MouseMotion(to));
}
fn drop_at(gui: &mut Gui, from: PhysicalPoint, to: PhysicalPoint) {
    drag(gui, from, to);
    send(gui, release());
}
fn shift(key: Key) -> Event {
    self::key(Modifiers::SHIFT, key)
}
fn command(key: Key) -> Event {
    self::key(Modifiers::COMMAND, key)
}

#[test]
fn a_drag_selects_across_paragraphs() {
    let (mut gui, document, [one, _, five]) = page();
    assert_eq!(document.selected_text(&gui), None);
    let (from, to) = (at(&gui, one, 4), at(&gui, five, 2));
    drag(&mut gui, from, to);
    assert_eq!(gui.cursor(), CursorIcon::Text);
    assert_eq!(document.selected_text(&gui).as_deref(), Some("two\nthree four\nfi"));
    // It becomes the primary selection once it is made.
    assert_eq!(gui.clipboard().primary_text(), None);
    send(&mut gui, release());
    assert_eq!(gui.clipboard().primary_text().as_deref(), Some("two\nthree four\nfi"));
    assert_eq!(gui.focused(), Some(document.into()));
    assert_eq!(gui.focus_indicator(), None);
    // Moving the pointer afterwards changes nothing.
    send(&mut gui, InputEvent::MouseMotion(from));
    assert_eq!(document.selected_text(&gui).as_deref(), Some("two\nthree four\nfi"));

    // Backwards is the same.
    drop_at(&mut gui, to, from);
    assert_eq!(document.selected_text(&gui).as_deref(), Some("two\nthree four\nfi"));
    // A click selects nothing.
    drop_at(&mut gui, from, from);
    assert_eq!(document.selected_text(&gui), None);
}

#[test]
fn clicks_select_words_and_lines() {
    let (mut gui, document, [one, three, _]) = page();
    let point = at(&gui, one, 5);
    send(&mut gui, InputEvent::MouseMotion(point));
    for expected in [None, Some("two"), Some("One two")] {
        send(&mut gui, press());
        send(&mut gui, release());
        assert_eq!(document.selected_text(&gui).as_deref(), expected);
    }
    // A drag from a double click goes on by words, and keeps the first.
    gui.set_double_click_time(std::time::Duration::from_secs(60));
    let word = at(&gui, three, 7);
    send(&mut gui, InputEvent::MouseMotion(word));
    send(&mut gui, press());
    send(&mut gui, release());
    let two = at(&gui, one, 5);
    drag(&mut gui, word, two);
    assert_eq!(document.selected_text(&gui).as_deref(), Some("two\nthree four"));
    let point = at(&gui, three, 1);
    send(&mut gui, InputEvent::MouseMotion(point));
    assert_eq!(document.selected_text(&gui).as_deref(), Some("three four"));
}

#[test]
fn shift_and_a_click_extend_the_selection() {
    let (mut gui, document, [one, three, _]) = page();
    let (from, to) = (at(&gui, one, 4), at(&gui, three, 5));
    drop_at(&mut gui, from, from);
    send(&mut gui, InputEvent::ModifiersChanged(Modifiers::SHIFT));
    drop_at(&mut gui, to, to);
    assert_eq!(document.selected_text(&gui).as_deref(), Some("two\nthree"));
    // Past where it started, it is the other way.
    let start = at(&gui, one, 0);
    drop_at(&mut gui, start, start);
    assert_eq!(document.selected_text(&gui).as_deref(), Some("One "));
}

#[test]
fn the_keyboard_selects_and_copies() {
    let (mut gui, document, [one, ..]) = page();
    gui.set_focus(document);
    // Nothing to extend, so the keys do something else.
    assert!(send(&mut gui, shift(Key::ArrowLeft)).1.is_some());
    assert!(send(&mut gui, command(Key::C)).1.is_some());
    send(&mut gui, command(Key::A));
    assert_eq!(
        document.selected_text(&gui).as_deref(),
        Some("One two\nthree four\nfive")
    );
    send(&mut gui, shift(Key::ArrowLeft));
    send(&mut gui, shift(Key::Home));
    assert_eq!(document.selected_text(&gui).as_deref(), Some("One two\nthree four\n"));
    // Over the end of a paragraph.
    send(&mut gui, shift(Key::ArrowLeft));
    assert_eq!(document.selected_text(&gui).as_deref(), Some("One two\nthree four"));
    send(&mut gui, key(Modifiers::WORD.with(Modifiers::SHIFT), Key::ArrowLeft));
    assert_eq!(document.selected_text(&gui).as_deref(), Some("One two\nthree "));
    send(&mut gui, command(Key::C));
    assert_eq!(gui.clipboard().text().as_deref(), Some("One two\nthree "));
    // Without Shift, the arrow keys scroll.
    assert!(send(&mut gui, tap(Key::ArrowDown)).1.is_some());

    let start = at(&gui, one, 1);
    drop_at(&mut gui, start, start);
    send(&mut gui, shift(Key::ArrowDown));
    let below = document.selected_text(&gui).unwrap();
    assert!(below.starts_with("ne two\nt") && below.len() < 12, "{below:?}");
    // The column is kept over shorter lines, and the last line ends at its end.
    send(&mut gui, shift(Key::ArrowDown));
    send(&mut gui, shift(Key::ArrowDown));
    assert_eq!(
        document.selected_text(&gui).as_deref(),
        Some("ne two\nthree four\nfive")
    );
    let all = Modifiers::COMMAND.with(Modifiers::SHIFT);
    send(&mut gui, key(all, Key::Home));
    assert_eq!(document.selected_text(&gui).as_deref(), Some("O"));
    send(&mut gui, key(all, Key::End));
    assert_eq!(
        document.selected_text(&gui).as_deref(),
        Some("ne two\nthree four\nfive")
    );
}

#[test]
fn select_all_works_from_inside_the_document() {
    let mut gui = test_gui();
    let before = Paragraph::builder([Span::link("guide", "guide"), " and more".into()]).build(&mut gui, |_, _| {});
    let button = Button::builder("Reply").build(&mut gui, |_| {});
    let label = Label::builder("Yesterday").build(&mut gui);
    let after = text(&mut gui, "the end");
    let document = document(&mut gui, &[before.into(), button.into(), label.into(), after.into()]);
    // The document, its link and its button are stops for Tab, in that order.
    let link = gui.children(before)[0];
    let stops: Vec<_> = std::iter::repeat_with(|| {
        send(&mut gui, tap(Key::Tab));
        gui.focused().unwrap()
    })
    .take(3)
    .collect();
    assert_eq!(stops, [document.into(), link, button.into()]);
    send(&mut gui, command(Key::A));
    assert_eq!(gui.focused(), Some(document.into()));
    // Only paragraphs are selected.
    assert_eq!(document.selected_text(&gui).as_deref(), Some("guide and more\nthe end"));
}

#[test]
fn a_drag_from_a_link_selects() {
    let mut gui = test_gui();
    let opened = Rc::new(RefCell::new(0));
    let link = Paragraph::builder(["See ".into(), Span::link("the guide", "guide")]).build(&mut gui, {
        let opened = opened.clone();
        move |_, _| *opened.borrow_mut() += 1
    });
    let below = text(&mut gui, "below");
    let document = document(&mut gui, &[link.into(), below.into()]);
    let (from, to) = (at(&gui, link, 8), at(&gui, below, 2));
    drag(&mut gui, from, to);
    assert_eq!(document.selected_text(&gui).as_deref(), Some("guide\nbe"));
    assert_eq!(gui.cursor(), CursorIcon::Text);
    assert_eq!(gui.focused(), Some(document.into()));
    // It goes on, though the paragraph has the pointer.
    let point = at(&gui, link, 4);
    send(&mut gui, InputEvent::MouseMotion(point));
    assert_eq!(document.selected_text(&gui).as_deref(), Some("the "));
    send(&mut gui, release());
    assert_eq!(gui.clipboard().primary_text().as_deref(), Some("the "));
    send(&mut gui, InputEvent::MouseMotion(to));
    assert_eq!(document.selected_text(&gui).as_deref(), Some("the "));
    assert_eq!(*opened.borrow(), 0);
    // A click still opens it.
    drop_at(&mut gui, from, from);
    assert_eq!(*opened.borrow(), 1);
    assert_eq!(gui.cursor(), CursorIcon::Pointer);
}

#[test]
fn a_table_of_text_wraps_its_long_column() {
    let mut gui = test_gui();
    let long = "A sentence that is much too long to fit on one line beside a number.";
    let cells = ["1", long, "200", "Short"].map(|content| text(&mut gui, content));
    let grid = Gui::grid(Columns::Fitted {
        columns: 2,
        min_width: 0,
    })
    .gap(MetricRole::SPACING_RELATED)
    .max_width(200)
    .children(cells.map(NodeId::from))
    .build(&mut gui);
    let document = document(&mut gui, &[grid]);
    let rects = cells.map(|cell| gui.area(cell).unwrap().content_rect);
    let line = gui.theme().font(FontRole::BODY).unwrap().line_height as i32;
    // The numbers are on one line, and so in a column as wide as the longest.
    assert_eq!(rects[2].height(), line);
    let gap = metric(&gui, MetricRole::SPACING_RELATED);
    assert_eq!(rects[1].min_x(), rects[2].max_x() + gap);
    assert!(rects[1].height() > line);
    assert!(gui.area(grid).unwrap().content_rect.width() <= 200);
    assert_eq!(rects[3].min_y(), rects[1].max_y() + gap);
    gui.set_focus(document);
    send(&mut gui, command(Key::A));
    let copied = format!("1\t{long}\n200\tShort");
    assert_eq!(document.selected_text(&gui), Some(copied));
}

#[test]
fn cells_are_copied_with_tabs() {
    let mut gui = test_gui();
    let cells = ["a", "b", "c", "d"].map(|content| text(&mut gui, content));
    let grid = Gui::grid(Columns::Fixed(2))
        .gap(MetricRole::SPACING_RELATED)
        .children(cells.map(NodeId::from))
        .build(&mut gui);
    let (left, right) = (text(&mut gui, "left"), text(&mut gui, "right"));
    let panel = Gui::column().child(left).build(&mut gui);
    let row = Gui::row().child(panel).child(right).build(&mut gui);
    let hidden = text(&mut gui, "hidden");
    gui.set_visibility(hidden, Visibility::Collapsed);
    let document = document(&mut gui, &[grid, hidden.into(), row]);
    gui.set_focus(document);
    send(&mut gui, command(Key::A));
    assert_eq!(document.selected_text(&gui).as_deref(), Some("a\tb\nc\td\nleft\tright"));
    // Down goes to the cell below.
    let cell = at(&gui, cells[1], 0);
    drop_at(&mut gui, cell, cell);
    send(&mut gui, shift(Key::ArrowDown));
    assert_eq!(document.selected_text(&gui).as_deref(), Some("b\nc\t"));
}

#[test]
fn text_added_after_the_selection_leaves_it() {
    let (mut gui, document, [one, three, five]) = page();
    let (from, to) = (at(&gui, one, 4), at(&gui, three, 5));
    drop_at(&mut gui, from, to);
    let selected = Some("two\nthree");
    three.set_spans(&mut gui, ["three four and more".into()]);
    assert_eq!(document.selected_text(&gui).as_deref(), selected);
    // A style changes no text.
    one.set_spans(&mut gui, [Span::styled("One two", SpanStyle::italic())]);
    five.set_spans(&mut gui, ["six".into()]);
    assert_eq!(document.selected_text(&gui).as_deref(), selected);
    let commands = gui.context_menu(document).to_vec();
    assert!(commands[0].is_enabled(&gui));

    // Here the selection goes on after it.
    one.set_spans(&mut gui, ["One two and more".into()]);
    assert_eq!(document.selected_text(&gui), None);
    assert!(!commands[0].is_enabled(&gui));

    let (from, to) = (at(&gui, one, 4), at(&gui, three, 5));
    drop_at(&mut gui, from, to);
    three.set_spans(&mut gui, ["threat".into()]);
    assert_eq!(document.selected_text(&gui), None);

    send(&mut gui, command(Key::A));
    gui.delete(three);
    assert_eq!(document.selected_text(&gui), None);
    // Nor is there anything to extend.
    assert!(send(&mut gui, shift(Key::ArrowLeft)).1.is_some());
}

#[test]
fn the_context_menu_copies() {
    let (mut gui, document, [one, three, _]) = page();
    let secondary = |pressed| {
        InputEvent::MouseButton(Mouse {
            button: PointerButton::Secondary,
            pressed,
        })
    };
    let (from, to) = (at(&gui, one, 0), at(&gui, one, 3));
    drop_at(&mut gui, from, to);
    // In the selection, it is what the menu copies.
    let point = at(&gui, one, 1);
    send(&mut gui, InputEvent::MouseMotion(point));
    send(&mut gui, secondary(true));
    send(&mut gui, secondary(false));
    assert_eq!(gui.popups.len(), 1);
    // The selection still shows, though the menu has the focus.
    assert_ne!(gui.focused(), Some(document.into()));
    assert_eq!(gui.returns_focus(), [document.into()]);
    send(&mut gui, tap(Key::Enter));
    assert_eq!(gui.clipboard().text().as_deref(), Some("One"));
    assert_eq!(gui.popups.len(), 0);
    assert_eq!(gui.focused(), Some(document.into()));
    assert_eq!(gui.returns_focus(), []);

    // Elsewhere, it is given up.
    let point = at(&gui, three, 1);
    send(&mut gui, InputEvent::MouseMotion(point));
    send(&mut gui, secondary(true));
    assert_eq!(document.selected_text(&gui), None);
    assert!(!gui.context_menu(document)[0].is_enabled(&gui));
}

/// Eighty lines in a scroll area 200 pixels high.
fn long_page() -> (Gui, WidgetId<Document>, Vec<NodeId>) {
    let mut gui = test_gui();
    let lines: Vec<NodeId> = (0..80)
        .map(|line| text(&mut gui, &format!("line {line}")).into())
        .collect();
    let document = Document::builder("Log").children(lines.iter().copied()).build(&mut gui);
    let scroll = ScrollArea::builder()
        .vertical_scroll()
        .child(document)
        .max_height(200)
        .min_height(200)
        .build(&mut gui);
    column_gui(&mut gui, &[scroll.into()]);
    (gui, document, lines)
}
fn scrolled(gui: &Gui, document: WidgetId<Document>) -> i32 {
    -gui.scroll_offset(document, gui.root()).unwrap().y
}

#[test]
fn holding_the_pointer_past_the_edge_scrolls() {
    let (mut gui, document, lines) = long_page();
    let from = at(&gui, lines[2], 0);
    drag(&mut gui, from, from + PhysicalVector::new(0, 60));
    let tick = |gui: &mut Gui| {
        draw(gui);
        let due = gui.next_timer().expect("the pointer is held");
        gui.handle_timers(due).execute(gui, &mut ());
        draw(gui);
    };
    // Inside the view, holding it does nothing.
    tick(&mut gui);
    assert_eq!(scrolled(&gui, document), 0);
    send(&mut gui, InputEvent::MouseMotion(PhysicalPoint::new(from.x, 550)));
    let mut last = 0;
    for _ in 0..5 {
        tick(&mut gui);
        let now = scrolled(&gui, document);
        // Fast enough to get there, and slow enough to follow.
        assert!(now > last && now - last < 80, "from {last} to {now}");
        last = now;
    }
    // The last pixel of the view does too, since it may be the last one of the screen.
    send(&mut gui, InputEvent::MouseMotion(PhysicalPoint::new(from.x, 198)));
    tick(&mut gui);
    assert!(scrolled(&gui, document) > last);
    last = scrolled(&gui, document);
    let selected = document.selected_text(&gui).unwrap();
    assert!(selected.starts_with("line 2\nline 3"));
    assert!(selected.lines().count() > 10);
    send(&mut gui, release());
    draw(&mut gui);
    gui.handle_timers(web_time::Instant::now() + std::time::Duration::from_secs(1))
        .execute(&mut gui, &mut ());
    draw(&mut gui);
    assert_eq!(scrolled(&gui, document), last);

    // Keys show where they go, and the focus doesn't scroll away from what is read.
    send(&mut gui, key(Modifiers::COMMAND.with(Modifiers::SHIFT), Key::End));
    draw(&mut gui);
    assert!(scrolled(&gui, document) > 1000);
}

#[test]
fn focusing_a_long_document_does_not_scroll_it() {
    let (mut gui, document, lines) = long_page();
    gui.reveal(lines[40]);
    draw(&mut gui);
    let before = scrolled(&gui, document);
    assert!(before > 0);
    gui.set_focus_from_keyboard(document);
    draw(&mut gui);
    assert_eq!(scrolled(&gui, document), before);
}

#[test]
fn text_scrolled_inside_a_document_is_found_where_it_is_shown() {
    let mut gui = test_gui();
    let code = text(
        &mut gui,
        "a line of code that is a good deal wider than the space there is for it",
    );
    let scroll = ScrollArea::builder().horizontal_scroll().child(code).build(&mut gui);
    let below = text(&mut gui, "below");
    let document = Document::builder("Page")
        .child(scroll)
        .child(below)
        .max_width(150)
        .build(&mut gui);
    column_gui(&mut gui, &[document.into()]);
    let end = gui.selectable_text(code).unwrap().shared().lines()[0];
    gui.reveal_part(
        code,
        PhysicalRect::new(
            PhysicalPoint::new(end.max_x() - 1, end.min_y()),
            PhysicalSize::new(1, 1),
        ),
    );
    draw(&mut gui);
    assert!(gui.scroll_offset(code, document).unwrap().x < 0);
    let shown = gui.shown_rect(code, document).unwrap();
    assert!(shown.width() <= 150, "{shown:?}");
    let (from, to) = (at(&gui, code, 68), at(&gui, below, 2));
    drop_at(&mut gui, from, to);
    assert_eq!(document.selected_text(&gui).as_deref(), Some(" it\nbe"));
    assert_eq!(gui.focused(), Some(document.into()));
    // The cursor shows it, though the scroll area is over the document there.
    send(&mut gui, InputEvent::MouseMotion(from));
    assert_eq!(gui.cursor(), CursorIcon::Text);
}

#[test]
fn assistive_technology_selects() {
    let mut gui = test_gui();
    let first = Paragraph::builder(["See ".into(), Span::link("the guide", "guide"), " first".into()])
        .build(&mut gui, |_, _| {});
    let second = text(&mut gui, "second");
    let document = document(&mut gui, &[first.into(), second.into()]);
    let (from, to) = (at(&gui, first, 8), at(&gui, second, 3));
    drop_at(&mut gui, from, to);

    let update = gui.accessibility_tree();
    let find = |id: AccessId| -> &AccessNode { &update.nodes.iter().find(|(node, _)| *node == id).unwrap().1 };
    let node = find(access_id(document.into()));
    assert_eq!(node.role(), Role::Document);
    assert_eq!(node.label(), Some("Page"));
    // In the link, four characters in, and in the second paragraph.
    let TextSelection { anchor, focus } = *node.text_selection().unwrap();
    let guide = find(anchor.node);
    assert_eq!((guide.role(), guide.value()), (Role::TextRun, Some("the guide")));
    assert_eq!(anchor.character_index, 4);
    assert_eq!(find(focus.node).value(), Some("second\n"));
    assert_eq!(focus.character_index, 3);
    // The link is on a line with the text around it.
    let before = find(guide.previous_on_line().unwrap());
    assert_eq!(before.value(), Some("See "));
    let after = find(guide.next_on_line().unwrap());
    assert_eq!((after.value(), after.next_on_line()), (Some(" first\n"), None));
    let ends = [before, after].map(|node| node.bounds().unwrap());
    assert!(ends[0].x1 <= ends[1].x0);
    // Every node has a parent.
    let children: Vec<AccessId> = (update.nodes.iter())
        .flat_map(|(_, node)| node.children().to_vec())
        .collect();
    assert_eq!(children.len(), update.nodes.len() - 1);

    let mut start = anchor;
    start.character_index = 0;
    let request = ActionRequest {
        action: Action::SetTextSelection,
        target_tree: TreeId::ROOT,
        target_node: access_id(document.into()),
        data: Some(ActionData::SetTextSelection(TextSelection {
            anchor: focus,
            focus: start,
        })),
    };
    gui.handle_accessibility_action(&request).execute(&mut gui, &mut ());
    assert_eq!(document.selected_text(&gui).as_deref(), Some("the guide first\nsec"));

    // The selection isn't told of where its text is hidden.
    gui.set_visibility(second, Visibility::Hidden);
    draw(&mut gui);
    let update = gui.accessibility_tree();
    let (_, node) = (update.nodes.iter())
        .find(|(id, _)| *id == access_id(document.into()))
        .unwrap();
    assert_eq!(node.text_selection(), None);
}

#[test]
fn a_paragraph_outside_a_document_is_not_selected() {
    let mut gui = test_gui();
    let alone = text(&mut gui, "alone");
    column_gui(&mut gui, &[alone.into()]);
    let from = at(&gui, alone, 0);
    drag(&mut gui, from, from + PhysicalVector::new(50, 0));
    assert_eq!(gui.focused(), None);
    assert_eq!(gui.cursor(), CursorIcon::Default);
}

#[test]
fn a_dialog_s_message_can_be_copied() {
    let mut gui = test_gui();
    Dialog::message_builder("Couldn't Save", "The disk is full.").show(&mut gui, |_, _| {});
    draw(&mut gui);
    // OK has the focus, and the message is another stop.
    let ok = gui.focused().unwrap();
    assert!(gui.widget_id::<Button>(ok).is_some());
    send(&mut gui, tap(Key::Tab));
    let message = gui.widget_id::<Document>(gui.focused().unwrap()).unwrap();
    send(&mut gui, command(Key::A));
    send(&mut gui, command(Key::C));
    assert_eq!(gui.clipboard().text().as_deref(), Some("The disk is full."));
    assert_eq!(message.selected_text(&gui).as_deref(), Some("The disk is full."));
}
