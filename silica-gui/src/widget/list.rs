use std::{
    cell::{Cell, RefCell},
    cmp::Ordering,
    marker::PhantomData,
    rc::Rc,
};

use super::{
    rows::{self, Rows, SharedRows},
    table::{self, Compare, HeaderEvent, SharedTable, TableState},
};
use crate::*;

/// How a [`ListView`] arranges its items.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
    fn cell_width(self) -> Option<i32> {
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
    fn metric_style(self) -> MetricStyle {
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

/// A list of items the user can select, scrolled vertically in a frame.
///
/// Its rows are in a framed region (DESIGN.md, Surfaces and borders): where the list reaches the borders of the window,
/// a panel or a splitter's pane, its frame extends to them and merges with theirs, so a list fills a sidebar with no
/// frame of its own.
///
/// The list owns its items, of the app's own type `T`, and builds each item's content with the function given to its
/// builder, inside a row that draws the selection. Change the items through its [`WidgetId`] (`set_items`, `insert`,
/// `remove`, `set_item`).
///
/// - **Single selection** ([`ListView::builder`]): clicking a row, or moving to it with the arrow keys, selects it.
/// - **Multiple selection** ([`ListView::multiple_builder`]): clicking selects only the row clicked, Ctrl+click
///   (Command+click on macOS) adds or removes a row, and Shift+click selects the rows from the last one clicked. From
///   the keyboard, the arrow keys move and select, Shift with them extends the selection, Ctrl with them moves without
///   selecting, Space adds or removes the current row, and Ctrl+A selects every row.
///
/// A list can have a **selection action bar** of commands that act on the selected items, such as Delete
/// ([`set_selection_actions`](WidgetId::set_selection_actions)): it is attached above the list's frame, and its commands
/// are enabled while something is selected.
///
/// Home and End go to the first and last item, Page Up and Page Down by the height of the list, and Enter or a
/// double-click activates the current item (see [`on_activated`](ListViewBuilder::on_activated)), or a single click
/// for lists whose items act at once, such as a sidebar of places
/// ([`activate_on_click`](ListViewBuilder::activate_on_click)). The list is one stop
/// for Tab, and the focus indicator goes around it. Assistive technology sees a list box whose options are named by the
/// labels in the rows.
///
/// A list can let its selected items be dragged out of it ([`set_drag`](WidgetId::set_drag)), to drop on something
/// that accepts them. Dropping on a list is up to the app ([`Builder::drop_target`], or
/// [`set_drop_target`](WidgetId::set_drop_target) on its handle), and the ring goes around the list's frame.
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
///   columns, the widest give way first, as far as their headings. There is no horizontal scrolling, so a table should
///   have few enough columns to fit; the rest can go in a pane beside it.
/// - The header is one stop for Tab. Left and Right move between the headings, Enter or Space sorts, and Shift+Left and
///   Shift+Right move the divider after the heading (before it, for the last).
///
/// Create one with [`ListView::builder`] or [`ListView::multiple_builder`].
pub struct ListView<T, M = SingleSelection> {
    /// Shared while rows are built from them, which needs the [`Gui`] that has the list.
    items: Rc<Vec<T>>,
    build_row: BuildRow<T>,
    state: Rc<RefCell<ListState>>,
    rows: SharedRows,
    scroll: Rc<ScrollState>,
    /// The node that holds the rows, inside the scroll area.
    content: NodeId,
    notify: EventFn<Notify>,
    /// The scroll area's frame around the rows, which has the selection actions as its context menu.
    frame: NodeId,
    /// The selection action bar, if the list has one.
    selection_bar: Option<NodeId>,
    /// The commands of the selection action bar.
    selection_actions: Vec<CommandId>,
    /// What dragging the selected items carries, if they can be dragged.
    drag: Option<DragItems<T>>,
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

/// The selection shared by a list view, its content and its rows.
struct ListState {
    multiple: bool,
    layout: ListLayout,
    selected: Vec<bool>,
    /// The item the keyboard is at, which Enter activates.
    current: Option<usize>,
    /// Where a range selected with Shift starts.
    anchor: Option<usize>,
    focused: bool,
    /// Whether the selected items can be dragged out.
    draggable: bool,
    /// Whether a single click activates an item, rather than a double-click.
    activate_on_click: bool,
}

/// Something a row or the content tells the list view, which raises the app's events.
#[derive(Clone, Copy, Debug)]
enum Notify {
    /// The selection changed.
    Selection,
    /// The item at this index was activated.
    Activate(usize),
    /// A row was clicked, so the list takes the focus.
    Focus,
    /// The pointer moved far enough with the button held on a selected row: the selection is dragged.
    Drag,
}

impl ListState {
    fn len(&self) -> usize {
        self.selected.len()
    }
    fn selection(&self) -> Vec<usize> {
        (0..self.len()).filter(|index| self.selected[*index]).collect()
    }
    /// Selects only the items in `range`, inclusive in either order. Returns whether the selection changed.
    fn select_range(&mut self, from: usize, to: usize) -> bool {
        let before = self.selection();
        let (start, end) = (from.min(to), from.max(to));
        for (index, selected) in self.selected.iter_mut().enumerate() {
            *selected = (start..=end).contains(&index);
        }
        self.selection() != before
    }
    fn select_only(&mut self, index: usize) -> bool {
        self.select_range(index, index)
    }
    fn toggle(&mut self, index: usize) -> bool {
        self.selected[index] = !self.selected[index];
        true
    }
    /// Selects the item at `index` as a click with `modifiers` does, and makes it the current item.
    fn click(&mut self, index: usize, modifiers: Modifiers) -> bool {
        let changed = if self.multiple && command(modifiers) {
            self.anchor = Some(index);
            self.toggle(index)
        } else if self.multiple && modifiers.shift {
            self.select_range(self.anchor.unwrap_or(index), index)
        } else {
            self.anchor = Some(index);
            self.select_only(index)
        };
        self.current = Some(index);
        changed
    }
    /// Moves the current item to `index` as the keyboard does with `modifiers`, selecting as it goes.
    fn move_to(&mut self, index: usize, modifiers: Modifiers) -> bool {
        self.current = Some(index);
        if self.multiple && modifiers.shift {
            self.select_range(self.anchor.unwrap_or(index), index)
        } else if self.multiple && command(modifiers) {
            false
        } else {
            self.anchor = Some(index);
            self.select_only(index)
        }
    }
    /// The item `key` moves to from `from`, if any, in a list arranged as `rows`. `page` is the height of the view.
    fn target(&self, from: usize, key: Key, page: i32, rows: &Rows) -> Option<usize> {
        let last = self.len().checked_sub(1)?;
        let grid = matches!(self.layout, ListLayout::Grid { .. });
        let columns = rows.columns();
        match key {
            Key::Home => Some(0),
            Key::End => Some(last),
            Key::ArrowLeft if grid => from.checked_sub(1),
            Key::ArrowRight if grid => (from < last).then_some(from + 1),
            Key::ArrowUp => from.checked_sub(columns),
            // The last line may be shorter.
            Key::ArrowDown => (from / columns < last / columns).then_some((from + columns).min(last)),
            Key::PageDown => Some(rows.page_from(from, page)),
            Key::PageUp => Some(rows.page_from(from, -page)),
            _ => None,
        }
    }
}

/// Whether `modifiers` hold the platform's command key: Ctrl, or Command on macOS.
fn command(modifiers: Modifiers) -> bool {
    (Modifiers::COMMAND.ctrl && modifiers.ctrl) || (Modifiers::COMMAND.logo && modifiers.logo)
}

impl<T: 'static> ListView<T, SingleSelection> {
    /// A builder for a list named `name` where one item is selected at a time, building each item's content with
    /// `build_row`. `name` is what assistive technology reads for the list, usually the same as the text next to it.
    pub fn builder<F>(name: &str, build_row: F) -> ListViewBuilder<T, SingleSelection>
    where
        F: Fn(&mut Gui, &T) -> NodeId + 'static,
    {
        ListViewBuilder::new(name, Rc::new(build_row))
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
    /// `build_row`. `name` is what assistive technology reads for the list.
    pub fn multiple_builder<F>(name: &str, build_row: F) -> ListViewBuilder<T, MultipleSelection>
    where
        F: Fn(&mut Gui, &T) -> NodeId + 'static,
    {
        ListViewBuilder::new(name, Rc::new(build_row))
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
        self.rows.borrow().row(index)
    }
    /// The headings of the columns.
    pub(crate) fn headings(&self) -> Vec<NodeId> {
        (self.table.as_ref()).map_or_else(Vec::new, |table| table.headings.clone())
    }
    /// The node that holds the rows, inside the scroll area.
    pub(crate) fn content(&self) -> NodeId {
        self.content
    }
}
impl<T: 'static, M: 'static> Widget for ListView<T, M> {
    fn framing(&self) -> Framing {
        Framing::Attached
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
}

/// What a list view's handle methods need from it, cloned so that the [`Gui`] is free to build rows.
struct ListParts<T> {
    items: Rc<Vec<T>>,
    build_row: BuildRow<T>,
    state: Rc<RefCell<ListState>>,
    rows: SharedRows,
    scroll: Rc<ScrollState>,
    content: NodeId,
    notify: EventFn<Notify>,
    table: Option<Table<T>>,
}

impl<T> ListParts<T> {
    /// The columns, while they are shown as a table.
    fn shown_table(&self) -> Option<&Table<T>> {
        (self.table.as_ref()).filter(|_| self.state.borrow().layout == ListLayout::Table)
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
        let grid = matches!(self.state.borrow().layout, ListLayout::Grid { .. });
        let node = if table.is_some() {
            // The cells have the height and padding of a row.
            NodeBuilder::new().modify_style(|style| style.layout = Layout::Grid(Columns::Custom))
        } else {
            // A row's content is centered vertically, and a grid cell's in both directions.
            NodeBuilder::new()
                .modify_style(|style| {
                    style.cross_align = Align::Center;
                    if grid {
                        style.main_align = Align::Center;
                    }
                })
                .metric_style(MetricStyle {
                    min_height: Some(MetricRole::CONTROL_HEIGHT),
                    padding: Some(MetricRole::LIST_ROW_PADDING),
                    ..Default::default()
                })
        };
        node.children(content)
            .build_widget(
                gui,
                ListRow {
                    index: shared,
                    state: self.state.clone(),
                    notify: self.notify.clone(),
                    table,
                    hovered: false,
                    press: None,
                    select_on_release: false,
                    activate_on_release: false,
                },
            )
            .into()
    }
    /// Builds the rows that should be built, after a change.
    fn arrange(&self, gui: &mut Gui) {
        rows::arrange(gui, &self.rows, self.content, &|gui, index, shared| {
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
    /// Forgets the selection and builds the rows again, after the items were replaced.
    fn reset_rows(&self, gui: &mut Gui) {
        let Some(parts) = self.parts(gui) else {
            return;
        };
        {
            let mut state = parts.state.borrow_mut();
            state.selected = vec![false; parts.items.len()];
            (state.current, state.anchor) = (None, None);
        }
        rows::clear(gui, &parts.rows, parts.content);
        parts.rows.borrow_mut().replaced(parts.items.len(), &parts.scroll);
        parts.arrange(gui);
        self.enable_selection_actions(gui);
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
        let old = std::mem::replace(&mut parts.state.borrow_mut().layout, layout);
        if old == layout {
            return;
        }
        if old.cell_width().is_none() || cell_width.is_none() {
            // Rows, a grid's cells and a table's rows each hold their content in another way.
            rows::clear(gui, &parts.rows, parts.content);
            gui.set_metric_style(parts.content, layout.metric_style());
        }
        if let Some(table) = &parts.table {
            gui.set_visibility(table.header, header_visibility(layout));
        }
        parts.rows.borrow_mut().set_cell_width(cell_width, &parts.scroll);
        parts.arrange(gui);
        gui.request_layout(parts.content);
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
        let len = self.len(gui);
        let Some(items) = self.items_mut(gui) else {
            return;
        };
        assert!(index <= len, "list index {index} is out of range for {len} items");
        items.insert(index, item);
        let Some(parts) = self.parts(gui) else {
            return;
        };
        {
            let mut state = parts.state.borrow_mut();
            state.selected.insert(index, false);
            let shift = |position: &mut Option<usize>| {
                if let Some(position) = position.as_mut().filter(|position| **position >= index) {
                    *position += 1;
                }
            };
            shift(&mut state.current);
            shift(&mut state.anchor);
        }
        parts.rows.borrow_mut().inserted(index, &parts.scroll);
        parts.arrange(gui);
    }
    /// Removes and returns the item at `index`, moving the items after it back, without calling the handler. The
    /// selection stays on the other items. `None` if the list has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn remove(&self, gui: &mut Gui, index: usize) -> Option<T> {
        let len = self.len(gui);
        let items = self.items_mut(gui)?;
        assert!(index < len, "list index {index} is out of range for {len} items");
        let item = items.remove(index);
        let parts = self.parts(gui)?;
        {
            let mut state = parts.state.borrow_mut();
            state.selected.remove(index);
            let len = state.len();
            let shift = |position: &mut Option<usize>| {
                *position = match *position {
                    Some(position) if position > index => Some(position - 1),
                    Some(position) if position == index && len > 0 => Some(position.min(len - 1)),
                    Some(position) if position == index => None,
                    other => other,
                };
            };
            shift(&mut state.current);
            shift(&mut state.anchor);
        }
        let row = parts.rows.borrow_mut().removed(index, &parts.scroll);
        if let Some(row) = row {
            gui.delete(row);
        }
        parts.arrange(gui);
        self.enable_selection_actions(gui);
        Some(item)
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
        let row = parts.rows.borrow().row(index);
        if let Some(row) = row {
            gui.delete_children(row);
            for content in parts.build_content(gui, index) {
                gui.add_child(row, content);
            }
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
            let mut state = parts.state.borrow_mut();
            let selected = std::mem::take(&mut state.selected);
            state.selected = vec![false; selected.len()];
            for (old, selected) in selected.into_iter().enumerate() {
                state.selected[moved[old]] = selected;
            }
            state.current = state.current.map(|index| moved[index]);
            state.anchor = state.anchor.map(|index| moved[index]);
        }
        (parts.rows.borrow_mut()).reordered(&moved, from_start, &parts.scroll);
        parts.arrange(gui);
        gui.request_redraw();
    }
    /// The widths of the columns in logical pixels, to remember: those the user gave them, or they started with. The
    /// column that grows may be wider, and when they don't fit, others are narrower. Empty if the list has no columns
    /// or has been deleted.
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
        let rows = parts.rows.borrow().built();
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
        list.rows.borrow_mut().reveal(index);
        gui.request_redraw();
    }
    fn parts(&self, gui: &Gui) -> Option<ListParts<T>> {
        let list = gui.get_widget(*self)?;
        Some(ListParts {
            items: list.items.clone(),
            build_row: list.build_row.clone(),
            state: list.state.clone(),
            rows: list.rows.clone(),
            scroll: list.scroll.clone(),
            content: list.content,
            notify: list.notify.clone(),
            table: list.table.clone(),
        })
    }
    /// Builds the rows that came into view, after a layout.
    fn update_rows(&self, gui: &mut Gui) {
        let Some(parts) = self.parts(gui) else {
            return;
        };
        let current = parts.state.borrow().current;
        parts.rows.borrow_mut().set_current(current);
        rows::update(gui, &parts.rows, &parts.scroll, parts.content, &|gui, index, shared| {
            parts.build_row(gui, index, shared)
        });
    }
    /// Gives the list a selection action bar with a button for each of `actions`, or a split button for a command with
    /// variations ([`ActionBarItem::split`]), which act on the selected items, replacing the one it had. The list
    /// starts without one, and [`remove_selection_actions`](Self::remove_selection_actions) removes it.
    ///
    /// The bar is attached above the list's frame, [`MetricRole::SPACING_RELATED`] from it, so that it reads as the
    /// list's, and in line with the content around the list where the frame merges with the borders around it. The
    /// list enables the commands only
    /// while something is selected, so their buttons show what can be done with a selection and their shortcuts don't
    /// act on nothing (a split button's variations too). They are this list's: another control or list that enables
    /// them would disagree with it. The commands of a bar this replaces are enabled again.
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
        let actions: Vec<ActionBarItem> = actions.into_iter().map(Into::into).collect();
        let commands: Vec<CommandId> = actions.iter().flat_map(ActionBarItem::commands).collect();
        let Some(list) = gui.get_widget_mut(*self) else {
            return;
        };
        let old_bar = list.selection_bar.take();
        let old_commands = std::mem::take(&mut list.selection_actions);
        if let Some(bar) = old_bar {
            gui.delete(bar);
        }
        for command in old_commands {
            command.set_enabled(gui, true);
        }
        if commands.is_empty() {
            return;
        }
        let node = ActionBar::node_builder().metric_style(MetricStyle::new().gap(MetricRole::SPACING_RELATED));
        let bar = ActionBar::build_kind(gui, node, ActionBarKind::Toolbar, &actions);
        gui.insert_child(*self, 0, bar);
        if let Some(list) = gui.get_widget_mut(*self) {
            list.selection_bar = Some(bar.into());
            list.selection_actions = commands;
        }
        self.enable_selection_actions(gui);
    }
    /// Removes the selection action bar, if the list has one, and enables its commands again, which are then the app's
    /// to enable. The same as [`set_selection_actions`](Self::set_selection_actions) with no actions.
    pub fn remove_selection_actions(&self, gui: &mut Gui) {
        self.set_selection_actions(gui, Vec::<ActionBarItem>::new());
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
        list.state.borrow_mut().draggable = true;
    }
    /// Makes the list accept drops of what `target` accepts, or stops it with `None`, as [`Gui::set_drop_target`]
    /// does, with the ring around the panel the rows scroll in, as [`Builder::drop_target`] puts it. A setter, so that
    /// the handler and the command can use the list's handle. The list doesn't take back what was dragged out of it.
    pub fn set_drop_target(&self, gui: &mut Gui, target: Option<DropTarget>) {
        if let Some(frame) = gui.get_widget(*self).map(|list| list.frame) {
            gui.set_drop_target(frame, target);
        }
    }
    /// Enables the selection action bar's commands while something is selected, and disables them while nothing is.
    fn enable_selection_actions(&self, gui: &mut Gui) {
        let Some(list) = gui.get_widget(*self) else {
            return;
        };
        let commands = list.selection_actions.clone();
        let selected = list.state.borrow().selected.contains(&true);
        for command in commands {
            command.set_enabled(gui, selected);
        }
    }
    /// Selects the items at `indices`, and only them, without calling the handler.
    fn select(&self, gui: &mut Gui, indices: impl IntoIterator<Item = usize>) {
        let Some(list) = gui.get_widget_mut(*self) else {
            return;
        };
        let mut state = list.state.borrow_mut();
        let len = state.len();
        state.selected = vec![false; len];
        let mut last = None;
        for index in indices {
            assert!(index < len, "list index {index} is out of range for {len} items");
            state.selected[index] = true;
            last = Some(index);
        }
        state.current = last.or(state.current);
        state.anchor = last.or(state.anchor);
        drop(state);
        self.enable_selection_actions(gui);
    }
}
impl<T: 'static> WidgetId<ListView<T, SingleSelection>> {
    /// The index of the selected item, or `None` if nothing is selected or the list has been deleted.
    pub fn selected_index(&self, gui: &Gui) -> Option<usize> {
        gui.get_widget(*self)?.state.borrow().selection().first().copied()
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
            .map(|list| list.state.borrow().selection())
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
        let state = list.state.borrow();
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
        let Some(list) = gui.get_widget_mut(*self) else {
            return;
        };
        let mut state = list.state.borrow_mut();
        let len = state.len();
        assert!(index < len, "list index {index} is out of range for {len} items");
        state.selected[index] = selected;
        if selected {
            // Shift+click and the arrow keys go on from the item selected last, as after a click.
            state.current = Some(index);
            state.anchor = Some(index);
        }
        drop(state);
        self.enable_selection_actions(gui);
    }
}

/// A row of a [`ListView`], or a cell of one laid out as a grid: the item's content, with the selection behind it.
struct ListRow {
    /// The index of the item, which changes when items before it come or go.
    index: Rc<Cell<usize>>,
    state: Rc<RefCell<ListState>>,
    notify: EventFn<Notify>,
    /// The columns its cells are in, in a table.
    table: Option<SharedTable>,
    hovered: bool,
    /// Where the primary button was pressed on the row, while it is held, if the list's items can be dragged.
    press: Option<PhysicalPoint>,
    /// Whether releasing the button selects the row alone: it was pressed in a selection of several items, which a
    /// drag would carry, so the selection stays as it is until the button is released without a drag.
    select_on_release: bool,
    /// Whether releasing the button over the row activates it: the list activates items on a single click, and the
    /// row was clicked without modifiers or a drag.
    activate_on_release: bool,
}

impl Widget for ListRow {
    fn column_widths(&mut self, width: Limit, context: &mut LayoutContext) -> Vec<i32> {
        (self.table.as_ref()).map_or_else(Vec::new, |table| {
            table.borrow().widths(width, context.theme(), context.scale())
        })
    }
    fn reveal_rect(&self, area: &Area) -> PhysicalRect {
        area.border_rect()
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let rect = context.area().background_rect;
        let over = !input.blocked && input.pointer_over(rect);
        // A key doesn't say whether the pointer is over the part of the list that shows.
        if input.event.is_pointer() && over != self.hovered {
            self.hovered = over;
            context.request_redraw();
        }
        match input.event {
            InputKind::PointerDown {
                button: PointerButton::Primary,
                clicks,
            } if over => {
                let mut state = self.state.borrow_mut();
                let selected = state.selected.get(self.index.get()).copied().unwrap_or(false);
                self.select_on_release = state.draggable && selected && input.modifiers == Modifiers::NONE;
                if self.select_on_release {
                    state.current = Some(self.index.get());
                    state.anchor = Some(self.index.get());
                } else if state.click(self.index.get(), input.modifiers) {
                    context.queue(&self.notify, Notify::Selection);
                }
                // A drag carries the selection, so it starts from a selected row: not one Ctrl+click deselected.
                let selected = state.selected.get(self.index.get()).copied().unwrap_or(false);
                self.press = (state.draggable && selected).then_some(input.pointer);
                let activate_on_click = state.activate_on_click;
                drop(state);
                self.activate_on_release = activate_on_click && clicks == 1 && input.modifiers == Modifiers::NONE;
                if clicks >= 2 && !activate_on_click {
                    context.queue(&self.notify, Notify::Activate(self.index.get()));
                }
                context.queue(&self.notify, Notify::Focus);
                context.request_redraw();
                InputAction::Block
            }
            // The secondary button, which opens a context menu the app gave the list, acts on the selection: a row
            // outside it is selected alone first, and a row in it keeps the selection as it is.
            InputKind::PointerDown {
                button: PointerButton::Secondary,
                ..
            } if over => {
                let mut state = self.state.borrow_mut();
                if !state.selected.get(self.index.get()).copied().unwrap_or(false) {
                    if state.click(self.index.get(), Modifiers::NONE) {
                        context.queue(&self.notify, Notify::Selection);
                    }
                } else {
                    state.current = Some(self.index.get());
                }
                drop(state);
                context.queue(&self.notify, Notify::Focus);
                context.request_redraw();
                InputAction::Block
            }
            InputKind::PointerMove if input.captured => {
                if let Some(press) = self.press
                    && (input.pointer - press).to_f32().length() >= context.drag_distance()
                {
                    self.press = None;
                    self.select_on_release = false;
                    self.activate_on_release = false;
                    context.queue(&self.notify, Notify::Drag);
                }
                InputAction::Block
            }
            InputKind::PointerUp {
                button: PointerButton::Primary,
            } if input.captured => {
                self.press = None;
                if std::mem::take(&mut self.select_on_release) && self.state.borrow_mut().select_only(self.index.get())
                {
                    context.queue(&self.notify, Notify::Selection);
                    context.request_redraw();
                }
                if std::mem::take(&mut self.activate_on_release) && input.pointer_over(rect) {
                    context.queue(&self.notify, Notify::Activate(self.index.get()));
                }
                InputAction::Block
            }
            _ => InputAction::Pass,
        }
    }
    fn draw(&mut self, context: &mut DrawContext) {
        let rect = context.area().background_rect;
        let state = self.state.borrow();
        let selected = state.selected.get(self.index.get()).copied().unwrap_or(false);
        let interaction = if self.hovered {
            Interaction::Hover
        } else {
            Interaction::Normal
        };
        let foreground = context.draw_visual(VisualRole::LIST_ROW, VisualState::new(interaction, selected), rect);
        context.set_foreground(foreground);
        // A selected row has the selection color, on which dimmed text is drawn in the foreground.
        context.set_highlighted(selected);
        // With multiple selection, the current item isn't always selected, so it is outlined while the list has the
        // focus.
        if state.multiple && state.focused && state.current == Some(self.index.get()) {
            context.draw_visual(VisualRole::FOCUS_SQUARE, VisualState::default(), rect);
        }
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        use accessibility::accesskit::{Action, Role};
        if self.table.is_some() {
            node.set_role(Role::Row);
            node.set_row_index(self.index.get());
        } else {
            node.set_role(Role::ListBoxOption);
        }
        node.set_selected(
            self.state
                .borrow()
                .selected
                .get(self.index.get())
                .copied()
                .unwrap_or(false),
        );
        // Not every option is in the tree, so say which of how many it is.
        node.set_position_in_set(self.index.get());
        node.add_action(Action::Click);
    }
    fn accessibility_action(
        &mut self,
        request: &accessibility::accesskit::ActionRequest,
        context: &mut InputContext,
    ) -> bool {
        if request.action != accessibility::accesskit::Action::Click {
            return false;
        }
        if self.state.borrow_mut().click(self.index.get(), Modifiers::NONE) {
            context.queue(&self.notify, Notify::Selection);
        }
        context.request_redraw();
        true
    }
}

/// The node of a [`ListView`] that holds the rows, inside its scroll area: it takes the focus and the keys.
struct ListContent {
    state: Rc<RefCell<ListState>>,
    rows: SharedRows,
    notify: EventFn<Notify>,
    /// The scroll area's state, for the height of a page.
    scroll: Option<Rc<ScrollState>>,
    /// How many columns the list has as a table.
    column_count: usize,
}

/// Whether the header of a list with columns shows in `layout`.
fn header_visibility(layout: ListLayout) -> Visibility {
    if layout == ListLayout::Table {
        Visibility::Visible
    } else {
        Visibility::Collapsed
    }
}

impl Widget for ListContent {
    fn measure(&mut self, available_space: PhysicalSizeLimit, context: &mut LayoutContext) -> PhysicalSize {
        // A grid would be at least a cell wide, if it fits.
        let cell = self.rows.borrow().cell_width(context.scale(), context.theme());
        let width = cell.unwrap_or(0).min(available_space.width.bound().unwrap_or(i32::MAX));
        PhysicalSize::new(width, 0)
    }
    fn layout(&mut self, _area: &Area, _context: &mut LayoutContext) {
        self.rows.borrow_mut().laid_out();
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        if !input.focused {
            return InputAction::Pass;
        }
        let Some(key) = input.event.key().filter(|key| key.pressed) else {
            return InputAction::Pass;
        };
        let modifiers = key.modifiers;
        let page = self.scroll.as_ref().map_or(0, |scroll| scroll.view.get().height);
        let mut state = self.state.borrow_mut();
        let Some(current) = state.current.or((state.len() > 0).then_some(0)) else {
            return InputAction::Pass;
        };
        let changed = match key.key {
            Key::Enter => {
                context.queue(&self.notify, Notify::Activate(current));
                return InputAction::Block;
            }
            Key::Space if state.multiple => {
                state.current = Some(current);
                state.anchor = Some(current);
                state.toggle(current)
            }
            Key::A if state.multiple && command(modifiers) => {
                let last = state.len() - 1;
                let changed = state.select_range(0, last);
                state.current = Some(current);
                changed
            }
            _ => match state.target(current, key.key, page, &self.rows.borrow()) {
                Some(target) => state.move_to(target, modifiers),
                None => return InputAction::Pass,
            },
        };
        if let Some(current) = state.current {
            self.rows.borrow_mut().reveal(current);
        }
        drop(state);
        if changed {
            context.queue(&self.notify, Notify::Selection);
        }
        context.request_redraw();
        InputAction::Block
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn focusable(&self) -> bool {
        self.state.borrow().len() > 0
    }
    fn focus_changed(&mut self, focused: bool, _context: &mut FocusContext) {
        let mut state = self.state.borrow_mut();
        state.focused = focused;
        // The keyboard starts at the selected item, or the first.
        if focused && state.current.is_none() && state.len() > 0 {
            state.current = Some(state.selection().first().copied().unwrap_or(0));
        }
    }
    fn reveal_rect(&self, area: &Area) -> PhysicalRect {
        let state = self.state.borrow();
        state.current.map_or(area.border_rect(), |current| {
            self.rows.borrow().rect(current, area.content_rect)
        })
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        let state = self.state.borrow();
        if state.layout == ListLayout::Table {
            node.set_role(accessibility::accesskit::Role::Grid);
            node.set_row_count(state.len());
            node.set_column_count(self.column_count);
        } else {
            node.set_role(accessibility::accesskit::Role::ListBox);
        }
        if state.multiple {
            node.set_multiselectable();
        }
        node.set_size_of_set(state.len());
        if let Some(row) = state.current.and_then(|current| self.rows.borrow().row(current)) {
            node.set_active_descendant(accessibility::access_id(row));
        }
    }
}

/// Builds a [`ListView`]. Create one with [`ListView::builder`] or [`ListView::multiple_builder`].
///
/// The builder's style is the list view's, the node placed in the parent; the list scrolls inside it, in a panel. Give
/// it a size, or [`Style::grow`], so that it doesn't grow to fit every item.
///
/// ```no_run
/// # use silica_gui::*;
/// # fn example(gui: &mut Gui) -> WidgetId<ListView<String>> {
/// ListView::builder("Fruit", |gui, fruit: &String| {
///     Label::builder(fruit).build(gui).into()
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
    /// select). Enter activates the current item either way. The default is `false`.
    pub fn activate_on_click(mut self, activate_on_click: bool) -> Self {
        self.activate_on_click = activate_on_click;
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
        // A drop target goes around the panel the rows scroll in, where the focus indicator goes, rather than the
        // selection action bar too.
        let drop_target = node.take_drop_target();
        let state = Rc::new(RefCell::new(ListState {
            multiple,
            layout,
            selected: Vec::new(),
            current: None,
            anchor: None,
            focused: false,
            draggable: false,
            activate_on_click,
        }));
        let rows = Rc::new(RefCell::new(Rows::new(layout.cell_width())));
        let placeholder = EventFn::new(|_, _| {});
        let content: NodeId = NodeBuilder::new()
            .modify_style(|style| style.direction = Direction::Column)
            .metric_style(layout.metric_style())
            .name(&name)
            .build_widget(
                gui,
                ListContent {
                    state: state.clone(),
                    rows: rows.clone(),
                    notify: placeholder.clone(),
                    scroll: None,
                    column_count: columns.len(),
                },
            )
            .into();
        let (frame, scroll) = ScrollArea::builder()
            .for_list()
            .vertical_scroll()
            .grow()
            .child(content)
            .build_parts(gui);
        gui.set_drop_target(frame, drop_target);
        // The selection action bar, when there is one, is attached above the frame of the rows' scroll area.
        let node = node
            .modify_style(|style| style.direction = Direction::Column)
            .metric_style(MetricStyle::new().gap(MetricRole::SPACING_RELATED));
        let list = node.child(frame).build_widget(
            gui,
            ListView {
                items: Rc::new(items),
                build_row,
                state: state.clone(),
                rows,
                scroll: scroll.clone(),
                content,
                notify: placeholder,
                frame: frame.into(),
                selection_bar: None,
                selection_actions: Vec::new(),
                drag: None,
                table: None,
                mode: PhantomData::<M>,
            },
        );
        // What the rows and the content tell the list, raised as the app's events with the list as their source.
        let notify_state = state.clone();
        let notify = EventFn::<Notify>::new(move |mut context, notify| match notify {
            Notify::Selection => {
                list.enable_selection_actions(context.gui());
                on_selection(context.executor(), list, &notify_state.borrow());
            }
            Notify::Activate(index) => {
                if let Some(on_activated) = &on_activated {
                    context.executor().queue_from(list, on_activated, index);
                }
            }
            Notify::Focus => context.gui().set_focus(content),
            Notify::Drag => {
                let indices = notify_state.borrow().selection();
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
        });
        if let Some(list) = gui.get_widget_mut(list) {
            list.notify = notify.clone();
        }
        let content_id = WidgetId::<ListContent>(content, PhantomData);
        if let Some(content) = gui.get_widget_mut(content_id) {
            content.notify = notify;
            content.scroll = Some(scroll);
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
