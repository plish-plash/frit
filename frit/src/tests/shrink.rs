//! Rows that shrink their content: labels that end in an ellipsis, and the buttons, tabs and dropdowns that are
//! squeezed in a row too narrow for them.

use super::*;

/// The label of a button, tab or dropdown `node`: its only label child.
fn label_of(gui: &Gui, node: impl Into<NodeId>) -> &Label {
    let node = node.into();
    gui.children(node)
        .iter()
        .find_map(|child| gui.get_widget(WidgetId::<Label>(*child, std::marker::PhantomData)))
        .unwrap()
}

/// Lays out `child` as the only child of a column `width` pixels wide, stretched across it.
fn in_column(gui: &mut Gui, width: i32, child: impl Into<NodeId>) {
    gui.set_area(PhysicalRect::new(
        PhysicalPoint::origin(),
        PhysicalSize::new(width, 600),
    ));
    let root = NodeBuilder::new()
        .modify_style(|style| style.direction = Direction::Column)
        .child(child)
        .build(gui);
    gui.set_root(root);
    gui.layout();
}

#[test]
fn an_ellipsized_label_fits_the_width_it_is_offered() {
    let gui = test_gui();
    let font_system = gui.font_system().clone();
    let font = crate::theme::font(gui.theme(), FontRole::BODY);
    let scale = ScaleFactor::identity();
    let mut text = TextLayout::new("A rather long title for a window");
    text.set_overflow(TextOverflow::Ellipsis);
    let whole = text.layout(&font_system, font, scale, None);
    assert!(!text.is_shortened());

    // Narrower: shortened to fit, on one line, and measured as wide as it was offered.
    let size = text.layout(&font_system, font, scale, Some(whole.width / 2));
    assert!(text.is_shortened());
    assert_eq!(size, PhysicalSize::new(whole.width / 2, whole.height));
    assert!(text.size().width <= whole.width / 2);
    assert_eq!(text.size().height, whole.height);
    assert_eq!(text.text(), "A rather long title for a window");

    // Too narrow for anything but the ellipsis, which overflows.
    let size = text.layout(&font_system, font, scale, Some(1));
    assert!(text.is_shortened());
    assert!(size.width > 1);

    // Wide enough again: whole.
    assert_eq!(text.break_lines(Some(whole.width)), whole);
    assert!(!text.is_shortened());
}

#[test]
fn squeezed_buttons_share_a_row_and_keep_their_names() {
    let mut gui = test_gui();
    let titles = [
        "Notes",
        "A very long document title in a text editor",
        "Another long window title, in a browser",
    ];
    let buttons: Vec<_> = titles
        .iter()
        .map(|title| Button::builder(title).shrink(Shrink::Squeeze).build(&mut gui, |_| {}))
        .collect();
    let row = Gui::row()
        .gap(MetricRole::SPACING_RELATED)
        .children(buttons.iter().map(|button| NodeId::from(*button)))
        .build(&mut gui);
    in_column(&mut gui, 400, row);

    let row_area = gui.get_area(row).unwrap();
    assert!(!row_area.overflowed);
    let last = gui.get_area(buttons[2]).unwrap().border_rect();
    assert!(last.max_x() <= 400, "the buttons overflow to {}", last.max_x());
    // The short title stays whole, and the long ones are shortened to about the same width.
    assert!(!label_of(&gui, buttons[0]).is_shortened());
    assert!(label_of(&gui, buttons[1]).is_shortened());
    assert!(label_of(&gui, buttons[2]).is_shortened());
    let width = |button: WidgetId<Button>| gui.get_area(button).unwrap().border_rect().width();
    assert!((width(buttons[1]) - width(buttons[2])).abs() <= 1);
    // The label keeps the whole title, which names the button.
    assert_eq!(label_of(&gui, buttons[1]).text(), titles[1]);
}

#[test]
fn buttons_that_dont_squeeze_overflow() {
    let mut gui = test_gui();
    let buttons: Vec<_> = (0..4)
        .map(|_| Button::builder("A long label on a button").build(&mut gui, |_| {}))
        .collect();
    let row = Gui::row()
        .children(buttons.iter().map(|button| NodeId::from(*button)))
        .build(&mut gui);
    in_column(&mut gui, 300, row);
    assert!(gui.get_area(buttons[3]).unwrap().border_rect().max_x() > 300);
    assert!(buttons.iter().all(|button| !label_of(&gui, *button).is_shortened()));
}

#[test]
fn tabs_are_squeezed_in_a_narrow_tab_view() {
    let mut gui = test_gui();
    let view = TabView::event_builder(Gui::column().build(&mut gui))
        .tabs(["General", "A tab with a long name", "Another tab with a long name"])
        .build(&mut gui, |_, _| {});
    in_column(&mut gui, 300, view);
    let bar = gui.children(view)[1];
    let tabs = gui.children(bar).to_vec();
    assert!(!gui.get_area(bar).unwrap().overflowed);
    assert!(!label_of(&gui, tabs[0]).is_shortened());
    assert!(label_of(&gui, tabs[1]).is_shortened());
    assert!(label_of(&gui, tabs[2]).is_shortened());

    // With room, they are whole.
    gui.set_area(PhysicalRect::new(PhysicalPoint::origin(), PhysicalSize::new(800, 600)));
    gui.layout();
    assert!(tabs.iter().all(|tab| !label_of(&gui, *tab).is_shortened()));
}

#[test]
fn a_dropdown_is_squeezed_before_a_button_beside_it() {
    let mut gui = test_gui();
    let dropdown = DropdownButton::builder("Font", [(0, "A font family with a very long name, Condensed")])
        .build(&mut gui, |_, _| {});
    let button = Button::builder("Apply").build(&mut gui, |_| {});
    let row = Gui::row().child(dropdown).child(button).build(&mut gui);
    in_column(&mut gui, 200, row);
    assert!(!gui.get_area(row).unwrap().overflowed);
    assert!(label_of(&gui, dropdown).is_shortened());
    assert!(!label_of(&gui, button).is_shortened());
}

#[test]
fn squeezed_buttons_with_icons_and_content_get_as_narrow_as_labeled_ones() {
    let mut gui = test_gui();
    let title = "Quarterly report, final draft (2).odt — LibreOffice Writer";
    let labeled = Button::builder(title).shrink(Shrink::Squeeze).build(&mut gui, |_| {});
    let with_icon = Button::builder(title)
        .icon(IconRole::DOCUMENT_OPEN)
        .shrink(Shrink::Squeeze)
        .build(&mut gui, |_| {});
    let icon = Picture::decorative_builder(Bitmap::new(16, 16))
        .size(Size::new(4, 4))
        .build(&mut gui);
    let label = Label::builder(title)
        .ellipsize()
        .shrink(Shrink::Squeeze)
        .build(&mut gui);
    let content = Button::content_builder(title)
        .shrink(Shrink::Squeeze)
        .children([icon.into(), label.into()])
        .build(&mut gui, |_| {});
    let row = Gui::row()
        .gap(MetricRole::SPACING_RELATED)
        .children([labeled.into(), with_icon.into(), content.into()])
        .build(&mut gui);
    // Too narrow for any of them at its minimum width: each is squeezed to it, padding included.
    in_column(&mut gui, 100, row);
    let width = |gui: &Gui, node: NodeId| gui.get_area(node).unwrap().border_rect().width();
    assert_eq!(width(&gui, with_icon.into()), width(&gui, labeled.into()));
    assert_eq!(width(&gui, content.into()), width(&gui, labeled.into()));
    // The content is padded inside the button, and the title ends in an ellipsis.
    let button = gui.get_area(content).unwrap().border_rect();
    let icon = gui.get_area(icon).unwrap().border_rect();
    assert!(icon.min_x() > button.min_x());
    assert!(gui.get_widget(label).unwrap().is_shortened());
}
