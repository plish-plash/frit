//! Paragraphs: links in text, with the pointer, the keyboard and assistive technology.

use super::*;
use crate::accessibility::{
    access_id,
    accesskit::{Action, ActionRequest, Node as AccessNode, Role, TreeId},
};

type Opened = Rc<RefCell<Vec<&'static str>>>;

/// "See the guide or the examples of `frit`."
fn spans() -> Vec<Span<&'static str>> {
    vec![
        "See ".into(),
        Span::link("the guide", "guide"),
        " or ".into(),
        Span::rich_link(
            [("the examples of ", SpanStyle::default()), ("frit", SpanStyle::code())],
            "examples",
        ),
        ".".into(),
    ]
}
/// A paragraph of [`spans`], `width` wide at most, below a button, and the links that were opened.
fn paragraph_gui(width: i32) -> (Gui, WidgetId<Paragraph<&'static str>>, Opened) {
    let mut gui = test_gui();
    let opened = Opened::default();
    let button = Button::builder("Before").build(&mut gui, |_| {});
    let paragraph = Paragraph::builder(spans()).max_width(width).build(&mut gui, {
        let opened = opened.clone();
        move |_, target| opened.borrow_mut().push(target)
    });
    column_gui(&mut gui, &[button.into(), paragraph.into()]);
    (gui, paragraph, opened)
}
/// Where the link at `index` is.
fn rects(gui: &Gui, paragraph: WidgetId<Paragraph<&'static str>>, index: usize) -> Vec<PhysicalRect> {
    let link = gui.children(paragraph)[index];
    let node = &gui.nodes[link];
    let rects = node.widget.as_ref().unwrap().focus_rects(&node.area, gui.theme());
    // Without the space for the ring.
    let space = gui.theme().grid() / 2;
    rects.iter().map(|rect| rect.inflate(-space, 0)).collect()
}
fn move_to(gui: &mut Gui, point: PhysicalPoint) {
    send(gui, InputEvent::MouseMotion(point));
}

#[test]
fn a_click_opens_a_link() {
    let (mut gui, paragraph, opened) = paragraph_gui(600);
    let guide = rects(&gui, paragraph, 0)[0].center();
    move_to(&mut gui, guide);
    assert_eq!(gui.cursor(), CursorIcon::Pointer);
    send(&mut gui, press());
    assert!(opened.borrow().is_empty());
    send(&mut gui, release());
    assert_eq!(*opened.borrow(), ["guide"]);
    // It gets the focus, without the indicator.
    assert_eq!(gui.focused(), Some(gui.children(paragraph)[0]));
    assert_eq!(gui.focus_indicator(), None);

    // Every piece of a link opens it.
    let code = rects(&gui, paragraph, 1)[0];
    move_to(&mut gui, PhysicalPoint::new(code.max_x() - 2, code.center().y));
    send(&mut gui, press());
    send(&mut gui, release());
    assert_eq!(*opened.borrow(), ["guide", "examples"]);
}

#[test]
fn text_around_links_lets_the_pointer_through() {
    let (mut gui, paragraph, opened) = paragraph_gui(600);
    let start = gui.area(paragraph).unwrap().content_rect.origin + PhysicalVector::new(2, 5);
    move_to(&mut gui, start);
    assert_eq!(gui.cursor(), CursorIcon::Default);
    let (_, unhandled) = send(&mut gui, press());
    assert!(unhandled.is_some());
    send(&mut gui, release());
    assert!(opened.borrow().is_empty());
}

#[test]
fn a_drag_from_a_link_does_not_open_it() {
    let (mut gui, paragraph, opened) = paragraph_gui(600);
    let guide = rects(&gui, paragraph, 0)[0].center();
    let away = PhysicalVector::new(gui.drag_distance().ceil() as i32, 0);
    for end in [guide, guide + away] {
        move_to(&mut gui, guide);
        send(&mut gui, press());
        move_to(&mut gui, guide + away);
        move_to(&mut gui, end);
        send(&mut gui, release());
        assert!(opened.borrow().is_empty());
    }
    // A press beside a link that ends on it doesn't either.
    let before = PhysicalPoint::new(rects(&gui, paragraph, 0)[0].min_x() - 1, guide.y);
    move_to(&mut gui, before);
    send(&mut gui, press());
    move_to(&mut gui, before + PhysicalVector::new(2, 0));
    send(&mut gui, release());
    assert!(opened.borrow().is_empty());
}

#[test]
fn tab_stops_at_each_link_and_enter_opens_it() {
    let (mut gui, paragraph, opened) = paragraph_gui(600);
    let links = gui.children(paragraph).to_vec();
    send(&mut gui, tap(Key::Tab));
    for (link, target) in links.iter().zip(["guide", "examples"]) {
        send(&mut gui, tap(Key::Tab));
        assert_eq!(gui.focus_indicator(), Some(*link));
        send(&mut gui, tap(Key::Enter));
        assert_eq!(opened.borrow().last(), Some(&target));
    }
    assert_eq!(opened.borrow().len(), 2);
}

#[test]
fn disabled_links_do_nothing() {
    let (mut gui, paragraph, opened) = paragraph_gui(600);
    let guide = rects(&gui, paragraph, 0)[0].center();
    gui.set_enabled(paragraph, false);
    move_to(&mut gui, guide);
    send(&mut gui, press());
    send(&mut gui, release());
    assert!(opened.borrow().is_empty());
    assert!(!gui.is_focusable(gui.children(paragraph)[0]));
}

#[test]
fn a_wrapped_link_is_in_several_places() {
    let (gui, paragraph, _) = paragraph_gui(600);
    let whole = rects(&gui, paragraph, 1);
    assert_eq!(whole.len(), 1);
    // Narrow enough for one or two words in each line.
    let (mut gui, paragraph, opened) = paragraph_gui(whole[0].width() * 2 / 3);
    let pieces = rects(&gui, paragraph, 1);
    assert!(pieces.len() > 1, "{pieces:?}");
    let area = gui.area(paragraph).unwrap().content_rect;
    for (above, below) in pieces.iter().zip(&pieces[1..]) {
        assert!(below.min_y() >= above.max_y());
        assert_eq!(below.min_x(), area.min_x());
    }
    for piece in &pieces {
        assert!(area.contains_rect(piece));
        move_to(&mut gui, piece.center());
        send(&mut gui, press());
        send(&mut gui, release());
    }
    assert_eq!(opened.borrow().len(), pieces.len());
}

#[test]
fn replacing_the_text_keeps_the_focused_link() {
    let (mut gui, paragraph, opened) = paragraph_gui(600);
    let links = gui.children(paragraph).to_vec();
    gui.set_focus(links[1]);
    let mut longer = spans();
    longer.extend([" See ".into(), Span::link("the source", "source")]);
    paragraph.set_spans(&mut gui, longer);
    draw(&mut gui);
    assert_eq!(gui.children(paragraph)[..2], links);
    assert_eq!(gui.children(paragraph).len(), 3);
    assert_eq!(gui.focused(), Some(links[1]));
    assert!(paragraph.text(&gui).ends_with("frit. See the source"));

    // The same text only changes where its links lead, without a frame.
    let same = [Span::link("one", "first")];
    paragraph.set_spans(&mut gui, same.clone());
    draw(&mut gui);
    assert_eq!(gui.focused(), None);
    paragraph.set_spans(&mut gui, same);
    paragraph.set_spans(&mut gui, [Span::link("one", "second")]);
    assert!(!gui.needs_redraw() && !gui.needs_layout());
    gui.set_focus(gui.children(paragraph)[0]);
    send(&mut gui, tap(Key::Enter));
    assert_eq!(*opened.borrow(), ["second"]);
}

#[test]
fn a_paragraph_follows_the_state() {
    let mut gui = test_gui();
    let paragraph = Paragraph::builder([]).build(&mut gui, |_, _: usize| {});
    column_gui(&mut gui, &[paragraph.into()]);
    paragraph.follow(&mut gui, |count: &usize| {
        [
            Span::link(format!("{count} files"), *count),
            " were changed.".into(),
            // A link that couldn't be seen isn't one.
            Span::link("", 0),
        ]
    });
    EventExecutor::new().execute(&mut gui, &mut 3_usize);
    assert_eq!(paragraph.text(&gui), "3 files were changed.");
    assert_eq!(gui.children(paragraph).len(), 1);
}

#[test]
fn assistive_technology_reads_links_in_their_place() {
    let (mut gui, paragraph, opened) = paragraph_gui(600);
    let update = gui.accessibility_tree();
    let find = |id| {
        let found = update.nodes.iter().find(|(node, _)| *node == id);
        &found.unwrap().1
    };
    let node = find(access_id(paragraph.into()));
    assert_eq!(node.role(), Role::Paragraph);
    let children: Vec<&AccessNode> = node.children().iter().map(|id| find(*id)).collect();
    let read: Vec<_> = (children.iter())
        .map(|child| (child.role(), child.value().or(child.label()).unwrap()))
        .collect();
    let expected = [
        (Role::Label, "See "),
        (Role::Link, "the guide"),
        (Role::Label, " or "),
        (Role::Link, "the examples of frit"),
        (Role::Label, "."),
    ];
    assert_eq!(read, expected);
    let places: Vec<_> = children.iter().map(|child| child.bounds().unwrap()).collect();
    assert!(places.windows(2).all(|pair| pair[0].x0 < pair[1].x0), "{places:?}");

    let link = node.children()[3];
    assert!(find(link).supports_action(Action::Focus));
    let request = ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: link,
        data: None,
    };
    gui.handle_accessibility_action(&request).execute(&mut gui, &mut ());
    assert_eq!(*opened.borrow(), ["examples"]);
}

#[test]
fn a_paragraph_names_what_it_is_in() {
    let mut gui = test_gui();
    let paragraph = Paragraph::builder(spans()).build(&mut gui, |_, _| {});
    let hint = Label::builder("Hint").build(&mut gui);
    let content = Gui::column().child(paragraph).child(hint).build(&mut gui);
    let list = ListView::builder("Messages", move |_: &mut Gui, _: &()| content)
        .items([()])
        .build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[list.into()]);
    let update = gui.accessibility_tree();
    let row = (update.nodes.iter()).find(|(_, node)| node.role() == Role::ListBoxOption);
    let name = row.unwrap().1.label().unwrap();
    assert_eq!(name, "See the guide or the examples of frit. Hint");
}

#[test]
fn a_heading_has_the_font_and_the_name_of_its_level() {
    let mut gui = test_gui();
    let mut heading = |level| {
        Paragraph::builder(spans())
            .font(FontRole::SMALL)
            .heading(level)
            .build(&mut gui, |_, _| {})
    };
    let levels = [HeadingLevel::H1, HeadingLevel::H2, HeadingLevel::H3, HeadingLevel::H6];
    let headings = levels.map(&mut heading);
    column_gui(&mut gui, &headings.map(NodeId::from));
    let fonts = [
        FontRole::TITLE,
        FontRole::HEADING,
        FontRole::SUBHEADING,
        FontRole::SUBHEADING,
    ];
    let update = gui.accessibility_tree();
    for ((heading, font), level) in headings.into_iter().zip(fonts).zip([1, 2, 3, 6]) {
        let height = gui.area(heading).unwrap().content_rect.height();
        assert_eq!(height as f32, gui.theme().font(font).unwrap().line_height);
        let id = access_id(heading.into());
        let node = &update.nodes.iter().find(|(node, _)| *node == id).unwrap().1;
        assert_eq!((node.role(), node.level()), (Role::Heading, Some(level)));
        // Assistive technology lists headings by name.
        assert_eq!(node.label(), Some("See the guide or the examples of frit."));
    }
}
