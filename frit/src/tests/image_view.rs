//! How an image view zooms and moves. Drawing it needs a device.

use std::cell::RefCell;

use super::*;

const VIEW: i32 = 400;

/// A view whose inside is 400 by 400 pixels, showing `image`, and the zooms it reported.
fn view_gui(gui: &mut Gui, image: impl Into<Image>) -> (WidgetId<ImageView>, Rc<RefCell<Vec<f32>>>) {
    let zooms = Rc::new(RefCell::new(Vec::new()));
    let reported = zooms.clone();
    let view = ImageView::builder("Image", image).build(gui, move |_, zoom| reported.borrow_mut().push(zoom));
    gui.set_root(view);
    resize(gui, view, VIEW);
    (view, zooms)
}
/// Makes the inside of the view `size` pixels square.
fn resize(gui: &mut Gui, view: WidgetId<ImageView>, size: i32) {
    for _ in 0..2 {
        let frame = gui
            .area(view)
            .map_or(0, |area| area.border_rect().width() - area.content_rect.width());
        gui.set_root_area(PhysicalRect::new(
            PhysicalPoint::origin(),
            PhysicalSize::new(size + frame, size + frame),
        ));
        gui.layout();
    }
    assert_eq!(gui.area(view).unwrap().content_rect.size, PhysicalSize::new(size, size));
}
fn image_rect(gui: &Gui, view: WidgetId<ImageView>) -> PhysicalRect {
    gui.get_widget(view).unwrap().image_rect()
}
fn rect(x: i32, y: i32, width: i32, height: i32) -> PhysicalRect {
    PhysicalRect::new(PhysicalPoint::new(x, y), PhysicalSize::new(width, height))
}
/// Moves the pointer to a point in the view.
fn point(gui: &mut Gui, view: WidgetId<ImageView>, x: i32, y: i32) {
    let origin = gui.area(view).unwrap().content_rect.origin;
    send(gui, motion(origin.x + x, origin.y + y));
}
fn scroll(gui: &mut Gui, x: f32, y: f32) {
    send(
        gui,
        InputEvent::MouseWheel(WheelDelta::Pixels(euclid::Vector2D::new(x, y))),
    );
}

#[test]
fn an_image_is_fitted_but_a_bitmap_isnt_enlarged() {
    let mut gui = test_gui();
    let (view, _) = view_gui(&mut gui, Bitmap::new(800, 400));
    assert_eq!(view.zoom(&gui), Some(0.5));
    assert_eq!(image_rect(&gui, view), rect(0, 100, 400, 200));
    resize(&mut gui, view, 200);
    assert_eq!(view.zoom(&gui), Some(0.25));

    view.set_image(&mut gui, Bitmap::new(100, 50));
    assert_eq!(view.zoom(&gui), Some(1.0));
    assert_eq!(image_rect(&gui, view), rect(50, 75, 100, 50));

    let svg = br#"<svg width="100" height="50" xmlns="http://www.w3.org/2000/svg"/>"#;
    view.set_image(&mut gui, Image::from_svg(svg).unwrap());
    assert_eq!(image_rect(&gui, view), rect(0, 50, 200, 100));
    assert!(view.is_fitted(&gui));
}

#[test]
fn a_hundred_percent_is_physical_pixels_of_a_bitmap_and_logical_ones_of_an_svg() {
    let mut gui = test_gui();
    gui.set_scale_factor(2.0);
    let (view, _) = view_gui(&mut gui, Bitmap::new(1000, 1000));
    view.set_zoom(&mut gui, ImageZoom::Scale(1.0));
    assert_eq!(image_rect(&gui, view).size, PhysicalSize::new(1000, 1000));
    let svg = br#"<svg width="1000" height="1000" xmlns="http://www.w3.org/2000/svg"/>"#;
    view.set_image(&mut gui, Image::from_svg(svg).unwrap());
    view.set_zoom(&mut gui, ImageZoom::Scale(1.0));
    assert_eq!(image_rect(&gui, view).size, PhysicalSize::new(2000, 2000));
}

#[test]
fn the_wheel_zooms_at_the_pointer() {
    let mut gui = test_gui();
    let (view, zooms) = view_gui(&mut gui, Bitmap::new(4000, 4000));
    point(&mut gui, view, 100, 300);
    // The pixel under the pointer.
    let under = |gui: &Gui| {
        let rect = image_rect(gui, view);
        let zoom = view.zoom(gui).unwrap();
        [(100 - rect.min_x()) as f32 / zoom, (300 - rect.min_y()) as f32 / zoom]
    };
    for _ in 0..12 {
        send(&mut gui, wheel_down(-1.0));
        for (now, start) in under(&gui).into_iter().zip([1000.0, 3000.0]) {
            assert!((now - start).abs() < 12.0, "{now} instead of {start}");
        }
    }
    assert!(zooms.borrow().contains(&1.0), "it stops at 100% on the way");
    assert_eq!(zooms.borrow().last().copied(), view.zoom(&gui));
    // All the way in, and all the way out, where it is fitted again.
    send(&mut gui, wheel_down(-100.0));
    send(&mut gui, wheel_down(-100.0));
    assert_eq!(view.zoom(&gui), Some(32.0));
    assert!(!view.is_fitted(&gui));
    send(&mut gui, wheel_down(100.0));
    send(&mut gui, wheel_down(100.0));
    assert!(view.is_fitted(&gui));
    assert_eq!(image_rect(&gui, view), rect(0, 0, 400, 400));
}

#[test]
fn dragging_moves_as_far_as_the_edges() {
    let mut gui = test_gui();
    let (view, _) = view_gui(&mut gui, Bitmap::new(1000, 200));
    point(&mut gui, view, 200, 200);
    assert_eq!(gui.cursor(), CursorIcon::Default);
    view.set_zoom(&mut gui, ImageZoom::Scale(1.0));
    assert_eq!(image_rect(&gui, view), rect(-300, 100, 1000, 200));
    send(&mut gui, press());
    point(&mut gui, view, 250, 260);
    assert_eq!(gui.cursor(), CursorIcon::Grabbing);
    // Up and down, it fits, so it stays in the middle.
    assert_eq!(image_rect(&gui, view), rect(-250, 100, 1000, 200));
    point(&mut gui, view, 900, 200);
    assert_eq!(image_rect(&gui, view), rect(0, 100, 1000, 200));
    send(&mut gui, release());
}

#[test]
fn a_double_click_switches_between_fitted_and_full_size() {
    let mut gui = test_gui();
    let (view, _) = view_gui(&mut gui, Bitmap::new(4000, 4000));
    let double_click = |gui: &mut Gui| {
        for event in [press(), release(), press(), release()] {
            send(gui, event);
        }
    };
    point(&mut gui, view, 100, 100);
    double_click(&mut gui);
    assert_eq!(view.zoom(&gui), Some(1.0));
    assert_eq!(image_rect(&gui, view).origin, PhysicalPoint::new(-900, -900));
    // A third and fourth press would go on counting, so the pointer moves in between.
    point(&mut gui, view, 300, 300);
    double_click(&mut gui);
    assert!(view.is_fitted(&gui));
}

#[test]
fn a_touchpad_moves_and_zooms_with_ctrl() {
    let mut gui = test_gui();
    let (view, _) = view_gui(&mut gui, Bitmap::new(1000, 1000));
    point(&mut gui, view, 200, 200);
    scroll(&mut gui, 0.0, -50.0);
    assert!(view.is_fitted(&gui));
    view.set_zoom(&mut gui, ImageZoom::Scale(1.0));
    scroll(&mut gui, -30.0, -50.0);
    assert_eq!(image_rect(&gui, view).origin, PhysicalPoint::new(-330, -350));
    send(&mut gui, InputEvent::ModifiersChanged(Modifiers::CTRL));
    scroll(&mut gui, 0.0, 50.0);
    assert_eq!(view.zoom(&gui), Some(1.25));
}

#[test]
fn arrow_keys_are_the_apps_while_all_of_the_image_shows() {
    let mut gui = test_gui();
    let (view, _) = view_gui(&mut gui, Bitmap::new(1000, 1000));
    gui.set_focus(view);
    let right = || key(Modifiers::NONE, Key::ArrowRight);
    assert!(send(&mut gui, right()).1.is_some());
    send(&mut gui, key(Modifiers::NONE, Key::Equal));
    let before = image_rect(&gui, view);
    assert!(send(&mut gui, right()).1.is_none());
    assert_eq!(image_rect(&gui, view).min_x(), before.min_x() - 48);
    send(&mut gui, key(Modifiers::NONE, Key::Minus));
    assert!(view.is_fitted(&gui));
}

#[test]
fn setting_what_is_shown_does_nothing() {
    let mut gui = test_gui();
    let image = Image::from(Bitmap::new(1000, 1000));
    let (view, _) = view_gui(&mut gui, image.clone());
    view.set_zoom(&mut gui, ImageZoom::Scale(1.0));
    draw(&mut gui);
    view.set_zoom(&mut gui, ImageZoom::Scale(1.0));
    view.set_image(&mut gui, image);
    assert!(!gui.needs_redraw());
    assert_eq!(view.zoom(&gui), Some(1.0));
}

#[test]
fn an_empty_image_is_harmless() {
    let mut gui = test_gui();
    let (view, zooms) = view_gui(&mut gui, Bitmap::new(0, 0));
    point(&mut gui, view, 10, 10);
    send(&mut gui, wheel_down(-1.0));
    send(&mut gui, press());
    point(&mut gui, view, 50, 50);
    view.zoom_in(&mut gui);
    assert_eq!(view.zoom(&gui), None);
    assert!(zooms.borrow().is_empty());
}
