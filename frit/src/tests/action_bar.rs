//! Action bars: toolbars, a list view's action bar and the app action bar in a window frame.

use super::*;
use crate::accessibility::accesskit::Role;

/// A command named `name`, with an icon, that does nothing.
fn command(gui: &mut Gui, name: &str) -> CommandId {
    Command::builder(name).icon(IconRole::EDIT_DELETE).build(gui, |_| {})
}

/// How many toolbars assistive technology sees.
fn toolbars(gui: &mut Gui) -> usize {
    let update = gui.accessibility_tree();
    update
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Toolbar)
        .count()
}

/// The items of `bar`, without its "…" button, which is shown only if they don't fit.
fn items(gui: &Gui, bar: impl Into<NodeId>) -> Vec<NodeId> {
    let (_more, items) = gui.children(bar.into()).split_last().unwrap();
    items.to_vec()
}

#[test]
fn a_toolbar_has_a_labeled_button_for_each_command() {
    let mut gui = test_gui();
    let (cut, copy) = (command(&mut gui, "Cut"), command(&mut gui, "Copy"));
    let bar = ActionBar::builder().command(cut).command(copy).build(&mut gui);
    column_gui(&mut gui, &[bar.into()]);
    let buttons = items(&gui, bar);
    assert_eq!(buttons.len(), 2);
    // Each shows its command's icon and name.
    assert!(buttons.iter().all(|button| button_content(&gui, *button).len() == 2));
    assert_eq!(toolbars(&mut gui), 1);
    cut.set_enabled(&mut gui, false);
    assert!(!gui.is_enabled(buttons[0]) && gui.is_enabled(buttons[1]));
}

#[test]
fn the_selection_action_bar_follows_the_selection() {
    let mut gui = test_gui();
    let remove = command(&mut gui, "Remove");
    let list = ListView::builder("Items", |gui: &mut Gui, name: &String| {
        Label::builder(name).build(gui).into()
    })
    .items(vec!["A".to_string(), "B".to_string()])
    .build(&mut gui, |_, _| {});
    list.set_selection_actions(&mut gui, [remove]);
    column_gui(&mut gui, &[list.into()]);
    let bar = gui.children(list)[0];
    assert_eq!(items(&gui, bar).len(), 1);
    // Its commands are disabled while nothing is selected.
    assert!(!remove.is_enabled(&gui));
    list.set_selected_index(&mut gui, Some(1));
    assert!(remove.is_enabled(&gui));
    // Removing the selected item leaves nothing selected.
    list.remove(&mut gui, 1);
    assert!(!remove.is_enabled(&gui));
    let row = gui.get_widget(list).unwrap().row(0);
    click(&mut gui, row);
    assert!(remove.is_enabled(&gui));
    // Without selection actions, the bar is gone and the commands are the app's to enable again.
    list.remove_selection_actions(&mut gui);
    assert_eq!(gui.children(list).len(), 1);
    list.set_selected_index(&mut gui, None);
    assert!(remove.is_enabled(&gui));
}

#[test]
fn the_selection_action_bar_is_attached_above_the_list() {
    let mut gui = padded_gui();
    let remove = command(&mut gui, "Remove");
    let list = ListView::builder("Items", |gui: &mut Gui, name: &String| {
        Label::builder(name).build(gui).into()
    })
    .items(vec!["A".to_string()])
    .build(&mut gui, |_, _| {});
    list.set_selection_actions(&mut gui, [remove]);
    column_gui(&mut gui, &[list.into()]);
    let list_rect = gui.area(list).unwrap().content_rect;
    let bar = gui.children(list)[0];
    let button = gui.area(gui.children(bar)[0]).unwrap().border_rect();
    let frame = gui.children(list)[1];
    let frame_rect = gui.area(frame).unwrap().border_rect();
    // The bar is at the list's start, and the frame around the rows below it, as close as related controls are.
    assert_eq!(button.origin, list_rect.origin);
    assert_eq!(
        frame_rect.min_y() - button.max_y(),
        metric(&gui, MetricRole::SPACING_RELATED)
    );
    assert_eq!(frame_rect.min_x(), list_rect.min_x());
    assert_eq!(gui.tables.surfaces.get(frame), Some(&SurfaceRole::PANEL));
}

#[test]
fn an_undecorated_frame_shows_the_app_actions_along_the_top() {
    let mut gui = test_gui();
    let content = NodeBuilder::new().build(&mut gui);
    gui.set_root(content);
    let mut frame = WindowFrame::new(&mut gui, "App");
    // Without app actions, the content is the root.
    assert_eq!((frame.node(), gui.root()), (content, content));
    let new = command(&mut gui, "New");
    gui.set_app_actions([new]);
    assert!(frame.update(&mut gui));
    assert!(!frame.update(&mut gui));
    // The frame is the top of the tree, and the content is still the root.
    assert_eq!((gui.top_node(), gui.root()), (frame.node(), content));
    let children = gui.children(frame.node()).to_vec();
    assert_eq!(children[1], content);
    // At the start, padded from the window's edges and from the content as the content is from the window's edges.
    gui.layout();
    let padding = metric(&gui, MetricRole::WINDOW_PADDING);
    let button = gui.area(gui.children(children[0])[0]).unwrap().border_rect();
    assert_eq!(button.origin, PhysicalPoint::new(padding, padding));
    let content_rect = gui.area(content).unwrap().content_rect;
    assert_eq!(content_rect.min_y() - button.max_y(), padding);
    assert_eq!(content_rect.min_x(), padding);
    // A button showing the command's icon alone.
    let buttons = items(&gui, children[0]);
    assert_eq!(buttons.len(), 1);
    assert_eq!(gui.children(buttons[0]).len(), 1);
    assert_eq!(gui.name(buttons[0]), Some("New"));
    // The content is the root again once there are none.
    gui.set_app_actions([]);
    frame.update(&mut gui);
    assert_eq!((gui.top_node(), gui.root()), (content, content));
}

#[test]
fn a_decorated_frame_shows_the_app_actions_in_its_title_bar() {
    let mut gui = test_gui();
    let content = NodeBuilder::new().build(&mut gui);
    gui.set_root(content);
    let new = command(&mut gui, "New");
    gui.set_app_actions([new]);
    let mut frame = WindowFrame::new(&mut gui, "App");
    assert!(frame.set_decorated(&mut gui, true));
    let titlebar = frame.titlebar().unwrap();
    assert_eq!(gui.children(frame.node()).to_vec(), vec![titlebar.into(), content]);
    gui.layout();
    assert_eq!(toolbars(&mut gui), 1);
    let open = command(&mut gui, "Open");
    gui.set_app_actions([new, open]);
    frame.update(&mut gui);
    // At the start, before the title.
    let bar = gui.children(titlebar)[0];
    assert_eq!(items(&gui, bar).len(), 2);
    // Without decorations, the bar moves out of the title bar.
    frame.set_decorated(&mut gui, false);
    assert!(frame.titlebar().is_none());
    gui.layout();
    assert_eq!(toolbars(&mut gui), 1);
}

#[test]
fn a_new_root_takes_the_place_of_the_old_one_in_the_frame() {
    let mut gui = test_gui();
    let old = NodeBuilder::new().build(&mut gui);
    gui.set_root(old);
    let mut frame = WindowFrame::new(&mut gui, "App");
    assert!(frame.set_decorated(&mut gui, true));
    let titlebar = frame.titlebar().unwrap();
    // Swapped out, the old content is kept, and grows as it did before it was framed.
    let swapped = Gui::row().build(&mut gui);
    assert_eq!(gui.swap_root(swapped), old);
    assert_eq!(gui.children(frame.node()).to_vec(), vec![titlebar.into(), swapped]);
    assert!(frame.update(&mut gui));
    assert_eq!(frame.content(), swapped);
    assert_eq!(gui.style(old).map(|style| style.grow), Some(false));
    assert_eq!(gui.style(swapped).map(|style| style.grow), Some(true));
    // Set, the new content replaces the old, which is deleted with the title bar kept.
    let label = Label::builder("New").build(&mut gui);
    let new = Gui::column().child(label).build(&mut gui);
    gui.set_root(new);
    assert!(gui.style(swapped).is_none());
    assert!(frame.update(&mut gui));
    assert_eq!(gui.children(frame.node()).to_vec(), vec![titlebar.into(), new]);
    gui.layout();
    let content = gui.area(new).unwrap().border_rect();
    assert!(content.min_y() >= gui.area(titlebar).unwrap().border_rect().max_y());
    assert!(!gui.area(label).unwrap().hidden);
    // Undecorated, the new content is the top of the tree.
    frame.set_decorated(&mut gui, false);
    assert_eq!((gui.top_node(), gui.root()), (new, new));
    assert_eq!(gui.style(new).map(|style| style.grow), Some(false));
}

#[test]
fn a_frame_is_built_again_after_the_gui_is_cleared() {
    let mut gui = test_gui();
    let content = NodeBuilder::new().build(&mut gui);
    gui.set_root(content);
    let mut frame = WindowFrame::new(&mut gui, "App");
    frame.set_decorated(&mut gui, true);
    gui.clear();
    assert_eq!(gui.top_node(), gui.root());
    assert!(frame.update(&mut gui));
    let titlebar = frame.titlebar().unwrap();
    assert_eq!(gui.top_node(), frame.node());
    assert_eq!(gui.children(frame.node()).to_vec(), vec![titlebar.into(), gui.root()]);
}

#[test]
fn a_toolbar_shows_an_icon_alone_for_a_command_that_prefers_it() {
    let mut gui = test_gui();
    let cut = command(&mut gui, "Cut");
    let undo = Command::builder("Undo")
        .icon_only(IconRole::EDIT_UNDO)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::Z))
        .build(&mut gui, |_| {});
    let bar = ActionBar::builder().commands([cut, undo]).build(&mut gui);
    column_gui(&mut gui, &[bar.into()]);
    let buttons = gui.children(bar).to_vec();
    assert_eq!(button_content(&gui, buttons[0]).len(), 2);
    // A square of the icon alone, named and described by the command.
    assert_eq!(button_content(&gui, buttons[1]).len(), 1);
    let control = metric(&gui, MetricRole::CONTROL_HEIGHT);
    assert_eq!(
        gui.area(buttons[1]).unwrap().border_rect().size,
        PhysicalSize::splat(control)
    );
    assert_eq!(gui.name(buttons[1]), Some("Undo"));
    let shortcut = undo.shortcut(&gui).unwrap();
    assert_eq!(gui.tooltip(buttons[1]), Some(format!("Undo ({shortcut})").as_str()));
}

#[test]
fn a_toolbar_can_hold_a_split_button() {
    let mut gui = test_gui();
    let (cut, save, save_as) = (
        command(&mut gui, "Cut"),
        command(&mut gui, "Save"),
        command(&mut gui, "Save As"),
    );
    let bar = ActionBar::builder().command(cut).split(save, [save_as]).build(&mut gui);
    column_gui(&mut gui, &[bar.into()]);
    let items = items(&gui, bar);
    assert_eq!(items.len(), 2);
    // A split button: the command's button and the arrow, which lists the variations.
    let split = WidgetId::<SplitButton>(items[1], std::marker::PhantomData);
    assert!(gui.get_widget(split).is_some());
    let arrow = gui.children(split)[1];
    click(&mut gui, arrow);
    let menu = gui.popups[0].node;
    assert_eq!(gui.name(menu_items(&gui, menu)[0]), Some("Save As"));
}

#[test]
fn a_selection_action_bar_enables_a_split_buttons_variations() {
    let mut gui = test_gui();
    let (copy, delete, forever) = (
        command(&mut gui, "Copy"),
        command(&mut gui, "Delete"),
        command(&mut gui, "Delete Forever"),
    );
    let list = ListView::builder("Items", |gui: &mut Gui, name: &String| {
        Label::builder(name).build(gui).into()
    })
    .items(["A", "B"].map(String::from))
    .build(&mut gui, |_, _| {});
    list.set_selection_actions(&mut gui, [copy.into(), ActionBarItem::split(delete, [forever])]);
    column_gui(&mut gui, &[list.into()]);
    let bar = gui.children(list)[0];
    assert_eq!(items(&gui, bar).len(), 2);
    let enabled = |gui: &Gui| [copy, delete, forever].map(|command| command.is_enabled(gui));
    assert_eq!(enabled(&gui), [false; 3]);
    list.set_selected_index(&mut gui, Some(0));
    assert_eq!(enabled(&gui), [true; 3]);
    // Removing the bar gives every command back to the app.
    list.set_selected_index(&mut gui, None);
    list.remove_selection_actions(&mut gui);
    assert_eq!(enabled(&gui), [true; 3]);
}

#[test]
fn a_lists_own_actions_come_after_those_on_the_selection() {
    let mut gui = padded_gui();
    let [cut, delete, paste, add] = ["Cut", "Delete", "Paste", "Add"].map(|name| command(&mut gui, name));
    let list = ListView::builder("Items", |gui: &mut Gui, name: &String| {
        Label::builder(name).build(gui).into()
    })
    .items(vec!["A".to_string()])
    .build(&mut gui, |_, _| {});
    // Given first, they still come last.
    list.set_list_actions(&mut gui, [paste, add]);
    list.set_selection_actions(&mut gui, [cut, delete]);
    column_gui(&mut gui, &[list.into()]);
    let bar = gui.children(list)[0];
    let children = items(&gui, bar);
    let names: Vec<_> = children.iter().map(|child| gui.name_or_text(*child)).collect();
    assert_eq!(names, ["Cut", "Delete", "", "Paste", "Add"]);
    // There is more space between the groups than in them.
    let rect = |index: usize| gui.area(children[index]).unwrap().border_rect();
    assert_eq!(
        rect(1).min_x() - rect(0).max_x(),
        metric(&gui, MetricRole::SPACING_RELATED)
    );
    assert_eq!(
        rect(3).min_x() - rect(1).max_x(),
        metric(&gui, MetricRole::SPACING_SECTION)
    );

    // The selection has nothing to do with whether they are enabled, which is the app's to say.
    let enabled = |gui: &Gui| [cut, delete, paste, add].map(|command| command.is_enabled(gui));
    assert_eq!(enabled(&gui), [false, false, true, true]);
    paste.set_enabled(&mut gui, false);
    list.set_selected_index(&mut gui, Some(0));
    assert_eq!(enabled(&gui), [true, true, false, true]);

    // Either group can go without the other, and the bar with the last of them.
    list.remove_selection_actions(&mut gui);
    let bar = gui.children(list)[0];
    assert_eq!(items(&gui, bar).len(), 2);
    list.remove_list_actions(&mut gui);
    assert_eq!(gui.children(list).len(), 1);
    assert_eq!(enabled(&gui), [true, true, false, true]);
}

#[test]
fn a_tree_has_actions_of_its_own() {
    let mut gui = test_gui();
    let [delete, add] = ["Delete", "Add"].map(|name| command(&mut gui, name));
    let tree = TreeView::builder("Items", |gui: &mut Gui, name: &String| {
        Label::builder(name).build(gui).into()
    })
    .build(&mut gui, |_, _| {});
    tree.set_selection_actions(&mut gui, [delete]);
    tree.set_list_actions(&mut gui, [add]);
    column_gui(&mut gui, &[tree.into()]);
    // The gap between the groups counts as an item.
    let bar = gui.children(tree)[0];
    assert_eq!(items(&gui, bar).len(), 3);
    assert!(!delete.is_enabled(&gui) && add.is_enabled(&gui));
    tree.remove_list_actions(&mut gui);
    let bar = gui.children(tree)[0];
    assert_eq!(items(&gui, bar).len(), 1);
}
