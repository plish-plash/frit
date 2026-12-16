//! Times layout of a few trees that stress different parts of layout, without a GPU device or a window.
//!
//! Run it with `cargo bench -p silica-gui --bench layout`, optionally followed by part of a case's name to run only the
//! cases that contain it. Each case is laid out once to settle, then timed over many layouts after two kinds of change:
//! a resize, which offers every node a new space and so measures the whole tree, and a change to one leaf, which
//! measures only the leaf and its ancestors again (and whatever they offer a new space). The mean and the fastest are
//! printed per layout. Cases whose leaves count their measures also print how many times a leaf was measured per
//! layout, which doesn't depend on the machine.

use std::{
    cell::Cell,
    hint::black_box,
    rc::Rc,
    time::{Duration, Instant},
};

use silica_gui::*;

/// A leaf that measures like a label that ellipsizes: `width` wide, or as wide as it is offered down to `min_width`,
/// and counts how many times it is measured.
struct Probe {
    width: i32,
    min_width: i32,
    measures: Rc<Cell<usize>>,
}

impl Widget for Probe {
    fn measure(&mut self, available_space: PhysicalSizeLimit, _context: &mut LayoutContext) -> PhysicalSize {
        self.measures.set(self.measures.get() + 1);
        let width = match available_space.width.bound() {
            Some(bound) => bound.clamp(self.min_width, self.width),
            None => self.width,
        };
        PhysicalSize::new(width, 20)
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
}

/// A tree to lay out, one of its leaves to change, and the counter its probes share, if it has any.
struct Case {
    name: &'static str,
    gui: Gui,
    width: i32,
    leaf: NodeId,
    measures: Option<(Rc<Cell<usize>>, usize)>,
}

/// Times a list of 50,000 items, which has rows only for those in view: opening it, replacing its items as another
/// folder does, and scrolling it by `step` pixels: a little, so that rows are only built now and then, and by far more
/// than the view, so that all of them are at every step. Then as a table: sorting it and resizing its columns.
fn long_list(theme: &Rc<Theme>) {
    const ITEMS: usize = 50_000;
    let time = |name: &str, times: &mut dyn FnMut(usize) -> Duration| {
        let times: Vec<Duration> = (0..200).map(times).collect();
        let mean = times.iter().sum::<Duration>() / times.len() as u32;
        println!(
            "{:<58} mean {:>9.1} µs   fastest {:>9.1} µs",
            format!("list of {ITEMS} items, {name}"),
            mean.as_secs_f64() * 1e6,
            times.iter().min().unwrap().as_secs_f64() * 1e6
        );
    };
    let open = || {
        let mut gui = gui(theme, 800);
        let list = ListView::builder("Items", |gui, item: &usize| {
            let name = Label::builder(&format!("Item number {item}.txt"))
                .grow()
                .ellipsize()
                .build(gui);
            let size = Label::builder("12 kB").build(gui);
            Gui::row().grow().child(name).child(size).build(gui)
        })
        .items(0..ITEMS)
        .grow()
        .build(&mut gui, |_, _| {});
        let root = gui.root();
        gui.add_child(root, list);
        gui.layout();
        (gui, list)
    };
    time("opened", &mut |_| {
        let before = Instant::now();
        black_box(open());
        before.elapsed()
    });
    let (mut gui, list) = open();
    time("items replaced", &mut |_| {
        let before = Instant::now();
        list.set_items(&mut gui, 0..ITEMS);
        gui.layout();
        before.elapsed()
    });
    for (name, step) in [("scrolled by a row", 1), ("scrolled by 100 rows", 100)] {
        time(name, &mut |iteration| {
            let before = Instant::now();
            list.reveal_item(&mut gui, 20_000 + iteration * step);
            gui.layout();
            before.elapsed()
        });
    }
    let columns = [
        Column::text("Name", |item: &usize| format!("Item number {item}.txt")).sort_by(usize::cmp),
        Column::text("Size", |_: &usize| "12 kB".to_string()).align_end(),
        Column::text("Modified", |item: &usize| format!("{} days ago", item % 100))
            .sort_by(|a: &usize, b| (a % 100).cmp(&(b % 100))),
    ];
    let mut gui = self::gui(theme, 800);
    let table = ListView::table_builder("Items", columns)
        .items(0..ITEMS)
        .grow()
        .build(&mut gui, |_, _| {});
    let root = gui.root();
    gui.add_child(root, table);
    gui.layout();
    time("a table, sorted", &mut |iteration| {
        let before = Instant::now();
        table.set_sort(&mut gui, Some(Sort::ascending(iteration % 2 * 2)));
        gui.layout();
        before.elapsed()
    });
    time("a table, resized columns", &mut |iteration| {
        let before = Instant::now();
        table.set_column_widths(&mut gui, [100, 100 + iteration as i32]);
        gui.layout();
        before.elapsed()
    });

    // As a tree of 100 items with 500 in each: expanding and collapsing all of them, and one.
    let (mut gui, tree) = {
        let mut gui = self::gui(theme, 800);
        let tree = TreeView::builder("Items", |gui, item: &usize| {
            let name = Label::builder(&format!("Item number {item}")).build(gui);
            name.into()
        })
        .grow()
        .build(&mut gui, |_, _| {});
        let top = tree.extend(&mut gui, None, [0]);
        for item in tree.extend(&mut gui, Some(top[0]), 0..100) {
            tree.extend(&mut gui, Some(item), 0..ITEMS / 100);
            tree.set_expanded(&mut gui, item, true);
        }
        tree.set_expanded(&mut gui, top[0], true);
        let root = gui.root();
        gui.add_child(root, tree);
        gui.layout();
        (gui, tree)
    };
    let top = tree.children(&gui, None)[0];
    let one = tree.children(&gui, Some(top))[0];
    for (name, item) in [("one item", one), ("all", top)] {
        time(&format!("a tree, {name} expanded or collapsed"), &mut |iteration| {
            let before = Instant::now();
            tree.set_expanded(&mut gui, item, iteration % 2 == 0);
            gui.layout();
            before.elapsed()
        });
    }
}

/// A change to time a layout after.
#[derive(Clone, Copy)]
enum Change {
    /// A new width for the window, from 16 that take turns: more than a node keeps measurements for.
    Resize,
    /// [`Gui::request_layout`] on the case's leaf.
    Leaf,
}

impl Change {
    fn apply(self, case: &mut Case, iteration: usize) {
        match self {
            Change::Resize => {
                let width = case.width - (iteration % 16) as i32;
                case.gui.set_area(area(width));
            }
            Change::Leaf => case.gui.request_layout(case.leaf),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Change::Resize => "resized",
            Change::Leaf => "one leaf changed",
        }
    }
}

fn area(width: i32) -> PhysicalRect {
    PhysicalRect::new(PhysicalPoint::origin(), PhysicalSize::new(width, 600))
}

fn gui(theme: &Rc<Theme>, width: i32) -> Gui {
    let mut gui = Gui::new(theme.clone());
    gui.set_area(area(width));
    gui
}

/// 2000 rows of text in a scroll area: many nodes, each measured once.
fn rows(theme: &Rc<Theme>) -> Case {
    let mut gui = gui(theme, 800);
    let labels: Vec<NodeId> = (0..2000)
        .map(|item| {
            let text = format!("Item number {item}, with some text after it");
            Label::builder(&text).build(&mut gui).into()
        })
        .collect();
    let leaf = labels[1000];
    let area = ScrollArea::builder()
        .vertical_scroll()
        .grow()
        .children(labels)
        .build(&mut gui);
    let root = gui.root();
    gui.add_child(root, area);
    Case {
        name: "2000 rows of text",
        gui,
        width: 800,
        leaf,
        measures: None,
    }
}

/// A desktop panel's 40 window buttons in a row too narrow for them, squeezed and then dropped into a menu.
fn window_buttons(theme: &Rc<Theme>) -> Case {
    let mut gui = gui(theme, 800);
    let mut buttons: Vec<NodeId> = (0..40)
        .map(|index| {
            Button::builder(&format!("Window {index}: a document with a long title — Text Editor"))
                .shrink(Shrink::SqueezeOrDrop(0))
                .build(&mut gui, |_| {})
                .into()
        })
        .collect();
    buttons.push(
        Button::builder("More")
            .shrink(Shrink::DropIndicator)
            .build(&mut gui, |_| {})
            .into(),
    );
    let leaf = buttons[20];
    let row = Gui::row()
        .gap(MetricRole::SPACING_RELATED)
        .children(buttons)
        .build(&mut gui);
    let root = gui.root();
    gui.add_child(root, row);
    Case {
        name: "40 window buttons, squeezed or dropped",
        gui,
        width: 800,
        leaf,
        measures: None,
    }
}

/// Rows squeezed inside squeezed rows, `depth` deep with `breadth` children each, whose leaves count their measures.
fn nested_rows(theme: &Rc<Theme>, depth: u32, breadth: usize) -> Case {
    let mut gui = gui(theme, 400);
    let measures = Rc::new(Cell::new(0));
    fn build(gui: &mut Gui, depth: u32, breadth: usize, measures: &Rc<Cell<usize>>) -> NodeId {
        if depth == 0 {
            let probe = Probe {
                width: 200,
                min_width: 10,
                measures: measures.clone(),
            };
            return NodeBuilder::new()
                .shrink(Shrink::Squeeze)
                .build_widget(gui, probe)
                .into();
        }
        let children: Vec<NodeId> = (0..breadth).map(|_| build(gui, depth - 1, breadth, measures)).collect();
        Gui::row().shrink(Shrink::Squeeze).children(children).build(gui)
    }
    let row = build(&mut gui, depth, breadth, &measures);
    let mut leaf = row;
    while let Some(&first) = gui.children(leaf).first() {
        leaf = first;
    }
    let root = gui.root();
    gui.add_child(root, row);
    Case {
        name: "rows squeezed in rows, 3 deep",
        gui,
        width: 400,
        leaf,
        measures: Some((measures, breadth.pow(depth))),
    }
}

fn main() {
    let filter = std::env::args().skip(1).find(|arg| !arg.starts_with('-'));
    let theme = Rc::new(Theme::light());
    let cases = [rows(&theme), window_buttons(&theme), nested_rows(&theme, 3, 4)];
    if filter.as_ref().is_none_or(|filter| "list".contains(filter.as_str())) {
        long_list(&theme);
    }
    for mut case in cases {
        if filter
            .as_ref()
            .is_some_and(|filter| !case.name.contains(filter.as_str()))
        {
            continue;
        }
        case.gui.layout();
        for change in [Change::Resize, Change::Leaf] {
            let mut iteration = 0;
            let mut times = Vec::new();
            let mut measured = 0;
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(2) || times.len() < 10 {
                iteration += 1;
                change.apply(&mut case, iteration);
                if let Some((counter, _)) = &case.measures {
                    counter.set(0);
                }
                let before = Instant::now();
                case.gui.layout();
                black_box(&case.gui);
                times.push(before.elapsed());
                if let Some((counter, _)) = &case.measures {
                    measured += counter.get();
                }
            }
            let mean = times.iter().sum::<Duration>() / times.len() as u32;
            let fastest = times.iter().min().unwrap();
            print!(
                "{:<58} mean {:>9.1} µs   fastest {:>9.1} µs",
                format!("{}, {}", case.name, change.name()),
                mean.as_secs_f64() * 1e6,
                fastest.as_secs_f64() * 1e6
            );
            if let Some((_, leaves)) = &case.measures {
                let per_leaf = measured as f64 / times.len() as f64 / *leaves as f64;
                print!("   {per_leaf:.2} measures per leaf");
            }
            println!();
        }
    }
}
