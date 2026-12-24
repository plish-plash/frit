//! Split buttons: the command's button, the arrow's menu of variations, and what assistive technology reads.

use std::{cell::RefCell, rc::Rc};

use super::*;
use crate::accessibility::{access_id, accesskit::Role};

const SAVE_AS: Shortcut = Shortcut::new(Modifiers::COMMAND.with(Modifiers::SHIFT), Key::S);

/// The names of the commands that ran, in order.
type RunLog = Rc<RefCell<Vec<&'static str>>>;

/// A split button for Save, with Save As (which has a shortcut) and Export, each command logging its name when it
/// runs. Laid out, with the commands.
fn split_gui(gui: &mut Gui) -> (WidgetId<SplitButton>, [CommandId; 3], RunLog) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let command = |gui: &mut Gui, name: &'static str, shortcut: Option<Shortcut>| {
        let log = log.clone();
        let mut builder = Command::builder(name).icon(IconRole::DOCUMENT_SAVE);
        if let Some(shortcut) = shortcut {
            builder = builder.shortcut(shortcut);
        }
        builder.build(gui, move |_| log.borrow_mut().push(name))
    };
    let save = command(gui, "Save", None);
    let save_as = command(gui, "Save As", Some(SAVE_AS));
    let export = command(gui, "Export", None);
    let split = SplitButton::builder(save).variations([save_as, export]).build(gui);
    column_gui(gui, &[split.into()]);
    (split, [save, save_as, export], log)
}

/// The split button's arrow.
fn arrow(gui: &Gui, split: WidgetId<SplitButton>) -> NodeId {
    gui.children(split)[1]
}

#[test]
fn the_button_runs_the_command_and_the_arrow_lists_the_variations() {
    let mut gui = test_gui();
    let (split, _, log) = split_gui(&mut gui);
    let button = gui.children(split)[0];
    click(&mut gui, button);
    assert_eq!(*log.borrow(), ["Save"]);
    assert!(gui.popups.is_empty());

    let arrow = arrow(&gui, split);
    click(&mut gui, arrow);
    let menu = gui.popups[0].node;
    gui.layout();
    // Below the split button, one item for each variation.
    let split_area = gui.area(split).unwrap().border_rect();
    assert!(gui.area(menu).unwrap().border_rect().min_y() >= split_area.max_y());
    let items = gui.children(menu).to_vec();
    assert_eq!(items.len(), 2);
    click(&mut gui, items[1]);
    assert_eq!(*log.borrow(), ["Save", "Export"]);
    // Running one closes the menu.
    assert!(gui.popups.is_empty());

    // So does Escape, without running anything.
    click(&mut gui, arrow);
    send(&mut gui, key(Modifiers::NONE, Key::Escape));
    assert!(gui.popups.is_empty());
    assert_eq!(log.borrow().len(), 2);
}

#[test]
fn menu_items_are_enabled_with_their_commands() {
    let mut gui = test_gui();
    let (split, [save, save_as, _], log) = split_gui(&mut gui);
    save.set_enabled(&mut gui, false);
    save_as.set_enabled(&mut gui, false);
    // The button is disabled with its command, but the arrow isn't, while one of the variations is enabled.
    let arrow = arrow(&gui, split);
    assert!(!gui.is_enabled(gui.children(split)[0]) && gui.is_enabled(arrow));
    click(&mut gui, arrow);
    let menu = gui.popups[0].node;
    gui.layout();
    let items = gui.children(menu).to_vec();
    assert!(!gui.is_enabled(items[0]) && gui.is_enabled(items[1]));
    // The focus starts on the first item that can be used.
    assert_eq!(gui.focused(), Some(items[1]));
    click(&mut gui, items[0]);
    assert!(log.borrow().is_empty());
}

#[test]
fn assistive_technology_hears_the_arrow_and_the_shortcuts() {
    let mut gui = test_gui();
    let (split, _, _) = split_gui(&mut gui);
    let arrow = arrow(&gui, split);
    click(&mut gui, arrow);
    let menu = gui.popups[0].node;
    gui.layout();
    let items = gui.children(menu).to_vec();
    let update = gui.accessibility_tree();
    let node = |id: NodeId| &update.nodes.iter().find(|(node, _)| *node == access_id(id)).unwrap().1;
    let arrow = node(arrow);
    assert_eq!(
        (arrow.role(), arrow.label(), arrow.is_expanded()),
        (Role::Button, Some("More options for Save"), Some(true))
    );
    let save_as = node(items[0]);
    assert_eq!((save_as.role(), save_as.label()), (Role::MenuItem, Some("Save As")));
    assert_eq!(save_as.keyboard_shortcut(), Some(SAVE_AS.to_string().as_str()));
    // The item shows its icon, name and shortcut; the one without a shortcut, its icon and name.
    assert_eq!(button_content(&gui, items[0]).len(), 3);
    assert_eq!(button_content(&gui, items[1]).len(), 2);
}

#[test]
fn a_command_role_colors_both_parts_but_not_the_menu() {
    let mut gui = test_gui();
    let delete = Command::builder("Delete")
        .role(CommandRole::DELETE)
        .build(&mut gui, |_| {});
    let forever = Command::builder("Delete Forever")
        .role(CommandRole::DELETE)
        .build(&mut gui, |_| {});
    let split = SplitButton::builder(delete).variation(forever).build(&mut gui);
    let plain = Button::command_builder(forever).build(&mut gui);
    column_gui(&mut gui, &[split.into(), plain.into()]);
    fn widget<W: 'static>(gui: &Gui, node: impl Into<NodeId>) -> &W {
        let widget = gui.nodes[node.into()].widget.as_ref().unwrap();
        widget.as_any().downcast_ref::<W>().unwrap()
    }
    let main = gui.children(split)[0];
    assert_eq!(widget::<Button>(&gui, main).visual_role(), VisualRole::BUTTON_DELETE);
    assert_eq!(widget::<Button>(&gui, plain).visual_role(), VisualRole::BUTTON_DELETE);
    let arrow = arrow(&gui, split);
    assert_eq!(
        widget::<SplitArrow>(&gui, arrow).visual_role(),
        VisualRole::BUTTON_DELETE
    );

    // Menu items look the same whatever their command's role.
    click(&mut gui, arrow);
    let item = gui.children(gui.popups[0].node)[0];
    assert_eq!(
        widget::<Button<MenuItem>>(&gui, item).visual_role(),
        VisualRole::BUTTON_FLAT
    );
}

#[test]
fn an_icon_only_command_shows_its_icon_alone_on_the_button_but_not_in_the_menu() {
    let mut gui = test_gui();
    let zoom_in = Command::builder("Zoom In")
        .icon_only(IconRole::ZOOM_IN)
        .build(&mut gui, |_| {});
    let zoom_fit = Command::builder("Zoom to Fit")
        .icon_only(IconRole::ZOOM_FIT_BEST)
        .build(&mut gui, |_| {});
    let split = SplitButton::builder(zoom_in).variation(zoom_fit).build(&mut gui);
    column_gui(&mut gui, &[split.into()]);
    let main = gui.children(split)[0];
    assert_eq!(button_content(&gui, main).len(), 1);
    assert_eq!(gui.name(main), Some("Zoom In"));
    let control = metric(&gui, MetricRole::CONTROL_HEIGHT);
    assert_eq!(gui.area(main).unwrap().border_rect().width(), control);
    // The menu item shows the icon and the name.
    let arrow = arrow(&gui, split);
    click(&mut gui, arrow);
    let item = gui.children(gui.popups[0].node)[0];
    assert_eq!(button_content(&gui, item).len(), 2);
}

#[test]
fn the_arrow_is_enabled_while_any_variation_is() {
    let mut gui = test_gui();
    let (split, [save, save_as, export], _) = split_gui(&mut gui);
    let arrow = arrow(&gui, split);
    save_as.set_enabled(&mut gui, false);
    assert!(gui.is_enabled(arrow));
    export.set_enabled(&mut gui, false);
    assert!(!gui.is_enabled(arrow));
    // Disabled, it doesn't open the menu.
    click(&mut gui, arrow);
    assert!(gui.popups.is_empty());
    // The main command doesn't change it.
    save.set_enabled(&mut gui, true);
    assert!(!gui.is_enabled(arrow));
    export.set_enabled(&mut gui, true);
    assert!(gui.is_enabled(arrow));
    // A variation that starts disabled leaves the arrow enabled while another variation is.
    let undo = Command::builder("Undo").enabled(false).build(&mut gui, |_| {});
    let redo = Command::builder("Redo").build(&mut gui, |_| {});
    let other = SplitButton::builder(save).variations([undo, redo]).build(&mut gui);
    column_gui(&mut gui, &[other.into()]);
    assert!(gui.is_enabled(gui.children(other)[1]));
}

/// The apps that can open the selected file, and those it was opened in.
#[derive(Default)]
struct Files {
    apps: Vec<&'static str>,
    opened: Vec<&'static str>,
}

/// A split button that opens a file, whose menu lists the apps that can.
fn open_split(gui: &mut Gui) -> (WidgetId<SplitButton>, CommandId) {
    let open = Command::builder("Open").build(gui, |_| {});
    let split = SplitButton::builder(open)
        .variations_with(|mut context| {
            let (gui, files) = context.gui_and_app::<Files>();
            let command = |app: &&'static str| {
                let app = *app;
                Command::builder(&format!("Open in {app}"))
                    .build(gui, move |mut context| context.app::<Files>().opened.push(app))
            };
            files.apps.iter().map(command).collect::<Vec<_>>()
        })
        .build(gui);
    (split, open)
}

/// Clicks `node`, with `files` as the app's state.
fn click_with(gui: &mut Gui, files: &mut Files, node: NodeId) {
    gui.layout();
    let position = gui.area(node).unwrap().border_rect().center();
    for event in [InputEvent::MouseMotion(position), press(), release()] {
        gui.handle_input(event).0.execute(gui, files);
    }
    gui.layout();
}

/// The names of the items of the open menu.
fn menu_names(gui: &Gui) -> Vec<String> {
    let items = gui.children(gui.popups[0].node);
    items.iter().map(|item| gui.name_or_text(*item)).collect()
}

#[test]
fn variations_from_a_function_are_worked_out_as_the_menu_opens() {
    let mut gui = test_gui();
    let (split, open) = open_split(&mut gui);
    column_gui(&mut gui, &[split.into()]);
    let arrow = arrow(&gui, split);
    let mut files = Files::default();
    let commands = gui.commands.len();

    // There are none, so there is no menu.
    click_with(&mut gui, &mut files, arrow);
    assert!(gui.popups.is_empty());

    files.apps = vec!["Editor", "Viewer"];
    click_with(&mut gui, &mut files, arrow);
    assert_eq!(menu_names(&gui), ["Open in Editor", "Open in Viewer"]);
    let item = gui.children(gui.popups[0].node)[1];
    click_with(&mut gui, &mut files, item);
    assert_eq!(files.opened, ["Viewer"]);
    assert!(gui.popups.is_empty());

    // Those made for the last menu are deleted, rather than collecting.
    files.apps = vec!["Browser"];
    click_with(&mut gui, &mut files, arrow);
    assert_eq!(menu_names(&gui), ["Open in Browser"]);
    assert_eq!(gui.commands.len(), commands + 1);
    click_with(&mut gui, &mut files, arrow);
    assert!(gui.popups.is_empty());

    // The arrow is enabled with the command.
    open.set_enabled(&mut gui, false);
    assert!(!gui.is_enabled(arrow));

    // The rest go with the split button.
    gui.delete(split);
    assert_eq!(gui.commands.len(), commands);
}

#[test]
fn a_function_can_return_commands_that_stay() {
    let mut gui = test_gui();
    let [save, save_as, export] =
        ["Save", "Save As", "Export"].map(|name| Command::builder(name).build(&mut gui, |_| {}));
    let split = SplitButton::builder(save)
        .variation(save_as)
        .variations_with(move |_| [export])
        .build(&mut gui);
    column_gui(&mut gui, &[split.into()]);
    let arrow = arrow(&gui, split);
    for _ in 0..2 {
        click(&mut gui, arrow);
        // After the ones that are always there.
        assert_eq!(menu_names(&gui), ["Save As", "Export"]);
        send(&mut gui, key(Modifiers::NONE, Key::Escape));
    }
    gui.delete(split);
    assert!(gui.commands.contains_key(export));
}

#[test]
fn a_dropped_split_button_works_out_its_variations_too() {
    let mut gui = test_gui();
    let open = Command::builder("Open").build(&mut gui, |_| {});
    let bar = ActionBar::builder()
        .split_with(open, |mut context| {
            let (gui, files) = context.gui_and_app::<Files>();
            let command = |app: &&'static str| Command::builder(app).build(gui, |_| {});
            files.apps.iter().map(command).collect::<Vec<_>>()
        })
        .build(&mut gui);
    column_gui(&mut gui, &[bar.into()]);
    gui.set_root_area(PhysicalRect::new(PhysicalPoint::origin(), PhysicalSize::new(30, 600)));
    gui.layout();
    let more = *gui.children(bar).last().unwrap();
    let mut files = Files {
        apps: vec!["Editor"],
        ..Files::default()
    };
    click_with(&mut gui, &mut files, more);
    assert_eq!(menu_names(&gui), ["Open", "Editor"]);
}
