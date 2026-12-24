use std::{cell::Cell, marker::PhantomData, ops::Range, rc::Rc};

use slotmap::SecondaryMap;

pub use super::outline::TreeItemId;
use super::{
    list_core::{ListCore, ListCoreOptions, Notify},
    outline::Outline,
    rows::{self, Removal},
};
use crate::*;

/// The function that builds the content of an item's row.
type BuildRow<T> = Rc<dyn Fn(&mut Gui, &T) -> NodeId>;
/// What dragging items out of a tree carries, from the items, and the command that does the same from the keyboard.
type DragItems<T> = (CommandId, Rc<dyn Fn(&[(TreeItemId, &T)]) -> DragData>);
/// What an item of a tree accepts drops of, if anything.
type ItemDropTarget<T> = Rc<dyn Fn(TreeItemId, &T) -> Option<DropTarget>>;

/// A list of items that can have more items inside them, such as folders, which the user expands and collapses.
///
/// A tree is a [list view](ListView) whose items are inside each other: it looks and works like one, with the same
/// selection ([`TreeView::builder`] for one item at a time, [`TreeView::multiple_builder`] for any number), activation,
/// action bar and dragging, in a frame that merges with the borders it reaches. What is different:
///
/// - **Items have ids.** Which item is at an index changes whenever one is expanded, so a tree's items are known by the
///   [`TreeItemId`] that [`insert`](WidgetId::insert) returns, which stays the item's until it is removed. Methods do
///   nothing for an item that was removed, so an app can keep ids while it waits for something, such as a folder being
///   read.
/// - **An arrow before each item that has others inside it** points right while it is collapsed and down while it is
///   expanded. Clicking it expands or collapses the item, and leaves the selection as it is. Right expands the current
///   item, or goes to the first one inside it, and Left collapses it, or goes to the one it is inside. The other keys
///   move through the items that are shown, as in a list. A double-click or Enter activates an item, or if the tree has
///   no [`on_activated`](TreeViewBuilder::on_activated), expands or collapses it (one with none inside it presses the
///   default button, as in a list).
/// - **Only items that are shown can be selected**, so that commands never act on something the user can't see.
///   Collapsing an item that a selected one is inside selects the collapsed item instead.
/// - **Items inside others can be added when they are needed**, as the folders on a disk have to be: tell the tree that
///   an item has some with [`set_has_children`](WidgetId::set_has_children), and insert them from
///   [`on_expanded`](TreeViewBuilder::on_expanded), at once or later.
/// - **Items can take drops**, such as files dropped on a folder
///   ([`set_item_drop_targets`](WidgetId::set_item_drop_targets)). Holding a drag over a collapsed item expands it.
///
/// Items next to each other stay in the order the app puts them in. An item remembers whether it is expanded, and so
/// which ones inside it were, while one around it is collapsed.
///
/// Like a list, a tree builds rows only for the items in view and some around them, so the function that builds a row
/// may be called for an item at any time and any number of times. Assistive technology sees a tree, whose items have a
/// level and can be expanded and collapsed.
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui) -> WidgetId<TreeView<String>> {
/// let tree = TreeView::builder("Plants", |gui, name: &String| {
///     Label::builder(name).build(gui)
/// })
/// .grow()
/// .build(gui, |mut context, id| {
///     let tree = context.widget();
///     println!("Selected {:?}", tree.item(context.gui(), id));
/// });
/// let trees = tree.insert(gui, None, "Trees".to_string());
/// tree.insert(gui, Some(trees), "Oak".to_string());
/// tree.insert(gui, Some(trees), "Birch".to_string());
/// tree.set_expanded(gui, trees, true);
/// # tree
/// # }
/// ```
pub struct TreeView<T, M = SingleSelection> {
    /// Shared while rows are built from them, which needs the [`Gui`] that has the tree.
    items: Rc<SecondaryMap<TreeItemId, T>>,
    build_row: BuildRow<T>,
    core: ListCore,
    /// What dragging the selected items carries, if they can be dragged.
    drag: Option<DragItems<T>>,
    item_drop_target: Option<ItemDropTarget<T>>,
    on_expanded: Option<EventFn<TreeItemId, TreeView<T, M>>>,
    mode: PhantomData<M>,
}

impl<T: 'static> TreeView<T, SingleSelection> {
    /// A builder for a tree named `name` where one item is selected at a time, building each item's content with
    /// `build_row`, which returns a widget's handle or a node. `name` is what assistive technology reads for the tree,
    /// usually the same as the text next to it.
    pub fn builder<F, N>(name: &str, build_row: F) -> TreeViewBuilder<T, SingleSelection>
    where
        F: Fn(&mut Gui, &T) -> N + 'static,
        N: Into<NodeId>,
    {
        TreeViewBuilder::new(name, Rc::new(move |gui, item| build_row(gui, item).into()))
    }
}
impl<T: 'static> TreeView<T, MultipleSelection> {
    /// A builder for a tree named `name` where any number of items can be selected, building each item's content with
    /// `build_row`, which returns a widget's handle or a node. `name` is what assistive technology reads for the tree.
    pub fn multiple_builder<F, N>(name: &str, build_row: F) -> TreeViewBuilder<T, MultipleSelection>
    where
        F: Fn(&mut Gui, &T) -> N + 'static,
        N: Into<NodeId>,
    {
        TreeViewBuilder::new(name, Rc::new(move |gui, item| build_row(gui, item).into()))
    }
}
#[cfg(test)]
impl<T, M> TreeView<T, M> {
    /// The row of `id`, if it is shown and built.
    pub(crate) fn row(&self, id: TreeItemId) -> Option<NodeId> {
        let index = self.core.state.borrow().outline.as_ref()?.index(id)?;
        self.core.rows.borrow().row(index)
    }
    /// The items that are shown, from the top.
    pub(crate) fn shown(&self) -> Vec<TreeItemId> {
        self.core.state.borrow().outline.as_ref().unwrap().shown().to_vec()
    }
    /// The node that holds the rows, inside the scroll area.
    pub(crate) fn content(&self) -> NodeId {
        self.core.content
    }
}
impl<T: 'static, M: 'static> Widget for TreeView<T, M> {
    fn framing(&self) -> Framing {
        Framing::Attached
    }
    fn focus_target(&self) -> Option<NodeId> {
        Some(self.core.content)
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
}

/// What a tree view's handle methods need from it, cloned so that the [`Gui`] is free to build rows.
struct TreeParts<T> {
    items: Rc<SecondaryMap<TreeItemId, T>>,
    build_row: BuildRow<T>,
    core: ListCore,
    item_drop_target: Option<ItemDropTarget<T>>,
}

impl<T> TreeParts<T> {
    /// Calls `f` with the tree's outline. Nothing may change the GUI in it.
    fn outline<R>(&self, f: impl FnOnce(&mut Outline) -> R) -> R {
        f(self
            .core
            .state
            .borrow_mut()
            .outline
            .as_mut()
            .expect("a tree has an outline"))
    }
    fn contains(&self, id: TreeItemId) -> bool {
        self.outline(|outline| outline.contains(id))
    }
    /// Builds what the row of `id` holds: the space before it and its content.
    fn build_content(&self, gui: &mut Gui, id: TreeItemId) -> [NodeId; 2] {
        let level = self.outline(|outline| outline.level(id));
        [ListCore::indent(gui, level), (self.build_row)(gui, &self.items[id])]
    }
    /// Builds the row of the item shown at `index`.
    fn build_row(&self, gui: &mut Gui, index: usize, shared: Rc<Cell<usize>>) -> NodeId {
        let id = self.outline(|outline| outline.shown()[index]);
        let content = self.build_content(gui, id);
        let node = self.core.row_node().children(content);
        let row = self.core.build_row(gui, node, shared, None);
        self.set_row_drop_target(gui, row, id);
        row
    }
    /// Has the row of `id` take what the item accepts. The items being dragged don't take themselves, nor do those
    /// inside them.
    fn set_row_drop_target(&self, gui: &mut Gui, row: NodeId, id: TreeItemId) {
        let target = self
            .item_drop_target
            .as_ref()
            .and_then(|target| target(id, &self.items[id]));
        let core = self.core.clone();
        let target = target.map(|target| {
            target.also_only_if(move |gui| {
                let state = core.state.borrow();
                let Some(outline) = state.outline.as_ref().filter(|_| core.is_drag_source(gui)) else {
                    return true;
                };
                let mut dragged = state.selection().into_iter().map(|index| outline.shown()[index]);
                !dragged.any(|dragged| outline.is_inside(id, dragged))
            })
        });
        gui.set_drop_target(row, target);
    }
    /// Builds the rows that should be built, after a change.
    fn arrange(&self, gui: &mut Gui) {
        rows::arrange(gui, &self.core.rows, self.core.content, &|gui, index, shared| {
            self.build_row(gui, index, shared)
        });
        gui.request_redraw();
    }
    /// Makes room for the items that were added to those shown at `range`, if any were.
    fn shown(&self, range: Option<Range<usize>>) {
        if let Some(range) = range {
            self.core.inserted(range.start, range.len());
        }
    }
    /// Deletes the rows of the items that were at `range` among those shown, if any were.
    fn hidden(&self, gui: &mut Gui, range: Option<Range<usize>>) {
        if let Some(range) = range {
            self.core.removed(gui, &Removal::from(range));
        }
    }
    /// The items selected, from the top.
    fn selection(&self) -> Vec<TreeItemId> {
        let state = self.core.state.borrow();
        let shown = state.outline.as_ref().map_or(&[][..], Outline::shown);
        state.selection().into_iter().map(|index| shown[index]).collect()
    }
    /// Makes `change`, which hides or moves items that stay in the tree, and keeps the selection and the keyboard at
    /// the items they were at, or at the nearest shown one around them. Returns whether the selection changed.
    fn keeping_selection(&self, gui: &mut Gui, change: impl FnOnce(&mut Gui)) -> bool {
        let at = |index: Option<usize>| self.outline(|outline| outline.shown().get(index?).copied());
        let (current, anchor) = {
            let state = self.core.state.borrow();
            (state.current, state.anchor)
        };
        let (selection, current, anchor) = (self.selection(), at(current), at(anchor));
        change(gui);
        {
            let mut state = self.core.state.borrow_mut();
            let state = &mut *state;
            let outline = state.outline.as_ref().expect("a tree has an outline");
            let index = |id: TreeItemId| outline.index(outline.nearest_shown(id)?);
            state.selected.fill(false);
            for index in selection.iter().filter_map(|id| index(*id)) {
                state.selected[index] = true;
            }
            (state.current, state.anchor) = (current.and_then(index), anchor.and_then(index));
        }
        self.core.enable_selection_actions(gui);
        self.selection() != selection
    }
    /// Expands or collapses `id`. Returns whether the selection changed.
    fn set_expanded(&self, gui: &mut Gui, id: TreeItemId, expanded: bool) -> bool {
        if self.outline(|outline| !outline.contains(id) || outline.is_expanded(id) == expanded) {
            return false;
        }
        self.keeping_selection(gui, |gui| {
            // The item's own row stays, with another arrow, and those of the items inside it come or go.
            if expanded {
                let range = self.outline(|outline| outline.expand(id));
                self.shown(range);
            } else {
                let range = self.outline(|outline| outline.collapse(id));
                self.hidden(gui, range);
            }
            self.arrange(gui);
        })
    }
}

impl<T: 'static, M: 'static> WidgetId<TreeView<T, M>> {
    fn parts(&self, gui: &Gui) -> Option<TreeParts<T>> {
        let tree = gui.get_widget(*self)?;
        Some(TreeParts {
            items: tree.items.clone(),
            build_row: tree.build_row.clone(),
            core: tree.core.clone(),
            item_drop_target: tree.item_drop_target.clone(),
        })
    }
    fn outline<R>(&self, gui: &Gui, f: impl FnOnce(&Outline) -> R) -> Option<R> {
        gui.get_widget(*self)?.core.state.borrow().outline.as_ref().map(f)
    }
    /// The items, to change. Rows are built from them, and can't be meanwhile.
    ///
    /// # Panics
    ///
    /// Panics if a row is being built, whose function changes the tree.
    fn items_mut<'a>(&self, gui: &'a mut Gui) -> Option<&'a mut SecondaryMap<TreeItemId, T>> {
        let tree = gui.get_widget_mut(*self)?;
        Some(Rc::get_mut(&mut tree.items).expect("the function that builds a tree's rows can't change its items"))
    }

    /// How many items there are, whether or not they are shown. `0` if the tree has been deleted.
    pub fn len(&self, gui: &Gui) -> usize {
        self.outline(gui, Outline::len).unwrap_or(0)
    }
    /// Whether there are no items. `true` if the tree has been deleted.
    pub fn is_empty(&self, gui: &Gui) -> bool {
        self.len(gui) == 0
    }
    /// Whether `id` is in the tree, rather than removed. `false` if the tree has been deleted.
    pub fn contains(&self, gui: &Gui, id: TreeItemId) -> bool {
        self.outline(gui, |outline| outline.contains(id)).unwrap_or(false)
    }
    /// The item `id`, or `None` if it was removed or the tree has been deleted.
    pub fn item(&self, gui: &Gui, id: TreeItemId) -> Option<T>
    where
        T: Clone,
    {
        gui.get_widget(*self)?.items.get(id).cloned()
    }
    /// The item that `id` is inside. `None` if it is at the top level or was removed.
    pub fn parent(&self, gui: &Gui, id: TreeItemId) -> Option<TreeItemId> {
        self.outline(gui, |outline| outline.parent(id)).flatten()
    }
    /// The items directly inside `parent`, or those at the top level for `None`, in order. Empty if `parent` was
    /// removed or the tree has been deleted.
    pub fn children(&self, gui: &Gui, parent: Option<TreeItemId>) -> Vec<TreeItemId> {
        self.outline(gui, |outline| outline.children(parent).to_vec())
            .unwrap_or_default()
    }

    /// Adds `item` after the others inside `parent`, or at the top level for `None`, and returns its id. It is
    /// collapsed, and `parent` stays as it is. The selection stays on the same items, without calling the handler.
    ///
    /// Does nothing if `parent` was removed or the tree has been deleted, and returns an id that no item has.
    pub fn insert(&self, gui: &mut Gui, parent: Option<TreeItemId>, item: T) -> TreeItemId {
        self.extend(gui, parent, [item]).first().copied().unwrap_or_default()
    }
    /// Adds `item` as [`insert`](Self::insert) does, at `position` among the items inside `parent`, moving those after
    /// it along.
    ///
    /// # Panics
    ///
    /// Panics if `position` is greater than the number of items inside `parent`.
    pub fn insert_at(&self, gui: &mut Gui, parent: Option<TreeItemId>, position: usize, item: T) -> TreeItemId {
        self.insert_all(gui, parent, Some(position), [item])
            .first()
            .copied()
            .unwrap_or_default()
    }
    /// Adds several items as [`insert`](Self::insert) does, which is faster than one at a time, and returns their ids,
    /// in order. Empty if `parent` was removed or the tree has been deleted.
    pub fn extend(
        &self,
        gui: &mut Gui,
        parent: Option<TreeItemId>,
        items: impl IntoIterator<Item = T>,
    ) -> Vec<TreeItemId> {
        self.insert_all(gui, parent, None, items)
    }
    /// Adds `items` at `position` inside `parent`, or after the others there.
    fn insert_all(
        &self,
        gui: &mut Gui,
        parent: Option<TreeItemId>,
        position: Option<usize>,
        new_items: impl IntoIterator<Item = T>,
    ) -> Vec<TreeItemId> {
        let Some(core) = gui.get_widget(*self).map(|tree| tree.core.clone()) else {
            return Vec::new();
        };
        let Some(items) = self.items_mut(gui) else {
            return Vec::new();
        };
        if parent.is_some_and(|parent| !items.contains_key(parent)) {
            return Vec::new();
        }
        // The app's iterator runs before anything is borrowed.
        let new_items: Vec<T> = new_items.into_iter().collect();
        let ids: Vec<TreeItemId> = {
            let mut state = core.state.borrow_mut();
            let outline = state.outline.as_mut().expect("a tree has an outline");
            let len = outline.children(parent).len();
            let position = position.unwrap_or(len);
            assert!(position <= len, "position {position} is out of range for {len} items");
            (new_items.into_iter().enumerate())
                .map(|(offset, item)| {
                    let id = outline.insert(parent, position + offset);
                    items.insert(id, item);
                    id
                })
                .collect()
        };
        if let (Some(first), Some(parts)) = (ids.first(), self.parts(gui)) {
            let range = parts.outline(|outline| outline.show(*first, ids.len()));
            parts.shown(range);
            parts.arrange(gui);
        }
        ids
    }
    /// Removes `id` and everything inside it, without calling the handler, and returns the item. The selection stays
    /// on the other items. `None` if it was removed before or the tree has been deleted.
    pub fn remove(&self, gui: &mut Gui, id: TreeItemId) -> Option<T> {
        let parts = self.parts(gui).filter(|parts| parts.contains(id))?;
        let range = parts.outline(|outline| outline.hide(id));
        parts.hidden(gui, range);
        let removed = parts.outline(|outline| outline.remove(id));
        // The items can't change while the parts share them.
        let core = parts.core.clone();
        drop(parts);
        let items = self.items_mut(gui)?;
        let mut item = None;
        for removed in removed {
            let value = items.remove(removed);
            if removed == id {
                item = value;
            }
        }
        self.parts(gui)?.arrange(gui);
        core.enable_selection_actions(gui);
        item
    }
    /// Removes every item, without calling the handler. Does nothing if the tree has been deleted.
    pub fn clear(&self, gui: &mut Gui) {
        let Some(items) = self.items_mut(gui) else {
            return;
        };
        items.clear();
        let Some(parts) = self.parts(gui) else {
            return;
        };
        parts.outline(Outline::clear);
        parts.core.state.borrow_mut().reset(0);
        rows::clear(gui, &parts.core.rows, parts.core.content);
        parts.core.rows.borrow_mut().replaced(0, &parts.core.scroll);
        parts.arrange(gui);
        parts.core.enable_selection_actions(gui);
    }
    /// Replaces the item `id`, building its row's content again. It stays where it is, with what is inside it, and
    /// selected if it was. Does nothing if it was removed or the tree has been deleted.
    pub fn set_item(&self, gui: &mut Gui, id: TreeItemId, item: T) {
        let Some(value) = self.items_mut(gui).and_then(|items| items.get_mut(id)) else {
            return;
        };
        *value = item;
        let Some(parts) = self.parts(gui) else {
            return;
        };
        let index = parts.outline(|outline| outline.index(id));
        let row = index.and_then(|index| parts.core.rows.borrow().row(index));
        if let Some(row) = row {
            gui.delete_children(row);
            for content in parts.build_content(gui, id) {
                gui.add_child(row, content);
            }
            parts.set_row_drop_target(gui, row, id);
        }
    }
    /// Moves `id`, with everything inside it, to `position` among the items inside `parent`, or at the top level for
    /// `None`, as they are without it: to move an item down by one within its parent, give the position it has now
    /// plus one. Its id stays the same, and so does the selection, unless the item is no longer shown: the item around
    /// it that is shown is selected instead, without calling the handler.
    ///
    /// Returns whether it moved: an item can't go inside itself, or inside one of those inside it, and `false` is also
    /// returned if `id` or `parent` was removed or the tree has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `position` is greater than the number of other items inside `parent`.
    pub fn move_item(&self, gui: &mut Gui, id: TreeItemId, parent: Option<TreeItemId>, position: usize) -> bool {
        let Some(parts) = self.parts(gui).filter(|parts| parts.contains(id)) else {
            return false;
        };
        if parent
            .is_some_and(|parent| parts.outline(|outline| !outline.contains(parent) || outline.is_inside(parent, id)))
        {
            return false;
        }
        let len = parts.outline(|outline| outline.children(parent).iter().filter(|child| **child != id).count());
        assert!(position <= len, "position {position} is out of range for {len} items");
        parts.keeping_selection(gui, |gui| {
            let range = parts.outline(|outline| outline.hide(id));
            parts.hidden(gui, range);
            let range = parts.outline(|outline| {
                outline.detach(id);
                outline.attach(id, parent, position);
                outline.show(id, 1)
            });
            parts.shown(range);
            parts.arrange(gui);
        });
        true
    }

    /// Whether `id` is expanded, so that the items inside it show while it does. `false` if it was removed or the tree
    /// has been deleted.
    pub fn is_expanded(&self, gui: &Gui, id: TreeItemId) -> bool {
        self.outline(gui, |outline| outline.is_expanded(id)).unwrap_or(false)
    }
    /// Expands or collapses `id`, as clicking its arrow does. Expanding an item with others inside it calls
    /// [`on_expanded`](TreeViewBuilder::on_expanded) with the next events the host runs, so that they can be added
    /// then. If a selected item is inside one that is collapsed, the collapsed one is selected instead, without calling
    /// the handler.
    ///
    /// An item that has none inside it can be expanded too: it shows them once they are added. Does nothing if `id`
    /// was removed or the tree has been deleted.
    pub fn set_expanded(&self, gui: &mut Gui, id: TreeItemId, expanded: bool) {
        self.expand(gui, id, expanded);
    }
    /// Expands or collapses `id`, and returns whether the selection changed.
    fn expand(&self, gui: &mut Gui, id: TreeItemId, expanded: bool) -> bool {
        let Some(parts) = self.parts(gui) else {
            return false;
        };
        let was_expanded = self.is_expanded(gui, id);
        let changed = parts.set_expanded(gui, id, expanded);
        if expanded
            && !was_expanded
            && parts.outline(|outline| outline.has_children(id))
            && let Some(on_expanded) = gui.get_widget(*self).and_then(|tree| tree.on_expanded.clone())
        {
            gui.queue_event(*self, &on_expanded, id);
        }
        changed
    }
    /// Expands the items that `id` is inside, so that it shows.
    fn expand_around(&self, gui: &mut Gui, id: TreeItemId) {
        let mut around = self.parent(gui, id);
        while let Some(item) = around {
            self.expand(gui, item, true);
            around = self.parent(gui, item);
        }
    }
    /// Says whether `id` has items inside it that aren't in the tree yet: while it does, it has an arrow, so that the
    /// user can expand it, and the app inserts them when [`on_expanded`](TreeViewBuilder::on_expanded) is called.
    /// Inserting the first one ends this. If there turn out to be none, set it to `false`. The default is `false`,
    /// and makes no difference to an item with others inside it. Does nothing if `id` was removed or the tree has
    /// been deleted.
    pub fn set_has_children(&self, gui: &mut Gui, id: TreeItemId, has_children: bool) {
        if let Some(parts) = self.parts(gui).filter(|parts| parts.contains(id)) {
            parts.outline(|outline| outline.set_expects_children(id, has_children));
            gui.request_redraw();
        }
    }
    /// Scrolls `id` into view, after the next layout, and expands the items it is inside. The focus and the selection
    /// stay as they are. Does nothing if `id` was removed or the tree has been deleted.
    pub fn reveal_item(&self, gui: &mut Gui, id: TreeItemId) {
        self.expand_around(gui, id);
        let Some(parts) = self.parts(gui) else {
            return;
        };
        if let Some(index) = parts.outline(|outline| outline.index(id)) {
            parts.core.rows.borrow_mut().reveal(index);
            gui.request_redraw();
        }
    }
    /// Builds the rows that came into view, after a layout.
    fn update_rows(&self, gui: &mut Gui) {
        let Some(parts) = self.parts(gui) else {
            return;
        };
        let core = &parts.core;
        let current = core.state.borrow().current;
        core.rows.borrow_mut().set_current(current);
        rows::update(gui, &core.rows, &core.scroll, core.content, &|gui, index, shared| {
            parts.build_row(gui, index, shared)
        });
    }

    /// Gives the tree an action bar, attached above its frame as a [list](ListView)'s is, with commands that act on the
    /// selected items, which are enabled only while something is selected.
    ///
    /// # Panics
    ///
    /// Panics if a command isn't in `gui`, because it was created in another one.
    pub fn set_selection_actions(&self, gui: &mut Gui, actions: impl IntoIterator<Item = impl Into<ActionBarItem>>) {
        if let Some(parts) = self.parts(gui) {
            parts.core.set_selection_actions(gui, (*self).into(), actions);
        }
    }
    /// Removes the actions on the selected items from the action bar, and enables their commands again, which are then
    /// the app's to enable. The same as [`set_selection_actions`](Self::set_selection_actions) with no actions.
    pub fn remove_selection_actions(&self, gui: &mut Gui) {
        self.set_selection_actions(gui, Vec::<ActionBarItem>::new());
    }
    /// Puts a button for each of `actions` in the tree's action bar, after those that act on the selection
    /// ([`set_selection_actions`](Self::set_selection_actions)), for what acts on the tree itself rather than on
    /// selected items, such as New Folder and Paste in a list of files. It replaces those given before, and
    /// [`remove_list_actions`](Self::remove_list_actions) removes them.
    ///
    /// They are [`MetricRole::SPACING_SECTION`] from the others, and the tree doesn't enable or disable their commands,
    /// so they can be used in an empty tree, unless the app disables them. In a tree too narrow for them all, they are
    /// the first to go into the bar's "…" menu. What acts on more than the tree, such as Undo, goes in the app action
    /// bar ([`Gui::set_app_actions`]).
    ///
    /// # Panics
    ///
    /// Panics if a command isn't in `gui`, because it was created in another one.
    pub fn set_list_actions(&self, gui: &mut Gui, actions: impl IntoIterator<Item = impl Into<ActionBarItem>>) {
        if let Some(parts) = self.parts(gui) {
            parts.core.set_list_actions(gui, (*self).into(), actions);
        }
    }
    /// Removes the actions that act on the tree itself. The same as [`set_list_actions`](Self::set_list_actions) with
    /// none.
    pub fn remove_list_actions(&self, gui: &mut Gui) {
        self.set_list_actions(gui, Vec::<ActionBarItem>::new());
    }
    /// Lets the selected items be dragged out of the tree, carrying what `data` makes of them and their ids, from the
    /// top, to drop on something that accepts it, as a [list](ListView)'s can be. An item goes with what is inside it, whether
    /// or not that shows, so `data` gets only the items that are selected. With multiple selection, that can be both
    /// an item and one inside it.
    ///
    /// `alternative` is the command that does the same from the keyboard, such as Copy or Move To (DESIGN.md,
    /// principle 7), and the items can be dragged only while it is enabled. A drag can be dropped on another item of
    /// the tree too, if that [accepts it](Self::set_item_drop_targets), such as to move one folder into another with
    /// [`move_item`](Self::move_item).
    pub fn set_drag<F>(&self, gui: &mut Gui, alternative: CommandId, data: F)
    where
        F: Fn(&[(TreeItemId, &T)]) -> DragData + 'static,
    {
        if let Some(tree) = gui.get_widget_mut(*self) {
            tree.drag = Some((alternative, Rc::new(data)));
            tree.core.state.borrow_mut().draggable = true;
        }
    }
    /// Makes the tree as a whole accept drops of what `target` accepts, or stops it with `None`, with the ring around
    /// its frame, as for a [list](ListView). Something
    /// dragged over an item that accepts it goes to the item ([`set_item_drop_targets`](Self::set_item_drop_targets)).
    pub fn set_drop_target(&self, gui: &mut Gui, target: Option<DropTarget>) {
        if let Some(parts) = self.parts(gui) {
            gui.set_drop_target(parts.core.frame, target);
        }
    }
    /// Lets things be dropped on the tree's items, such as files on a folder: `target` gives what an item accepts, or
    /// `None` if it accepts nothing. The ring goes around the item's row, and holding something over a collapsed item
    /// expands it.
    ///
    /// `target` is called whenever an item's row is built, like the function that builds its content, so what it
    /// returns must depend only on the item. Each [`DropTarget`] names the command that does the same without a
    /// pointer. Items dragged from the tree itself can't be dropped on one of them, or on anything inside one.
    ///
    /// ```no_run
    /// # use frit::*;
    /// # struct Folder { writable: bool }
    /// # fn example(gui: &mut Gui, tree: WidgetId<TreeView<Folder>>, paste: CommandId) {
    /// tree.set_item_drop_targets(gui, move |id, folder| {
    ///     let target = DropTarget::files(paste, move |_context, files| {
    ///         println!("Move {files:?} to {id:?}")
    ///     });
    ///     folder.writable.then_some(target)
    /// });
    /// # }
    /// ```
    pub fn set_item_drop_targets<F>(&self, gui: &mut Gui, target: F)
    where
        F: Fn(TreeItemId, &T) -> Option<DropTarget> + 'static,
    {
        let Some(tree) = gui.get_widget_mut(*self) else {
            return;
        };
        tree.item_drop_target = Some(Rc::new(target));
        tree.core.state.borrow_mut().item_drops = true;
        let Some(parts) = self.parts(gui) else {
            return;
        };
        let rows: Vec<(TreeItemId, NodeId)> = {
            let rows = parts.core.rows.borrow();
            parts.outline(|outline| {
                (outline.shown().iter().enumerate())
                    .filter_map(|(index, id)| Some((*id, rows.row(index)?)))
                    .collect()
            })
        };
        for (id, row) in rows {
            parts.set_row_drop_target(gui, row, id);
        }
    }
    /// Selects `ids`, and only them, without calling the handler, and shows them.
    fn select(&self, gui: &mut Gui, ids: impl IntoIterator<Item = TreeItemId>) {
        let ids: Vec<TreeItemId> = ids.into_iter().collect();
        for id in &ids {
            self.expand_around(gui, *id);
        }
        if let Some(parts) = self.parts(gui) {
            let indices: Vec<usize> =
                parts.outline(|outline| ids.into_iter().filter_map(|id| outline.index(id)).collect());
            parts.core.select(gui, indices);
        }
    }
}
impl<T: 'static> WidgetId<TreeView<T, SingleSelection>> {
    /// The selected item, or `None` if nothing is selected or the tree has been deleted.
    pub fn selected_item(&self, gui: &Gui) -> Option<TreeItemId> {
        self.parts(gui)?.selection().first().copied()
    }
    /// Selects `id`, or nothing, without calling the handler, and expands the items it is inside, since only items that
    /// are shown can be selected. To scroll to it too, call [`reveal_item`](Self::reveal_item). Nothing is selected if
    /// `id` was removed. Does nothing if the tree has been deleted.
    pub fn set_selected_item(&self, gui: &mut Gui, id: Option<TreeItemId>) {
        self.select(gui, id);
    }
}
impl<T: 'static> WidgetId<TreeView<T, MultipleSelection>> {
    /// The selected items, from the top. Empty if the tree has been deleted.
    pub fn selected_items(&self, gui: &Gui) -> Vec<TreeItemId> {
        self.parts(gui).map(|parts| parts.selection()).unwrap_or_default()
    }
    /// Selects `ids`, and only them, without calling the handler, and expands the items they are inside, since only
    /// items that are shown can be selected. Those that were removed are left out. Does nothing if the tree has been
    /// deleted.
    pub fn set_selected_items(&self, gui: &mut Gui, ids: impl IntoIterator<Item = TreeItemId>) {
        self.select(gui, ids);
    }
    /// Whether `id` is selected. `false` if it was removed or the tree has been deleted.
    pub fn is_item_selected(&self, gui: &Gui, id: TreeItemId) -> bool {
        let Some(tree) = gui.get_widget(*self) else {
            return false;
        };
        let state = tree.core.state.borrow();
        let index = state.outline.as_ref().and_then(|outline| outline.index(id));
        index.is_some_and(|index| state.selected[index])
    }
    /// Selects `id`, expanding the items it is inside, or deselects it, leaving the others as they are, without calling
    /// the handler. Does nothing if it was removed or the tree has been deleted.
    pub fn set_item_selected(&self, gui: &mut Gui, id: TreeItemId, selected: bool) {
        if selected {
            self.expand_around(gui, id);
        }
        if let Some(parts) = self.parts(gui)
            && let Some(index) = parts.outline(|outline| outline.index(id))
        {
            parts.core.set_selected(gui, index, selected);
        }
    }
}

/// Builds a [`TreeView`]. Create one with [`TreeView::builder`] or [`TreeView::multiple_builder`].
///
/// The builder's style is the tree view's, the node placed in the parent; the tree scrolls inside it, in a panel. Give
/// it a size, or [`Builder::grow`], or make it [as tall as its items](Self::fit_height). It starts empty: add the items
/// with [`insert`](WidgetId::insert) on the handle that building it returns.
#[must_use]
pub struct TreeViewBuilder<T, M> {
    node: NodeBuilder,
    name: String,
    build_row: BuildRow<T>,
    on_activated: Option<EventFn<TreeItemId, TreeView<T, M>>>,
    on_expanded: Option<EventFn<TreeItemId, TreeView<T, M>>>,
    activate_on_click: bool,
    fit_height: bool,
}

impl<T: 'static, M: 'static> TreeViewBuilder<T, M> {
    fn new(name: &str, build_row: BuildRow<T>) -> Self {
        TreeViewBuilder {
            node: NodeBuilder::new(),
            name: name.to_string(),
            build_row,
            on_activated: None,
            on_expanded: None,
            activate_on_click: false,
            fit_height: false,
        }
    }
    /// Calls `on_activated` with the item the user activates, with a double-click or Enter, such as opening a file (or
    /// a single click, with [`activate_on_click`](Self::activate_on_click)). Without it, they expand or collapse the
    /// item, or if it has none inside it, press the [default button](Gui::set_default_button), if there is one.
    pub fn on_activated<F>(mut self, on_activated: F) -> Self
    where
        F: Fn(EventContext<TreeView<T, M>>, TreeItemId) + 'static,
    {
        self.on_activated = Some(EventFn::new(on_activated));
        self
    }
    /// Calls `on_expanded` with each item that is expanded and has others inside it, or is
    /// [said to](WidgetId::set_has_children): by the user, or by the app with [`set_expanded`](WidgetId::set_expanded)
    /// or by revealing or selecting an item inside it. This is where the app adds the items inside it, if it hasn't
    /// yet ([`children`](WidgetId::children) is empty). It needn't do so at once: it can start reading a folder, and
    /// insert what is in it when that is done.
    pub fn on_expanded<F>(mut self, on_expanded: F) -> Self
    where
        F: Fn(EventContext<TreeView<T, M>>, TreeItemId) + 'static,
    {
        self.on_expanded = Some(EventFn::new(on_expanded));
        self
    }
    /// Makes a single click activate an item, rather than a double-click, for trees whose items act at once, such as
    /// the folders in a file manager's sidebar. The click selects the item too, and activates it when the button is
    /// released over it, unless the pointer dragged it or a modifier was held. Clicking an arrow doesn't activate the
    /// item. Enter activates the current item either way.
    pub fn activate_on_click(mut self) -> Self {
        self.activate_on_click = true;
        self
    }
    /// Makes the tree as tall as the items that are shown, for one with a few items among other controls, such as in a
    /// command's form, so expanding one makes it taller. Limit it with [`max_height`](Builder::max_height): with more items than fit in that, it is that tall and
    /// scrolls. In a column without room for it, it gives way to what else is there ([`Shrink::Squeeze`]).
    ///
    /// The default is only as tall as the tree is told to be, by [`grow`](Builder::grow) or a minimum height, whatever
    /// is in it, so that a window doesn't change with its items.
    pub fn fit_height(mut self) -> Self {
        self.fit_height = true;
        self.node = self.node.modify_style(|style| style.shrink = Shrink::Squeeze);
        self
    }
    /// Creates the tree, raising each change of selection with `on_selection`.
    fn finish(
        self,
        gui: &mut Gui,
        multiple: bool,
        on_selection: impl Fn(&mut EventExecutor, WidgetId<TreeView<T, M>>, Vec<TreeItemId>) + 'static,
    ) -> WidgetId<TreeView<T, M>> {
        let TreeViewBuilder {
            mut node,
            name,
            build_row,
            on_activated,
            on_expanded,
            activate_on_click,
            fit_height,
        } = self;
        let drop_target = node.take_drop_target();
        let mut core = ListCore::new(
            gui,
            ListCoreOptions {
                name: &name,
                multiple,
                layout: ListLayout::Rows,
                outline: Some(Outline::default()),
                activate_on_click,
                handles_activation: on_activated.is_some(),
                fit_height,
                column_count: 0,
                drop_target,
            },
        );
        let content = core.content;
        let tree = ListCore::style_owner(node).child(core.frame).build_widget(
            gui,
            TreeView {
                items: Rc::new(SecondaryMap::new()),
                build_row,
                core: core.clone(),
                drag: None,
                item_drop_target: None,
                on_expanded,
                mode: PhantomData::<M>,
            },
        );
        // What the rows and the content tell the tree, raised as the app's events with the tree as their source.
        let notify = EventFn::<Notify>::new(move |mut context, notify| {
            let gui = context.gui();
            let Some(parts) = tree.parts(gui) else {
                return;
            };
            // Expands or collapses an item, which the keyboard is then at or near, as the user asked.
            let expand = |gui: &mut Gui, id: TreeItemId, expanded: bool| {
                let changed = tree.expand(gui, id, expanded);
                if !expanded && let Some(index) = parts.outline(|outline| outline.index(id)) {
                    // It may have been scrolled past, with the items inside it in view.
                    parts.core.rows.borrow_mut().reveal(index);
                }
                changed
            };
            match notify {
                Notify::Selection => {
                    parts.core.enable_selection_actions(gui);
                    on_selection(context.executor(), tree, parts.selection());
                }
                Notify::Activate(index) => {
                    let Some(id) = parts.outline(|outline| outline.shown().get(index).copied()) else {
                        return;
                    };
                    if let Some(on_activated) = &on_activated {
                        context.executor().queue_from(tree, on_activated, id);
                    } else if parts.outline(|outline| outline.has_children(id)) {
                        let expanded = tree.is_expanded(gui, id);
                        if expand(gui, id, !expanded) {
                            on_selection(context.executor(), tree, parts.selection());
                        }
                    } else {
                        gui.press_default_button();
                    }
                }
                Notify::Expand(id, expanded) => {
                    if expand(gui, id, expanded) {
                        on_selection(context.executor(), tree, parts.selection());
                    }
                }
                Notify::Focus => gui.set_focus(content),
                Notify::Drag => {
                    let drag = gui.get_widget(tree).and_then(|tree| tree.drag.clone());
                    let Some((alternative, data)) = drag else {
                        return;
                    };
                    let items: Vec<(TreeItemId, &T)> = (parts.selection().into_iter())
                        .map(|id| (id, &parts.items[id]))
                        .collect();
                    let data = data(&items);
                    gui.start_drag(alternative, data);
                }
            }
        });
        core.set_notify(gui, notify);
        if let Some(tree) = gui.get_widget_mut(tree) {
            tree.core = core;
        }
        gui.set_after_layout(content, move |gui| tree.update_rows(gui));
        tree
    }
}
impl<T: 'static> TreeViewBuilder<T, SingleSelection> {
    /// Creates the tree, which calls `on_selected` with the item the user selects, or that is selected because the user
    /// collapsed an item around the one that was.
    pub fn build<F>(self, gui: &mut Gui, on_selected: F) -> WidgetId<TreeView<T, SingleSelection>>
    where
        F: Fn(EventContext<TreeView<T, SingleSelection>>, TreeItemId) + 'static,
    {
        let on_selected = EventFn::new(on_selected);
        self.finish(gui, false, move |executor, tree, selection| {
            if let Some(id) = selection.first() {
                executor.queue_from(tree, &on_selected, *id);
            }
        })
    }
}
impl<T: 'static> TreeViewBuilder<T, MultipleSelection> {
    /// Creates the tree, which calls `on_selected` with the selected items, from the top, whenever the user changes the
    /// selection, or collapses an item around one that was selected.
    pub fn build<F>(self, gui: &mut Gui, on_selected: F) -> WidgetId<TreeView<T, MultipleSelection>>
    where
        F: Fn(EventContext<TreeView<T, MultipleSelection>>, Vec<TreeItemId>) + 'static,
    {
        let on_selected = EventFn::new(on_selected);
        self.finish(gui, true, move |executor, tree, selection| {
            executor.queue_from(tree, &on_selected, selection);
        })
    }
}
impl<T, M> Builder for TreeViewBuilder<T, M> {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
