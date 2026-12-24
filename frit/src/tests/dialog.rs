//! Dialogs: shown as a modal popup or in a window of the host's, answered with the buttons, Enter and Escape.

use std::{cell::Cell, rc::Rc};

use super::*;
use crate::accessibility::accesskit::Role;

/// The answer a dialog's handler got, if it ran.
type Answered = Rc<Cell<Option<DialogResponse>>>;

/// A GUI with a button, which is the default button, and a handler that records the answer.
fn dialog_gui() -> (Gui, WidgetId<Button>, Answered) {
    let mut gui = test_gui();
    let button = Button::builder("Delete Everything").build(&mut gui, |_| {});
    column_gui(&mut gui, &[button.into()]);
    gui.set_default_button(Some(button));
    (gui, button, Rc::new(Cell::new(None)))
}

/// Shows a confirmation over `gui`, destructive or not, recording its answer in `answered`.
fn confirm(gui: &mut Gui, destructive: bool, answered: &Answered) -> DialogId {
    let mut builder = Dialog::confirmation_builder("Delete Everything", "This can't be undone.", "Delete");
    if destructive {
        builder = builder.destructive();
    }
    let answered = answered.clone();
    builder.show(gui, move |_, response| answered.set(Some(response)))
}

/// The buttons of the dialog shown as the popup `root`: the confirming one, then Cancel.
fn buttons(gui: &Gui, root: NodeId) -> Vec<NodeId> {
    let row = *gui.children(root).last().unwrap();
    gui.children(row).to_vec()
}

#[test]
fn a_confirmation_is_a_centered_modal_popup_that_enter_confirms() {
    let (mut gui, button, answered) = dialog_gui();
    confirm(&mut gui, false, &answered);
    gui.layout();
    let root = gui.popups[0].node;
    assert!(gui.popups[0].modal);
    // Centered in the window.
    let rect = gui.area(root).unwrap().border_rect();
    let center = rect.center();
    assert!((center.x - 400).abs() <= 1 && (center.y - 300).abs() <= 1, "{rect:?}");
    // The confirming button first, and the default instead of the window's.
    let [delete, cancel] = buttons(&gui, root)[..] else {
        panic!("two buttons");
    };
    assert_eq!(gui.default_button().map(NodeId::from), Some(delete));
    assert_eq!(gui.focused(), Some(delete));
    assert!(gui.area(delete).unwrap().border_rect().max_x() <= gui.area(cancel).unwrap().border_rect().min_x());

    send(&mut gui, tap(Key::Enter));
    assert_eq!(answered.get(), Some(DialogResponse::Confirmed));
    // Closed and deleted, and the window's default button is back.
    assert!(gui.popups.is_empty());
    assert!(!gui.nodes.contains_key(root));
    assert_eq!(gui.default_button(), Some(button));
}

#[test]
fn escape_and_cancel_cancel() {
    let (mut gui, _, answered) = dialog_gui();
    confirm(&mut gui, false, &answered);
    send(&mut gui, tap(Key::Escape));
    assert_eq!(answered.get(), Some(DialogResponse::Cancelled));
    assert!(gui.popups.is_empty());

    answered.set(None);
    confirm(&mut gui, false, &answered);
    gui.layout();
    let cancel = buttons(&gui, gui.popups[0].node)[1];
    click(&mut gui, cancel);
    assert_eq!(answered.get(), Some(DialogResponse::Cancelled));
}

#[test]
fn a_destructive_action_isnt_the_default() {
    let (mut gui, _, answered) = dialog_gui();
    confirm(&mut gui, true, &answered);
    gui.layout();
    let cancel = buttons(&gui, gui.popups[0].node)[1];
    assert_eq!(gui.default_button(), None);
    assert_eq!(gui.focused(), Some(cancel));
    // Enter presses the focused Cancel.
    send(&mut gui, tap(Key::Enter));
    assert_eq!(answered.get(), Some(DialogResponse::Cancelled));
}

#[test]
fn unsaved_changes_are_saved_discarded_or_kept() {
    let (mut gui, _, answered) = dialog_gui();
    let ask = |gui: &mut Gui| {
        let answered = answered.clone();
        answered.set(None);
        Dialog::confirmation_builder("Save Changes?", "They will be lost otherwise.", "Save")
            .discard("Discard")
            .show(gui, move |_, response| answered.set(Some(response)));
        gui.layout();
        buttons(gui, gui.popups[0].node)
    };
    // Enter saves, and Escape stays.
    let [save, discard, cancel] = ask(&mut gui)[..] else {
        panic!("three buttons");
    };
    assert_eq!(gui.default_button().map(NodeId::from), Some(save));
    assert_eq!(gui.focused(), Some(save));
    let discard_button = gui.widget_id::<Button>(discard).unwrap();
    let role = gui.get_widget(discard_button).unwrap().visual_role();
    assert_eq!(role, VisualRole::BUTTON_DELETE);
    assert_eq!(gui.name_or_text(cancel), "Cancel");
    send(&mut gui, tap(Key::Enter));
    assert_eq!(answered.get(), Some(DialogResponse::Confirmed));
    ask(&mut gui);
    send(&mut gui, tap(Key::Escape));
    assert_eq!(answered.get(), Some(DialogResponse::Cancelled));
    // Only its own button discards.
    let discard = ask(&mut gui)[1];
    click(&mut gui, discard);
    assert_eq!(answered.get(), Some(DialogResponse::Discarded));
    assert!(gui.popups.is_empty());
}

#[test]
fn the_window_below_ignores_input() {
    let mut gui = test_gui();
    let answered = Answered::default();
    let pressed = Rc::new(Cell::new(false));
    let button = {
        let pressed = pressed.clone();
        Button::builder("Other").build(&mut gui, move |_| pressed.set(true))
    };
    column_gui(&mut gui, &[button.into()]);
    confirm(&mut gui, false, &answered);
    click(&mut gui, button);
    assert!(!pressed.get());
    assert_eq!(answered.get(), None);
}

#[test]
fn a_host_can_show_dialogs_in_windows_of_their_own() {
    let (mut gui, button, answered) = dialog_gui();
    gui.set_host_capabilities(HostCapabilities {
        dialog_windows: true,
        ..Default::default()
    });
    let id = confirm(&mut gui, false, &answered);
    assert!(gui.popups.is_empty());
    let [request] = &dialog_requests(&mut gui)[..] else {
        panic!("one request");
    };
    assert_eq!((request.id, request.dialog.title()), (id, "Delete Everything"));
    // The window's default button stays.
    assert_eq!(gui.default_button(), Some(button));

    // The host builds the dialog in its window's GUI, where Enter confirms.
    let mut window = test_gui();
    let root = request.dialog.build(&mut window);
    window.set_root(root);
    // The window's title is the dialog's, so its content has no heading: only the message.
    let text = window.children(root)[0];
    assert_eq!(window.children(text).len(), 1);
    send(&mut window, tap(Key::Enter));
    let response = dialog_response(&mut window).unwrap();
    assert_eq!(response, DialogResponse::Confirmed);
    assert_eq!(dialog_response(&mut window), None);

    // And gives the answer back.
    gui.respond_to_dialog(id, response).execute(&mut gui, &mut ());
    assert_eq!(answered.get(), Some(DialogResponse::Confirmed));
    // Only once.
    answered.set(None);
    gui.respond_to_dialog(id, DialogResponse::Cancelled)
        .execute(&mut gui, &mut ());
    assert_eq!(answered.get(), None);
}

#[test]
fn details_are_hidden_until_shown() {
    let mut gui = test_gui();
    Dialog::message_builder("Couldn't Save", "The disk is full.")
        .details("No space left on device")
        .show(&mut gui, |_, _| {});
    gui.layout();
    let root = gui.popups[0].node;
    let children = gui.children(root).to_vec();
    let details = gui.widget_id::<Expander>(children[1]).unwrap();
    assert_eq!(details.title(&gui), "Details");
    assert!(!details.is_expanded(&gui));
    let (heading, _) = gui.get_widget(details).unwrap().heading_and_content();
    click(&mut gui, heading);
    assert!(details.is_expanded(&gui));
    // A message box has only OK, which is the default.
    let ok = buttons(&gui, root);
    assert_eq!(ok.len(), 1);
    assert_eq!(gui.default_button().map(NodeId::from), Some(ok[0]));
    let tree = gui.accessibility_tree();
    let (_, dialog) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::AlertDialog)
        .unwrap();
    assert_eq!(dialog.label(), Some("Couldn't Save"));
    assert!(dialog.is_modal());
}

#[test]
fn long_details_scroll() {
    // With the theme's own grid unit, which the most height of the details is in.
    let mut gui = Gui::new(Rc::new(Theme::light()));
    let lines: Vec<String> = (0..100).map(|line| format!("File {line}")).collect();
    Dialog::confirmation_builder("Delete 100 Files", "This can't be undone.", "Delete")
        .details(&lines.join("\n"))
        .show(&mut gui, |_, _| {});
    let mut heights = Vec::new();
    // Also in a window with less height than the details may take, which are squeezed there.
    for height in [600, 300] {
        gui.set_root_area(PhysicalRect::from_size(PhysicalSize::new(800, height)));
        gui.layout();
        let root = gui.popups[0].node;
        let details = gui.widget_id::<Expander>(gui.children(root)[1]).unwrap();
        details.set_expanded(&mut gui, true);
        gui.layout();
        let dialog = gui.area(root).unwrap();
        assert!(dialog.border_rect().height() <= height);
        for button in buttons(&gui, root) {
            assert!(
                dialog
                    .content_rect
                    .contains_rect(&gui.area(button).unwrap().border_rect())
            );
        }
        let (_, content) = gui.get_widget(details).unwrap().heading_and_content();
        let area = gui.widget_id::<ScrollArea>(gui.children(content)[0]).unwrap();
        heights.push(gui.area(area).unwrap().border_rect().height());
        // Its frame merges with the expander's.
        assert!(open_sides(&gui, area).left && open_sides(&gui, area).bottom);
    }
    assert!(heights[1] > 0 && heights[1] < heights[0], "{heights:?}");
}
