//! Files on the clipboard, and the commands that paste them.

use std::{cell::RefCell, path::PathBuf, rc::Rc};

use super::*;

const PASTE: Shortcut = Shortcut::new(Modifiers::COMMAND, Key::V);

fn paths() -> Vec<PathBuf> {
    vec![PathBuf::from("/tmp/a.txt"), PathBuf::from("/tmp/b.txt")]
}

/// A Paste command that keeps what it pastes.
fn paste_command(gui: &mut Gui) -> (CommandId, Rc<RefCell<Vec<ClipboardFiles>>>) {
    let pasted = Rc::new(RefCell::new(Vec::new()));
    let sink = pasted.clone();
    let command = Command::builder("Paste")
        .shortcut(PASTE)
        .build_file_paste(gui, move |_, files| sink.borrow_mut().push(files));
    (command, pasted)
}

#[test]
fn paste_is_enabled_while_there_are_files() {
    let mut gui = test_gui();
    let (paste, pasted) = paste_command(&mut gui);
    let button = Button::command_builder(paste).build(&mut gui);
    column_gui(&mut gui, &[button.into()]);
    assert!(!paste.is_enabled(&gui) && !gui.is_enabled(button));

    // Files put there outside a handler are noticed by the next frame.
    gui.clipboard().set_files(ClipboardFiles::copied(paths()));
    assert!(gui.needs_redraw());
    gui.layout();
    assert!(paste.is_enabled(&gui) && gui.is_enabled(button));
    click(&mut gui, button);
    send(&mut gui, key(Modifiers::COMMAND, Key::V));
    let copied = ClipboardFiles::copied(paths());
    assert_eq!(*pasted.borrow(), [copied.clone(), copied]);

    // It also needs the app to have it enabled.
    paste.set_enabled(&mut gui, false);
    assert!(!paste.is_enabled(&gui) && !gui.is_enabled(button));
    paste.set_enabled(&mut gui, true);
    assert!(gui.is_enabled(button));
    gui.clipboard().set_text("text");
    gui.layout();
    assert!(!paste.is_enabled(&gui) && !gui.is_enabled(button));
}

#[test]
fn cut_files_are_pasted_once() {
    let mut gui = test_gui();
    let (paste, pasted) = paste_command(&mut gui);
    column_gui(&mut gui, &[]);
    gui.clipboard().set_files(ClipboardFiles::cut(paths()));
    send(&mut gui, key(Modifiers::COMMAND, Key::V));
    assert!(!paste.is_enabled(&gui));
    send(&mut gui, key(Modifiers::COMMAND, Key::V));
    assert_eq!(*pasted.borrow(), [ClipboardFiles::cut(paths())]);
}

#[test]
fn a_drop_needs_nothing_on_the_clipboard() {
    let mut gui = test_gui();
    let (paste, _) = paste_command(&mut gui);
    let target = Gui::column()
        .min_size(Size::new(20, 20))
        .drop_target(DropTarget::files(paste, |_, _| {}))
        .build(&mut gui);
    column_gui(&mut gui, &[target]);
    gui.drag_enter([DragKind::Files]);
    let at = gui.nodes[target].area.border_rect().center();
    assert_eq!(gui.drag_motion(at), Some(DragKind::Files));
    // Unless the app disabled pasting.
    paste.set_enabled(&mut gui, false);
    assert_eq!(gui.drag_motion(at), None);
}

#[test]
fn a_text_field_pastes_the_paths_of_files() {
    let mut gui = test_gui();
    let (_, pasted) = paste_command(&mut gui);
    let field = TextField::builder("Notes").multi_line(3).build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[field.into()]);
    gui.clipboard().set_files(ClipboardFiles::copied(paths()));
    click(&mut gui, field);
    send(&mut gui, key(Modifiers::COMMAND, Key::V));
    assert_eq!(field.text(&gui), "/tmp/a.txt\n/tmp/b.txt");
    assert!(pasted.borrow().is_empty());
}
