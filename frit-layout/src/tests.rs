//! Unit tests for measuring and layout.

use euclid::BoolVector2D;
use slotmap::DefaultKey;

use crate::*;

/// A widget with a fixed intrinsic size, which records what layout told it.
#[derive(Default)]
struct Fixed {
    size: PhysicalSize,
    /// The `available_space` of the last `measure` call.
    available: Option<PhysicalSizeLimit>,
    /// The content rect of the last `layout` call.
    laid_out: Option<PhysicalRect>,
    /// If set, the widget fits in less width than `size`, down to this, like a label that ellipsizes.
    shrinks_to: Option<i32>,
    /// How wide it is where it has less space than its size, whatever that space is, as text that wraps can be.
    wraps_to: Option<i32>,
    /// How many times it was measured.
    measures: usize,
    /// The widths it gives its columns in unbounded space. In less, the first gives way.
    columns: Vec<i32>,
}

impl LayoutWidget for Fixed {
    type Context = ();
    fn measure(&mut self, available_space: PhysicalSizeLimit, _context: &mut ()) -> PhysicalSize {
        self.available = Some(available_space);
        self.measures += 1;
        if let (Some(length), Some(width)) = (self.wraps_to, available_space.width.bound())
            && width < self.size.width
        {
            return PhysicalSize::new(length, self.size.height);
        }
        match (self.shrinks_to, available_space.width.bound()) {
            (Some(min), Some(width)) => PhysicalSize::new(width.clamp(min, self.size.width), self.size.height),
            _ => self.size,
        }
    }
    fn layout(&mut self, area: &Area, _context: &mut ()) {
        self.laid_out = Some(area.content_rect);
    }
    fn column_widths(&mut self, width: Limit, _context: &mut ()) -> Vec<i32> {
        let mut widths = self.columns.clone();
        if let Limit::Max(width) = width {
            widths[0] += width - self.columns.iter().sum::<i32>();
        }
        widths
    }
}

type Id = DefaultKey;

#[derive(Default)]
struct Tree {
    nodes: SlotMap<Id, Node<Id, Fixed>>,
    children: SecondaryMap<Id, Vec<Id>>,
}

impl Tree {
    fn node(style: TestStyle, widget: Option<Fixed>) -> Node<Id, Fixed> {
        let mut node = Node::new(style.style, widget);
        node.gap = style.gap;
        node.margin = style.margin;
        node.padding = style.padding;
        node
    }
    fn container(&mut self, style: TestStyle, children: &[Id]) -> Id {
        let id = self.nodes.insert(Self::node(style, None));
        self.children.insert(id, children.to_vec());
        id
    }
    fn leaf_with(&mut self, style: TestStyle, width: i32, height: i32) -> Id {
        let widget = Fixed {
            size: PhysicalSize::new(width, height),
            ..Default::default()
        };
        self.nodes.insert(Self::node(style, Some(widget)))
    }
    /// A leaf `width` wide that shrinks with `shrink`, down to `shrinks_to` wide if it is squeezed.
    fn shrinking_leaf(&mut self, shrink: Shrink, width: i32, shrinks_to: i32) -> Id {
        let widget = Fixed {
            size: PhysicalSize::new(width, 10),
            shrinks_to: Some(shrinks_to),
            ..Default::default()
        };
        self.nodes
            .insert(Self::node(style(|s| s.shrink = shrink), Some(widget)))
    }
    fn leaf(&mut self, width: i32, height: i32) -> Id {
        self.leaf_with(TestStyle::default(), width, height)
    }
    /// Measures and lays out `root` filling a `width` × `height` area at the origin, at 100% scale.
    fn layout(&mut self, root: Id, width: i32, height: i32) {
        self.layout_at(root, width, height, 1.0);
    }
    /// Measures and lays out `root` filling a `width` × `height` area at the origin, at `scale`.
    fn layout_at(&mut self, root: Id, width: i32, height: i32, scale: f32) {
        self.layout_with(
            root,
            width,
            height,
            Units::new(ScaleFactor::new(scale), GridScale::identity()),
        );
    }
    /// Measures and lays out `root` filling a `width` × `height` area at the origin, with `units`.
    fn layout_with(&mut self, root: Id, width: i32, height: i32, units: Units) {
        measure_and_layout(
            &mut self.nodes,
            &self.children,
            root,
            rect(0, 0, width, height),
            false,
            units,
            &mut (),
        );
    }
    fn area(&self, id: Id) -> &Area {
        &self.nodes[id].area
    }
    /// The content rect of `id`.
    fn rect(&self, id: Id) -> PhysicalRect {
        self.area(id).content_rect
    }
    fn widget(&self, id: Id) -> &Fixed {
        self.nodes[id].widget.as_ref().unwrap()
    }
}

fn rect(x: i32, y: i32, width: i32, height: i32) -> PhysicalRect {
    PhysicalRect::new(PhysicalPoint::new(x, y), PhysicalSize::new(width, height))
}

/// A [`Style`], with the node's own spacing, which tests set alongside it.
#[derive(Default)]
struct TestStyle {
    style: Style,
    gap: u32,
    margin: LogicalSideOffsets,
    padding: LogicalSideOffsets,
}

impl std::ops::Deref for TestStyle {
    type Target = Style;
    fn deref(&self) -> &Style {
        &self.style
    }
}
impl std::ops::DerefMut for TestStyle {
    fn deref_mut(&mut self) -> &mut Style {
        &mut self.style
    }
}

fn style(f: impl FnOnce(&mut TestStyle)) -> TestStyle {
    let mut style = TestStyle::default();
    f(&mut style);
    style
}

/// A root of 100 × 50 with a 20 × 10 and a 30 × 10 child, laid out with `root_style`. Returns the tree, the root and
/// the children.
fn two_children(root_style: TestStyle) -> (Tree, Id, Id, Id) {
    let mut tree = Tree::default();
    let a = tree.leaf(20, 10);
    let b = tree.leaf(30, 10);
    let root = tree.container(root_style, &[a, b]);
    tree.layout(root, 100, 50);
    (tree, root, a, b)
}

// Box layout: directions

#[test]
fn row() {
    let (tree, _, a, b) = two_children(style(|s| s.gap = 5));
    // The default cross alignment is `Stretch`.
    assert_eq!(tree.rect(a), rect(0, 0, 20, 50));
    assert_eq!(tree.rect(b), rect(25, 0, 30, 50));
}

#[test]
fn column() {
    let (tree, _, a, b) = two_children(style(|s| {
        s.direction = Direction::Column;
        s.gap = 5;
    }));
    assert_eq!(tree.rect(a), rect(0, 0, 100, 10));
    assert_eq!(tree.rect(b), rect(0, 15, 100, 10));
}

#[test]
fn row_reverse() {
    let (tree, _, a, b) = two_children(style(|s| {
        s.direction = Direction::RowReverse;
        s.gap = 5;
    }));
    assert_eq!(tree.rect(a), rect(80, 0, 20, 50));
    assert_eq!(tree.rect(b), rect(45, 0, 30, 50));
}

#[test]
fn column_reverse() {
    let (tree, _, a, b) = two_children(style(|s| {
        s.direction = Direction::ColumnReverse;
        s.gap = 5;
    }));
    assert_eq!(tree.rect(a), rect(0, 40, 100, 10));
    assert_eq!(tree.rect(b), rect(0, 25, 100, 10));
}

#[test]
fn box_measured_size() {
    let (tree, root, a, _) = two_children(style(|s| s.gap = 4));
    assert_eq!(tree.area(root).measured_size, PhysicalSize::new(54, 10));
    assert_eq!(tree.area(a).measured_size, PhysicalSize::new(20, 10));

    let (tree, root, _, _) = two_children(style(|s| {
        s.direction = Direction::Column;
        s.gap = 4;
    }));
    assert_eq!(tree.area(root).measured_size, PhysicalSize::new(30, 24));
}

// Box layout: alignment

fn main_aligned(direction: Direction, main_align: Align, width: i32) -> (PhysicalRect, PhysicalRect) {
    let mut tree = Tree::default();
    let a = tree.leaf(20, 10);
    let b = tree.leaf(30, 10);
    let root = tree.container(
        style(|s| {
            s.direction = direction;
            s.main_align = main_align;
        }),
        &[a, b],
    );
    tree.layout(root, width, 50);
    (tree.rect(a), tree.rect(b))
}

#[test]
fn main_align_row() {
    // 50 pixels are free.
    assert_eq!(
        main_aligned(Direction::Row, Align::Start, 100),
        (rect(0, 0, 20, 50), rect(20, 0, 30, 50))
    );
    // `Stretch` packs the children at the start, like `Start`.
    assert_eq!(
        main_aligned(Direction::Row, Align::Stretch, 100),
        (rect(0, 0, 20, 50), rect(20, 0, 30, 50))
    );
    assert_eq!(
        main_aligned(Direction::Row, Align::End, 100),
        (rect(50, 0, 20, 50), rect(70, 0, 30, 50))
    );
    assert_eq!(
        main_aligned(Direction::Row, Align::Center, 100),
        (rect(25, 0, 20, 50), rect(45, 0, 30, 50))
    );
    // With 51 free pixels, the odd pixel goes after the children.
    assert_eq!(
        main_aligned(Direction::Row, Align::Center, 101),
        (rect(25, 0, 20, 50), rect(45, 0, 30, 50))
    );
}

#[test]
fn main_align_column() {
    let aligned = |align| {
        let mut tree = Tree::default();
        let a = tree.leaf(20, 10);
        let b = tree.leaf(30, 10);
        let root = tree.container(
            style(|s| {
                s.direction = Direction::Column;
                s.main_align = align;
            }),
            &[a, b],
        );
        tree.layout(root, 100, 50);
        (tree.rect(a).min_y(), tree.rect(b).min_y())
    };
    assert_eq!(aligned(Align::Start), (0, 10));
    assert_eq!(aligned(Align::Stretch), (0, 10));
    assert_eq!(aligned(Align::End), (30, 40));
    assert_eq!(aligned(Align::Center), (15, 25));
}

#[test]
fn main_align_reverse() {
    // In a reverse direction, the main axis runs from right to left, so `End` packs the children at the left.
    assert_eq!(
        main_aligned(Direction::RowReverse, Align::Start, 100),
        (rect(80, 0, 20, 50), rect(50, 0, 30, 50))
    );
    assert_eq!(
        main_aligned(Direction::RowReverse, Align::End, 100),
        (rect(30, 0, 20, 50), rect(0, 0, 30, 50))
    );
    assert_eq!(
        main_aligned(Direction::RowReverse, Align::Center, 100),
        (rect(55, 0, 20, 50), rect(25, 0, 30, 50))
    );
}

fn cross_aligned(direction: Direction, cross_align: Align, height: i32) -> PhysicalRect {
    let mut tree = Tree::default();
    let a = tree.leaf(20, 10);
    let root = tree.container(
        style(|s| {
            s.direction = direction;
            s.cross_align = cross_align;
        }),
        &[a],
    );
    tree.layout(root, 100, height);
    tree.rect(a)
}

#[test]
fn cross_align_row() {
    assert_eq!(cross_aligned(Direction::Row, Align::Stretch, 50), rect(0, 0, 20, 50));
    assert_eq!(cross_aligned(Direction::Row, Align::Start, 50), rect(0, 0, 20, 10));
    assert_eq!(cross_aligned(Direction::Row, Align::End, 50), rect(0, 40, 20, 10));
    assert_eq!(cross_aligned(Direction::Row, Align::Center, 50), rect(0, 20, 20, 10));
    // With 41 free pixels, the odd pixel goes after the child.
    assert_eq!(cross_aligned(Direction::Row, Align::Center, 51), rect(0, 20, 20, 10));
}

#[test]
fn cross_align_column() {
    assert_eq!(
        cross_aligned(Direction::Column, Align::Stretch, 50),
        rect(0, 0, 100, 10)
    );
    assert_eq!(cross_aligned(Direction::Column, Align::Start, 50), rect(0, 0, 20, 10));
    assert_eq!(cross_aligned(Direction::Column, Align::End, 50), rect(80, 0, 20, 10));
    assert_eq!(cross_aligned(Direction::Column, Align::Center, 50), rect(40, 0, 20, 10));
}

#[test]
fn cross_align_reverse() {
    assert_eq!(
        cross_aligned(Direction::RowReverse, Align::End, 50),
        rect(80, 40, 20, 10)
    );
    assert_eq!(
        cross_aligned(Direction::ColumnReverse, Align::End, 50),
        rect(80, 40, 20, 10)
    );
}

// Box layout: grow

#[test]
fn grow_takes_free_space() {
    let mut tree = Tree::default();
    let a = tree.leaf_with(style(|s| s.grow = true), 20, 10);
    let b = tree.leaf(30, 10);
    let root = tree.container(TestStyle::default(), &[a, b]);
    tree.layout(root, 100, 50);
    assert_eq!(tree.rect(a), rect(0, 0, 70, 50));
    assert_eq!(tree.rect(b), rect(70, 0, 30, 50));
}

#[test]
fn grow_shares_free_space_equally() {
    let mut tree = Tree::default();
    let a = tree.leaf_with(style(|s| s.grow = true), 20, 10);
    let b = tree.leaf_with(style(|s| s.grow = true), 30, 10);
    let root = tree.container(style(|s| s.gap = 10), &[a, b]);
    tree.layout(root, 100, 50);
    // 40 pixels are free after the children and the gap, and each child gets 20.
    assert_eq!(tree.rect(a), rect(0, 0, 40, 50));
    assert_eq!(tree.rect(b), rect(50, 0, 50, 50));
}

#[test]
fn grow_overrides_main_align() {
    let mut tree = Tree::default();
    let a = tree.leaf_with(style(|s| s.grow = true), 20, 10);
    let b = tree.leaf(30, 10);
    let root = tree.container(style(|s| s.main_align = Align::End), &[a, b]);
    tree.layout(root, 100, 50);
    assert_eq!(tree.rect(a), rect(0, 0, 70, 50));
}

#[test]
fn grow_in_column_and_reverse() {
    let mut tree = Tree::default();
    let a = tree.leaf_with(style(|s| s.grow = true), 20, 10);
    let b = tree.leaf(30, 10);
    let root = tree.container(style(|s| s.direction = Direction::ColumnReverse), &[a, b]);
    tree.layout(root, 100, 50);
    assert_eq!(tree.rect(a), rect(0, 10, 100, 40));
    assert_eq!(tree.rect(b), rect(0, 0, 100, 10));
}

#[test]
fn grow_distributes_remainder_pixels() {
    let mut tree = Tree::default();
    let children: Vec<_> = (0..3)
        .map(|_| tree.leaf_with(style(|s| s.grow = true), 10, 10))
        .collect();
    let root = tree.container(TestStyle::default(), &children);
    tree.layout(root, 100, 50);
    // 70 free pixels don't divide by 3. None may be lost, and the children may differ by at most one pixel.
    let widths: Vec<_> = children.iter().map(|c| tree.rect(*c).width()).collect();
    assert_eq!(widths.iter().sum::<i32>(), 100, "{widths:?}");
    assert!(widths.iter().all(|w| *w == 33 || *w == 34), "{widths:?}");
    assert_eq!(tree.rect(children[2]).max_x(), 100);
}

// Size constraints and the box model

#[test]
fn min_size() {
    let mut tree = Tree::default();
    let a = tree.leaf_with(style(|s| s.min_size = Size::new(40, 30)), 20, 10);
    let empty = tree.container(style(|s| s.min_size = Size::new(15, 5)), &[]);
    let root = tree.container(style(|s| s.cross_align = Align::Start), &[a, empty]);
    tree.layout(root, 100, 50);
    assert_eq!(tree.area(a).measured_size, PhysicalSize::new(40, 30));
    assert_eq!(tree.rect(a), rect(0, 0, 40, 30));
    assert_eq!(tree.rect(empty), rect(40, 0, 15, 5));
}

#[test]
fn max_size() {
    let mut tree = Tree::default();
    let a = tree.leaf_with(
        style(|s| {
            s.max_size = Size::new(15, 5).into();
            s.padding = LogicalSideOffsets::new_all_same(2);
        }),
        20,
        10,
    );
    let root = tree.container(style(|s| s.cross_align = Align::Start), &[a]);
    tree.layout(root, 100, 50);
    // The content box is clamped, then the padding is added.
    assert_eq!(tree.area(a).measured_size, PhysicalSize::new(19, 9));
    assert_eq!(tree.rect(a), rect(2, 2, 15, 5));
    // The widget is offered at most the maximum size.
    assert_eq!(tree.widget(a).available, Some(PhysicalSize::new(15, 5).into()));
}

#[test]
fn max_size_limits_children() {
    let mut tree = Tree::default();
    let a = tree.leaf(80, 10);
    let parent = tree.container(
        style(|s| s.max_size = SizeLimit::new(Limit::Max(50), Limit::Unbounded)),
        &[a],
    );
    let root = tree.container(style(|s| s.cross_align = Align::Start), &[parent]);
    tree.layout(root, 100, 50);
    assert_eq!(tree.area(parent).measured_size, PhysicalSize::new(50, 10));
    assert_eq!(tree.area(parent).children_size, PhysicalSize::new(80, 10));
}

#[test]
fn margin_border_padding() {
    let mut tree = Tree::default();
    let root = tree.leaf_with(
        style(|s| {
            s.margin = LogicalSideOffsets::new_all_same(1);
            s.padding = LogicalSideOffsets::new_all_same(3);
        }),
        20,
        10,
    );
    tree.nodes[root].border = LogicalSideOffsets::new_all_same(2);
    tree.layout(root, 100, 50);
    assert_eq!(tree.area(root).measured_size, PhysicalSize::new(32, 22));
    assert_eq!(tree.rect(root), rect(6, 6, 88, 38));
    assert_eq!(tree.area(root).background_rect, rect(3, 3, 94, 44));
    // The widget is offered the space inside the box.
    assert_eq!(tree.widget(root).available, Some(PhysicalSize::new(88, 38).into()));
}

#[test]
fn uneven_offsets() {
    let mut tree = Tree::default();
    let root = tree.leaf_with(
        style(|s| {
            s.margin = LogicalSideOffsets::new(1, 2, 3, 4);
            s.padding = LogicalSideOffsets::new(5, 6, 7, 8);
        }),
        20,
        10,
    );
    tree.layout(root, 100, 50);
    // `LogicalSideOffsets::new` takes top, right, bottom, left.
    assert_eq!(tree.rect(root), rect(12, 6, 80, 34));
    assert_eq!(tree.area(root).background_rect, rect(4, 1, 94, 46));
}

#[test]
fn margin_separates_siblings() {
    let mut tree = Tree::default();
    let a = tree.leaf_with(style(|s| s.margin = LogicalSideOffsets::new_all_same(5)), 20, 10);
    let b = tree.leaf(30, 10);
    let root = tree.container(style(|s| s.cross_align = Align::Start), &[a, b]);
    tree.layout(root, 100, 50);
    assert_eq!(tree.rect(a), rect(5, 5, 20, 10));
    assert_eq!(tree.rect(b), rect(30, 0, 30, 10));
}

// Overflow

#[test]
fn overflow() {
    let mut tree = Tree::default();
    let children: Vec<_> = (0..3).map(|_| tree.leaf(20, 40)).collect();
    let scroll = tree.container(
        style(|s| {
            s.direction = Direction::Column;
            s.cross_align = Align::Start;
            s.overflow = BoolVector2D { x: false, y: true };
        }),
        &children,
    );
    // The root stretches the scroll area to its height. Otherwise it would get its measured height, which is zero on
    // the overflowing axis, and be hidden.
    let root = tree.container(TestStyle::default(), &[scroll]);
    tree.layout(root, 100, 50);
    assert_eq!(tree.rect(scroll), rect(0, 0, 20, 50));
    // On the overflowing axis, the children don't count towards the measured size, but do count towards
    // `children_size`.
    assert_eq!(tree.area(scroll).measured_size, PhysicalSize::new(20, 0));
    assert_eq!(tree.area(scroll).children_size, PhysicalSize::new(20, 120));
    // Children are measured with unbounded space on that axis, and laid out past the end of the parent.
    assert_eq!(tree.widget(children[0]).available.unwrap().height, Limit::Unbounded);
    assert_eq!(tree.rect(children[2]), rect(0, 80, 20, 40));
}

// Shrinking

#[test]
fn squeeze_shortens_the_longest_children_first() {
    let mut tree = Tree::default();
    let a = tree.shrinking_leaf(Shrink::Squeeze, 20, 0);
    let b = tree.shrinking_leaf(Shrink::Squeeze, 60, 0);
    let c = tree.shrinking_leaf(Shrink::Squeeze, 50, 0);
    let root = tree.container(style(|s| s.gap = 5), &[a, b, c]);
    tree.layout(root, 111, 50);
    // 130 wide with 10 of gaps, in 111: the 20 keeps its width, and the other two share 81, the first getting the
    // odd pixel.
    assert_eq!(tree.rect(a), rect(0, 0, 20, 50));
    assert_eq!(tree.rect(b), rect(25, 0, 41, 50));
    assert_eq!(tree.rect(c), rect(71, 0, 40, 50));
    assert_eq!(tree.area(root).measured_size, PhysicalSize::new(111, 10));
    assert!(!tree.area(root).overflowed);
    // Only the squeezed children are measured again.
    assert_eq!(tree.widget(a).measures, 1);
    assert_eq!(tree.widget(b).measures, 2);
}

#[test]
fn squeezed_children_keep_their_minimum_and_overflow() {
    let mut tree = Tree::default();
    let a = tree.leaf(40, 10);
    let b = tree.shrinking_leaf(Shrink::Squeeze, 60, 30);
    let root = tree.container(TestStyle::default(), &[a, b]);
    tree.layout(root, 60, 50);
    // Squeezed to 20, but it can't be less than 30.
    assert_eq!(tree.rect(b), rect(40, 0, 30, 50));
    assert!(tree.area(root).overflowed);
}

#[test]
fn a_squeezed_fixed_size_leaves_growing_children_their_minimum() {
    let mut tree = Tree::default();
    let grows = tree.leaf_with(
        style(|s| {
            s.grow = true;
            s.min_size = Size::new(30, 0);
        }),
        10,
        10,
    );
    let fixed = tree.leaf_with(style(|s| s.shrink = Shrink::Squeeze), 5, 10);
    tree.nodes[fixed].fixed_size = FixedSize::new(Some(60), None);
    tree.nodes[fixed].padding = LogicalSideOffsets::new(0, 2, 0, 2);
    let root = tree.container(TestStyle::default(), &[grows, fixed]);
    // Its size wherever there is room, though its content is smaller.
    tree.layout(root, 100, 50);
    assert_eq!(tree.rect(grows), rect(0, 0, 40, 50));
    assert_eq!(tree.rect(fixed), rect(42, 0, 56, 50));
    // Less than that where there isn't, down to nothing.
    tree.layout(root, 70, 50);
    assert_eq!(tree.rect(grows), rect(0, 0, 30, 50));
    assert_eq!(tree.rect(fixed), rect(32, 0, 36, 50));
    assert!(!tree.area(root).overflowed);
}

#[test]
fn nothing_shrinks_in_unbounded_space_or_when_it_fits() {
    let mut tree = Tree::default();
    let a = tree.shrinking_leaf(Shrink::Squeeze, 60, 0);
    let b = tree.shrinking_leaf(Shrink::Drop(0), 60, 0);
    let root = tree.container(TestStyle::default(), &[a, b]);
    let size = measure(
        &mut tree.nodes,
        &tree.children,
        root,
        PhysicalSizeLimit::UNBOUNDED,
        Units::identity(),
        &mut (),
    );
    assert_eq!(size, PhysicalSize::new(120, 10));
    tree.layout(root, 120, 50);
    assert_eq!(tree.rect(a), rect(0, 0, 60, 50));
    assert!(!tree.area(b).dropped);
}

#[test]
fn drop_removes_the_lowest_priorities_first() {
    // Breadcrumbs: the root and the current item are kept longest, then those nearest the current item.
    let mut tree = Tree::default();
    let items: Vec<_> = [2, 0, 0, 1, 2]
        .into_iter()
        .map(|priority| tree.shrinking_leaf(Shrink::Drop(priority), 20, 20))
        .collect();
    let root = tree.container(style(|s| s.gap = 5), &items);
    tree.layout(root, 80, 50);
    // 120 wide with gaps: dropping two makes it 70. Among equal priorities, the last goes first.
    let dropped: Vec<bool> = items.iter().map(|item| tree.area(*item).dropped).collect();
    assert_eq!(dropped, [false, true, true, false, false]);
    assert!(tree.area(items[1]).hidden);
    assert_eq!(tree.widget(items[1]).laid_out, None);
    assert_eq!(tree.rect(items[0]), rect(0, 0, 20, 50));
    assert_eq!(tree.rect(items[3]), rect(25, 0, 20, 50));
    assert_eq!(tree.rect(items[4]), rect(50, 0, 20, 50));
    assert_eq!(tree.area(root).measured_size, PhysicalSize::new(70, 10));
    assert!(!tree.area(root).overflowed);
    // Given room again, they come back.
    tree.layout(root, 120, 50);
    assert!(
        items
            .iter()
            .all(|item| !tree.area(*item).dropped && !tree.area(*item).hidden)
    );
    assert_eq!(tree.rect(items[4]), rect(100, 0, 20, 50));
}

#[test]
fn a_drop_indicator_shows_only_while_children_are_dropped() {
    // Breadcrumbs: the first and last items stay, and an indicator after the first stands for those dropped.
    let mut tree = Tree::default();
    let first = tree.leaf(20, 10);
    let indicator = tree.shrinking_leaf(Shrink::DropIndicator, 10, 10);
    let middle: Vec<_> = (1..=3)
        .map(|priority| tree.shrinking_leaf(Shrink::Drop(priority), 20, 20))
        .collect();
    let last = tree.leaf(20, 10);
    let children: Vec<_> = [first, indicator]
        .into_iter()
        .chain(middle.iter().copied())
        .chain([last])
        .collect();
    let root = tree.container(style(|s| s.gap = 5), &children);
    // Everything but the indicator fits: 120 wide with gaps.
    tree.layout(root, 120, 50);
    assert!(tree.area(indicator).dropped && tree.area(indicator).hidden);
    assert!(middle.iter().all(|item| !tree.area(*item).dropped));
    assert_eq!(tree.rect(middle[0]), rect(25, 0, 20, 50));
    // One pixel less: the indicator takes 15, so one item is dropped to make room for it.
    tree.layout(root, 119, 50);
    assert!(!tree.area(indicator).dropped && !tree.area(indicator).hidden);
    let dropped: Vec<bool> = middle.iter().map(|item| tree.area(*item).dropped).collect();
    assert_eq!(dropped, [true, false, false]);
    assert_eq!(tree.rect(indicator), rect(25, 0, 10, 50));
    assert_eq!(tree.rect(middle[1]), rect(40, 0, 20, 50));
    assert_eq!(tree.rect(last), rect(90, 0, 20, 50));
    // Narrower: two dropped, the nearest the first item first.
    tree.layout(root, 90, 50);
    let dropped: Vec<bool> = middle.iter().map(|item| tree.area(*item).dropped).collect();
    assert_eq!(dropped, [true, true, false]);
    assert_eq!(tree.rect(middle[2]), rect(40, 0, 20, 50));
    assert_eq!(tree.rect(last), rect(65, 0, 20, 50));
    // In unbounded space, nothing is dropped, so the indicator isn't shown.
    let size = measure(
        &mut tree.nodes,
        &tree.children,
        root,
        PhysicalSizeLimit::UNBOUNDED,
        Units::identity(),
        &mut (),
    );
    layout(
        &mut tree.nodes,
        &tree.children,
        root,
        PhysicalRect::from_size(size),
        Units::identity(),
        &mut (),
    );
    assert!(middle.iter().all(|item| !tree.area(*item).dropped));
    assert!(tree.area(indicator).dropped);
}

#[test]
fn drop_comes_before_squeeze() {
    let mut tree = Tree::default();
    let squeezed = tree.shrinking_leaf(Shrink::Squeeze, 60, 0);
    let dropped = tree.shrinking_leaf(Shrink::Drop(0), 30, 30);
    let root = tree.container(TestStyle::default(), &[squeezed, dropped]);
    tree.layout(root, 70, 50);
    assert!(tree.area(dropped).dropped);
    assert_eq!(tree.rect(squeezed), rect(0, 0, 60, 50));
    // Dropping isn't enough: the rest squeezes too.
    tree.layout(root, 50, 50);
    assert!(tree.area(dropped).dropped);
    assert_eq!(tree.rect(squeezed), rect(0, 0, 50, 50));
}

#[test]
fn squeeze_or_drop_squeezes_to_the_floors_before_dropping() {
    // A panel's window buttons, with a menu button for the windows that don't fit.
    let mut tree = Tree::default();
    let a = tree.shrinking_leaf(Shrink::SqueezeOrDrop(0), 20, 10);
    let b = tree.shrinking_leaf(Shrink::SqueezeOrDrop(0), 60, 20);
    let c = tree.shrinking_leaf(Shrink::SqueezeOrDrop(0), 60, 20);
    let indicator = tree.shrinking_leaf(Shrink::DropIndicator, 10, 10);
    let root = tree.container(style(|s| s.gap = 5), &[a, b, c, indicator]);
    // 150 wide with gaps, and 60 at their floors: in 80, all are squeezed, and none dropped.
    tree.layout(root, 80, 50);
    assert!(!tree.area(c).dropped && tree.area(indicator).dropped);
    assert_eq!(tree.rect(a), rect(0, 0, 20, 50));
    assert_eq!(tree.rect(b), rect(25, 0, 25, 50));
    assert_eq!(tree.rect(c), rect(55, 0, 25, 50));
    // Measured whole and at the floor, and the others squeezed too.
    assert_eq!(tree.widget(a).measures, 2);
    assert_eq!(tree.widget(b).measures, 3);
    // In 59, the floors don't fit, 60 with their gaps: the last is dropped for the indicator, and the rest squeeze
    // into what is left, down to their floors.
    tree.layout(root, 59, 50);
    assert!(tree.area(c).dropped && tree.area(c).hidden);
    assert!(!tree.area(indicator).dropped);
    assert_eq!(tree.rect(a), rect(0, 0, 19, 50));
    assert_eq!(tree.rect(b), rect(24, 0, 20, 50));
    assert_eq!(tree.rect(indicator), rect(49, 0, 10, 50));
    assert!(!tree.area(root).overflowed);
    // A dropped child keeps the size it was measured at in the row (44, the row less its gaps), not its floor.
    assert_eq!(tree.area(c).measured_size, PhysicalSize::new(44, 10));
    tree.layout(root, 100, 50);
    assert!(!tree.area(c).dropped && tree.area(indicator).dropped);
}

#[test]
fn squeeze_or_drop_keeps_the_highest_priority() {
    // The active window's button stays, wherever it is.
    let mut tree = Tree::default();
    let children: Vec<_> = [0, 1, 0]
        .into_iter()
        .map(|priority| tree.shrinking_leaf(Shrink::SqueezeOrDrop(priority), 60, 40))
        .collect();
    let root = tree.container(style(|s| s.gap = 5), &children);
    // Two floors and a gap don't fit in 70, but one fits whole.
    tree.layout(root, 70, 50);
    let dropped: Vec<bool> = children.iter().map(|child| tree.area(*child).dropped).collect();
    assert_eq!(dropped, [true, false, true]);
    assert_eq!(tree.rect(children[1]), rect(0, 0, 60, 50));
}

#[test]
fn squeeze_or_drop_comes_after_drop() {
    let mut tree = Tree::default();
    let squeezed = tree.shrinking_leaf(Shrink::SqueezeOrDrop(0), 60, 20);
    let dropped = tree.shrinking_leaf(Shrink::Drop(0), 30, 30);
    let root = tree.container(TestStyle::default(), &[squeezed, dropped]);
    tree.layout(root, 50, 50);
    assert!(tree.area(dropped).dropped && !tree.area(squeezed).dropped);
    assert_eq!(tree.rect(squeezed), rect(0, 0, 50, 50));
    tree.layout(root, 15, 50);
    assert!(tree.area(dropped).dropped && tree.area(squeezed).dropped);
}

#[test]
fn squeezed_children_with_floors_share_what_the_floors_leave() {
    // Beside a child that may be dropped, floors are measured, so one held at its floor leaves the rest to the others
    // rather than overflowing.
    let mut tree = Tree::default();
    let a = tree.shrinking_leaf(Shrink::SqueezeOrDrop(0), 60, 40);
    let b = tree.shrinking_leaf(Shrink::Squeeze, 60, 0);
    let root = tree.container(TestStyle::default(), &[a, b]);
    tree.layout(root, 60, 50);
    assert_eq!(tree.rect(a), rect(0, 0, 40, 50));
    assert_eq!(tree.rect(b), rect(40, 0, 20, 50));
    assert!(!tree.area(root).overflowed);
}

#[test]
fn growing_children_get_what_is_left_after_shrinking() {
    let mut tree = Tree::default();
    let a = tree.shrinking_leaf(Shrink::Squeeze, 80, 0);
    let grow = tree.leaf_with(style(|s| s.grow = true), 0, 10);
    let root = tree.container(TestStyle::default(), &[a, grow]);
    tree.layout(root, 50, 50);
    assert_eq!(tree.rect(a), rect(0, 0, 50, 50));
    assert_eq!(tree.widget(grow).available.unwrap().width, Limit::Max(0));
}

#[test]
fn custom_columns_are_as_wide_as_the_widget_says() {
    let mut tree = Tree::default();
    let children = [tree.leaf(10, 20), tree.leaf(70, 5)];
    let widget = Fixed {
        columns: vec![40, 30],
        ..Default::default()
    };
    let mut node = Node::new(Style::default(), Some(widget));
    node.style.layout = Layout::Grid(Columns::Custom);
    let grid = tree.nodes.insert(node);
    tree.children.insert(grid, children.to_vec());
    // A child that is too wide for its column doesn't move what is beside it.
    tree.layout(grid, 100, 50);
    assert_eq!(tree.rect(children[0]), rect(0, 0, 70, 20));
    assert_eq!(tree.rect(children[1]), rect(70, 0, 30, 20));
    assert_eq!(tree.widget(children[1]).available.unwrap().width, Limit::Max(30));
    // It measures as wide as its columns would best be, not as the space it could fill.
    assert_eq!(tree.area(grid).measured_size, PhysicalSize::new(70, 20));
}

#[test]
fn the_children_of_a_column_with_no_width_are_dropped() {
    let mut tree = Tree::default();
    let children = [tree.leaf(10, 20), tree.leaf(70, 90)];
    let widget = Fixed {
        columns: vec![100, 0],
        ..Default::default()
    };
    let mut node = Node::new(Style::default(), Some(widget));
    node.style.layout = Layout::Grid(Columns::Custom);
    let grid = tree.nodes.insert(node);
    tree.children.insert(grid, children.to_vec());
    tree.layout(grid, 100, 50);
    assert_eq!(tree.rect(children[0]), rect(0, 0, 100, 20));
    assert!(tree.area(children[1]).dropped && tree.area(children[1]).hidden);
    // It doesn't make the row taller.
    assert_eq!(tree.area(grid).measured_size.height, 20);
}

// Scrolling

/// A scroll layout around a content node that scrolls along the axes in `overflow` and holds `child`, with a
/// scrollbar 10 wide for vertical scrolling and one 5 tall for horizontal. Returns the scroll node, the content and the
/// scrollbars.
fn scroll(tree: &mut Tree, overflow: BoolVector2D, child: Id) -> (Id, Id, Option<Id>, Option<Id>) {
    scroll_fitting(tree, overflow, BoolVector2D { x: false, y: false }, child)
}
/// The same, with the child offered the content's space first along the axes in `fits`.
fn scroll_fitting(
    tree: &mut Tree,
    overflow: BoolVector2D,
    fits: BoolVector2D,
    child: Id,
) -> (Id, Id, Option<Id>, Option<Id>) {
    let content = tree.container(style(|s| (s.overflow, s.overflow_fits) = (overflow, fits)), &[child]);
    let vertical = overflow.y.then(|| tree.leaf(10, 0));
    let horizontal = overflow.x.then(|| tree.leaf(0, 5));
    let children: Vec<Id> = [Some(content), vertical, horizontal].into_iter().flatten().collect();
    let root = tree.container(style(|s| s.layout = Layout::Scroll), &children);
    (root, content, vertical, horizontal)
}

#[test]
fn scroll_hides_scrollbars_while_the_content_fits() {
    let mut tree = Tree::default();
    let child = tree.leaf(80, 40);
    let (root, content, vertical, _) = scroll(&mut tree, BoolVector2D { x: false, y: true }, child);
    tree.layout(root, 100, 50);
    let vertical = vertical.unwrap();
    assert!(tree.area(vertical).dropped && tree.area(vertical).hidden);
    assert_eq!(tree.rect(content), rect(0, 0, 100, 50));
}

#[test]
fn scroll_offers_its_width_to_content_that_fits_it() {
    let horizontal = BoolVector2D { x: true, y: false };
    // As wide as 80, and as narrow as 30.
    for (width, frame, content_width, scrolls) in [(100, 80, 80, false), (50, 50, 50, false), (20, 20, 30, true)] {
        let mut tree = Tree::default();
        let child = tree.shrinking_leaf(Shrink::No, 80, 30);
        let (scroll, content, _, bar) = scroll_fitting(&mut tree, horizontal, horizontal, child);
        // In a column that doesn't stretch it, it is as wide as its content, up to the space there is.
        let root = tree.container(
            style(|s| {
                s.direction = Direction::Column;
                s.cross_align = Align::Start;
            }),
            &[scroll],
        );
        tree.layout(root, width, 50);
        assert_eq!(tree.rect(scroll).width(), frame, "in {width}");
        assert_eq!(tree.widget(child).available.unwrap().width, Limit::Max(frame));
        assert_eq!(tree.area(content).children_size.width, content_width);
        assert_eq!(!tree.area(bar.unwrap()).dropped, scrolls);
        // Its height counts as in any container, with the scrollbar's.
        assert_eq!(
            tree.rect(scroll).height(),
            tree.rect(child).height() + if scrolls { 5 } else { 0 }
        );
    }
}

#[test]
fn scroll_shows_a_scrollbar_beside_content_that_overflows() {
    let mut tree = Tree::default();
    let child = tree.shrinking_leaf(Shrink::No, 80, 0);
    tree.nodes[child].widget.as_mut().unwrap().size.height = 100;
    let (root, content, vertical, _) = scroll(&mut tree, BoolVector2D { x: false, y: true }, child);
    tree.layout(root, 100, 50);
    let vertical = vertical.unwrap();
    assert!(!tree.area(vertical).dropped && !tree.area(vertical).hidden);
    assert_eq!(tree.rect(content), rect(0, 0, 90, 50));
    assert_eq!(tree.rect(vertical), rect(90, 0, 10, 50));
    assert_eq!(tree.widget(child).available.unwrap().width, Limit::Max(90));
    assert_eq!(tree.area(content).children_size, PhysicalSize::new(80, 100));
    // Measured again, the scrollbar shown last time is still needed, so the content is measured only beside it.
    tree.nodes[child].widget.as_mut().unwrap().measures = 0;
    forget_measurements(&mut tree.nodes, &tree.children, root);
    tree.layout(root, 100, 50);
    assert_eq!(tree.widget(child).measures, 1);
    assert_eq!(tree.rect(content), rect(0, 0, 90, 50));
}

#[test]
fn a_scroll_header_stays_above_the_content() {
    let mut tree = Tree::default();
    let child = tree.leaf(80, 45);
    let (root, content, vertical, _) = scroll(&mut tree, BoolVector2D { x: false, y: true }, child);
    let header = tree.leaf(60, 8);
    tree.children[root].insert(0, header);
    // The content would fit without the header, so it scrolls in the height the header leaves, and the header is as
    // wide as the content, beside the scrollbar.
    tree.layout(root, 100, 50);
    assert_eq!(tree.rect(header), rect(0, 0, 90, 8));
    assert_eq!(tree.rect(content), rect(0, 8, 90, 42));
    assert_eq!(tree.rect(vertical.unwrap()), rect(90, 0, 10, 50));
    tree.layout(root, 100, 60);
    assert_eq!(tree.rect(header), rect(0, 0, 100, 8));
    assert_eq!(tree.rect(content), rect(0, 8, 100, 52));
}

#[test]
fn scroll_hides_a_scrollbar_once_the_content_fits_without_it() {
    let mut tree = Tree::default();
    let child = tree.leaf(80, 100);
    let (root, content, vertical, _) = scroll(&mut tree, BoolVector2D { x: false, y: true }, child);
    tree.layout(root, 100, 50);
    assert!(!tree.area(vertical.unwrap()).hidden);
    tree.layout(root, 100, 120);
    assert!(tree.area(vertical.unwrap()).hidden);
    assert_eq!(tree.rect(content), rect(0, 0, 100, 120));
}

#[test]
fn scroll_shows_both_scrollbars_when_one_makes_the_other_needed() {
    let mut tree = Tree::default();
    let child = tree.leaf(95, 60);
    let (root, content, vertical, horizontal) = scroll(&mut tree, BoolVector2D { x: true, y: true }, child);
    tree.layout(root, 100, 50);
    // Too tall, so a vertical scrollbar, which leaves too little width, so a horizontal one too.
    assert_eq!(tree.rect(content), rect(0, 0, 90, 45));
    assert_eq!(tree.rect(vertical.unwrap()), rect(90, 0, 10, 45));
    assert_eq!(tree.rect(horizontal.unwrap()), rect(0, 45, 90, 5));
}

#[test]
fn scroll_decides_again_in_the_size_it_is_given() {
    // Measured in unbounded space, where nothing overflows, then laid out in less: decided in the same pass.
    let mut tree = Tree::default();
    let child = tree.leaf(80, 100);
    let (root, content, vertical, _) = scroll(&mut tree, BoolVector2D { x: false, y: true }, child);
    let size = measure(
        &mut tree.nodes,
        &tree.children,
        root,
        PhysicalSizeLimit::UNBOUNDED,
        Units::identity(),
        &mut (),
    );
    assert_eq!(size, PhysicalSize::new(80, 0));
    layout(
        &mut tree.nodes,
        &tree.children,
        root,
        rect(0, 0, 100, 50),
        Units::identity(),
        &mut (),
    );
    assert!(!tree.area(vertical.unwrap()).hidden);
    assert_eq!(tree.rect(content), rect(0, 0, 90, 50));
}

// Measurements kept between passes

#[test]
fn measurements_are_kept_until_forgotten() {
    let mut tree = Tree::default();
    let a = tree.leaf(20, 10);
    let b = tree.leaf(30, 10);
    let row = tree.container(TestStyle::default(), &[a, b]);
    let root = tree.container(style(|s| s.direction = Direction::Column), &[row]);
    tree.layout(root, 100, 50);
    assert_eq!((tree.widget(a).measures, tree.widget(b).measures), (1, 1));
    // Laid out again in the same space, nothing is measured; in another, everything is.
    tree.layout(root, 100, 50);
    assert_eq!((tree.widget(a).measures, tree.widget(b).measures), (1, 1));
    tree.layout(root, 90, 50);
    assert_eq!((tree.widget(a).measures, tree.widget(b).measures), (2, 2));
    // A changed node and its ancestors are measured again, and only they.
    tree.nodes[a].widget.as_mut().unwrap().size.width = 40;
    for id in [a, row, root] {
        tree.nodes[id].forget_measurements();
    }
    tree.layout(root, 90, 50);
    assert_eq!((tree.widget(a).measures, tree.widget(b).measures), (3, 2));
    assert_eq!(tree.rect(b), rect(40, 0, 30, 10));
}

#[test]
fn a_kept_measurement_still_places_dropped_and_squeezed_children() {
    // The children's part of a kept measurement places them as when it was made.
    let mut tree = Tree::default();
    let squeezed = tree.shrinking_leaf(Shrink::Squeeze, 60, 0);
    let dropped = tree.shrinking_leaf(Shrink::Drop(0), 30, 30);
    let root = tree.container(TestStyle::default(), &[squeezed, dropped]);
    tree.layout(root, 50, 50);
    tree.layout(root, 100, 50);
    assert!(!tree.area(dropped).dropped);
    tree.layout(root, 50, 50);
    assert!(tree.area(dropped).dropped && tree.area(dropped).hidden);
    assert_eq!(tree.rect(squeezed), rect(0, 0, 50, 50));
    // Measured once in each of the two widths: the third layout measured nothing.
    assert_eq!(tree.widget(squeezed).measures, 2);
}

// Hidden nodes

#[test]
fn hidden_node_keeps_its_space() {
    let mut tree = Tree::default();
    let a = tree.leaf_with(style(|s| s.visibility = Visibility::Hidden), 20, 10);
    let b = tree.leaf(30, 10);
    let root = tree.container(TestStyle::default(), &[a, b]);
    tree.layout(root, 100, 50);
    assert!(tree.area(a).hidden);
    assert_eq!(tree.widget(a).laid_out, None);
    assert!(!tree.area(b).hidden);
    assert_eq!(tree.rect(b), rect(20, 0, 30, 50));
}

#[test]
fn collapsed_node_takes_no_space_or_gaps() {
    let mut tree = Tree::default();
    let a = tree.leaf(20, 10);
    let inner = tree.leaf(5, 5);
    let collapsed = tree.container(style(|s| s.visibility = Visibility::Collapsed), &[inner]);
    let b = tree.leaf(30, 10);
    let root = tree.container(style(|s| s.gap = 5), &[a, collapsed, b]);
    tree.layout(root, 100, 50);
    assert!(tree.area(collapsed).hidden);
    assert_eq!(tree.area(collapsed).measured_size, PhysicalSize::zero());
    assert_eq!(tree.widget(inner).laid_out, None);
    // One gap, between `a` and `b`.
    assert_eq!(tree.area(root).measured_size, PhysicalSize::new(55, 10));
    assert_eq!(tree.rect(b), rect(25, 0, 30, 50));
}

#[test]
fn collapsing_a_visible_node_hides_it() {
    let mut tree = Tree::default();
    let a = tree.leaf(20, 10);
    let root = tree.container(TestStyle::default(), &[a]);
    tree.layout(root, 100, 50);
    assert!(!tree.area(a).hidden);
    tree.nodes[a].style.visibility = Visibility::Collapsed;
    tree.layout(root, 100, 50);
    assert!(tree.area(a).hidden);
}

#[test]
fn node_without_space_is_hidden() {
    let padded = || style(|s| s.padding = LogicalSideOffsets::new_all_same(5));
    // Exactly as wide as the padding: hidden.
    let mut tree = Tree::default();
    let root = tree.leaf_with(padded(), 20, 10);
    tree.layout(root, 10, 50);
    assert!(tree.area(root).hidden);
    assert_eq!(tree.widget(root).laid_out, None);
    // One pixel more: visible.
    tree.layout(root, 11, 50);
    assert!(!tree.area(root).hidden);
    assert_eq!(tree.rect(root), rect(5, 5, 1, 40));
}

// Stack layout

#[test]
fn stack_measures_largest_child() {
    let mut tree = Tree::default();
    let a = tree.leaf(20, 10);
    let b = tree.leaf(30, 5);
    let root = tree.container(style(|s| s.layout = Layout::Stack), &[a, b]);
    tree.layout(root, 100, 50);
    assert_eq!(tree.area(root).measured_size, PhysicalSize::new(30, 10));
    // Both children fill the stack by default.
    assert_eq!(tree.rect(a), rect(0, 0, 100, 50));
    assert_eq!(tree.rect(b), rect(0, 0, 100, 50));
}

#[test]
fn stack_alignment() {
    let mut tree = Tree::default();
    // Aligned on the main (horizontal) axis by the parent's `main_align`, and on the cross axis by the parent's
    // `cross_align`.
    let a = tree.leaf(20, 10);
    // Stretched on the main axis because it grows, and aligned on the cross axis by itself.
    let b = tree.leaf_with(
        style(|s| {
            s.grow = true;
            s.align_self = Some(Align::End);
        }),
        30,
        10,
    );
    let root = tree.container(
        style(|s| {
            s.layout = Layout::Stack;
            s.main_align = Align::End;
            s.cross_align = Align::Center;
        }),
        &[a, b],
    );
    tree.layout(root, 100, 50);
    assert_eq!(tree.rect(a), rect(80, 20, 20, 10));
    assert_eq!(tree.rect(b), rect(0, 40, 100, 10));
}

#[test]
fn stack_column_direction() {
    let mut tree = Tree::default();
    let a = tree.leaf(20, 10);
    let root = tree.container(
        style(|s| {
            s.layout = Layout::Stack;
            s.direction = Direction::Column;
            s.main_align = Align::Center;
            s.cross_align = Align::Start;
        }),
        &[a],
    );
    tree.layout(root, 100, 50);
    assert_eq!(tree.rect(a), rect(0, 20, 20, 10));
}

// Grid layout

#[test]
fn grid_uneven_columns_and_partial_last_row() {
    let mut tree = Tree::default();
    let sizes = [(10, 10), (30, 10), (20, 10), (5, 10), (15, 10)];
    let children: Vec<_> = sizes.iter().map(|(w, h)| tree.leaf(*w, *h)).collect();
    let root = tree.container(
        style(|s| {
            s.layout = Layout::Grid(Columns::Fixed(2));
            s.gap = 2;
        }),
        &children,
    );
    tree.layout(root, 100, 50);
    // Each column is as wide as its widest child: 20 and 30. There are three rows, the last one partial.
    assert_eq!(tree.area(root).measured_size, PhysicalSize::new(52, 34));
    assert_eq!(tree.rect(children[0]), rect(0, 0, 20, 10));
    assert_eq!(tree.rect(children[1]), rect(22, 0, 30, 10));
    assert_eq!(tree.rect(children[2]), rect(0, 12, 20, 10));
    assert_eq!(tree.rect(children[3]), rect(22, 12, 30, 10));
    assert_eq!(tree.rect(children[4]), rect(0, 24, 20, 10));
}

/// Lays out a grid of two rows of `columns`, each of which is as wide as its first number and gets as narrow as its
/// second, in `width` pixels, with a gap of 2. Returns where each column starts and its width.
fn fitted_columns(columns: &[(i32, i32)], width: i32) -> Vec<(i32, i32)> {
    fitted_columns_at_least(columns, 0, width)
}
/// The same, with columns made no narrower than `min_width`.
fn fitted_columns_at_least(columns: &[(i32, i32)], min_width: i32, width: i32) -> Vec<(i32, i32)> {
    let mut tree = Tree::default();
    let mut children = Vec::new();
    // The second row is narrower, so that the first gives the columns their widths.
    for narrower in [0, 1] {
        children
            .extend((columns.iter()).map(|(natural, least)| {
                tree.shrinking_leaf(Shrink::No, natural - narrower, (least - narrower).max(0))
            }));
    }
    let grid = tree.container(
        style(|s| {
            s.layout = Layout::Grid(Columns::Fitted {
                columns: columns.len(),
                min_width,
            });
            s.gap = 2;
        }),
        &children,
    );
    // In a column that doesn't stretch it, so that its size is its own.
    let root = tree.container(
        style(|s| {
            s.direction = Direction::Column;
            s.cross_align = Align::Start;
        }),
        &[grid],
    );
    tree.layout(root, width, 100);
    let (rows, last) = children.split_at(columns.len());
    let places: Vec<_> = rows.iter().map(|child| tree.rect(*child)).collect();
    for (above, below) in places.iter().zip(last) {
        assert_eq!(tree.rect(*below).min_x(), above.min_x());
        assert_eq!(tree.rect(*below).width(), above.width());
    }
    assert_eq!(tree.rect(grid).width(), places.last().unwrap().max_x());
    places.iter().map(|rect| (rect.min_x(), rect.width())).collect()
}

#[test]
fn fitted_columns_that_fit_are_as_wide_as_their_children() {
    let columns = [(10, 0), (50, 0), (30, 0)];
    let natural = [(0, 10), (12, 50), (64, 30)];
    assert_eq!(fitted_columns(&columns, 200), natural);
    assert_eq!(fitted_columns(&columns, 94), natural);
}

#[test]
fn the_widest_fitted_columns_give_way() {
    let columns = [(10, 0), (50, 0), (30, 0)];
    // The widest alone, while it is wider than the next.
    assert_eq!(fitted_columns(&columns, 84), [(0, 10), (12, 40), (54, 30)]);
    // Then both, to the same width but for an odd pixel.
    assert_eq!(fitted_columns(&columns, 55), [(0, 10), (12, 21), (35, 20)]);
    // Then all of them.
    assert_eq!(fitted_columns(&columns, 19), [(0, 5), (7, 5), (14, 5)]);
    assert_eq!(fitted_columns(&columns, 7), [(0, 1), (3, 1), (6, 1)]);
    // One that needs more room than its share overflows.
    assert_eq!(fitted_columns(&[(10, 0), (50, 45)], 40), [(0, 10), (12, 45)]);
}

#[test]
fn fitted_columns_have_a_least_width() {
    let columns = [(10, 0), (50, 0), (30, 0)];
    // It changes nothing while there is more space than that.
    assert_eq!(fitted_columns_at_least(&columns, 20, 84), [(0, 10), (12, 40), (54, 30)]);
    assert_eq!(fitted_columns_at_least(&columns, 20, 54), [(0, 10), (12, 20), (34, 20)]);
    // Then the columns overflow, however little there is. A narrower one isn't made wider.
    for width in [53, 30, 5] {
        assert_eq!(
            fitted_columns_at_least(&columns, 20, width),
            [(0, 10), (12, 20), (34, 20)]
        );
    }
    // One between the share and the least width stays whole.
    assert_eq!(fitted_columns_at_least(&columns, 40, 60), [(0, 10), (12, 40), (54, 30)]);
}

#[test]
fn narrowed_columns_fill_the_grid() {
    let mut tree = Tree::default();
    let number = tree.leaf(10, 10);
    // Text whose lines are 25 long once it wraps.
    let text = tree.leaf(50, 10);
    tree.nodes[text].widget.as_mut().unwrap().wraps_to = Some(25);
    let lines = [tree.leaf(0, 1), tree.leaf(0, 1)];
    let grid = tree.container(
        style(|s| {
            s.layout = Layout::Grid(Columns::Fitted {
                columns: 2,
                min_width: 0,
            });
        }),
        &[number, text, lines[0], lines[1]],
    );
    let root = tree.container(style(|s| s.main_align = Align::Start), &[grid]);
    tree.layout(root, 50, 50);
    assert_eq!(tree.rect(grid).width(), 50);
    assert_eq!(tree.rect(number), rect(0, 0, 10, 10));
    assert_eq!(tree.rect(lines[1]), rect(10, 10, 40, 1));
    // Text that fits has the width it needs.
    tree.layout(root, 100, 50);
    assert_eq!(tree.rect(grid).width(), 60);
}

#[test]
fn a_fitted_column_grows() {
    let mut tree = Tree::default();
    let a = tree.leaf(10, 10);
    let b = tree.leaf_with(style(|s| s.grow = true), 20, 10);
    let root = tree.container(
        style(|s| {
            s.layout = Layout::Grid(Columns::Fitted {
                columns: 2,
                min_width: 0,
            })
        }),
        &[a, b],
    );
    tree.layout(root, 100, 50);
    assert_eq!(tree.rect(a), rect(0, 0, 10, 10));
    assert_eq!(tree.rect(b), rect(10, 0, 90, 10));
}

#[test]
fn grid_main_and_cross_align() {
    let mut tree = Tree::default();
    let a = tree.leaf(10, 10);
    let b = tree.leaf(10, 20);
    let root = tree.container(
        style(|s| {
            s.layout = Layout::Grid(Columns::Fixed(2));
            s.main_align = Align::End;
            s.cross_align = Align::Center;
        }),
        &[a, b],
    );
    tree.layout(root, 100, 50);
    // `main_align` positions the columns. The rows are packed at the top, and `cross_align` places each child in its
    // row, which is as tall as the tallest child.
    assert_eq!(tree.rect(a), rect(80, 5, 10, 10));
    assert_eq!(tree.rect(b), rect(90, 0, 10, 20));
}

#[test]
fn grid_grow() {
    let mut tree = Tree::default();
    let a = tree.leaf_with(style(|s| s.grow = true), 10, 10);
    let b = tree.leaf(10, 10);
    let c = tree.leaf(10, 10);
    let root = tree.container(style(|s| s.layout = Layout::Grid(Columns::Fixed(2))), &[a, b, c]);
    tree.layout(root, 100, 50);
    // The first column grows, which affects every child in it.
    assert_eq!(tree.rect(a), rect(0, 0, 90, 10));
    assert_eq!(tree.rect(c), rect(0, 10, 90, 10));
    assert_eq!(tree.rect(b), rect(90, 0, 10, 10));
}

#[test]
fn grid_column_direction() {
    let mut tree = Tree::default();
    let children: Vec<_> = (0..4).map(|_| tree.leaf(10, 10)).collect();
    let root = tree.container(
        style(|s| {
            s.layout = Layout::Grid(Columns::Fixed(2));
            s.direction = Direction::Column;
        }),
        &children,
    );
    tree.layout(root, 100, 50);
    // With a column direction, the "columns" run down the page, and children fill them top to bottom.
    assert_eq!(tree.area(root).measured_size, PhysicalSize::new(20, 20));
    assert_eq!(tree.rect(children[0]), rect(0, 0, 10, 10));
    assert_eq!(tree.rect(children[1]), rect(0, 10, 10, 10));
    assert_eq!(tree.rect(children[2]), rect(10, 0, 10, 10));
    assert_eq!(tree.rect(children[3]), rect(10, 10, 10, 10));
}

#[test]
fn grid_row_fits_tallest_child() {
    let mut tree = Tree::default();
    let a = tree.leaf(10, 10);
    let b = tree.leaf(10, 30);
    let root = tree.container(style(|s| s.layout = Layout::Grid(Columns::Fixed(2))), &[a, b]);
    tree.layout(root, 100, 50);
    assert_eq!(tree.area(root).measured_size, PhysicalSize::new(20, 30));
    assert_eq!(tree.rect(b).height(), 30);
}

#[test]
fn grid_rows_are_as_tall_as_their_tallest_child() {
    let mut tree = Tree::default();
    let sizes = [(10, 10), (10, 30), (10, 10), (10, 15)];
    let children: Vec<_> = sizes.iter().map(|(w, h)| tree.leaf(*w, *h)).collect();
    let root = tree.container(
        style(|s| {
            s.layout = Layout::Grid(Columns::Fixed(2));
            s.cross_align = Align::Center;
            s.gap = 2;
        }),
        &children,
    );
    tree.layout(root, 100, 100);
    // The first row is 30 tall and the second 15, not both 30.
    assert_eq!(tree.area(root).measured_size, PhysicalSize::new(22, 47));
    assert_eq!(tree.rect(children[0]), rect(0, 10, 10, 10));
    assert_eq!(tree.rect(children[2]), rect(0, 34, 10, 10));
    assert_eq!(tree.rect(children[3]), rect(12, 32, 10, 15));
}

#[test]
fn fill_grid_fits_as_many_equal_columns_as_the_width_allows() {
    let mut tree = Tree::default();
    let sizes = [(10, 10), (30, 10), (20, 15), (5, 10), (15, 10)];
    let children: Vec<_> = sizes.iter().map(|(w, h)| tree.leaf(*w, *h)).collect();
    let root = tree.container(
        style(|s| {
            s.layout = Layout::Grid(Columns::Fill);
            s.gap = 2;
            s.cross_align = Align::Start;
        }),
        &children,
    );
    // Every column is as wide as the widest child (30): in 100 pixels, three fit (30 + 2 + 30 + 2 + 30 = 94). Each
    // child fills its column's width, as in a grid with a fixed number of columns.
    tree.layout(root, 100, 50);
    assert_eq!(tree.area(root).measured_size, PhysicalSize::new(94, 32));
    assert_eq!(tree.rect(children[0]), rect(0, 0, 30, 10));
    assert_eq!(tree.rect(children[1]), rect(32, 0, 30, 10));
    assert_eq!(tree.rect(children[2]), rect(64, 0, 30, 15));
    assert_eq!(tree.rect(children[3]), rect(0, 17, 30, 10));
    // Narrower, two fit; wider, all five, in one row. The count follows the width the grid is laid out in.
    tree.layout(root, 70, 50);
    assert_eq!(tree.rect(children[2]), rect(0, 17, 30, 15));
    tree.layout(root, 200, 50);
    assert_eq!(tree.rect(children[4]), rect(128, 0, 30, 10));
}

#[test]
fn equal_grid_shares_the_width() {
    let mut tree = Tree::default();
    let sizes = [(10, 10), (30, 20), (20, 15), (5, 10)];
    let children: Vec<_> = sizes.iter().map(|(w, h)| tree.leaf(*w, *h)).collect();
    let grid = |children: &[Id], tree: &mut Tree| {
        tree.container(
            style(|s| {
                s.layout = Layout::Grid(Columns::Equal(3));
                s.gap = 2;
            }),
            children,
        )
    };
    let root = grid(&children[..], &mut tree);
    // 100 pixels less two gaps make columns of 32, whatever is in them, and each row is as tall as its tallest child.
    tree.layout(root, 100, 50);
    assert_eq!(tree.rect(children[0]), rect(0, 0, 32, 20));
    assert_eq!(tree.rect(children[1]), rect(34, 0, 32, 20));
    assert_eq!(tree.rect(children[2]), rect(68, 0, 32, 20));
    assert_eq!(tree.rect(children[3]), rect(0, 22, 32, 10));
    // Fewer children than columns leave columns empty.
    let alone = tree.leaf(10, 10);
    let root = grid(&[alone], &mut tree);
    tree.layout(root, 100, 50);
    assert_eq!(tree.rect(alone), rect(0, 0, 32, 10));
    // Its width comes from what it is in, not from its columns.
    let root = tree.container(style(|s| s.cross_align = Align::Start), &[root]);
    tree.layout(root, 100, 50);
    assert_eq!(tree.area(root).children_size, PhysicalSize::new(0, 10));
}

#[test]
fn fill_grid_has_at_least_one_column() {
    let mut tree = Tree::default();
    let a = tree.leaf(30, 10);
    let b = tree.leaf(30, 10);
    let root = tree.container(style(|s| s.layout = Layout::Grid(Columns::Fill)), &[a, b]);
    // Narrower than one column: one column, which overflows.
    tree.layout(root, 20, 50);
    assert_eq!(tree.rect(b), rect(0, 10, 30, 10));
}

#[test]
fn fill_grid_in_unbounded_space_is_one_row() {
    let mut tree = Tree::default();
    let children: Vec<_> = (0..3).map(|_| tree.leaf(10, 10)).collect();
    let grid = tree.container(style(|s| s.layout = Layout::Grid(Columns::Fill)), &children);
    // A parent that scrolls horizontally offers the grid unbounded width.
    let root = tree.container(style(|s| s.overflow = BoolVector2D { x: true, y: false }), &[grid]);
    tree.layout(root, 15, 50);
    assert_eq!(tree.area(grid).measured_size, PhysicalSize::new(30, 10));
}

#[test]
fn fill_grid_columns_dont_grow() {
    let mut tree = Tree::default();
    let a = tree.leaf_with(style(|s| s.grow = true), 10, 10);
    let b = tree.leaf(10, 10);
    let root = tree.container(
        style(|s| {
            s.layout = Layout::Grid(Columns::Fill);
            s.main_align = Align::Center;
        }),
        &[a, b],
    );
    tree.layout(root, 100, 50);
    // Both fit in one row; the space left is placed by the main alignment, not given to a growing column.
    assert_eq!(tree.rect(a), rect(40, 0, 10, 10));
    assert_eq!(tree.rect(b), rect(50, 0, 10, 10));
}

// Gaps

#[test]
fn zero_size_child_gets_gaps() {
    let mut tree = Tree::default();
    let a = tree.leaf(0, 0);
    let b = tree.leaf(20, 10);
    let root = tree.container(style(|s| s.gap = 5), &[a, b]);
    tree.layout(root, 100, 50);
    // Measuring and layout agree: one gap after the empty child.
    assert_eq!(tree.area(root).measured_size, PhysicalSize::new(25, 10));
    assert_eq!(tree.rect(b), rect(5, 0, 20, 50));
}

// Limits

#[test]
fn unbounded_survives_box_model() {
    let mut tree = Tree::default();
    let a = tree.leaf_with(
        style(|s| {
            s.margin = LogicalSideOffsets::new_all_same(3);
            s.padding = LogicalSideOffsets::new_all_same(5);
        }),
        20,
        10,
    );
    let scroll = tree.container(
        style(|s| {
            s.direction = Direction::Column;
            s.overflow = BoolVector2D { x: false, y: true };
            s.gap = 4;
        }),
        &[a],
    );
    tree.layout(scroll, 100, 50);
    assert_eq!(
        tree.widget(a).available,
        Some(PhysicalSizeLimit::new(Limit::Max(84), Limit::Unbounded))
    );
}

#[test]
fn limit_arithmetic() {
    assert_eq!(Limit::Max(10).shrink(4), Limit::Max(6));
    assert_eq!(Limit::Max(10).shrink(40), Limit::Max(0));
    assert_eq!(Limit::Unbounded.shrink(i32::MAX), Limit::Unbounded);
    assert_eq!(Limit::Unbounded.min(Limit::Max(3)), Limit::Max(3));
    assert_eq!(Limit::Max(2).at_least(5), Limit::Max(5));
    assert_eq!(Limit::Unbounded.at_least(5), Limit::Unbounded);
    assert_eq!(Limit::Max(7).clamp(9), 7);
    assert_eq!(Limit::Unbounded.clamp(9), 9);
}

// Measuring order

#[test]
fn growing_children_are_offered_the_space_left() {
    let mut tree = Tree::default();
    let a = tree.leaf_with(style(|s| s.grow = true), 10, 10);
    let b = tree.leaf(30, 10);
    let c = tree.leaf_with(style(|s| s.grow = true), 10, 10);
    let root = tree.container(style(|s| s.gap = 10), &[a, b, c]);
    tree.layout(root, 100, 50);
    // The child that doesn't grow is offered the whole width less the gaps, wherever it is.
    assert_eq!(tree.widget(b).available.unwrap().width, Limit::Max(80));
    // The growing children share what it left.
    assert_eq!(tree.widget(a).available.unwrap().width, Limit::Max(25));
    assert_eq!(tree.widget(c).available.unwrap().width, Limit::Max(25));
}

#[test]
fn children_that_dont_grow_are_measured_independently() {
    let mut tree = Tree::default();
    let a = tree.leaf(30, 10);
    let b = tree.leaf(40, 10);
    let root = tree.container(TestStyle::default(), &[a, b]);
    tree.layout(root, 100, 50);
    assert_eq!(tree.widget(a).available.unwrap().width, Limit::Max(100));
    assert_eq!(tree.widget(b).available.unwrap().width, Limit::Max(100));
}

#[test]
fn offered_space_is_never_negative() {
    let mut tree = Tree::default();
    let a = tree.leaf(80, 10);
    let b = tree.leaf_with(style(|s| s.grow = true), 10, 10);
    let root = tree.container(style(|s| s.gap = 5), &[a, b]);
    tree.layout(root, 50, 50);
    assert_eq!(tree.widget(b).available.unwrap().width, Limit::Max(0));
}

#[test]
fn grid_growing_columns_are_offered_the_space_left() {
    let mut tree = Tree::default();
    let a = tree.leaf_with(style(|s| s.grow = true), 10, 10);
    let b = tree.leaf(30, 10);
    let c = tree.leaf(10, 10);
    let root = tree.container(style(|s| s.layout = Layout::Grid(Columns::Fixed(2))), &[a, b, c]);
    tree.layout(root, 100, 50);
    assert_eq!(tree.widget(b).available.unwrap().width, Limit::Max(100));
    // The first column grows, so both of its children are offered what the second column left.
    assert_eq!(tree.widget(a).available.unwrap().width, Limit::Max(70));
    assert_eq!(tree.widget(c).available.unwrap().width, Limit::Max(70));
}

// Size constraints in layout

#[test]
fn max_size_limits_stretching() {
    let aligned = |align| {
        let mut tree = Tree::default();
        let a = tree.leaf_with(
            style(|s| {
                s.max_size = SizeLimit::new(Limit::Max(40), Limit::Unbounded);
                s.align_self = Some(align);
            }),
            20,
            10,
        );
        let root = tree.container(style(|s| s.direction = Direction::Column), &[a]);
        tree.layout(root, 100, 50);
        tree.rect(a)
    };
    // Stretching stops at the maximum width, and the child is placed like `Start`.
    assert_eq!(aligned(Align::Stretch), rect(0, 0, 40, 10));
    assert_eq!(aligned(Align::Center), rect(40, 0, 20, 10));
}

#[test]
fn max_size_limits_growing() {
    let grown = |main_align| {
        let mut tree = Tree::default();
        let a = tree.leaf_with(
            style(|s| {
                s.grow = true;
                s.max_size = SizeLimit::new(Limit::Max(30), Limit::Unbounded);
            }),
            10,
            10,
        );
        let b = tree.leaf(20, 10);
        let root = tree.container(style(|s| s.main_align = main_align), &[a, b]);
        tree.layout(root, 100, 50);
        (tree.rect(a), tree.rect(b))
    };
    // `a` is given 80 pixels but takes only 30, placed in its space by the main alignment.
    assert_eq!(grown(Align::Start), (rect(0, 0, 30, 50), rect(80, 0, 20, 50)));
    assert_eq!(grown(Align::End), (rect(50, 0, 30, 50), rect(80, 0, 20, 50)));
}

#[test]
fn max_size_limits_root() {
    let mut tree = Tree::default();
    let root = tree.leaf_with(style(|s| s.max_size = Size::new(30, 20).into()), 10, 10);
    tree.layout(root, 100, 50);
    assert_eq!(tree.rect(root), rect(0, 0, 30, 20));
}

// Alignment

#[test]
fn align_self_overrides_cross_align() {
    let mut tree = Tree::default();
    let a = tree.leaf(20, 10);
    let b = tree.leaf_with(style(|s| s.align_self = Some(Align::End)), 30, 10);
    let root = tree.container(style(|s| s.cross_align = Align::Start), &[a, b]);
    tree.layout(root, 100, 50);
    assert_eq!(tree.rect(a), rect(0, 0, 20, 10));
    assert_eq!(tree.rect(b), rect(20, 40, 30, 10));

    let mut tree = Tree::default();
    let a = tree.leaf(10, 10);
    let b = tree.leaf_with(style(|s| s.align_self = Some(Align::Stretch)), 10, 10);
    let c = tree.leaf(10, 30);
    let root = tree.container(
        style(|s| {
            s.layout = Layout::Grid(Columns::Fixed(3));
            s.cross_align = Align::End;
        }),
        &[a, b, c],
    );
    tree.layout(root, 100, 50);
    assert_eq!(tree.rect(a), rect(0, 20, 10, 10));
    assert_eq!(tree.rect(b), rect(10, 0, 10, 30));
}

// Content that doesn't fit

#[test]
fn box_children_keep_their_measured_size() {
    let mut tree = Tree::default();
    let a = tree.leaf(30, 10);
    let b = tree.leaf(40, 60);
    let root = tree.container(style(|s| s.cross_align = Align::Start), &[a, b]);
    tree.layout(root, 100, 100);
    assert!(!tree.area(root).overflowed);
    // Too narrow and too short: the children keep their sizes, and the root records that they overflow.
    tree.layout(root, 50, 50);
    assert!(tree.area(root).overflowed);
    assert_eq!(tree.rect(a), rect(0, 0, 30, 10));
    assert_eq!(tree.rect(b), rect(30, 0, 40, 60));
}

#[test]
fn stack_children_keep_their_measured_size() {
    let mut tree = Tree::default();
    let a = tree.leaf(20, 20);
    let root = tree.container(style(|s| s.layout = Layout::Stack), &[a]);
    tree.layout(root, 10, 10);
    assert!(tree.area(root).overflowed);
    assert!(!tree.area(a).hidden);
    assert_eq!(tree.rect(a), rect(0, 0, 20, 20));
}

#[test]
fn grid_overflow() {
    let mut tree = Tree::default();
    let children: Vec<_> = (0..4).map(|_| tree.leaf(10, 10)).collect();
    let root = tree.container(style(|s| s.layout = Layout::Grid(Columns::Fixed(2))), &children);
    tree.layout(root, 20, 20);
    assert!(!tree.area(root).overflowed);
    tree.layout(root, 20, 19);
    assert!(tree.area(root).overflowed);
}

#[test]
fn scrolled_axis_does_not_overflow() {
    let mut tree = Tree::default();
    let a = tree.leaf(20, 100);
    let scroll = tree.container(style(|s| s.overflow = BoolVector2D { x: false, y: true }), &[a]);
    tree.layout(scroll, 100, 50);
    assert!(!tree.area(scroll).overflowed);
}

// Grid measured sizes

#[test]
fn grid_keeps_measured_sizes() {
    let mut tree = Tree::default();
    let a = tree.leaf(10, 10);
    let b = tree.leaf(30, 10);
    let c = tree.leaf(20, 5);
    let root = tree.container(style(|s| s.layout = Layout::Grid(Columns::Fixed(2))), &[a, b, c]);
    tree.layout(root, 100, 50);
    assert_eq!(tree.area(a).measured_size, PhysicalSize::new(10, 10));
    assert_eq!(tree.area(c).measured_size, PhysicalSize::new(20, 5));
    // Each child is still laid out in its cell, as wide as its column and as tall as its row.
    assert_eq!(tree.rect(a), rect(0, 0, 20, 10));
    assert_eq!(tree.rect(c), rect(0, 10, 20, 5));
}

// Scaling

#[test]
fn logical_values_round_to_physical_pixels() {
    let scale = ScaleFactor::new(1.5);
    assert_eq!(0.to_physical(scale), 0);
    // 1.5 rounds up, and 2.25 down.
    assert_eq!(1.to_physical(scale), 2);
    assert_eq!(3.to_physical(ScaleFactor::new(0.75)), 2);
    assert_eq!((-1).to_physical(scale), -2);
    // A non-zero value never disappears.
    assert_eq!(1.to_physical(ScaleFactor::new(0.25)), 1);
    assert_eq!((-1).to_physical(ScaleFactor::new(0.25)), -1);
    assert_eq!(
        LogicalSideOffsets::new(1, 2, 3, 4).to_physical(scale),
        PhysicalSideOffsets::new(2, 3, 5, 6)
    );
    assert_eq!(
        LogicalSizeLimit::new(Limit::Max(10), Limit::Unbounded).to_physical(scale),
        PhysicalSizeLimit::new(Limit::Max(15), Limit::Unbounded)
    );
}

#[test]
fn style_is_scaled_before_measuring() {
    let mut tree = Tree::default();
    // The widget's intrinsic size is already physical, so it isn't scaled.
    let a = tree.leaf_with(style(|s| s.min_size = Size::new(10, 10)), 5, 30);
    let b = tree.leaf(20, 20);
    let root = tree.container(
        style(|s| {
            s.direction = Direction::Column;
            s.cross_align = Align::Start;
            s.gap = 1;
            s.padding = LogicalSideOffsets::new_all_same(4);
        }),
        &[a, b],
    );
    tree.nodes[root].border = LogicalSideOffsets::new_all_same(1);
    tree.layout_at(root, 200, 200, 1.5);
    // Border 2, padding 6, gap 2, and `a`'s minimum size 15 × 15.
    assert_eq!(tree.rect(a), rect(8, 8, 15, 30));
    assert_eq!(tree.rect(b), rect(8, 40, 20, 20));
    assert_eq!(tree.area(root).border, PhysicalSideOffsets::new_all_same(2));
    assert_eq!(tree.area(root).background_rect, rect(2, 2, 196, 196));
    assert_eq!(tree.area(a).scale, ScaleFactor::new(1.5));
}

#[test]
fn max_size_is_scaled() {
    let mut tree = Tree::default();
    let root = tree.leaf_with(style(|s| s.max_size = Size::new(30, 20).into()), 10, 10);
    tree.layout_at(root, 100, 100, 2.0);
    assert_eq!(tree.rect(root), rect(0, 0, 60, 40));
}

#[test]
fn sizes_are_in_grid_units_and_spacing_in_logical_pixels() {
    let mut tree = Tree::default();
    let a = tree.leaf_with(style(|s| s.min_size = Size::new(5, 2)), 10, 10);
    let b = tree.leaf_with(style(|s| s.max_size = Size::new(3, 3).into()), 100, 100);
    let root = tree.container(
        style(|s| {
            s.direction = Direction::Column;
            s.cross_align = Align::Start;
            s.gap = 3;
            s.padding = LogicalSideOffsets::new(2, 0, 0, 7);
        }),
        &[a, b],
    );
    // 4 logical pixels to a grid unit, at 150%: 6 physical pixels for each grid unit, and spacing that needn't be
    // whole grid units.
    tree.layout_with(root, 200, 200, Units::new(ScaleFactor::new(1.5), GridScale::new(4)));
    assert_eq!(tree.rect(a), rect(11, 3, 30, 12));
    assert_eq!(tree.rect(b), rect(11, 20, 18, 18));
}

#[test]
fn fixed_size_overrides_min_and_max() {
    let mut tree = Tree::default();
    let a = tree.leaf_with(
        style(|s| {
            s.min_size = Size::new(50, 0);
            s.max_size = Size::new(60, 60).into();
        }),
        10,
        10,
    );
    tree.nodes[a].min_size = LogicalSize::new(40, 40);
    tree.nodes[a].fixed_size = FixedSize::new(Some(25), None);
    let b = tree.leaf(10, 10);
    let root = tree.container(style(|s| s.cross_align = Align::Start), &[a, b]);
    tree.layout_at(root, 200, 200, 2.0);
    // Fixed on the width, at 2× scale; the height keeps the node's own minimum.
    assert_eq!(tree.rect(a), rect(0, 0, 50, 80));
    assert_eq!(tree.rect(b), rect(50, 0, 10, 10));
    // The fixed size includes the margin and padding, and the content box gets what they leave.
    tree.nodes[a].margin = LogicalSideOffsets::new(0, 2, 0, 3);
    tree.nodes[a].padding = LogicalSideOffsets::new(0, 4, 0, 1);
    tree.nodes[a].forget_measurements();
    tree.nodes[root].forget_measurements();
    tree.layout_at(root, 200, 200, 2.0);
    assert_eq!(tree.rect(a), rect(8, 0, 30, 80));
    assert_eq!(tree.rect(b), rect(50, 0, 10, 10));
}

#[test]
fn negative_margins_extend_over_the_parents_padding() {
    let mut tree = Tree::default();
    let a = tree.leaf(10, 10);
    let b = tree.leaf(10, 10);
    let root = tree.container(style(|s| s.direction = Direction::Column), &[a, b]);
    tree.nodes[root].padding = LogicalSideOffsets::new(5, 5, 5, 5);
    tree.nodes[root].gap = 3;
    // The first extends to the parent's border on its top and sides, and the second to the first, over the gap.
    tree.nodes[a].margin = LogicalSideOffsets::new(-5, -5, 0, -5);
    tree.nodes[b].margin = LogicalSideOffsets::new(-3, 0, 0, 0);
    tree.layout_at(root, 100, 100, 1.0);
    assert_eq!(tree.rect(a), rect(0, 0, 100, 10));
    assert_eq!(tree.rect(b), rect(5, 10, 90, 10));
    // The parent is measured around what the margins leave: the first is 5 tall (and nothing wide), then the gap of 3,
    // and the second is 7 tall, inside 5 of padding all round.
    assert_eq!(tree.area(root).measured_size, PhysicalSize::new(20, 25));
}
