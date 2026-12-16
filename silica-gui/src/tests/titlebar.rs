//! The title bar a backend draws: what it asks of the window when it is dragged, double-clicked, clicked with the
//! secondary button, or its buttons are clicked.

use super::*;

/// A title bar as the root of a laid-out GUI, and its buttons: minimize, maximize and close.
fn titlebar_gui(gui: &mut Gui) -> (WidgetId<TitleBar>, [NodeId; 3]) {
    let bar = TitleBar::builder("Notes").build(gui);
    // A column, so the bar is as wide as the window, with room for the title to the left of the buttons.
    let root = NodeBuilder::new()
        .modify_style(|style| style.direction = Direction::Column)
        .child(bar)
        .build(gui);
    gui.set_root(root);
    gui.layout();
    let children = gui.children(bar);
    let [.., minimize, maximize, close] = children[..] else {
        unreachable!()
    };
    (bar, [minimize, maximize, close])
}

#[test]
fn dragging_moves_the_window_and_double_clicking_maximizes_it() {
    let mut gui = test_gui();
    let (bar, _) = titlebar_gui(&mut gui);
    let rect = gui.get_area(bar).unwrap().content_rect;
    let (x, y) = (rect.min_x() + 20, rect.center().y);
    send(&mut gui, motion(x, y));
    send(&mut gui, press());
    // A small movement is part of a click.
    send(&mut gui, motion(x + 2, y));
    assert_eq!(window_requests(&mut gui), []);
    send(&mut gui, motion(x + 10, y));
    send(&mut gui, motion(x + 20, y));
    assert_eq!(window_requests(&mut gui), [WindowRequest::Move]);
    send(&mut gui, release());

    send(&mut gui, press());
    send(&mut gui, release());
    send(&mut gui, press());
    send(&mut gui, release());
    assert_eq!(window_requests(&mut gui), [WindowRequest::ToggleMaximized]);

    let secondary = |pressed| {
        InputEvent::MouseButton(Mouse {
            button: PointerButton::Secondary,
            pressed,
        })
    };
    send(&mut gui, secondary(true));
    send(&mut gui, secondary(false));
    let point = PhysicalPoint::new(x + 20, y);
    assert_eq!(window_requests(&mut gui), [WindowRequest::ShowMenu(point)]);
}

#[test]
fn the_buttons_ask_the_window() {
    let mut gui = test_gui();
    let (bar, [minimize, maximize, close]) = titlebar_gui(&mut gui);
    click(&mut gui, minimize);
    click(&mut gui, maximize);
    click(&mut gui, close);
    assert_eq!(
        window_requests(&mut gui),
        [
            WindowRequest::Minimize,
            WindowRequest::ToggleMaximized,
            WindowRequest::Close
        ]
    );
    // A maximized window's maximize button restores it.
    bar.set_maximized(&mut gui, true);
    assert_eq!(gui.name(maximize), Some("Restore"));
    // Buttons for what the desktop can't do are hidden.
    bar.set_controls(
        &mut gui,
        WindowControls {
            minimize: false,
            ..WindowControls::ALL
        },
    );
    assert_eq!(gui.get_style(minimize).unwrap().visibility, Visibility::Collapsed);
    assert_eq!(gui.get_style(close).unwrap().visibility, Visibility::Visible);
}

#[test]
fn the_title_is_centered_on_the_title_bar_where_it_fits() {
    let rect = |x, width| PhysicalRect::new(PhysicalPoint::new(x, 0), PhysicalSize::new(width, 20));
    let bar = rect(0, 400);
    // Room on both sides: centered on the bar, though the title's space isn't (app actions before it).
    assert_eq!(title_x(bar, rect(100, 200), 100), 150);
    // Too close to the buttons after it: as far toward the middle as it fits.
    assert_eq!(title_x(bar, rect(200, 150), 100), 200);
    assert_eq!(title_x(bar, rect(20, 200), 100), 120);
    // Wider than its space: at its start, where the ellipsis has shortened it to fit.
    assert_eq!(title_x(bar, rect(100, 50), 100), 100);
}

/// Lays `gui` out in a window `width` logical pixels wide.
fn resize(gui: &mut Gui, width: u32) {
    let width = (width as f32 * gui.scale_factor().get()).round() as i32;
    gui.set_area(PhysicalRect::new(
        PhysicalPoint::origin(),
        PhysicalSize::new(width, 600),
    ));
    gui.layout();
}

/// Whether each of `nodes` is dropped.
fn dropped<const N: usize>(gui: &Gui, nodes: [NodeId; N]) -> [bool; N] {
    nodes.map(|node| gui.get_area(node).unwrap().dropped)
}

#[test]
fn a_narrow_title_bar_keeps_the_close_button_longest() {
    for scale in [1.0, 1.25, 2.0] {
        let mut gui = padded_gui();
        gui.set_scale_factor(scale);
        let content = NodeBuilder::new().build(&mut gui);
        gui.set_root(content);
        // Without icons, the app actions show their names.
        let actions = ["New Window", "Open"].map(|name| Command::builder(name).build(&mut gui, |_| {}));
        gui.set_app_actions(actions);
        let mut frame = WindowFrame::new(&mut gui, "Notes");
        assert_eq!(frame.min_width(&mut gui), 0);
        frame.set_decorated(&mut gui, true);
        let children = gui.children(frame.titlebar().unwrap()).to_vec();
        let [bar, .., minimize, maximize, close] = children[..] else {
            unreachable!()
        };
        let [new, open, more] = gui.children(bar)[..] else {
            unreachable!()
        };
        let min_width = frame.min_width(&mut gui);

        resize(&mut gui, 800);
        assert_eq!(dropped(&gui, [new, open, more]), [false, false, true]);
        // At the minimum width, the app actions are in the menu, and nothing else is missing.
        resize(&mut gui, min_width);
        assert_eq!(dropped(&gui, [new, open, more]), [true, true, false]);
        assert_eq!(dropped(&gui, [bar, minimize, maximize, close]), [false; 4]);
        // Narrower, the "…" goes first, then minimize, then maximize.
        resize(&mut gui, min_width - 2);
        assert_eq!(
            dropped(&gui, [bar, minimize, maximize, close]),
            [true, false, false, false]
        );
        let button = metric(&gui, MetricRole::TITLEBAR_BUTTON_SIZE) as u32;
        let control = metric(&gui, MetricRole::CONTROL_HEIGHT) as u32;
        resize(&mut gui, min_width - control - 2);
        assert_eq!(
            dropped(&gui, [bar, minimize, maximize, close]),
            [true, true, false, false]
        );
        resize(&mut gui, min_width - control - button - 2);
        assert_eq!(
            dropped(&gui, [bar, minimize, maximize, close]),
            [true, true, true, false]
        );
        let window = gui.get_area(frame.node()).unwrap().border_rect();
        assert!(window.contains_rect(&gui.get_area(close).unwrap().border_rect()));
    }
}

#[test]
fn activating_a_window_changes_its_look_but_moves_nothing() {
    let mut gui = padded_gui();
    let content = NodeBuilder::new().build(&mut gui);
    gui.set_root(content);
    let mut frame = WindowFrame::new(&mut gui, "Notes");
    // The state is kept for when the frame is decorated.
    frame.set_active(&mut gui, false);
    frame.set_decorated(&mut gui, true);
    let titlebar = frame.titlebar().unwrap();
    assert_eq!(gui.surface(frame.node()), Some(SurfaceRole::WINDOW_INACTIVE));
    assert_eq!(gui.surface(titlebar), Some(SurfaceRole::TITLEBAR_INACTIVE));
    gui.layout();
    let nodes = [
        frame.node(),
        titlebar.into(),
        *gui.children(titlebar).last().unwrap(),
        content,
    ];
    let rects = |gui: &Gui| nodes.map(|node| gui.get_area(node).unwrap().border_rect());
    let inactive = rects(&gui);

    frame.set_active(&mut gui, true);
    assert_eq!(gui.surface(frame.node()), Some(SurfaceRole::WINDOW));
    assert_eq!(gui.surface(titlebar), Some(SurfaceRole::TITLEBAR));
    gui.layout();
    assert_eq!(rects(&gui), inactive);
}
