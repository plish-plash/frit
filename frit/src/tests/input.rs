//! Input routing: hover, press and click state, `Block` and `Grab`, unhandled events, and dispatch order.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use super::*;

/// A push button that counts its clicks, alone in a laid-out GUI. Returns the button, its click count, and a point
/// inside it.
fn button_gui(gui: &mut Gui, builder: ButtonBuilder<PushButton>) -> (WidgetId<Button>, Rc<Cell<u32>>, (i32, i32)) {
    let clicks = Rc::new(Cell::new(0));
    let button = {
        let clicks = clicks.clone();
        builder.build(gui, move |_| clicks.set(clicks.get() + 1))
    };
    column_gui(gui, &[button.into()]);
    let center = gui.area(button).unwrap().content_rect.center();
    (button, clicks, (center.x, center.y))
}

fn state(gui: &Gui, button: WidgetId<Button>) -> ButtonState {
    gui.get_widget(button).unwrap().state()
}

// Buttons

#[test]
fn a_content_button_is_selected_only_by_the_app() {
    let mut gui = test_gui();
    let clicks = Rc::new(Cell::new(0));
    let window = {
        let clicks = clicks.clone();
        let title = Label::builder("Terminal").build(&mut gui);
        Button::content_builder("Terminal")
            .child(title)
            .build(&mut gui, move |_| clicks.set(clicks.get() + 1))
    };
    column_gui(&mut gui, &[window.into()]);
    assert!(!window.is_selected(&gui));

    // Clicking calls the handler, and doesn't select the button.
    click(&mut gui, window);
    assert_eq!(clicks.get(), 1);
    assert!(!window.is_selected(&gui));

    window.set_selected(&mut gui, true);
    assert!(window.is_selected(&gui));
    assert!(gui.needs_redraw());
    // Nor does clicking a selected button deselect it.
    click(&mut gui, window);
    assert_eq!(clicks.get(), 2);
    assert!(window.is_selected(&gui));
}

#[test]
fn a_content_buttons_children_are_padded_and_spaced() {
    let mut gui = test_gui();
    let first = Label::builder("A").build(&mut gui);
    let second = Label::builder("B").build(&mut gui);
    let button = Button::content_builder("AB")
        .selected(true)
        .children([first.into(), second.into()])
        .build(&mut gui, |_| {});
    column_gui(&mut gui, &[button.into()]);
    assert!(button.is_selected(&gui));
    let content = gui.area(button).unwrap().border_rect();
    let first = gui.area(first).unwrap().border_rect();
    let second = gui.area(second).unwrap().border_rect();
    assert!(first.min_x() > content.min_x(), "padded from the start");
    assert!(second.min_x() > first.max_x(), "spaced apart");
    assert!(second.max_x() < content.max_x(), "padded from the end");
}

#[test]
fn button_hover() {
    let mut gui = test_gui();
    let (button, _, (x, y)) = button_gui(&mut gui, Button::builder("OK"));
    assert_eq!(state(&gui, button), ButtonState::Normal);

    let (redraw, unhandled) = send(&mut gui, motion(x, y));
    assert_eq!(state(&gui, button), ButtonState::Hover);
    assert!(redraw);
    assert_eq!(unhandled, None);

    // Moving within the button changes nothing.
    let (redraw, _) = send(&mut gui, motion(x + 1, y));
    assert!(!redraw);

    let (redraw, unhandled) = send(&mut gui, motion(700, 500));
    assert_eq!(state(&gui, button), ButtonState::Normal);
    assert!(redraw);
    assert!(unhandled.is_some());
}

#[test]
fn pointer_leaving_clears_hover() {
    let mut gui = test_gui();
    let (button, _, (x, y)) = button_gui(&mut gui, Button::builder("OK"));
    send(&mut gui, motion(x, y));
    let (redraw, unhandled) = send(&mut gui, InputEvent::MouseOut);
    assert_eq!(state(&gui, button), ButtonState::Normal);
    assert!(redraw);
    assert_eq!(unhandled, Some(InputEvent::MouseOut));
    // Until the pointer moves again, it isn't over the button, even though its last position is.
    send(&mut gui, key(Modifiers::NONE, Key::X));
    assert_eq!(state(&gui, button), ButtonState::Normal);
}

#[test]
fn button_click() {
    let mut gui = test_gui();
    let (button, clicks, (x, y)) = button_gui(&mut gui, Button::builder("OK"));
    send(&mut gui, motion(x, y));

    let (redraw, unhandled) = send(&mut gui, press());
    assert_eq!(state(&gui, button), ButtonState::Press);
    assert!(redraw);
    assert_eq!(unhandled, None);
    // Buttons activate on release.
    assert_eq!(clicks.get(), 0);

    let (_, unhandled) = send(&mut gui, release());
    assert_eq!(state(&gui, button), ButtonState::Hover);
    assert_eq!(clicks.get(), 1);
    assert_eq!(unhandled, None);
}

#[test]
fn dragging_off_cancels_click() {
    let mut gui = test_gui();
    let (button, clicks, (x, y)) = button_gui(&mut gui, Button::builder("OK"));
    send(&mut gui, motion(x, y));
    send(&mut gui, press());
    // The button captured the pointer, so it sees the motion outside it, and isn't pressed while the pointer is off.
    let (_, unhandled) = send(&mut gui, motion(700, 500));
    assert_eq!(unhandled, None);
    assert_eq!(state(&gui, button), ButtonState::Normal);
    send(&mut gui, motion(x, y));
    assert_eq!(state(&gui, button), ButtonState::Press);
    send(&mut gui, motion(700, 500));
    send(&mut gui, release());
    assert_eq!(clicks.get(), 0);
    assert_eq!(gui.captured, None);
}

#[test]
fn release_over_another_button_does_nothing() {
    let mut gui = test_gui();
    let clicks = Rc::new(Cell::new(Vec::new()));
    let make = |gui: &mut Gui, name: &'static str| {
        let clicks = clicks.clone();
        Button::builder(name).build(gui, move |_| {
            let mut list = clicks.take();
            list.push(name);
            clicks.set(list);
        })
    };
    let a = make(&mut gui, "a");
    let b = make(&mut gui, "b");
    column_gui(&mut gui, &[a.into(), b.into()]);
    let center = |gui: &Gui, button: WidgetId<Button>| gui.area(button).unwrap().content_rect.center();
    let (pa, pb) = (center(&gui, a), center(&gui, b));
    send(&mut gui, motion(pa.x, pa.y));
    send(&mut gui, press());
    send(&mut gui, motion(pb.x, pb.y));
    // `b` doesn't hover while `a` has the pointer captured.
    assert_eq!(state(&gui, b), ButtonState::Normal);
    send(&mut gui, release());
    assert_eq!(clicks.take(), Vec::<&str>::new());
    // After the release, `b` hovers when the pointer moves.
    send(&mut gui, motion(pb.x, pb.y + 1));
    assert_eq!(state(&gui, b), ButtonState::Hover);
}

#[test]
fn button_press_outside() {
    let mut gui = test_gui();
    let (button, clicks, _) = button_gui(&mut gui, Button::builder("OK"));
    send(&mut gui, motion(700, 500));
    let (_, unhandled) = send(&mut gui, press());
    assert_eq!(state(&gui, button), ButtonState::Normal);
    assert_eq!(clicks.get(), 0);
    assert!(matches!(unhandled, Some(InputEvent::MouseButton(_))));
}

#[test]
fn button_ignores_other_mouse_buttons() {
    let mut gui = test_gui();
    let (_, clicks, (x, y)) = button_gui(&mut gui, Button::builder("OK"));
    send(&mut gui, motion(x, y));
    send(
        &mut gui,
        InputEvent::MouseButton(Mouse {
            button: PointerButton::Secondary,
            pressed: true,
        }),
    );
    send(
        &mut gui,
        InputEvent::MouseButton(Mouse {
            button: PointerButton::Secondary,
            pressed: false,
        }),
    );
    assert_eq!(clicks.get(), 0);
    assert_eq!(gui.captured, None);
}

#[test]
fn disabled_button_blocks_without_reacting() {
    let mut gui = test_gui();
    let (button, clicks, (x, y)) = button_gui(&mut gui, Button::builder("OK").enabled(false));
    let (redraw, unhandled) = send(&mut gui, motion(x, y));
    assert!(!redraw);
    assert_eq!(unhandled, None);
    send(&mut gui, press());
    assert_eq!(gui.captured, None, "a disabled widget doesn't capture the pointer");
    send(&mut gui, release());
    assert_eq!(state(&gui, button), ButtonState::Normal);
    assert_eq!(clicks.get(), 0);
    // Enabled again, it works.
    gui.set_enabled(button, true);
    send(&mut gui, press());
    send(&mut gui, release());
    assert_eq!(clicks.get(), 1);
}

// Sliders, which capture the pointer while dragged

#[test]
fn slider_drag_captures() {
    let mut gui = test_gui();
    let value = Rc::new(Cell::new(None));
    let slider = {
        let value = value.clone();
        // A 132 pixel track with a 28 pixel handle leaves 104 pixels of travel.
        Slider::builder("Value", 0.0..=1.0)
            .modify_style(|style| style.min_size = Size::new(132, 32))
            .build(&mut gui, move |_, v| value.set(Some(v)))
    };
    column_gui(&mut gui, &[slider.into()]);
    assert_eq!(
        gui.area(slider).unwrap().content_rect,
        PhysicalRect::new(PhysicalPoint::origin(), PhysicalSize::new(132, 32))
    );

    send(&mut gui, motion(66, 16));
    send(&mut gui, press());
    assert_eq!(value.get(), Some(0.5));
    assert_eq!(slider.value(&gui), 0.5);

    // While dragging, the slider follows the pointer outside its track.
    let (_, unhandled) = send(&mut gui, motion(300, 300));
    assert_eq!(unhandled, None);
    assert_eq!(value.get(), Some(1.0));
    send(&mut gui, motion(-50, 300));
    assert_eq!(value.get(), Some(0.0));

    value.set(None);
    send(&mut gui, motion(-60, 300));
    assert_eq!(value.get(), None, "the handler is only called when the value changes");

    send(&mut gui, release());
    // After release, moving the pointer doesn't change the value, and events are no longer captured.
    let (_, unhandled) = send(&mut gui, motion(100, 100));
    assert_eq!(value.get(), None);
    assert!(unhandled.is_some());
}

#[test]
fn slider_handle_moves_from_where_it_was_grabbed() {
    let mut gui = test_gui();
    // A 128 pixel track with a 28 pixel handle leaves 100 pixels of travel, and the handle starts at 20..48.
    let slider = Slider::builder("Value", 0.0..=1.0)
        .value(0.2)
        .modify_style(|style| style.min_size = Size::new(128, 28))
        .build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[slider.into()]);
    // Pressing near the handle's right end doesn't move it, and the handle keeps that spot under the pointer.
    send(&mut gui, motion(45, 14));
    send(&mut gui, press());
    assert_eq!(slider.value(&gui), 0.2);
    send(&mut gui, motion(75, 14));
    assert_eq!(slider.value(&gui), 0.5);
    send(&mut gui, release());
    // A press on the track away from the handle brings the handle's middle to the pointer.
    send(&mut gui, motion(14, 14));
    send(&mut gui, press());
    assert_eq!(slider.value(&gui), 0.0);
    send(&mut gui, release());
}

#[test]
fn vertical_slider_has_zero_at_the_bottom() {
    let mut gui = test_gui();
    let slider = Slider::builder("Value", 0.0..=1.0)
        .vertical()
        .modify_style(|style| style.min_size = Size::new(28, 128))
        .build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[slider.into()]);
    // Dragging to the top raises the value to 1.
    send(&mut gui, motion(14, 114));
    send(&mut gui, press());
    assert_eq!(slider.value(&gui), 0.0);
    send(&mut gui, motion(14, -50));
    assert_eq!(slider.value(&gui), 1.0);
    send(&mut gui, release());
    // The press focused it, and Down lowers the value, so the handle moves down.
    send(&mut gui, tap(Key::ArrowDown));
    assert!(slider.value(&gui) < 1.0);
    // A press at the bottom finds the handle's middle there.
    send(&mut gui, motion(14, 114));
    send(&mut gui, press());
    assert_eq!(slider.value(&gui), 0.0);
}

#[test]
fn slider_starts_at_builder_value() {
    let mut gui = test_gui();
    let half = Slider::builder("Half", 0.0..=1.0).value(0.5).build(&mut gui, |_, _| {});
    let clamped = Slider::builder("Clamped", 0.0..=1.0)
        .value(2.0)
        .build(&mut gui, |_, _| {});
    assert_eq!(half.value(&gui), 0.5);
    assert_eq!(clamped.value(&gui), 1.0);
}

#[test]
fn slider_range_and_step() {
    let mut gui = test_gui();
    let minutes = Slider::builder("Minutes", 1.0..=60.0)
        .step(1.0)
        .value(10.4)
        // A 128 pixel track with a 28 pixel handle leaves 100 pixels of travel.
        .modify_style(|style| style.min_size = Size::new(128, 28))
        .build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[minutes.into()]);
    assert_eq!(minutes.value(&gui), 10.0);
    // The arrow keys move by a step, and Page Up by a fifth of the range in whole steps.
    gui.set_focus(minutes);
    send(&mut gui, tap(Key::ArrowRight));
    assert_eq!(minutes.value(&gui), 11.0);
    send(&mut gui, tap(Key::PageUp));
    assert_eq!(minutes.value(&gui), 23.0);
    // Pressing the track snaps to whole minutes: the handle's middle at 100 pixels is 86% of the travel, 51.74.
    send(&mut gui, motion(100, 14));
    send(&mut gui, press());
    assert_eq!(minutes.value(&gui), 52.0);
    send(&mut gui, release());
    send(&mut gui, tap(Key::End));
    assert_eq!(minutes.value(&gui), 60.0);

    // In a range that isn't a whole number of steps, the end is a value too.
    let thirds = Slider::builder("Thirds", 0.0..=10.0)
        .step(3.0)
        .build(&mut gui, |_, _| {});
    thirds.set_value(&mut gui, 9.6);
    assert_eq!(thirds.value(&gui), 9.0);
    thirds.set_value(&mut gui, 12.0);
    assert_eq!(thirds.value(&gui), 10.0);
}

#[test]
fn slider_without_travel() {
    let mut gui = test_gui();
    let value = Rc::new(Cell::new(None));
    let slider = {
        let value = value.clone();
        Slider::builder("Value", 0.0..=1.0).build(&mut gui, move |_, v| value.set(Some(v)))
    };
    // The track is exactly as long as the handle.
    column_gui(&mut gui, &[slider.into()]);
    assert_eq!(
        gui.area(slider).unwrap().content_rect.width(),
        metric(&gui, MetricRole::CONTROL_HEIGHT)
    );
    send(&mut gui, motion(20, 16));
    send(&mut gui, press());
    assert_eq!(slider.value(&gui), 0.0);
    assert_eq!(value.get(), None, "the value didn't change");
}

// Routing

#[test]
fn dispatch_order() {
    let mut gui = test_gui();
    let log = Log::default();
    let size = PhysicalSize::new(10, 10);
    let a1 = Probe::create(&mut gui, &log, "a1", size, Probe::pass);
    let a = Probe::create(&mut gui, &log, "a", size, Probe::pass);
    gui.add_child(a, a1);
    let b = Probe::create(&mut gui, &log, "b", size, Probe::pass);
    let root = Probe::create(&mut gui, &log, "root", size, Probe::pass);
    gui.add_child(root, a);
    gui.add_child(root, b);
    gui.set_root(root);
    gui.layout();

    send(&mut gui, motion(1, 1));
    // Depth-first, children before their parent, later children before earlier ones.
    assert_eq!(take_names(&log), ["b", "a1", "a", "root"]);
}

#[test]
fn block_marks_event_for_widgets_below() {
    let mut gui = test_gui();
    let log = Log::default();
    let size = PhysicalSize::new(50, 50);
    let below = Probe::create(&mut gui, &log, "below", size, Probe::block_over);
    let above = Probe::create(&mut gui, &log, "above", size, Probe::block_over);
    let root = NodeBuilder::new()
        .modify_style(|style| style.layout = Layout::Stack)
        .child(below)
        .child(above)
        .build(&mut gui);
    gui.set_root(root);
    gui.layout();

    let (_, unhandled) = send(&mut gui, motion(10, 10));
    assert_eq!(unhandled, None);
    // The widget below still sees the event, marked as blocked.
    assert_eq!(
        *log.borrow(),
        [
            Seen {
                name: "above",
                blocked: false,
                captured: false,
                focused: false
            },
            Seen {
                name: "below",
                blocked: true,
                captured: false,
                focused: false
            },
        ]
    );
}

#[test]
fn overlapping_buttons_only_topmost_hovers() {
    let mut gui = test_gui();
    let below = Button::builder("Below").build(&mut gui, |_| {});
    let above = Button::builder("Above").build(&mut gui, |_| {});
    let root = NodeBuilder::new()
        .modify_style(|style| style.layout = Layout::Stack)
        .child(below)
        .child(above)
        .build(&mut gui);
    gui.set_root(root);
    gui.layout();
    // Both buttons fill the stack's width and are centered vertically by their own cross alignment.
    assert_eq!(
        gui.area(above).unwrap().content_rect,
        gui.area(below).unwrap().content_rect
    );
    let center = gui.area(above).unwrap().content_rect.center();
    send(&mut gui, motion(center.x, center.y));
    assert_eq!(state(&gui, above), ButtonState::Hover);
    assert_eq!(state(&gui, below), ButtonState::Normal);
}

#[test]
fn press_captures_until_release() {
    let mut gui = test_gui();
    let log = Log::default();
    let size = PhysicalSize::new(10, 10);
    let child = Probe::create(&mut gui, &log, "child", size, Probe::pass);
    let captor = Probe::create(&mut gui, &log, "captor", size, Probe::block_over);
    gui.add_child(captor, child);
    let other = Probe::create(&mut gui, &log, "other", size, Probe::block_over);
    column_gui(&mut gui, &[captor.into(), other.into()]);

    send(&mut gui, motion(1, 1));
    send(&mut gui, press());
    assert_eq!(gui.captured, Some(captor.into()));
    take_names(&log);
    // Over `other`, the captor sees the event first, and everyone else sees it blocked.
    let (_, unhandled) = send(&mut gui, motion(1, 15));
    assert_eq!(unhandled, None);
    let seen = log
        .borrow_mut()
        .drain(..)
        .map(|s| (s.name, s.blocked, s.captured))
        .collect::<Vec<_>>();
    assert_eq!(
        seen,
        [("captor", false, true), ("other", true, false), ("child", true, false)]
    );
    // Key events aren't captured: they are routed normally.
    send(&mut gui, key(Modifiers::NONE, Key::A));
    assert_eq!(take_names(&log), ["other", "child", "captor"]);
    send(&mut gui, release());
    assert!(log.borrow()[0].captured, "the captor sees the release");
    assert_eq!(gui.captured, None);
}

#[test]
fn another_button_captures_only_if_asked() {
    struct Dragged(bool, Rc<Cell<bool>>);
    impl Widget for Dragged {
        fn measure(&mut self, _: PhysicalSizeLimit, _: &mut LayoutContext) -> PhysicalSize {
            PhysicalSize::new(10, 10)
        }
        fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
            self.1.set(input.captured);
            if self.0 && matches!(input.event, InputKind::PointerDown { .. }) {
                context.capture_pointer();
            }
            Probe::block_over(input, context.area())
        }
        fn draw(&mut self, _: &mut DrawContext) {}
        fn focusable(&self) -> bool {
            true
        }
    }
    let middle = |pressed| {
        InputEvent::MouseButton(Mouse {
            button: PointerButton::Middle,
            pressed,
        })
    };
    let mut gui = test_gui();
    let captured = Rc::new(Cell::new(false));
    let asks = gui.create_widget(Style::default(), Dragged(true, captured.clone()));
    let silent = gui.create_widget(Style::default(), Dragged(false, Rc::default()));
    column_gui(&mut gui, &[asks.into(), silent.into()]);

    send(&mut gui, motion(1, 15));
    send(&mut gui, middle(true));
    assert_eq!(gui.pointer_capture(), None);
    send(&mut gui, middle(false));

    send(&mut gui, motion(1, 1));
    send(&mut gui, middle(true));
    assert_eq!(gui.pointer_capture(), Some(asks.into()));
    assert_eq!(gui.focused(), None, "only the primary button moves the focus");
    // The other buttons don't end it, and it follows the pointer outside.
    send(&mut gui, press());
    send(&mut gui, release());
    send(&mut gui, motion(1, 100));
    assert!(captured.get());
    assert_eq!(gui.pointer_capture(), Some(asks.into()));
    send(&mut gui, middle(false));
    assert_eq!(gui.pointer_capture(), None);
}

#[test]
fn passing_widgets_dont_capture() {
    let mut gui = test_gui();
    let log = Log::default();
    let probe = Probe::create(&mut gui, &log, "probe", PhysicalSize::new(10, 10), Probe::pass);
    column_gui(&mut gui, &[probe.into()]);
    send(&mut gui, motion(1, 1));
    send(&mut gui, press());
    assert_eq!(gui.captured, None);
}

#[test]
fn double_click() {
    let mut gui = test_gui();
    let clicks = Rc::new(RefCell::new(Vec::new()));
    struct Clicks(Rc<RefCell<Vec<u32>>>);
    impl Widget for Clicks {
        fn measure(&mut self, _available_space: PhysicalSizeLimit, _context: &mut LayoutContext) -> PhysicalSize {
            PhysicalSize::new(10, 10)
        }
        fn input(&mut self, input: &GuiInput, _context: &mut InputContext) -> InputAction {
            if let InputKind::PointerDown { clicks, .. } = input.event {
                self.0.borrow_mut().push(clicks);
            }
            InputAction::Pass
        }
        fn draw(&mut self, _context: &mut DrawContext) {}
    }
    let widget = gui.create_widget(Style::default(), Clicks(clicks.clone()));
    column_gui(&mut gui, &[widget.into()]);
    let click_at = |gui: &mut Gui, x| {
        send(gui, motion(x, 1));
        send(gui, press());
        send(gui, release());
    };
    click_at(&mut gui, 1);
    click_at(&mut gui, 2);
    click_at(&mut gui, 3);
    // Too far from the last press.
    click_at(&mut gui, 9);
    // Too late.
    gui.set_double_click_time(std::time::Duration::ZERO);
    click_at(&mut gui, 9);
    assert_eq!(*clicks.borrow(), [1, 2, 3, 1, 1]);
}

#[test]
fn cursor_comes_from_the_widget_under_the_pointer() {
    struct Text;
    impl Widget for Text {
        fn measure(&mut self, _available_space: PhysicalSizeLimit, _context: &mut LayoutContext) -> PhysicalSize {
            PhysicalSize::new(20, 20)
        }
        fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
            let area = context.area();
            Probe::block_over(input, area)
        }
        fn draw(&mut self, _context: &mut DrawContext) {}
        fn cursor(&self, _pointer: PhysicalPoint, _area: &Area) -> CursorIcon {
            CursorIcon::Text
        }
    }
    let mut gui = test_gui();
    let text = gui.create_widget(Style::default(), Text);
    column_gui(&mut gui, &[text.into()]);
    send(&mut gui, motion(5, 5));
    assert_eq!(gui.cursor(), CursorIcon::Text);
    send(&mut gui, motion(500, 500));
    assert_eq!(gui.cursor(), CursorIcon::Default);
    // While captured, the cursor stays the captor's, wherever the pointer is.
    send(&mut gui, motion(5, 5));
    send(&mut gui, press());
    send(&mut gui, motion(500, 500));
    assert_eq!(gui.cursor(), CursorIcon::Text);
    send(&mut gui, release());
    send(&mut gui, motion(501, 500));
    assert_eq!(gui.cursor(), CursorIcon::Default);
}

#[test]
fn hidden_nodes_get_no_input() {
    let mut gui = test_gui();
    let log = Log::default();
    let visible = Probe::create(&mut gui, &log, "visible", PhysicalSize::new(10, 10), Probe::pass);
    let hidden = Probe::create(&mut gui, &log, "hidden", PhysicalSize::new(10, 10), Probe::pass);
    gui.modify_style(hidden, |style| style.visibility = Visibility::Hidden);
    column_gui(&mut gui, &[visible.into(), hidden.into()]);
    send(&mut gui, motion(1, 1));
    assert_eq!(take_names(&log), ["visible"]);
}

#[test]
fn overflowing_children_are_clipped() {
    let mut gui = test_gui();
    let log = Log::default();
    let probe = Probe::create(&mut gui, &log, "probe", PhysicalSize::new(20, 20), Probe::block_over);
    let parent = NodeBuilder::new()
        .modify_style(|style| style.max_size = Size::new(10, 10).into())
        .child(probe)
        .build(&mut gui);
    column_gui(&mut gui, &[parent]);
    assert!(gui.area(parent).unwrap().overflowed);
    // Inside the probe, but outside its parent.
    let (_, unhandled) = send(&mut gui, motion(15, 15));
    assert!(log.borrow().last().unwrap().blocked);
    assert!(unhandled.is_some());
    let (_, unhandled) = send(&mut gui, motion(5, 5));
    assert!(!log.borrow().last().unwrap().blocked);
    assert!(unhandled.is_none());
}

#[test]
fn unhandled_events_are_returned() {
    let mut gui = test_gui();
    let log = Log::default();
    let probe = Probe::create(&mut gui, &log, "probe", PhysicalSize::new(10, 10), Probe::pass);
    column_gui(&mut gui, &[probe.into()]);
    let (_, unhandled) = send(&mut gui, key(Modifiers::NONE, Key::Q));
    assert_eq!(unhandled, Some(key(Modifiers::NONE, Key::Q)));
    let (_, unhandled) = send(&mut gui, wheel_down(1.5));
    assert_eq!(unhandled, Some(wheel_down(1.5)));
}

#[test]
fn container_with_surface_blocks_pointer() {
    let mut gui = test_gui();
    let panel = NodeBuilder::new()
        .surface(SurfaceRole::PANEL)
        .modify_style(|style| style.min_size = Size::new(100, 100))
        .build(&mut gui);
    column_gui(&mut gui, &[panel]);
    let (_, unhandled) = send(&mut gui, motion(50, 50));
    assert_eq!(unhandled, None);
    let (_, unhandled) = send(&mut gui, motion(150, 50));
    assert!(unhandled.is_some());
}

#[test]
fn check_box_label_toggles_it() {
    let mut gui = test_gui();
    let count = Rc::new(Cell::new(0));
    let checkbox = {
        let count = count.clone();
        Button::checkbox_builder("Show toolbar").build(&mut gui, move |_, _| count.set(count.get() + 1))
    };
    // In a stretched column, the check box is as wide as the window.
    let root = NodeBuilder::new()
        .modify_style(|style| style.direction = Direction::Column)
        .child(checkbox)
        .build(&mut gui);
    gui.set_root(root);
    gui.layout();
    let area = gui.area(checkbox).unwrap().clone();
    let control = metric(&gui, MetricRole::CONTROL_HEIGHT);
    let click_at = |gui: &mut Gui, x: i32| {
        send(
            gui,
            InputEvent::MouseMotion(PhysicalPoint::new(x, area.content_rect.center().y)),
        );
        send(gui, press());
        send(gui, release());
    };
    // The box, and the label after it, toggle it.
    click_at(&mut gui, control / 2);
    click_at(&mut gui, area.children_size.width - 2);
    assert_eq!(count.get(), 2);
    assert!(!gui.get_widget(checkbox).unwrap().is_toggled());
    // The space after the label doesn't.
    click_at(&mut gui, area.children_size.width + 10);
    assert_eq!(count.get(), 2);
    // The focus indicator goes around the box.
    let focus = gui.get_widget(checkbox).unwrap().focus_rect(&area, gui.theme());
    assert_eq!(focus.size, PhysicalSize::splat(control));
}

#[test]
fn shortcut_keys_follow_the_layout_then_the_position() {
    assert_eq!(Key::for_shortcut(Some(Key::Enter), None, None), Some(Key::Enter));
    // Z is where Y is on a German keyboard.
    assert_eq!(Key::for_shortcut(None, Some('z'), Some(Key::Y)), Some(Key::Z));
    // A Cyrillic letter, and a digit typed with Shift, use the position.
    assert_eq!(Key::for_shortcut(None, Some('я'), Some(Key::Z)), Some(Key::Z));
    assert_eq!(Key::for_shortcut(None, Some('!'), Some(Key::Digit1)), Some(Key::Digit1));
    assert_eq!(Key::for_shortcut(None, None, None), None);
}

#[test]
fn typed_text_skips_shortcuts_and_control_characters() {
    assert_eq!(typed_text(Some("a"), Modifiers::NONE).as_deref(), Some("a"));
    assert_eq!(typed_text(Some("é"), Modifiers::SHIFT).as_deref(), Some("é"));
    assert_eq!(typed_text(Some("s"), Modifiers::CTRL), None);
    assert_eq!(typed_text(Some("\r"), Modifiers::NONE), None);
    assert_eq!(typed_text(Some("\u{1b}"), Modifiers::NONE), None);
    assert_eq!(typed_text(None, Modifiers::NONE), None);
}
