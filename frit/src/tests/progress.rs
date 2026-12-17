//! Progress bars: the bar's length, clamping, and what assistive technology reads.

use super::*;
use crate::accessibility::{access_id, accesskit::Role};

#[test]
fn bar_fills_the_track_from_its_start() {
    let track = PhysicalRect::new(PhysicalPoint::new(10, 20), PhysicalSize::new(200, 28));
    let rect = |value: f64| ProgressBar::bar_rect(value, track);
    assert_eq!(rect(0.0), None);
    assert_eq!(
        rect(0.5),
        Some(PhysicalRect::new(track.origin, PhysicalSize::new(100, 28)))
    );
    assert_eq!(rect(1.0), Some(track));
    // A little progress is drawn as long as the track is tall, so the bar's rounded ends keep their shape.
    assert_eq!(
        rect(0.01),
        Some(PhysicalRect::new(track.origin, PhysicalSize::new(28, 28)))
    );
}

#[test]
fn an_indeterminate_bar_moves_along_the_track_and_back() {
    let track = PhysicalRect::new(PhysicalPoint::new(10, 20), PhysicalSize::new(200, 28));
    let rects: Vec<_> = (0..=60)
        .map(|steps| ProgressBar::moving_bar_rect(steps, track))
        .collect();
    assert!(rects.iter().all(|rect| track.contains_rect(rect) && rect.width() == 50));
    assert_eq!((rects[0].min_x(), rects[30].max_x()), (track.min_x(), track.max_x()));
    assert_eq!((rects[60], rects[45]), (rects[0], rects[15]));
    assert!(rects.windows(2).all(|pair| pair[0] != pair[1]));
}

#[test]
fn an_indeterminate_bar_has_no_value_until_it_is_set() {
    let mut gui = test_gui();
    let bar = ProgressBar::builder("Download").indeterminate().build(&mut gui);
    gui.set_root(bar);
    gui.layout();
    let value = |gui: &Gui| {
        let update = gui.accessibility_tree();
        let (_, node) = (update.nodes.iter())
            .find(|(id, _)| *id == access_id(bar.into()))
            .unwrap();
        node.numeric_value()
    };
    assert_eq!((bar.value(&gui), value(&gui)), (None, None));
    bar.set_value(&mut gui, 0.5);
    assert_eq!((bar.value(&gui), value(&gui)), (Some(0.5), Some(50.0)));
    bar.set_indeterminate(&mut gui);
    assert_eq!(bar.value(&gui), None);
}

#[test]
fn value_is_clamped() {
    let mut gui = test_gui();
    let bar = ProgressBar::builder("Download").value(2.0).build(&mut gui);
    assert_eq!(bar.value(&gui), Some(1.0));
    bar.set_value(&mut gui, -1.0);
    assert_eq!(bar.value(&gui), Some(0.0));
}

#[test]
fn assistive_technology_reads_a_percentage() {
    let mut gui = test_gui();
    let bar = ProgressBar::builder("Download").value(0.425).build(&mut gui);
    gui.set_root(bar);
    gui.layout();
    let update = gui.accessibility_tree();
    let node = update
        .nodes
        .iter()
        .find(|(id, _)| *id == access_id(bar.into()))
        .map(|(_, node)| node)
        .unwrap();
    assert_eq!(
        (node.role(), node.label(), node.numeric_value(), node.value()),
        (Role::ProgressIndicator, Some("Download"), Some(43.0), Some("43%"))
    );
    assert!(!gui.get_widget(bar).unwrap().focusable());
}
