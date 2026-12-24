//! The nodes that show blocks, and how they follow the text as it changes.
//!
//! A text is often shown while it is written, so a change is shown in the nodes there are wherever they can show it:
//! what the user selected, the link that has the focus and where a long line is scrolled to stay as they are, and only
//! what changed is measured again.

use frit::{accessibility::accesskit, *};

use crate::{
    Markdown,
    parse::{Block, Item, List, Spans, Table},
};

/// What each link of a text does.
#[derive(Clone)]
pub(crate) struct Links {
    pub markdown: WidgetId<Markdown>,
    /// The app's handler.
    pub open: EventFn<String, Markdown>,
}

impl Links {
    fn build(&self, gui: &mut Gui, paragraph: ParagraphBuilder<String>) -> WidgetId<Paragraph<String>> {
        let Links { markdown, open } = self.clone();
        paragraph.build(gui, move |mut context, address| {
            context.executor().queue_from(markdown, &open, address);
        })
    }
}

/// The least width that a table's columns are made narrower to, in grid units, with the padding of their cells: about
/// 13 letters, so that few words are broken.
const MIN_COLUMN_WIDTH: i32 = 32;

/// What a node of a text is to assistive technology. It draws nothing itself.
struct Part(Role);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// Nothing of its own: a block around a scroll area, whose frame would share a line with the one of a block beside
    /// it.
    Block,
    Code,
    Quote,
    List,
    /// An item, and whether it is done if it stands for a task.
    Item(Option<bool>),
    /// The mark beside an item, and whether it says something, as a number does.
    Marker(bool),
    Table {
        rows: usize,
        columns: usize,
    },
    Cell {
        row: usize,
        column: usize,
    },
}

impl Widget for Part {
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn accessibility(&self, node: &mut accesskit::Node, _context: &mut accessibility::AccessibilityContext) {
        match self.0 {
            Role::Block => {}
            Role::Code => node.set_role(accesskit::Role::Code),
            Role::Quote => node.set_role(accesskit::Role::Blockquote),
            Role::List => node.set_role(accesskit::Role::List),
            Role::Item(done) => {
                node.set_role(accesskit::Role::ListItem);
                if let Some(done) = done {
                    node.set_toggled(done.into());
                }
            }
            Role::Marker(true) => node.set_role(accesskit::Role::ListMarker),
            Role::Marker(false) => node.set_hidden(),
            Role::Table { rows, columns } => {
                node.set_role(accesskit::Role::Table);
                node.set_row_count(rows);
                node.set_column_count(columns);
            }
            Role::Cell { row, column } => {
                node.set_role(match row {
                    0 => accesskit::Role::ColumnHeader,
                    _ => accesskit::Role::Cell,
                });
                node.set_row_index(row);
                node.set_column_index(column);
            }
        }
    }
}

fn set_role(gui: &mut Gui, part: WidgetId<Part>, role: Role) {
    if gui.get_widget(part).is_some_and(|part| part.0 != role)
        && let Some(part) = gui.get_widget_mut(part)
    {
        part.0 = role;
    }
}

/// A builder for a part that holds blocks one below the other, `spaced` or not.
fn column(spaced: bool) -> NodeBuilder {
    NodeBuilder::new()
        .modify_style(|style| style.direction = Direction::Column)
        .metric_style(spacing(spaced))
}
fn spacing(spaced: bool) -> MetricStyle {
    match spaced {
        true => MetricStyle::new().gap(MetricRole::SPACING_RELATED),
        false => MetricStyle::new(),
    }
}

/// Blocks one below the other, which are all the children of a node.
#[derive(Default)]
pub(crate) struct Blocks(Vec<Shown>);

impl Blocks {
    /// The headings, in the order of the text.
    pub fn headings(&self) -> Vec<WidgetId<Paragraph<String>>> {
        let mut headings = Vec::new();
        self.add_headings(&mut headings);
        headings
    }
    /// Adds the headings to `headings`. Blocks aren't deep enough inside each other for calling itself to be a problem.
    fn add_headings(&self, headings: &mut Vec<WidgetId<Paragraph<String>>>) {
        for shown in &self.0 {
            match &shown.parts {
                Parts::Text(text) if matches!(shown.block, Block::Heading(..)) => headings.push(*text),
                Parts::Blocks(blocks) => blocks.add_headings(headings),
                Parts::Items(items) => items.iter().for_each(|item| item.blocks.add_headings(headings)),
                _ => {}
            }
        }
    }
    /// Shows `blocks` in `node` instead of those it shows.
    pub fn update(&mut self, gui: &mut Gui, node: NodeId, blocks: Vec<Block>, links: &Links) {
        // The blocks before and after a change stay as they are. Those between are matched by their place.
        let same = |(shown, block): &(&Shown, &Block)| shown.block == **block;
        let start = self.0.iter().zip(&blocks).take_while(same).count();
        let after = self.0[start..].iter().rev().zip(blocks[start..].iter().rev());
        let after = after.take_while(same).count();
        let end = self.0.len() - after;
        let new_end = blocks.len() - after;

        for shown in self.0.drain(new_end.min(end)..end) {
            gui.delete(shown.node);
        }
        let end = end.min(new_end);
        for (index, block) in blocks.into_iter().enumerate().take(new_end).skip(start) {
            if index < end {
                let shown = &mut self.0[index];
                let Some(block) = shown.update(gui, block, links) else {
                    continue;
                };
                gui.delete(shown.node);
                *shown = Shown::new(gui, block, links);
            } else {
                self.0.insert(index, Shown::new(gui, block, links));
            }
            gui.insert_child(node, index, self.0[index].node);
        }
    }
}

/// A block and what shows it.
struct Shown {
    block: Block,
    node: NodeId,
    parts: Parts,
}

/// What of a block's nodes changes with it.
enum Parts {
    Text(WidgetId<Paragraph<String>>),
    Blocks(Blocks),
    Items(Vec<ShownItem>),
    /// The grid of a table, inside its scroll area, and the text of each cell, by row.
    Table(NodeId, Vec<Vec<WidgetId<Paragraph<String>>>>),
    None,
}

impl Shown {
    fn new(gui: &mut Gui, block: Block, links: &Links) -> Self {
        let (node, parts) = match &block {
            Block::Paragraph(spans) => {
                let text = links.build(gui, Paragraph::builder(spans.clone()));
                (text.into(), Parts::Text(text))
            }
            Block::Heading(level, spans) => {
                let text = links.build(gui, Paragraph::builder(spans.clone()).heading(*level));
                (text.into(), Parts::Text(text))
            }
            Block::Code(code) => {
                let text = Paragraph::builder([code.as_str().into()]).font(FontRole::CODE);
                let text = links.build(gui, text);
                // Lines of code aren't wrapped, so a long one scrolls.
                let view = ScrollArea::builder().horizontal_scroll().child(text).build(gui);
                let code = column(false).child(view).build_widget(gui, Part(Role::Code));
                (code.into(), Parts::Text(text))
            }
            Block::Quote(blocks) => {
                let content = column(true).grow().build(gui);
                let line = Separator::builder().build(gui);
                let quote = NodeBuilder::new()
                    .modify_style(|style| style.direction = Direction::Row)
                    .metric_style(spacing(true))
                    .child(line)
                    .child(content)
                    .build_widget(gui, Part(Role::Quote));
                let mut shown = Blocks::default();
                shown.update(gui, content, blocks.clone(), links);
                (quote.into(), Parts::Blocks(shown))
            }
            Block::List(list) => {
                let node = NodeBuilder::new()
                    .modify_style(|style| {
                        style.layout = Layout::Grid(Columns::Fixed(2));
                        style.direction = Direction::Row;
                    })
                    .metric_style(spacing(list.spaced))
                    .build_widget(gui, Part(Role::List));
                let mut items = Vec::new();
                update_items(gui, node.into(), &mut items, list, links);
                (node.into(), Parts::Items(items))
            }
            Block::Table(table) => {
                let columns = table.columns.len();
                let grid = NodeBuilder::new()
                    .modify_style(|style| {
                        style.layout = Layout::Grid(Columns::Fitted {
                            columns,
                            min_width: MIN_COLUMN_WIDTH,
                        });
                        style.direction = Direction::Row;
                    })
                    .build_widget(gui, Part(Role::Table { rows: 0, columns }));
                let mut cells = Vec::new();
                update_cells(gui, grid.into(), &mut cells, table, links);
                // The frame, as wide as the table. One with too many columns for the space there is scrolls.
                let view = ScrollArea::builder()
                    .horizontal_scroll()
                    .prefer_wrapping()
                    .unpadded()
                    .child(grid)
                    .build(gui);
                let block = column(false)
                    .align_self(Align::Start)
                    .child(view)
                    .build_widget(gui, Part(Role::Block));
                (block.into(), Parts::Table(grid.into(), cells))
            }
            Block::Rule => (Separator::builder().build(gui).into(), Parts::None),
        };
        Shown { block, node, parts }
    }
    /// Shows `block` instead, or returns it if it takes other nodes.
    fn update(&mut self, gui: &mut Gui, block: Block, links: &Links) -> Option<Block> {
        match (&mut self.parts, &self.block, &block) {
            (Parts::Text(text), Block::Paragraph(_), Block::Paragraph(spans)) => text.set_spans(gui, spans.clone()),
            (Parts::Text(text), Block::Heading(old, _), Block::Heading(level, spans)) if old == level => {
                text.set_spans(gui, spans.clone());
            }
            (Parts::Text(text), Block::Code(_), Block::Code(code)) => text.set_spans(gui, [code.as_str().into()]),
            (Parts::Blocks(shown), Block::Quote(_), Block::Quote(blocks)) => {
                if let Some(&content) = gui.children(self.node).last() {
                    shown.update(gui, content, blocks.clone(), links);
                }
            }
            (Parts::Items(items), Block::List(old), Block::List(list)) => {
                if old.spaced != list.spaced {
                    gui.set_metric_style(self.node, spacing(list.spaced));
                }
                update_items(gui, self.node, items, list, links);
            }
            (Parts::Table(grid, cells), Block::Table(old), Block::Table(table)) if old.columns == table.columns => {
                update_cells(gui, *grid, cells, table, links);
            }
            _ => return Some(block),
        }
        self.block = block;
        None
    }
}

/// What shows an item of a list: two cells of a grid, for the mark and the content.
struct ShownItem {
    marker: WidgetId<Part>,
    label: WidgetId<Label>,
    /// The space between the mark and the content, in a list whose items aren't spaced, and so neither are its
    /// columns.
    space: NodeId,
    content: WidgetId<Part>,
    blocks: Blocks,
}

/// Shows the items of `list` in `node`, which shows `items`.
fn update_items(gui: &mut Gui, node: NodeId, items: &mut Vec<ShownItem>, list: &List, links: &Links) {
    for item in items.drain(list.items.len().min(items.len())..) {
        gui.delete(item.marker);
        gui.delete(item.content);
    }
    for (index, item) in list.items.iter().enumerate() {
        if index == items.len() {
            items.push(ShownItem::new(gui, node));
        }
        items[index].update(gui, item, list, index, links);
    }
}

impl ShownItem {
    fn new(gui: &mut Gui, list: NodeId) -> Self {
        let label = Label::builder("").build(gui);
        let space = NodeBuilder::new().build(gui);
        let marker = NodeBuilder::new()
            .modify_style(|style| {
                style.direction = Direction::Row;
                // Numbers end at the same place, however many digits they have.
                style.main_align = Align::End;
            })
            .metric_style(spacing(true))
            .child(label)
            .child(space)
            .parent(list)
            .build_widget(gui, Part(Role::Marker(false)));
        let content = column(false)
            .grow()
            .parent(list)
            .build_widget(gui, Part(Role::Item(None)));
        ShownItem {
            marker,
            label,
            space,
            content,
            blocks: Blocks::default(),
        }
    }
    /// Shows `item`, which is at `index` in `list`.
    fn update(&mut self, gui: &mut Gui, item: &Item, list: &List, index: usize, links: &Links) {
        let number = list.start.map(|start| start.saturating_add(index as u64));
        let mark = match (item.done, number) {
            (Some(true), _) => "✓".to_string(),
            (Some(false), _) => "□".to_string(),
            (None, Some(number)) => format!("{number}."),
            (None, None) => "•".to_string(),
        };
        self.label.set_text(gui, &mark);
        let is_number = item.done.is_none() && number.is_some();
        set_role(gui, self.marker, Role::Marker(is_number));
        set_role(gui, self.content, Role::Item(item.done));
        let spacing = spacing(list.spaced);
        if gui.metric_style(self.content) != spacing {
            gui.set_metric_style(self.content, spacing);
        }
        gui.set_visibility(
            self.space,
            match list.spaced {
                true => Visibility::Collapsed,
                false => Visibility::Visible,
            },
        );
        self.blocks.update(gui, self.content.into(), item.blocks.clone(), links);
    }
}

/// Shows the text of `table` in `node`, which has `cells` in as many columns, with a line between two rows.
fn update_cells(
    gui: &mut Gui,
    node: NodeId,
    cells: &mut Vec<Vec<WidgetId<Paragraph<String>>>>,
    table: &Table,
    links: &Links,
) {
    let (rows, columns) = (table.rows.len(), table.columns.len());
    if rows < cells.len() {
        // Each row but the first is a row of lines and one of cells.
        let kept = (2 * rows).saturating_sub(1) * columns;
        for child in gui.children(node).to_vec().into_iter().skip(kept) {
            gui.delete(child);
        }
        cells.truncate(rows);
    }
    for (texts, row) in cells.iter().zip(&table.rows) {
        for (text, spans) in texts.iter().zip(row) {
            text.set_spans(gui, spans.clone());
        }
    }
    for (index, row) in table.rows.iter().enumerate().skip(cells.len()) {
        if index > 0 {
            for _ in 0..columns {
                Separator::builder().parent(node).build(gui);
            }
        }
        cells.push(build_row(gui, node, table, index, row, links));
    }
    if let Some(table) = gui.widget_id::<Part>(node) {
        set_role(gui, table, Role::Table { rows, columns });
    }
}

fn build_row(
    gui: &mut Gui,
    node: NodeId,
    table: &Table,
    index: usize,
    row: &[Spans],
    links: &Links,
) -> Vec<WidgetId<Paragraph<String>>> {
    let mut texts = Vec::new();
    for (column, (spans, align)) in row.iter().zip(&table.columns).enumerate() {
        let font = if index == 0 {
            FontRole::SUBHEADING
        } else {
            FontRole::BODY
        };
        let text = Paragraph::builder(spans.clone()).font(font).align(*align);
        let text = links.build(gui, text);
        NodeBuilder::new()
            .modify_style(|style| style.direction = Direction::Column)
            .metric_style(MetricStyle::new().padding(MetricRole::LIST_ROW_PADDING))
            .child(text)
            .parent(node)
            .build_widget(gui, Part(Role::Cell { row: index, column }));
        texts.push(text);
    }
    texts
}
