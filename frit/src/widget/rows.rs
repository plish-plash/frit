//! Which rows of a long list are built, shared by the widgets that show one: rows for the items in view and some
//! around them, with spacers standing for the others (ARCHITECTURE.md, Long lists).
//!
//! It knows items by their index only. The widget gives it a function that builds the row of an item, and tells it
//! when items are inserted, removed or replaced. Rows are arranged in lines: one to a line, or as many cells as fit in
//! a grid.

use std::{
    cell::Cell,
    collections::{BTreeMap, HashMap, VecDeque},
    hash::Hash,
    ops::Range,
    rc::Rc,
};

use crate::*;

/// Builds the row of the item at an index, whose number it keeps in the `Rc`, which changes when the items before it
/// do.
pub(super) type BuildRowAt<'a> = &'a dyn Fn(&mut Gui, usize, Rc<Cell<usize>>) -> NodeId;

/// The fewest items whose rows are built, where there are as many, so that a short list has all of its rows.
const MIN_BUILT: usize = 64;
/// The same for a feed, whose items are usually much taller than a list's rows.
const MIN_BUILT_IN_FEED: usize = 16;

/// Items removed from a list at once, by index: sorted ranges, none touching another.
pub(super) struct Removal {
    ranges: Vec<Range<usize>>,
    /// How many items the ranges before each one hold.
    before: Vec<usize>,
}

impl Removal {
    /// The items at `indices`, in any order. An index given twice is removed once.
    pub fn new(indices: impl IntoIterator<Item = usize>) -> Self {
        let mut indices: Vec<usize> = indices.into_iter().collect();
        indices.sort_unstable();
        let mut ranges: Vec<Range<usize>> = Vec::new();
        for index in indices {
            match ranges.last_mut() {
                Some(last) if index <= last.end => last.end = last.end.max(index + 1),
                _ => ranges.push(index..index + 1),
            }
        }
        let before = (ranges.iter())
            .scan(0, |count, range| {
                let before = *count;
                *count += range.len();
                Some(before)
            })
            .collect();
        Removal { ranges, before }
    }
    /// How many items are removed.
    pub fn len(&self) -> usize {
        self.ranges
            .last()
            .map_or(0, |last| self.before[self.ranges.len() - 1] + last.len())
    }
    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }
    /// The first item removed.
    pub fn first(&self) -> Option<usize> {
        self.ranges.first().map(|range| range.start)
    }
    /// The last item removed.
    pub fn last(&self) -> Option<usize> {
        self.ranges.last().map(|range| range.end - 1)
    }
    /// Whether the item at `index` is removed.
    pub fn contains(&self, index: usize) -> bool {
        let next = self.ranges.partition_point(|range| range.end <= index);
        self.ranges.get(next).is_some_and(|range| range.start <= index)
    }
    /// How many of the items removed were before `position`.
    pub fn before(&self, position: usize) -> usize {
        match self.ranges.partition_point(|range| range.start < position) {
            0 => 0,
            after => {
                let range = &self.ranges[after - 1];
                self.before[after - 1] + position.min(range.end) - range.start
            }
        }
    }
    /// The index of the item at `index` once the others are removed, or if it is removed itself, `Err` with the index
    /// of the item after it that stays (the length, if none does).
    pub fn shift(&self, index: usize) -> Result<usize, usize> {
        let shifted = index - self.before(index);
        if self.contains(index) {
            Err(shifted)
        } else {
            Ok(shifted)
        }
    }
    /// Removes the elements at the indices removed from `items`, and returns them, in order.
    pub fn take<T>(&self, items: &mut Vec<T>) -> Vec<T> {
        let mut kept = Vec::with_capacity(items.len().saturating_sub(self.len()));
        let mut removed = Vec::with_capacity(self.len());
        for (index, item) in std::mem::take(items).into_iter().enumerate() {
            if self.contains(index) {
                removed.push(item)
            } else {
                kept.push(item)
            }
        }
        *items = kept;
        removed
    }
}

impl From<Range<usize>> for Removal {
    fn from(range: Range<usize>) -> Self {
        let ranges = if range.is_empty() { Vec::new() } else { vec![range] };
        Removal {
            before: vec![0; ranges.len()],
            ranges,
        }
    }
}

/// Where the item at `index` is now, by `moved`, which has the new index of each item, or `None` for those that are
/// gone. If it is gone itself, where the one after it is that isn't, or else the last one before it.
pub(super) fn nearest(moved: &[Option<usize>], index: usize) -> Option<usize> {
    let (before, after) = moved.split_at(index.min(moved.len()));
    let after = after.iter().flatten().next();
    after.or_else(|| before.iter().rev().flatten().next()).copied()
}

/// How `new` items follow from the `old` ones, by their keys: the new index of each old item, or `None` for those that
/// are gone, and whether the item at each new index was there and is different now. Of items with the same key, the
/// first is taken to be the first that was there before.
pub(super) fn match_items<T: PartialEq, K: Eq + Hash + ?Sized>(
    old: &[T],
    new: &[T],
    key: impl Fn(&T) -> &K,
) -> (Vec<Option<usize>>, Vec<bool>) {
    let mut places: HashMap<&K, VecDeque<usize>> = HashMap::with_capacity(new.len());
    for (index, item) in new.iter().enumerate() {
        places.entry(key(item)).or_default().push_back(index);
    }
    let mut changed = vec![false; new.len()];
    let moved = (old.iter())
        .map(|old| {
            let index = places.get_mut(key(old))?.pop_front()?;
            changed[index] = *old != new[index];
            Some(index)
        })
        .collect();
    (moved, changed)
}

/// What stays where it is in the view while the content around it changes, or heights that were estimated get known.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Anchor {
    /// The start of the content, where the list was scrolled to.
    Start,
    /// The end of the content, where the list was scrolled to.
    End,
    /// The line of the item at this index, its top this far above the view's.
    Item(usize, i32),
}

/// A built row, and the index of its item, shared with the row's widget.
struct BuiltRow {
    node: NodeId,
    index: Rc<Cell<usize>>,
    /// Its top below the view's and its height, when [`update`] last had nothing left to do.
    placed: Option<(i32, i32)>,
}

/// The rows of a list: which are built, how tall each line is, and where the list is scrolled to.
pub(super) struct Rows {
    len: usize,
    /// The least width of a grid's cells in grid units, or `None` for one item to a line as wide as the list.
    cell_width: Option<i32>,
    /// Whether a list scrolled to its end stays there when items are added, as a log does.
    follows_end: bool,
    /// Whether they are a feed's items: the user reads them rather than selecting them.
    feed: bool,
    /// The fewest items whose rows are built, where there are as many.
    min_built: usize,
    /// How many items are in a line.
    columns: usize,
    /// The height of each line that has been laid out, in physical pixels. It may be from before the list's width
    /// changed, when it is an estimate too.
    heights: Vec<Option<i32>>,
    /// The height of the lines that haven't been laid out: the mean of those that have.
    estimate: i32,
    /// The gap between lines that aren't a grid's.
    gap_role: Option<MetricRole>,
    /// The gap between lines and the padding above the first, in physical pixels.
    gap: i32,
    padding: i32,
    scale: Option<ScaleFactor>,
    /// The items whose rows are built, apart from pinned ones.
    window: Range<usize>,
    /// How many items the window had when it was last chosen.
    window_len: usize,
    rows: BTreeMap<usize, BuiltRow>,
    /// The node of each built line: the row itself, or the container of a grid's cells.
    lines: BTreeMap<usize, NodeId>,
    /// How many columns the lines' containers have.
    line_columns: usize,
    /// The spacers among the lines, in order.
    spacers: Vec<WidgetId<Spacer>>,
    /// The item whose row is always built, since the keyboard is at it.
    current: Option<usize>,
    /// What to keep in place in the next [`update`], where the content changed before it could be laid out.
    anchor: Option<Anchor>,
    /// What was kept in place last, which is kept again until the list is scrolled, so that resizing it back and forth
    /// ends where it began.
    kept: Option<Anchor>,
    /// The item to scroll to in the next [`update`].
    reveal: Option<usize>,
    /// The item scrolled to last, until the list is scrolled otherwise: it stays in view if the view gets smaller, as
    /// when a window gets less room than it asked for.
    revealed: Option<usize>,
    /// Whether to go to the end in the next [`update`], whatever has the focus.
    to_end: bool,
    /// What had the focus when the user or the app last went to the end of a feed, which is followed even if the item
    /// with that grows.
    released: Option<NodeId>,
    /// What had the focus when [`update`] last had nothing left to do.
    settled_focus: Option<NodeId>,
    /// How far the content scrolled, the scroll position and the height of the view, when [`update`] last had nothing
    /// left to do.
    range: i32,
    settled_at: f64,
    settled_view: i32,
    /// Whether the rows have been laid out or changed since then.
    changed: bool,
}

impl Rows {
    /// No rows, in lines of one, or of cells at least `cell_width` grid units wide. With `follows_end`, a list
    /// scrolled to its end stays there when items are added, rather than keeping what is at the top of the view there.
    pub fn new(cell_width: Option<i32>, follows_end: bool) -> Self {
        Rows {
            len: 0,
            cell_width,
            follows_end,
            feed: false,
            min_built: MIN_BUILT,
            columns: 1,
            heights: Vec::new(),
            estimate: 0,
            gap_role: None,
            gap: 0,
            padding: 0,
            scale: None,
            window: 0..0,
            window_len: MIN_BUILT,
            rows: BTreeMap::new(),
            lines: BTreeMap::new(),
            line_columns: 1,
            spacers: Vec::new(),
            current: None,
            anchor: None,
            kept: None,
            reveal: None,
            revealed: None,
            to_end: false,
            released: None,
            settled_focus: None,
            range: 0,
            settled_at: 0.0,
            settled_view: 0,
            changed: true,
        }
    }
    /// No rows, for a feed's items, `gap` apart. With `follows_end`, it starts at its end and stays there while the
    /// user doesn't scroll away from it.
    pub fn for_feed(follows_end: bool, gap: MetricRole) -> Self {
        Rows {
            feed: true,
            min_built: MIN_BUILT_IN_FEED,
            window_len: MIN_BUILT_IN_FEED,
            gap_role: Some(gap),
            ..Rows::new(None, follows_end)
        }
    }
    /// The row of the item at `index`, if it is built.
    pub fn row(&self, index: usize) -> Option<NodeId> {
        self.rows.get(&index).map(|row| row.node)
    }
    /// The rows that are built, in no particular order.
    pub fn built(&self) -> Vec<NodeId> {
        self.rows.values().map(|row| row.node).collect()
    }
    /// The rows that are built, each with the index of its item, which changes as the items before it do.
    pub fn built_with_index(&self) -> Vec<(NodeId, Rc<Cell<usize>>)> {
        (self.rows.values()).map(|row| (row.node, row.index.clone())).collect()
    }
    /// How many items are in a line.
    pub fn columns(&self) -> usize {
        self.columns
    }
    /// The width of a grid's cells at least, in physical pixels.
    pub fn cell_width(&self, scale: ScaleFactor, theme: &Theme) -> Option<i32> {
        self.cell_width.map(|width| (width * theme.grid()).to_physical(scale))
    }
    /// Notes that the rows were laid out.
    pub fn laid_out(&mut self) {
        self.changed = true;
    }
    /// Sets the item the keyboard is at, whose row the next [`update`] builds if it isn't.
    pub fn set_current(&mut self, current: Option<usize>) {
        self.changed |= current != self.current;
        self.current = current;
    }
    /// Scrolls to the item at `index` in the next [`update`].
    pub fn reveal(&mut self, index: usize) {
        self.reveal = Some(index);
    }
    /// Scrolls to the end in the next [`update`].
    pub fn go_to_end(&mut self) {
        self.anchor = Some(Anchor::End);
        (self.reveal, self.revealed) = (None, None);
        self.to_end = true;
    }
    /// Forgets where the content is scrolled to, for other items: it starts at its start, or its end if it follows it.
    pub fn start_over(&mut self) {
        self.anchor = Some(if self.follows_end { Anchor::End } else { Anchor::Start });
        self.to_end = self.follows_end;
    }
    /// Where the line of the item at `index` is, as its top and bottom below the top of the first line, known or
    /// estimated.
    pub fn extent(&self, index: usize) -> (i32, i32) {
        let line = index / self.columns;
        let top = self.top(line);
        (top, top + self.height(line))
    }
    /// Where the row of the item at `index` is, known or estimated, in a content box at `content`.
    pub fn rect(&self, index: usize, content: PhysicalRect) -> PhysicalRect {
        let (top, bottom) = self.extent(index);
        let columns = self.columns as i32;
        let left = |column: i32| column * (content.width() + self.gap) / columns;
        let column = (index % self.columns) as i32;
        PhysicalRect::new(
            content.origin + PhysicalVector::new(left(column), top),
            PhysicalSize::new(left(column + 1) - self.gap - left(column), bottom - top),
        )
    }
    /// The item `page` pixels below the one at `from` (above it if negative), or the next line's if that is nearer.
    pub fn page_from(&self, from: usize, page: i32) -> usize {
        let (line, last) = (from / self.columns, self.line_count().saturating_sub(1));
        let target = self.line_at(self.top(line) + page);
        let target = if page < 0 {
            // The first line no further than a page up.
            let target = if self.top(target) < self.top(line) + page {
                target + 1
            } else {
                target
            };
            target.min(line.saturating_sub(1))
        } else {
            target.max(line + 1).min(last)
        };
        (target * self.columns + from % self.columns).min(self.len.saturating_sub(1))
    }

    fn line_count(&self) -> usize {
        self.len.div_ceil(self.columns)
    }
    fn height(&self, line: usize) -> i32 {
        self.heights.get(line).copied().flatten().unwrap_or(self.estimate)
    }
    /// The height of `lines` with the gaps between them.
    fn height_of(&self, lines: Range<usize>) -> i32 {
        let gaps = self.gap * lines.len().saturating_sub(1) as i32;
        self.heights[lines]
            .iter()
            .map(|height| height.unwrap_or(self.estimate))
            .sum::<i32>()
            + gaps
    }
    /// The top of `line`, below the top of the first line.
    fn top(&self, line: usize) -> i32 {
        self.height_of(0..line) + if line > 0 { self.gap } else { 0 }
    }
    /// The line at `y` below the top of the first line: the last one whose top isn't below it.
    fn line_at(&self, y: i32) -> usize {
        let mut top = 0;
        for line in 0..self.line_count() {
            top += self.height(line) + self.gap;
            if top > y {
                return line;
            }
        }
        self.line_count().saturating_sub(1)
    }
    /// The height of everything, with the padding above and below.
    fn content_height(&self) -> i32 {
        self.height_of(0..self.line_count()) + 2 * self.padding
    }
    /// Notes what is at the top of the view of `scroll`, before the content changes. In a grid,
    /// whose items change places when the number of columns does, that is the item the keyboard is at, if it is in
    /// view.
    fn keep_place(&mut self, scroll: &ScrollState) {
        let (position, view) = (scroll.position().y, scroll.view.get().height);
        if self.anchor.is_some() {
            return;
        }
        // The line at the top of the view.
        let y = (position * self.range as f64).round() as i32 - self.padding;
        // In a view that got shorter, as when a pane opens below it, the item that was just clicked is where it was
        // rather than following the end, unless that would hide it.
        let clicked = self.current.filter(|current| {
            let (top, bottom) = self.extent(*current);
            view < self.settled_view && top < y + self.settled_view && bottom > y
        });
        let follows_end = self.follows_end && clicked.is_none();
        // A feed that fits in the view is at its end.
        let fits = self.len == 0 || self.range <= 0;
        self.anchor = Some(if fits && self.feed && self.follows_end {
            Anchor::End
        } else if fits || position <= 0.0 {
            Anchor::Start
        } else if position >= 1.0 && follows_end {
            Anchor::End
        } else if let Some(kept) = self.kept.filter(|_| position == self.settled_at) {
            kept
        } else {
            if position >= 1.0 && self.follows_end {
                self.reveal = self.reveal.or(clicked);
            }
            let current = self.current.filter(|current| {
                let (top, bottom) = self.extent(*current);
                self.cell_width.is_some() && top >= y && bottom <= y + view
            });
            let item = current.unwrap_or_else(|| self.line_at(y) * self.columns);
            Anchor::Item(item, y - self.extent(item).0)
        });
    }
    /// How far the content is scrolled in a view `view` pixels tall so that `anchor` is in place, or the item to reveal
    /// in view.
    fn offset(&self, anchor: Anchor, view: i32) -> i32 {
        let content = self.content_height();
        let range = (content - view).max(0);
        let offset = match anchor {
            Anchor::Start => 0,
            Anchor::End => range,
            Anchor::Item(index, below) => self.padding + self.extent(index).0 + below,
        }
        .clamp(0, range);
        let Some(reveal) = self.reveal else {
            return offset;
        };
        let (top, bottom) = self.extent(reveal);
        let (top, bottom) = (top + self.padding, bottom + self.padding);
        // The first and last lines are shown with the padding beside them.
        let line = reveal / self.columns;
        let top = if line == 0 { 0 } else { top };
        let bottom = if line + 1 == self.line_count() { content } else { bottom };
        let offset = if top < offset || bottom - top > view {
            top
        } else if bottom > offset + view {
            bottom - view
        } else {
            offset
        };
        offset.clamp(0, range)
    }
    /// The window of items to build for the lines in view, scrolled to `offset`: those built now if they cover the view
    /// with something to spare, or a view's height on either side of it.
    fn window_at(&self, offset: i32, view: i32) -> Range<usize> {
        let top = offset - self.padding;
        let items = |above: i32, below: i32| {
            let first = self.line_at(top - above);
            let last = self.line_at(top + view + below);
            first * self.columns..((last + 1) * self.columns).min(self.len)
        };
        let needed = items(view / 4, view / 4);
        if self.window.start <= needed.start && needed.end <= self.window.end {
            return self.window.clone();
        }
        self.at_least_min(items(view, view))
    }
    /// `window` made at least `min_built` items long, if there are as many.
    fn at_least_min(&self, window: Range<usize>) -> Range<usize> {
        let end = window.end.max(window.start + self.min_built).min(self.len);
        let start = window.start.min(end.saturating_sub(self.min_built));
        start..end
    }
    /// The lines to build: those of the window and of `pinned` items.
    fn wanted_lines(&self, pinned: &[usize]) -> Vec<usize> {
        let window = self.window.start / self.columns..self.window.end.div_ceil(self.columns);
        let pinned = pinned.iter().filter(|index| **index < self.len);
        let mut lines: Vec<usize> = window.chain(pinned.map(|index| index / self.columns)).collect();
        lines.sort_unstable();
        lines.dedup();
        lines
    }
    /// Forgets the heights of the lines from the one the item at `index` is in, for `len` items. One to a line, the
    /// others keep theirs.
    fn forget_lines_from(&mut self, index: usize) {
        self.heights.truncate(index / self.columns);
        self.heights.resize(self.line_count(), None);
    }
    /// Renumbers the built rows with `renumber`, which leaves out those that return `None`.
    fn renumber(&mut self, renumber: impl Fn(usize) -> Option<usize>) {
        self.rows = std::mem::take(&mut self.rows)
            .into_iter()
            .filter_map(|(index, row)| {
                let index = renumber(index)?;
                row.index.set(index);
                Some((index, row))
            })
            .collect();
        if self.cell_width.is_none() {
            self.lines = self.rows.iter().map(|(index, row)| (*index, row.node)).collect();
        }
    }
    /// Notes that `count` items were inserted at `index`, in a list scrolled as in `scroll`.
    pub fn inserted(&mut self, index: usize, count: usize, scroll: &ScrollState) {
        self.keep_place(scroll);
        let was_at_end = index == self.len && index == self.window.end;
        self.len += count;
        if self.columns == 1 {
            self.heights.splice(index..index, std::iter::repeat_n(None, count));
        } else {
            self.forget_lines_from(index);
        }
        let shift = |other: usize| if other >= index { other + count } else { other };
        self.renumber(|other| Some(shift(other)));
        if let Some(Anchor::Item(item, _)) = &mut self.anchor {
            *item = shift(*item);
        }
        self.reveal = self.reveal.map(shift);
        self.revealed = self.revealed.map(shift);
        self.current = self.current.map(shift);
        if index < self.window.start {
            self.window = self.window.start + count..self.window.end + count;
        } else if index < self.window.end || was_at_end {
            // Inserting many items before the next layout builds no more rows than scrolling does.
            let most = self.window.start + self.window_len.max(self.min_built);
            self.window.end = (self.window.end + count).min(most.max(self.window.end));
        }
        self.changed = true;
    }
    /// Notes that the items of `removal` were removed, from a list scrolled as in `scroll`, and returns the rows to
    /// delete, of those that were built.
    pub fn removed(&mut self, removal: &Removal, scroll: &ScrollState) -> Vec<NodeId> {
        let Some(first) = removal.first() else {
            return Vec::new();
        };
        self.keep_place(scroll);
        self.len -= removal.len();
        if self.columns == 1 {
            removal.take(&mut self.heights);
        } else {
            self.forget_lines_from(first);
        }
        let removed = (self.rows.iter())
            .filter(|(index, _)| removal.contains(**index))
            .map(|(_, row)| row.node)
            .collect();
        let shift = |other: usize| removal.shift(other).ok();
        self.renumber(shift);
        if let Some(Anchor::Item(item, _)) = &mut self.anchor {
            let (Ok(next) | Err(next)) = removal.shift(*item);
            *item = next.min(self.len.saturating_sub(1));
        }
        self.reveal = self.reveal.and_then(shift);
        self.revealed = self.revealed.and_then(shift);
        self.current = self.current.and_then(shift);
        let (start, end) = (self.window.start, self.window.end);
        self.window = start - removal.before(start)..end - removal.before(end);
        self.window = self.at_least_min(self.window.clone());
        self.changed = true;
        removed
    }
    /// Notes that every item was replaced, with `len` others, in a list scrolled as in `scroll`. The list stays
    /// scrolled to about the same index.
    pub fn replaced(&mut self, len: usize, scroll: &ScrollState) {
        self.keep_place(scroll);
        self.len = len;
        self.forget_lines_from(0);
        if let Some(Anchor::Item(item, _)) = &mut self.anchor {
            *item = (*item).min(len.saturating_sub(1));
        }
        (self.reveal, self.revealed, self.current) = (None, None, None);
        let start = match self.anchor {
            Some(Anchor::Item(item, _)) => item,
            Some(Anchor::End) => len,
            Some(Anchor::Start) | None => 0,
        };
        self.window = self.at_least_min(start..start);
        self.changed = true;
    }
    /// Notes that the items were replaced with `len` others, some of them the same as before, in a list scrolled as in
    /// `scroll`: the item at each index is now at the one `moved` has there, or gone. What is in view stays in place,
    /// or if it is gone, what was after it. Returns the rows to delete, of the items that are gone.
    pub fn updated(&mut self, moved: &[Option<usize>], len: usize, scroll: &ScrollState) -> Vec<NodeId> {
        self.keep_place(scroll);
        self.len = len;
        if self.columns == 1 {
            let heights = std::mem::replace(&mut self.heights, vec![None; len]);
            for (height, moved) in heights.into_iter().zip(moved) {
                if let Some(index) = moved {
                    self.heights[*index] = height;
                }
            }
        } else {
            self.forget_lines_from(0);
        }
        let removed = (self.rows.iter())
            .filter(|(index, _)| moved[**index].is_none())
            .map(|(_, row)| row.node)
            .collect();
        self.renumber(|index| moved[index]);
        self.reveal = self.reveal.and_then(|index| moved[index]);
        self.revealed = self.revealed.and_then(|index| moved[index]);
        self.current = self.current.and_then(|index| moved[index]);
        let built = self.window.len();
        let start = match &mut self.anchor {
            Some(Anchor::Item(item, _)) => match nearest(moved, *item) {
                Some(index) => {
                    // As much is built above the view as was.
                    let above = item.saturating_sub(self.window.start);
                    *item = index;
                    index.saturating_sub(above)
                }
                None => {
                    self.anchor = Some(Anchor::Start);
                    0
                }
            },
            Some(Anchor::End) => len.saturating_sub(built),
            Some(Anchor::Start) | None => 0,
        };
        self.window = self.at_least_min(start..(start + built).min(len));
        self.kept = None;
        self.changed = true;
        removed
    }
    /// Notes that the items were put in another order, in a list scrolled as in `scroll`: the item at each index is now
    /// at the one `moved` has there. What is in view stays in place, or with `from_start`, for an order the user chose,
    /// the list scrolls to its start, or no further from it than keeps the current item in view if it was.
    pub fn reordered(&mut self, moved: &[usize], from_start: bool, scroll: &ScrollState) {
        let current = self.current.filter(|current| self.in_view(*current, scroll));
        self.keep_place(scroll);
        if self.columns == 1 {
            let heights = std::mem::take(&mut self.heights);
            self.heights = vec![None; heights.len()];
            for (index, height) in heights.into_iter().enumerate() {
                self.heights[moved[index]] = height;
            }
        } else {
            self.forget_lines_from(0);
        }
        self.renumber(|index| Some(moved[index]));
        self.reveal = self.reveal.map(|index| moved[index]);
        self.revealed = self.revealed.map(|index| moved[index]);
        self.current = self.current.map(|index| moved[index]);
        if from_start {
            self.anchor = Some(Anchor::Start);
            self.reveal = current.map(|index| moved[index]);
            self.window = self.at_least_min(0..0);
        } else if let Some(Anchor::Item(item, _)) = &mut self.anchor {
            *item = moved[*item];
            let item = *item;
            self.window = self.at_least_min(item..item);
        }
        self.kept = None;
        self.changed = true;
    }
    /// Whether the line of the item at `index` is in the view of `scroll`, at least in part.
    fn in_view(&self, index: usize, scroll: &ScrollState) -> bool {
        let top = (scroll.position().y * self.range as f64).round() as i32 - self.padding;
        let (start, end) = self.extent(index);
        end > top && start < top + scroll.view.get().height
    }
    /// Arranges the items in lines of cells at least `cell_width` grid units wide, or one to a line for `None`, in a
    /// list scrolled as in `scroll`.
    pub fn set_cell_width(&mut self, cell_width: Option<i32>, scroll: &ScrollState) {
        self.keep_place(scroll);
        self.cell_width = cell_width;
        if cell_width.is_none() {
            self.set_columns(1);
        }
        self.changed = true;
    }
    fn set_columns(&mut self, columns: usize) {
        if columns != self.columns {
            self.columns = columns;
            self.forget_lines_from(0);
        }
    }
}

/// The rows, shared by the widget that has them and its content.
pub(super) type SharedRows = Rc<std::cell::RefCell<Rows>>;

/// Deletes the built rows, for a change to what they are built from. The next [`arrange`] builds them again.
pub(super) fn clear(gui: &mut Gui, rows: &SharedRows, content: NodeId) {
    {
        let mut rows = rows.borrow_mut();
        rows.rows.clear();
        rows.lines.clear();
        rows.spacers.clear();
    }
    gui.delete_children(content);
}

/// Builds the rows that should be built and aren't, deletes the others, and puts what is left, with spacers for the
/// rest, in `content`. Returns whether anything changed.
pub(super) fn arrange(gui: &mut Gui, rows: &SharedRows, content: NodeId, build: BuildRowAt) -> bool {
    let pinned = pinned(gui, &rows.borrow(), content);
    let (lines, columns, len) = {
        let rows = rows.borrow();
        (rows.wanted_lines(&pinned), rows.columns, rows.len)
    };
    let items = |line: usize| line * columns..((line + 1) * columns).min(len);
    let mut changed = false;

    // Nothing is borrowed while the GUI is changed, which can call the widgets that share the rows.
    let deleted: Vec<NodeId> = {
        let mut rows = rows.borrow_mut();
        let (kept, deleted) = std::mem::take(&mut rows.rows)
            .into_iter()
            .partition(|(index, _)| lines.binary_search(&(index / columns)).is_ok());
        rows.rows = kept;
        let deleted: BTreeMap<usize, BuiltRow> = deleted;
        deleted.into_values().map(|row| row.node).collect()
    };
    for row in deleted {
        gui.delete(row);
        changed = true;
    }
    for index in lines.iter().copied().flat_map(items) {
        if !rows.borrow().rows.contains_key(&index) {
            let shared = Rc::new(Cell::new(index));
            let node = build(gui, index, shared.clone());
            rows.borrow_mut().rows.insert(
                index,
                BuiltRow {
                    node,
                    index: shared,
                    placed: None,
                },
            );
            changed = true;
        }
    }

    // A grid's cells are in a container for each line. Cells move between them when the number of columns changes, or
    // an item before them comes or goes.
    let is_grid = rows.borrow().cell_width.is_some();
    let mut old_lines = std::mem::take(&mut rows.borrow_mut().lines);
    let mut new_lines = BTreeMap::new();
    let same_columns = rows.borrow().line_columns == columns;
    for line in lines {
        let cells: Vec<NodeId> = {
            let rows = rows.borrow();
            items(line).map(|index| rows.rows[&index].node).collect()
        };
        let node = if is_grid {
            let container = same_columns
                .then(|| old_lines.remove(&line))
                .flatten()
                .unwrap_or_else(|| {
                    NodeBuilder::new()
                        .modify_style(|style| style.layout = Layout::Grid(Columns::Equal(columns)))
                        .metric_style(MetricStyle::new().gap(MetricRole::GRID))
                        .build(gui)
                });
            for (position, cell) in cells.iter().enumerate() {
                if gui.children(container).get(position) != Some(cell) {
                    gui.insert_child(container, position, *cell);
                    changed = true;
                }
            }
            container
        } else {
            cells[0]
        };
        new_lines.insert(line, node);
    }

    // What is in the content, in order: the lines, and a spacer, as tall as they would be, for each run of lines that
    // aren't built.
    let mut sequence: Vec<(Option<NodeId>, i32)> = Vec::new();
    {
        let rows = rows.borrow();
        let mut next = 0;
        for (line, node) in &new_lines {
            if *line > next {
                sequence.push((None, rows.height_of(next..*line)));
            }
            sequence.push((Some(*node), 0));
            next = line + 1;
        }
        if next < rows.line_count() {
            sequence.push((None, rows.height_of(next..rows.line_count())));
        }
    }
    let mut spacers = std::mem::take(&mut rows.borrow_mut().spacers);
    let same = gui.children(content).len() == sequence.len()
        && (gui.children(content).iter().zip(&sequence)).all(|(child, (node, _))| match node {
            Some(node) => child == node,
            None => spacers.iter().any(|spacer| NodeId::from(*spacer) == *child),
        });
    if !same {
        changed = true;
        for spacer in spacers.drain(..) {
            gui.delete(spacer);
        }
        for (position, (node, height)) in sequence.iter().enumerate() {
            let node = node.unwrap_or_else(|| {
                let spacer = NodeBuilder::new().build_widget(gui, Spacer { height: *height });
                spacers.push(spacer);
                spacer.into()
            });
            if gui.children(content).get(position) != Some(&node) {
                gui.insert_child(content, position, node);
            }
        }
    } else {
        let heights = sequence.iter().filter(|(node, _)| node.is_none());
        for (spacer, (_, height)) in spacers.iter().zip(heights) {
            if gui.get_widget(*spacer).is_some_and(|spacer| spacer.height != *height) {
                if let Some(spacer) = gui.get_widget_mut(*spacer) {
                    spacer.height = *height;
                }
                gui.request_layout(*spacer);
                changed = true;
            }
        }
    }
    // The containers left over are empty: their cells moved or were deleted. Rows that are lines themselves were
    // deleted above.
    if is_grid {
        for container in old_lines.into_values() {
            gui.delete(container);
        }
    }
    let mut rows = rows.borrow_mut();
    (rows.lines, rows.line_columns, rows.spacers) = (new_lines, columns, spacers);
    changed
}

/// The items whose rows stay built out of view: the one the keyboard is at, which assistive technology has to find, and
/// those with the focus or the pointer's capture in them, which deleting them would end. So do those beside the focus,
/// so that Tab finds what is next in them.
fn pinned(gui: &Gui, rows: &Rows, content: NodeId) -> Vec<usize> {
    let mut pinned: Vec<usize> = rows.current.into_iter().collect();
    for node in [gui.focused(), gui.pointer_capture()].into_iter().flatten() {
        let around: Vec<NodeId> = std::iter::successors(Some(node), |node| gui.parent(*node))
            .take_while(|node| *node != content)
            .collect();
        // The rows are only looked through for a node that is in the content.
        if around.last().and_then(|top| gui.parent(*top)) == Some(content) {
            let row = rows.rows.iter().find(|(_, row)| around.contains(&row.node));
            if let Some((index, _)) = row {
                pinned.extend([index.saturating_sub(1), *index, index + 1]);
            }
        }
    }
    pinned
}

/// The item in `content` that grew with the focus in it, since it was last in view, and how far the view's top is below
/// its top then. Something in it was expanded, say, or its text is being selected as more is added.
fn grown_with_focus(gui: &Gui, rows: &Rows, content: NodeId, view: i32) -> Option<Anchor> {
    let focused = gui.focused().filter(|focused| rows.released != Some(*focused))?;
    let around: Vec<NodeId> = std::iter::successors(Some(focused), |node| gui.parent(*node))
        .take_while(|node| *node != content)
        .collect();
    let (index, row) = rows.rows.iter().find(|(_, row)| around.contains(&row.node))?;
    let (top, height) = row.placed?;
    let grew = gui.area(row.node)?.measured_size.height > height;
    (grew && top < view && top + height > 0).then_some(Anchor::Item(*index, -top))
}

/// After a layout of `content`, which is in the scroll area that shares `scroll`: learns the heights of the rows laid
/// out, keeps what is in view in its place or scrolls to what is to be revealed, and builds the rows that came into
/// view. It is called again after the layout it causes, until nothing changes.
pub(super) fn update(gui: &mut Gui, rows: &SharedRows, scroll: &ScrollState, content: NodeId, build: BuildRowAt) {
    let position = scroll.position().y;
    {
        let rows = rows.borrow();
        if !rows.changed && rows.anchor.is_none() && rows.reveal.is_none() && position == rows.settled_at {
            return;
        }
    }
    let Some(area) = gui.area(content).cloned() else {
        return;
    };
    let view = scroll.view.get().height;
    {
        let mut rows = rows.borrow_mut();
        if rows.anchor.is_none() && position != rows.settled_at {
            rows.revealed = None;
            // The user went to the end to follow it, though the focus is still in an item. (If the focus moved too, the
            // feed scrolled to show it.)
            let stayed = gui.focused().filter(|focused| rows.settled_focus == Some(*focused));
            rows.released = stayed.filter(|_| position >= 1.0);
            if position >= 1.0 && rows.range > 0 {
                // The very end, though the rows there may turn out taller than they were taken to be.
                rows.anchor = Some(Anchor::End);
            }
        } else if view < rows.settled_view {
            rows.reveal = rows.reveal.or(rows.revealed);
        }
    }
    let theme = gui.theme().clone();
    let (anchor, offset, range) = {
        let mut rows = rows.borrow_mut();
        rows.keep_place(scroll);
        let metric = |role| (theme.metric(role).unwrap_or(0.0).round() as i32).to_physical(area.scale);
        rows.padding = area.content_rect.min_y() - area.border_rect().min_y();
        rows.gap = match rows.gap_role {
            _ if rows.cell_width.is_some() => metric(MetricRole::GRID),
            Some(role) => metric(role),
            None => 0,
        };
        if rows.scale != Some(area.scale) {
            rows.scale = Some(area.scale);
            rows.estimate = metric(MetricRole::CONTROL_HEIGHT);
            rows.heights.fill(None);
        }
        let heights: Vec<(usize, i32)> = (rows.lines.iter())
            .filter_map(|(line, node)| Some((*line, gui.area(*node)?.measured_size.height)))
            .collect();
        for (line, height) in heights {
            rows.heights[line] = Some(height);
        }
        let known = rows.heights.iter().flatten();
        let (sum, count) = known.fold((0, 0), |(sum, count), height| (sum + *height as i64, count + 1));
        if count > 0 {
            rows.estimate = ((sum + count / 2) / count) as i32;
        }
        if let Some(cell) = rows.cell_width(area.scale, &theme) {
            let (width, gap) = (area.content_rect.width(), rows.gap);
            let columns = ((width + gap) / (cell + gap).max(1)).max(1) as usize;
            rows.set_columns(columns);
        }
        let mut anchor = rows.anchor.unwrap_or(Anchor::Start);
        if rows.feed && anchor == Anchor::End && !rows.to_end {
            anchor = grown_with_focus(gui, &rows, content, view).unwrap_or(anchor);
        }
        let offset = rows.offset(anchor, view);
        rows.window = rows.window_at(offset, view);
        rows.window_len = rows.window.len();
        (anchor, offset, (rows.content_height() - view).max(0))
    };
    let changed = arrange(gui, rows, content, build);
    let position = if range > 0 { offset as f64 / range as f64 } else { 0.0 };
    if scroll.position().y != position {
        scroll.set_position(position, true);
        gui.request_redraw();
    }
    let mut rows = rows.borrow_mut();
    if changed {
        // The rows just built are laid out next, and may be taller or shorter than they were taken to be.
        rows.anchor = Some(anchor);
        return;
    }
    // It isn't in place where the content ends, or if the list scrolled to an item.
    let in_place = match anchor {
        Anchor::Item(index, below) => rows.padding + rows.extent(index).0 + below == offset,
        Anchor::Start | Anchor::End => false,
    };
    rows.kept = in_place.then_some(anchor);
    (rows.anchor, rows.changed) = (None, false);
    if std::mem::take(&mut rows.to_end) {
        rows.released = gui.focused();
    }
    rows.settled_focus = gui.focused();
    if rows.feed {
        let places: Vec<(i32, i32)> = (rows.rows.keys())
            .map(|index| {
                let (top, bottom) = rows.extent(*index);
                (rows.padding + top - offset, bottom - top)
            })
            .collect();
        for (row, place) in rows.rows.values_mut().zip(places) {
            row.placed = Some(place);
        }
    }
    (rows.range, rows.settled_at, rows.settled_view) = (range, scroll.position().y, view);
    // The scroll areas around the list show the row too.
    if let Some(index) = rows.reveal.take() {
        rows.revealed = Some(index);
        if let Some(row) = rows.row(index) {
            gui.reveal(row);
        }
    }
}

/// Stands for rows that aren't built: as tall as they would be.
pub(super) struct Spacer {
    /// In physical pixels.
    height: i32,
}

impl Widget for Spacer {
    fn measure(&mut self, _available_space: PhysicalSizeLimit, _context: &mut LayoutContext) -> PhysicalSize {
        PhysicalSize::new(0, self.height)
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
