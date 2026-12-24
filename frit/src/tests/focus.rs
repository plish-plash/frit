//! Keyboard focus, key routing and operating widgets from the keyboard.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use super::*;

/// A column of `children` at their measured sizes, as the root. Laid out.
fn column(gui: &mut Gui, children: &[NodeId]) -> NodeId {
    let root = NodeBuilder::new()
        .modify_style(|style| {
            style.direction = Direction::Column;
            style.cross_align = Align::Start;
        })
        .children(children.iter().copied())
        .build(gui);
    gui.set_root(root);
    gui.layout();
    root
}

/// A push button that counts its clicks.
fn counting_button(gui: &mut Gui, label: &str) -> (WidgetId<Button>, Rc<Cell<u32>>) {
    let clicks = Rc::new(Cell::new(0));
    let button = {
        let clicks = clicks.clone();
        Button::builder(label).build(gui, move |_| clicks.set(clicks.get() + 1))
    };
    (button, clicks)
}

fn focused(gui: &Gui) -> Option<NodeId> {
    gui.focused()
}

#[test]
fn tab_moves_focus_in_tree_order() {
    let mut gui = test_gui();
    let (a, _) = counting_button(&mut gui, "A");
    let (b, _) = counting_button(&mut gui, "B");
    let (c, _) = counting_button(&mut gui, "C");
    let label = Label::builder("Not focusable").build(&mut gui);
    gui.set_enabled(b, false);
    column(&mut gui, &[a.into(), b.into(), label.into(), c.into()]);
    assert_eq!(focused(&gui), None);

    // Disabled buttons and labels are skipped, and the order wraps around.
    let (_, unhandled) = send(&mut gui, tap(Key::Tab));
    assert_eq!(unhandled, None);
    assert_eq!(focused(&gui), Some(a.into()));
    assert!(gui.is_focus_visible());
    send(&mut gui, tap(Key::Tab));
    assert_eq!(focused(&gui), Some(c.into()));
    send(&mut gui, tap(Key::Tab));
    assert_eq!(focused(&gui), Some(a.into()));
    send(&mut gui, key(Modifiers::SHIFT, Key::Tab));
    assert_eq!(focused(&gui), Some(c.into()));
}

#[test]
fn click_focuses_without_indicator() {
    let mut gui = test_gui();
    let (a, _) = counting_button(&mut gui, "A");
    let (b, _) = counting_button(&mut gui, "B");
    column(&mut gui, &[a.into(), b.into()]);
    send(&mut gui, tap(Key::Tab));
    assert!(gui.is_focus_visible());
    click(&mut gui, b);
    assert_eq!(focused(&gui), Some(b.into()));
    assert!(
        !gui.is_focus_visible(),
        "the indicator only shows after keyboard navigation"
    );
    send(&mut gui, key(Modifiers::SHIFT, Key::Tab));
    assert_eq!(focused(&gui), Some(a.into()));
    assert!(gui.is_focus_visible());
}

#[test]
fn space_and_enter_activate_the_focused_button() {
    let mut gui = test_gui();
    let (a, clicks) = counting_button(&mut gui, "A");
    let (_, other_clicks) = counting_button(&mut gui, "B");
    column(&mut gui, &[a.into()]);
    gui.set_focus(a);

    // Space presses the button, and activates it when released. Repeats don't activate it again.
    let (_, unhandled) = send(&mut gui, tap(Key::Space));
    assert_eq!(unhandled, None);
    assert_eq!(gui.get_widget(a).unwrap().state(), ButtonState::Press);
    send(&mut gui, key_repeat(Key::Space));
    assert_eq!(clicks.get(), 0);
    send(&mut gui, key_up(Key::Space));
    assert_eq!(clicks.get(), 1);
    // Enter activates it at once.
    send(&mut gui, tap(Key::Enter));
    assert_eq!(clicks.get(), 2);
    assert_eq!(other_clicks.get(), 0);
}

#[test]
fn unfocused_buttons_ignore_space() {
    let mut gui = test_gui();
    let (a, clicks) = counting_button(&mut gui, "A");
    column(&mut gui, &[a.into()]);
    let (_, unhandled) = send(&mut gui, tap(Key::Space));
    send(&mut gui, key_up(Key::Space));
    assert!(unhandled.is_some());
    assert_eq!(clicks.get(), 0);
}

#[test]
fn keys_go_to_the_focused_widget_then_its_ancestors() {
    let mut gui = test_gui();
    let log = Log::default();
    let size = PhysicalSize::new(10, 10);
    let child = Probe::create(&mut gui, &log, "child", size, Probe::pass);
    gui.get_widget_mut(child).unwrap().focusable = true;
    let parent = Probe::create(&mut gui, &log, "parent", size, |input, _| {
        if input.event.key().is_some_and(|key| key.is_press(Key::Escape)) {
            InputAction::Block
        } else {
            InputAction::Pass
        }
    });
    gui.add_child(parent, child);
    let other = Probe::create(&mut gui, &log, "other", size, Probe::pass);
    column(&mut gui, &[other.into(), parent.into()]);
    gui.set_focus(child);

    let (_, unhandled) = send(&mut gui, tap(Key::Escape));
    assert_eq!(unhandled, None);
    // The parent consumed it, so the rest of the tree sees it blocked, and the focus chain doesn't see it again.
    let seen = log
        .borrow_mut()
        .drain(..)
        .map(|s| (s.name, s.focused, s.blocked))
        .collect::<Vec<_>>();
    assert_eq!(
        seen,
        [("child", true, false), ("parent", false, false), ("other", false, true)]
    );
}

#[test]
fn text_goes_only_to_the_focused_widget() {
    let mut gui = test_gui();
    let log = Log::default();
    let size = PhysicalSize::new(10, 10);
    let a = Probe::create(&mut gui, &log, "a", size, Probe::pass);
    let b = Probe::create(&mut gui, &log, "b", size, Probe::pass);
    gui.get_widget_mut(b).unwrap().focusable = true;
    column(&mut gui, &[a.into(), b.into()]);
    let text = || InputEvent::Text("x".to_string());
    let (_, unhandled) = send(&mut gui, text());
    assert_eq!(unhandled, Some(text()));
    assert!(take_names(&log).is_empty());
    gui.set_focus(b);
    let (_, unhandled) = send(&mut gui, text());
    assert_eq!(take_names(&log), ["b"]);
    assert_eq!(unhandled, Some(text()), "nobody consumed it");
}

#[test]
fn slider_keys() {
    let mut gui = test_gui();
    let changes = Rc::new(RefCell::new(Vec::new()));
    let slider = {
        let changes = changes.clone();
        Slider::builder("Value", 0.0..=1.0).build(&mut gui, move |_, value| changes.borrow_mut().push(value))
    };
    column(&mut gui, &[slider.into()]);
    send(&mut gui, tap(Key::Tab));
    assert_eq!(focused(&gui), Some(slider.into()));
    send(&mut gui, tap(Key::ArrowRight));
    send(&mut gui, key_repeat(Key::ArrowRight));
    assert!((slider.value(&gui) - 0.1).abs() < 1e-6);
    send(&mut gui, tap(Key::End));
    assert_eq!(slider.value(&gui), 1.0);
    // At the end, more presses change nothing and call no handler.
    let (_, unhandled) = send(&mut gui, tap(Key::ArrowUp));
    assert_eq!(unhandled, None);
    send(&mut gui, tap(Key::Home));
    assert_eq!(slider.value(&gui), 0.0);
    assert_eq!(changes.borrow().len(), 4);
}

#[test]
fn single_selection_is_one_stop_and_arrow_keys_select() {
    let mut gui = test_gui();
    let selected = Rc::new(Cell::new(None));
    let control = {
        let selected = selected.clone();
        SegmentedControl::builder("Choice", [(0, "0"), (1, "1"), (2, "2")])
            .build(&mut gui, move |_, index| selected.set(Some(index)))
    };
    let tabs: Vec<WidgetId<Button<Segment>>> = gui
        .children(control)
        .iter()
        .map(|segment| WidgetId(*segment, std::marker::PhantomData))
        .collect();
    let (after, _) = counting_button(&mut gui, "After");
    column(&mut gui, &[control.into(), after.into()]);

    // Only the selected segment is a Tab stop.
    send(&mut gui, tap(Key::Tab));
    assert_eq!(focused(&gui), Some(tabs[0].into()));
    send(&mut gui, tap(Key::Tab));
    assert_eq!(focused(&gui), Some(after.into()));
    send(&mut gui, key(Modifiers::SHIFT, Key::Tab));
    // The arrow keys select the next segment and move the focus to it, wrapping around.
    send(&mut gui, tap(Key::ArrowRight));
    assert_eq!(selected.get(), Some(1));
    assert_eq!(focused(&gui), Some(tabs[1].into()));
    assert!(tabs[1].is_on(&gui) && !tabs[0].is_on(&gui));
    send(&mut gui, tap(Key::ArrowLeft));
    send(&mut gui, tap(Key::ArrowLeft));
    assert_eq!(selected.get(), Some(2));
    assert_eq!(focused(&gui), Some(tabs[2].into()));
}

#[test]
fn dropdown_from_the_keyboard() {
    let mut gui = test_gui();
    let selected = Rc::new(Cell::new(None));
    let dropdown = {
        let selected = selected.clone();
        DropdownButton::builder("Choice", [(1, "One"), (2, "Two"), (3, "Three")])
            .selected_index(1)
            .build(&mut gui, move |_, value| selected.set(Some(value)))
    };
    column(&mut gui, &[dropdown.into()]);
    send(&mut gui, tap(Key::Tab));
    assert_eq!(focused(&gui), Some(dropdown.into()));

    // Enter opens the menu, with the focus on the selected option.
    send(&mut gui, tap(Key::Enter));
    let menu = gui.popups[0].node;
    let items = menu_items(&gui, menu);
    assert_eq!(focused(&gui), Some(items[1]));
    // Tab stays inside the menu.
    send(&mut gui, tap(Key::Tab));
    send(&mut gui, tap(Key::Tab));
    assert_eq!(focused(&gui), Some(items[0]));
    // Escape closes it without selecting, and gives the focus back.
    send(&mut gui, tap(Key::Escape));
    assert!(gui.popups.is_empty());
    assert_eq!(focused(&gui), Some(dropdown.into()));
    assert_eq!(selected.get(), None);

    // The arrow keys move between the options, and Enter picks one.
    send(&mut gui, tap(Key::Space));
    send(&mut gui, key_up(Key::Space));
    send(&mut gui, tap(Key::ArrowDown));
    let menu = gui.popups[0].node;
    assert_eq!(focused(&gui), Some(menu_items(&gui, menu)[2]));
    send(&mut gui, tap(Key::Enter));
    assert_eq!(selected.get(), Some(3));
    assert!(gui.popups.is_empty());
    assert_eq!(focused(&gui), Some(dropdown.into()));
}

#[test]
fn focus_is_dropped_when_the_widget_goes() {
    let mut gui = test_gui();
    let (a, _) = counting_button(&mut gui, "A");
    let root = column(&mut gui, &[a.into()]);
    gui.set_focus(a);
    gui.remove_child(root, a);
    assert_eq!(focused(&gui), None);
    // Detached widgets can't be focused.
    gui.set_focus(a);
    assert_eq!(focused(&gui), None);
}

#[test]
fn arrow_keys_scroll_the_area_holding_the_focus() {
    let mut gui = test_gui();
    let buttons: Vec<_> = (0..5)
        .map(|i| Button::builder(&i.to_string()).build(&mut gui, |_| {}))
        .collect();
    let size = Size::new(200, 100);
    let container = ScrollArea::builder()
        .modify_style(|style| {
            style.min_size = size;
            style.max_size = size.into();
        })
        .children(buttons.iter().map(|button| NodeId::from(*button)))
        .vertical_scroll()
        .build(&mut gui);
    column(&mut gui, &[container.into()]);
    let area = container;

    // The first button has the focus and doesn't use the arrow keys, so the scroll area around it does.
    gui.set_focus(buttons[0]);
    let (_, unhandled) = send(&mut gui, tap(Key::ArrowDown));
    assert_eq!(unhandled, None);
    assert!(area.scroll(&gui, Axis::Vertical) > 0.0);
    send(&mut gui, tap(Key::End));
    assert_eq!(area.scroll(&gui, Axis::Vertical), 1.0);
    send(&mut gui, tap(Key::Home));
    assert_eq!(area.scroll(&gui, Axis::Vertical), 0.0);
    // Without the focus inside, it doesn't react.
    gui.clear_focus();
    let (_, unhandled) = send(&mut gui, tap(Key::ArrowDown));
    assert!(unhandled.is_some());
    assert_eq!(area.scroll(&gui, Axis::Vertical), 0.0);
}

#[test]
fn space_toggles_a_check_box_despite_the_text_it_types() {
    let mut gui = test_gui();
    let checkbox = Button::checkbox_builder("Check")
        .toggled(true)
        .build(&mut gui, |_, _| {});
    column(&mut gui, &[checkbox.into()]);
    gui.set_focus(checkbox);
    // Hosts send the text a key types between its press and its release.
    send(&mut gui, tap(Key::Space));
    send(&mut gui, InputEvent::Text(" ".to_string()));
    send(&mut gui, key_up(Key::Space));
    assert!(!checkbox.is_toggled(&gui));
}

#[test]
fn focus_order_follows_reversed_directions() {
    // A tab view puts its tab bar after the content in a reversed column, so that the active tab is drawn over the
    // panel's top border. The tabs come first visually, so they come first for Tab too.
    let mut gui = test_gui();
    let (inside, _) = counting_button(&mut gui, "Inside");
    let content = NodeBuilder::new().child(inside).build(&mut gui);
    let tabs = TabView::event_builder(content)
        .tabs(["One", "Two"])
        .build(&mut gui, |_, _| {});
    column(&mut gui, &[tabs.into()]);
    send(&mut gui, tap(Key::Tab));
    let first = focused(&gui).unwrap();
    assert!(
        gui.get_widget(WidgetId::<Button<Tab>>(first, std::marker::PhantomData))
            .unwrap()
            .is_toggled()
    );
    send(&mut gui, tap(Key::Tab));
    assert_eq!(focused(&gui), Some(inside.into()));
}

#[test]
fn the_focus_shows_only_while_the_window_has_the_keyboard() {
    let mut gui = test_gui();
    let committed = Rc::new(Cell::new(0));
    let count = committed.clone();
    let spin = SpinBox::builder("Count", 0.0..=50.0).build(&mut gui, move |_, _| count.set(count.get() + 1));
    let (button, _) = counting_button(&mut gui, "OK");
    column(&mut gui, &[spin.into(), button.into()]);
    gui.move_focus(true);
    let field = gui.focused();
    assert_eq!(gui.focus_indicator(), Some(spin.into()));
    send(&mut gui, InputEvent::Text("7".to_string()));

    // The field keeps the focus, and what was typed isn't committed.
    gui.set_window_active(false);
    EventExecutor::new().execute(&mut gui, &mut ());
    assert_eq!(gui.focus_indicator(), None);
    assert_eq!((gui.focused(), gui.is_focus_visible()), (field, true));
    assert_eq!(committed.get(), 0);
    // The focus can move meanwhile, as an app may move it.
    gui.set_focus(button);
    assert_eq!(gui.focus_indicator(), None);
    gui.set_window_active(true);
    assert_eq!(gui.focus_indicator(), Some(button.into()));
}

#[test]
fn hiding_a_node_takes_the_focus_from_inside_it() {
    for visibility in [Visibility::Collapsed, Visibility::Hidden] {
        let mut gui = test_gui();
        let panel = Gui::column().build(&mut gui);
        let clicks = Rc::new(Cell::new(0));
        let start = {
            let clicks = clicks.clone();
            Button::builder("Start").build(&mut gui, move |mut context| {
                clicks.set(clicks.get() + 1);
                context.gui().set_visibility(panel, visibility);
            })
        };
        gui.add_child(panel, start);
        let (other, _) = counting_button(&mut gui, "Other");
        column(&mut gui, &[panel, other.into()]);
        click(&mut gui, start);
        assert_eq!((clicks.get(), focused(&gui)), (1, None));

        // Before the next layout and after it, Space is left to the host.
        for _ in 0..2 {
            let (_, unhandled) = send(&mut gui, tap(Key::Space));
            assert!(unhandled.is_some());
            send(&mut gui, key_up(Key::Space));
            gui.layout();
        }
        assert_eq!(clicks.get(), 1);

        // Nothing hidden takes the focus, until it is shown again.
        gui.set_focus(start);
        assert_eq!(focused(&gui), None);
        gui.set_visibility(panel, Visibility::Visible);
        gui.set_focus(start);
        assert_eq!(focused(&gui), Some(start.into()));
        // Moving a focused widget into something hidden hides it too.
        let hidden = Gui::column().visibility(visibility).build(&mut gui);
        gui.add_child(gui.root(), hidden);
        gui.add_child(hidden, start);
        assert_eq!(focused(&gui), None);
    }
}

#[test]
fn hiding_a_field_commits_what_was_typed() {
    let mut gui = test_gui();
    let committed = Rc::new(Cell::new(None));
    let value = committed.clone();
    let spin = SpinBox::builder("Count", 0.0..=50.0).build(&mut gui, move |_, number| value.set(Some(number)));
    column(&mut gui, &[spin.into()]);
    gui.set_focus_within(spin);
    send(&mut gui, InputEvent::Text("7".to_string()));
    gui.set_visibility(spin, Visibility::Collapsed);
    EventExecutor::new().execute(&mut gui, &mut ());
    assert!(committed.get().is_some());
    assert_eq!(focused(&gui), None);
}

#[test]
fn a_closing_popup_doesnt_give_the_focus_back_to_something_hidden() {
    let mut gui = test_gui();
    let (opener, _) = counting_button(&mut gui, "Open");
    let (inside, _) = counting_button(&mut gui, "Inside");
    column(&mut gui, &[opener.into()]);
    gui.set_focus(opener);
    gui.add_popup(inside, PopupAnchor::Below(opener.into()), true);
    assert_eq!(focused(&gui), Some(inside.into()));
    gui.set_visibility(opener, Visibility::Hidden);
    gui.remove_popup(inside);
    assert_eq!(focused(&gui), None);
}

#[test]
fn a_tab_views_hidden_page_gives_the_focus_to_its_tab() {
    let mut gui = test_gui();
    let (first, _) = counting_button(&mut gui, "First");
    let (second, _) = counting_button(&mut gui, "Second");
    let view = TabView::builder()
        .page("One", first)
        .page("Two", second)
        .build(&mut gui);
    column(&mut gui, &[view.into()]);
    let tabs = gui.children(gui.children(view)[1]).to_vec();
    gui.set_focus(first);
    view.set_selected_index(&mut gui, 1);
    assert_eq!(focused(&gui), Some(tabs[1]));
    // The focus elsewhere stays there.
    gui.set_focus(second);
    view.set_selected_index(&mut gui, 1);
    assert_eq!(focused(&gui), Some(second.into()));
}

#[test]
fn going_to_a_control_shows_the_user_where_it_is() {
    let mut gui = test_gui();
    let (elsewhere, _) = counting_button(&mut gui, "Search");
    let spins: Vec<_> = (0..60)
        .map(|index| SpinBox::builder(&format!("Size {index}"), 0.0..=9.0).build(&mut gui, |_, _| {}))
        .collect();
    let settings = Gui::column()
        .children(spins.iter().map(|spin| (*spin).into()))
        .build(&mut gui);
    let scroll = ScrollArea::builder().child(settings).vertical_scroll().build(&mut gui);
    let first = Gui::column().child(elsewhere).build(&mut gui);
    let tabs = TabView::builder()
        .page("First", first)
        .page("Settings", scroll)
        .grow()
        .build(&mut gui);
    column(&mut gui, &[tabs.into()]);
    draw(&mut gui);
    let last = *spins.last().unwrap();
    // It is on a page that isn't shown.
    gui.set_focus_from_keyboard(last);
    gui.set_focus_within(last);
    assert_eq!(focused(&gui), None);

    // After a click, so that the indicator doesn't show.
    click(&mut gui, elsewhere);
    assert!(!gui.focus_visible);
    // In one go, before the page is laid out.
    tabs.set_selected_index(&mut gui, 1);
    gui.set_focus_from_keyboard(last);
    let field = focused(&gui).expect("the spin box's field has the focus");
    assert!(gui.children(last).contains(&field));
    assert!(gui.focus_visible);
    draw(&mut gui);
    let is_in_view = |gui: &Gui| {
        let root = gui.root();
        let shown = gui.shown_rect(last, root);
        shown.is_some_and(|shown| shown.height() == gui.area(last).unwrap().border_rect().height())
    };
    assert!(is_in_view(&gui));

    // Again, after the user scrolled away from it.
    gui.reveal(spins[0]);
    draw(&mut gui);
    assert!(!is_in_view(&gui));
    gui.set_focus_from_keyboard(last);
    draw(&mut gui);
    assert!(is_in_view(&gui));
}
