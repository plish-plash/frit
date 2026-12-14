//! Times a full layout of a few trees that stress different parts of layout, without a GPU device or a window.
//!
//! Run it with `cargo bench -p silica-gui --bench layout`, optionally followed by part of a case's name to run only the
//! cases that contain it. Each case is laid out once to settle (a scroll area may ask for a second pass), then timed
//! over many layouts of the whole tree; the mean and the fastest are printed per layout. Cases whose leaves count their
//! measures also print how many times a leaf was measured per layout, which doesn't depend on the machine.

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

/// A tree to lay out, and the counter its probes share, if it has any.
struct Case {
    name: &'static str,
    gui: Gui,
    measures: Option<(Rc<Cell<usize>>, usize)>,
}

fn gui(theme: &Rc<Theme>, width: i32) -> Gui {
    let mut gui = Gui::new(theme.clone());
    gui.set_area(PhysicalRect::new(
        PhysicalPoint::origin(),
        PhysicalSize::new(width, 600),
    ));
    gui
}

/// A list of 2000 rows of text in a scroll area: many nodes, each measured once.
fn list(theme: &Rc<Theme>) -> Case {
    let mut gui = gui(theme, 800);
    let list = ListView::builder("Items", |gui, item: &usize| {
        Label::builder(&format!("Item number {item}, with some text after it"))
            .build(gui)
            .into()
    })
    .items(0..2000)
    .grow()
    .build(&mut gui, |_, _| {});
    let root = gui.root();
    gui.add_child(root, list);
    Case {
        name: "list of 2000 rows",
        gui,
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
    let row = Gui::row()
        .gap(MetricRole::SPACING_RELATED)
        .children(buttons)
        .build(&mut gui);
    let root = gui.root();
    gui.add_child(root, row);
    Case {
        name: "40 window buttons, squeezed or dropped",
        gui,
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
    let root = gui.root();
    gui.add_child(root, row);
    Case {
        name: "rows squeezed in rows, 3 deep",
        gui,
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
        let root = case.gui.root();
        case.gui.layout();
        let measures = case.measures.as_ref().map(|(counter, leaves)| {
            counter.set(0);
            case.gui.request_layout(root);
            case.gui.layout();
            counter.get() as f64 / *leaves as f64
        });
        let mut times = Vec::new();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) || times.len() < 10 {
            let before = Instant::now();
            case.gui.request_layout(root);
            case.gui.layout();
            black_box(&case.gui);
            times.push(before.elapsed());
        }
        let mean = times.iter().sum::<Duration>() / times.len() as u32;
        let fastest = times.iter().min().unwrap();
        print!(
            "{:<42} mean {:>9.1} µs   fastest {:>9.1} µs",
            case.name,
            mean.as_secs_f64() * 1e6,
            fastest.as_secs_f64() * 1e6
        );
        if let Some(measures) = measures {
            print!("   {measures:.1} measures per leaf");
        }
        println!();
    }
}
