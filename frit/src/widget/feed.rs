use std::{cell::Cell, hash::Hash, rc::Rc};

use super::rows::{self, Removal, Rows, SharedRows};
use crate::*;

/// The function that shows an item that changed in the widgets it has.
type Change<T> = Rc<dyn Fn(&mut Gui, &T)>;
/// The function that builds what an item shows.
type BuildItem<T> = Rc<dyn Fn(&mut Gui, &T) -> FeedItem<T>>;

/// What an item of a [`Feed`] shows: returned by the function that builds it.
///
/// A widget's handle or a [`NodeId`] converts into one, for an item that is built again when it changes. For one that
/// changes while the user may be doing something in it, such as a message whose text is still arriving, say how to show
/// the change in the widgets it has, with [`on_change`](Self::on_change).
#[must_use]
pub struct FeedItem<T> {
    node: NodeId,
    change: Option<Change<T>>,
}

impl<T> FeedItem<T> {
    /// An item that shows `node`, which holds its content, in the width of the feed.
    pub fn new(node: impl Into<NodeId>) -> Self {
        FeedItem {
            node: node.into(),
            change: None,
        }
    }
    /// Shows the item with `change` when it changes, rather than building it again, so that the focus, the selected
    /// text and anything else its widgets keep stay as they are. `change` gets the item as it is now, and does what the
    /// function that built the item would do differently: usually it calls setters, which do nothing for what is the
    /// same.
    pub fn on_change(mut self, change: impl Fn(&mut Gui, &T) + 'static) -> Self {
        self.change = Some(Rc::new(change));
        self
    }
}
impl<T, W> From<WidgetId<W>> for FeedItem<T> {
    fn from(widget: WidgetId<W>) -> Self {
        FeedItem::new(widget)
    }
}
impl<T> From<NodeId> for FeedItem<T> {
    fn from(node: NodeId) -> Self {
        FeedItem::new(node)
    }
}

/// A long series of items to read, one below the other, scrolled in a frame: the messages of a conversation, or a
/// history of what happened.
///
/// Unlike a [`ListView`]'s, its items aren't selected: clicks go to what is in them, which can be anything, such as
/// text, buttons and pictures. Use a list view for items the user picks to do something with. For text the user can
/// select and copy, make each item a [`Document`], or put one in it. A selection stays in its document.
///
/// The feed owns its items, of the app's own type `T`, and builds what each shows with the function given to its
/// builder. Change them through its [`WidgetId`]: one at a time ([`push`](WidgetId::push),
/// [`change_item`](WidgetId::change_item)), or all of them at once from the app's state
/// ([`update_items`](WidgetId::update_items)).
///
/// **Long feeds.** As in a list view, only the items in view and some around them are built, so a feed can hold tens of
/// thousands. Others are built when they scroll into view, and deleted when they are far out of it. So the function may
/// be called for an item at any time and any number of times, and what the user changes in one that should last, such
/// as whether a section in it is expanded, goes back into the item. The item with the keyboard focus stays built, and
/// so do those beside it.
///
/// **Following the end.** With [`follow_end`](FeedBuilder::follow_end), a feed opens at its end and stays there while
/// items are added and the last one grows, until the user scrolls away, and again once they scroll back. If the item
/// with the focus grows, it is kept in place instead, so that a section expanded near the end doesn't move away, nor
/// text that is being selected. Without it, or away from the end, what is at the top of the view stays in place
/// whatever changes.
///
/// It is a region (DESIGN.md, Surfaces and borders), as a [`ScrollArea`] is. It is one stop for Tab while it scrolls,
/// with the same keys as a scroll area, before what is in its items. Assistive technology sees a feed of articles.
/// Create one with [`Feed::builder`].
pub struct Feed<T> {
    /// Shared while what they show is built, which needs the [`Gui`] that has the feed.
    items: Rc<Vec<T>>,
    build_item: BuildItem<T>,
    rows: SharedRows,
    scroll: Rc<ScrollState>,
    /// The node that holds the rows, inside the scroll area.
    content: NodeId,
}

impl<T: 'static> Feed<T> {
    /// A builder for a feed named `name`, which assistive technology reads for it, that builds what each item shows
    /// with `build_item`: it returns a widget's handle, a node, or a [`FeedItem`] that says how to show changes.
    pub fn builder<F, I>(name: &str, build_item: F) -> FeedBuilder<T>
    where
        F: Fn(&mut Gui, &T) -> I + 'static,
        I: Into<FeedItem<T>>,
    {
        FeedBuilder {
            node: NodeBuilder::new().name(name),
            build_item: Rc::new(move |gui, item| build_item(gui, item).into()),
            items: Vec::new(),
            gap: MetricRole::SPACING_UNRELATED,
            follow_end: false,
        }
    }
}
#[cfg(test)]
impl<T> Feed<T> {
    /// The row of the item at `index`, if it is built.
    pub(crate) fn built_row(&self, index: usize) -> Option<NodeId> {
        self.rows.borrow().row(index)
    }
    /// The node that holds the rows, inside the viewport.
    pub(crate) fn content(&self) -> NodeId {
        self.content
    }
}
impl<T: 'static> Widget for Feed<T> {
    fn framing(&self) -> Framing {
        Framing::Attached
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(accessibility::accesskit::Role::Feed);
        node.set_size_of_set(self.items.len());
    }
}

/// The node that holds the rows, inside the scroll area.
struct FeedContent {
    rows: SharedRows,
}

impl Widget for FeedContent {
    fn layout(&mut self, _area: &Area, _context: &mut LayoutContext) {
        self.rows.borrow_mut().laid_out();
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
}

/// An item's row, which holds what it shows. It is content to the feed, so that a panel in an item keeps its whole
/// frame, and every item is as far from the next.
struct FeedRow<T> {
    index: Rc<Cell<usize>>,
    change: Option<Change<T>>,
}

impl<T: 'static> Widget for FeedRow<T> {
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(accessibility::accesskit::Role::Article);
        node.set_position_in_set(self.index.get());
    }
}

/// What a feed's handle methods need from it, cloned so that the [`Gui`] is free to build items.
struct FeedParts<T> {
    items: Rc<Vec<T>>,
    build_item: BuildItem<T>,
    rows: SharedRows,
    scroll: Rc<ScrollState>,
    content: NodeId,
}

impl<T: 'static> FeedParts<T> {
    /// Builds the row of the item at `index`.
    fn build_row(&self, gui: &mut Gui, index: usize, shared: Rc<Cell<usize>>) -> NodeId {
        let FeedItem { node, change } = (self.build_item)(gui, &self.items[index]);
        NodeBuilder::new()
            .modify_style(|style| style.direction = Direction::Column)
            .child(node)
            .build_widget(gui, FeedRow { index: shared, change })
            .into()
    }
    /// Shows that the item of `row`, at `index`, changed.
    fn change_row(&self, gui: &mut Gui, row: NodeId, index: usize) {
        let item = &self.items[index];
        let Some(id) = gui.widget_id::<FeedRow<T>>(row) else {
            return;
        };
        if let Some(change) = gui.get_widget(id).and_then(|row| row.change.clone()) {
            change(gui, item);
            return;
        }
        gui.delete_children(row);
        let FeedItem { node, change } = (self.build_item)(gui, item);
        gui.add_child(row, node);
        if let Some(row) = gui.get_widget_mut(id) {
            row.change = change;
        }
    }
    /// Builds the rows that should be built, after a change.
    fn arrange(&self, gui: &mut Gui) {
        rows::arrange(gui, &self.rows, self.content, &|gui, index, shared| {
            self.build_row(gui, index, shared)
        });
    }
}

impl<T: 'static> WidgetId<Feed<T>> {
    /// How many items there are. `0` if the feed has been deleted.
    pub fn len(&self, gui: &Gui) -> usize {
        gui.get_widget(*self).map_or(0, |feed| feed.items.len())
    }
    /// Whether there are no items. `true` if the feed has been deleted.
    pub fn is_empty(&self, gui: &Gui) -> bool {
        self.len(gui) == 0
    }
    /// The item at `index`, or `None` if there is none or the feed has been deleted.
    pub fn item(&self, gui: &Gui, index: usize) -> Option<T>
    where
        T: Clone,
    {
        gui.get_widget(*self)?.items.get(index).cloned()
    }
    /// Replaces every item with those of something else, such as another conversation. The feed goes to its start, or
    /// to its end if it [follows it](FeedBuilder::follow_end). Does nothing if the feed has been deleted.
    ///
    /// For items that may include some that are shown already, use [`update_items`](Self::update_items).
    pub fn set_items(&self, gui: &mut Gui, items: impl IntoIterator<Item = T>) {
        // The app's iterator runs before the feed is borrowed.
        let items = items.into_iter().collect();
        let Some(feed) = gui.get_widget_mut(*self) else {
            return;
        };
        feed.items = Rc::new(items);
        self.reset_rows(gui);
    }
    /// Makes the items those of `items`, in their order. Does nothing if they are equal to the feed's, so an app can
    /// set them from its state whenever it may have changed, or if the feed has been deleted.
    ///
    /// `key` says which item is which: a new item with the same key as an old one is the same item, which may have
    /// changed or moved. What is in view stays in place, and only items that changed are shown again, as
    /// [`change_item`](Self::change_item) does.
    ///
    /// A key should be unique. Of items with the same one, the first is taken to be the first that was there before.
    /// This compares every item, so for one that changes many times a second in a long feed, `change_item` is faster.
    ///
    /// ```no_run
    /// # use frit::*;
    /// # #[derive(Clone, PartialEq)]
    /// # struct Message { id: u64, text: String }
    /// # struct Chat { messages: Vec<Message> }
    /// # fn example(gui: &mut Gui, feed: WidgetId<Feed<Message>>) {
    /// gui.follow_state(feed, move |gui, chat: &Chat| {
    ///     feed.update_items(gui, chat.messages.iter().cloned(), |message| &message.id);
    /// });
    /// # }
    /// ```
    pub fn update_items<K>(&self, gui: &mut Gui, items: impl IntoIterator<Item = T>, key: impl Fn(&T) -> &K)
    where
        T: PartialEq,
        K: Eq + Hash + ?Sized,
    {
        let new_items: Vec<T> = items.into_iter().collect();
        let Some(feed) = gui.get_widget(*self) else {
            return;
        };
        if *feed.items == new_items {
            return;
        }
        let (moved, changed) = rows::match_items(&feed.items, &new_items, key);
        let len = new_items.len();
        let Some(items) = self.items_mut(gui) else {
            return;
        };
        *items = new_items;
        let Some(parts) = self.parts(gui) else {
            return;
        };
        let deleted = parts.rows.borrow_mut().updated(&moved, len, &parts.scroll);
        for row in deleted {
            gui.delete(row);
        }
        let rows = parts.rows.borrow().built_with_index();
        for (row, index) in rows.into_iter().filter(|(_, index)| changed[index.get()]) {
            parts.change_row(gui, row, index.get());
        }
        parts.arrange(gui);
        gui.request_layout(parts.content);
    }
    /// Adds `item` after the others. Does nothing if the feed has been deleted.
    pub fn push(&self, gui: &mut Gui, item: T) {
        self.insert_items(gui, self.len(gui), [item]);
    }
    /// Inserts `items` at `index`, in order, moving the items after them along: at 0 for earlier ones, such as those of
    /// a history that is loaded in parts. What is in view stays in place. Does nothing if the feed has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is greater than the number of items.
    pub fn insert_items(&self, gui: &mut Gui, index: usize, items: impl IntoIterator<Item = T>) {
        let new_items: Vec<T> = items.into_iter().collect();
        let (len, count) = (self.len(gui), new_items.len());
        let Some(items) = self.items_mut(gui) else {
            return;
        };
        assert!(index <= len, "feed index {index} is out of range for {len} items");
        items.splice(index..index, new_items);
        let Some(parts) = self.parts(gui).filter(|_| count > 0) else {
            return;
        };
        parts.rows.borrow_mut().inserted(index, count, &parts.scroll);
        parts.arrange(gui);
    }
    /// Removes the items at `indices`, which can be in any order, and returns them in the order they were in. An index
    /// given twice is removed once. Empty if the feed has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if an index is out of range.
    pub fn remove_items(&self, gui: &mut Gui, indices: impl IntoIterator<Item = usize>) -> Vec<T> {
        let removal = Removal::new(indices);
        let len = self.len(gui);
        let Some(items) = self.items_mut(gui) else {
            return Vec::new();
        };
        if let Some(last) = removal.last() {
            assert!(last < len, "feed index {last} is out of range for {len} items");
        }
        let removed = removal.take(items);
        if let Some(parts) = self.parts(gui).filter(|_| !removal.is_empty()) {
            let deleted = parts.rows.borrow_mut().removed(&removal, &parts.scroll);
            for row in deleted {
                gui.delete(row);
            }
            parts.arrange(gui);
        }
        removed
    }
    /// Replaces the item at `index`, and shows it as [`change_item`](Self::change_item) does. Does nothing if the feed
    /// has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn set_item(&self, gui: &mut Gui, index: usize, item: T) {
        self.change_item(gui, index, |old| *old = item);
    }
    /// Changes the item at `index` in place with `change`, such as to add text that arrived to it, and shows it in the
    /// widgets it has ([`FeedItem::on_change`]), or if it doesn't say how, builds it again. What isn't built shows the
    /// change once it is. Does nothing if the feed has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn change_item(&self, gui: &mut Gui, index: usize, change: impl FnOnce(&mut T)) {
        let len = self.len(gui);
        let Some(items) = self.items_mut(gui) else {
            return;
        };
        assert!(index < len, "feed index {index} is out of range for {len} items");
        change(&mut items[index]);
        let Some(parts) = self.parts(gui) else {
            return;
        };
        let row = parts.rows.borrow().row(index);
        if let Some(row) = row {
            parts.change_row(gui, row, index);
        }
    }
    /// Scrolls the item at `index` into view, after the next layout, so it also works right after the items changed.
    /// The focus stays where it is. Does nothing if the feed has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn reveal_item(&self, gui: &mut Gui, index: usize) {
        let Some(feed) = gui.get_widget(*self) else {
            return;
        };
        let len = feed.items.len();
        assert!(index < len, "feed index {index} is out of range for {len} items");
        feed.rows.borrow_mut().reveal(index);
        gui.request_redraw();
    }
    /// Scrolls to the end, after the next layout, so it also works right before or after an item is added there. One
    /// that [follows its end](FeedBuilder::follow_end) does so again from there, so call this when the user does
    /// something whose result goes there, such as sending a message. Does nothing if the feed has been deleted.
    pub fn scroll_to_end(&self, gui: &mut Gui) {
        if let Some(feed) = gui.get_widget(*self) {
            feed.rows.borrow_mut().go_to_end();
            gui.request_redraw();
        }
    }
    /// The items, to change. What they show is built from them, and can't be meanwhile.
    ///
    /// # Panics
    ///
    /// Panics if an item is being built or changed, whose function changes the feed.
    fn items_mut<'a>(&self, gui: &'a mut Gui) -> Option<&'a mut Vec<T>> {
        let feed = gui.get_widget_mut(*self)?;
        Some(Rc::get_mut(&mut feed.items).expect("the functions that show a feed's items can't change its items"))
    }
    fn parts(&self, gui: &Gui) -> Option<FeedParts<T>> {
        let feed = gui.get_widget(*self)?;
        Some(FeedParts {
            items: feed.items.clone(),
            build_item: feed.build_item.clone(),
            rows: feed.rows.clone(),
            scroll: feed.scroll.clone(),
            content: feed.content,
        })
    }
    /// Builds the rows again, after the items were replaced.
    fn reset_rows(&self, gui: &mut Gui) {
        let Some(parts) = self.parts(gui) else {
            return;
        };
        rows::clear(gui, &parts.rows, parts.content);
        {
            let mut rows = parts.rows.borrow_mut();
            rows.start_over();
            rows.replaced(parts.items.len(), &parts.scroll);
        }
        parts.arrange(gui);
    }
    /// Builds the rows that came into view, after a layout.
    fn update_rows(&self, gui: &mut Gui) {
        if let Some(parts) = self.parts(gui) {
            rows::update(gui, &parts.rows, &parts.scroll, parts.content, &|gui, index, shared| {
                parts.build_row(gui, index, shared)
            });
        }
    }
}

/// Builds a [`Feed`]. Create one with [`Feed::builder`].
///
/// The builder's style is the feed's, the node placed in the parent; the items scroll inside it, in a panel. Give it a
/// size, or [`grow`](Builder::grow), so that it doesn't grow to fit every item.
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui) {
/// struct Message {
///     text: String,
/// }
/// let feed = Feed::builder("Conversation", |gui, message: &Message| {
///     let text = Paragraph::builder([Span::from(&*message.text)]).build(gui, |_, _: ()| {});
///     let document = Document::builder("Message").child(text).build(gui);
///     // Text is added to the last message as it arrives.
///     FeedItem::new(document).on_change(move |gui, message: &Message| {
///         text.set_spans(gui, [Span::from(&*message.text)]);
///     })
/// })
/// .follow_end()
/// .grow()
/// .build(gui);
/// feed.push(
///     gui,
///     Message {
///         text: "Hello".into(),
///     },
/// );
/// feed.change_item(gui, 0, |message| message.text.push_str(", world."));
/// # }
/// ```
#[must_use]
pub struct FeedBuilder<T> {
    node: NodeBuilder,
    build_item: BuildItem<T>,
    items: Vec<T>,
    gap: MetricRole,
    follow_end: bool,
}

impl<T: 'static> FeedBuilder<T> {
    /// Sets the items the feed starts with. The default is none.
    pub fn items(mut self, items: impl IntoIterator<Item = T>) -> Self {
        self.items = items.into_iter().collect();
        self
    }
    /// Separates the items by the metric `role`. The default is [`MetricRole::SPACING_UNRELATED`].
    pub fn gap(mut self, role: MetricRole) -> Self {
        self.gap = role;
        self
    }
    /// Opens the feed at its end and keeps it there as items are added and grow, while the user doesn't scroll away,
    /// for one whose latest items are what matters, such as a conversation.
    pub fn follow_end(mut self) -> Self {
        self.follow_end = true;
        self
    }
    /// Creates the feed.
    pub fn build(self, gui: &mut Gui) -> WidgetId<Feed<T>> {
        let rows = Rc::new(std::cell::RefCell::new(Rows::for_feed(self.follow_end, self.gap)));
        let content: NodeId = NodeBuilder::new()
            .modify_style(|style| style.direction = Direction::Column)
            .metric_style(MetricStyle::new().gap(self.gap).padding(MetricRole::PANEL_PADDING))
            .build_widget(gui, FeedContent { rows: rows.clone() })
            .into();
        let mut node = self.node;
        // The ring goes around the frame.
        let drop_target = node.take_drop_target();
        let (frame, scroll) = ScrollArea::builder()
            .unpadded()
            .vertical_scroll()
            .grow()
            .child(content)
            .build_parts(gui);
        gui.set_drop_target(frame, drop_target);
        let feed = node
            .modify_style(|style| style.direction = Direction::Column)
            .child(frame)
            .build_widget(
                gui,
                Feed {
                    items: Rc::new(self.items),
                    build_item: self.build_item,
                    rows,
                    scroll,
                    content,
                },
            );
        feed.reset_rows(gui);
        gui.set_after_layout(content, move |gui| feed.update_rows(gui));
        feed
    }
}
impl<T> Builder for FeedBuilder<T> {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
