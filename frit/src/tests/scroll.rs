//! Scroll areas: nested clips and offsets, and pointer input inside scrolled content.

use std::{marker::PhantomData, rc::Rc};

use super::*;
use crate::render::ScrollRegion;

fn rect(x: i32, y: i32, width: i32, height: i32) -> PhysicalRect {
    PhysicalRect::new(PhysicalPoint::new(x, y), PhysicalSize::new(width, height))
}

#[test]
fn nested_scroll_regions_combine() {
    let outer = ScrollRegion::default().enter(rect(10, 10, 100, 100), PhysicalVector::new(0, -50));
    assert_eq!(outer.clip, Some(rect(10, 10, 100, 100)));
    // The inner scroll area is laid out at y = 80, so it is drawn at y = 30, and clipped by the outer one.
    let inner = outer.enter(rect(20, 80, 50, 200), PhysicalVector::new(-5, -20));
    assert_eq!(inner.clip, Some(rect(20, 30, 50, 80)));
    assert_eq!(inner.offset, PhysicalVector::new(-5, -70));
    // A scroll area scrolled entirely out of its parent's clip clips everything.
    let hidden = outer.enter(rect(20, 300, 50, 50), PhysicalVector::zero());
    assert_eq!(hidden.clip.map(|clip| clip.is_empty()), Some(true));
}

#[test]
fn scroll_offset_is_zero_when_content_fits() {
    let state = Rc::new(ScrollState::new());
    let area = Viewport::new(state.clone());
    state.set_position(1.0, true);
    let mut layout_area = Area::new();
    layout_area.content_rect = rect(0, 0, 100, 100);
    layout_area.children_size = PhysicalSize::new(100, 40);
    assert_eq!(area.scroll_offset(&layout_area), Some(PhysicalVector::zero()));
    layout_area.children_size = PhysicalSize::new(100, 300);
    assert_eq!(area.scroll_offset(&layout_area), Some(PhysicalVector::new(0, -200)));
}

/// A 200 × 100 scroll area holding five buttons, at the top left of a laid-out GUI. Returns the scroll area and the
/// buttons.
fn scrolled_buttons(gui: &mut Gui) -> (WidgetId<ScrollArea>, Vec<WidgetId<Button>>) {
    let buttons: Vec<_> = (0..5)
        .map(|i| Button::builder(&i.to_string()).build(gui, |_| {}))
        .collect();
    // 32 pixels tall whatever the theme's control height, so that the scroll distances below are fixed.
    for button in &buttons {
        gui.modify_style(*button, |style| style.min_size.height = 32);
    }
    let size = Size::new(200, 100);
    let container = ScrollArea::builder()
        .modify_style(|style| {
            style.min_size = size;
            style.max_size = size.into();
        })
        .children(buttons.iter().map(|button| NodeId::from(*button)))
        .vertical_scroll()
        .build(gui);
    let root = NodeBuilder::new()
        .modify_style(|style| style.cross_align = Align::Start)
        .child(container)
        .build(gui);
    gui.set_root(root);
    gui.layout();
    (container, buttons)
}

/// The viewport of the scroll area holding `content`, around the column that pads it.
fn viewport(gui: &Gui, content: impl Into<NodeId>) -> WidgetId<Viewport> {
    let mut id = content.into();
    loop {
        id = gui.parent(id).unwrap();
        if gui.get_widget::<Viewport>(WidgetId(id, PhantomData)).is_some() {
            return WidgetId(id, PhantomData);
        }
    }
}

/// The content rectangles of the scrollbars that are shown: neither they nor a node around them is hidden.
fn shown_scrollbars(gui: &Gui) -> Vec<PhysicalRect> {
    let shown = |mut id: NodeId| loop {
        if gui.nodes[id].area.hidden {
            return false;
        }
        match gui.parent(id) {
            Some(parent) => id = parent,
            None => return true,
        }
    };
    gui.nodes
        .iter()
        .filter(|(id, node)| {
            node.widget
                .as_ref()
                .is_some_and(|widget| widget.as_any().is::<Slider>())
                && shown(*id)
        })
        .map(|(_, node)| node.area.content_rect)
        .collect()
}

fn hovered(gui: &Gui, button: WidgetId<Button>) -> bool {
    gui.get_widget(button).unwrap().state() == ButtonState::Hover
}

#[test]
fn pointer_input_follows_scrolling() {
    let mut gui = test_gui();
    let (area, buttons) = scrolled_buttons(&mut gui);
    area.set_scroll(&mut gui, Axis::Vertical, 1.0);
    let viewport = viewport(&gui, buttons[0]);
    let offset = gui
        .get_widget(viewport)
        .unwrap()
        .scroll_offset(gui.area(viewport).unwrap())
        .unwrap();
    assert!(offset.y < 0);

    // The last button is drawn moved up by the offset, and that is where the pointer finds it.
    let last = gui.area(buttons[4]).unwrap().content_rect.center() + offset;
    send(&mut gui, InputEvent::MouseMotion(last));
    assert!(hovered(&gui, buttons[4]));
    assert!(buttons.iter().take(4).all(|button| !hovered(&gui, *button)));
}

#[test]
fn pointer_input_is_clipped() {
    let mut gui = test_gui();
    let (_, buttons) = scrolled_buttons(&mut gui);
    let clip = gui.area(viewport(&gui, buttons[0])).unwrap().content_rect;
    // The last button is laid out below the visible part of the scroll area.
    let last = gui.area(buttons[4]).unwrap().content_rect.center();
    assert!(!clip.contains(last));
    let (_, unhandled) = send(&mut gui, InputEvent::MouseMotion(last));
    assert!(!hovered(&gui, buttons[4]));
    assert!(unhandled.is_some());
}

#[test]
fn builder_style_and_parent_apply_to_the_frame() {
    let mut gui = test_gui();
    let root = NodeBuilder::new()
        .modify_style(|style| style.cross_align = Align::Start)
        .build(&mut gui);
    let content = gui.create_node(Style {
        min_size: Size::new(10, 1000),
        ..Default::default()
    });
    let size = Size::new(200, 100);
    let frame = ScrollArea::builder()
        .modify_style(|style| {
            style.min_size = size;
            style.max_size = size.into();
            // Replaced by the builder, which arranges the viewport and its scrollbar.
            style.direction = Direction::Column;
        })
        .parent(root)
        .child(content)
        .vertical_scroll()
        .build(&mut gui);
    gui.set_root(root);
    gui.layout();

    assert_eq!(gui.parent(frame), Some(root));
    let frame_rect = gui.area(frame).unwrap().content_rect;
    assert_eq!(frame_rect.size, PhysicalSize::new(200, 100));
    // The viewport and the scrollbar share the frame's content box side by side, with no gap.
    let area = viewport(&gui, content);
    let bar = metric(&gui, MetricRole::SCROLLBAR_WIDTH);
    assert_eq!(
        gui.area(area).unwrap().content_rect,
        PhysicalRect::new(frame_rect.origin, PhysicalSize::new(200 - bar, 100))
    );
}

#[test]
fn both_scrollbars() {
    let mut gui = test_gui();
    let content = gui.create_node(Style {
        min_size: Size::new(1000, 1000),
        ..Default::default()
    });
    let container = ScrollArea::builder()
        .child(content)
        .horizontal_scroll()
        .vertical_scroll()
        .build(&mut gui);
    gui.set_root(container);
    gui.layout();

    let area = viewport(&gui, content);
    assert!(gui.style(area).unwrap().overflow.all());
    // The scroll area's frame merges with the window's edges: the viewport fills the window, apart from a scrollbar on
    // the right and at the bottom.
    let bar = metric(&gui, MetricRole::SCROLLBAR_WIDTH);
    let (width, height) = (800 - bar, 600 - bar);
    assert_eq!(
        gui.area(area).unwrap().content_rect,
        PhysicalRect::new(PhysicalPoint::zero(), PhysicalSize::new(width, height))
    );
    let sliders = shown_scrollbars(&gui);
    assert_eq!(sliders.len(), 2);
    assert!(sliders.contains(&PhysicalRect::new(
        PhysicalPoint::new(width, 0),
        PhysicalSize::new(bar, height)
    )));
    assert!(sliders.contains(&PhysicalRect::new(
        PhysicalPoint::new(0, height),
        PhysicalSize::new(width, bar)
    )));
}

#[test]
fn scrollbars_show_only_while_the_content_does_not_fit() {
    let mut gui = test_gui();
    let content = gui.create_node(Style {
        min_size: Size::new(10, 10),
        ..Default::default()
    });
    let container = ScrollArea::builder()
        .child(content)
        .horizontal_scroll()
        .vertical_scroll()
        .build(&mut gui);
    gui.set_root(container);
    gui.layout();
    // The content fits, so the viewport fills the window, with no scrollbars.
    let area = viewport(&gui, content);
    let window = PhysicalRect::from_size(PhysicalSize::new(800, 600));
    assert_eq!(gui.area(area).unwrap().content_rect, window);
    assert!(shown_scrollbars(&gui).is_empty());

    // Too tall: only the vertical scrollbar, the whole height of the window.
    let bar = metric(&gui, MetricRole::SCROLLBAR_WIDTH);
    let grid = gui.theme().grid();
    gui.modify_style(content, |style| style.min_size = Size::new(10, 1000 / grid));
    gui.layout();
    assert!(!gui.needs_layout);
    assert_eq!(
        gui.area(area).unwrap().content_rect.size,
        PhysicalSize::new(800 - bar, 600)
    );
    assert_eq!(
        shown_scrollbars(&gui),
        [PhysicalRect::new(
            PhysicalPoint::new(800 - bar, 0),
            PhysicalSize::new(bar, 600)
        )]
    );

    // Wide enough to fit beside no scrollbar, but not beside the vertical one: both are shown.
    gui.modify_style(content, |style| {
        style.min_size = Size::new((800 - bar / 2) / grid, 1000 / grid)
    });
    gui.layout();
    assert_eq!(shown_scrollbars(&gui).len(), 2);

    // Short again, and as wide as the window: no scrollbars.
    gui.modify_style(content, |style| style.min_size = Size::new(800 / grid, 10));
    gui.layout();
    assert_eq!(gui.area(area).unwrap().content_rect, window);
    assert!(shown_scrollbars(&gui).is_empty());
}

#[test]
fn wrapped_text_shows_a_scrollbar_once() {
    let mut gui = test_gui();
    let text = "Words that wrap to many lines in a narrow scroll area. ".repeat(20);
    let label = Label::builder(&text).build(&mut gui);
    let container = ScrollArea::builder()
        .child(label)
        .vertical_scroll()
        .max_width(200 / gui.theme().grid())
        .max_height(100 / gui.theme().grid())
        .build(&mut gui);
    column_gui(&mut gui, &[container.into()]);
    // The label is measured at the viewport's width, beside the scrollbar it needs.
    assert!(!gui.needs_layout);
    let bar = metric(&gui, MetricRole::SCROLLBAR_WIDTH);
    let viewport = gui.area(viewport(&gui, label)).unwrap().content_rect;
    assert_eq!(viewport.width(), 200 - bar);
    assert!(gui.area(label).unwrap().content_rect.width() <= viewport.width());
    assert_eq!(shown_scrollbars(&gui).len(), 1);
}

#[test]
fn wheel_scrolls_area_under_pointer() {
    let mut gui = test_gui();
    let (area, buttons) = scrolled_buttons(&mut gui);
    // Five 32-pixel buttons in a 100-pixel area can scroll by 60 pixels, and a line is 48 pixels.
    let first = gui.area(buttons[0]).unwrap().content_rect.center();
    send(&mut gui, InputEvent::MouseMotion(first));
    let (redraw, unhandled) = send(&mut gui, wheel_down(1.0));
    assert!(redraw);
    assert_eq!(unhandled, None);
    assert_eq!(area.scroll(&gui, Axis::Vertical), 0.8);
    // The scrollbar shares the scroll position.
    let scrollbar = gui
        .nodes
        .values()
        .find_map(|node| node.widget.as_ref()?.as_any().downcast_ref::<Slider>())
        .unwrap();
    assert_eq!(scrollbar.value(), 0.8);
    // Scrolling stops at the end.
    send(&mut gui, wheel_down(1.0));
    assert_eq!(area.scroll(&gui, Axis::Vertical), 1.0);
}

#[test]
fn wheel_goes_to_outer_area_if_inner_cant_scroll() {
    let mut gui = test_gui();
    // An inner scroll area whose content fits, inside an outer one whose content doesn't.
    let inner_content = gui.create_node(Style {
        min_size: Size::new(10, 10),
        ..Default::default()
    });
    let inner = ScrollArea::builder()
        .child(inner_content)
        .vertical_scroll()
        .build(&mut gui);
    let filler = gui.create_node(Style {
        min_size: Size::new(10, 2000),
        ..Default::default()
    });
    let outer = ScrollArea::builder()
        .child(inner)
        .child(filler)
        .vertical_scroll()
        .build(&mut gui);
    gui.set_root(outer);
    gui.layout();
    let point = gui.area(inner_content).unwrap().content_rect.center();
    send(&mut gui, InputEvent::MouseMotion(point));
    send(&mut gui, wheel_down(1.0));
    assert_eq!(inner.scroll(&gui, Axis::Vertical), 0.0);
    assert!(outer.scroll(&gui, Axis::Vertical) > 0.0);
}

#[test]
fn wheel_lines_are_logical() {
    let mut gui = test_gui();
    gui.set_scale_factor(2.0);
    let (area, buttons) = scrolled_buttons(&mut gui);
    // At 2x, the five buttons are 320 pixels in a 200-pixel area, so the content can scroll by 120 pixels, and one
    // line is 96 pixels.
    let first = gui.area(buttons[0]).unwrap().content_rect.center();
    send(&mut gui, InputEvent::MouseMotion(first));
    send(&mut gui, wheel_down(1.0));
    assert_eq!(area.scroll(&gui, Axis::Vertical), 0.8);
}

#[test]
fn revealing_at_the_top() {
    let mut gui = test_gui();
    let (area, buttons) = scrolled_buttons(&mut gui);
    let content = |gui: &Gui| gui.area(gui.parent(buttons[0]).unwrap()).unwrap().content_rect;
    let top = |gui: &Gui, index: usize| {
        let button: WidgetId<Button> = buttons[index];
        gui.shown_rect(button, gui.root()).unwrap().min_y() - content(gui).min_y()
    };
    // The second is in view already, and stays where it is unless it is to be at the top.
    gui.reveal(buttons[1]);
    gui.layout();
    assert_eq!(area.scroll(&gui, Axis::Vertical), 0.0);
    gui.reveal_at_top(buttons[1]);
    gui.layout();
    assert_eq!(top(&gui, 1), 0);
    // From below too.
    gui.reveal_at_top(buttons[0]);
    gui.layout();
    assert_eq!(area.scroll(&gui, Axis::Vertical), 0.0);
    // There isn't enough below the last.
    gui.reveal_at_top(buttons[4]);
    gui.layout();
    assert_eq!(area.scroll(&gui, Axis::Vertical), 1.0);
}
