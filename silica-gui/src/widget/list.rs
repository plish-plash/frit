use std::{cell::RefCell, marker::PhantomData, rc::Rc};

use crate::*;

/// How a [`ListView`] arranges its items.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListLayout {
    /// One item per row, as wide as the list. Up and Down move between them.
    #[default]
    Rows,
    /// Equal cells, as many to a row as fit ([`Columns::Fill`]), like a file manager's icon view. Left and Right move
    /// to the previous and next item, and Up and Down to the nearest one in the row above or below.
    Grid,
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
/// Every item has a row, however many there are; a list that only builds the rows in view is planned. Create one with
/// [`ListView::builder`] or [`ListView::multiple_builder`].
pub struct ListView<T, M = SingleSelection> {
    items: Vec<T>,
    build_row: BuildRow<T>,
    state: Rc<RefCell<ListState>>,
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
    mode: PhantomData<M>,
}

/// The selection and geometry shared by a list view, its content and its rows.
struct ListState {
    multiple: bool,
    layout: ListLayout,
    selected: Vec<bool>,
    /// The item the keyboard is at, which Enter activates.
    current: Option<usize>,
    /// Where a range selected with Shift starts.
    anchor: Option<usize>,
    /// Each row's padding box at the last layout, in the content's coordinates.
    rects: Vec<PhysicalRect>,
    rows: Vec<WidgetId<ListRow>>,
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
    /// The item `key` moves to from `from`, if any.
    fn target(&self, from: usize, key: Key, page: i32) -> Option<usize> {
        let last = self.len().checked_sub(1)?;
        let rect = *self.rects.get(from)?;
        let grid = self.layout == ListLayout::Grid;
        match key {
            Key::Home => Some(0),
            Key::End => Some(last),
            Key::ArrowLeft if grid => from.checked_sub(1),
            Key::ArrowRight if grid => (from < last).then_some(from + 1),
            Key::ArrowUp | Key::ArrowDown => {
                let down = key == Key::ArrowDown;
                // The nearest item in the next line that way, then the nearest to the same place in it.
                (0..self.len())
                    .filter(|index| {
                        let other = self.rects[*index];
                        if down {
                            other.min_y() >= rect.max_y()
                        } else {
                            other.max_y() <= rect.min_y()
                        }
                    })
                    .min_by_key(|index| {
                        let other = self.rects[*index];
                        let lines = if down {
                            other.min_y() - rect.max_y()
                        } else {
                            rect.min_y() - other.max_y()
                        };
                        (lines, (other.center().x - rect.center().x).abs())
                    })
            }
            Key::PageDown => {
                let limit = rect.min_y() + page;
                Some(
                    (from..=last)
                        .take_while(|index| self.rects[*index].min_y() <= limit)
                        .last()?
                        .max(from),
                )
            }
            Key::PageUp => {
                let limit = rect.min_y() - page;
                (0..=from).find(|index| self.rects[*index].min_y() >= limit)
            }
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
}
#[cfg(test)]
impl<T, M> ListView<T, M> {
    /// The row of the item at `index`.
    pub(crate) fn row(&self, index: usize) -> NodeId {
        self.state.borrow().rows[index].into()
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

/// Creates a row holding the content `build_row` makes for `item`, the item at `index`.
fn make_row<T>(
    gui: &mut Gui,
    build_row: &BuildRow<T>,
    state: &Rc<RefCell<ListState>>,
    notify: &EventFn<Notify>,
    index: usize,
    item: &T,
) -> WidgetId<ListRow> {
    let content = build_row(gui, item);
    // A row's content is centered vertically, and a grid cell's in both directions.
    let grid = state.borrow().layout == ListLayout::Grid;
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
        .child(content)
        .build_widget(
            gui,
            ListRow {
                index,
                state: state.clone(),
                notify: notify.clone(),
                hovered: false,
                press: None,
                select_on_release: false,
                activate_on_release: false,
            },
        )
}

/// What a list view's handle methods need from it, cloned so that the [`Gui`] is free to build rows.
struct ListParts<T> {
    build_row: BuildRow<T>,
    state: Rc<RefCell<ListState>>,
    content: NodeId,
    notify: EventFn<Notify>,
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
    /// Replaces every item, and clears the selection, without calling the handler. Does nothing if the list has been
    /// deleted.
    pub fn set_items(&self, gui: &mut Gui, items: impl IntoIterator<Item = T>) {
        let Some(list) = gui.get_widget_mut(*self) else {
            return;
        };
        list.items = items.into_iter().collect();
        let old_rows = std::mem::take(&mut list.state.borrow_mut().rows);
        for row in old_rows {
            gui.delete(row);
        }
        self.build_rows(gui);
    }
    /// Inserts `item` at `index`, moving the items after it along, without calling the handler. The selection stays on
    /// the same items. Does nothing if the list has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is greater than the number of items.
    pub fn insert(&self, gui: &mut Gui, index: usize, item: T) {
        let Some(parts) = self.parts(gui) else {
            return;
        };
        let len = self.len(gui);
        assert!(index <= len, "list index {index} is out of range for {len} items");
        let row = make_row(gui, &parts.build_row, &parts.state, &parts.notify, index, &item);
        gui.insert_child(parts.content, index, row);
        if let Some(list) = gui.get_widget_mut(*self) {
            list.items.insert(index, item);
        }
        {
            let mut state = parts.state.borrow_mut();
            state.selected.insert(index, false);
            state.rects.insert(index, PhysicalRect::zero());
            state.rows.insert(index, row);
            let shift = |position: &mut Option<usize>| {
                if let Some(position) = position.as_mut().filter(|position| **position >= index) {
                    *position += 1;
                }
            };
            shift(&mut state.current);
            shift(&mut state.anchor);
        }
        renumber(gui, &parts.state, index + 1);
    }
    /// Removes and returns the item at `index`, moving the items after it back, without calling the handler. The
    /// selection stays on the other items. `None` if the list has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn remove(&self, gui: &mut Gui, index: usize) -> Option<T> {
        let parts = self.parts(gui)?;
        let list = gui.get_widget_mut(*self)?;
        let len = list.items.len();
        assert!(index < len, "list index {index} is out of range for {len} items");
        let item = list.items.remove(index);
        let row = {
            let mut state = parts.state.borrow_mut();
            state.selected.remove(index);
            state.rects.remove(index);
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
            state.rows.remove(index)
        };
        gui.delete(row);
        renumber(gui, &parts.state, index);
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
        let Some(parts) = self.parts(gui) else {
            return;
        };
        let len = self.len(gui);
        assert!(index < len, "list index {index} is out of range for {len} items");
        let row = parts.state.borrow().rows[index];
        for child in gui.children(row).to_vec() {
            gui.delete(child);
        }
        let content = (parts.build_row)(gui, &item);
        gui.add_child(row, content);
        if let Some(list) = gui.get_widget_mut(*self) {
            list.items[index] = item;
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
        let row = list.state.borrow().rows[index];
        gui.reveal(row);
    }
    fn parts(&self, gui: &Gui) -> Option<ListParts<T>> {
        let list = gui.get_widget(*self)?;
        Some(ListParts {
            build_row: list.build_row.clone(),
            state: list.state.clone(),
            content: list.content,
            notify: list.notify.clone(),
        })
    }
    /// Builds a row for every item, with nothing selected.
    fn build_rows(&self, gui: &mut Gui) {
        let Some(parts) = self.parts(gui) else {
            return;
        };
        let items = std::mem::take(&mut gui.get_widget_mut(*self).unwrap().items);
        let rows: Vec<WidgetId<ListRow>> = items
            .iter()
            .enumerate()
            .map(|(index, item)| make_row(gui, &parts.build_row, &parts.state, &parts.notify, index, item))
            .collect();
        for row in &rows {
            gui.add_child(parts.content, *row);
        }
        {
            let mut state = parts.state.borrow_mut();
            state.selected = vec![false; rows.len()];
            state.rects = vec![PhysicalRect::zero(); rows.len()];
            state.rows = rows;
            state.current = None;
            state.anchor = None;
        }
        if let Some(list) = gui.get_widget_mut(*self) {
            list.items = items;
        }
        self.enable_selection_actions(gui);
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

/// Tells the rows from `start` on their index again, after an item was inserted or removed before them.
fn renumber(gui: &mut Gui, state: &Rc<RefCell<ListState>>, start: usize) {
    let rows = state.borrow().rows.clone();
    for (index, row) in rows.into_iter().enumerate().skip(start) {
        if let Some(row) = gui.get_widget_mut(row) {
            row.index = index;
        }
    }
}

/// A row of a [`ListView`], or a cell of one laid out as a grid: the item's content, with the selection behind it.
struct ListRow {
    index: usize,
    state: Rc<RefCell<ListState>>,
    notify: EventFn<Notify>,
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
    fn layout(&mut self, area: &Area, _context: &mut LayoutContext) {
        if let Some(rect) = self.state.borrow_mut().rects.get_mut(self.index) {
            *rect = area.background_rect;
        }
    }
    fn reveal_rect(&self, area: &Area) -> PhysicalRect {
        area.border_rect()
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let rect = context.area().background_rect;
        let over = !input.blocked && input.pointer_over(rect);
        if over != self.hovered {
            self.hovered = over;
            context.request_redraw();
        }
        match input.event {
            InputKind::PointerDown {
                button: PointerButton::Primary,
                clicks,
            } if over => {
                let mut state = self.state.borrow_mut();
                let selected = state.selected.get(self.index).copied().unwrap_or(false);
                self.select_on_release = state.draggable && selected && input.modifiers == Modifiers::NONE;
                if self.select_on_release {
                    state.current = Some(self.index);
                    state.anchor = Some(self.index);
                } else if state.click(self.index, input.modifiers) {
                    context.queue(&self.notify, Notify::Selection);
                }
                // A drag carries the selection, so it starts from a selected row: not one Ctrl+click deselected.
                let selected = state.selected.get(self.index).copied().unwrap_or(false);
                self.press = (state.draggable && selected).then_some(input.pointer);
                let activate_on_click = state.activate_on_click;
                drop(state);
                self.activate_on_release = activate_on_click && clicks == 1 && input.modifiers == Modifiers::NONE;
                if clicks >= 2 && !activate_on_click {
                    context.queue(&self.notify, Notify::Activate(self.index));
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
                if !state.selected.get(self.index).copied().unwrap_or(false) {
                    if state.click(self.index, Modifiers::NONE) {
                        context.queue(&self.notify, Notify::Selection);
                    }
                } else {
                    state.current = Some(self.index);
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
                if std::mem::take(&mut self.select_on_release) && self.state.borrow_mut().select_only(self.index) {
                    context.queue(&self.notify, Notify::Selection);
                    context.request_redraw();
                }
                if std::mem::take(&mut self.activate_on_release) && input.pointer_over(rect) {
                    context.queue(&self.notify, Notify::Activate(self.index));
                }
                InputAction::Block
            }
            _ => InputAction::Pass,
        }
    }
    fn draw(&mut self, context: &mut DrawContext) {
        let rect = context.area().background_rect;
        let state = self.state.borrow();
        let selected = state.selected.get(self.index).copied().unwrap_or(false);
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
        if state.multiple && state.focused && state.current == Some(self.index) {
            context.draw_visual(VisualRole::FOCUS_SQUARE, VisualState::default(), rect);
        }
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        use accessibility::accesskit::{Action, Role};
        node.set_role(Role::ListBoxOption);
        node.set_selected(self.state.borrow().selected.get(self.index).copied().unwrap_or(false));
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
        if self.state.borrow_mut().click(self.index, Modifiers::NONE) {
            context.queue(&self.notify, Notify::Selection);
        }
        context.request_redraw();
        true
    }
}

/// The node of a [`ListView`] that holds the rows, inside its scroll area: it takes the focus and the keys.
struct ListContent {
    state: Rc<RefCell<ListState>>,
    notify: EventFn<Notify>,
    /// The scroll area's state, for the height of a page.
    scroll: Option<Rc<ScrollState>>,
}

impl Widget for ListContent {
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
            _ => match state.target(current, key.key, page) {
                Some(target) => state.move_to(target, modifiers),
                None => return InputAction::Pass,
            },
        };
        drop(state);
        if changed {
            context.queue(&self.notify, Notify::Selection);
        }
        context.request_reveal();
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
        state
            .current
            .and_then(|current| state.rects.get(current).copied())
            .unwrap_or(area.border_rect())
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        let state = self.state.borrow();
        node.set_role(accessibility::accesskit::Role::ListBox);
        if state.multiple {
            node.set_multiselectable();
        }
        if let Some(row) = state.current.and_then(|current| state.rows.get(current)) {
            node.set_active_descendant(accessibility::access_id((*row).into()));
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
        }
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
        } = self;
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
            rects: Vec::new(),
            rows: Vec::new(),
            focused: false,
            draggable: false,
            activate_on_click,
        }));
        let placeholder = EventFn::new(|_, _| {});
        let content: NodeId = NodeBuilder::new()
            .modify_style(|style| match layout {
                ListLayout::Rows => style.direction = Direction::Column,
                ListLayout::Grid => style.layout = Layout::Grid(Columns::Fill),
            })
            // A grid's cells are spaced apart, and from the panel's border by the same amount.
            .metric_style(MetricStyle {
                gap: (layout == ListLayout::Grid).then_some(MetricRole::GRID),
                padding: (layout == ListLayout::Grid).then_some(MetricRole::GRID),
                ..Default::default()
            })
            .name(&name)
            .build_widget(
                gui,
                ListContent {
                    state: state.clone(),
                    notify: placeholder.clone(),
                    scroll: None,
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
                items,
                build_row,
                state: state.clone(),
                content,
                notify: placeholder,
                frame: frame.into(),
                selection_bar: None,
                selection_actions: Vec::new(),
                drag: None,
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
        list.build_rows(gui);
        list.select(gui, selected);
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
