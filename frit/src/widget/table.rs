//! The columns of a table: what an app says about them, and the header and the widths that the rows share
//! (ARCHITECTURE.md, Tables). [`ListView`] shows them in its table layout.

use std::{cell::RefCell, cmp::Ordering, ops::Range, rc::Rc};

use crate::*;

/// The function that builds the content of an item's cell.
pub(super) type BuildCell<T> = Rc<dyn Fn(&mut Gui, &T) -> NodeId>;
/// The order of two items.
pub(super) type Compare<T> = Rc<dyn Fn(&T, &T) -> Ordering>;

/// A column of a [`ListView`] shown as a table ([`ListLayout::Table`]): its heading, what its cells show, and whether
/// the user can sort by it.
///
/// ```no_run
/// # use frit::*;
/// struct File {
///     name: String,
///     size: u64,
/// }
/// # fn example(gui: &mut Gui) -> WidgetId<ListView<File>> {
/// let columns = [
///     Column::text("Name", |file: &File| file.name.clone())
///         .width(40)
///         .grow()
///         .sort_by(|a, b| a.name.cmp(&b.name)),
///     Column::text("Size", |file: &File| format!("{} B", file.size))
///         .align_end()
///         .sort_by(|a, b| a.size.cmp(&b.size)),
/// ];
/// ListView::table_builder("Files", columns)
///     .grow()
///     .build(gui, |_context, index| println!("Selected file {index}"))
/// # }
/// ```
#[must_use]
pub struct Column<T> {
    pub(super) heading: String,
    pub(super) build_cell: BuildCell<T>,
    pub(super) compare: Option<Compare<T>>,
    width: i32,
    grow: bool,
    align_end: bool,
}

impl<T: 'static> Column<T> {
    /// The width a column starts with in grid units, unless it is given [another](Self::width).
    pub const DEFAULT_WIDTH: i32 = 24;

    /// A column with `heading` above cells whose content `build_cell` makes of each item (a widget's handle or a node),
    /// for content that isn't only text, such as an icon and a name. Like a list's rows, a cell only shows its item:
    /// the function may be called for an item at any time (see [`ListView`], long lists).
    ///
    /// The content should fit whatever width the user gives the column: labels in it should
    /// [end in an ellipsis](LabelBuilder::ellipsize). It is clipped to the cell.
    pub fn new<N: Into<NodeId>>(heading: &str, build_cell: impl Fn(&mut Gui, &T) -> N + 'static) -> Self {
        Column {
            heading: heading.to_string(),
            build_cell: Rc::new(move |gui, item| build_cell(gui, item).into()),
            compare: None,
            width: Self::DEFAULT_WIDTH,
            grow: false,
            align_end: false,
        }
    }
    /// A column with `heading` above cells that show the text `text` makes of each item, on one line, which ends in an
    /// ellipsis where it doesn't fit, with the whole text in a tooltip.
    pub fn text(heading: &str, text: impl Fn(&T) -> String + 'static) -> Self {
        Self::new(heading, move |gui, item| {
            Label::builder(&text(item)).ellipsize().build(gui)
        })
    }
    /// Sets the width the column starts with, in grid units. It is never narrower than its heading. The default is
    /// [`DEFAULT_WIDTH`](Self::DEFAULT_WIDTH).
    ///
    /// # Panics
    ///
    /// Panics if it isn't positive.
    pub fn width(mut self, width: i32) -> Self {
        assert!(width > 0, "a column must be wider than {width} grid units");
        self.width = width;
        self
    }
    /// Gives this column the width the others leave, so that the columns fill the table. It is the main one, such as a
    /// file's name: it is never narrower than its [width](Self::width), or than the user made it, unless the whole table
    /// is. When there isn't room for every column, the others are made narrower, as far as their headings, and then
    /// left out from the last, until there is room again. So put the columns in the order they matter in. One column
    /// grows: the first, unless another is told to.
    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }
    /// Places the heading and the cells' content at the end of the column, for numbers, whose digits then line up.
    pub fn align_end(mut self) -> Self {
        self.align_end = true;
        self
    }
    /// Lets the user sort the items by this column, by clicking its heading. `compare` gives their ascending order;
    /// items that are equal keep the order they were in.
    pub fn sort_by(mut self, compare: impl Fn(&T, &T) -> Ordering + 'static) -> Self {
        self.compare = Some(Rc::new(compare));
        self
    }
}

/// Which way a table's items are sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SortDirection {
    /// The least first: A to Z, the smallest, the oldest.
    Ascending,
    /// The greatest first: Z to A, the largest, the newest.
    Descending,
}

/// How the items of a [`ListView`] with [columns](ListViewBuilder::columns) are sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sort {
    /// The index of the column they are sorted by.
    pub column: usize,
    /// Which way.
    pub direction: SortDirection,
}

impl Sort {
    /// By the column at index `column`, the least first.
    pub fn ascending(column: usize) -> Self {
        Sort {
            column,
            direction: SortDirection::Ascending,
        }
    }
    /// By the column at index `column`, the greatest first.
    pub fn descending(column: usize) -> Self {
        Sort {
            column,
            direction: SortDirection::Descending,
        }
    }
    /// What clicking the heading of `column` changes the sort to: the other direction if it was sorted by, or
    /// ascending.
    pub(super) fn after_click(sort: Option<Sort>, column: usize) -> Self {
        match sort {
            Some(sort) if sort == Sort::ascending(column) => Sort::descending(column),
            _ => Sort::ascending(column),
        }
    }
}

/// Something the header tells the list view.
#[derive(Clone, Copy, Debug)]
pub(super) enum HeaderEvent {
    /// The heading of a sortable column was activated.
    Sort(usize),
    /// The keyboard moved to the heading of a column.
    Focus(usize),
    /// The widths changed, so the header and the rows are laid out again.
    Resize,
    /// The user finished changing the widths.
    Resized,
}

/// A column without its item type, as the header and the rows share it.
struct ColumnState {
    heading: TextLayout,
    align_end: bool,
    sortable: bool,
    /// The width it starts with, in grid units.
    start_width: i32,
    /// The width it was given since, in logical pixels.
    width: Option<i32>,
    /// The width of its heading, in physical pixels, since the header was last measured. Columns that are shown aren't
    /// narrower.
    min: i32,
}

/// The columns of a table, shared by the list view, the header and the rows, which are all laid out in the same widths.
pub(super) struct TableState {
    columns: Vec<ColumnState>,
    /// The column that takes the width the others leave.
    growing: usize,
    pub sort: Option<Sort>,
    /// The heading the keyboard is at.
    current: usize,
    /// The widths at the last layout, in physical pixels.
    laid_out: Vec<i32>,
}

/// A table's columns, shared by its parts.
pub(super) type SharedTable = Rc<RefCell<TableState>>;

impl TableState {
    /// The shared state of `columns`.
    ///
    /// # Panics
    ///
    /// Panics if there are none, or more than one is told to grow.
    pub fn new<T>(columns: &[Column<T>]) -> SharedTable {
        assert!(!columns.is_empty(), "a table needs a column");
        let mut growing = (columns.iter().enumerate()).filter_map(|(index, column)| column.grow.then_some(index));
        let first = growing.next().unwrap_or(0);
        assert!(growing.next().is_none(), "only one column of a table can grow");
        let columns = columns
            .iter()
            .map(|column| {
                let mut heading = TextLayout::new(&column.heading);
                heading.set_overflow(TextOverflow::Ellipsis);
                ColumnState {
                    heading,
                    align_end: column.align_end,
                    sortable: column.compare.is_some(),
                    start_width: column.width,
                    width: None,
                    min: 0,
                }
            })
            .collect();
        Rc::new(RefCell::new(TableState {
            columns,
            growing: first,
            sort: None,
            current: 0,
            laid_out: Vec::new(),
        }))
    }
    /// The widths the columns would have with room for them, in logical pixels.
    pub fn wanted_widths(&self, theme: &Theme) -> Vec<i32> {
        (self.columns.iter())
            .map(|column| column.width.unwrap_or(column.start_width * theme.grid()))
            .collect()
    }
    /// Sets the widths the columns would have with room for them, in logical pixels. Columns without one keep theirs.
    pub fn set_widths(&mut self, widths: impl IntoIterator<Item = i32>) {
        for (column, width) in self.columns.iter_mut().zip(widths) {
            column.width = Some(width.max(0));
        }
    }
    /// The widths of the columns in a table `space` wide (see [`fit`]), in physical pixels.
    pub fn widths(&self, space: Limit, theme: &Theme, scale: ScaleFactor) -> Vec<i32> {
        let mins: Vec<i32> = self.columns.iter().map(|column| column.min).collect();
        let wanted: Vec<i32> = (self.wanted_widths(theme).iter().zip(&mins))
            .map(|(width, min)| width.to_physical(scale).max(*min))
            .collect();
        match space {
            Limit::Max(space) => fit(wanted, &mins, self.growing, space),
            Limit::Unbounded => wanted,
        }
    }
    /// Whether there is room for the column at `index`.
    fn is_shown(&self, index: usize) -> bool {
        self.laid_out.get(index).is_none_or(|width| *width > 0)
    }
    /// The nearest column after the one at `index` that there is room for, or before it.
    fn neighbor(&self, index: usize, after: bool) -> Option<usize> {
        if after {
            (index + 1..self.columns.len()).find(|index| self.is_shown(*index))
        } else {
            (0..index).rev().find(|index| self.is_shown(*index))
        }
    }
    /// The heading that Tab goes to: the one the keyboard was at, or the nearest one shown.
    fn tab_stop(&self) -> usize {
        let current = self.current;
        (Some(current).filter(|index| self.is_shown(*index)))
            .or_else(|| self.neighbor(current, false))
            .or_else(|| self.neighbor(current, true))
            .unwrap_or(current)
    }
    /// Moves the keyboard to the heading of the column at `index`, which is then the header's stop for Tab.
    pub fn set_current(&mut self, index: usize) {
        self.current = index;
    }
    /// Measures the headings, for the least width of each column.
    fn measure_headings(&mut self, theme: &Theme, scale: ScaleFactor) {
        let font = crate::theme::font(theme, FontRole::BODY);
        let padding = side_metric(theme, MetricRole::LIST_ROW_PADDING, scale);
        let arrow = arrow_size(theme, scale);
        for column in &mut self.columns {
            let text = column.heading.layout(theme.font_system(), font, scale, None);
            column.min = text.width + padding.horizontal() + if column.sortable { arrow } else { 0 };
        }
    }
    /// Moves the divider after the column at index `divider` by `delta` physical pixels from where it is with `from`,
    /// the widths that were laid out and those that were wanted then. The columns beside it exchange width.
    fn move_divider(&mut self, divider: usize, delta: i32, from: &Widths, scale: ScaleFactor) {
        let mins: Vec<i32> = self.columns.iter().map(|column| column.min).collect();
        let widths = exchange(&from.laid_out, &mins, divider, delta);
        if widths == from.laid_out {
            for (column, width) in self.columns.iter_mut().zip(&from.given) {
                column.width = *width;
            }
            return;
        }
        for (index, column) in self.columns.iter_mut().enumerate() {
            // One that is left out comes back as wide as it was.
            if widths[index] == 0 {
                continue;
            }
            let width = (widths[index] as f32 / scale.get()).round() as i32;
            // The growing column is wider than it has to be, and still keeps no more than it wanted when the table gets
            // narrower.
            column.width = Some(if index == self.growing {
                width.min(from.wanted[index])
            } else {
                width
            });
        }
    }
    /// The widths now, to move a divider from.
    fn current_widths(&self, theme: &Theme) -> Widths {
        Widths {
            laid_out: self.laid_out.clone(),
            wanted: self.wanted_widths(theme),
            given: self.columns.iter().map(|column| column.width).collect(),
        }
    }
}

/// The widths of columns when a divider starts to move.
struct Widths {
    /// In physical pixels.
    laid_out: Vec<i32>,
    /// In logical pixels.
    wanted: Vec<i32>,
    given: Vec<Option<i32>>,
}

/// The widths of columns that want `wanted` in `space`. The one at `growing` takes what is left over, and keeps the
/// width it wants if they don't fit. Then the widest of the others are made narrower, down to `mins`, and if that isn't
/// enough, the last of them are left out, with no width. Alone, the growing column is as wide as there is space.
fn fit(wanted: Vec<i32>, mins: &[i32], growing: usize, space: i32) -> Vec<i32> {
    let space = space.max(0);
    let mut others: Vec<usize> = (0..wanted.len()).filter(|index| *index != growing).collect();
    // What the growing column leaves.
    let left = space - wanted[growing];
    while !others.is_empty() && others.iter().map(|index| mins[*index]).sum::<i32>() > left {
        others.pop();
    }
    // The widest that the others can be so that they fit.
    let limited = |index: &usize, limit: i32| wanted[*index].min(limit).max(mins[*index]);
    let sum = |limit: i32| others.iter().map(|index| limited(index, limit)).sum::<i32>();
    let (mut low, mut high) = (0, space);
    while low < high {
        let middle = (low + high + 1) / 2;
        if sum(middle) <= left {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    let mut widths = vec![0; wanted.len()];
    for index in &others {
        widths[*index] = limited(index, low);
    }
    let mut left = left - sum(low);
    for index in &others {
        if left > 0 && widths[*index] == low && wanted[*index] > low {
            widths[*index] += 1;
            left -= 1;
        }
    }
    widths[growing] = space - widths.iter().sum::<i32>();
    widths
}

/// The widths of columns after the divider after the one at `divider` moves by `delta`: the columns on the side it
/// moves to give up width, the nearest first, each down to its least width, to the one on the other side. Columns that
/// are left out, with no width, take no part.
fn exchange(widths: &[i32], mins: &[i32], divider: usize, delta: i32) -> Vec<i32> {
    let mut widths = widths.to_vec();
    let shown = |range: Range<usize>| range.filter(|index| widths[*index] > 0).collect::<Vec<_>>();
    let (before, after) = (shown(0..divider + 1), shown(divider + 1..widths.len()));
    let (Some(last), Some(first)) = (before.last().copied(), after.first().copied()) else {
        return widths;
    };
    let (taker, givers) = if delta > 0 {
        (last, after)
    } else {
        (first, before.into_iter().rev().collect())
    };
    let mut left = delta.abs();
    for giver in givers {
        let given = left.min((widths[giver] - mins[giver]).max(0));
        widths[giver] -= given;
        widths[taker] += given;
        left -= given;
    }
    widths
}

/// A metric's sides in physical pixels, or nothing if the theme lacks it.
fn side_metric(theme: &Theme, role: MetricRole, scale: ScaleFactor) -> PhysicalSideOffsets {
    let [top, right, bottom, left] = (theme.metric_sides(role))
        .map(|metric| metric.sides.map(|side| (side.round() as i32).to_physical(scale)))
        .unwrap_or_default();
    PhysicalSideOffsets::new(top, right, bottom, left)
}

/// The size of the square that a heading's sort arrow is drawn in the middle of.
fn arrow_size(theme: &Theme, scale: ScaleFactor) -> i32 {
    (theme.metric(MetricRole::ICON_SIZE).unwrap_or(0.0).round() as i32).to_physical(scale)
}

/// Builds the header of `table`, which tells the list view what happens in it with `notify`, and returns it and its
/// headings.
pub(super) fn build_header(gui: &mut Gui, table: &SharedTable, notify: &EventFn<HeaderEvent>) -> (NodeId, Vec<NodeId>) {
    let names: Vec<String> = (table.borrow().columns.iter())
        .map(|column| column.heading.text().to_string())
        .collect();
    let headings: Vec<NodeId> = (names.iter().enumerate())
        .map(|(index, name)| {
            NodeBuilder::new()
                .metric_style(MetricStyle {
                    min_height: Some(MetricRole::CONTROL_HEIGHT),
                    padding: Some(MetricRole::LIST_ROW_PADDING),
                    ..Default::default()
                })
                .name(name)
                .build_widget(
                    gui,
                    Heading {
                        index,
                        table: table.clone(),
                        notify: notify.clone(),
                        state: ButtonState::Normal,
                        over_divider: false,
                        drag: None,
                    },
                )
                .into()
        })
        .collect();
    let header = NodeBuilder::new()
        .modify_style(|style| style.layout = Layout::Grid(Columns::Custom))
        .children(headings.iter().copied())
        .build_widget(gui, Header { table: table.clone() });
    (header.into(), headings)
}

/// The row of headings above a table's rows.
struct Header {
    table: SharedTable,
}

impl Widget for Header {
    fn column_widths(&mut self, width: Limit, context: &mut LayoutContext) -> Vec<i32> {
        let mut table = self.table.borrow_mut();
        // The header is measured before the rows, which are no narrower than the headings either.
        table.measure_headings(context.theme(), context.scale());
        table.widths(width, context.theme(), context.scale())
    }
    fn layout(&mut self, area: &Area, context: &mut LayoutContext) {
        let mut table = self.table.borrow_mut();
        table.laid_out = table.widths(Limit::Max(area.content_rect.width()), context.theme(), context.scale());
    }
    fn theme_changed(&mut self, _theme: &Theme) {
        for column in &mut self.table.borrow_mut().columns {
            column.heading.invalidate();
        }
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(accessibility::accesskit::Role::Row);
    }
}

/// A divider being dragged.
struct DividerDrag {
    /// The index of the column before it.
    divider: usize,
    /// Where the pointer was pressed, and the widths then.
    start: i32,
    from: Widths,
    moved: bool,
}

/// The heading of a column: a button that sorts by it, if it can be sorted by, and the dividers at its sides, which
/// resize the columns beside them. The header is one stop for Tab, at the heading the keyboard was at last.
struct Heading {
    index: usize,
    table: SharedTable,
    notify: EventFn<HeaderEvent>,
    state: ButtonState,
    /// Whether the pointer is where a divider can be grabbed.
    over_divider: bool,
    drag: Option<DividerDrag>,
}

impl Heading {
    /// How far the keyboard moves a divider, in logical pixels.
    const KEY_STEP: i32 = Splitter::KEY_STEP;

    /// The divider that can be grabbed at `pointer`, over the heading in `area`, as the index of the column before it.
    fn divider_at(&self, pointer: PhysicalPoint, area: &Area, theme: &Theme) -> Option<usize> {
        let rect = area.border_rect();
        let grab = theme.metric(MetricRole::SPLITTER_GRAB).unwrap_or(0.0).round() as i32;
        let grab = grab.to_physical(area.scale);
        let table = self.table.borrow();
        let before = table.neighbor(self.index, false);
        if table.neighbor(self.index, true).is_some() && pointer.x >= rect.max_x() - grab {
            Some(self.index)
        } else {
            before.filter(|_| pointer.x < rect.min_x() + grab)
        }
    }
    fn set_state(&mut self, state: ButtonState, context: &mut InputContext) {
        if self.state != state {
            self.state = state;
            context.request_redraw();
        }
    }
    /// The rectangle the heading is drawn in, over the edge it shares with the one before it, and over the top of the
    /// frame around the header.
    fn drawn_rect(area: &Area, theme: &Theme) -> PhysicalRect {
        let overlap = side_metric(theme, MetricRole::SEGMENT_OVERLAP, area.scale);
        let offsets = PhysicalSideOffsets::new(overlap.top, 0, 0, overlap.right);
        area.border_rect().outer_rect(offsets)
    }
    /// Handles a key pressed while the heading has the focus, that moves to another heading or resizes columns.
    fn key(&self, key: &KeyInput, context: &mut InputContext) -> bool {
        let resize = key.modifiers
            == Modifiers {
                shift: true,
                ..Modifiers::NONE
            };
        let step = match key.key {
            _ if !key.pressed || !(resize || key.modifiers == Modifiers::NONE) => return false,
            Key::ArrowLeft => -1,
            Key::ArrowRight => 1,
            _ => return false,
        };
        let (before, after) = {
            let table = self.table.borrow();
            (table.neighbor(self.index, false), table.neighbor(self.index, true))
        };
        if !resize {
            if let Some(index) = if step > 0 { after } else { before } {
                context.queue(&self.notify, HeaderEvent::Focus(index));
            }
            return true;
        }
        // The last column has no divider after it, so the keys move the one before it.
        if let Some(divider) = after.map(|_| self.index).or(before) {
            let scale = context.area().scale;
            let delta = step * Self::KEY_STEP.to_physical(scale);
            let mut table = self.table.borrow_mut();
            let from = table.current_widths(context.theme());
            table.move_divider(divider, delta, &from, scale);
            drop(table);
            context.queue(&self.notify, HeaderEvent::Resize);
            context.queue(&self.notify, HeaderEvent::Resized);
        }
        true
    }
}

impl Widget for Heading {
    fn measure(&mut self, available_space: PhysicalSizeLimit, _context: &mut LayoutContext) -> PhysicalSize {
        let mut table = self.table.borrow_mut();
        table.columns[self.index]
            .heading
            .break_lines(available_space.width.bound())
    }
    fn layout(&mut self, area: &Area, _context: &mut LayoutContext) {
        let mut table = self.table.borrow_mut();
        let column = &mut table.columns[self.index];
        column.heading.break_lines(Some(area.content_rect.width()));
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let area = context.area();
        if input.focused
            && let Some(key) = input.event.key()
            && self.key(key, context)
        {
            return InputAction::Block;
        }
        if let Some(drag) = &mut self.drag
            && input.captured
        {
            if input.event.is_primary_up() {
                let moved = drag.moved;
                self.drag = None;
                if moved {
                    context.queue(&self.notify, HeaderEvent::Resized);
                }
            } else if matches!(input.event, InputKind::PointerMove) {
                drag.moved = true;
                let delta = input.pointer.x - drag.start;
                (self.table.borrow_mut()).move_divider(drag.divider, delta, &drag.from, area.scale);
                context.queue(&self.notify, HeaderEvent::Resize);
            }
            return InputAction::Block;
        }
        let over = input.event.is_pointer() && input.pointer_over(area.border_rect());
        let divider = (over && !input.captured)
            .then(|| self.divider_at(input.pointer, area, context.theme()))
            .flatten();
        if input.event.is_pointer() {
            self.over_divider = divider.is_some();
        }
        if over && input.event.is_primary_down() {
            // The heading pressed takes the focus.
            self.table.borrow_mut().current = self.index;
        }
        if let Some(divider) = divider {
            // Not a press of the heading.
            self.set_state(ButtonState::Normal, context);
            if input.event.is_primary_down() {
                self.drag = Some(DividerDrag {
                    divider,
                    start: input.pointer.x,
                    from: self.table.borrow().current_widths(context.theme()),
                    moved: false,
                });
            }
            return InputAction::Block;
        }
        if !self.table.borrow().columns[self.index].sortable {
            return if over { InputAction::Block } else { InputAction::Pass };
        }
        let result = self.state.handle_input(input, area.border_rect());
        if result.changed {
            context.request_redraw();
        }
        if result.clicked {
            context.queue(&self.notify, HeaderEvent::Sort(self.index));
        }
        result.action
    }
    fn draw(&mut self, context: &mut DrawContext) {
        let area = context.area();
        let scale = context.scale();
        let table = self.table.borrow();
        let column = &table.columns[self.index];
        let rect = Self::drawn_rect(area, context.theme());
        let foreground = if column.sortable {
            let state = VisualState::new(self.state.into(), false);
            let joined = Sides {
                top: true,
                right: true,
                bottom: true,
                left: true,
            };
            context.draw_visual_joined(VisualRole::BUTTON_HEADING, state, rect, joined)
        } else {
            // Not a button, so only lines between it and what is beside it.
            let color = context.color(ColorRole::SEPARATOR);
            let width = side_metric(context.theme(), MetricRole::SEPARATOR_WIDTH, scale).top;
            let cell = area.border_rect();
            let below = PhysicalRect::new(
                PhysicalPoint::new(cell.min_x(), cell.max_y() - width),
                PhysicalSize::new(cell.width(), width),
            );
            let after = PhysicalRect::new(
                PhysicalPoint::new(cell.max_x() - width, cell.min_y()),
                PhysicalSize::new(width, cell.height()),
            );
            let last = table.neighbor(self.index, true).is_none();
            for line in [Some(below), (!last).then_some(after)].into_iter().flatten() {
                context.renderer().draw_theme_quad(render::Quad {
                    rect: line.to_box2d(),
                    uv: GuiRenderer::UV_WHITE,
                    color,
                });
            }
            context.foreground()
        };
        // The arrow is beside the text, on the side away from the column's edge, so that the text stays in line with
        // the cells.
        let content = area.content_rect;
        let text = column.heading.size();
        let x = if column.align_end {
            (content.max_x() - text.width).max(content.min_x())
        } else {
            content.min_x()
        };
        let y = content.min_y() + (content.height() - text.height) / 2;
        context
            .renderer()
            .draw_text(&column.heading, PhysicalPoint::new(x, y), foreground);
        if let Some(sort) = table.sort.filter(|sort| sort.column == self.index) {
            let role = match sort.direction {
                SortDirection::Ascending => VisualRole::ARROW_UP_SORT,
                SortDirection::Descending => VisualRole::ARROW_DOWN_SORT,
            };
            let size = arrow_size(context.theme(), scale);
            let x = if column.align_end { x - size } else { x + text.width };
            let rect = PhysicalRect::new(
                PhysicalPoint::new(x, content.min_y()),
                PhysicalSize::new(size, content.height()),
            );
            context.draw_visual(role, VisualState::default(), rect);
        }
    }
    fn focusable(&self) -> bool {
        self.table.borrow().tab_stop() == self.index
    }
    fn focus_changed(&mut self, focused: bool, _context: &mut FocusContext) {
        // It may be in place of one that was left out.
        if focused {
            self.table.borrow_mut().current = self.index;
        }
    }
    fn focus_role(&self) -> VisualRole {
        VisualRole::FOCUS_SQUARE
    }
    fn cursor(&self, _pointer: PhysicalPoint, _area: &Area) -> CursorIcon {
        if self.over_divider || self.drag.is_some() {
            CursorIcon::ResizeHorizontal
        } else {
            CursorIcon::Default
        }
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        use accessibility::accesskit::{self, Action, Role};
        let table = self.table.borrow();
        node.set_role(Role::ColumnHeader);
        node.set_column_index(self.index);
        if table.columns[self.index].sortable {
            node.add_action(Action::Click);
        }
        if let Some(sort) = table.sort.filter(|sort| sort.column == self.index) {
            // Not every platform's API is told the direction, so the description says it too.
            let (direction, description) = match sort.direction {
                SortDirection::Ascending => (accesskit::SortDirection::Ascending, "Sorted ascending"),
                SortDirection::Descending => (accesskit::SortDirection::Descending, "Sorted descending"),
            };
            node.set_sort_direction(direction);
            node.set_description(description);
        }
    }
    fn accessibility_action(
        &mut self,
        request: &accessibility::accesskit::ActionRequest,
        context: &mut InputContext,
    ) -> bool {
        let sortable = self.table.borrow().columns[self.index].sortable;
        if request.action != accessibility::accesskit::Action::Click || !sortable {
            return false;
        }
        context.queue(&self.notify, HeaderEvent::Sort(self.index));
        true
    }
}

/// Builds the cells of `item`, for a row laid out in the columns' widths.
pub(super) fn build_cells<T>(gui: &mut Gui, columns: &[Column<T>], item: &T) -> Vec<NodeId> {
    (columns.iter().enumerate())
        .map(|(index, column)| {
            let content = (column.build_cell)(gui, item);
            NodeBuilder::new()
                .modify_style(|style| {
                    style.cross_align = Align::Center;
                    if column.align_end {
                        style.main_align = Align::End;
                    }
                })
                .metric_style(MetricStyle {
                    min_height: Some(MetricRole::CONTROL_HEIGHT),
                    padding: Some(MetricRole::LIST_ROW_PADDING),
                    ..Default::default()
                })
                .child(content)
                .build_widget(gui, Cell { column: index })
                .into()
        })
        .collect()
}

/// A cell of a table, around its content.
struct Cell {
    column: usize,
}

impl Widget for Cell {
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(accessibility::accesskit::Role::GridCell);
        node.set_column_index(self.column);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_fit_the_space() {
        let mins = [20, 30, 10];
        let fit = |space| fit(vec![100, 50, 40], &mins, 0, space);
        // The growing column takes what is left over.
        assert_eq!(fit(300), [210, 50, 40]);
        // It keeps its width, and the widest of the others give way first, none below its least width.
        assert_eq!(fit(185), [100, 45, 40]);
        assert_eq!(fit(170), [100, 35, 35]);
        assert_eq!(fit(140), [100, 30, 10]);
        // Then the last are left out, and what they leave goes to those that are shown.
        assert_eq!(fit(139), [100, 39, 0]);
        assert_eq!(fit(129), [129, 0, 0]);
        assert_eq!(fit(55), [55, 0, 0]);
        assert_eq!(fit(0), [0, 0, 0]);
    }

    #[test]
    fn a_divider_exchanges_width() {
        let mins = [20, 30, 10];
        let exchange = |divider, delta| exchange(&[100, 50, 40], &mins, divider, delta);
        assert_eq!(exchange(0, 15), [115, 35, 40]);
        // When the next column is as narrow as it gets, the one after it gives way, until none can.
        assert_eq!(exchange(0, 40), [140, 30, 20]);
        assert_eq!(exchange(0, 500), [150, 30, 10]);
        assert_eq!(exchange(1, -30), [90, 30, 70]);
        // A column that is left out takes no part.
        assert_eq!(super::exchange(&[100, 0, 40], &mins, 0, -10), [90, 0, 50]);
    }
}
