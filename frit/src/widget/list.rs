use std::{cell::Cell, cmp::Ordering, hash::Hash, marker::PhantomData, rc::Rc};

use super::{
    list_core::{ListCore, ListCoreOptions, ListState, Notify},
    rows::{self, Removal},
    table::{self, Compare, HeaderEvent, SharedTable, TableState},
};
use crate::*;

/// How a [`ListView`] arranges its items.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ListLayout {
    /// One item per row, as wide as the list. Up and Down move between them.
    #[default]
    Rows,
    /// Equal cells, as many to a line as fit, like a file manager's icon view. Left and Right move to the previous and
    /// next item, and Up and Down to the one in the line above or below.
    Grid {
        /// The least width of a cell in grid units, which should suit the content `build_row` makes. The cells of a
        /// line share the width left over, and a line is as tall as its tallest cell. Content that can be wider than
        /// this should wrap or [end in an ellipsis](LabelBuilder::ellipsize).
        ///
        /// The list is at least one cell wide, and has more to a line only if it is given more width, by stretching or
        /// growing it or with a [minimum width](Builder::min_width).
        cell_width: i32,
    },
    /// One item per row, with a cell for each of the list's [columns](ListViewBuilder::columns), below a header of
    /// their headings. Up and Down move between the rows.
    Table,
}

impl ListLayout {
    /// The least width of a grid's cells in grid units, or `None` for rows.
    ///
    /// # Panics
    ///
    /// Panics if it isn't positive.
    pub(super) fn cell_width(self) -> Option<i32> {
        match self {
            ListLayout::Rows | ListLayout::Table => None,
            ListLayout::Grid { cell_width } => {
                assert!(
                    cell_width > 0,
                    "a list's cells must be wider than {cell_width} grid units"
                );
                Some(cell_width)
            }
        }
    }
    /// The spacing of the node that holds the rows: a grid's cells are spaced apart, and from the panel's border by the
    /// same amount.
    pub(super) fn metric_style(self) -> MetricStyle {
        match self {
            ListLayout::Rows | ListLayout::Table => MetricStyle::new(),
            ListLayout::Grid { .. } => MetricStyle::new().gap(MetricRole::GRID).padding(MetricRole::GRID),
        }
    }
}

/// The function that builds the content of an item's row.
type BuildRow<T> = Rc<dyn Fn(&mut Gui, &T) -> NodeId>;
/// What dragging items out of a list carries, from the items, and the command that does the same from the keyboard.
type DragItems<T> = (CommandId, Rc<dyn Fn(&[&T]) -> DragData>);

/// What an item accepts drops of, if anything.
type ItemDropTarget<T> = Rc<dyn Fn(&T) -> Option<DropTarget>>;

/// A list of items the user can select, scrolled vertically in a frame. For items to read, such as the messages of a
/// conversation, use a [`Feed`].
///
/// Its rows are in a framed region (DESIGN.md, Surfaces and borders): where the list reaches the borders of the window,
/// a panel or a splitter's pane, its frame extends to them and merges with theirs, so a list fills a sidebar with no
/// frame of its own.
///
/// The list owns its items, of the app's own type `T`, and builds each item's content with the function given to its
/// builder, inside a row that draws the selection. Change the items through its [`WidgetId`]: one at a time (`insert`,
/// `remove`, `set_item`), all of them at once, keeping the selection on those that are still there
/// ([`update_items`](WidgetId::update_items)), or for a list of something else, `set_items`.
///
/// - **Single selection** ([`ListView::builder`]): clicking a row, or moving to it with the arrow keys, selects it.
/// - **Multiple selection** ([`ListView::multiple_builder`]): clicking selects only the row clicked, Ctrl+click
///   (Command+click on macOS) adds or removes a row, and Shift+click selects the rows from the last one clicked. From
///   the keyboard, the arrow keys move and select, Shift with them extends the selection, Ctrl with them moves without
///   selecting, Space adds or removes the current row, and Ctrl+A selects every row.
///
/// A list can have an **action bar**, attached above its frame: first the commands that act on the selected items, such
/// as Delete, which are enabled while something is selected
/// ([`set_selection_actions`](WidgetId::set_selection_actions)), then those that act on the list itself, such as Paste
/// ([`set_list_actions`](WidgetId::set_list_actions)).
///
/// Home and End go to the first and last item, Page Up and Page Down by the height of the list, and Enter or a
/// double-click activates the current item (see [`on_activated`](ListViewBuilder::on_activated)), or a single click
/// for lists whose items act at once, such as a sidebar of places
/// ([`activate_on_click`](ListViewBuilder::activate_on_click)). Where the app does nothing with activated items, that
/// presses the default button instead. The list is one stop
/// for Tab, and the focus indicator goes around it; [`Gui::set_focus`] gives it the focus from the app. Assistive
/// technology sees a list box whose options are named by the labels in the rows.
///
/// A list can let its selected items be dragged out of it ([`set_drag`](WidgetId::set_drag)), to drop on something
/// that accepts them. Dropping on a list is up to the app ([`Builder::drop_target`], or
/// [`set_drop_target`](WidgetId::set_drop_target) on its handle), and the ring goes around the list's frame. Its items
/// can take drops too, such as files on a folder ([`set_item_drop_targets`](WidgetId::set_item_drop_targets)), and the
/// ring then goes around the item.
///
/// **Long lists.** A list has rows only for the items in view and some around them, so it can hold tens of thousands.
/// Others are built, with the function given to its builder, when they scroll into view, and deleted when they are far
/// out of it. So a row shows its item and nothing else: the function may be called for an item at any time and any
/// number of times, and what a control in a row changes goes back into the item ([`set_item`](WidgetId::set_item)),
/// since the control doesn't last. Rows can differ in height. The heights of rows that were never in view are
/// estimated, so the scrollbar's handle can move a little as they turn out otherwise.
///
/// **Tables.** A list with [columns](ListViewBuilder::columns) can be shown as a table ([`ListLayout::Table`]), as a
/// file manager's details view is, and switch between that and rows or a grid with
/// [`set_layout`](WidgetId::set_layout), keeping its items, its selection and its commands. A list that is only a table
/// is built with [`ListView::table_builder`] or [`ListView::multiple_table_builder`].
///
/// - The rows are selected whole, as in any list. Above them, inside the list's frame, is a header with the columns'
///   headings, which doesn't scroll.
/// - Clicking the heading of a [sortable](Column::sort_by) column sorts the items by it, ascending, and clicking it
///   again sorts them descending. An arrow beside the heading shows it. **The list reorders its own items**, so their
///   indices change, and the selection stays on the same items. It sorts new items given to
///   [`set_items`](WidgetId::set_items), but `insert` and `set_item` put an item where the app says: call
///   [`sort_items`](WidgetId::sort_items) after them to put it in its place. The order doesn't depend on the layout, so
///   an app can offer [`set_sort`](WidgetId::set_sort) for rows and grids too.
/// - The columns always fill the table's width, one of them growing to take what the others leave. Dragging the divider
///   between two headings gives width to the column on one side from the other. When the table is too narrow for its
///   columns, the [growing](Column::grow) one keeps its width, the others get narrower, as far as their headings, and
///   then the last are left out until there is room again. There is no horizontal scrolling, so a table should have few
///   enough columns to fit; the rest can go in a pane beside it.
/// - The header is one stop for Tab. Left and Right move between the headings, Enter or Space sorts, and Shift+Left and
///   Shift+Right move the divider after the heading (before it, for the last).
///
/// Create one with [`ListView::builder`] or [`ListView::multiple_builder`].
pub struct ListView<T, M = SingleSelection> {
    /// Shared while rows are built from them, which needs the [`Gui`] that has the list.
    items: Rc<Vec<T>>,
    build_row: BuildRow<T>,
    core: ListCore,
    /// What dragging the selected items carries, if they can be dragged.
    drag: Option<DragItems<T>>,
    /// What each item accepts drops of, if items do.
    item_drop_target: Option<ItemDropTarget<T>>,
    /// The columns of the list as a table, if it has any.
    table: Option<Table<T>>,
    mode: PhantomData<M>,
}

/// What a list with columns has for its table layout and its order.
struct Table<T> {
    columns: Rc<Vec<Column<T>>>,
    state: SharedTable,
    /// The order of items that comes before the column's, in either direction.
    group_order: Option<Compare<T>>,
    header: NodeId,
    headings: Vec<NodeId>,
}

impl<T> Clone for Table<T> {
    fn clone(&self) -> Self {
        Table {
            columns: self.columns.clone(),
            state: self.state.clone(),
            group_order: self.group_order.clone(),
            header: self.header,
            headings: self.headings.clone(),
        }
    }
}
impl<T> Table<T> {
    /// The order of two items as they are sorted now. `None` if they aren't.
    fn order(&self) -> Option<impl Fn(&T, &T) -> Ordering + use<T>> {
        let sort = self.state.borrow().sort?;
        let compare = self.columns[sort.column].compare.clone()?;
        let group = self.group_order.clone();
        Some(move |a: &T, b: &T| {
            let group = group.as_ref().map_or(Ordering::Equal, |group| group(a, b));
            group.then_with(|| match sort.direction {
                SortDirection::Ascending => compare(a, b),
                SortDirection::Descending => compare(b, a),
            })
        })
    }
    /// Sorts by `sort` from now on.
    ///
    /// # Panics
    ///
    /// Panics if there is no such column or it can't be sorted by.
    fn set_sort(&self, sort: Option<Sort>) {
        if let Some(Sort { column, .. }) = sort {
            let sortable = self.columns.get(column).is_some_and(|column| column.compare.is_some());
            assert!(sortable, "the list has no column {column} that can be sorted by");
        }
        self.state.borrow_mut().sort = sort;
    }
}

impl<T: 'static> ListView<T, SingleSelection> {
    /// A builder for a list named `name` where one item is selected at a time, building each item's content with
    /// `build_row`, which returns a widget's handle or a node. `name` is what assistive technology reads for the list,
    /// usually the same as the text next to it.
    pub fn builder<F, N>(name: &str, build_row: F) -> ListViewBuilder<T, SingleSelection>
    where
        F: Fn(&mut Gui, &T) -> N + 'static,
        N: Into<NodeId>,
    {
        ListViewBuilder::new(name, Rc::new(move |gui, item| build_row(gui, item).into()))
    }
    /// A builder for a list named `name` shown as a table of `columns` ([`ListLayout::Table`]), where one item is
    /// selected at a time. If the app changes its [layout](WidgetId::set_layout), a row shows what the first column's
    /// cell does.
    ///
    /// # Panics
    ///
    /// Panics if there are no columns, or more than one is told to [grow](Column::grow).
    pub fn table_builder(
        name: &str,
        columns: impl IntoIterator<Item = Column<T>>,
    ) -> ListViewBuilder<T, SingleSelection> {
        ListViewBuilder::new_table(name, columns)
    }
}
impl<T: 'static> ListView<T, MultipleSelection> {
    /// A builder for a list named `name` where any number of items can be selected, building each item's content with
    /// `build_row`, which returns a widget's handle or a node. `name` is what assistive technology reads for the list.
    pub fn multiple_builder<F, N>(name: &str, build_row: F) -> ListViewBuilder<T, MultipleSelection>
    where
        F: Fn(&mut Gui, &T) -> N + 'static,
        N: Into<NodeId>,
    {
        ListViewBuilder::new(name, Rc::new(move |gui, item| build_row(gui, item).into()))
    }
    /// A builder for a list named `name` shown as a table of `columns` ([`ListLayout::Table`]), where any number of
    /// items can be selected. If the app changes its [layout](WidgetId::set_layout), a row shows what the first
    /// column's cell does.
    ///
    /// # Panics
    ///
    /// Panics if there are no columns, or more than one is told to [grow](Column::grow).
    pub fn multiple_table_builder(
        name: &str,
        columns: impl IntoIterator<Item = Column<T>>,
    ) -> ListViewBuilder<T, MultipleSelection> {
        ListViewBuilder::new_table(name, columns)
    }
}
#[cfg(test)]
impl<T, M> ListView<T, M> {
    /// The row of the item at `index`, which must be built.
    pub(crate) fn row(&self, index: usize) -> NodeId {
        self.built_row(index).unwrap()
    }
    /// The row of the item at `index`, if it is built.
    pub(crate) fn built_row(&self, index: usize) -> Option<NodeId> {
        self.core.rows.borrow().row(index)
    }
    /// The headings of the columns.
    pub(crate) fn headings(&self) -> Vec<NodeId> {
        (self.table.as_ref()).map_or_else(Vec::new, |table| table.headings.clone())
    }
    /// The node that holds the rows, inside the scroll area.
    pub(crate) fn content(&self) -> NodeId {
        self.core.content
    }
}
impl<T: 'static, M: 'static> Widget for ListView<T, M> {
    fn framing(&self) -> Framing {
        Framing::Attached
    }
    fn focus_target(&self) -> Option<NodeId> {
        Some(self.core.content)
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
}

/// What a list view's handle methods need from it, cloned so that the [`Gui`] is free to build rows.
struct ListParts<T> {
    items: Rc<Vec<T>>,
    build_row: BuildRow<T>,
    core: ListCore,
    item_drop_target: Option<ItemDropTarget<T>>,
    table: Option<Table<T>>,
}

impl<T> ListParts<T> {
    /// The columns, while they are shown as a table.
    fn shown_table(&self) -> Option<&Table<T>> {
        (self.table.as_ref()).filter(|_| self.core.state.borrow().layout == ListLayout::Table)
    }
    /// Builds what the row of the item at `index` holds: its content, or its cells.
    fn build_content(&self, gui: &mut Gui, index: usize) -> Vec<NodeId> {
        let item = &self.items[index];
        match self.shown_table() {
            Some(table) => table::build_cells(gui, &table.columns, item),
            None => vec![(self.build_row)(gui, item)],
        }
    }
    /// Builds the row of the item at `index`.
    fn build_row(&self, gui: &mut Gui, index: usize, shared: Rc<Cell<usize>>) -> NodeId {
        let content = self.build_content(gui, index);
        let table = self.shown_table().map(|table| table.state.clone());
        let node = if table.is_some() {
            // The cells have the height and padding of a row.
            NodeBuilder::new().modify_style(|style| style.layout = Layout::Grid(Columns::Custom))
        } else {
            self.core.row_node()
        };
        let row = (self.core).build_row(gui, node.children(content), shared.clone(), table);
        self.set_row_drop_target(gui, row, shared);
        row
    }
    /// Builds what `row` holds again, after its item, at `index`, changed.
    fn rebuild_row(&self, gui: &mut Gui, row: NodeId, index: Rc<Cell<usize>>) {
        gui.delete_children(row);
        for content in self.build_content(gui, index.get()) {
            gui.add_child(row, content);
        }
        self.set_row_drop_target(gui, row, index);
    }
    /// Has `row` take what its item, at `index`, accepts. The items being dragged don't take themselves.
    fn set_row_drop_target(&self, gui: &mut Gui, row: NodeId, index: Rc<Cell<usize>>) {
        let target = (self.item_drop_target.as_ref()).and_then(|target| target(&self.items[index.get()]));
        let core = self.core.clone();
        let target = target.map(|target| {
            target.also_only_if(move |gui| {
                let dragged = core.state.borrow().selected.get(index.get()) == Some(&true);
                !(dragged && core.is_drag_source(gui))
            })
        });
        gui.set_drop_target(row, target);
    }
    /// Builds the rows that should be built, after a change.
    fn arrange(&self, gui: &mut Gui) {
        rows::arrange(gui, &self.core.rows, self.core.content, &|gui, index, shared| {
            self.build_row(gui, index, shared)
        });
    }
}

impl<T: 'static, M: 'static> WidgetId<ListView<T, M>> {
    /// How many items there are. `0` if the list has been deleted.
    pub fn len(&self, gui: &Gui) -> usize {
        gui.get_widget(*self).map_or(0, |list| list.items.len())
    }
    /// Whether there are no items. `true` if the list has been deleted.
    pub fn is_empty(&self, gui: &Gui) -> bool {
        self.len(gui) == 0
    }
    /// The item at `index`, or `None` if there is none or the list has been deleted.
    pub fn item(&self, gui: &Gui, index: usize) -> Option<T>
    where
        T: Clone,
    {
        gui.get_widget(*self)?.items.get(index).cloned()
    }
    /// Replaces every item, and clears the selection, without calling the handler. If the list is
    /// [sorted](Self::set_sort), the new items are too. Does nothing if the list has been deleted.
    ///
    /// For items that may include some that are shown already, such as those of a folder that changed, use
    /// [`update_items`](Self::update_items), which keeps the selection on them.
    pub fn set_items(&self, gui: &mut Gui, items: impl IntoIterator<Item = T>) {
        let Some(list) = gui.get_widget_mut(*self) else {
            return;
        };
        let mut items: Vec<T> = items.into_iter().collect();
        if let Some(order) = list.table.as_ref().and_then(Table::order) {
            items.sort_by(order);
        }
        list.items = Rc::new(items);
        self.reset_rows(gui);
    }
    /// Makes the items those of `items`, in their order, or if the list is [sorted](Self::set_sort), in that, without
    /// calling the handler. Does nothing if they are equal to the list's, so an app can set them from its state
    /// whenever it may have changed, or if the list has been deleted.
    ///
    /// `key` says which item is which: a new item with the same key as an old one is the same item, which may have
    /// changed or moved. The selection stays on the items that are still there, the list stays scrolled to them, and
    /// only the rows of items that changed are built again. A selected item that is gone isn't selected any more, and
    /// neither is another in its place, so an app that shows the selected item reads the selection again afterwards.
    ///
    /// A key should be unique, such as an ID or a path. Of items with the same one, the first is taken to be the first
    /// that was there before.
    ///
    /// ```no_run
    /// # use frit::*;
    /// # #[derive(PartialEq)]
    /// # struct Entry { path: std::path::PathBuf, size: u64 }
    /// # fn example(gui: &mut Gui, list: WidgetId<ListView<Entry>>, entries: Vec<Entry>) {
    /// list.update_items(gui, entries, |entry| &entry.path);
    /// # }
    /// ```
    pub fn update_items<K>(&self, gui: &mut Gui, items: impl IntoIterator<Item = T>, key: impl Fn(&T) -> &K)
    where
        T: PartialEq,
        K: Eq + Hash + ?Sized,
    {
        // The app's iterator runs before the items are borrowed.
        let mut new_items: Vec<T> = items.into_iter().collect();
        let Some(list) = gui.get_widget(*self) else {
            return;
        };
        if let Some(order) = list.table.as_ref().and_then(Table::order) {
            new_items.sort_by(order);
        }
        if *list.items == new_items {
            return;
        }
        let (moved, changed) = rows::match_items(&list.items, &new_items, key);
        let len = new_items.len();
        let Some(items) = self.items_mut(gui) else {
            return;
        };
        *items = new_items;
        let Some(parts) = self.parts(gui) else {
            return;
        };
        parts.core.updated(gui, &moved, len);
        let rows = parts.core.rows.borrow().built_with_index();
        for (row, index) in rows.into_iter().filter(|(_, index)| changed[index.get()]) {
            parts.rebuild_row(gui, row, index);
        }
        parts.arrange(gui);
        parts.core.enable_selection_actions(gui);
        gui.request_layout(parts.core.content);
    }
    /// Forgets the selection and builds the rows again, after the items were replaced.
    fn reset_rows(&self, gui: &mut Gui) {
        let Some(parts) = self.parts(gui) else {
            return;
        };
        parts.core.state.borrow_mut().reset(parts.items.len());
        rows::clear(gui, &parts.core.rows, parts.core.content);
        parts
            .core
            .rows
            .borrow_mut()
            .replaced(parts.items.len(), &parts.core.scroll);
        parts.arrange(gui);
        parts.core.enable_selection_actions(gui);
    }
    /// Changes how the items are arranged, such as the width of a grid's cells to zoom. The selection stays, and so
    /// does about what is in view. Does nothing if the list has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if a grid's cell width isn't positive, or if a list without [columns](ListViewBuilder::columns) is told
    /// to be a table.
    pub fn set_layout(&self, gui: &mut Gui, layout: ListLayout) {
        let cell_width = layout.cell_width();
        let Some(parts) = self.parts(gui) else {
            return;
        };
        assert!(
            layout != ListLayout::Table || parts.table.is_some(),
            "a list needs columns to be shown as a table"
        );
        let old = std::mem::replace(&mut parts.core.state.borrow_mut().layout, layout);
        if old == layout {
            return;
        }
        if old.cell_width().is_none() || cell_width.is_none() {
            // Rows, a grid's cells and a table's rows each hold their content in another way.
            rows::clear(gui, &parts.core.rows, parts.core.content);
            gui.set_metric_style(parts.core.content, layout.metric_style());
        }
        if let Some(table) = &parts.table {
            gui.set_visibility(table.header, header_visibility(layout));
        }
        parts
            .core
            .rows
            .borrow_mut()
            .set_cell_width(cell_width, &parts.core.scroll);
        parts.arrange(gui);
        gui.request_layout(parts.core.content);
    }
    /// The items, to change. Rows are built from them, and can't be meanwhile.
    ///
    /// # Panics
    ///
    /// Panics if a row is being built, whose function changes the list.
    fn items_mut<'a>(&self, gui: &'a mut Gui) -> Option<&'a mut Vec<T>> {
        let list = gui.get_widget_mut(*self)?;
        Some(Rc::get_mut(&mut list.items).expect("the function that builds a list's rows can't change its items"))
    }
    /// Inserts `item` at `index`, moving the items after it along, without calling the handler. The selection stays on
    /// the same items. Does nothing if the list has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is greater than the number of items.
    pub fn insert(&self, gui: &mut Gui, index: usize, item: T) {
        self.insert_items(gui, index, [item]);
    }
    /// Inserts `items` at `index`, in order, as [`insert`](Self::insert) does, which is faster than one at a time.
    ///
    /// # Panics
    ///
    /// Panics if `index` is greater than the number of items.
    pub fn insert_items(&self, gui: &mut Gui, index: usize, items: impl IntoIterator<Item = T>) {
        let len = self.len(gui);
        // The app's iterator runs before the items are borrowed.
        let new_items: Vec<T> = items.into_iter().collect();
        let count = new_items.len();
        let Some(items) = self.items_mut(gui) else {
            return;
        };
        assert!(index <= len, "list index {index} is out of range for {len} items");
        items.splice(index..index, new_items);
        let Some(parts) = self.parts(gui) else {
            return;
        };
        if count > 0 {
            parts.core.inserted(index, count);
            parts.arrange(gui);
        }
    }
    /// Removes and returns the item at `index`, moving the items after it back, without calling the handler. The
    /// selection stays on the other items. `None` if the list has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn remove(&self, gui: &mut Gui, index: usize) -> Option<T> {
        self.items_mut(gui)?;
        self.remove_items(gui, [index]).pop()
    }
    /// Removes the items at `indices`, which can be in any order, as [`remove`](Self::remove) does, which is faster
    /// than one at a time, and returns them in the order they were in. An index given twice is removed once. Empty if
    /// the list has been deleted.
    ///
    /// The selected items are the usual ones to remove: `remove_items(gui, list.selected_indices(gui))`.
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
            assert!(last < len, "list index {last} is out of range for {len} items");
        }
        let removed = removal.take(items);
        if let Some(parts) = self.parts(gui).filter(|_| !removal.is_empty()) {
            parts.core.removed(gui, &removal);
            parts.arrange(gui);
            parts.core.enable_selection_actions(gui);
        }
        removed
    }
    /// Replaces the item at `index`, building its row's content again. Its selection stays. Does nothing if the list
    /// has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn set_item(&self, gui: &mut Gui, index: usize, item: T) {
        let len = self.len(gui);
        let Some(items) = self.items_mut(gui) else {
            return;
        };
        assert!(index < len, "list index {index} is out of range for {len} items");
        items[index] = item;
        let Some(parts) = self.parts(gui) else {
            return;
        };
        let rows = parts.core.rows.borrow().built_with_index();
        if let Some((row, shared)) = rows.into_iter().find(|(_, shared)| shared.get() == index) {
            parts.rebuild_row(gui, row, shared);
        }
    }
    /// How the items are sorted, by the user or with [`set_sort`](Self::set_sort). `None` if they aren't, or the list
    /// has been deleted.
    pub fn sort(&self, gui: &Gui) -> Option<Sort> {
        gui.get_widget(*self)?.table.as_ref()?.state.borrow().sort
    }
    /// Sorts the items by one of the list's [columns](ListViewBuilder::columns), in any layout, as clicking its heading
    /// does, without calling the handler. The selection stays on the same items, whose indices change. The list scrolls
    /// to its start, or no further from it than keeps the current item in view if it was. With `None`, the items
    /// stay in the order they are in, and new ones aren't sorted. Does nothing if the list has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if the list has no such column, or it can't be [sorted by](Column::sort_by).
    pub fn set_sort(&self, gui: &mut Gui, sort: Option<Sort>) {
        if self.sort(gui) == sort {
            return;
        }
        let Some(list) = gui.get_widget(*self) else {
            return;
        };
        match &list.table {
            Some(table) => table.set_sort(sort),
            None => assert!(sort.is_none(), "a list needs columns to be sorted by one"),
        }
        self.reorder(gui, true);
        gui.request_redraw();
    }
    /// Puts the items in the order they are [sorted](Self::set_sort) in again, after [`insert`](Self::insert) or
    /// [`set_item`](Self::set_item) put one out of its place. The selection stays on the same items, and what is in
    /// view stays in place. Does nothing if the items aren't sorted, or the list has been deleted.
    pub fn sort_items(&self, gui: &mut Gui) {
        self.reorder(gui, false);
    }
    /// Sorts the items, if they are to be sorted. `from_start` is for an order the user chose (see
    /// [`Rows::reordered`]).
    fn reorder(&self, gui: &mut Gui, from_start: bool) {
        let Some(order) = (gui.get_widget(*self)).and_then(|list| list.table.as_ref()?.order()) else {
            return;
        };
        let Some(items) = self.items_mut(gui) else {
            return;
        };
        let mut sorted: Vec<(usize, T)> = std::mem::take(items).into_iter().enumerate().collect();
        sorted.sort_by(|(_, a), (_, b)| order(a, b));
        // Where the item at each index goes.
        let mut moved = vec![0; sorted.len()];
        for (new, (old, _)) in sorted.iter().enumerate() {
            moved[*old] = new;
        }
        items.extend(sorted.into_iter().map(|(_, item)| item));
        let Some(parts) = self.parts(gui) else {
            return;
        };
        {
            let mut state = parts.core.state.borrow_mut();
            let selected = std::mem::take(&mut state.selected);
            state.selected = vec![false; selected.len()];
            for (old, selected) in selected.into_iter().enumerate() {
                state.selected[moved[old]] = selected;
            }
            state.current = state.current.map(|index| moved[index]);
            state.anchor = state.anchor.map(|index| moved[index]);
        }
        (parts.core.rows.borrow_mut()).reordered(&moved, from_start, &parts.core.scroll);
        parts.arrange(gui);
        gui.request_redraw();
    }
    /// The widths of the columns in logical pixels, to remember: those the user gave them, or they started with. The
    /// column that grows may be wider, and when they don't fit, others are narrower or left out. Empty if the list has
    /// no columns or has been deleted.
    pub fn column_widths(&self, gui: &Gui) -> Vec<i32> {
        (gui.get_widget(*self).and_then(|list| list.table.as_ref()))
            .map(|table| table.state.borrow().wanted_widths(gui.theme()))
            .unwrap_or_default()
    }
    /// Sets the widths of the columns in logical pixels, as [`column_widths`](Self::column_widths) gave them, without
    /// calling the handler. Columns without one keep theirs, and widths without a column are ignored, so widths that
    /// an older version of the app saved do no harm. Does nothing if the list has been deleted.
    pub fn set_column_widths(&self, gui: &mut Gui, widths: impl IntoIterator<Item = i32>) {
        let Some(parts) = self.parts(gui) else {
            return;
        };
        if let Some(table) = &parts.table {
            table.state.borrow_mut().set_widths(widths);
        }
        self.lay_out_columns(gui);
    }
    /// Lays out the header and the rows again, after the columns' widths changed.
    fn lay_out_columns(&self, gui: &mut Gui) {
        let Some(parts) = self.parts(gui) else {
            return;
        };
        let Some(table) = parts.shown_table() else {
            return;
        };
        gui.request_layout(table.header);
        let rows = parts.core.rows.borrow().built();
        for row in rows {
            gui.request_layout(row);
        }
    }
    /// Scrolls the item at `index` into view, after the next layout, so it also works right after the items changed.
    /// Selecting items from code doesn't scroll to them, so call this too where the user should see what was selected,
    /// such as an item that was just renamed or added. The focus and the selection stay as they are. Does nothing if
    /// the list has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn reveal_item(&self, gui: &mut Gui, index: usize) {
        let Some(list) = gui.get_widget(*self) else {
            return;
        };
        let len = list.items.len();
        assert!(index < len, "list index {index} is out of range for {len} items");
        list.core.rows.borrow_mut().reveal(index);
        gui.request_redraw();
    }
    fn parts(&self, gui: &Gui) -> Option<ListParts<T>> {
        let list = gui.get_widget(*self)?;
        Some(ListParts {
            items: list.items.clone(),
            build_row: list.build_row.clone(),
            core: list.core.clone(),
            item_drop_target: list.item_drop_target.clone(),
            table: list.table.clone(),
        })
    }
    /// Builds the rows that came into view, after a layout.
    fn update_rows(&self, gui: &mut Gui) {
        let Some(parts) = self.parts(gui) else {
            return;
        };
        let current = parts.core.state.borrow().current;
        parts.core.rows.borrow_mut().set_current(current);
        rows::update(
            gui,
            &parts.core.rows,
            &parts.core.scroll,
            parts.core.content,
            &|gui, index, shared| parts.build_row(gui, index, shared),
        );
    }
    /// Gives the list an action bar with a button for each of `actions`, or a split button for a command with
    /// variations ([`ActionBarItem::split`]), which act on the selected items, replacing those given before.
    /// [`remove_selection_actions`](Self::remove_selection_actions) removes them. What acts on the list itself comes
    /// after them ([`set_list_actions`](Self::set_list_actions)).
    ///
    /// The bar is attached above the list's frame, [`MetricRole::SPACING_RELATED`] from it, so that it reads as the
    /// list's, and in line with the content around the list where the frame merges with the borders around it. The
    /// list enables these commands only while something is selected, so their buttons show what can be done with a
    /// selection and their shortcuts don't act on nothing (a split button's variations too). They are this list's:
    /// another control or list that enables them would disagree with it. The commands this replaces are enabled again.
    ///
    /// They aren't its context menu, which would repeat the bar beside it. An app can give the list one with
    /// [`Gui::set_context_menu`] on its handle: the secondary button selects the row under the pointer first, unless it
    /// is already selected, so that the menu acts on it, and the Menu key or Shift+F10 opens the menu below the current
    /// row.
    ///
    /// It is a setter rather than a builder method so that the commands' handlers can use the list's handle, which
    /// exists only once the list is built.
    ///
    /// # Panics
    ///
    /// Panics if a command isn't in `gui`, because it was created in another one.
    pub fn set_selection_actions(&self, gui: &mut Gui, actions: impl IntoIterator<Item = impl Into<ActionBarItem>>) {
        if let Some(core) = self.core(gui) {
            core.set_selection_actions(gui, (*self).into(), actions);
        }
    }
    /// Removes the actions on the selected items from the action bar, and enables their commands again, which are then
    /// the app's to enable. The same as [`set_selection_actions`](Self::set_selection_actions) with no actions.
    pub fn remove_selection_actions(&self, gui: &mut Gui) {
        self.set_selection_actions(gui, Vec::<ActionBarItem>::new());
    }
    /// Puts a button for each of `actions` in the list's action bar, after those that act on the selection
    /// ([`set_selection_actions`](Self::set_selection_actions)), for what acts on the list itself rather than on
    /// selected items, such as New Folder and Paste in a list of files. It replaces those given before, and
    /// [`remove_list_actions`](Self::remove_list_actions) removes them.
    ///
    /// They are [`MetricRole::SPACING_SECTION`] from the others, and the list doesn't enable or disable their commands,
    /// so they can be used in an empty list, unless the app disables them. In a list too narrow for them all, they are
    /// the first to go into the bar's "…" menu. What acts on more than the list, such as Undo, goes in the app action
    /// bar ([`Gui::set_app_actions`]).
    ///
    /// # Panics
    ///
    /// Panics if a command isn't in `gui`, because it was created in another one.
    pub fn set_list_actions(&self, gui: &mut Gui, actions: impl IntoIterator<Item = impl Into<ActionBarItem>>) {
        if let Some(core) = self.core(gui) {
            core.set_list_actions(gui, (*self).into(), actions);
        }
    }
    /// Removes the actions that act on the list itself. The same as [`set_list_actions`](Self::set_list_actions) with
    /// none.
    pub fn remove_list_actions(&self, gui: &mut Gui) {
        self.set_list_actions(gui, Vec::<ActionBarItem>::new());
    }
    /// Lets the selected items be dragged out of the list, carrying what `data` makes of them, in order, to drop on
    /// something that accepts it: pressing a selected row and moving the pointer drags every selected item, and
    /// pressing another row selects it alone and drags it.
    ///
    /// `alternative` is the command that does the same from the keyboard, such as Copy, to paste the items elsewhere
    /// (DESIGN.md, principle 7): usually one of the list's [selection actions](Self::set_selection_actions). The items
    /// can be dragged only while it is enabled. Like the selection actions, this is a setter so that the command's
    /// handler can use the list's handle.
    pub fn set_drag<F>(&self, gui: &mut Gui, alternative: CommandId, data: F)
    where
        F: Fn(&[&T]) -> DragData + 'static,
    {
        let Some(list) = gui.get_widget_mut(*self) else {
            return;
        };
        list.drag = Some((alternative, Rc::new(data)));
        list.core.state.borrow_mut().draggable = true;
    }
    /// Makes the list accept drops of what `target` accepts, or stops it with `None`, as [`Gui::set_drop_target`]
    /// does, with the ring around the panel the rows scroll in, as [`Builder::drop_target`] puts it. A setter, so that
    /// the handler and the command can use the list's handle. The list doesn't take back what was dragged out of it.
    /// Something dragged over an item that accepts it goes to the item
    /// ([`set_item_drop_targets`](Self::set_item_drop_targets)).
    pub fn set_drop_target(&self, gui: &mut Gui, target: Option<DropTarget>) {
        if let Some(frame) = gui.get_widget(*self).map(|list| list.core.frame) {
            gui.set_drop_target(frame, target);
        }
    }
    /// Lets things be dropped on the list's items, such as files on a folder, in any layout: `target` gives what an
    /// item accepts, or `None` if it accepts nothing. The ring goes around the item's row or cell.
    ///
    /// `target` is called whenever an item's row is built, like the function that builds its content, so what it
    /// returns should depend on the item alone. A target that depends on more has a condition
    /// ([`DropTarget::only_if`]), which is asked during the drag. Indices change as items come and go, so a handler
    /// should know the item by something of its own, such as its path.
    ///
    /// The list's own items can be dropped on others, if they accept what [`set_drag`](Self::set_drag) makes of them,
    /// but not on an item that is being dragged itself. What an item doesn't accept goes to the list
    /// ([`set_drop_target`](Self::set_drop_target)), unless it was dragged from there.
    ///
    /// ```no_run
    /// # use frit::*;
    /// # use std::path::PathBuf;
    /// # struct Entry { path: PathBuf, is_folder: bool }
    /// # fn example(gui: &mut Gui, list: WidgetId<ListView<Entry>>, paste: CommandId) {
    /// list.set_item_drop_targets(gui, move |entry| {
    ///     let folder = entry.path.clone();
    ///     let target = DropTarget::files(paste, move |_context, files| {
    ///         println!("Put {files:?} in {folder:?}")
    ///     });
    ///     entry.is_folder.then_some(target)
    /// });
    /// # }
    /// ```
    pub fn set_item_drop_targets<F>(&self, gui: &mut Gui, target: F)
    where
        F: Fn(&T) -> Option<DropTarget> + 'static,
    {
        let Some(list) = gui.get_widget_mut(*self) else {
            return;
        };
        list.item_drop_target = Some(Rc::new(target));
        let Some(parts) = self.parts(gui) else {
            return;
        };
        let rows = parts.core.rows.borrow().built_with_index();
        for (row, index) in rows {
            parts.set_row_drop_target(gui, row, index);
        }
    }
    fn core(&self, gui: &Gui) -> Option<ListCore> {
        gui.get_widget(*self).map(|list| list.core.clone())
    }
    /// Selects the items at `indices`, and only them, without calling the handler.
    fn select(&self, gui: &mut Gui, indices: impl IntoIterator<Item = usize>) {
        if let Some(core) = self.core(gui) {
            core.select(gui, indices);
        }
    }
}
impl<T: 'static> WidgetId<ListView<T, SingleSelection>> {
    /// The index of the selected item, or `None` if nothing is selected or the list has been deleted.
    pub fn selected_index(&self, gui: &Gui) -> Option<usize> {
        gui.get_widget(*self)?.core.state.borrow().selection().first().copied()
    }
    /// Selects the item at `index`, or nothing, without calling the handler. Does nothing if the list has been
    /// deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn set_selected_index(&self, gui: &mut Gui, index: Option<usize>) {
        self.select(gui, index);
    }
}
impl<T: 'static> WidgetId<ListView<T, MultipleSelection>> {
    /// The indices of the selected items, in order. Empty if the list has been deleted.
    pub fn selected_indices(&self, gui: &Gui) -> Vec<usize> {
        gui.get_widget(*self)
            .map(|list| list.core.state.borrow().selection())
            .unwrap_or_default()
    }
    /// Selects the items at `indices`, and only them, without calling the handler. Does nothing if the list has been
    /// deleted.
    ///
    /// # Panics
    ///
    /// Panics if an index is out of range.
    pub fn set_selected_indices(&self, gui: &mut Gui, indices: impl IntoIterator<Item = usize>) {
        self.select(gui, indices);
    }
    /// Whether the item at `index` is selected. `false` if the list has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn is_index_selected(&self, gui: &Gui, index: usize) -> bool {
        let Some(list) = gui.get_widget(*self) else {
            return false;
        };
        let state = list.core.state.borrow();
        let len = state.len();
        assert!(index < len, "list index {index} is out of range for {len} items");
        state.selected[index]
    }
    /// Selects the item at `index`, or deselects it, leaving the others as they are, without calling the handler. Does
    /// nothing if the list has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn set_index_selected(&self, gui: &mut Gui, index: usize, selected: bool) {
        if let Some(core) = self.core(gui) {
            core.set_selected(gui, index, selected);
        }
    }
}

/// Whether the header of a list with columns shows in `layout`.
fn header_visibility(layout: ListLayout) -> Visibility {
    if layout == ListLayout::Table {
        Visibility::Visible
    } else {
        Visibility::Collapsed
    }
}

/// Builds a [`ListView`]. Create one with [`ListView::builder`] or [`ListView::multiple_builder`].
///
/// The builder's style is the list view's, the node placed in the parent; the list scrolls inside it, in a panel. Give
/// it a size, or [`Builder::grow`], or make it [as tall as its items](Self::fit_height).
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui) -> WidgetId<ListView<String>> {
/// ListView::builder("Fruit", |gui, fruit: &String| {
///     Label::builder(fruit).build(gui)
/// })
/// .items(["Apple", "Banana", "Cherry"].map(String::from))
/// .grow()
/// .build(gui, |_context, index| println!("Selected item {index}"))
/// # }
/// ```
#[must_use]
pub struct ListViewBuilder<T, M> {
    node: NodeBuilder,
    name: String,
    build_row: BuildRow<T>,
    items: Vec<T>,
    layout: ListLayout,
    selected: Vec<usize>,
    on_activated: Option<EventFn<usize, ListView<T, M>>>,
    activate_on_click: bool,
    fit_height: bool,
    columns: Vec<Column<T>>,
    sort: Option<Sort>,
    group_order: Option<Compare<T>>,
    on_sorted: Option<EventFn<Sort, ListView<T, M>>>,
    on_columns_resized: Option<EventFn<Vec<i32>, ListView<T, M>>>,
}

impl<T: 'static, M: 'static> ListViewBuilder<T, M> {
    fn new(name: &str, build_row: BuildRow<T>) -> Self {
        ListViewBuilder {
            node: NodeBuilder::new(),
            name: name.to_string(),
            build_row,
            items: Vec::new(),
            layout: ListLayout::Rows,
            selected: Vec::new(),
            on_activated: None,
            activate_on_click: false,
            fit_height: false,
            columns: Vec::new(),
            sort: None,
            group_order: None,
            on_sorted: None,
            on_columns_resized: None,
        }
    }
    fn new_table(name: &str, columns: impl IntoIterator<Item = Column<T>>) -> Self {
        let columns: Vec<Column<T>> = columns.into_iter().collect();
        let first = columns.first().expect("a table needs a column");
        Self::new(name, first.build_cell.clone())
            .columns(columns)
            .layout(ListLayout::Table)
    }
    /// Sets the items the list starts with. The default is none.
    pub fn items(mut self, items: impl IntoIterator<Item = T>) -> Self {
        self.items = items.into_iter().collect();
        self
    }
    /// Sets how the items are arranged. The default is [`ListLayout::Rows`].
    pub fn layout(mut self, layout: ListLayout) -> Self {
        self.layout = layout;
        self
    }
    /// Gives the list the columns it shows as a table ([`ListLayout::Table`]), and can be [sorted](WidgetId::set_sort)
    /// by in any layout. The list is still shown as rows unless its [layout](Self::layout) is set, so that one list can
    /// switch between them. The default is none, and [`ListView::table_builder`] makes a list that is only a table.
    pub fn columns(mut self, columns: impl IntoIterator<Item = Column<T>>) -> Self {
        self.columns = columns.into_iter().collect();
        self
    }
    /// Sorts the items by one of the [columns](Self::columns) at first, those given to [`items`](Self::items)
    /// included. The default is to leave them in the order they are given in until the user sorts them.
    pub fn sort(mut self, sort: Sort) -> Self {
        self.sort = Some(sort);
        self
    }
    /// Keeps groups of items together when the list is sorted, whichever column it is sorted by and in which
    /// direction, such as folders before files. `compare` gives the order of the groups, and the column's order
    /// applies to items for which it is equal.
    pub fn group_order(mut self, compare: impl Fn(&T, &T) -> Ordering + 'static) -> Self {
        self.group_order = Some(Rc::new(compare));
        self
    }
    /// Calls `on_sorted` after the user sorted the items by clicking a heading, with how they are sorted now, such as
    /// to remember it. The items have moved, so indices the app kept are out of date.
    pub fn on_sorted<F>(mut self, on_sorted: F) -> Self
    where
        F: Fn(EventContext<ListView<T, M>>, Sort) + 'static,
    {
        self.on_sorted = Some(EventFn::new(on_sorted));
        self
    }
    /// Calls `on_columns_resized` when the user finished resizing the columns, with their widths in logical pixels, to
    /// remember and restore with [`set_column_widths`](WidgetId::set_column_widths).
    pub fn on_columns_resized<F>(mut self, on_columns_resized: F) -> Self
    where
        F: Fn(EventContext<ListView<T, M>>, Vec<i32>) + 'static,
    {
        self.on_columns_resized = Some(EventFn::new(on_columns_resized));
        self
    }
    /// Calls `on_activated` with the index of the item the user activates, with a double-click or Enter, such as
    /// opening a file (or a single click, with [`activate_on_click`](Self::activate_on_click)).
    ///
    /// Without it, activating an item presses the [default button](Gui::set_default_button), if there is one, so a
    /// double-click or Enter in a command's form or a dialog that asks for an item chooses it and confirms.
    pub fn on_activated<F>(mut self, on_activated: F) -> Self
    where
        F: Fn(EventContext<ListView<T, M>>, usize) + 'static,
    {
        self.on_activated = Some(EventFn::new(on_activated));
        self
    }
    /// Makes a single click activate an item, rather than a double-click, for lists whose items act at once, such as a
    /// sidebar of places or a launcher's results. The click selects the item too, and activates it when the button is
    /// released over it, unless the pointer dragged it or a modifier was held (Ctrl+click and Shift+click still only
    /// select). Enter activates the current item either way.
    pub fn activate_on_click(mut self) -> Self {
        self.activate_on_click = true;
        self
    }
    /// Makes the list as tall as its items, for one with a few items among other controls, such as in a command's form.
    /// Limit it with [`max_height`](Builder::max_height): with more items than fit in that, it is that tall and
    /// scrolls. In a column without room for it, it gives way to what else is there ([`Shrink::Squeeze`]).
    ///
    /// The default is only as tall as the list is told to be, by [`grow`](Builder::grow) or a minimum height, whatever
    /// is in it, so that a window doesn't change with its items.
    pub fn fit_height(mut self) -> Self {
        self.fit_height = true;
        self.node = self.node.modify_style(|style| style.shrink = Shrink::Squeeze);
        self
    }
    /// Creates the list, raising each change of selection with `on_selection`.
    fn finish(
        self,
        gui: &mut Gui,
        multiple: bool,
        on_selection: impl Fn(&mut EventExecutor, WidgetId<ListView<T, M>>, &ListState) + 'static,
    ) -> WidgetId<ListView<T, M>> {
        let ListViewBuilder {
            node,
            name,
            build_row,
            items,
            layout,
            selected,
            on_activated,
            activate_on_click,
            fit_height,
            columns,
            sort,
            group_order,
            on_sorted,
            on_columns_resized,
        } = self;
        assert!(
            !columns.is_empty() || (layout != ListLayout::Table && sort.is_none()),
            "a list needs columns to be shown as a table or sorted"
        );
        let mut node = node;
        let drop_target = node.take_drop_target();
        let mut core = ListCore::new(
            gui,
            ListCoreOptions {
                name: &name,
                multiple,
                layout,
                outline: None,
                activate_on_click,
                handles_activation: on_activated.is_some(),
                fit_height,
                column_count: columns.len(),
                drop_target,
            },
        );
        let (content, frame) = (core.content, core.frame);
        let list = ListCore::style_owner(node).child(frame).build_widget(
            gui,
            ListView {
                items: Rc::new(items),
                build_row,
                core: core.clone(),
                drag: None,
                item_drop_target: None,
                table: None,
                mode: PhantomData::<M>,
            },
        );
        // What the rows and the content tell the list, raised as the app's events with the list as their source.
        let notify_core = core.clone();
        let notify = EventFn::<Notify>::new(move |mut context, notify| match notify {
            Notify::Selection => {
                notify_core.enable_selection_actions(context.gui());
                on_selection(context.executor(), list, &notify_core.state.borrow());
            }
            Notify::Activate(index) => {
                if let Some(on_activated) = &on_activated {
                    context.executor().queue_from(list, on_activated, index);
                } else {
                    context.gui().press_default_button();
                }
            }
            Notify::Focus => context.gui().set_focus(content),
            Notify::Drag => {
                let indices = notify_core.state.borrow().selection();
                let gui = context.gui();
                let Some(view) = gui.get_widget(list) else {
                    return;
                };
                let Some((alternative, data)) = &view.drag else {
                    return;
                };
                let items: Vec<&T> = indices.iter().filter_map(|index| view.items.get(*index)).collect();
                let (alternative, data) = (*alternative, data(&items));
                gui.start_drag(alternative, data);
            }
            // Only a tree's items expand.
            Notify::Expand(..) => {}
        });
        core.set_notify(gui, notify);
        if let Some(list) = gui.get_widget_mut(list) {
            list.core = core;
        }
        if !columns.is_empty() {
            let state = TableState::new(&columns);
            let notify = EventFn::<HeaderEvent>::new(move |mut context, event| {
                let gui = context.gui();
                match event {
                    HeaderEvent::Sort(column) => {
                        let sort = Sort::after_click(list.sort(gui), column);
                        list.set_sort(gui, Some(sort));
                        if let Some(on_sorted) = &on_sorted {
                            context.executor().queue_from(list, on_sorted, sort);
                        }
                    }
                    HeaderEvent::Focus(index) => {
                        if let Some(table) = gui.get_widget(list).and_then(|list| list.table.clone()) {
                            table.state.borrow_mut().set_current(index);
                            gui.set_focus_from_keyboard(table.headings[index]);
                        }
                    }
                    HeaderEvent::Resize => list.lay_out_columns(gui),
                    HeaderEvent::Resized => {
                        let widths = list.column_widths(gui);
                        if let Some(on_columns_resized) = &on_columns_resized {
                            context.executor().queue_from(list, on_columns_resized, widths);
                        }
                    }
                }
            });
            let (header, headings) = table::build_header(gui, &state, &notify);
            gui.set_visibility(header, header_visibility(layout));
            gui.insert_child(frame, 0, header);
            let table = Table {
                columns: Rc::new(columns),
                state,
                group_order,
                header,
                headings,
            };
            table.set_sort(sort);
            if let Some(list) = gui.get_widget_mut(list) {
                list.table = Some(table);
            }
        }
        list.reset_rows(gui);
        list.select(gui, selected);
        // The selected items are those at their indices as the app gave them.
        list.reorder(gui, true);
        gui.set_after_layout(content, move |gui| list.update_rows(gui));
        list
    }
}
impl<T: 'static> ListViewBuilder<T, SingleSelection> {
    /// Selects the item at `index` at first. The default is none.
    pub fn selected_index(mut self, index: usize) -> Self {
        self.selected = vec![index];
        self
    }
    /// Creates the list, which calls `on_selected` with the index of the item the user selects.
    ///
    /// # Panics
    ///
    /// Panics if the selected index is out of range.
    pub fn build<F>(self, gui: &mut Gui, on_selected: F) -> WidgetId<ListView<T, SingleSelection>>
    where
        F: Fn(EventContext<ListView<T, SingleSelection>>, usize) + 'static,
    {
        let on_selected = EventFn::new(on_selected);
        self.finish(gui, false, move |executor, list, state| {
            if let Some(index) = state.selection().first() {
                executor.queue_from(list, &on_selected, *index);
            }
        })
    }
}
impl<T: 'static> ListViewBuilder<T, MultipleSelection> {
    /// Selects the items at `indices` at first. The default is none.
    pub fn selected_indices(mut self, indices: impl IntoIterator<Item = usize>) -> Self {
        self.selected = indices.into_iter().collect();
        self
    }
    /// Creates the list, which calls `on_selected` with the indices of the selected items, in order, whenever the user
    /// changes the selection.
    ///
    /// # Panics
    ///
    /// Panics if a selected index is out of range.
    pub fn build<F>(self, gui: &mut Gui, on_selected: F) -> WidgetId<ListView<T, MultipleSelection>>
    where
        F: Fn(EventContext<ListView<T, MultipleSelection>>, Vec<usize>) + 'static,
    {
        let on_selected = EventFn::new(on_selected);
        self.finish(gui, true, move |executor, list, state| {
            executor.queue_from(list, &on_selected, state.selection());
        })
    }
}
impl<T, M> Builder for ListViewBuilder<T, M> {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
