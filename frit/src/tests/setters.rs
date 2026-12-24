//! Setting what a widget shows already does nothing, so an app can set everything from its state after any change.

use super::*;

#[test]
fn setting_what_is_shown_changes_nothing() {
    let mut gui = test_gui();
    let label = Label::builder("Name").color(ColorRole::FOREGROUND_DIM).build(&mut gui);
    let link = || ["See ".into(), Span::link("the guide", 1), Span::code("frit")];
    let paragraph = Paragraph::builder(link()).build(&mut gui, |_, _| {});
    let field = TextField::builder("Name").text("Ada").build(&mut gui, |_, _| {});
    let check_box = Button::checkbox_builder("On").toggled(true).build(&mut gui, |_, _| {});
    let content = Label::builder("Window").build(&mut gui);
    let content_button = Button::content_builder("Window").child(content).build(&mut gui, |_| {});
    let slider = Slider::builder("Volume", 0.0..=1.0)
        .step(0.25)
        .value(0.5)
        .build(&mut gui, |_, _| {});
    let spin = SpinBox::builder("Size", 0.0..=9.0)
        .value(3.0)
        .build(&mut gui, |_, _| {});
    let options = [(1, "One"), (2, "Two")];
    let dropdown = DropdownButton::builder("Pick", options)
        .value(2)
        .build(&mut gui, |_, _| {});
    let segments = SegmentedControl::builder("Pick", options)
        .value(2)
        .build(&mut gui, |_, _| {});
    let progress = ProgressBar::builder("Download").value(0.5).build(&mut gui);
    let icon = Icon::builder(IconRole::EDIT_COPY).build(&mut gui);
    let image = Image::from_svg(br#"<svg width="8" height="8" xmlns="http://www.w3.org/2000/svg"/>"#).unwrap();
    let picture = Picture::decorative_builder(image.clone())
        .named(&["one", "two"])
        .build(&mut gui);
    let (first, second) = (Gui::column().build(&mut gui), Gui::column().build(&mut gui));
    let tabs = TabView::builder()
        .page("One", first)
        .page("Two", second)
        .build(&mut gui);
    let (first, second) = (Gui::column().build(&mut gui), Gui::column().build(&mut gui));
    let splitter = Splitter::builder("Panes", first, second).pane_width(50).build(&mut gui);
    let columns = [Column::text("Name", |item: &&str| item.to_string()).sort_by(|a, b| a.cmp(b))];
    let list = ListView::table_builder("Files", columns)
        .items(["a", "b"])
        .sort(Sort::ascending(0))
        .build(&mut gui, |_, _| {});
    list.set_selected_index(&mut gui, Some(1));
    let scroll = ScrollArea::builder().vertical_scroll().build(&mut gui);
    let rich = || [("Run ", SpanStyle::default()), ("ls", SpanStyle::code())];
    let rich_label = Label::builder("").build(&mut gui);
    rich_label.set_rich_text(&mut gui, rich());
    column_gui(
        &mut gui,
        &[
            label.into(),
            rich_label.into(),
            paragraph.into(),
            field.into(),
            check_box.into(),
            content_button.into(),
            slider.into(),
            spin.into(),
            dropdown.into(),
            segments.into(),
            progress.into(),
            icon.into(),
            picture.into(),
            tabs.into(),
            splitter.into(),
            list.into(),
            scroll.into(),
        ],
    );
    gui.set_tooltip(label, Some("Your name"));
    // The caret isn't at the end, where new text puts it.
    gui.set_focus(field);
    field.set_selection(&mut gui, 1..1);
    draw(&mut gui);
    assert!(!gui.needs_redraw() && !gui.needs_layout());

    label.set_text(&mut gui, "Name");
    rich_label.set_rich_text(&mut gui, rich());
    label.set_color(&mut gui, Some(ColorRole::FOREGROUND_DIM));
    paragraph.set_spans(&mut gui, link());
    field.set_text(&mut gui, "Ada");
    check_box.set_toggled(&mut gui, true);
    content_button.set_selected(&mut gui, false);
    // Compared as the control has it: snapped to its step, or rounded.
    slider.set_value(&mut gui, 0.52);
    spin.set_value(&mut gui, 3.2);
    dropdown.set_value(&mut gui, &2);
    dropdown.set_options(&mut gui, options);
    segments.set_value(&mut gui, &2);
    progress.set_value(&mut gui, 0.5);
    icon.set_icon(&mut gui, IconRole::EDIT_COPY);
    picture.set_image(&mut gui, image);
    picture.set_names(&mut gui, &["one", "two"]);
    picture.set_size(&mut gui, None);
    tabs.set_selected_index(&mut gui, 0);
    tabs.set_tab_label(&mut gui, 0, "One");
    splitter.set_pane_width(&mut gui, 50);
    splitter.set_pane_shown(&mut gui, true);
    list.set_selected_index(&mut gui, Some(1));
    list.set_sort(&mut gui, Some(Sort::ascending(0)));
    scroll.set_scroll(&mut gui, Axis::Vertical, 0.0);
    gui.set_name(field, "Name");
    gui.set_tooltip(label, Some("Your name"));
    gui.set_visibility(label, Visibility::Visible);
    gui.set_enabled(label, true);
    assert!(!gui.needs_redraw() && !gui.needs_layout());
    send(&mut gui, InputEvent::Text("x".to_string()));
    assert_eq!(field.text(&gui), "Axda");
}
