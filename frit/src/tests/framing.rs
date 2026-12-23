//! Borders and padding from the tree's structure: regions merging with the borders they reach, lines from border to
//! border, and padding from containers.

use super::*;

/// The window's area in `padded_gui`.
fn window() -> PhysicalRect {
    PhysicalRect::from_size(PhysicalSize::new(800, 600))
}

/// The frame around a list view's rows: the scroll area after its selection action bar, if it has one.
fn frame<T: 'static, M: 'static>(gui: &Gui, list: WidgetId<ListView<T, M>>) -> NodeId {
    *gui.children(list).last().unwrap()
}

/// A list view of a few names.
fn list() -> ListViewBuilder<String, SingleSelection> {
    ListView::builder("Items", |gui: &mut Gui, name: &String| {
        Label::builder(name).build(gui).into()
    })
    .items(["One", "Two", "Three"].map(String::from))
}

#[test]
fn a_region_filling_the_window_merges_with_its_edges() {
    let mut gui = padded_gui();
    let list = list().build(&mut gui, |_, _| {});
    gui.set_root(list);
    gui.layout();
    // The list extends over the window's padding, and its frame is the window's edge, so none of it is drawn.
    let frame = frame(&gui, list);
    assert_eq!(gui.area(frame).unwrap().border_rect(), window());
    assert_eq!(open_sides(&gui, frame), Sides::ALL);
}

#[test]
fn what_is_attached_to_a_region_lines_up_with_the_content_around_it() {
    let mut gui = padded_gui();
    let remove = Command::builder("Remove").build(&mut gui, |_| {});
    let list = list().grow().build(&mut gui, |_, _| {});
    list.set_selection_actions(&mut gui, [remove]);
    let check = Button::checkbox_builder("Check").build(&mut gui, |_, _| {});
    let group = GroupBox::builder("Group").child(check).build(&mut gui);
    let root = Gui::row().child(list).child(group).build(&mut gui);
    gui.set_root(root);
    gui.layout();
    let padding = gui.theme().metric_sides(MetricRole::WINDOW_PADDING).unwrap().sides;
    let related = metric(&gui, MetricRole::SPACING_RELATED);
    let bar = gui.children(list)[0];
    let button = gui.area(gui.children(bar)[0]).unwrap().border_rect();
    let frame = gui.area(frame(&gui, list)).unwrap().border_rect();
    let [heading, panel] = gui.children(group)[..] else {
        panic!()
    };
    let heading = gui.area(heading).unwrap().border_rect();
    let panel = gui.area(panel).unwrap().border_rect();
    // The list's bar and the group box's heading keep the window's padding from its edges, and the frames below them
    // merge with the window's edges at the bottom and sides, sharing one line between them.
    assert_eq!(button.origin, PhysicalPoint::new(padding[3] as i32, padding[0] as i32));
    assert_eq!(heading.min_y(), padding[0] as i32);
    assert_eq!(frame.min_y() - button.max_y(), related);
    assert_eq!((frame.min_x(), frame.max_y()), (0, 600));
    assert_eq!((panel.max_x(), panel.max_y()), (800, 600));
    assert_eq!(panel.min_x(), frame.max_x());
    assert!(open_sides(&gui, gui.children(group)[1]).left);
    // The heading is in line with the group box's content.
    let check = gui.area(check).unwrap().border_rect();
    assert_eq!(heading.min_x(), check.min_x());
}

#[test]
fn a_panel_in_a_corner_keeps_its_frame() {
    let mut gui = padded_gui();
    let panel = Gui::column()
        .surface(SurfaceRole::PANEL)
        .min_size(Size::new(100, 50))
        .build(&mut gui);
    let root = Gui::column().cross_align(Align::Start).child(panel).build(&mut gui);
    gui.set_root(root);
    gui.layout();
    // It reaches no two opposite sides of the window, so it stays padded from them, with all of its frame.
    let padding = gui.theme().metric_sides(MetricRole::WINDOW_PADDING).unwrap().sides;
    let rect = gui.area(panel).unwrap().border_rect();
    assert_eq!(rect.origin, PhysicalPoint::new(padding[3] as i32, padding[0] as i32));
    assert_eq!(open_sides(&gui, panel), Sides::NONE);
    let border = gui.theme().surface_border(SurfaceRole::PANEL).unwrap();
    let node = &gui.nodes[panel];
    assert_eq!(
        node.border,
        LogicalSideOffsets::new(border[0], border[1], border[2], border[3])
    );
}

#[test]
fn a_splitter_shares_its_lines_with_the_lists_in_it() {
    let mut gui = padded_gui();
    // A file manager: places beside a folder's name above its files.
    let places = list().build(&mut gui, |_, _| {});
    let title = Label::builder("Documents").build(&mut gui);
    let files = list().grow().build(&mut gui, |_, _| {});
    let content = Gui::column().child(title).child(files).build(&mut gui);
    let splitter = Splitter::builder("Places", places, content)
        .pane_width(200)
        .build(&mut gui);
    gui.set_root(splitter);
    gui.layout();
    let padding = metric(&gui, MetricRole::PANEL_PADDING);
    let panes = gui.children(splitter)[0];
    let line = gui.area(gui.children(panes)[1]).unwrap().content_rect;
    let (places, files) = (frame(&gui, places), frame(&gui, files));
    let (places_rect, files_rect) = (
        gui.area(places).unwrap().border_rect(),
        gui.area(files).unwrap().border_rect(),
    );
    let title = gui.area(title).unwrap().border_rect();

    // The splitter is the window's edge, and the lists fill its panes up to the divider's line, which runs from edge to
    // edge: every line is drawn once.
    assert_eq!(gui.area(splitter).unwrap().border_rect(), window());
    assert_eq!(open_sides(&gui, splitter), Sides::ALL);
    assert_eq!((line.min_y(), line.max_y()), (0, 600));
    assert_eq!(
        places_rect,
        PhysicalRect::new(PhysicalPoint::origin(), PhysicalSize::new(line.min_x(), 600))
    );
    assert_eq!(open_sides(&gui, places), Sides::ALL);
    assert_eq!(
        (files_rect.min_x(), files_rect.max_x(), files_rect.max_y()),
        (line.max_x(), 800, 600)
    );
    assert_eq!(
        open_sides(&gui, files),
        Sides {
            top: false,
            ..Sides::ALL
        }
    );
    // The title is padded from the line and the window's edge, and the files' frame from the title, by the
    // splitter's padding.
    assert_eq!(title.origin, PhysicalPoint::new(line.max_x() + padding, padding));
    assert_eq!(files_rect.min_y(), title.max_y() + padding);
}

#[test]
fn a_separator_runs_from_border_to_border() {
    let mut gui = padded_gui();
    let first = Label::builder("First").build(&mut gui);
    let separator = Separator::builder().build(&mut gui);
    let second = Label::builder("Second").build(&mut gui);
    let root = Gui::row().child(first).child(separator).child(second).build(&mut gui);
    gui.set_root(root);
    gui.layout();
    let padding = gui.theme().metric_sides(MetricRole::WINDOW_PADDING).unwrap().sides;
    let line = gui.area(separator).unwrap().border_rect();
    let first = gui.area(first).unwrap().border_rect();
    let second = gui.area(second).unwrap().border_rect();
    // It extends over the window's padding, and the labels are padded from it as from the window's edge.
    assert_eq!((line.min_y(), line.max_y()), (0, 600));
    assert_eq!(first.min_x(), padding[3] as i32);
    assert_eq!(line.min_x() - first.max_x(), padding[3] as i32);
    assert_eq!(second.min_x() - line.max_x(), padding[3] as i32);
}

#[test]
fn a_scroll_areas_content_is_padded_inside_its_frame() {
    let mut gui = padded_gui();
    let label = Label::builder("Long text").build(&mut gui);
    let area = ScrollArea::builder().child(label).vertical_scroll().build(&mut gui);
    gui.set_root(area);
    gui.layout();
    let padding = metric(&gui, MetricRole::PANEL_PADDING);
    // The frame merges with the window's edges, and the content scrolls padded inside it.
    assert_eq!(gui.area(area).unwrap().border_rect(), window());
    let label = gui.area(label).unwrap().border_rect();
    assert_eq!(label.origin, PhysicalPoint::new(padding, padding));
}

#[test]
fn a_tab_view_passes_the_window_edges_to_its_panel() {
    let mut gui = padded_gui();
    let page = Label::builder("Page").build(&mut gui);
    let tabs = TabView::builder().page("General", page).build(&mut gui);
    gui.set_root(tabs);
    gui.layout();
    let padding = gui.theme().metric_sides(MetricRole::WINDOW_PADDING).unwrap().sides;
    let panel = gui.parent(NodeId::from(page)).unwrap();
    let rect = gui.area(panel).unwrap().border_rect();
    // The panel merges with the window's sides and bottom; the tabs above it keep the window's padding from its edges.
    assert_eq!((rect.min_x(), rect.max_x(), rect.max_y()), (0, 800, 600));
    assert!(rect.min_y() > padding[0] as i32);
    assert_eq!(
        open_sides(&gui, panel),
        Sides {
            top: false,
            ..Sides::ALL
        }
    );
}

#[test]
fn a_root_with_an_apps_surface_is_padded_by_its_metric() {
    // A desktop panel's bar: drawn like a title bar and padded like one, rather than like a window.
    let extension = Extension::from_bytes(
        "bar",
        b"surfaces: { bar: titlebar }\nmetrics: { bar.padding: titlebar.padding }",
    )
    .unwrap();
    const BAR: SurfaceRole = SurfaceRole::new("bar");
    let mut gui = padded_gui();
    gui.set_theme(Rc::new(Theme::light().extend(&extension).unwrap()))
        .unwrap();
    gui.set_roles(RoleSet {
        surfaces: &[BAR],
        ..RoleSet::EMPTY
    })
    .unwrap();
    let button = Button::builder("Button").build(&mut gui, |_| {});
    let root = Gui::row().surface(BAR).child(button).build(&mut gui);
    gui.set_root(root);
    gui.layout();
    // The bar fills the window, merging with its edges, and its content is `titlebar.padding` from them.
    assert_eq!(gui.area(root).unwrap().border_rect(), window());
    assert_eq!(open_sides(&gui, root), Sides::ALL);
    let padding = metric(&gui, MetricRole::TITLEBAR_PADDING);
    let button = gui.area(button).unwrap().border_rect();
    assert_eq!(button.origin, PhysicalPoint::new(padding, padding));
}

#[test]
fn a_region_over_the_padding_is_not_clipped_when_something_overflows() {
    let mut gui = padded_gui();
    let list = ListView::builder("Items", |gui: &mut Gui, name: &String| {
        Label::builder(name).build(gui).into()
    })
    .items(vec!["A".to_string()])
    .build(&mut gui, |_, _| {});
    // Wider than the window, so the root's children don't fit.
    let wide = Button::builder("Wide").min_width(900).build(&mut gui, |_| {});
    let root = Gui::column().children([wide.into(), list.into()]).build(&mut gui);
    gui.set_root(root);
    gui.layout();
    assert!(gui.area(root).unwrap().overflowed);
    // The list merges with the window's edge, and can be clicked right up to it.
    let row = gui.get_widget(list).unwrap().row(0);
    let y = gui.area(row).unwrap().border_rect().center().y;
    send(&mut gui, motion(1, y));
    send(&mut gui, press());
    assert_eq!(list.selected_index(&gui), Some(0));
}

/// A heading of a text.
fn heading(gui: &mut Gui, text: &str) -> NodeId {
    let heading = Paragraph::builder([text.into()]).heading(HeadingLevel::H2);
    heading.build(gui, |_, _: ()| {}).into()
}
/// How far `below` is from `above`.
fn space_between(gui: &Gui, above: impl Into<NodeId>, below: impl Into<NodeId>) -> i32 {
    let rect = |node: NodeId| gui.area(node).unwrap().border_rect();
    rect(below.into()).min_y() - rect(above.into()).max_y()
}

#[test]
fn a_heading_has_the_space_of_a_section_above_it_unless_it_comes_first() {
    let mut gui = padded_gui();
    let (title, section) = (heading(&mut gui, "Title"), heading(&mut gui, "Section"));
    let [first, second, last] =
        ["One", "Two", "Three"].map(|text| Paragraph::builder([text.into()]).build(&mut gui, |_, _: ()| {}));
    let text = Document::builder("Text")
        .gap(MetricRole::SPACING_RELATED)
        .children([title, first.into(), second.into(), section, last.into()])
        .build(&mut gui);
    gui.set_root(text);
    gui.layout();
    let related = metric(&gui, MetricRole::SPACING_RELATED);
    let space = metric(&gui, MetricRole::SPACING_SECTION);
    assert!(space > related);
    let top = gui.theme().metric_sides(MetricRole::WINDOW_PADDING).unwrap().sides[0] as i32;
    assert_eq!(gui.area(title).unwrap().border_rect().min_y(), top);
    assert_eq!(space_between(&gui, title, first), related);
    assert_eq!(space_between(&gui, first, second), related);
    assert_eq!(space_between(&gui, second, section), space);
    assert_eq!(space_between(&gui, section, last), related);

    // Once what is above it is gone, it comes first.
    for node in [title, first.into(), second.into()] {
        gui.set_visibility(node, Visibility::Collapsed);
    }
    gui.layout();
    assert_eq!(gui.area(section).unwrap().border_rect().min_y(), top);
}

#[test]
fn a_heading_keeps_the_larger_of_the_spaces_above_it() {
    let mut gui = padded_gui();
    let line = Separator::builder().build(&mut gui);
    let below_line = heading(&mut gui, "Below a line");
    let column = Gui::column().child(line).child(below_line).build(&mut gui);
    // Beside a heading in a row, there is only the gap.
    let (before, after) = (heading(&mut gui, "Before"), heading(&mut gui, "After"));
    let row = Gui::row().child(before).child(after).build(&mut gui);
    let root = Gui::column().child(column).child(row).build(&mut gui);
    gui.set_root(root);
    gui.layout();
    let padding = gui.theme().metric_sides(MetricRole::WINDOW_PADDING).unwrap().sides[0] as i32;
    let space = metric(&gui, MetricRole::SPACING_SECTION);
    assert_eq!(space_between(&gui, line, below_line), padding.max(space));
    let rect = |node| gui.area(node).unwrap().border_rect();
    assert_eq!(rect(before).max_x(), rect(after).min_x());
    assert_eq!(rect(before).min_y(), rect(after).min_y());
}
