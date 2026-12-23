//! Feeds: showing changes in the widgets an item has, following the end, keeping the place, and which items are built.

use std::{cell::Cell, rc::Rc};

use super::*;
use crate::accessibility::{access_id, accesskit::Role};

/// A message as tall as it says, with a button and a text.
#[derive(Clone, Debug, PartialEq)]
struct Message {
    id: usize,
    height: i32,
    text: String,
}

fn message(id: usize) -> Message {
    Message {
        id,
        height: 40 + (id as i32 * 7) % 50,
        text: format!("Message {id}"),
    }
}
fn messages(count: usize) -> Vec<Message> {
    (0..count).map(message).collect()
}

/// What an item shows, in order: its text and its button.
fn build_message(gui: &mut Gui, message: &Message) -> FeedItem<Message> {
    let text = Paragraph::builder([Span::from(&*message.text)]).build(gui, |_, _: ()| {});
    let button = Button::builder("Allow").build(gui, |_| {});
    let node = Document::builder("Message")
        .min_height(message.height)
        .child(text)
        .child(button)
        .build(gui);
    FeedItem::new(node).on_change(move |gui, message: &Message| {
        text.set_spans(gui, [Span::from(&*message.text)]);
        gui.modify_style(node, |style| style.min_size.height = message.height);
    })
}

/// A feed of `items`, 200 by 300 pixels, laid out.
fn feed(gui: &mut Gui, items: Vec<Message>, follow_end: bool) -> WidgetId<Feed<Message>> {
    let mut builder = Feed::builder("Conversation", build_message)
        .items(items)
        .min_size(Size::new(200, 300))
        .max_size(Size::new(200, 300));
    if follow_end {
        builder = builder.follow_end();
    }
    let feed = builder.build(gui);
    let root = NodeBuilder::new()
        .modify_style(|style| style.cross_align = Align::Start)
        .child(feed)
        .build(gui);
    gui.set_root(root);
    gui.layout();
    feed
}

fn viewport(gui: &Gui, feed: WidgetId<Feed<Message>>) -> NodeId {
    gui.parent(gui.get_widget(feed).unwrap().content()).unwrap()
}
fn view(gui: &Gui, feed: WidgetId<Feed<Message>>) -> PhysicalRect {
    gui.area(viewport(gui, feed)).unwrap().content_rect
}
fn row(gui: &Gui, feed: WidgetId<Feed<Message>>, index: usize) -> Option<NodeId> {
    gui.get_widget(feed).unwrap().built_row(index)
}
/// The document of the item at `index`, and its text and button.
fn parts(gui: &Gui, feed: WidgetId<Feed<Message>>, index: usize) -> (NodeId, NodeId, NodeId) {
    let document = gui.children(row(gui, feed, index).unwrap())[0];
    let children = gui.children(document);
    (document, children[0], children[1])
}
/// The top and bottom of the item at `index` below the top of the view.
fn place(gui: &Gui, feed: WidgetId<Feed<Message>>, index: usize) -> (i32, i32) {
    let rect = gui.node_anchor(row(gui, feed, index).unwrap()).unwrap().1;
    let top = view(gui, feed).min_y();
    (rect.min_y() - top, rect.max_y() - top)
}
fn padding(gui: &Gui) -> i32 {
    metric(gui, MetricRole::PANEL_PADDING)
}
/// Whether the last item ends at the bottom of the view, above the padding.
fn at_end(gui: &Gui, feed: WidgetId<Feed<Message>>) -> bool {
    let last = place(gui, feed, feed.len(gui) - 1);
    last.1 == view(gui, feed).height() - padding(gui)
}
fn built(gui: &Gui, feed: WidgetId<Feed<Message>>) -> usize {
    (0..feed.len(gui))
        .filter(|index| row(gui, feed, *index).is_some())
        .count()
}
fn wheel(gui: &mut Gui, pixels: f32) {
    send(gui, InputEvent::MouseMotion(PhysicalPoint::new(20, 150)));
    send(
        gui,
        InputEvent::MouseWheel(WheelDelta::Pixels(euclid::vec2(0.0, pixels))),
    );
    gui.layout();
}

#[test]
fn only_items_in_view_are_built() {
    let mut gui = padded_gui();
    let feed = feed(&mut gui, messages(5000), false);
    assert_eq!(place(&gui, feed, 0).0, padding(&gui));
    let gap = metric(&gui, MetricRole::SPACING_UNRELATED);
    assert!(gap > 0);
    assert_eq!(place(&gui, feed, 1).0 - place(&gui, feed, 0).1, gap);
    assert!(built(&gui, feed) < 40, "{}", built(&gui, feed));
    feed.reveal_item(&mut gui, 2500);
    gui.layout();
    let (top, bottom) = place(&gui, feed, 2500);
    assert!(top >= 0 && bottom <= view(&gui, feed).height(), "{top}..{bottom}");
    // The items in view are the gap apart, whichever weren't built before.
    for _ in 0..50 {
        let before = place(&gui, feed, 2500).0;
        wheel(&mut gui, -20.0);
        if row(&gui, feed, 2500).is_none() {
            break;
        }
        assert!((place(&gui, feed, 2500).0 - before + 20).abs() <= 1);
        assert_eq!(place(&gui, feed, 2501).0 - place(&gui, feed, 2500).1, gap);
    }
    assert!(built(&gui, feed) < 40, "{}", built(&gui, feed));
    assert!(row(&gui, feed, 0).is_none());
    feed.scroll_to_end(&mut gui);
    gui.layout();
    assert!(at_end(&gui, feed));
    // It doesn't follow its end.
    feed.push(&mut gui, message(5000));
    gui.layout();
    assert!(!at_end(&gui, feed));
}

#[test]
fn a_change_is_shown_in_the_widgets_there_are() {
    let mut gui = padded_gui();
    let feed = feed(&mut gui, messages(3), true);
    let (document, text, button) = parts(&gui, feed, 1);
    gui.set_focus(button);
    feed.change_item(&mut gui, 1, |message| message.text.push_str(", and more"));
    gui.layout();
    assert_eq!(parts(&gui, feed, 1), (document, text, button));
    assert_eq!(gui.focused(), Some(button));
    let shown = |gui: &Gui, node| gui.selectable_text(node).unwrap().text().text().to_string();
    assert_eq!(shown(&gui, text), "Message 1, and more");

    // Updating them all keeps the widgets of items that moved, changed or not.
    let mut items = messages(3);
    items.insert(0, message(10));
    items[2].text = "New".into();
    let items_before = feed.item(&gui, 2);
    feed.update_items(&mut gui, items.clone(), |message| &message.id);
    gui.layout();
    assert_ne!(feed.item(&gui, 2), items_before);
    assert_eq!(parts(&gui, feed, 2), (document, text, button));
    assert_eq!(shown(&gui, text), "New");
    // The same items again change nothing.
    draw(&mut gui);
    feed.update_items(&mut gui, items, |message| &message.id);
    assert!(!gui.needs_redraw() && !gui.needs_layout());

    assert_eq!(feed.remove_items(&mut gui, [2, 0]).len(), 2);
    assert_eq!(gui.focused(), None);
    assert_eq!(feed.item(&gui, 0).unwrap().id, 0);
}

#[test]
fn an_item_that_doesnt_say_how_is_built_again() {
    let mut gui = test_gui();
    let count = Rc::new(Cell::new(0));
    let builds = count.clone();
    let feed = Feed::builder("Log", move |gui, text: &String| {
        builds.set(builds.get() + 1);
        Label::builder(text).build(gui)
    })
    .items(["a", "b"].map(String::from))
    .build(&mut gui);
    column_gui(&mut gui, &[feed.into()]);
    assert_eq!(count.get(), 2);
    feed.set_item(&mut gui, 1, "c".into());
    assert_eq!(count.get(), 3);
    let row = gui.get_widget(feed).unwrap().built_row(1).unwrap();
    assert_eq!(gui.children(row).len(), 1);
    let label = gui.widget_id::<Label>(gui.children(row)[0]).unwrap();
    assert_eq!(label.text(&gui), "c");
}

#[test]
fn the_end_is_followed_until_the_user_scrolls_away() {
    let mut gui = padded_gui();
    // It starts following when the items first don't fit.
    let feed = feed(&mut gui, Vec::new(), true);
    for id in 0..30 {
        feed.push(&mut gui, message(id));
        gui.layout();
    }
    assert!(at_end(&gui, feed));
    // The last item grows, past the height of the view.
    for _ in 0..50 {
        feed.change_item(&mut gui, 29, |message| message.height += 9);
        gui.layout();
        assert!(at_end(&gui, feed));
    }
    feed.push(&mut gui, message(30));
    gui.layout();
    // Away from the end, it stays where it is, though the item in view grows and others are added.
    wheel(&mut gui, 100.0);
    let before = place(&gui, feed, 29).0;
    for id in 31..60 {
        feed.change_item(&mut gui, 29, |message| message.height += 9);
        feed.push(&mut gui, message(id));
        gui.layout();
        assert_eq!(place(&gui, feed, 29).0, before);
    }
    // Earlier ones are added.
    feed.insert_items(&mut gui, 0, messages(100));
    gui.layout();
    assert_eq!(place(&gui, feed, 129).0, before);
    // Back at the end, it follows it again.
    wheel(&mut gui, -100_000.0);
    feed.push(&mut gui, message(60));
    gui.layout();
    assert!(at_end(&gui, feed));
    // So does an app that goes there.
    wheel(&mut gui, 500.0);
    feed.push(&mut gui, message(61));
    feed.scroll_to_end(&mut gui);
    gui.layout();
    assert!(at_end(&gui, feed));
}

#[test]
fn it_opens_at_its_end_and_goes_there_for_other_items() {
    let mut gui = padded_gui();
    let feed = feed(&mut gui, messages(1000), true);
    assert!(at_end(&gui, feed));
    assert!(built(&gui, feed) < 40);
    wheel(&mut gui, 5000.0);
    assert!(!at_end_built(&gui, feed));
    feed.set_items(&mut gui, messages(500));
    gui.layout();
    assert!(at_end(&gui, feed));
}
/// Whether the last item is built and at the end.
fn at_end_built(gui: &Gui, feed: WidgetId<Feed<Message>>) -> bool {
    row(gui, feed, feed.len(gui) - 1).is_some() && at_end(gui, feed)
}

#[test]
fn an_item_that_grows_with_the_focus_in_it_stays_in_place() {
    // Changing one item, and updating them all.
    for update in [false, true] {
        let grow = |gui: &mut Gui, feed: WidgetId<Feed<Message>>, index: usize| {
            if update {
                let mut items: Vec<_> = (0..feed.len(gui)).filter_map(|index| feed.item(gui, index)).collect();
                items[index].height += 100;
                feed.update_items(gui, items, |message| &message.id);
            } else {
                feed.change_item(gui, index, |message| message.height += 100);
            }
            gui.layout();
        };
        let mut gui = padded_gui();
        let feed = feed(&mut gui, messages(100), true);
        let button = parts(&gui, feed, 98).2;
        gui.set_focus(button);
        let before = place(&gui, feed, 98).0;
        grow(&mut gui, feed, 98);
        assert_eq!(place(&gui, feed, 98).0, before);
        assert!(!at_end(&gui, feed));
        // The end isn't followed now.
        feed.push(&mut gui, message(100));
        gui.layout();
        assert_eq!(place(&gui, feed, 98).0, before);
        // Until the user goes there, though the focus is still in it.
        wheel(&mut gui, -100_000.0);
        assert!(at_end(&gui, feed));
        grow(&mut gui, feed, 98);
        assert!(at_end(&gui, feed));
        // An item without the focus grows, or one is added, while something else has the focus.
        let button = parts(&gui, feed, 99).2;
        gui.set_focus(button);
        grow(&mut gui, feed, 100);
        assert!(at_end(&gui, feed));
        feed.push(&mut gui, message(101));
        gui.layout();
        assert!(at_end(&gui, feed));
    }
}

#[test]
fn a_selection_and_the_focus_stay_while_the_feed_scrolls() {
    let mut gui = padded_gui();
    let feed = feed(&mut gui, messages(1000), false);
    let (document, ..) = parts(&gui, feed, 2);
    gui.set_focus(document);
    send(&mut gui, key(Modifiers::COMMAND, Key::A));
    feed.reveal_item(&mut gui, 900);
    gui.layout();
    assert!(row(&gui, feed, 5).is_none());
    let document = gui.widget_id::<Document>(document).unwrap();
    assert_eq!(document.selected_text(&gui).as_deref(), Some("Message 2"));
    // Tab goes to what is next in the items, and shows it.
    send(&mut gui, tap(Key::Tab));
    send(&mut gui, tap(Key::Tab));
    gui.layout();
    assert_eq!(gui.focused(), Some(parts(&gui, feed, 3).0));
    let (top, bottom) = place(&gui, feed, 3);
    assert!(top >= 0 && bottom <= view(&gui, feed).height(), "{top}..{bottom}");
    // It goes through them all, in order.
    for index in 4..40 {
        send(&mut gui, tap(Key::Tab));
        gui.layout();
        send(&mut gui, tap(Key::Tab));
        gui.layout();
        assert_eq!(gui.focused(), Some(parts(&gui, feed, index).0));
    }
}

#[test]
fn it_scrolls_with_the_keys() {
    let mut gui = padded_gui();
    let feed = feed(&mut gui, messages(100), false);
    send(&mut gui, tap(Key::Tab));
    assert_eq!(gui.focused(), Some(viewport(&gui, feed)));
    send(&mut gui, tap(Key::End));
    gui.layout();
    assert!(at_end(&gui, feed));
    send(&mut gui, tap(Key::Home));
    gui.layout();
    assert_eq!(place(&gui, feed, 0).0, padding(&gui));
}

#[test]
fn assistive_technology_sees_a_feed_of_articles() {
    let mut gui = padded_gui();
    let feed = feed(&mut gui, messages(500), true);
    let update = gui.accessibility_tree();
    let node = |id: NodeId| {
        let id = access_id(id);
        update.nodes.iter().find(|(node, _)| *node == id).unwrap().1.clone()
    };
    let access = node(feed.into());
    assert_eq!(access.role(), Role::Feed);
    assert_eq!(access.label(), Some("Conversation"));
    assert_eq!(access.size_of_set(), Some(500));
    let last = node(row(&gui, feed, 499).unwrap());
    assert_eq!(last.role(), Role::Article);
    assert_eq!(last.position_in_set(), Some(499));
}

#[test]
#[should_panic(expected = "feed index 2 is out of range for 2 items")]
fn changing_past_the_end_panics() {
    let mut gui = test_gui();
    let feed = feed(&mut gui, messages(2), false);
    feed.change_item(&mut gui, 2, |_| {});
}
