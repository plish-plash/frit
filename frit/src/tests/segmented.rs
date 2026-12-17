//! Segmented controls: narrow segments and icon-only segments.

use super::*;

/// The widths of `control`'s segments, laid out.
fn segment_widths<T: Clone + 'static, M: 'static>(gui: &Gui, control: WidgetId<SegmentedControl<T, M>>) -> Vec<i32> {
    (gui.children(control).iter())
        .map(|segment| gui.get_area(*segment).unwrap().border_rect().width())
        .collect()
}

#[test]
fn narrow_segments_are_icon_buttons_wide() {
    let mut gui = test_gui();
    let workspaces = SegmentedControl::builder("Workspace", [(1, "1"), (2, "2"), (3, "3")])
        .narrow(true)
        .build(&mut gui, |_, _| {});
    let wide = SegmentedControl::builder("Size", [(1, "1"), (2, "2")]).build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[workspaces.into(), wide.into()]);
    let control = metric(&gui, MetricRole::CONTROL_HEIGHT);
    assert_eq!(segment_widths(&gui, workspaces), [control; 3]);
    assert_eq!(
        segment_widths(&gui, wide),
        [metric(&gui, MetricRole::BUTTON_MIN_WIDTH); 2]
    );
    // A longer label still fits.
    let long = SegmentedControl::builder("Long", [(1, "A long label")])
        .narrow(true)
        .build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[long.into()]);
    assert!(segment_widths(&gui, long)[0] > control);
}

#[test]
fn icon_segments_are_named_squares() {
    let mut gui = test_gui();
    let style = SegmentedControl::multiple_icon_builder(
        "Style",
        [
            ("bold", "Bold", IconRole::FORMAT_TEXT_BOLD),
            ("italic", "Italic", IconRole::FORMAT_TEXT_ITALIC),
        ],
    )
    .values(["italic"])
    .build(&mut gui, |_, _, _| {});
    column_gui(&mut gui, &[style.into()]);
    let control = metric(&gui, MetricRole::CONTROL_HEIGHT);
    assert_eq!(segment_widths(&gui, style), [control; 2]);
    let segments = gui.children(style).to_vec();
    // Each shows its icon alone, and is named by its option's name, which is its tooltip too.
    for (segment, name) in segments.iter().zip(["Bold", "Italic"]) {
        let children = gui.children(*segment);
        assert_eq!(children.len(), 1);
        assert!(
            gui.get_widget(WidgetId::<Icon>(children[0], std::marker::PhantomData))
                .is_some()
        );
        assert_eq!(gui.name(*segment), Some(name));
        assert_eq!(gui.tooltip(*segment), Some(name));
    }
    // They select like any segments.
    assert_eq!(style.values(&gui), ["italic"]);
    click(&mut gui, segments[0]);
    assert_eq!(style.values(&gui), ["bold", "italic"]);
}
