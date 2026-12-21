//! Sliders that show their value. Tests of dragging, ranges and steps are in `input.rs`.

use super::*;
use crate::accessibility::access_id;

/// A slider for a percentage, 200 pixels wide.
fn percent_slider(gui: &mut Gui) -> WidgetId<Slider> {
    let slider = Slider::builder("Volume", 0.0..=100.0)
        .step(1.0)
        .show_value(|volume| format!("{volume}%"))
        .modify_style(|style| style.min_size = Size::new(200, 28))
        .build(gui, |_, _| {});
    column_gui(gui, &[slider.into()]);
    slider
}
/// Where the slider's track is: the focus indicator is around it.
fn track(gui: &Gui, slider: WidgetId<Slider>) -> PhysicalRect {
    let area = gui.area(slider).unwrap();
    gui.get_widget(slider).unwrap().focus_rect(area, gui.theme())
}
/// The text assistive technology reads as the slider's value.
fn read_value(gui: &mut Gui, slider: WidgetId<Slider>) -> Option<String> {
    let update = gui.accessibility_tree();
    let (_, node) = (update.nodes.iter())
        .find(|(id, _)| *id == access_id(slider.into()))
        .unwrap();
    node.value().map(String::from)
}

#[test]
fn the_shown_value_follows_the_handle() {
    let mut gui = test_gui();
    let slider = percent_slider(&mut gui);
    assert_eq!(read_value(&mut gui, slider).as_deref(), Some("0%"));
    slider.set_value(&mut gui, 40.2);
    assert_eq!(read_value(&mut gui, slider).as_deref(), Some("40%"));
    gui.set_focus(slider);
    send(&mut gui, tap(Key::ArrowRight));
    assert_eq!(read_value(&mut gui, slider).as_deref(), Some("41%"));
    let end = track(&gui, slider).max_x() - 1;
    send(&mut gui, motion(end, 14));
    send(&mut gui, press());
    assert_eq!(read_value(&mut gui, slider).as_deref(), Some("100%"));

    let plain = Slider::builder("Volume", 0.0..=1.0).build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[plain.into()]);
    assert_eq!(read_value(&mut gui, plain), None);
    assert_eq!(track(&gui, plain), gui.area(plain).unwrap().border_rect());
}

#[test]
fn the_track_keeps_its_length() {
    let mut gui = test_gui();
    for scale in [1.0, 1.5] {
        gui.set_scale_factor(scale);
        let slider = percent_slider(&mut gui);
        let before = track(&gui, slider);
        let area = gui.area(slider).unwrap().content_rect;
        assert_eq!(before.min_x(), area.min_x());
        assert!(before.max_x() < area.max_x());
        for value in 0..=100 {
            slider.set_value(&mut gui, value.into());
            gui.layout();
            assert_eq!(track(&gui, slider), before, "at {value}%");
        }
    }
}

#[test]
fn the_track_leaves_space_for_the_longest_text() {
    let mut gui = test_gui();
    let build = |gui: &mut Gui, format: fn(f64) -> String| {
        Slider::builder("Autosave every", 0.0..=60.0)
            .step(1.0)
            .show_value(format)
            .build(gui, |_, _| {})
    };
    let short = build(&mut gui, |minutes| format!("{minutes} min"));
    let long = build(&mut gui, |minutes| match minutes {
        0.0 => "Only when it is closed".to_string(),
        minutes => format!("{minutes} min"),
    });
    // A slider without a minimum width is as wide as the shortest track, the gap and the text, whatever it shows now.
    let row = Gui::column()
        .child(short)
        .child(long)
        .cross_align(Align::Start)
        .build(&mut gui);
    column_gui(&mut gui, &[row]);
    let width = |gui: &Gui, slider| gui.area(slider).unwrap().content_rect.width();
    let before = width(&gui, long);
    assert!(before > width(&gui, short));
    assert_eq!(
        track(&gui, long).width(),
        metric(&gui, MetricRole::CONTROL_HEIGHT),
        "the shortest track is as long as the handle"
    );
    long.set_value(&mut gui, 5.0);
    gui.layout();
    assert_eq!(width(&gui, long), before);
}

#[test]
fn pressing_the_text_does_not_move_the_handle() {
    let mut gui = test_gui();
    let slider = percent_slider(&mut gui);
    let (text, track) = (gui.area(slider).unwrap().content_rect.max_x() - 4, track(&gui, slider));
    send(&mut gui, motion(text, 14));
    send(&mut gui, press());
    send(&mut gui, release());
    assert_eq!(slider.value(&gui), 0.0);
    // The handle's travel is the track's, not the whole slider's.
    send(&mut gui, motion(track.center().x, 14));
    send(&mut gui, press());
    assert_eq!(slider.value(&gui), 50.0);
}

#[test]
fn a_vertical_slider_shows_its_value_below_the_track() {
    let mut gui = test_gui();
    let slider = Slider::builder("Zoom", 50.0..=200.0)
        .vertical()
        .step(1.0)
        .show_value(|zoom| format!("{zoom}% of its size"))
        .modify_style(|style| style.min_size = Size::new(0, 200))
        .build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[slider.into()]);
    let area = gui.area(slider).unwrap().content_rect;
    let track = track(&gui, slider);
    let handle = metric(&gui, MetricRole::CONTROL_HEIGHT);
    assert_eq!(track.width(), handle, "the track is no wider for a wide text");
    assert!(area.width() > handle);
    assert!((track.center().x - area.center().x).abs() <= 1);
    assert_eq!(track.min_y(), area.min_y());
    assert!(track.max_y() < area.max_y());
}
