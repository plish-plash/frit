//! Deferred events: when handlers run, events raised by events, parameters, the event context, and redraw and layout
//! requests.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use super::*;

type Calls = Rc<RefCell<Vec<String>>>;

/// A handler that records `name` when it runs.
fn record(calls: &Calls, name: &str) -> EventFn<()> {
    let calls = calls.clone();
    let name = name.to_string();
    EventFn::<()>::new(move |_, ()| calls.borrow_mut().push(name.clone()))
}

#[test]
fn handlers_run_only_on_execute() {
    let mut gui = test_gui();
    let clicks = Rc::new(Cell::new(0));
    let button = {
        let clicks = clicks.clone();
        Button::builder("OK").build(&mut gui, move |_| clicks.set(clicks.get() + 1))
    };
    gui.set_root(button);
    gui.layout();
    let center = gui.area(button).unwrap().content_rect.center();
    send(&mut gui, InputEvent::MouseMotion(center));
    send(&mut gui, press());
    let (executor, _) = gui.handle_input::<Keyboard, Mouse>(release());
    // The button was activated during dispatch, but its handler hasn't run.
    assert_eq!(clicks.get(), 0);
    executor.execute(&mut gui, &mut ());
    assert_eq!(clicks.get(), 1);
}

#[test]
fn handlers_run_in_order() {
    let mut gui = test_gui();
    let calls = Calls::default();
    let mut executor = EventExecutor::new();
    executor.queue(&record(&calls, "a"), ());
    executor.queue(&record(&calls, "b"), ());
    executor.queue(&record(&calls, "c"), ());
    executor.execute(&mut gui, &mut ());
    assert_eq!(*calls.borrow(), ["a", "b", "c"]);
}

#[test]
fn events_queued_by_events_run_in_same_execute() {
    let mut gui = test_gui();
    let calls = Calls::default();
    let mut executor = EventExecutor::new();
    let chained = {
        let calls = calls.clone();
        let then = record(&calls, "a then");
        let then_again = {
            let calls = calls.clone();
            let last = record(&calls, "a then then");
            EventFn::<()>::new(move |mut context, ()| {
                calls.borrow_mut().push("a then again".to_string());
                context.executor().queue(&last, ());
            })
        };
        EventFn::<()>::new(move |mut context, ()| {
            calls.borrow_mut().push("a".to_string());
            context.executor().queue(&then, ());
            context.executor().queue(&then_again, ());
        })
    };
    executor.queue(&chained, ());
    executor.queue(&record(&calls, "b"), ());
    executor.execute(&mut gui, &mut ());
    // Events raised by a handler run after the events that were already queued, and every one runs before `execute`
    // returns.
    assert_eq!(*calls.borrow(), ["a", "b", "a then", "a then again", "a then then"]);
}

#[test]
fn parameters_are_passed_through() {
    let mut gui = test_gui();
    let received = Rc::new(RefCell::new(Vec::new()));
    let mut executor = EventExecutor::new();
    let number = {
        let received = received.clone();
        EventFn::<i32>::new(move |_, n| received.borrow_mut().push(format!("number {n}")))
    };
    let text = {
        let received = received.clone();
        EventFn::<String>::new(move |_, s| received.borrow_mut().push(format!("text {s}")))
    };
    executor.queue(&number, 7);
    executor.queue(&text, "hi".to_string());
    executor.queue(&number, -1);
    executor.execute(&mut gui, &mut ());
    assert_eq!(*received.borrow(), ["number 7", "text hi", "number -1"]);
}

#[test]
fn toggle_and_slider_parameters() {
    let mut gui = test_gui();
    let checked = Rc::new(Cell::new(None));
    let checkbox = {
        let checked = checked.clone();
        Button::checkbox_builder("Check")
            .toggled(true)
            .build(&mut gui, move |_, on| checked.set(Some(on)))
    };
    column_gui(&mut gui, &[checkbox.into()]);
    click(&mut gui, checkbox);
    assert_eq!(checked.get(), Some(false));
}

#[test]
fn context_names_the_raising_widget() {
    let mut gui = test_gui();
    let seen = Rc::new(Cell::new(None));
    let button = {
        let seen = seen.clone();
        Button::checkbox_builder("Bold").build(&mut gui, move |mut context, _| {
            let button = context.widget();
            let toggled = button.is_toggled(context.gui());
            seen.set(Some((button, toggled)));
        })
    };
    column_gui(&mut gui, &[button.into()]);
    click(&mut gui, button);
    assert_eq!(seen.get(), Some((button, true)));
}

#[test]
fn queue_from_sets_the_raising_widget() {
    let mut gui = test_gui();
    let a = Button::builder("A").build(&mut gui, |_| {});
    let b = Button::builder("B").build(&mut gui, |_| {});
    let seen = Rc::new(RefCell::new(Vec::new()));
    let event = {
        let seen = seen.clone();
        EventFn::new(move |context: EventContext<Button>, ()| seen.borrow_mut().push(context.widget()))
    };
    let mut executor = EventExecutor::new();
    executor.queue_from(a, &event, ());
    executor.queue_from(b, &event, ());
    executor.execute(&mut gui, &mut ());
    assert_eq!(*seen.borrow(), [a, b]);
}

#[test]
fn handlers_raise_events_from_their_widget() {
    let mut gui = test_gui();
    let button = Button::builder("A").build(&mut gui, |_| {});
    let seen = Rc::new(Cell::new(None));
    let second = {
        let seen = seen.clone();
        EventFn::new(move |context: EventContext<Button>, ()| seen.set(Some(context.widget())))
    };
    let first = EventFn::new(move |mut context: EventContext<Button>, ()| context.executor().queue(&second, ()));
    let mut executor = EventExecutor::new();
    executor.queue_from(button, &first, ());
    executor.execute(&mut gui, &mut ());
    assert_eq!(seen.get(), Some(button));
}

#[test]
#[should_panic(expected = "was queued outside its input handling")]
fn widget_events_need_a_source() {
    let mut executor = EventExecutor::new();
    executor.queue(&EventFn::new(|_: EventContext<Button>, ()| {}), ());
}

#[test]
#[should_panic(expected = "queued an event raised by a")]
fn widgets_only_raise_their_own_events() {
    let mut gui = test_gui();
    let button = Button::builder("A").build(&mut gui, |_| {});
    let slider_event = EventFn::new(|_: EventContext<Slider>, _: f32| {});
    let mut executor = EventExecutor::new();
    executor.queue_from(
        button,
        &EventFn::new(move |mut context: EventContext<Button>, ()| context.executor().queue(&slider_event, 0.5)),
        (),
    );
    executor.execute(&mut gui, &mut ());
}

#[test]
fn handlers_change_the_gui() {
    let mut gui = test_gui();
    let label = Label::builder("Before").build(&mut gui);
    let button = Button::builder("Go").build(&mut gui, move |mut context| {
        label.set_text(context.gui(), "After");
    });
    let root = NodeBuilder::new().child(label).child(button).build(&mut gui);
    gui.set_root(root);
    gui.layout();
    assert!(!gui.needs_layout());
    click(&mut gui, button);
    // Setting a label's text requests layout, which is still pending after `execute`, so the host knows to draw a
    // frame.
    assert!(gui.needs_layout());
}

#[test]
fn widgets_request_redraw_during_input() {
    let mut gui = test_gui();
    let button = Button::builder("OK").build(&mut gui, |_| {});
    gui.set_root(button);
    gui.layout();
    let center = gui.area(button).unwrap().content_rect.center();
    let (redraw, _) = send(&mut gui, InputEvent::MouseMotion(center));
    assert!(redraw, "hovering changes the button's appearance");
    let (redraw, _) = send(&mut gui, InputEvent::MouseMotion(center));
    assert!(!redraw, "nothing changed");
}

#[test]
fn exit_request() {
    let mut gui = test_gui();
    let mut executor = EventExecutor::new();
    executor.queue(&EventFn::<()>::new(|mut context, ()| context.gui().request_exit()), ());
    assert!(!gui.exit_requested());
    executor.execute(&mut gui, &mut ());
    assert!(gui.exit_requested());
}

#[test]
fn app_state_is_passed_to_handlers() {
    let mut gui = test_gui();
    let mut saves = 0u32;
    let mut executor = EventExecutor::new();
    let save = EventFn::<()>::new(|mut context, ()| {
        *context.app::<u32>() += 1;
        // Both at once.
        let (gui, saves) = context.gui_and_app::<u32>();
        assert!(*saves > 0);
        gui.request_layout(gui.root());
    });
    executor.queue(&save, ());
    executor.queue(&save, ());
    gui.layout();
    executor.execute(&mut gui, &mut saves);
    assert_eq!(saves, 2);
    assert!(gui.needs_layout());
}

#[test]
#[should_panic(expected = "asked for app state of type `alloc::string::String`, but the host passed `u32`")]
fn wrong_app_state_type_panics() {
    let mut gui = test_gui();
    let mut executor = EventExecutor::new();
    executor.queue(
        &EventFn::<()>::new(|mut context, ()| {
            context.app::<String>();
        }),
        (),
    );
    executor.execute(&mut gui, &mut 0u32);
}

#[test]
fn segmented_control_selects_one() {
    let mut gui = test_gui();
    let selected = Rc::new(Cell::new(None));
    let control = {
        let selected = selected.clone();
        SegmentedControl::builder("Choice", [('a', "A"), ('b', "B"), ('c', "C")])
            .value('c')
            .build(&mut gui, move |context, option| {
                selected.set(Some((context.widget(), option)))
            })
    };
    gui.set_root(control);
    gui.layout();
    assert_eq!(control.selected_index(&gui), Some(2));
    let b = gui.children(control)[1];

    click(&mut gui, b);
    // Selecting `b` queues an event that deselects the others, which runs in the same `execute`.
    assert_eq!(selected.get(), Some((control, 'b')));
    assert_eq!(
        (control.value(&gui), control.selected_index(&gui)),
        (Some('b'), Some(1))
    );
    // Activating the selected segment does nothing.
    selected.set(None);
    click(&mut gui, b);
    assert_eq!(selected.get(), None);
    assert_eq!(control.selected_index(&gui), Some(1));
    // Selecting from the app doesn't call the handler.
    control.set_selected_index(&mut gui, 0);
    assert_eq!(control.value(&gui), Some('a'));
    control.set_value(&mut gui, &'b');
    assert_eq!(control.selected_index(&gui), Some(1));
    // A value that isn't an option changes nothing.
    control.set_value(&mut gui, &'z');
    assert_eq!(control.selected_index(&gui), Some(1));
    assert_eq!(selected.get(), None);
}

#[test]
fn segmented_control_toggles_each_segment() {
    let mut gui = test_gui();
    let toggles = Rc::new(RefCell::new(Vec::new()));
    let control = {
        let toggles = toggles.clone();
        SegmentedControl::multiple_builder("Style", [("bold", "Bold"), ("italic", "Italic")])
            .values(["italic"])
            .build(&mut gui, move |_, style, selected| {
                toggles.borrow_mut().push((style, selected))
            })
    };
    gui.set_root(control);
    gui.layout();
    let segments = gui.children(control).to_vec();
    click(&mut gui, segments[0]);
    click(&mut gui, segments[1]);
    assert_eq!(*toggles.borrow(), [("bold", true), ("italic", false)]);
    assert!(control.is_index_selected(&gui, 0));
    assert!(!control.is_index_selected(&gui, 1));
    assert_eq!(control.values(&gui), ["bold"]);
    // Selecting from the app doesn't call the handler.
    control.set_value_selected(&mut gui, &"italic", true);
    assert_eq!(control.values(&gui), ["bold", "italic"]);
    control.set_index_selected(&mut gui, 0, false);
    assert_eq!(control.selected_indices(&gui), [1]);
    control.set_selected_indices(&mut gui, [0]);
    assert_eq!(control.values(&gui), ["bold"]);
    assert_eq!(toggles.borrow().len(), 2);
}

#[test]
fn tab_view_switches_pages() {
    let mut gui = test_gui();
    let small = gui.create_node(Style {
        min_size: Size::new(50, 20),
        ..Default::default()
    });
    let large = gui.create_node(Style {
        min_size: Size::new(100, 40),
        ..Default::default()
    });
    let view = TabView::builder()
        .page("Small", small)
        .page("Large", large)
        .build(&mut gui);
    let root = NodeBuilder::new()
        .modify_style(|style| style.cross_align = Align::Start)
        .child(view)
        .build(&mut gui);
    gui.set_root(root);
    gui.layout();
    let visible = |gui: &Gui, page: NodeId| gui.style(page).unwrap().visibility == Visibility::Visible;
    assert!(visible(&gui, small) && !visible(&gui, large));
    // The panel is as large as the largest page, whichever is shown, and each page fills it.
    let panel = gui.children(view)[0];
    let panel_size = gui.area(panel).unwrap().content_rect.size;
    assert_eq!(panel_size.height, 40);
    assert_eq!(gui.area(small).unwrap().content_rect.size, panel_size);

    let tabs = gui.children(gui.children(view)[1]).to_vec();
    click(&mut gui, tabs[1]);
    assert!(!visible(&gui, small) && visible(&gui, large));
    assert_eq!(view.selected_index(&gui), Some(1));
    assert_eq!(gui.area(panel).unwrap().content_rect.size, panel_size);
    view.set_selected_index(&mut gui, 0);
    assert!(visible(&gui, small) && !visible(&gui, large));
}

#[test]
fn tab_view_with_shared_content_calls_its_handler() {
    let mut gui = test_gui();
    let selected = Rc::new(Cell::new(None));
    let content = Label::builder("Content").build(&mut gui);
    let view = {
        let selected = selected.clone();
        TabView::event_builder(content)
            .tabs(["One", "Two"])
            .build(&mut gui, move |context, index| {
                selected.set(Some((context.widget(), index)))
            })
    };
    gui.set_root(view);
    gui.layout();
    let tabs = gui.children(gui.children(view)[1]).to_vec();
    click(&mut gui, tabs[1]);
    assert_eq!(selected.get(), Some((view, 1)));
    assert_eq!(view.selected_index(&gui), Some(1));
    // The content is shared, and stays visible.
    assert_eq!(gui.style(content).unwrap().visibility, Visibility::Visible);
}

/// The tabs of `view`, in the order they are shown.
fn tabs_of<M: 'static>(gui: &Gui, view: WidgetId<TabView<M>>) -> Vec<NodeId> {
    gui.children(gui.children(view)[1]).to_vec()
}

#[test]
fn a_tab_views_tabs_change() {
    let mut gui = test_gui();
    let pages: Vec<NodeId> = (0..4).map(|_| gui.create_node(Style::default())).collect();
    let view = TabView::builder()
        .page("A", pages[0])
        .page("B", pages[1])
        .build(&mut gui);
    column_gui(&mut gui, &[view.into()]);
    let labels = |gui: &Gui| -> Vec<String> { (0..view.tab_count(gui)).map(|i| view.tab_label(gui, i)).collect() };
    let shown = |gui: &Gui| -> Vec<usize> {
        let is_shown = |page: NodeId| gui.visibility(page) == Some(Visibility::Visible);
        (0..4).filter(|index| is_shown(pages[*index])).collect()
    };

    // The active tab stays active, wherever tabs are added, and a new page is hidden until its tab is.
    view.insert_page(&mut gui, 0, "C", pages[2]);
    view.insert_page(&mut gui, 3, "D", pages[3]);
    assert_eq!(labels(&gui), ["C", "A", "B", "D"]);
    assert_eq!((view.selected_index(&gui), shown(&gui)), (Some(1), vec![0]));
    view.set_tab_label(&mut gui, 3, "Renamed");
    assert_eq!(view.tab_label(&gui, 3), "Renamed");

    // Clicks and arrow keys go by where the tabs are now.
    gui.layout();
    let tabs = tabs_of(&gui, view);
    click(&mut gui, tabs[2]);
    assert_eq!((view.selected_index(&gui), shown(&gui)), (Some(2), vec![1]));
    view.remove_tab(&mut gui, 0);
    assert_eq!((view.selected_index(&gui), shown(&gui)), (Some(1), vec![1]));
    gui.set_focus(tabs[2]);
    send(&mut gui, tap(Key::ArrowRight));
    assert_eq!((view.selected_index(&gui), shown(&gui)), (Some(2), vec![3]));
    assert_eq!(gui.focused(), Some(tabs[3]));
    assert!(gui.style(pages[2]).is_none(), "the page was deleted with its tab");

    // Removing the active tab makes the one after it active, or the one before it if it was the last.
    view.remove_tab(&mut gui, 2);
    EventExecutor::new().execute(&mut gui, &mut ());
    assert_eq!((view.selected_index(&gui), shown(&gui)), (Some(1), vec![1]));
    assert_eq!(gui.focused(), Some(tabs[2]), "the focus was on the tab");
    view.set_selected_index(&mut gui, 0);
    // A page detached first is kept.
    let panel = gui.parent(pages[0]).unwrap();
    gui.remove_child(panel, pages[0]);
    view.remove_tab(&mut gui, 0);
    assert_eq!(
        (view.selected_index(&gui), labels(&gui)),
        (Some(0), vec!["B".to_string()])
    );
    EventExecutor::new().execute(&mut gui, &mut ());
    assert!(gui.style(pages[0]).is_some());
    // Only the active tab is a Tab stop still.
    assert_eq!(gui.focus_order(), [tabs[2]]);
}

#[test]
fn removing_a_tab_takes_the_focus_out_of_its_page() {
    // What was typed in a field of the page is committed before the page is deleted.
    let mut gui = test_gui();
    let committed = Rc::new(Cell::new(None));
    let spin = {
        let committed = committed.clone();
        SpinBox::builder("Count", 0.0..=50.0).build(&mut gui, move |_, value| committed.set(Some(value)))
    };
    let other = gui.create_node(Style::default());
    let view = TabView::builder()
        .page("Count", spin)
        .page("Other", other)
        .build(&mut gui);
    column_gui(&mut gui, &[view.into()]);
    let tabs = tabs_of(&gui, view);
    gui.set_focus_within(spin);
    send(&mut gui, InputEvent::Text("7".to_string()));
    view.remove_tab(&mut gui, 0);
    assert_eq!(gui.focused(), Some(tabs[1]));
    EventExecutor::new().execute(&mut gui, &mut ());
    assert!(committed.get().is_some());
    assert!(gui.get_widget(spin).is_none());
}

#[test]
fn tabs_with_shared_content_change() {
    let mut gui = test_gui();
    let selected = Rc::new(RefCell::new(Vec::new()));
    let content = Label::builder("Content").build(&mut gui);
    let view = {
        let selected = selected.clone();
        TabView::event_builder(content)
            .tabs(["One", "Two"])
            .build(&mut gui, move |_, index| selected.borrow_mut().push(index))
    };
    column_gui(&mut gui, &[view.into()]);
    view.insert_tab(&mut gui, 0, "Zero");
    assert_eq!(view.selected_index(&gui), Some(1));
    gui.layout();
    let tabs = tabs_of(&gui, view);
    click(&mut gui, tabs[2]);
    assert_eq!(selected.take(), [2]);

    // Changing the tabs isn't the user's choice, so the handler isn't called.
    view.remove_tab(&mut gui, 2);
    assert_eq!(view.selected_index(&gui), Some(1));
    assert_eq!(gui.visibility(content), Some(Visibility::Visible));
    assert!(selected.borrow().is_empty());

    // A handler that ran after a click on a tab and before the tab's own removes that tab: nothing is selected.
    let mut executor = EventExecutor::new();
    let remove = EventFn::<()>::new(move |mut context, ()| view.remove_tab(context.gui(), 0));
    executor.queue(&remove, ());
    executor.take_events(&mut gui.handle_accessibility_action(&crate::accessibility::click(tabs[0])));
    executor.execute(&mut gui, &mut ());
    assert!(selected.borrow().is_empty());
    assert_eq!((view.tab_count(&gui), view.selected_index(&gui)), (1, Some(0)));
}

#[test]
#[should_panic(expected = "at least one tab")]
fn a_tab_views_only_tab_cannot_be_removed() {
    let mut gui = test_gui();
    let page = gui.create_node(Style::default());
    let view = TabView::builder().page("Only", page).build(&mut gui);
    view.remove_tab(&mut gui, 0);
}

#[test]
fn handlers_request_redraw() {
    let mut gui = test_gui();
    draw(&mut gui);
    let mut executor = EventExecutor::new();
    executor.queue(&EventFn::<()>::new(|_, ()| {}), ());
    executor.execute(&mut gui, &mut ());
    assert!(!gui.needs_redraw());

    let mut executor = EventExecutor::new();
    executor.queue(
        &EventFn::<()>::new(|mut context, ()| context.gui().request_redraw()),
        (),
    );
    executor.execute(&mut gui, &mut ());
    assert!(gui.needs_redraw());
}

#[test]
fn widget_setters_request_redraw() {
    // Changing a widget outside input, from app code or a handler, needs no explicit request.
    let mut gui = test_gui();
    let button = Button::builder("OK").build(&mut gui, |_| {});
    gui.set_root(button);
    draw(&mut gui);
    gui.set_enabled(button, false);
    assert!(gui.needs_redraw());
    assert!(!gui.needs_layout(), "the button's size can't change");
}

#[test]
fn label_setters_request_layout() {
    let mut gui = test_gui();
    let label = Label::builder("Short").build(&mut gui);
    gui.set_root(label);
    draw(&mut gui);
    label.set_text(&mut gui, "Much longer text");
    assert!(gui.needs_layout());
    assert!(gui.needs_redraw(), "layout implies a redraw");
    gui.layout();
    assert!(gui.needs_redraw(), "laying out doesn't draw the new layout");
}

#[test]
fn widgets_request_layout_during_input() {
    struct Grows;
    impl Widget for Grows {
        fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
            if input.event.is_primary_down() {
                context.request_layout();
            }
            InputAction::Pass
        }
        fn draw(&mut self, _context: &mut DrawContext) {}
    }
    let mut gui = test_gui();
    let widget = gui.create_widget(Style::default(), Grows);
    gui.set_root(widget);
    send(&mut gui, press());
    assert!(gui.needs_layout());
}

#[test]
fn popups_request_redraw() {
    let mut gui = test_gui();
    let popup = Label::builder("Popup").build(&mut gui);
    draw(&mut gui);
    let anchor = anchor_at(&mut gui, 0, 0);
    gui.add_popup(popup, anchor, false);
    assert!(gui.needs_redraw());
    draw(&mut gui);
    gui.remove_popup(popup);
    assert!(gui.needs_redraw());
    draw(&mut gui);
    gui.remove_popup(popup);
    assert!(!gui.needs_redraw(), "it wasn't shown");
}

#[test]
fn dropdown_selects_an_option() {
    // The dropdown raises its own event from a handler of a menu button, a different widget.
    let mut gui = test_gui();
    let selected = Rc::new(Cell::new(None));
    let dropdown = {
        let selected = selected.clone();
        DropdownButton::builder("Choice", [(1, "One"), (2, "Two")]).build(&mut gui, move |context, value| {
            selected.set(Some((context.widget(), value)));
        })
    };
    let root = NodeBuilder::new()
        .modify_style(|style| style.cross_align = Align::Start)
        .child(dropdown)
        .build(&mut gui);
    gui.set_root(root);
    gui.layout();
    click(&mut gui, dropdown);
    let menu = gui.popups[0].node;
    let second = menu_items(&gui, menu)[1];
    click(&mut gui, second);
    assert_eq!(selected.get(), Some((dropdown, 2)));
    assert_eq!(dropdown.value(&gui), Some(2));
    assert!(gui.popups.is_empty());
}

#[test]
fn click_outside_dropdown_menu_closes_it() {
    let mut gui = test_gui();
    let dropdown = DropdownButton::builder("Choice", [(1, "One"), (2, "Two")]).build(&mut gui, |_, _| {});
    let clicks = Rc::new(Cell::new(0));
    let button = {
        let clicks = clicks.clone();
        Button::builder("Other").build(&mut gui, move |_| clicks.set(clicks.get() + 1))
    };
    let root = NodeBuilder::new()
        .modify_style(|style| style.cross_align = Align::Start)
        .child(dropdown)
        .child(button)
        .build(&mut gui);
    gui.nodes[root].gap = 200;
    gui.set_root(root);
    gui.layout();
    click(&mut gui, dropdown);
    assert_eq!(gui.popups.len(), 1);
    // The menu is modal: the click closes it, and doesn't reach the button below.
    click(&mut gui, button);
    assert!(gui.popups.is_empty());
    assert_eq!(clicks.get(), 0);
    assert_eq!(dropdown.value(&gui), Some(1));
}

#[test]
fn dropdown_selection_set_from_code() {
    let mut gui = test_gui();
    let calls = Rc::new(Cell::new(0));
    let dropdown = {
        let calls = calls.clone();
        DropdownButton::builder("Size", [(12, "Small"), (16, "Medium"), (20, "Large")])
            .value(16)
            .build(&mut gui, move |_, _| calls.set(calls.get() + 1))
    };
    column_gui(&mut gui, &[dropdown.into()]);
    assert_eq!(dropdown.selected_index(&gui), Some(1));
    dropdown.set_selected_index(&mut gui, 2);
    assert_eq!(
        (dropdown.value(&gui), dropdown.selected_index(&gui)),
        (Some(20), Some(2))
    );
    dropdown.set_value(&mut gui, &16);
    assert_eq!(
        (dropdown.value(&gui), dropdown.selected_index(&gui)),
        (Some(16), Some(1))
    );
    // A value that isn't an option changes nothing.
    dropdown.set_value(&mut gui, &99);
    assert_eq!(dropdown.selected_index(&gui), Some(1));
    // The menu opens at the selected option, and the handler, which is for the user's choices, wasn't called.
    click(&mut gui, dropdown);
    let menu = gui.popups[0].node;
    assert_eq!(gui.focused(), Some(menu_items(&gui, menu)[1]));
    assert_eq!(calls.get(), 0);
}

#[test]
fn dropdown_options_change() {
    let mut gui = test_gui();
    let calls = Rc::new(Cell::new(0));
    let dropdown = {
        let calls = calls.clone();
        DropdownButton::builder("Output", [(1, "Speakers"), (2, "Headphones")])
            .value(2)
            .build(&mut gui, move |_, _| calls.set(calls.get() + 1))
    };
    column_gui(&mut gui, &[dropdown.into()]);
    let selected = |gui: &Gui| (dropdown.value(gui), dropdown.selected_index(gui));
    let shown = |gui: &Gui| {
        let label = gui.get_widget(dropdown).unwrap().label();
        label.text(gui)
    };

    // The same option stays selected at its new place, with its new label.
    dropdown.set_options(&mut gui, [(3, "HDMI"), (1, "Speakers"), (2, "Headset")]);
    assert_eq!(selected(&gui), (Some(2), Some(2)));
    assert_eq!(shown(&gui), "Headset");

    // An open menu closes, and the dropdown gets the focus back. The same options again change nothing.
    gui.set_focus(dropdown);
    click(&mut gui, dropdown);
    let same = [(3, "HDMI"), (1, "Speakers"), (2, "Headset")];
    draw(&mut gui);
    dropdown.set_options(&mut gui, same);
    assert_eq!(gui.popups.len(), 1);
    assert!(!gui.needs_redraw() && !gui.needs_layout());
    dropdown.set_options(&mut gui, [(3, "HDMI"), (1, "Speakers")]);
    assert!(gui.popups.is_empty());
    assert_eq!(gui.focused(), Some(dropdown.into()));

    // The selected option was gone, so the first one is selected.
    assert_eq!(selected(&gui), (Some(3), Some(0)));
    assert_eq!(shown(&gui), "HDMI");
    gui.layout();
    click(&mut gui, dropdown);
    assert_eq!(menu_items(&gui, gui.popups[0].node).len(), 2);
    assert_eq!(calls.get(), 0);
}

#[test]
fn a_menu_item_of_replaced_options_selects_nothing() {
    // A handler that runs between the click on the item and the item's own changes the options.
    let mut gui = test_gui();
    let dropdown = DropdownButton::builder("Choice", [(1, "One"), (2, "Two")]).build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[dropdown.into()]);
    click(&mut gui, dropdown);
    let second = menu_items(&gui, gui.popups[0].node)[1];
    let mut executor = EventExecutor::new();
    let change = EventFn::<()>::new(move |mut context, ()| dropdown.set_options(context.gui(), [(3, "Three")]));
    executor.queue(&change, ());
    executor.take_events(&mut gui.handle_accessibility_action(&crate::accessibility::click(second)));
    executor.execute(&mut gui, &mut ());
    assert_eq!(dropdown.value(&gui), Some(3));
}

#[test]
#[should_panic(expected = "at least one option")]
fn dropdown_options_cannot_be_emptied() {
    let mut gui = test_gui();
    let dropdown = DropdownButton::builder("Choice", [(1, "One")]).build(&mut gui, |_, _| {});
    dropdown.set_options(&mut gui, Vec::<(i32, String)>::new());
}
