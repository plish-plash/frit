use crate::*;

/// Shares free space between the children that grow. Space that doesn't divide evenly goes one pixel each to the
/// first children, so none is lost.
struct GrowSpace {
    share: i32,
    remainder: i32,
}

impl GrowSpace {
    /// Shares `free` pixels between `count` children. `count` must not be zero.
    fn new(free: i32, count: i32) -> Self {
        GrowSpace {
            share: free / count,
            remainder: free % count,
        }
    }
    /// The space for the next child that grows.
    fn next(&mut self) -> i32 {
        let extra = self.remainder.min(1);
        self.remainder -= extra;
        self.share + extra
    }
}

/// Shares a [`Limit`] between the children that grow while measuring: each is offered an equal share of bounded
/// space, or unbounded space.
struct GrowLimit(Option<GrowSpace>);

impl GrowLimit {
    fn new(free: Limit, count: i32) -> Self {
        GrowLimit(free.bound().map(|free| GrowSpace::new(free, count.max(1))))
    }
    fn next(&mut self) -> Limit {
        match &mut self.0 {
            Some(space) => Limit::Max(space.next()),
            None => Limit::Unbounded,
        }
    }
}

/// The length of `size` along the horizontal axis if `horizontal` is true, otherwise along the vertical one.
fn length(size: PhysicalSize, horizontal: bool) -> i32 {
    if horizontal { size.width } else { size.height }
}

/// Sets the length of `size` along the horizontal axis if `horizontal` is true, otherwise along the vertical one.
fn set_length(size: &mut PhysicalSize, horizontal: bool, length: i32) {
    if horizontal {
        size.width = length;
    } else {
        size.height = length;
    }
}

/// The children of `id` that take part in layout: those that aren't collapsed.
fn participating<Id: Key, Widget>(
    nodes: &SlotMap<Id, Node<Id, Widget>>,
    children: &SecondaryMap<Id, Vec<Id>>,
    id: Id,
) -> Vec<Id> {
    children.get(id).map_or_else(Vec::new, |child_ids| {
        child_ids
            .iter()
            .copied()
            .filter(|child_id| nodes[*child_id].style.visibility != Visibility::Collapsed)
            .collect()
    })
}

/// The total size of `count` gaps of `gap` pixels between children, which is zero if there are no children.
fn gaps(gap: i32, count: usize) -> i32 {
    gap * (count as i32 - 1).max(0)
}

/// How a child is placed on one axis of the space its parent gives it.
#[derive(Clone, Copy)]
struct Placement {
    /// Whether the child fills the space, up to its maximum size.
    stretch: bool,
    /// Where the child goes in the space when it doesn't fill it exactly.
    align: Align,
    /// Whether the start of the axis is its right or bottom edge.
    reversed: bool,
}

impl Placement {
    /// Places the child on the cross axis of its parent.
    fn cross(child_style: &Style, parent_align: Align) -> Self {
        let align = child_style.align_self.unwrap_or(parent_align);
        Placement {
            stretch: align == Align::Stretch,
            align,
            reversed: false,
        }
    }
    /// Places a child that is `measured` pixels long and at most `max` in the `length` pixels from `start`, and
    /// returns its start and length. The child is never smaller than measured.
    fn place(self, start: i32, length: i32, measured: i32, max: Limit) -> (i32, i32) {
        let child_length = if self.stretch {
            max.clamp(length).max(measured)
        } else {
            measured
        };
        let free = length - child_length;
        let offset = match (self.align, self.reversed) {
            (Align::Start | Align::Stretch, false) | (Align::End, true) => 0,
            (Align::End, false) | (Align::Start | Align::Stretch, true) => free,
            (Align::Center, false) => free / 2,
            (Align::Center, true) => free - free / 2,
        };
        (start + offset, child_length)
    }
}

/// The rectangle, including margin, for a child `measured` pixels large placed in `space`.
fn place_child<Id, Widget>(
    child: &Node<Id, Widget>,
    measured: PhysicalSize,
    space: PhysicalRect,
    horizontal: Placement,
    vertical: Placement,
) -> PhysicalRect {
    let max = child.metrics.outer_max_size();
    let (x, width) = horizontal.place(space.min_x(), space.width(), measured.width, max.width);
    let (y, height) = vertical.place(space.min_y(), space.height(), measured.height, max.height);
    PhysicalRect::new(point2(x, y), size2(width, height))
}

/// Main and cross placements, in horizontal and vertical order.
fn by_axis(main: Placement, cross: Placement, horizontal: bool) -> (Placement, Placement) {
    if horizontal { (main, cross) } else { (cross, main) }
}

/// Moves the start of `rect` along the main axis to position a run of children that leaves `free` pixels unused and
/// that has no child that grows.
fn align_run(rect: &mut PhysicalRect, direction: Direction, main_align: Align, free: i32) {
    let free = free.max(0);
    let offset = match main_align {
        Align::End => free,
        Align::Center => free / 2,
        Align::Start | Align::Stretch => 0,
    };
    direction.layout_area(rect, offset, 0);
}

/// The indices in `measured` of `candidates` that `priority` gives a drop priority, in the order they are dropped: the
/// lowest priority first, and the last first among equal ones.
fn by_priority<Id: Key, Widget: LayoutWidget>(
    nodes: &SlotMap<Id, Node<Id, Widget>>,
    measured: &[ChildMeasurement<Id>],
    candidates: &[usize],
    priority: impl Fn(Shrink) -> Option<u8>,
) -> Vec<usize> {
    let mut droppable: Vec<(u8, usize)> = candidates
        .iter()
        .filter_map(|index| Some((priority(nodes[measured[*index].id].style.shrink)?, *index)))
        .collect();
    droppable.sort_by_key(|(priority, index)| (*priority, std::cmp::Reverse(*index)));
    droppable.into_iter().map(|(_, index)| index).collect()
}

/// The lengths that squeeze children of `natural` lengths, which can't be shorter than `floors`, into `budget`: the
/// longest are cut to a common length, while shorter ones keep theirs, and the pixels left over go to the first of
/// those cut. If even the floors don't fit, the children get their floors.
fn squeeze_lengths(natural: &[i32], floors: &[i32], budget: i32) -> Vec<i32> {
    let total = |level: i32| -> i32 {
        (natural.iter().zip(floors))
            .map(|(natural, floor)| level.clamp(*floor, *natural))
            .sum()
    };
    let longest = natural.iter().copied().max().unwrap_or(0);
    if total(longest) <= budget {
        return natural.to_vec();
    }
    if total(0) > budget {
        return floors.to_vec();
    }
    // The longest common length that fits: total(low) <= budget < total(high).
    let (mut low, mut high) = (0, longest);
    while high - low > 1 {
        let middle = low + (high - low) / 2;
        if total(middle) <= budget {
            low = middle;
        } else {
            high = middle;
        }
    }
    let mut leftover = budget - total(low);
    (natural.iter().zip(floors))
        .map(|(natural, floor)| {
            let cut = low.clamp(*floor, *natural);
            if leftover > 0 && cut == low && low < *natural {
                leftover -= 1;
                cut + 1
            } else {
                cut
            }
        })
        .collect()
}

pub struct BoxLayout;

impl BoxLayout {
    pub fn measure<Id: Key, Widget: LayoutWidget>(
        nodes: &mut SlotMap<Id, Node<Id, Widget>>,
        children: &SecondaryMap<Id, Vec<Id>>,
        id: Id,
        available_space: PhysicalSizeLimit,
        units: Units,
        context: &mut Widget::Context,
    ) -> (PhysicalSize, Vec<ChildMeasurement<Id>>) {
        let child_ids = participating(nodes, children, id);
        let style = &nodes[id].style;
        let horizontal = style.direction.horizontal();
        let gap = nodes[id].metrics.gap;
        let main_space = available_space.axis(horizontal).shrink(gaps(gap, child_ids.len()));
        let natural = available_space.with_axis(horizontal, main_space);
        // The children that don't grow are measured first, each in the whole space less the gaps.
        let mut measured: Vec<ChildMeasurement<Id>> = child_ids
            .iter()
            .map(|child_id| {
                let size = if nodes[*child_id].style.grow {
                    PhysicalSize::zero()
                } else {
                    measure_node(nodes, children, *child_id, natural, units, context)
                };
                ChildMeasurement {
                    id: *child_id,
                    limit: natural,
                    size,
                    dropped: false,
                }
            })
            .collect();
        Self::shrink(
            nodes,
            children,
            &mut measured,
            available_space,
            horizontal,
            gap,
            units,
            context,
        );
        let kept = measured.iter().filter(|child| !child.dropped).count();
        let gaps = gaps(gap, kept);
        let mut used = 0;
        let mut cross_size = 0;
        let mut add = |child_size: PhysicalSize| {
            used += length(child_size, horizontal);
            cross_size = cross_size.max(length(child_size, !horizontal));
        };
        let mut fixed_used = 0;
        let mut growing = 0;
        for child in measured.iter().filter(|child| !child.dropped) {
            if nodes[child.id].style.grow {
                growing += 1;
            } else {
                fixed_used += length(child.size, horizontal);
                add(child.size);
            }
        }
        let main_space = available_space.axis(horizontal).shrink(gaps);
        let mut grow_limit = GrowLimit::new(main_space.shrink(fixed_used), growing);
        for child in measured.iter_mut() {
            if nodes[child.id].style.grow {
                child.limit = available_space.with_axis(horizontal, grow_limit.next());
                child.size = measure_node(nodes, children, child.id, child.limit, units, context);
                add(child.size);
            }
        }
        let main_size = if kept == 0 { 0 } else { used + gaps };
        let size = if horizontal {
            PhysicalSize::new(main_size, cross_size)
        } else {
            PhysicalSize::new(cross_size, main_size)
        };
        (size, measured)
    }
    /// Makes room along the main axis if the children that don't grow, as `measured`, don't fit in the space
    /// `available_space` offers with the minimum sizes of those that do, and the gaps between all of them (see
    /// [`Shrink`]). It marks the children it drops in `measured`, and records the space each squeezed child is measured
    /// in again and its size there.
    ///
    /// First it drops [`Shrink::Drop`] children, showing the drop indicators if it does. If the rest still don't fit,
    /// and some may be squeezed or dropped ([`Shrink::SqueezeOrDrop`]), it measures each squeezable child's floor (its
    /// size in no space) and drops those children until the rest fit at their floors. Then it measures the longest
    /// squeezable children again in less space.
    #[allow(clippy::too_many_arguments)]
    fn shrink<Id: Key, Widget: LayoutWidget>(
        nodes: &mut SlotMap<Id, Node<Id, Widget>>,
        children: &SecondaryMap<Id, Vec<Id>>,
        measured: &mut [ChildMeasurement<Id>],
        available_space: PhysicalSizeLimit,
        horizontal: bool,
        gap: i32,
        units: Units,
        context: &mut Widget::Context,
    ) {
        let shrinks: Vec<Shrink> = measured.iter().map(|child| nodes[child.id].style.shrink).collect();
        // Indicators are left out until something is dropped.
        let (mut indicators, fixed): (Vec<usize>, Vec<usize>) = (0..measured.len())
            .filter(|index| !nodes[measured[*index].id].style.grow)
            .partition(|index| shrinks[*index] == Shrink::DropIndicator);
        let mut count = measured.len() - indicators.len();
        for index in &indicators {
            measured[*index].dropped = true;
        }
        let Some(space) = available_space.axis(horizontal).bound() else {
            return;
        };
        let child_length = |measured: &[ChildMeasurement<Id>], index: usize| length(measured[index].size, horizontal);
        let used: i32 = fixed.iter().map(|index| child_length(measured, *index)).sum();
        // The children that grow take what is left, and no less than their minimum sizes.
        let growing: i32 = (measured.iter())
            .map(|child| &nodes[child.id])
            .filter(|node| node.style.grow)
            .map(|node| length(node.outer_min_size(units), horizontal))
            .sum();
        let mut over = used + growing + gaps(gap, count) - space;
        if over <= 0 {
            return;
        }
        // Shows the indicators, the first time something is about to be dropped, and returns the length they take.
        let mut show_indicators = |measured: &mut [ChildMeasurement<Id>], count: &mut usize| {
            let mut shown = 0;
            for index in std::mem::take(&mut indicators) {
                measured[index].dropped = false;
                shown += child_length(measured, index) + if *count > 0 { gap } else { 0 };
                *count += 1;
            }
            shown
        };
        // The length a child frees when it is dropped, with a gap unless it is the last child left.
        let freed = |length: i32, count: usize| length + if count > 1 { gap } else { 0 };

        let droppable = by_priority(nodes, measured, &fixed, |shrink| match shrink {
            Shrink::Drop(priority) => Some(priority),
            _ => None,
        });
        if !droppable.is_empty() {
            over += show_indicators(measured, &mut count);
        }
        for index in droppable {
            if over <= 0 {
                return;
            }
            over -= freed(child_length(measured, index), count);
            count -= 1;
            measured[index].dropped = true;
        }
        if over <= 0 {
            return;
        }

        let squeezable: Vec<usize> = fixed
            .iter()
            .copied()
            .filter(|index| matches!(shrinks[*index], Shrink::Squeeze | Shrink::SqueezeOrDrop(_)))
            .collect();
        let natural: Vec<i32> = squeezable.iter().map(|index| child_length(measured, *index)).collect();
        // Floors are measured only where something may be dropped for them; elsewhere a squeezed child that can't
        // shrink as far as its share overflows.
        let mut floors = vec![0; squeezable.len()];
        let floors_measured = squeezable
            .iter()
            .any(|index| matches!(shrinks[*index], Shrink::SqueezeOrDrop(_)));
        if floors_measured {
            let no_space = available_space.with_axis(horizontal, Limit::Max(0));
            for (position, index) in squeezable.iter().enumerate() {
                let floor = measure_node(nodes, children, measured[*index].id, no_space, units, context);
                floors[position] = length(floor, horizontal).min(natural[position]);
            }
            let mut over_at_floors = over
                - (natural.iter().zip(&floors))
                    .map(|(natural, floor)| natural - floor)
                    .sum::<i32>();
            let droppable = by_priority(nodes, measured, &squeezable, |shrink| match shrink {
                Shrink::SqueezeOrDrop(priority) => Some(priority),
                _ => None,
            });
            if over_at_floors > 0 && !droppable.is_empty() {
                let shown = show_indicators(measured, &mut count);
                over += shown;
                over_at_floors += shown;
            }
            for index in droppable {
                if over_at_floors <= 0 {
                    break;
                }
                let position = squeezable.iter().position(|squeezed| *squeezed == index).unwrap();
                over -= freed(natural[position], count);
                over_at_floors -= freed(floors[position], count);
                count -= 1;
                measured[index].dropped = true;
            }
        }

        // Squeeze what is left, the longest first.
        let (kept, (kept_natural, kept_floors)): (Vec<usize>, (Vec<i32>, Vec<i32>)) = squeezable
            .iter()
            .zip(natural.iter().zip(&floors))
            .filter(|(index, _)| !measured[**index].dropped)
            .map(|(index, (natural, floor))| (*index, (*natural, *floor)))
            .unzip();
        let budget = kept_natural.iter().sum::<i32>() - over.max(0);
        let lengths = squeeze_lengths(&kept_natural, &kept_floors, budget);
        for (position, index) in kept.into_iter().enumerate() {
            if lengths[position] < kept_natural[position] {
                let child = &mut measured[index];
                child.limit = available_space.with_axis(horizontal, Limit::Max(lengths[position]));
                child.size = measure_node(nodes, children, child.id, child.limit, units, context);
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn layout<Id: Key, Widget: LayoutWidget>(
        nodes: &mut SlotMap<Id, Node<Id, Widget>>,
        children: &SecondaryMap<Id, Vec<Id>>,
        id: Id,
        mut rect: PhysicalRect,
        measured: &[ChildMeasurement<Id>],
        units: Units,
        context: &mut Widget::Context,
    ) -> BoolVector2D {
        let placed: Vec<&ChildMeasurement<Id>> = measured.iter().filter(|child| !child.dropped).collect();
        let style = &nodes[id].style;
        let direction = style.direction;
        let horizontal = direction.horizontal();
        let main_align = style.main_align;
        let cross_align = style.cross_align;
        let gap = nodes[id].metrics.gap;
        let mut used = gaps(gap, placed.len());
        let mut grow_count = 0;
        for child in &placed {
            used += length(child.size, horizontal);
            if nodes[child.id].style.grow {
                grow_count += 1;
            }
        }
        let free = length(rect.size, horizontal) - used;
        let cross_size = length(rect.size, !horizontal);
        let mut grow_space = GrowSpace::new(free.max(0), grow_count.max(1));
        if grow_count == 0 {
            align_run(&mut rect, direction, main_align, free);
        }
        let main_placement = Placement {
            stretch: true,
            align: main_align,
            reversed: direction.reversed(),
        };
        let mut cross_overflow = false;
        for child in placed {
            let node = &nodes[child.id];
            let mut child_length = length(child.size, horizontal);
            if node.style.grow {
                child_length += grow_space.next();
            }
            let space = direction.layout_area(&mut rect, child_length, gap);
            let cross_placement = Placement::cross(&node.style, cross_align);
            let (h, v) = by_axis(main_placement, cross_placement, horizontal);
            let child_rect = place_child(node, child.size, space, h, v);
            cross_overflow |= length(child.size, !horizontal) > cross_size;
            layout_node(nodes, children, child.id, child_rect, Some(child.limit), units, context);
        }
        let (x, y) = if horizontal {
            (free < 0, cross_overflow)
        } else {
            (cross_overflow, free < 0)
        };
        BoolVector2D { x, y }
    }
}

pub struct StackLayout;

impl StackLayout {
    pub fn measure<Id: Key, Widget: LayoutWidget>(
        nodes: &mut SlotMap<Id, Node<Id, Widget>>,
        children: &SecondaryMap<Id, Vec<Id>>,
        id: Id,
        available_space: PhysicalSizeLimit,
        units: Units,
        context: &mut Widget::Context,
    ) -> (PhysicalSize, Vec<ChildMeasurement<Id>>) {
        let mut size = PhysicalSize::zero();
        let measured = participating(nodes, children, id)
            .into_iter()
            .map(|child_id| {
                let child_size = measure_node(nodes, children, child_id, available_space, units, context);
                size = size.max(child_size);
                ChildMeasurement {
                    id: child_id,
                    limit: available_space,
                    size: child_size,
                    dropped: false,
                }
            })
            .collect();
        (size, measured)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn layout<Id: Key, Widget: LayoutWidget>(
        nodes: &mut SlotMap<Id, Node<Id, Widget>>,
        children: &SecondaryMap<Id, Vec<Id>>,
        id: Id,
        rect: PhysicalRect,
        measured: &[ChildMeasurement<Id>],
        units: Units,
        context: &mut Widget::Context,
    ) -> BoolVector2D {
        let style = &nodes[id].style;
        let horizontal = style.direction.horizontal();
        let main_align = style.main_align;
        let cross_align = style.cross_align;
        let mut overflow = BoolVector2D { x: false, y: false };
        for child in measured {
            let node = &nodes[child.id];
            let align = if node.style.grow { Align::Stretch } else { main_align };
            let main_placement = Placement {
                stretch: align == Align::Stretch,
                align,
                reversed: false,
            };
            let cross_placement = Placement::cross(&node.style, cross_align);
            let (h, v) = by_axis(main_placement, cross_placement, horizontal);
            let child_rect = place_child(node, child.size, rect, h, v);
            overflow.x |= child.size.width > rect.width();
            overflow.y |= child.size.height > rect.height();
            layout_node(nodes, children, child.id, child_rect, Some(child.limit), units, context);
        }
        overflow
    }
}

pub struct GridLayout;

impl GridLayout {
    #[allow(clippy::too_many_arguments)]
    pub fn measure<Id: Key, Widget: LayoutWidget>(
        nodes: &mut SlotMap<Id, Node<Id, Widget>>,
        children: &SecondaryMap<Id, Vec<Id>>,
        id: Id,
        available_space: PhysicalSizeLimit,
        columns: Columns,
        units: Units,
        context: &mut Widget::Context,
    ) -> (PhysicalSize, Vec<ChildMeasurement<Id>>) {
        let child_ids = participating(nodes, children, id);
        if child_ids.is_empty() {
            return (PhysicalSize::zero(), Vec::new());
        }
        let style = &nodes[id].style;
        let horizontal = style.direction.horizontal();
        let gap = nodes[id].metrics.gap;
        let columns = match columns {
            Columns::Fixed(columns) => columns,
            Columns::Fitted { columns, min_width } => {
                return Self::measure_fitted(
                    nodes,
                    children,
                    &child_ids,
                    available_space,
                    columns,
                    (min_width * units.grid.get()).to_physical(units.scale),
                    horizontal,
                    gap,
                    units,
                    context,
                );
            }
            Columns::Equal(columns) => {
                let limits: Vec<Limit> = match available_space.axis(horizontal) {
                    Limit::Max(space) => (Self::equal_columns(space, gap, columns).into_iter())
                        .map(Limit::Max)
                        .collect(),
                    Limit::Unbounded => vec![Limit::Unbounded; columns],
                };
                // Its width is none: it depends on the columns, and whoever counts them may go by the width.
                let (size, measured, _) = Self::measure_in(
                    nodes,
                    children,
                    &child_ids,
                    &limits,
                    available_space,
                    horizontal,
                    gap,
                    false,
                    units,
                    context,
                );
                return (size, measured);
            }
            Columns::Custom => {
                let natural = Self::custom_columns(nodes, id, Limit::Unbounded, context);
                let natural_size = natural.iter().sum::<i32>() + gaps(gap, natural.len());
                let (widths, main_size) = match available_space.axis(horizontal) {
                    Limit::Max(space) => (
                        Self::custom_columns(nodes, id, Limit::Max(space), context),
                        natural_size.min(space),
                    ),
                    Limit::Unbounded => (natural, natural_size),
                };
                let limits: Vec<Limit> = widths.into_iter().map(Limit::Max).collect();
                let (mut size, measured, _) = Self::measure_in(
                    nodes,
                    children,
                    &child_ids,
                    &limits,
                    available_space,
                    horizontal,
                    gap,
                    true,
                    units,
                    context,
                );
                set_length(&mut size, horizontal, main_size);
                return (size, measured);
            }
            Columns::Fill => {
                return Self::measure_fill(
                    nodes,
                    children,
                    &child_ids,
                    available_space,
                    horizontal,
                    gap,
                    units,
                    context,
                );
            }
        };
        let columns = columns.min(child_ids.len());
        let rows = child_ids.len().div_ceil(columns);
        let main_gaps = gaps(gap, columns);
        let main_space = available_space.axis(horizontal).shrink(main_gaps);
        let mut measured: Vec<ChildMeasurement<Id>> = child_ids
            .iter()
            .map(|child_id| ChildMeasurement {
                id: *child_id,
                limit: available_space,
                size: PhysicalSize::zero(),
                dropped: false,
            })
            .collect();
        let mut used = 0;
        let mut row_sizes = vec![0; rows];
        // Measures the children in a column with `limit` on the main axis, and returns the column's size.
        let mut measure_column = |nodes: &mut SlotMap<Id, Node<Id, Widget>>, column: usize, limit: Limit| {
            let mut column_size = 0;
            for (row, child) in measured[column..].iter_mut().step_by(columns).enumerate() {
                child.limit = available_space.with_axis(horizontal, limit);
                child.size = measure_node(nodes, children, child.id, child.limit, units, context);
                column_size = column_size.max(length(child.size, horizontal));
                row_sizes[row] = row_sizes[row].max(length(child.size, !horizontal));
            }
            column_size
        };
        // A column grows if its first child does.
        let (growing, fixed): (Vec<usize>, Vec<usize>) =
            (0..columns).partition(|column| nodes[child_ids[*column]].style.grow);
        for column in fixed {
            used += measure_column(nodes, column, main_space);
        }
        let mut grow_limit = GrowLimit::new(main_space.shrink(used), growing.len() as i32);
        for column in growing {
            used += measure_column(nodes, column, grow_limit.next());
        }
        let main_size = used + main_gaps;
        let cross_size = row_sizes.iter().sum::<i32>() + gaps(gap, rows);
        let size = if horizontal {
            PhysicalSize::new(main_size, cross_size)
        } else {
            PhysicalSize::new(cross_size, main_size)
        };
        (size, measured)
    }
    /// Measures a grid of [`Columns::Fitted`]: every child in unbounded space, which gives the columns' natural widths,
    /// and if those don't fit, the children again in the widths that do, or in `min_width` pixels where that is more.
    #[allow(clippy::too_many_arguments)]
    fn measure_fitted<Id: Key, Widget: LayoutWidget>(
        nodes: &mut SlotMap<Id, Node<Id, Widget>>,
        children: &SecondaryMap<Id, Vec<Id>>,
        child_ids: &[Id],
        available_space: PhysicalSizeLimit,
        columns: usize,
        min_width: i32,
        horizontal: bool,
        gap: i32,
        units: Units,
        context: &mut Widget::Context,
    ) -> (PhysicalSize, Vec<ChildMeasurement<Id>>) {
        let columns = columns.min(child_ids.len());
        let gaps = gaps(gap, columns);
        let mut measure_columns = |limits: &[Limit]| {
            let (mut size, measured, _) = Self::measure_in(
                nodes,
                children,
                child_ids,
                limits,
                available_space,
                horizontal,
                gap,
                false,
                units,
                context,
            );
            let sizes = Self::fitted_sizes(&measured, columns, horizontal);
            set_length(&mut size, horizontal, sizes.iter().sum::<i32>() + gaps);
            (size, measured, sizes)
        };
        let (size, measured, natural) = measure_columns(&vec![Limit::Unbounded; columns]);
        match available_space.axis(horizontal) {
            Limit::Max(space) if length(size, horizontal) > space => {
                let (size, measured, _) = measure_columns(&Self::fitted_columns(&natural, space - gaps, min_width));
                (size, measured)
            }
            _ => (size, measured),
        }
    }
    /// The space that columns with the widths `natural`, which don't fit in `space`, are measured in: unbounded for
    /// those that are no wider than an equal share of what the narrower ones leave, and that share for the others.
    /// Where the share is less than `min_width`, that is used instead.
    fn fitted_columns(natural: &[i32], space: i32, min_width: i32) -> Vec<Limit> {
        let mut by_width: Vec<usize> = (0..natural.len()).collect();
        by_width.sort_by_key(|column| natural[*column]);
        let mut left = space.max(0);
        let mut shared = natural.len();
        for column in by_width {
            if natural[column] as i64 * shared as i64 > left as i64 {
                break;
            }
            left -= natural[column];
            shared -= 1;
        }
        let shared = shared.max(1) as i32;
        let share = left / shared;
        let mut shares = GrowSpace::new(left, shared);
        (natural.iter())
            .map(|width| {
                if *width <= share.max(min_width) {
                    Limit::Unbounded
                } else {
                    Limit::Max(shares.next().max(min_width))
                }
            })
            .collect()
    }
    /// The width of each of `columns` columns: that of its widest child.
    fn column_sizes<Id>(measured: &[ChildMeasurement<Id>], columns: usize, horizontal: bool) -> Vec<i32> {
        let mut sizes = vec![0; columns];
        for (index, child) in measured.iter().enumerate() {
            let size = &mut sizes[index % columns];
            *size = length(child.size, horizontal).max(*size);
        }
        sizes
    }
    /// The width of each of `columns` fitted columns: that of its widest child, or, if it was made narrower, the width
    /// it was given, though text that wraps is seldom as wide. So the grid fills its space, whatever is in it.
    fn fitted_sizes<Id>(measured: &[ChildMeasurement<Id>], columns: usize, horizontal: bool) -> Vec<i32> {
        let mut sizes = Self::column_sizes(measured, columns, horizontal);
        for (size, child) in sizes.iter_mut().zip(measured) {
            if let Limit::Max(given) = child.limit.axis(horizontal) {
                *size = given.max(*size);
            }
        }
        sizes
    }
    /// Measures a grid of [`Columns::Fill`]: every child is offered the whole main axis, and the columns are as wide as
    /// the widest child, as many as fit.
    #[allow(clippy::too_many_arguments)]
    fn measure_fill<Id: Key, Widget: LayoutWidget>(
        nodes: &mut SlotMap<Id, Node<Id, Widget>>,
        children: &SecondaryMap<Id, Vec<Id>>,
        child_ids: &[Id],
        available_space: PhysicalSizeLimit,
        horizontal: bool,
        gap: i32,
        units: Units,
        context: &mut Widget::Context,
    ) -> (PhysicalSize, Vec<ChildMeasurement<Id>>) {
        let mut cell = 0;
        let mut row_size = 0;
        let measured: Vec<ChildMeasurement<Id>> = child_ids
            .iter()
            .map(|child_id| {
                let child_size = measure_node(nodes, children, *child_id, available_space, units, context);
                cell = cell.max(length(child_size, horizontal));
                row_size = row_size.max(length(child_size, !horizontal));
                ChildMeasurement {
                    id: *child_id,
                    limit: available_space,
                    size: child_size,
                    dropped: false,
                }
            })
            .collect();
        let columns = Self::fill_count(available_space.axis(horizontal), cell, gap, child_ids.len());
        let rows = child_ids.len().div_ceil(columns);
        let main_size = cell * columns as i32 + gaps(gap, columns);
        let cross_size = row_size * rows as i32 + gaps(gap, rows);
        let size = if horizontal {
            PhysicalSize::new(main_size, cross_size)
        } else {
            PhysicalSize::new(cross_size, main_size)
        };
        (size, measured)
    }
    /// Measures each child in the space its column has in `limits`, one for each column. Returns the size of the grid
    /// across the main axis (its length along it depends on the columns), and the length of the longest child along it.
    /// With `drop_empty`, the children of columns with no width are dropped, and take no space across it either.
    #[allow(clippy::too_many_arguments)]
    fn measure_in<Id: Key, Widget: LayoutWidget>(
        nodes: &mut SlotMap<Id, Node<Id, Widget>>,
        children: &SecondaryMap<Id, Vec<Id>>,
        child_ids: &[Id],
        limits: &[Limit],
        available_space: PhysicalSizeLimit,
        horizontal: bool,
        gap: i32,
        drop_empty: bool,
        units: Units,
        context: &mut Widget::Context,
    ) -> (PhysicalSize, Vec<ChildMeasurement<Id>>, i32) {
        let columns = limits.len();
        let mut longest = 0;
        let mut row_sizes = vec![0; child_ids.len().div_ceil(columns)];
        let mut measured = Vec::with_capacity(child_ids.len());
        for (index, child_id) in child_ids.iter().enumerate() {
            let limit = available_space.with_axis(horizontal, limits[index % columns]);
            let dropped = drop_empty && limits[index % columns] == Limit::Max(0);
            let size = if dropped {
                PhysicalSize::zero()
            } else {
                measure_node(nodes, children, *child_id, limit, units, context)
            };
            longest = longest.max(length(size, horizontal));
            let row_size = &mut row_sizes[index / columns];
            *row_size = length(size, !horizontal).max(*row_size);
            measured.push(ChildMeasurement {
                id: *child_id,
                limit,
                size,
                dropped,
            });
        }
        let cross_size = row_sizes.iter().sum::<i32>() + gaps(gap, row_sizes.len());
        let mut size = PhysicalSize::zero();
        set_length(&mut size, !horizontal, cross_size);
        (size, measured, longest)
    }
    /// The widths of the columns of `id`, a grid of [`Columns::Custom`], in `space`.
    fn custom_columns<Id: Key, Widget: LayoutWidget>(
        nodes: &mut SlotMap<Id, Node<Id, Widget>>,
        id: Id,
        space: Limit,
        context: &mut Widget::Context,
    ) -> Vec<i32> {
        let widths = match nodes[id].widget.as_mut() {
            Some(widget) => widget.column_widths(space, context),
            None => Vec::new(),
        };
        if widths.is_empty() {
            return vec![space.bound().unwrap_or(0)];
        }
        widths.into_iter().map(|width| width.max(0)).collect()
    }
    /// The widths of `columns` equal columns, `gap` apart, that fill `space`: they differ by at most a pixel.
    fn equal_columns(space: i32, gap: i32, columns: usize) -> Vec<i32> {
        let space = (space - gaps(gap, columns)).max(0) as i64;
        let start = |column: usize| (space * column as i64 / columns as i64) as i32;
        (0..columns).map(|column| start(column + 1) - start(column)).collect()
    }
    /// How many columns `cell` pixels wide, `gap` apart, fit in `space`: at least one, at most `count`, and `count` if
    /// the space is unbounded or the columns take no space.
    fn fill_count(space: Limit, cell: i32, gap: i32, count: usize) -> usize {
        match space {
            Limit::Max(space) if cell + gap > 0 => (((space + gap) / (cell + gap)).max(1) as usize).min(count),
            _ => count,
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn layout<Id: Key, Widget: LayoutWidget>(
        nodes: &mut SlotMap<Id, Node<Id, Widget>>,
        children: &SecondaryMap<Id, Vec<Id>>,
        id: Id,
        mut rect: PhysicalRect,
        columns: Columns,
        measured: &[ChildMeasurement<Id>],
        units: Units,
        context: &mut Widget::Context,
    ) -> BoolVector2D {
        if measured.is_empty() {
            return BoolVector2D { x: false, y: false };
        }
        let style = &nodes[id].style;
        let direction = style.direction;
        let horizontal = direction.horizontal();
        let main_align = style.main_align;
        let cross_align = style.cross_align;
        let gap = nodes[id].metrics.gap;
        // Only columns as wide as their children can grow: filled and equal columns are all the same.
        let fixed = matches!(columns, Columns::Fixed(_) | Columns::Fitted { .. });
        let filled = matches!(columns, Columns::Fill);
        let custom = matches!(columns, Columns::Custom);
        let (columns, column_sizes) = match columns {
            Columns::Fixed(columns) => {
                let columns = columns.min(measured.len());
                (columns, Self::column_sizes(measured, columns, horizontal))
            }
            Columns::Fitted { columns, .. } => {
                let columns = columns.min(measured.len());
                (columns, Self::fitted_sizes(measured, columns, horizontal))
            }
            Columns::Equal(columns) => (
                columns,
                Self::equal_columns(length(rect.size, horizontal), gap, columns),
            ),
            Columns::Custom => {
                let space = Limit::Max(length(rect.size, horizontal));
                let widths = Self::custom_columns(nodes, id, space, context);
                (widths.len(), widths)
            }
            Columns::Fill => {
                // Worked out again from the width the grid is given, which may be more than it was measured in.
                let cell = measured
                    .iter()
                    .map(|child| length(child.size, horizontal))
                    .max()
                    .unwrap_or(0);
                let columns = Self::fill_count(Limit::Max(length(rect.size, horizontal)), cell, gap, measured.len());
                (columns, vec![cell; columns])
            }
        };
        let rows = measured.len().div_ceil(columns);
        // The column and row sizes are found again from the measured sizes, rather than stored while measuring, so
        // that each child's measured size stays the size it asked for. With a fixed number of columns, or of
        // equal ones, each row is as tall as its tallest child; filled rows are all as tall as the tallest child, like
        // their columns.
        let mut row_sizes = vec![0; rows];
        for (index, child) in measured.iter().enumerate() {
            let row = if filled { 0 } else { index / columns };
            row_sizes[row] = row_sizes[row].max(length(child.size, !horizontal));
        }
        if filled {
            row_sizes = vec![row_sizes[0]; rows];
        }
        let used = column_sizes.iter().sum::<i32>() + gaps(gap, columns);
        let free = length(rect.size, horizontal) - used;
        let grow_count = measured
            .iter()
            .take(columns)
            .filter(|child| fixed && nodes[child.id].style.grow)
            .count() as i32;
        let mut grow_space = GrowSpace::new(free.max(0), grow_count.max(1));
        if grow_count == 0 {
            align_run(&mut rect, direction, main_align, free);
        }
        let main_placement = Placement {
            stretch: true,
            align: main_align,
            reversed: direction.reversed(),
        };
        let rows_size = row_sizes.iter().sum::<i32>() + gaps(gap, rows);
        // Equal and custom columns may be more than the children.
        for (column, column_size) in column_sizes.into_iter().enumerate().take(measured.len()) {
            let mut column_length = column_size;
            if fixed && nodes[measured[column].id].style.grow {
                column_length += grow_space.next();
            }
            let mut cell = direction.layout_area(&mut rect, column_length, gap);
            for (row, child) in measured[column..].iter().step_by(columns).enumerate() {
                let row_size = row_sizes[row];
                if horizontal {
                    cell.size.height = row_size;
                } else {
                    cell.size.width = row_size;
                }
                let node = &nodes[child.id];
                let cross_placement = Placement::cross(&node.style, cross_align);
                let (h, v) = by_axis(main_placement, cross_placement, horizontal);
                let mut size = child.size;
                if custom {
                    // The columns line up with those of other nodes, whatever is in them.
                    let fitting = length(size, horizontal).min(column_length);
                    set_length(&mut size, horizontal, fitting);
                }
                let child_rect = place_child(node, size, cell, h, v);
                if !child.dropped {
                    layout_node(nodes, children, child.id, child_rect, Some(child.limit), units, context);
                }
                if horizontal {
                    cell.origin.y += row_size + gap;
                } else {
                    cell.origin.x += row_size + gap;
                }
            }
        }
        let main_overflow = free < 0;
        let cross_overflow = rows_size > length(rect.size, !horizontal);
        let (x, y) = if horizontal {
            (main_overflow, cross_overflow)
        } else {
            (cross_overflow, main_overflow)
        };
        BoolVector2D { x, y }
    }
}

/// The content of a [`Layout::Scroll`], its header and its scrollbars, of the node's children in `measured`.
struct ScrollParts {
    header: Option<usize>,
    content: usize,
    vertical: Option<usize>,
    horizontal: Option<usize>,
}

impl ScrollParts {
    /// The parts of `measured`: the content is the first child that scrolls, after a header if there is one, then come
    /// a vertical scrollbar if it scrolls vertically and a horizontal one if it scrolls horizontally. `None` if there
    /// are no children.
    fn of<Id: Key, Widget>(nodes: &SlotMap<Id, Node<Id, Widget>>, measured: &[ChildMeasurement<Id>]) -> Option<Self> {
        let scrolls = |child: &ChildMeasurement<Id>| nodes[child.id].style.overflow.any();
        let content = measured.iter().position(scrolls).unwrap_or(0);
        let overflow = nodes[measured.get(content)?.id].style.overflow;
        let mut bars = content + 1..measured.len();
        let vertical = if overflow.y { bars.next() } else { None };
        let horizontal = if overflow.x { bars.next() } else { None };
        Some(ScrollParts {
            header: content.checked_sub(1),
            content,
            vertical,
            horizontal,
        })
    }
}

pub struct ScrollLayout;

impl ScrollLayout {
    /// Measures the content in `available_space` less the scrollbars it needs, adding a scrollbar for each axis along
    /// which the content's children don't fit, until that settles.
    pub fn measure<Id: Key, Widget: LayoutWidget>(
        nodes: &mut SlotMap<Id, Node<Id, Widget>>,
        children: &SecondaryMap<Id, Vec<Id>>,
        id: Id,
        available_space: PhysicalSizeLimit,
        units: Units,
        context: &mut Widget::Context,
    ) -> (PhysicalSize, Vec<ChildMeasurement<Id>>) {
        let mut measured: Vec<ChildMeasurement<Id>> = participating(nodes, children, id)
            .into_iter()
            .map(|child_id| ChildMeasurement {
                id: child_id,
                limit: available_space,
                size: PhysicalSize::zero(),
                dropped: true,
            })
            .collect();
        let Some(parts) = ScrollParts::of(nodes, &measured) else {
            return (PhysicalSize::zero(), measured);
        };
        // The header is measured first, since the content gets the height it leaves.
        let whole_space = available_space;
        let mut available_space = available_space;
        if let Some(index) = parts.header {
            let child = &mut measured[index];
            child.size = measure_node(nodes, children, child.id, available_space, units, context);
            available_space = available_space.shrink(PhysicalSize::new(0, child.size.height));
        }
        // A scrollbar's thickness is what it measures across its axis.
        let mut thickness = PhysicalSize::zero();
        for (bar, vertical) in [(parts.vertical, true), (parts.horizontal, false)] {
            if let Some(index) = bar {
                let child = &mut measured[index];
                child.size = measure_node(nodes, children, child.id, whole_space, units, context);
                if vertical {
                    thickness.width = child.size.width;
                } else {
                    thickness.height = child.size.height;
                }
            }
        }
        let content_id = measured[parts.content].id;
        let scrolls = BoolVector2D {
            x: parts.horizontal.is_some(),
            y: parts.vertical.is_some(),
        };
        let mut attempt = |nodes: &mut SlotMap<Id, Node<Id, Widget>>, shown: BoolVector2D| {
            Self::attempt(
                nodes,
                children,
                content_id,
                available_space,
                thickness,
                scrolls,
                shown,
                units,
                context,
            )
        };
        // The scrollbars shown in the last layout are kept while that is still consistent: the content overflows
        // beside each shown one, and fits along the axis of each hidden one. Content at the edge keeps its scrollbar,
        // and the content of a long list is measured once rather than twice, at the width it had without one.
        // Not vertically if the node is as tall as its content: it may be as wide as that too, without a scrollbar, and
        // beside one its text would wrap and overflow, so a scrollbar that isn't needed would stay.
        let fits_height = nodes[content_id].style.overflow_fits.y;
        let last = |index: Option<usize>| index.is_some_and(|index| !nodes[measured[index].id].area.dropped);
        let mut shown = BoolVector2D {
            x: last(parts.horizontal),
            y: !fits_height && last(parts.vertical),
        };
        let mut settled = None;
        for _ in 0..3 {
            let (limit, size, overflows) = attempt(nodes, shown);
            if overflows == shown {
                settled = Some((limit, size));
                break;
            }
            shown = overflows;
        }
        // Otherwise, from no scrollbars, adding one for each axis that overflows until that settles, at most twice.
        let (limit, size) = match settled {
            Some(settled) => settled,
            None => {
                shown = BoolVector2D { x: false, y: false };
                loop {
                    let (limit, size, overflows) = attempt(nodes, shown);
                    let next = shown.or(overflows);
                    if next == shown {
                        break (limit, size);
                    }
                    shown = next;
                }
            }
        };
        let content = &mut measured[parts.content];
        content.limit = limit;
        content.size = size;
        content.dropped = false;
        if let Some(index) = parts.vertical {
            measured[index].dropped = !shown.y;
        }
        if let Some(index) = parts.horizontal {
            measured[index].dropped = !shown.x;
        }
        let mut size = size;
        if let Some(index) = parts.header {
            let header = &mut measured[index];
            header.limit = PhysicalSizeLimit::new(limit.width, whole_space.height);
            header.size = measure_node(nodes, children, header.id, header.limit, units, context);
            header.dropped = false;
            size.width = size.width.max(header.size.width);
            size.height += header.size.height;
        }
        let shown_thickness = |index: Option<usize>| index.filter(|index| !measured[*index].dropped);
        if let Some(index) = shown_thickness(parts.vertical) {
            size.width += thickness.width;
            size.height = size.height.max(measured[index].size.height);
        }
        if let Some(index) = shown_thickness(parts.horizontal) {
            size.height += thickness.height;
            size.width = size.width.max(measured[index].size.width);
        }
        (size, measured)
    }
    /// Measures the content in `available_space` less the scrollbars in `shown`, `thickness` thick, and returns the
    /// space it was measured in, its size, and along which of the axes in `scrolls` its children overflow.
    #[allow(clippy::too_many_arguments)]
    fn attempt<Id: Key, Widget: LayoutWidget>(
        nodes: &mut SlotMap<Id, Node<Id, Widget>>,
        children: &SecondaryMap<Id, Vec<Id>>,
        content: Id,
        available_space: PhysicalSizeLimit,
        thickness: PhysicalSize,
        scrolls: BoolVector2D,
        shown: BoolVector2D,
        units: Units,
        context: &mut Widget::Context,
    ) -> (PhysicalSizeLimit, PhysicalSize, BoolVector2D) {
        let reserved = PhysicalSize::new(
            if shown.y { thickness.width } else { 0 },
            if shown.x { thickness.height } else { 0 },
        );
        let limit = available_space.shrink(reserved);
        let size = measure_node(nodes, children, content, limit, units, context);
        let node = &nodes[content];
        // What the content's children measured, against the space its content box had.
        let children_size = node
            .measurements
            .last()
            .map_or(PhysicalSize::zero(), |measurement| measurement.children_size);
        let space = node.metrics.content_space(limit);
        let overflows = |length: i32, limit: Limit| limit.bound().is_some_and(|bound| length > bound);
        let overflows = BoolVector2D {
            x: scrolls.x && overflows(children_size.width, space.width),
            y: scrolls.y && overflows(children_size.height, space.height),
        };
        (limit, size, overflows)
    }
    /// Places the content in `rect` less the shown scrollbars, and the scrollbars along its end and bottom.
    #[allow(clippy::too_many_arguments)]
    pub fn layout<Id: Key, Widget: LayoutWidget>(
        nodes: &mut SlotMap<Id, Node<Id, Widget>>,
        children: &SecondaryMap<Id, Vec<Id>>,
        _id: Id,
        rect: PhysicalRect,
        measured: &[ChildMeasurement<Id>],
        units: Units,
        context: &mut Widget::Context,
    ) -> BoolVector2D {
        let Some(parts) = ScrollParts::of(nodes, measured) else {
            return BoolVector2D { x: false, y: false };
        };
        let shown = |index: Option<usize>| index.map(|index| &measured[index]).filter(|child| !child.dropped);
        let (vertical, horizontal) = (shown(parts.vertical), shown(parts.horizontal));
        let width = vertical.map_or(0, |bar| bar.size.width);
        let height = horizontal.map_or(0, |bar| bar.size.height);
        let content = &measured[parts.content];
        let mut content_rect = PhysicalRect::new(rect.origin, rect.size - PhysicalSize::new(width, height));
        if let Some(header) = shown(parts.header) {
            let header_height = header.size.height.min(content_rect.height());
            let header_rect = PhysicalRect::new(rect.origin, size2(content_rect.width(), header_height));
            layout_node(
                nodes,
                children,
                header.id,
                header_rect,
                Some(header.limit),
                units,
                context,
            );
            content_rect.origin.y += header_height;
            content_rect.size.height -= header_height;
        }
        layout_node(
            nodes,
            children,
            content.id,
            content_rect,
            Some(content.limit),
            units,
            context,
        );
        if let Some(bar) = vertical {
            let bar_rect = PhysicalRect::new(
                point2(rect.max_x() - width, rect.min_y()),
                size2(width, rect.height() - height),
            );
            layout_node(nodes, children, bar.id, bar_rect, Some(bar.limit), units, context);
        }
        if let Some(bar) = horizontal {
            let bar_rect = PhysicalRect::new(
                point2(rect.min_x(), rect.max_y() - height),
                size2(rect.width() - width, height),
            );
            layout_node(nodes, children, bar.id, bar_rect, Some(bar.limit), units, context);
        }
        BoolVector2D {
            x: content.size.width > content_rect.width(),
            y: content.size.height > content_rect.height(),
        }
    }
}
