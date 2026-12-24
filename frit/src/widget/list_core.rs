//! What a list view and a tree view share: rows that can be selected, the keys that move between them, the action
//! bar above them, and dragging. Both know their rows by index: a tree's are the items that are shown, in the
//! order they are shown in, and its [`Outline`] says which items those are.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use super::{
    outline::{Outline, TreeItemId},
    rows::{Removal, Rows, SharedRows, nearest},
    table::SharedTable,
};
use crate::*;

/// What a list view or a tree view shares with its content and its rows: the selection, and what its rows do.
pub(super) struct ListState {
    pub multiple: bool,
    pub layout: ListLayout,
    /// The items of a tree view, whose rows are those it shows.
    pub outline: Option<Outline>,
    /// Whether items of a tree take drops, so that holding a drag over a collapsed one expands it.
    pub item_drops: bool,
    /// The action bar, if there is one, and what is in it: what acts on the selection, then on the list itself.
    action_bar: Option<NodeId>,
    selection_actions: Vec<ActionBarItem>,
    list_actions: Vec<ActionBarItem>,
    pub selected: Vec<bool>,
    /// The item the keyboard is at, which Enter activates.
    pub current: Option<usize>,
    /// Where a range selected with Shift starts.
    pub anchor: Option<usize>,
    focused: bool,
    /// Whether the window has the keyboard, so that the focus shows.
    window_active: bool,
    /// Whether the selected items can be dragged out.
    pub draggable: bool,
    /// Whether a single click activates an item, rather than a double-click.
    activate_on_click: bool,
    /// Whether the app does something with an activated item. Otherwise activating one presses the default button.
    handles_activation: bool,
}

/// Something a row or the content tells the list or tree view, which raises the app's events.
#[derive(Clone, Copy, Debug)]
pub(super) enum Notify {
    /// The selection changed.
    Selection,
    /// The item at this index was activated.
    Activate(usize),
    /// A row was clicked, so the list takes the focus.
    Focus,
    /// The pointer moved far enough with the button held on a selected row: the selection is dragged.
    Drag,
    /// The user expanded (`true`) or collapsed an item of a tree.
    Expand(TreeItemId, bool),
}

impl ListState {
    pub fn len(&self) -> usize {
        self.selected.len()
    }
    pub fn selection(&self) -> Vec<usize> {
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
    /// Makes room for `count` items inserted at `index`. The selection stays on the same items.
    pub fn inserted(&mut self, index: usize, count: usize) {
        self.selected.splice(index..index, std::iter::repeat_n(false, count));
        for position in [&mut self.current, &mut self.anchor] {
            *position = position.map(|position| if position >= index { position + count } else { position });
        }
    }
    /// Forgets the items of `removal`, which were removed. The selection stays on the others, and the keyboard goes to
    /// the item after the one it was at if that was removed, or to the last.
    pub fn removed(&mut self, removal: &Removal) {
        removal.take(&mut self.selected);
        let last = self.len().checked_sub(1);
        for position in [&mut self.current, &mut self.anchor] {
            *position = position.and_then(|position| match removal.shift(position) {
                Ok(position) => Some(position),
                Err(next) => last.map(|last| next.min(last)),
            });
        }
    }
    /// Makes the items those of an updated list of `len`: the item at each index is now at the one `moved` has there,
    /// or gone. The selection stays on those that are still there, and the keyboard goes as in [`removed`](Self::removed).
    pub fn updated(&mut self, moved: &[Option<usize>], len: usize) {
        let selected = std::mem::replace(&mut self.selected, vec![false; len]);
        for (selected, moved) in selected.into_iter().zip(moved) {
            if let Some(index) = moved {
                self.selected[*index] = selected;
            }
        }
        for position in [&mut self.current, &mut self.anchor] {
            *position = position.and_then(|position| nearest(moved, position));
        }
    }
    /// Forgets every item, for `len` others, none of them selected.
    pub fn reset(&mut self, len: usize) {
        self.selected = vec![false; len];
        (self.current, self.anchor) = (None, None);
    }
    /// The item at `index` of a tree, and its outline.
    fn tree_item(&self, index: usize) -> Option<(&Outline, TreeItemId)> {
        let outline = self.outline.as_ref()?;
        Some((outline, *outline.shown().get(index)?))
    }
    /// The item at `index` of a tree, and whether it is expanded, if it has children.
    fn expandable(&self, index: usize) -> Option<(TreeItemId, bool)> {
        let (outline, id) = self.tree_item(index)?;
        outline.has_children(id).then(|| (id, outline.is_expanded(id)))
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

/// A row of a list or tree view, or a cell of a list laid out as a grid: the item's content, with the selection behind
/// it.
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

impl ListRow {
    /// Where the arrow of a tree's item is, after the indents of the items it is inside: as tall as the row, so that
    /// it is easy to hit.
    fn arrow_rect(&self, area: &Area, theme: &Theme) -> Option<PhysicalRect> {
        let state = self.state.borrow();
        let (outline, id) = state.tree_item(self.index.get())?;
        let indent = tree_indent(theme, area.scale);
        let (row, left) = (area.background_rect, area.content_rect.min_x());
        Some(PhysicalRect::new(
            PhysicalPoint::new(left + outline.level(id) as i32 * indent, row.min_y()),
            PhysicalSize::new(indent, row.height()),
        ))
    }
    /// The item, if it is one of a tree that has children, and whether it is expanded.
    fn expandable(&self) -> Option<(TreeItemId, bool)> {
        self.state.borrow().expandable(self.index.get())
    }
}

/// How far an item of a tree is indented from the one it is inside, in physical pixels.
fn tree_indent(theme: &Theme, scale: ScaleFactor) -> i32 {
    (theme.metric(MetricRole::TREE_INDENT).unwrap_or(0.0).round() as i32).to_physical(scale)
}

/// The space before a tree item's content: the indents of the items it is inside, and the item's arrow, which its row
/// draws.
struct Indent {
    level: usize,
}

impl Widget for Indent {
    fn measure(&mut self, _available_space: PhysicalSizeLimit, context: &mut LayoutContext) -> PhysicalSize {
        let indent = tree_indent(context.theme(), context.scale());
        PhysicalSize::new((self.level as i32 + 1) * indent, 0)
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_hidden();
    }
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
                // The arrow expands or collapses the item, and the selection stays as it is.
                if let Some((id, expanded)) = self.expandable()
                    && (self.arrow_rect(context.area(), context.theme()))
                        .is_some_and(|arrow| arrow.contains(input.pointer))
                {
                    context.queue(&self.notify, Notify::Expand(id, !expanded));
                    context.queue(&self.notify, Notify::Focus);
                    return InputAction::Block;
                }
                let mut state = self.state.borrow_mut();
                // Both presses of a double click have to be of this item: another may have moved under the pointer
                // between them.
                let pressed_again = clicks >= 2 && state.current == Some(self.index.get());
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
                if pressed_again && !activate_on_click {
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
        // focus, and the window the keyboard.
        if state.multiple && state.focused && state.window_active && state.current == Some(self.index.get()) {
            context.draw_visual(VisualRole::FOCUS_SQUARE, VisualState::default(), rect);
        }
        drop(state);
        if let Some((_, expanded)) = self.expandable()
            && let Some(arrow) = self.arrow_rect(context.area(), context.theme())
        {
            let role = if expanded {
                VisualRole::ARROW_DOWN_SMALL
            } else {
                VisualRole::ARROW_RIGHT_SMALL
            };
            context.draw_visual(role, VisualState::default(), arrow);
        }
    }
    /// The shape of the drop ring of an item that takes drops.
    fn focus_role(&self) -> VisualRole {
        VisualRole::FOCUS_SQUARE
    }
    fn opens_for_drag(&self) -> bool {
        self.state.borrow().item_drops && self.expandable().is_some_and(|(_, expanded)| !expanded)
    }
    fn open_for_drag(&mut self, context: &mut InputContext) {
        if let Some((id, _)) = self.expandable() {
            context.queue(&self.notify, Notify::Expand(id, true));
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
        let state = self.state.borrow();
        if let Some((outline, id)) = state.tree_item(self.index.get()) {
            node.set_role(Role::TreeItem);
            node.set_level(outline.level(id));
            if outline.has_children(id) {
                let expanded = outline.is_expanded(id);
                node.set_expanded(expanded);
                node.add_action(if expanded { Action::Collapse } else { Action::Expand });
            }
        }
        node.set_selected(state.selected.get(self.index.get()).copied().unwrap_or(false));
        // Not every option is in the tree, so say which of how many it is. A tree's item is one of its siblings.
        let position = match state.tree_item(self.index.get()) {
            Some((outline, id)) => outline.position(id).unwrap_or(0),
            None => self.index.get(),
        };
        node.set_position_in_set(position);
        node.add_action(Action::Click);
    }
    fn accessibility_action(
        &mut self,
        request: &accessibility::accesskit::ActionRequest,
        context: &mut InputContext,
    ) -> bool {
        use accessibility::accesskit::Action;
        match request.action {
            Action::Click => {}
            Action::Expand | Action::Collapse => {
                let expand = request.action == Action::Expand;
                let item = self.expandable().filter(|(_, expanded)| *expanded != expand);
                if let Some((id, _)) = item {
                    context.queue(&self.notify, Notify::Expand(id, expand));
                }
                return item.is_some();
            }
            _ => return false,
        }
        if self.state.borrow_mut().click(self.index.get(), Modifiers::NONE) {
            context.queue(&self.notify, Notify::Selection);
        }
        context.request_redraw();
        true
    }
}

/// The node of a list or tree view that holds the rows, inside its scroll area: it takes the focus and the keys.
struct ListContent {
    state: Rc<RefCell<ListState>>,
    rows: SharedRows,
    notify: EventFn<Notify>,
    /// The scroll area's state, for the height of a page.
    scroll: Option<Rc<ScrollState>>,
    /// How many columns the list has as a table.
    column_count: usize,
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
        // Keys with Alt are the app's, such as Alt+Left to go back.
        if modifiers.alt {
            return InputAction::Pass;
        }
        let page = self.scroll.as_ref().map_or(0, |scroll| scroll.view.get().height);
        let mut state = self.state.borrow_mut();
        let Some(current) = state.current.or((state.len() > 0).then_some(0)) else {
            return InputAction::Pass;
        };
        let changed = match key.key {
            // Left to the default button if it would do nothing here, as in a text field that isn't submitted.
            Key::Enter if !state.handles_activation && state.expandable(current).is_none() => {
                return InputAction::Pass;
            }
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
            Key::ArrowRight | Key::ArrowLeft if modifiers == Modifiers::NONE && state.outline.is_some() => {
                let expand = key.key == Key::ArrowRight;
                if let Some((id, expanded)) = state.expandable(current)
                    && expanded != expand
                {
                    state.current = Some(current);
                    context.queue(&self.notify, Notify::Expand(id, expand));
                    return InputAction::Block;
                }
                let target = state.tree_item(current).and_then(|(outline, id)| {
                    if expand {
                        outline.index(*outline.children(Some(id)).first()?)
                    } else {
                        outline.index(outline.parent(id)?)
                    }
                });
                match target {
                    Some(target) => state.move_to(target, modifiers),
                    None => return InputAction::Pass,
                }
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
        state.window_active = true;
        // The keyboard starts at the selected item, or the first.
        if focused && state.current.is_none() && state.len() > 0 {
            state.current = Some(state.selection().first().copied().unwrap_or(0));
        }
    }
    fn window_active_changed(&mut self, active: bool, _context: &mut FocusContext) {
        self.state.borrow_mut().window_active = active;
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
        if state.outline.is_some() {
            node.set_role(accessibility::accesskit::Role::Tree);
        } else if state.layout == ListLayout::Table {
            node.set_role(accessibility::accesskit::Role::Grid);
            node.set_row_count(state.len());
            node.set_column_count(self.column_count);
        } else {
            node.set_role(accessibility::accesskit::Role::ListBox);
        }
        if state.multiple {
            node.set_multiselectable();
        }
        // A tree's items are in sets with their siblings, which have different sizes.
        if state.outline.is_none() {
            node.set_size_of_set(state.len());
        }
        if let Some(row) = state.current.and_then(|current| self.rows.borrow().row(current)) {
            node.set_active_descendant(accessibility::access_id(row));
        }
    }
}

/// The parts a list view and a tree view have in common, cloned so that the [`Gui`] is free to build rows.
#[derive(Clone)]
pub(super) struct ListCore {
    pub state: Rc<RefCell<ListState>>,
    pub rows: SharedRows,
    pub scroll: Rc<ScrollState>,
    /// The node that holds the rows, inside the scroll area.
    pub content: NodeId,
    /// The scroll area's frame around the rows.
    pub frame: NodeId,
    pub notify: EventFn<Notify>,
}

/// What a [`ListCore`] is built from.
pub(super) struct ListCoreOptions<'a> {
    pub name: &'a str,
    pub multiple: bool,
    pub layout: ListLayout,
    pub outline: Option<Outline>,
    pub activate_on_click: bool,
    pub handles_activation: bool,
    pub fit_height: bool,
    pub column_count: usize,
    /// What the frame accepts, where the ring goes: where the focus indicator does, not around the action bar too.
    pub drop_target: Option<DropTarget>,
}

impl ListCore {
    /// Builds the frame and the node that holds the rows, which tell no one anything until
    /// [`set_notify`](Self::set_notify).
    pub fn new(gui: &mut Gui, options: ListCoreOptions) -> Self {
        let ListCoreOptions { layout, outline, .. } = options;
        let follows_end = outline.is_none();
        let state = Rc::new(RefCell::new(ListState {
            multiple: options.multiple,
            layout,
            outline,
            item_drops: false,
            action_bar: None,
            selection_actions: Vec::new(),
            list_actions: Vec::new(),
            selected: Vec::new(),
            current: None,
            anchor: None,
            focused: false,
            window_active: true,
            draggable: false,
            activate_on_click: options.activate_on_click,
            handles_activation: options.handles_activation,
        }));
        let rows = Rc::new(RefCell::new(Rows::new(layout.cell_width(), follows_end)));
        let notify = EventFn::new(|_, _| {});
        let content: NodeId = NodeBuilder::new()
            .modify_style(|style| style.direction = Direction::Column)
            .metric_style(layout.metric_style())
            .name(options.name)
            .build_widget(
                gui,
                ListContent {
                    state: state.clone(),
                    rows: rows.clone(),
                    notify: notify.clone(),
                    scroll: None,
                    column_count: options.column_count,
                },
            )
            .into();
        let (frame, scroll) = ScrollArea::builder()
            .for_list()
            .vertical_scroll()
            .fit_height(options.fit_height)
            .grow()
            .child(content)
            .build_parts(gui);
        gui.set_drop_target(frame, options.drop_target);
        if let Some(content) = gui.get_widget_mut(Self::content_id(content)) {
            content.scroll = Some(scroll.clone());
        }
        ListCore {
            state,
            rows,
            scroll,
            content,
            frame: frame.into(),
            notify,
        }
    }
    fn content_id(content: NodeId) -> WidgetId<ListContent> {
        WidgetId(content, std::marker::PhantomData)
    }
    /// The style of the view's own node: the action bar, when there is one, is attached above the frame.
    pub fn style_owner(node: NodeBuilder) -> NodeBuilder {
        node.modify_style(|style| style.direction = Direction::Column)
            .metric_style(MetricStyle::new().gap(MetricRole::SPACING_RELATED))
    }
    /// Has the rows built from now on, and the content, tell `notify` what the user does.
    pub fn set_notify(&mut self, gui: &mut Gui, notify: EventFn<Notify>) {
        self.notify = notify.clone();
        if let Some(content) = gui.get_widget_mut(Self::content_id(self.content)) {
            content.notify = notify;
        }
    }
    /// The node of a row that isn't a table's. Its content is centered vertically, and in a grid's cell in both
    /// directions.
    pub fn row_node(&self) -> NodeBuilder {
        let grid = matches!(self.state.borrow().layout, ListLayout::Grid { .. });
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
    }
    /// What goes before the content in the row of a tree's item inside `level` others.
    pub fn indent(gui: &mut Gui, level: usize) -> NodeId {
        NodeBuilder::new().build_widget(gui, Indent { level }).into()
    }
    /// Builds the row whose index is kept in `index`, from its `node`, which holds its content. A table's rows are laid
    /// out in the columns of `table`.
    pub fn build_row(
        &self,
        gui: &mut Gui,
        node: NodeBuilder,
        index: Rc<Cell<usize>>,
        table: Option<SharedTable>,
    ) -> NodeId {
        node.build_widget(
            gui,
            ListRow {
                index,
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
    /// Whether the drag in progress started on one of the rows, so that it carries the selected items.
    pub fn is_drag_source(&self, gui: &Gui) -> bool {
        std::iter::successors(gui.pointer_capture(), |node| gui.parent(*node)).any(|node| node == self.content)
    }
    /// Makes room for `count` items inserted at `index`, without building their rows.
    pub fn inserted(&self, index: usize, count: usize) {
        self.state.borrow_mut().inserted(index, count);
        self.rows.borrow_mut().inserted(index, count, &self.scroll);
    }
    /// Deletes the rows of the items of `removal`, which were removed.
    pub fn removed(&self, gui: &mut Gui, removal: &Removal) {
        self.state.borrow_mut().removed(removal);
        let rows = (self.rows.borrow_mut()).removed(removal, &self.scroll);
        for row in rows {
            gui.delete(row);
        }
    }
    /// Moves the rows and the selection with the items, which were updated: see [`ListState::updated`]. Deletes the
    /// rows of those that are gone.
    pub fn updated(&self, gui: &mut Gui, moved: &[Option<usize>], len: usize) {
        self.state.borrow_mut().updated(moved, len);
        let rows = (self.rows.borrow_mut()).updated(moved, len, &self.scroll);
        for row in rows {
            gui.delete(row);
        }
    }
    /// Selects the items at `indices`, and only them.
    ///
    /// # Panics
    ///
    /// Panics if one is out of range.
    pub fn select(&self, gui: &mut Gui, indices: impl IntoIterator<Item = usize>) {
        {
            let mut state = self.state.borrow_mut();
            let len = state.len();
            let mut selected = vec![false; len];
            let mut last = None;
            for index in indices {
                assert!(index < len, "list index {index} is out of range for {len} items");
                selected[index] = true;
                last = Some(index);
            }
            if state.selected == selected {
                return;
            }
            state.selected = selected;
            state.current = last.or(state.current);
            state.anchor = last.or(state.anchor);
        }
        self.enable_selection_actions(gui);
        gui.request_redraw();
    }
    /// Selects or deselects the item at `index`, leaving the others as they are.
    ///
    /// # Panics
    ///
    /// Panics if it is out of range.
    pub fn set_selected(&self, gui: &mut Gui, index: usize, selected: bool) {
        {
            let mut state = self.state.borrow_mut();
            let len = state.len();
            assert!(index < len, "list index {index} is out of range for {len} items");
            if state.selected[index] == selected {
                return;
            }
            state.selected[index] = selected;
            if selected {
                // Shift+click and the arrow keys go on from the item selected last, as after a click.
                state.current = Some(index);
                state.anchor = Some(index);
            }
        }
        self.enable_selection_actions(gui);
        gui.request_redraw();
    }
    /// Enables the commands that act on the selection while something is selected, and disables them while nothing is.
    pub fn enable_selection_actions(&self, gui: &mut Gui) {
        let (commands, selected) = {
            let state = self.state.borrow();
            let commands: Vec<CommandId> = (state.selection_actions.iter())
                .flat_map(ActionBarItem::commands)
                .collect();
            (commands, state.selected.contains(&true))
        };
        for command in commands {
            command.set_enabled(gui, selected);
        }
    }
    /// Puts `actions`, which act on the selection, in the action bar of the view, whose node is `owner`, in place of
    /// those before, whose commands are enabled again.
    pub fn set_selection_actions(
        &self,
        gui: &mut Gui,
        owner: NodeId,
        actions: impl IntoIterator<Item = impl Into<ActionBarItem>>,
    ) {
        let actions = actions.into_iter().map(Into::into).collect();
        let old = std::mem::replace(&mut self.state.borrow_mut().selection_actions, actions);
        for command in old.iter().flat_map(ActionBarItem::commands) {
            command.set_enabled(gui, true);
        }
        self.build_action_bar(gui, owner);
        self.enable_selection_actions(gui);
    }
    /// Puts `actions`, which act on the view itself, in its action bar, in place of those before. Whether they are
    /// enabled is up to the app.
    pub fn set_list_actions(
        &self,
        gui: &mut Gui,
        owner: NodeId,
        actions: impl IntoIterator<Item = impl Into<ActionBarItem>>,
    ) {
        let actions = actions.into_iter().map(Into::into).collect();
        self.state.borrow_mut().list_actions = actions;
        self.build_action_bar(gui, owner);
    }
    /// Builds the action bar again, above the frame, or removes it if there is nothing in it.
    fn build_action_bar(&self, gui: &mut Gui, owner: NodeId) {
        let (old, selection_actions, list_actions) = {
            let mut state = self.state.borrow_mut();
            let old = state.action_bar.take();
            (old, state.selection_actions.clone(), state.list_actions.clone())
        };
        if let Some(bar) = old {
            gui.delete(bar);
        }
        if selection_actions.is_empty() && list_actions.is_empty() {
            return;
        }
        let groups = [&selection_actions[..], &list_actions[..]];
        let bar = ActionBar::build_groups(gui, ActionBar::node_builder(), ActionBarKind::Toolbar, &groups);
        gui.insert_child(owner, 0, bar);
        self.state.borrow_mut().action_bar = Some(bar.into());
    }
}
