//! What a canvas's content sees. Drawing it needs a device.

use super::*;

/// Records what it sees, and uses what `uses` says it does.
struct Content {
    seen: Vec<CanvasInput>,
    uses: bool,
    clicked: EventFn<u32, Canvas<Content>>,
}

impl CanvasContent for Content {
    fn draw(&mut self, _context: &mut CanvasContext) {}
    fn input(&mut self, input: &CanvasInput, context: &mut InputContext) -> bool {
        self.seen.push(input.clone());
        if let CanvasEvent::PointerUp { click: true, .. } = input.event {
            context.queue(&self.clicked, 7);
        }
        self.uses
    }
    fn cursor(&self, _pointer: PhysicalPoint, held: Option<PointerButton>) -> CursorIcon {
        match held {
            Some(_) => CursorIcon::Grabbing,
            None => CursorIcon::Grab,
        }
    }
}

fn content(clicks: &Rc<RefCell<Vec<u32>>>) -> Content {
    let clicks = clicks.clone();
    Content {
        seen: Vec::new(),
        uses: false,
        clicked: EventFn::new(move |_, id| clicks.borrow_mut().push(id)),
    }
}

/// A canvas 200 by 100 pixels large inside, and where its inside starts.
fn canvas_gui(gui: &mut Gui, clicks: &Rc<RefCell<Vec<u32>>>) -> (WidgetId<Canvas<Content>>, PhysicalPoint) {
    let canvas = Canvas::builder("Model", content(clicks))
        .interactive()
        .min_size(Size::new(50, 25))
        .build(gui);
    column_gui(gui, &[canvas.into()]);
    let origin = gui.area(canvas).unwrap().content_rect.origin;
    (canvas, origin)
}

fn take(gui: &mut Gui, canvas: WidgetId<Canvas<Content>>) -> Vec<CanvasInput> {
    canvas.change(gui, |content| std::mem::take(&mut content.seen)).unwrap()
}

fn button(button: PointerButton, pressed: bool) -> Event {
    InputEvent::MouseButton(Mouse { button, pressed })
}

#[test]
fn a_drag_moves_from_the_press_and_goes_on_outside() {
    let mut gui = test_gui();
    let (canvas, origin) = canvas_gui(&mut gui, &Rc::default());
    let at = |x, y| motion(origin.x + x, origin.y + y);
    for held in [PointerButton::Primary, PointerButton::Middle] {
        send(&mut gui, at(20, 20));
        assert_eq!(gui.cursor(), CursorIcon::Grab);
        send(&mut gui, button(held, true));
        take(&mut gui, canvas);
        // Too little for a drag, then enough, then outside.
        for (x, moved) in [(21, 0), (60, 40), (-30, -90)] {
            send(&mut gui, at(x, 20));
            let seen = take(&mut gui, canvas);
            assert_eq!(seen.len(), 1);
            assert!(matches!(seen[0].event, CanvasEvent::PointerMove));
            assert_eq!(
                (seen[0].held, seen[0].moved),
                (Some(held), PhysicalVector::new(moved, 0))
            );
        }
        assert_eq!(seen_pointer(&mut gui, canvas, at(-40, 20)), PhysicalPoint::new(-40, 20));
        assert_eq!(gui.cursor(), CursorIcon::Grabbing);
        send(&mut gui, button(held, false));
        let up = take(&mut gui, canvas).remove(0);
        assert!(matches!(up.event, CanvasEvent::PointerUp { click: false, .. }));
        assert_eq!(up.held, Some(held));
        // It is outside now, so it is told once that the pointer left.
        send(&mut gui, at(-50, 20));
        send(&mut gui, at(-60, 20));
        let seen = take(&mut gui, canvas);
        assert_eq!(seen.len(), 1);
        assert!(matches!(seen[0].event, CanvasEvent::PointerLeave));
        assert_eq!(seen[0].held, None);
    }
}

fn seen_pointer(gui: &mut Gui, canvas: WidgetId<Canvas<Content>>, event: Event) -> PhysicalPoint {
    send(gui, event);
    take(gui, canvas).remove(0).pointer
}

#[test]
fn a_click_raises_the_contents_event_and_takes_the_focus() {
    let mut gui = test_gui();
    let clicks = Rc::default();
    let (canvas, origin) = canvas_gui(&mut gui, &clicks);
    send(&mut gui, motion(origin.x + 5, origin.y + 6));
    send(&mut gui, press());
    send(&mut gui, motion(origin.x + 6, origin.y + 6));
    send(&mut gui, release());
    assert_eq!(*clicks.borrow(), [7]);
    assert_eq!(gui.focused(), Some(canvas.into()));
}

#[test]
fn what_the_content_doesnt_use_goes_on() {
    let mut gui = test_gui();
    let (canvas, origin) = canvas_gui(&mut gui, &Rc::default());
    let ran = Rc::new(std::cell::Cell::new(0));
    let count = ran.clone();
    Command::builder("Fit")
        .shortcut(Shortcut::new(Modifiers::NONE, Key::F))
        .build(&mut gui, move |_| count.set(count.get() + 1));
    gui.set_focus(canvas);
    send(&mut gui, motion(origin.x + 5, origin.y + 5));
    let press_f = |gui: &mut Gui| {
        send(gui, key(Modifiers::NONE, Key::F));
    };
    press_f(&mut gui);
    assert_eq!(ran.get(), 1);
    canvas.change(&mut gui, |content| content.uses = true);
    take(&mut gui, canvas);
    press_f(&mut gui);
    assert_eq!(ran.get(), 1, "the content used the key");
    assert!(matches!(take(&mut gui, canvas)[0].event, CanvasEvent::Key(_)));
}

#[test]
fn the_wheel_scrolls_around_a_canvas_that_doesnt_use_it() {
    let mut gui = test_gui();
    let canvas = Canvas::builder("Model", content(&Rc::default()))
        .interactive()
        .min_size(Size::new(50, 1000))
        .build(&mut gui);
    let scroll = ScrollArea::builder().vertical_scroll().child(canvas).build(&mut gui);
    gui.set_root(scroll);
    gui.layout();
    let top = |gui: &mut Gui| {
        gui.layout();
        gui.scroll_offset(canvas, scroll)
    };
    let start = top(&mut gui);
    send(&mut gui, motion(100, 100));
    send(&mut gui, wheel_down(1.0));
    let scrolled = top(&mut gui);
    assert_ne!(scrolled, start);
    canvas.change(&mut gui, |content| content.uses = true);
    send(&mut gui, wheel_down(1.0));
    assert_eq!(top(&mut gui), scrolled);
}

#[test]
fn a_canvas_to_look_at_takes_no_input() {
    let mut gui = test_gui();
    let canvas = Canvas::builder("Chart", content(&Rc::default()))
        .min_size(Size::new(50, 25))
        .build(&mut gui);
    column_gui(&mut gui, &[canvas.into()]);
    send(&mut gui, motion(5, 5));
    let (_, unhandled) = send(&mut gui, press());
    assert!(unhandled.is_some());
    assert!(canvas.content(&gui).unwrap().seen.is_empty());
    gui.set_focus(canvas);
    assert_eq!(gui.focused(), None);
}
