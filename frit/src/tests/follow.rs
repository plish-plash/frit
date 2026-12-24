//! Following the app's state: when the functions run, and how each control shows a value that it can also change.

use std::cell::Cell;

use super::*;

#[derive(Default)]
struct State {
    name: String,
    /// What a handler refused, which the app doesn't keep.
    refused: usize,
    size: f64,
    level: u32,
    on: bool,
    pick: u8,
    picks: Vec<u8>,
    items: Vec<String>,
    progress: Option<f64>,
}

/// Routes `event` and runs what it raised with `state`, as a host does.
fn send_to(gui: &mut Gui, event: Event, state: &mut State) {
    draw(gui);
    let (executor, _) = gui.handle_input(event);
    executor.execute(gui, state);
}
fn click_with(gui: &mut Gui, node: impl Into<NodeId>, state: &mut State) {
    draw(gui);
    let center = gui.area(node.into()).unwrap().content_rect.center();
    for event in [InputEvent::MouseMotion(center), press(), release()] {
        send_to(gui, event, state);
    }
}
/// The text field in a spin box.
fn field_of(gui: &Gui, spin: WidgetId<SpinBox>) -> WidgetId<TextField> {
    WidgetId(gui.children(spin)[0], std::marker::PhantomData)
}
/// What the host does after app code changed the state outside handlers.
fn change(gui: &mut Gui, state: &mut State, change: impl FnOnce(&mut State)) {
    change(state);
    gui.state_changed();
    if gui.has_queued_events() {
        EventExecutor::new().execute(gui, state);
    }
}
fn typed(gui: &mut Gui, text: &str, state: &mut State) {
    send_to(gui, InputEvent::Text(text.to_string()), state);
}

#[test]
fn functions_run_when_the_state_may_have_changed() {
    let mut gui = test_gui();
    let mut state = State::default();
    let button = Button::builder("Add").build(&mut gui, |mut context| {
        context.app::<State>().items.push("one".to_string())
    });
    let label = Label::builder("").build(&mut gui);
    assert!(!gui.has_queued_events());
    let runs = Rc::new(Cell::new(0));
    let count = runs.clone();
    label.follow(&mut gui, move |state: &State| {
        count.set(count.get() + 1);
        format!("{} items", state.items.len())
    });
    column_gui(&mut gui, &[button.into(), label.into()]);
    // Before the first frame.
    assert!(gui.has_queued_events());
    EventExecutor::new().execute(&mut gui, &mut state);
    assert_eq!((label.text(&gui).as_str(), runs.get()), ("0 items", 1));
    assert!(!gui.has_queued_events());
    // After handlers.
    assert!(!gui.take_handlers_ran());
    click_with(&mut gui, button, &mut state);
    assert_eq!(label.text(&gui), "1 items");
    assert!(gui.take_handlers_ran());
    // Input that raises nothing runs nothing.
    let before = runs.get();
    send_to(&mut gui, motion(1, 1), &mut state);
    assert_eq!(runs.get(), before);
    assert!(!gui.take_handlers_ran());
    // When told to, and only until it is deleted.
    change(&mut gui, &mut state, |state| state.items.clear());
    assert_eq!((label.text(&gui).as_str(), runs.get()), ("0 items", before + 1));
    gui.delete(label);
    change(&mut gui, &mut state, |state| state.items.clear());
    assert_eq!(runs.get(), before + 1);
    assert!(!gui.has_queued_events());
}

#[test]
#[should_panic(
    expected = "a function that follows the app state asked for app state of type `alloc::string::String`, \
                           but the host passed `u32`"
)]
fn another_type_of_state_panics() {
    let mut gui = test_gui();
    let label = Label::builder("").build(&mut gui);
    label.follow(&mut gui, |text: &String| text.clone());
    EventExecutor::new().execute(&mut gui, &mut 1u32);
}

#[test]
fn changes_run_outside_in_and_only_for_another_key() {
    let mut gui = test_gui();
    let mut state = State {
        items: vec!["a".to_string(), "b".to_string()],
        ..State::default()
    };
    let list = Gui::column().build(&mut gui);
    let builds = Rc::new(Cell::new(0));
    let count = builds.clone();
    gui.follow_changes(
        list,
        |_, state: &State| state.items.len(),
        move |gui, _, len| {
            count.set(count.get() + 1);
            gui.delete_children(list);
            for index in 0..*len {
                // Its label would panic if it ran for an item that is gone.
                let label = Label::builder("").parent(list).build(gui);
                label.follow(gui, move |state: &State| state.items[index].clone());
            }
        },
    );
    column_gui(&mut gui, &[list]);
    let texts = |gui: &Gui| -> Vec<String> {
        (gui.children(list).iter())
            .map(|label| gui.name_or_text(*label))
            .collect()
    };
    // What a function adds runs with it.
    change(&mut gui, &mut state, |_| {});
    assert_eq!(texts(&gui), ["a", "b"]);
    change(&mut gui, &mut state, |state| state.items[1] = "c".to_string());
    assert_eq!((texts(&gui), builds.get()), (vec!["a".to_string(), "c".to_string()], 1));
    change(&mut gui, &mut state, |state| state.items.truncate(1));
    assert_eq!((texts(&gui), builds.get()), (vec!["a".to_string()], 2));
}

#[test]
fn typing_is_left_alone_until_the_field_loses_the_focus() {
    let mut gui = test_gui();
    let mut state = State::default();
    // The handler trims the text, and refuses digits.
    let field = TextField::builder("Name").build(&mut gui, |mut context, text| {
        let state = context.app::<State>();
        if text.contains(|character: char| character.is_ascii_digit()) {
            state.refused += 1;
        } else {
            state.name = text.trim().to_string();
        }
    });
    field.follow(&mut gui, |state: &State| state.name.clone());
    let other = TextField::builder("Other").build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[field.into(), other.into()]);
    change(&mut gui, &mut state, |state| state.name = "Ada".to_string());
    assert_eq!(field.text(&gui), "Ada");

    gui.set_focus(field);
    typed(&mut gui, " ", &mut state);
    assert_eq!((field.text(&gui).as_str(), state.name.as_str()), ("Ada ", "Ada"));
    typed(&mut gui, "L", &mut state);
    typed(&mut gui, "1", &mut state);
    assert_eq!((field.text(&gui).as_str(), state.name.as_str()), ("Ada L1", "Ada L"));
    assert_eq!(state.refused, 1);
    // Something else that happens meanwhile doesn't change it either.
    change(&mut gui, &mut state, |state| state.level += 1);
    assert_eq!(field.text(&gui), "Ada L1");
    // Another text does.
    change(&mut gui, &mut state, |state| state.name = "Grace".to_string());
    assert_eq!(field.text(&gui), "Grace");
    typed(&mut gui, " 2", &mut state);
    click_with(&mut gui, other, &mut state);
    assert_eq!(field.text(&gui), "Grace");
}

#[test]
fn a_field_in_a_popover_starts_with_its_text_selected() {
    let mut gui = test_gui();
    let mut state = State {
        name: "Ada".to_string(),
        ..State::default()
    };
    let field = Rc::new(Cell::new(None));
    let built = field.clone();
    let button = PopoverButton::builder("Edit").build(&mut gui, move |mut context| {
        let gui = context.gui();
        let field = TextField::builder("Name").build(gui, |mut context, text| context.app::<State>().name = text);
        field.follow(gui, |state: &State| state.name.clone());
        built.set(Some(field));
        field
    });
    column_gui(&mut gui, &[button.into()]);
    click_with(&mut gui, button, &mut state);
    let field: WidgetId<TextField> = field.get().unwrap();
    // It shows the state as soon as it opens.
    assert_eq!(field.text(&gui), "Ada");
    typed(&mut gui, "G", &mut state);
    assert_eq!((field.text(&gui).as_str(), state.name.as_str()), ("G", "G"));
}

#[test]
fn a_spin_box_keeps_what_is_typed_until_it_is_committed() {
    let mut gui = test_gui();
    let mut state = State {
        size: 12.0,
        ..State::default()
    };
    // The app takes even sizes only.
    let spin = SpinBox::builder("Size", 0.0..=99.0).build(&mut gui, |mut context, size| {
        context.app::<State>().size = (size / 2.0).floor() * 2.0;
    });
    spin.follow(&mut gui, |state: &State| state.size);
    column_gui(&mut gui, &[spin.into()]);
    change(&mut gui, &mut state, |_| {});
    let field = field_of(&gui, spin);
    assert_eq!(field.text(&gui), "12");
    gui.set_focus(field);
    typed(&mut gui, "7", &mut state);
    change(&mut gui, &mut state, |_| {});
    let shown = field.text(&gui);
    assert!(shown.contains('7'), "{shown}");
    // Committed, it shows what became of it.
    field.set_text(&mut gui, "35");
    send_to(&mut gui, tap(Key::Enter), &mut state);
    assert_eq!((state.size, field.text(&gui).as_str()), (34.0, "34"));
    // Another number replaces what is typed.
    typed(&mut gui, "7", &mut state);
    change(&mut gui, &mut state, |state| state.size = 8.0);
    assert_eq!((spin.value(&gui), field.text(&gui).as_str()), (8.0, "8"));
}

#[test]
fn a_dragged_slider_stays_under_the_pointer() {
    let mut gui = test_gui();
    let mut state = State::default();
    let slider = Slider::builder("Level", 0.0..=100.0)
        .min_width(200)
        // The app allows only up to 50.
        .build(&mut gui, |mut context, value| {
            context.app::<State>().level = (value as u32).min(50)
        });
    slider.follow(&mut gui, |state: &State| state.level);
    column_gui(&mut gui, &[slider.into()]);
    change(&mut gui, &mut state, |_| {});
    let rect = gui.area(slider).unwrap().content_rect;
    let at = |x| InputEvent::MouseMotion(PhysicalPoint::new(x, rect.center().y));
    send_to(&mut gui, at(rect.min_x() + 3), &mut state);
    send_to(&mut gui, press(), &mut state);
    send_to(&mut gui, at(rect.max_x()), &mut state);
    assert_eq!((slider.value(&gui), state.level), (100.0, 50));
    change(&mut gui, &mut state, |state| state.level = 20);
    assert_eq!(slider.value(&gui), 100.0);
    send_to(&mut gui, release(), &mut state);
    assert_eq!(slider.value(&gui), 20.0);
}

#[test]
fn choices_and_progress_follow() {
    let mut gui = test_gui();
    let mut state = State::default();
    let options = [(1, "One"), (2, "Two"), (3, "Three")];
    let check_box = Button::checkbox_builder("On").build(&mut gui, |mut context, on| context.app::<State>().on = on);
    check_box.follow(&mut gui, |state: &State| state.on);
    let dropdown = DropdownButton::builder("Pick", options).build(&mut gui, |_, _| {});
    dropdown.follow(&mut gui, |state: &State| state.pick);
    let single = SegmentedControl::builder("Pick", options).build(&mut gui, |_, _| {});
    single.follow(&mut gui, |state: &State| state.pick);
    let multiple = SegmentedControl::multiple_builder("Picks", options).build(&mut gui, |_, _, _| {});
    multiple.follow(&mut gui, |state: &State| state.picks.clone());
    let progress = ProgressBar::builder("Download").build(&mut gui);
    progress.follow(&mut gui, |state: &State| state.progress);
    let nodes: [NodeId; 5] = [
        check_box.into(),
        dropdown.into(),
        single.into(),
        multiple.into(),
        progress.into(),
    ];
    column_gui(&mut gui, &nodes);
    change(&mut gui, &mut state, |state| {
        state.on = true;
        state.pick = 3;
        state.picks = vec![1, 3, 7];
        state.progress = Some(0.5);
    });
    assert!(check_box.is_toggled(&gui));
    assert_eq!((dropdown.value(&gui), single.value(&gui)), (Some(3), Some(3)));
    assert_eq!(multiple.values(&gui), [1, 3]);
    assert_eq!(progress.value(&gui), Some(0.5));
    change(&mut gui, &mut state, |state| state.progress = None);
    assert_eq!(progress.value(&gui), None);
    // What the user picks changes the state, and the state what is shown.
    click_with(&mut gui, check_box, &mut state);
    assert!(!state.on && !check_box.is_toggled(&gui));
    // Nothing changes, so nothing is drawn or laid out.
    draw(&mut gui);
    change(&mut gui, &mut state, |_| {});
    assert!(!gui.needs_redraw() && !gui.needs_layout());
}

#[test]
fn commands_are_enabled_by_the_state() {
    let mut gui = test_gui();
    let mut state = State::default();
    let list = ListView::multiple_builder("Items", |gui, name: &String| Label::builder(name).build(gui))
        .items(["a", "b"].map(String::from))
        .build(&mut gui, |_, _| {});
    let save = Command::builder("Save")
        .enabled_if(|_, state: &State| state.on)
        .build(&mut gui, |mut context| context.app::<State>().on = false);
    let rename = Command::builder("Rename")
        .enabled_if(move |gui, _: &State| list.selected_indices(gui).len() == 1)
        .build(&mut gui, |_| {});
    let delete = Command::builder("Delete").build(&mut gui, |_| {});
    list.set_selection_actions(&mut gui, [rename, delete]);
    let button = Button::command_builder(save).build(&mut gui);
    column_gui(&mut gui, &[list.into(), button.into()]);
    // It isn't known yet.
    assert!(!save.is_enabled(&gui) && !gui.is_enabled(button));
    change(&mut gui, &mut state, |state| state.on = true);
    assert!(save.is_enabled(&gui) && gui.is_enabled(button));
    click_with(&mut gui, button, &mut state);
    assert!(!save.is_enabled(&gui) && !gui.is_enabled(button));
    // A selection action is enabled if both the list and the condition allow it.
    let enabled = |gui: &Gui| [rename, delete].map(|command| command.is_enabled(gui));
    assert_eq!(enabled(&gui), [false, false]);
    for (selected, expected) in [
        (vec![0], [true, true]),
        (vec![0, 1], [false, true]),
        (vec![], [false, false]),
    ] {
        list.set_selected_indices(&mut gui, selected);
        change(&mut gui, &mut state, |_| {});
        assert_eq!(enabled(&gui), expected);
    }
    // The app can still disable it.
    change(&mut gui, &mut state, |state| state.on = true);
    save.set_enabled(&mut gui, false);
    assert!(!save.is_enabled(&gui));
}

#[test]
fn what_a_function_raises_is_shown_too() {
    // Disabling the spin box takes the focus from it, so it commits what was typed, which the label shows.
    let mut gui = test_gui();
    let mut state = State::default();
    let spin =
        SpinBox::builder("Size", 0.0..=99.0).build(&mut gui, |mut context, size| context.app::<State>().size = size);
    gui.follow_state(spin, move |gui, state: &State| gui.set_enabled(spin, !state.on));
    let label = Label::builder("").build(&mut gui);
    label.follow(&mut gui, |state: &State| state.size.to_string());
    column_gui(&mut gui, &[label.into(), spin.into()]);
    change(&mut gui, &mut state, |_| {});
    let field = field_of(&gui, spin);
    gui.set_focus(field);
    typed(&mut gui, "5", &mut state);
    change(&mut gui, &mut state, |state| state.on = true);
    assert!(state.size > 0.0);
    assert_eq!(label.text(&gui), state.size.to_string());
    assert!(!gui.has_queued_events());
}

#[test]
fn functions_that_never_settle_dont_stop_the_app() {
    let mut gui = test_gui();
    let mut state = State::default();
    let label = Label::builder("").build(&mut gui);
    gui.follow_state(label, move |gui, _: &State| {
        // Always another function that hasn't run.
        gui.queue_event(
            label,
            &EventFn::new(|mut context: EventContext<Label>, ()| context.app::<State>().level += 1),
            (),
        );
    });
    change(&mut gui, &mut state, |_| {});
    assert!(state.level >= 1);
}
