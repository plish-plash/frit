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

/// A list of 2000 rows of text in a scroll area: many nodes, each measured once.
fn list(theme: &Rc<Theme>) -> Case {
    let mut gui = gui(theme, 800);
    let leaf = Rc::new(Cell::new(None));
    let middle = leaf.clone();
    let list = ListView::builder("Items", move |gui, item: &usize| {
        let label = Label::builder(&format!("Item number {item}, with some text after it")).build(gui);
        if *item == 1000 {
            middle.set(Some(label.into()));
        }
        label.into()
    })
    .items(0..2000)
    .grow()
    .build(&mut gui, |_, _| {});
    let root = gui.root();
    gui.add_child(root, list);
    Case {
        name: "list of 2000 rows",
        gui,
        width: 800,
        leaf: leaf.get().unwrap(),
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
    let cases = [list(&theme), window_buttons(&theme), nested_rows(&theme, 3, 4)];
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
