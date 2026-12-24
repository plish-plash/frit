//! Popups: placement against an anchor, input and focus, and surfaces of their own that a host gives them.

use super::*;

fn seen(log: &Log) -> Vec<(&'static str, bool)> {
    log.borrow_mut().drain(..).map(|s| (s.name, s.blocked)).collect()
}

/// A GUI holding a dropdown, laid out, with its menu open.
fn open_dropdown(gui: &mut Gui) -> (WidgetId<DropdownButton<i32>>, NodeId) {
    let dropdown = DropdownButton::builder("Choice", [(1, "One"), (2, "Two")]).build(gui, |_, _| {});
    let spacer = gui.create_node(Style {
        min_size: Size::new(10, 50),
        ..Default::default()
    });
    column_gui(gui, &[spacer, dropdown.into()]);
    click(gui, dropdown);
    let menu = gui.popups[0].node;
    (dropdown, menu)
}

#[test]
fn placement_flips_slides_and_shrinks() {
    let bounds = PhysicalRect::new(PhysicalPoint::origin(), PhysicalSize::new(100, 100));
    let place = |side, anchor: (i32, i32, i32, i32), size: (i32, i32)| {
        PopupPlacement {
            parent: None,
            anchor_rect: PhysicalRect::new(
                PhysicalPoint::new(anchor.0, anchor.1),
                PhysicalSize::new(anchor.2, anchor.3),
            ),
            side,
            size: PhysicalSize::new(size.0, size.1),
        }
        .place_in(bounds)
        .to_box2d()
    };
    let rect = |x0, y0, x1, y1| euclid::Box2D::new(PhysicalPoint::new(x0, y0), PhysicalPoint::new(x1, y1));
    // Below the anchor if it fits, else above it, else slid; along the anchor, slid to fit.
    assert_eq!(
        place(PopupSide::Below, (10, 10, 20, 10), (30, 40)),
        rect(10, 20, 40, 60)
    );
    assert_eq!(
        place(PopupSide::Below, (80, 70, 20, 10), (30, 40)),
        rect(70, 30, 100, 70)
    );
    assert_eq!(
        place(PopupSide::Below, (10, 30, 20, 10), (30, 70)),
        rect(10, 30, 40, 100)
    );
    // Larger than the bounds: shrunk.
    assert_eq!(
        place(PopupSide::Below, (10, 0, 20, 10), (300, 300)),
        rect(0, 0, 100, 100)
    );
    // Beside: right of the anchor, else left of it; level with its top, slid to fit.
    assert_eq!(
        place(PopupSide::Beside, (10, 10, 20, 10), (30, 40)),
        rect(30, 10, 60, 50)
    );
    assert_eq!(
        place(PopupSide::Beside, (60, 80, 20, 10), (30, 40)),
        rect(30, 60, 60, 100)
    );
}

#[test]
fn popups() {
    let mut gui = test_gui();
    let log = Log::default();
    let popup = Probe::create(&mut gui, &log, "popup", PhysicalSize::new(50, 20), Probe::pass);
    gui.layout();
    let anchor = anchor_at(&mut gui, 100, 200);
    gui.add_popup(popup, anchor, false);
    // A popup is laid out at its measured size, against its anchor.
    assert_eq!(
        gui.area(popup).unwrap().content_rect,
        PhysicalRect::new(PhysicalPoint::new(100, 200), PhysicalSize::new(50, 20))
    );
    gui.remove_popup(popup);
    assert!(gui.get_widget(popup).is_some(), "removing a popup doesn't delete it");
}

#[test]
fn dropdown_menu_opens_below_it() {
    let mut gui = test_gui();
    let (dropdown, menu) = open_dropdown(&mut gui);
    let dropdown = gui.area(dropdown).unwrap().border_rect();
    let menu = gui.area(menu).unwrap().border_rect();
    assert_eq!(menu.origin, PhysicalPoint::new(dropdown.min_x(), dropdown.max_y()));
}

#[test]
fn modal_popup_blocks_the_tree() {
    let mut gui = test_gui();
    let log = Log::default();
    let under = Probe::create(&mut gui, &log, "under", PhysicalSize::new(10, 10), Probe::block_over);
    gui.add_child(gui.root(), under);
    let popup = Probe::create(&mut gui, &log, "popup", PhysicalSize::new(10, 10), Probe::pass);
    gui.layout();
    let anchor = anchor_at(&mut gui, 100, 100);
    gui.add_popup(popup, anchor, true);
    // The pointer is over `under`, but the popup is modal: it sees the event first, and everything below it sees the
    // event blocked. The event is consumed, so it isn't returned to the host.
    for _ in 0..2 {
        let (_, unhandled) = send(&mut gui, motion(1, 1));
        assert_eq!(unhandled, None);
        assert_eq!(seen(&log), [("popup", false), ("under", true)]);
    }
    gui.remove_popup(popup);
    send(&mut gui, motion(1, 1));
    assert_eq!(seen(&log), [("under", false)]);
}

#[test]
fn popups_get_input_before_the_tree() {
    let mut gui = test_gui();
    let log = Log::default();
    let under = Probe::create(&mut gui, &log, "under", PhysicalSize::new(10, 10), Probe::block_over);
    gui.add_child(gui.root(), under);
    let first = Probe::create(&mut gui, &log, "first", PhysicalSize::new(10, 10), Probe::pass);
    let second = Probe::create(&mut gui, &log, "second", PhysicalSize::new(10, 10), Probe::block_over);
    gui.layout();
    let anchor = anchor_at(&mut gui, 0, 0);
    gui.add_popup(first, anchor, false);
    gui.add_popup(second, anchor, false);
    send(&mut gui, motion(5, 5));
    // The most recent popup is on top, and blocks the widgets below it.
    assert_eq!(seen(&log), [("second", false), ("first", true), ("under", true)]);
}

#[test]
fn popups_stay_inside_the_area() {
    let mut gui = test_gui();
    let log = Log::default();
    let popup = Probe::create(&mut gui, &log, "popup", PhysicalSize::new(50, 20), Probe::pass);
    gui.layout();
    let anchor = anchor_at(&mut gui, 780, 590);
    gui.add_popup(popup, anchor, false);
    let rect = |gui: &Gui| gui.area(popup).unwrap().content_rect;
    // There is no room below the anchor, so the popup flips above it, and slides left to fit.
    assert_eq!(
        rect(&gui),
        PhysicalRect::new(PhysicalPoint::new(750, 569), PhysicalSize::new(50, 20))
    );
    // When the area shrinks, the popup is moved back inside it.
    gui.set_root_area(PhysicalRect::new(PhysicalPoint::origin(), PhysicalSize::new(640, 480)));
    gui.layout();
    assert_eq!(
        rect(&gui),
        PhysicalRect::new(PhysicalPoint::new(590, 460), PhysicalSize::new(50, 20))
    );
    // When it grows again, the popup returns to its anchor.
    gui.set_root_area(PhysicalRect::new(PhysicalPoint::origin(), PhysicalSize::new(800, 600)));
    gui.layout();
    assert_eq!(
        rect(&gui),
        PhysicalRect::new(PhysicalPoint::new(750, 569), PhysicalSize::new(50, 20))
    );
}

#[test]
fn deleting_modal_popup_is_safe() {
    let mut gui = test_gui();
    let popup = gui.create_node(Style::default());
    gui.layout();
    let anchor = anchor_at(&mut gui, 100, 100);
    gui.add_popup(popup, anchor, true);
    gui.delete(popup);
    // Neither input nor layout may touch the deleted node.
    send(&mut gui, motion(1, 1));
    gui.request_layout(gui.root());
    gui.layout();
    assert!(gui.popups.is_empty());
}

#[test]
fn clear_removes_popups_and_capture() {
    let mut gui = test_gui();
    let popup = gui.create_node(Style::default());
    let anchor = anchor_at(&mut gui, 100, 100);
    gui.add_popup(popup, anchor, true);
    gui.captured = Some(popup);
    gui.clear();
    assert!(gui.popups.is_empty());
    assert_eq!(gui.captured, None);
}

#[test]
fn popups_opened_from_a_popup_close_with_it() {
    let mut gui = test_gui();
    gui.set_host_capabilities(HostCapabilities {
        popup_surfaces: true,
        ..Default::default()
    });
    let item = gui.create_node(Style {
        min_size: Size::new(40, 10),
        ..Default::default()
    });
    let menu = NodeBuilder::new().child(item).build(&mut gui);
    let submenu = gui.create_node(Style {
        min_size: Size::new(30, 30),
        ..Default::default()
    });
    gui.layout();
    let anchor = anchor_at(&mut gui, 100, 100);
    gui.add_popup(menu, anchor, true);
    gui.place_popup(
        menu,
        PhysicalRect::new(PhysicalPoint::new(100, 100), PhysicalSize::new(40, 10)),
    );
    gui.layout();
    gui.add_popup(submenu, PopupAnchor::Beside(item), true);
    // The submenu is placed against the item, on the menu's surface.
    let events = popup_events(&mut gui);
    let Some(PopupEvent::Opened { popup, placement, .. }) = events.last() else {
        panic!("expected the submenu to open, not {events:?}");
    };
    assert_eq!(*popup, submenu);
    assert_eq!(placement.parent, Some(menu));
    assert_eq!(placement.anchor_rect, gui.area(item).unwrap().border_rect());
    assert_eq!(placement.side, PopupSide::Beside);
    // Removing the menu closes the submenu first, as Wayland requires.
    gui.remove_popup(menu);
    assert_eq!(
        popup_events(&mut gui),
        [
            PopupEvent::Closed { popup: submenu },
            PopupEvent::Closed { popup: menu }
        ]
    );
    assert!(gui.popups.is_empty());
}

#[test]
fn host_gives_a_popup_a_surface() {
    let mut gui = test_gui();
    gui.set_host_capabilities(HostCapabilities {
        popup_surfaces: true,
        ..Default::default()
    });
    let (dropdown, menu) = open_dropdown(&mut gui);
    let size = gui.area(menu).unwrap().border_rect().size;
    assert_eq!(
        popup_events(&mut gui),
        [PopupEvent::Opened {
            popup: menu,
            placement: PopupPlacement {
                parent: None,
                anchor_rect: gui.area(dropdown).unwrap().border_rect(),
                side: PopupSide::Below,
                size,
            },
            modal: true,
        }]
    );
    // Until the host places it, the menu isn't shown to assistive technology.
    let ids = |gui: &Gui| {
        gui.accessibility_tree()
            .nodes
            .iter()
            .map(|(id, _)| *id)
            .collect::<Vec<_>>()
    };
    let menu_id = crate::accessibility::access_id(menu);
    assert!(!ids(&gui).contains(&menu_id));

    // The host places it at the bottom of the window, extending past it.
    let origin = PhysicalPoint::new(0, 580);
    gui.place_popup(menu, PhysicalRect::new(origin, size));
    draw(&mut gui);
    assert!(ids(&gui).contains(&menu_id));
    // It fills its own surface, in that surface's coordinates.
    assert_eq!(gui.area(menu).unwrap().border_rect(), PhysicalRect::from_size(size));
    // Clicking the second item on the popup's surface selects it.
    let item = menu_items(&gui, menu)[1];
    let center = gui.area(item).unwrap().content_rect.center();
    for event in [InputEvent::MouseMotion(center), press(), release()] {
        let (executor, unhandled) = gui.handle_popup_input(menu, event);
        assert_eq!(unhandled, None);
        executor.execute(&mut gui, &mut ());
    }
    assert_eq!(dropdown.value(&gui), Some(2));
    assert_eq!(popup_events(&mut gui), [PopupEvent::Closed { popup: menu }]);
    // Events for a popup without a surface of its own go back to the host.
    let (_, unhandled) = gui.handle_popup_input(menu, motion(1, 1));
    assert_eq!(unhandled, Some(motion(1, 1)));
}

#[test]
fn text_input_in_a_popup_on_its_own_surface() {
    let mut gui = test_gui();
    gui.set_host_capabilities(HostCapabilities {
        popup_surfaces: true,
        ..Default::default()
    });
    let field = TextField::builder("Name").build(&mut gui, |_, _| {});
    let popup = Gui::column().child(field).build(&mut gui);
    let anchor = anchor_at(&mut gui, 100, 100);
    gui.add_popup(popup, anchor, true);
    let size = gui.area(popup).unwrap().border_rect().size;
    let origin = PhysicalPoint::new(100, 110);
    gui.place_popup(popup, PhysicalRect::new(origin, size));
    draw(&mut gui);
    // The popup's field has the focus. Its caret is on the popup's surface, at the popup's position on the window's.
    let on_popup = gui.popup_text_input(popup).unwrap().area;
    assert!(PhysicalRect::from_size(size).contains_rect(&on_popup));
    assert_eq!(gui.text_input().unwrap().area, on_popup.translate(origin.to_vector()));
}

#[test]
fn click_on_the_window_closes_a_popup_on_its_own_surface() {
    let mut gui = test_gui();
    gui.set_host_capabilities(HostCapabilities {
        popup_surfaces: true,
        ..Default::default()
    });
    let (_, menu) = open_dropdown(&mut gui);
    let size = gui.area(menu).unwrap().border_rect().size;
    gui.place_popup(menu, PhysicalRect::new(PhysicalPoint::new(0, 580), size));
    popup_events(&mut gui);
    // A press on the window, away from where the menu's surface is, is outside the menu.
    send(&mut gui, motion(5, 10));
    send(&mut gui, press());
    assert_eq!(popup_events(&mut gui), [PopupEvent::Closed { popup: menu }]);
    assert!(gui.area(menu).is_none(), "the dropdown deleted its menu");
}

#[test]
fn dismissed_popup_tells_what_opened_it() {
    let mut gui = test_gui();
    gui.set_host_capabilities(HostCapabilities {
        popup_surfaces: true,
        ..Default::default()
    });
    let (dropdown, menu) = open_dropdown(&mut gui);
    let size = gui.area(menu).unwrap().border_rect().size;
    gui.place_popup(menu, PhysicalRect::new(PhysicalPoint::new(0, 580), size));
    popup_events(&mut gui);
    gui.dismiss_popup(menu).execute(&mut gui, &mut ());
    assert_eq!(popup_events(&mut gui), [PopupEvent::Closed { popup: menu }]);
    assert!(gui.area(menu).is_none(), "the dropdown deleted its menu");
    assert_eq!(
        gui.focused(),
        Some(dropdown.into()),
        "the focus went back to the dropdown"
    );
    // It opens again.
    click(&mut gui, dropdown);
    assert_eq!(gui.popups.len(), 1);
}

#[test]
fn popup_on_a_surface_follows_its_anchor() {
    let mut gui = test_gui();
    gui.set_host_capabilities(HostCapabilities {
        popup_surfaces: true,
        ..Default::default()
    });
    let (dropdown, menu) = open_dropdown(&mut gui);
    let size = gui.area(menu).unwrap().border_rect().size;
    gui.place_popup(menu, PhysicalRect::new(PhysicalPoint::new(0, 580), size));
    draw(&mut gui);
    popup_events(&mut gui);
    // A node above the dropdown grows, so the dropdown moves down, and the host is asked to move the menu.
    let spacer = gui.children(gui.root())[0];
    gui.modify_style(spacer, |style| style.min_size = Size::new(10, 80));
    draw(&mut gui);
    let anchor_rect = gui.area(dropdown).unwrap().border_rect();
    assert!(matches!(
        popup_events(&mut gui).as_slice(),
        [PopupEvent::Moved { popup, placement }] if *popup == menu && placement.anchor_rect == anchor_rect
    ));
    // Nothing changed since, so nothing is sent.
    gui.request_layout(gui.root());
    draw(&mut gui);
    assert_eq!(popup_events(&mut gui), []);
}

#[test]
fn refused_popup_is_drawn_inside_the_window() {
    let mut gui = test_gui();
    gui.set_host_capabilities(HostCapabilities {
        popup_surfaces: true,
        ..Default::default()
    });
    let (dropdown, menu) = open_dropdown(&mut gui);
    gui.refuse_popup(menu);
    draw(&mut gui);
    let dropdown = gui.area(dropdown).unwrap().border_rect();
    let menu_rect = gui.area(menu).unwrap().border_rect();
    assert_eq!(menu_rect.origin, PhysicalPoint::new(dropdown.min_x(), dropdown.max_y()));
    // The host is still told when it closes, since it was told it opened.
    send(&mut gui, tap(Key::Escape));
    assert_eq!(popup_events(&mut gui).last(), Some(&PopupEvent::Closed { popup: menu }));
}

#[test]
fn a_dropdowns_items_line_up_with_the_selected_option() {
    let mut gui = padded_gui();
    let options = [(1, "One"), (2, "An option with a long name")];
    let dropdown = DropdownButton::builder("Pick", options).build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[dropdown.into()]);
    let start = |gui: &Gui, label: WidgetId<Label>| {
        let line_start = gui.get_widget(label).unwrap().line_start();
        gui.area(label).unwrap().content_rect.min_x() + line_start.round() as i32
    };
    let shown = gui.get_widget(dropdown).unwrap().label();
    let shown = start(&gui, shown);
    click(&mut gui, dropdown);
    gui.layout();
    let menu = gui.popups[0].node;
    let menu_area = gui.area(menu).unwrap();
    let border = menu_area.background_rect.min_x() - menu_area.border_rect().min_x();
    let starts: Vec<i32> = (menu_items(&gui, menu).iter())
        .map(|item| start(&gui, gui.widget_id(gui.children(*item)[0]).unwrap()))
        .collect();
    // The menu is at the button's edge, and its items are inside its border.
    assert_eq!(starts, [shown + border; 2]);
}

/// A dropdown of 100 options with the last one selected, laid out.
fn long_dropdown(gui: &mut Gui) -> WidgetId<DropdownButton<i32>> {
    let options = (0..100).map(|option| (option, format!("Option number {option}")));
    let dropdown = DropdownButton::builder("Pick", options)
        .selected_index(99)
        .build(gui, |_, _| {});
    column_gui(gui, &[dropdown.into()]);
    dropdown
}
/// Whether all of the menu's item at `index` is in view, and none of its text is cut off.
fn item_in_view(gui: &Gui, menu: NodeId, index: usize) -> bool {
    let item = menu_items(gui, menu)[index];
    let label = gui.widget_id::<Label>(gui.children(item)[0]).unwrap();
    let shown = gui.shown_rect(item, menu).map(|rect| rect.size);
    shown == Some(gui.area(item).unwrap().border_rect().size) && !gui.get_widget(label).unwrap().is_shortened()
}

#[test]
fn a_menu_taller_than_the_window_scrolls() {
    let mut gui = padded_gui();
    let dropdown = long_dropdown(&mut gui);
    click(&mut gui, dropdown);
    gui.layout();
    let menu = gui.popups[0].node;
    let rect = gui.area(menu).unwrap().border_rect();
    assert_eq!(rect.height(), 600);
    // It opens at the selected option.
    assert!(item_in_view(&gui, menu, 99) && !item_in_view(&gui, menu, 0));
    // The arrow keys move the focus, and what gets it comes into view.
    send(&mut gui, tap(Key::ArrowDown));
    gui.layout();
    assert_eq!(gui.focused(), Some(menu_items(&gui, menu)[0]));
    assert!(item_in_view(&gui, menu, 0) && !item_in_view(&gui, menu, 99));
    // The wheel scrolls it, and a click on what is in view then picks it.
    send(&mut gui, InputEvent::MouseMotion(rect.center()));
    send(&mut gui, wheel_down(100.0));
    gui.layout();
    assert!(item_in_view(&gui, menu, 99));
    let last = gui.shown_rect(menu_items(&gui, menu)[98], menu).unwrap();
    for event in [InputEvent::MouseMotion(last.center()), press(), release()] {
        send(&mut gui, event);
    }
    assert_eq!(dropdown.value(&gui), Some(98));
    assert!(gui.popups.is_empty());
}

#[test]
fn a_menu_on_a_surface_too_small_for_it_scrolls() {
    let mut gui = padded_gui();
    gui.set_host_capabilities(HostCapabilities {
        popup_surfaces: true,
        ..Default::default()
    });
    let dropdown = long_dropdown(&mut gui);
    click(&mut gui, dropdown);
    let menu = gui.popups[0].node;
    let [PopupEvent::Opened { placement, .. }] = popup_events(&mut gui)[..] else {
        panic!("one popup opened");
    };
    // The host can't make it as high as it asks for.
    let place = |gui: &mut Gui, width: i32| {
        gui.place_popup(menu, PhysicalRect::from_size(PhysicalSize::new(width, 300)));
        gui.layout();
    };
    assert!(placement.size.height > 300);
    place(&mut gui, placement.size.width);
    // Then it needs a scrollbar, and asks for the width for it, once.
    let [PopupEvent::Moved { placement: wider, .. }] = popup_events(&mut gui)[..] else {
        panic!("the popup moved");
    };
    let bar = metric(&gui, MetricRole::SCROLLBAR_WIDTH);
    assert_eq!(wider.size, placement.size + PhysicalSize::new(bar, 0));
    place(&mut gui, wider.size.width);
    assert!(popup_events(&mut gui).is_empty());
    assert!(item_in_view(&gui, menu, 99));
}
