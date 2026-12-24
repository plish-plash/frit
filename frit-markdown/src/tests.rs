use std::{cell::RefCell, rc::Rc};

use frit::{accessibility::accesskit, *};

use crate::{
    Markdown, MarkdownExt,
    parse::{Block, Item, List, Spans, Table, parse},
};

const SAMPLE: &str = include_str!("../examples/sample.md");

fn styled(text: &str, style: SpanStyle) -> Span<String> {
    Span::styled(text, style)
}
fn link(text: &str, address: &str) -> Span<String> {
    Span::link(text, address.to_string())
}
fn bold() -> SpanStyle {
    SpanStyle {
        weight: Some(600),
        ..Default::default()
    }
}
fn paragraph(text: &str) -> Block {
    Block::Paragraph(vec![text.into()])
}
fn item(blocks: Vec<Block>) -> Item {
    Item { done: None, blocks }
}
/// The text of the only paragraph that `text` makes.
fn spans(text: &str) -> Spans {
    match &mut parse(text)[..] {
        [Block::Paragraph(spans)] => std::mem::take(spans),
        blocks => panic!("not a paragraph: {blocks:?}"),
    }
}

#[test]
fn styles_of_text() {
    let italic = SpanStyle {
        italic: true,
        ..Default::default()
    };
    let expected = vec![
        "a ".into(),
        styled("b ", bold()),
        styled("c", SpanStyle { italic: true, ..bold() }),
        " ".into(),
        styled("d", italic),
        " ".into(),
        styled(
            "e",
            SpanStyle {
                strikethrough: true,
                ..Default::default()
            },
        ),
        " ".into(),
        styled(
            "f",
            SpanStyle {
                code: true,
                ..Default::default()
            },
        ),
    ];
    assert_eq!(spans("a **b *c*** _d_ ~~e~~ `f`"), expected);
    // The text of one style is one span, whatever the parser splits it at.
    assert_eq!(spans("a & b\nc \\* d &amp; [e]\tf"), vec!["a & b c * d & [e] f".into()]);
}

#[test]
fn line_breaks() {
    assert_eq!(spans("a  \nb\\\n c<br>  d <BR/> e"), vec!["a\nb\nc\nd\ne".into()]);
    // None at the end, where it would leave an empty line.
    assert_eq!(spans("a<br>"), vec!["a".into()]);
}

#[test]
fn links() {
    assert_eq!(
        spans("[a **b**](x) <me@example.org>"),
        vec![
            Span::rich_link([("a ", SpanStyle::default()), ("b", bold())], "x".to_string()),
            " ".into(),
            link("me@example.org", "mailto:me@example.org"),
        ]
    );
    // An image says what it shows, or where it is, and leads to what it is a link to.
    assert_eq!(spans("![a tree](t.png)"), vec![link("a tree", "t.png")]);
    assert_eq!(spans("![](t.png)"), vec![link("t.png", "t.png")]);
    assert_eq!(spans("[![a tree](t.png) b](x)"), vec![link("a tree b", "x")]);
}

#[test]
fn bare_addresses() {
    let linked = |text: &str| {
        let mut addresses = Vec::new();
        for span in spans(text) {
            // The address is the text of the link.
            for word in ["https://a.b/c_(d)", "https://a.b", "http://a.b/?q=1&r=2"] {
                if span == link(word, word) {
                    addresses.push(word);
                }
            }
        }
        addresses
    };
    assert_eq!(linked("See https://a.b."), ["https://a.b"]);
    assert_eq!(
        linked("(https://a.b), \"https://a.b\"!"),
        ["https://a.b", "https://a.b"]
    );
    assert_eq!(linked("(https://a.b/c_(d))"), ["https://a.b/c_(d)"]);
    assert_eq!(linked("http://a.b/?q=1&r=2 x"), ["http://a.b/?q=1&r=2"]);
    for text in ["xhttps://a.b", "https:// a", "http", "https://."] {
        assert_eq!(spans(text), vec![text.into()]);
    }
    // Not in code, nor in another link.
    assert_eq!(spans("[https://a.b](x)"), vec![link("https://a.b", "x")]);
    assert_eq!(linked("`https://a.b`"), [""; 0]);
}

#[test]
fn html_is_shown_as_written() {
    assert_eq!(spans("a Vec<T> <b>c</b><!-- d -->"), vec!["a Vec<T> <b>c</b>".into()]);
    assert_eq!(parse("<div>\na<br>b\n</div>\n\nc")[0], paragraph("<div>\na\nb\n</div>"));
    assert_eq!(parse("<!-- a\n\nb -->\n\nc"), [paragraph("c")]);
    assert_eq!(parse("a\n\n<!-- still arriving\n\nb"), [paragraph("a")]);
}

#[test]
fn blocks() {
    assert_eq!(
        parse("# a #\n\nb\n\n### c\n***\n> d\n>\n> e\n\n#\n\n>\n"),
        [
            Block::Heading(HeadingLevel::H1, vec!["a".into()]),
            paragraph("b"),
            Block::Heading(HeadingLevel::H3, vec!["c".into()]),
            Block::Rule,
            Block::Quote(vec![paragraph("d"), paragraph("e")]),
        ]
    );
    let code = |code: &str| Block::Code(code.to_string());
    assert_eq!(
        parse("```rust\na\n\n  b\n```\n\n    c\n\n~~~\n~~~\n"),
        [code("a\n\n  b"), code("c"), code("")]
    );
    // One that hasn't ended is code already.
    assert_eq!(parse("```\na"), [code("a")]);
    assert_eq!(parse("```\n\ta\nbc\td\n```"), [code("\ta\nbc\td")]);
}

#[test]
fn lists() {
    let list = |start, spaced, items| Block::List(List { start, spaced, items });
    assert_eq!(
        parse("- a *b*\n  - c\n- [x] d\n- [ ] e"),
        [list(
            None,
            false,
            vec![
                item(vec![
                    Block::Paragraph(vec![
                        "a ".into(),
                        styled(
                            "b",
                            SpanStyle {
                                italic: true,
                                ..Default::default()
                            }
                        )
                    ]),
                    list(None, false, vec![item(vec![paragraph("c")])]),
                ]),
                Item {
                    done: Some(true),
                    blocks: vec![paragraph("d")]
                },
                Item {
                    done: Some(false),
                    blocks: vec![paragraph("e")]
                },
            ]
        )]
    );
    assert_eq!(
        parse("7. a\n\n   b\n8. c"),
        [list(
            Some(7),
            true,
            vec![item(vec![paragraph("a"), paragraph("b")]), item(vec![paragraph("c")])]
        )]
    );
    // A list inside another is spaced by its own items, and one with more than text in it is spaced.
    assert_eq!(
        parse("- a\n\n  - b\n  - c\n- d"),
        [list(
            None,
            true,
            vec![
                item(vec![
                    paragraph("a"),
                    list(
                        None,
                        false,
                        vec![item(vec![paragraph("b")]), item(vec![paragraph("c")])]
                    ),
                ]),
                item(vec![paragraph("d")]),
            ]
        )]
    );
    assert!(matches!(&parse("- a\n- > b")[..], [Block::List(list)] if list.spaced));
    // An item without text is one.
    assert!(matches!(&parse("- a\n-\n- b")[..], [Block::List(list)] if list.items.len() == 3));
}

#[test]
fn tables() {
    let cell = |text: &str| -> Spans { vec![text.into()] };
    assert_eq!(
        parse("| a | b | c |\n|---|:-:|--:|\n| d | [e](x) |\n| f<br>g | | h | i |"),
        [Block::Table(Table {
            columns: vec![TextAlign::Start, TextAlign::Center, TextAlign::End],
            rows: vec![
                vec![cell("a"), cell("b"), cell("c")],
                vec![cell("d"), vec![link("e", "x")], vec![]],
                vec![cell("f\ng"), vec![], cell("h")],
            ],
        })]
    );
}

#[test]
fn metadata_at_the_start() {
    let metadata = Block::Code("title: a\n\ntags: b".to_string());
    assert_eq!(
        parse("---\ntitle: a\n\ntags: b\n---\nc"),
        [metadata.clone(), paragraph("c")]
    );
    assert_eq!(parse("---\r\ntitle: a\n\ntags: b\n---"), [metadata]);
    // Rules, and text between them.
    assert_eq!(parse("---\n\na\n\n---\n"), [Block::Rule, paragraph("a"), Block::Rule]);
    assert_eq!(parse("---\n---\n"), [Block::Rule, Block::Rule]);
    assert_eq!(parse("---\na"), [Block::Rule, paragraph("a")]);
    assert_eq!(parse("a\n\n---\nb: c\n---\n").len(), 3);
}

#[test]
fn a_mark_that_just_arrived_changes_nothing() {
    for mark in ["-", "--", "*", "**", "+", "`", "``"] {
        assert_eq!(parse(&format!("a\n{mark}")), [paragraph("a")], "{mark}");
    }
    assert!(matches!(parse("a\n---")[..], [Block::Heading(HeadingLevel::H2, _)]));
}

#[test]
fn deep_nesting_ends() {
    /// How deep the containers in `blocks` are.
    fn depth(blocks: &[Block]) -> usize {
        let inside = |block: &Block| match block {
            Block::Quote(blocks) => 1 + depth(blocks),
            Block::List(list) => 1 + list.items.iter().map(|item| depth(&item.blocks)).max().unwrap_or(0),
            _ => 0,
        };
        blocks.iter().map(inside).max().unwrap_or(0)
    }
    let quotes = parse(&(">".repeat(5000) + " a\n\nb"));
    assert_eq!((quotes.len(), depth(&quotes)), (2, 10));
    let items = parse(&("- ".repeat(500) + "a"));
    assert_eq!((items.len(), depth(&items)), (1, 10));
    let levels: String = (0..30)
        .map(|level| format!("{}- {level}\n", "  ".repeat(level)))
        .collect();
    let text = format!("{:?}", parse(&levels));
    assert!((0..30).all(|level| text.contains(&format!("\"{level}\""))), "{text}");
    // It is shown, too.
    let (mut gui, _) = shown(&(">".repeat(5000) + " a"));
    gui.layout();
}

#[test]
fn hostile_text_is_read_quickly() {
    // Each takes minutes if the time grows with the square of the length.
    let start = std::time::Instant::now();
    for piece in [
        ")",
        "(",
        "http://",
        "http://a) ",
        "<",
        "<!--",
        "**a",
        "[",
        "![](",
        "<br>",
        "a\t",
        "| ",
    ] {
        parse(&("http://a".to_string() + &piece.repeat(200_000 / piece.len())));
    }
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
}

/// A GUI that shows `text` in a document.
fn shown(text: &str) -> (Gui, WidgetId<Markdown>) {
    let mut gui = Gui::new(Rc::new(Theme::light()));
    let markdown = Markdown::builder(text).build(&mut gui, |_, _| {});
    let document = Document::builder("Text").child(markdown).build(&mut gui);
    gui.set_root(document);
    gui.set_root_area(PhysicalRect::from_size(PhysicalSize::new(500, 4000)));
    gui.layout();
    (gui, markdown)
}

/// What is shown: each node with its place and what it is to assistive technology, without its ID.
fn describe(gui: &Gui) -> Vec<String> {
    fn walk(gui: &Gui, node: NodeId, lines: &mut Vec<String>) {
        // One that is hidden keeps the place it had.
        let area = gui
            .area(node)
            .filter(|area| !area.hidden)
            .map(|area| area.border_rect());
        lines.push(format!("{area:?} {:?}", gui.metric_style(node)));
        for child in gui.children(node) {
            walk(gui, *child, lines);
        }
    }
    let mut lines = Vec::new();
    walk(gui, gui.root(), &mut lines);
    for (_, node) in gui.accessibility_tree().nodes {
        lines.push(format!(
            "{:?} {:?} {:?} {:?} {:?} {:?} {:?}",
            node.role(),
            node.label(),
            node.value(),
            node.level(),
            node.toggled(),
            node.row_index(),
            node.row_count()
        ));
    }
    lines
}

/// The nodes of `node`, from the outside in.
fn nodes(gui: &Gui, node: NodeId) -> Vec<NodeId> {
    let inside = gui.children(node).iter().flat_map(|child| nodes(gui, *child));
    std::iter::once(node).chain(inside).collect()
}
/// The paragraph that shows `text`.
fn find(gui: &Gui, markdown: WidgetId<Markdown>, text: &str) -> WidgetId<Paragraph<String>> {
    (nodes(gui, markdown.into()).into_iter())
        .filter_map(|node| gui.widget_id::<Paragraph<String>>(node))
        .find(|paragraph| paragraph.text(gui) == text)
        .unwrap_or_else(|| panic!("no paragraph says {text:?}"))
}

#[test]
fn text_that_arrives_ends_as_if_shown_at_once() {
    let more = "\n\n- a\n- b\n\n  c\n\n| a |\n|---|\n\n---\nx: y\n---\n";
    let text = SAMPLE.to_string() + more;
    let (mut gui, markdown) = shown("");
    for (index, _) in text.char_indices() {
        markdown.set_text(&mut gui, &text[..index]);
        // Not each time, which would take long.
        if index % 50 == 0 {
            gui.layout();
            assert_eq!(
                describe(&gui),
                describe(&shown(&text[..index]).0),
                "after {index} bytes"
            );
        }
    }
    markdown.set_text(&mut gui, &text);
    gui.layout();
    assert_eq!(describe(&gui), describe(&shown(&text).0));
}

#[test]
fn any_change_is_shown() {
    // Every kind of block, and lists and tables of other sizes and kinds, after each other.
    let texts = [
        SAMPLE,
        "",
        "- a\n- b\n- c",
        "- a\n\n- b",
        "3. a\n4. [x] b\n\n   c",
        "1. a",
        "| a | b |\n|---|---|\n| c | d |\n| e | f |",
        "| a | b |\n|---|---|",
        "| a | b |\n|---|--:|\n| c | d |",
        "| a |\n|---|\n| c |",
        "# a\n\n> b\n\n```\nc\n```",
        "## a\n\n> - b\n\n```\nd\n```\n\ne",
        "first\n\n## a\n\n> - b\n\n```\nd\n```\n\ne",
        "first\n\n---\n\n---\n\ne",
    ];
    let built = texts.map(|text| describe(&shown(text).0));
    let (mut gui, markdown) = shown("");
    for (from, from_built) in texts.iter().zip(&built) {
        for (to, to_built) in texts.iter().zip(&built) {
            for (text, built) in [(from, from_built), (to, to_built)] {
                markdown.set_text(&mut gui, text);
                gui.layout();
                assert_eq!(markdown.text(&gui), *text);
                assert_eq!(describe(&gui), *built, "from {from:?} to {to:?}");
            }
        }
    }
}

#[test]
fn what_stays_the_same_keeps_its_nodes() {
    // Text added to a paragraph, and an item to a list.
    let (mut gui, markdown) = shown("a\n\nb [c](d)\n\n- e\n- f\n\ng");
    let paragraphs = ["a", "b c", "e", "f", "g"].map(|text| find(&gui, markdown, text));
    let focused = gui.children(paragraphs[1])[0];
    gui.set_focus(focused);
    markdown.set_text(&mut gui, "a\n\nb [c](d) more\n\n- e\n- f\n- h\n\ng");
    let after = ["a", "b c more", "e", "f", "g"].map(|text| find(&gui, markdown, text));
    assert_eq!(paragraphs, after);
    assert_eq!(gui.focused(), Some(focused));

    // Blocks before the last ones, which don't move into others' places.
    markdown.set_text(&mut gui, "new\n\n---\n\na\n\n- e\n- f\n- h\n\ng");
    let after = ["e", "f", "g"].map(|text| find(&gui, markdown, text));
    assert_eq!(paragraphs[2..], after);
}

#[test]
fn the_same_text_changes_nothing() {
    let (mut gui, markdown) = shown(SAMPLE);
    // Laying out is asked for until the next frame, so this compares with what it was.
    let needs = (gui.needs_redraw(), gui.needs_layout());
    markdown.set_text(&mut gui, SAMPLE);
    // Other text that shows the same.
    markdown.set_text(&mut gui, &SAMPLE.replace("**", "__"));
    assert_eq!((gui.needs_redraw(), gui.needs_layout()), needs);
    assert!(!needs.1);

    gui.delete(markdown);
    markdown.set_text(&mut gui, "a");
    assert_eq!(markdown.text(&gui), "");
}

#[test]
fn links_reach_the_handler() {
    #[derive(Default)]
    struct App {
        opened: Vec<String>,
        text: String,
    }
    let mut gui = Gui::new(Rc::new(Theme::light()));
    let from = Rc::new(RefCell::new(Vec::new()));
    let markdown = Markdown::builder("[a](x)\n\n- [b](y)\n\n| [c](z) |\n|---|").build(&mut gui, {
        let from = from.clone();
        move |mut context, address| {
            from.borrow_mut().push(context.widget());
            context.app::<App>().opened.push(address);
        }
    });
    gui.set_root(markdown);
    gui.set_root_area(PhysicalRect::from_size(PhysicalSize::new(500, 500)));
    let mut app = App {
        text: "[d](w)".to_string(),
        ..App::default()
    };
    let open = |gui: &mut Gui, app: &mut App, text: &str| {
        gui.layout();
        let link = gui.children(find(gui, markdown, text))[0];
        let request = accesskit::ActionRequest {
            action: accesskit::Action::Click,
            target_tree: accesskit::TreeId::ROOT,
            target_node: accessibility::access_id(link),
            data: None,
        };
        gui.handle_accessibility_action(&request).execute(gui, app);
    };
    for text in ["a", "b", "c"] {
        open(&mut gui, &mut app, text);
    }
    // The text follows the state.
    markdown.follow(&mut gui, |app: &App| app.text.clone());
    EventExecutor::new().execute(&mut gui, &mut app);
    assert_eq!(markdown.text(&gui), "[d](w)");
    open(&mut gui, &mut app, "d");
    assert_eq!(app.opened, ["x", "y", "z", "w"]);
    assert_eq!(*from.borrow(), [markdown; 4]);
}

#[test]
fn a_table_with_too_many_columns_scrolls() {
    let row = |cell: &str, columns: usize| format!("|{}\n", format!("{cell}|").repeat(columns));
    let table = |columns| row("Configuration", columns) + &row("---", columns) + &row("some words that wrap", columns);
    let text = format!("{}\n{}\n{}", table(1), table(3), table(12));
    let (mut gui, markdown) = shown(&text);
    gui.set_root_area(PhysicalRect::from_size(PhysicalSize::new(450, 2000)));
    gui.layout();
    let frames: Vec<PhysicalRect> = (nodes(&gui, markdown.into()).into_iter())
        .filter(|node| gui.widget_id::<ScrollArea>(*node).is_some())
        .map(|node| gui.area(node).unwrap().border_rect())
        .collect();
    let [narrow, wrapped, scrolls] = frames[..] else {
        panic!("{frames:?}");
    };
    // The frame is as wide as a table that fits, and as the space there is for others.
    assert!(narrow.width() < 250, "{narrow:?}");
    assert_eq!(wrapped.width(), scrolls.width());
    assert!(scrolls.width() <= 450);
    // They are blocks of their own, with space between them.
    assert!(narrow.max_y() < wrapped.min_y() && wrapped.max_y() < scrolls.min_y());

    let views = nodes(&gui, markdown.into()).into_iter();
    let views: Vec<_> = views.filter(|node| gui.style(*node).unwrap().overflow.x).collect();
    let overflow = |view: NodeId| {
        let area = gui.area(view).unwrap();
        area.children_size.width - area.content_rect.width()
    };
    assert!(overflow(views[0]) <= 0 && overflow(views[1]) <= 0);
    assert!(overflow(views[2]) > 450);
    // No word of the headings is broken.
    let heading = find(&gui, markdown, "Configuration");
    let line = gui.area(heading).unwrap().border_rect().height();
    for node in nodes(&gui, views[2]) {
        if let Some(text) = gui.widget_id::<Paragraph<String>>(node)
            && text.text(&gui) == "Configuration"
        {
            assert_eq!(gui.area(node).unwrap().measured_size.height, line);
        }
    }
}

#[test]
fn parts_have_their_roles() {
    use accesskit::Role;
    let (gui, _) = shown("1. a\n2. [x] b\n\n> c\n\n| d |\n|---|\n| e |\n\n```\nf\n```\n\n- g");
    let tree = gui.accessibility_tree();
    let count = |role| tree.nodes.iter().filter(|(_, node)| node.role() == role).count();
    assert_eq!(count(Role::List), 2);
    assert_eq!(count(Role::ListItem), 3);
    // A number says something, unlike a bullet or a mark for what the item says itself.
    let markers = tree.nodes.iter().filter(|(_, node)| node.role() == Role::ListMarker);
    assert_eq!(markers.count(), 1);
    assert_eq!(count(Role::Blockquote), 1);
    assert_eq!(count(Role::Code), 1);
    let table = &tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Table)
        .unwrap()
        .1;
    assert_eq!((table.row_count(), table.column_count()), (Some(2), Some(1)));
    let cell = &tree.nodes.iter().find(|(_, node)| node.role() == Role::Cell).unwrap().1;
    assert_eq!((cell.row_index(), cell.column_index()), (Some(1), Some(0)));
    assert_eq!(count(Role::ColumnHeader), 1);
}

#[test]
fn going_to_a_section() {
    let mut gui = Gui::new(Theme::light().into());
    let markdown = Markdown::builder("").build(&mut gui, |_, _| {});
    let document = Document::builder("Page").child(markdown).build(&mut gui);
    let scroll = ScrollArea::builder().child(document).vertical_scroll().build(&mut gui);
    gui.set_root(scroll);
    gui.set_root_area(PhysicalSize::new(300, 200).into());
    gui.layout();
    let filler = "Some text.\n\n".repeat(20);
    let text = format!(
        "# Top\n\n[Go to it](#usage)\n\n{filler}## Usage\n\n{filler}> ## Usage\n\n{filler}- # In a `list`\n\n{filler}## End"
    );
    // Right after the text was set, before it is laid out.
    markdown.set_text(&mut gui, &text);
    let top = |gui: &Gui, heading: &str| {
        let heading = find(gui, markdown, heading);
        gui.shown_rect(heading, gui.root()).map(|rect| rect.min_y())
    };
    assert!(markdown.reveal_section(&mut gui, "usage"));
    gui.layout();
    let shown = top(&gui, "Usage").expect("the heading is in view");
    assert!(shown < 30, "{shown}");
    assert!(markdown.reveal_section(&mut gui, "in-a-list"));
    gui.layout();
    assert_eq!(top(&gui, "In a list"), Some(shown));
    // The second of the same name is in the quote, back up.
    let position = |gui: &Gui| scroll.scroll(gui, Axis::Vertical);
    let list = position(&gui);
    assert!(markdown.reveal_section(&mut gui, "usage-1"));
    gui.layout();
    assert!(position(&gui) < list);
    // There is no text after the last one.
    assert!(markdown.reveal_section(&mut gui, "end"));
    gui.layout();
    assert_eq!(position(&gui), 1.0);
    // An unknown one changes nothing.
    assert!(!markdown.reveal_section(&mut gui, "usage-2"));
    gui.layout();
    assert_eq!(position(&gui), 1.0);
}
