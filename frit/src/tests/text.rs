//! Text fields: typing, editing keys, selection, the clipboard, undo, IME preedits, and how they fit with focus,
//! shortcuts and scrolling.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use super::*;

fn typed(text: &str) -> Event {
    InputEvent::Text(text.to_string())
}

/// Types `text` one character at a time, as a keyboard does.
fn type_chars(gui: &mut Gui, text: &str) {
    for c in text.chars() {
        send(gui, typed(&c.to_string()));
    }
}

/// A focused single-line field in a laid-out GUI, and the texts it reported.
fn field_gui(gui: &mut Gui, builder: TextFieldBuilder) -> (WidgetId<TextField>, Rc<RefCell<Vec<String>>>) {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let field = {
        let changes = changes.clone();
        builder.build(gui, move |_, text| changes.borrow_mut().push(text))
    };
    show_focused(gui, field);
    (field, changes)
}

/// A focused password field in a laid-out GUI.
fn password_gui(gui: &mut Gui, text: &str) -> WidgetId<TextField<Password>> {
    let field = TextField::password_builder("Password").text(text).build(gui, |_, _| {});
    show_focused(gui, field);
    field
}

/// `field` alone in a laid-out GUI, with the focus.
fn show_focused(gui: &mut Gui, field: impl Into<NodeId> + Copy) {
    let root = NodeBuilder::new()
        .modify_style(|style| {
            style.direction = Direction::Column;
            style.cross_align = Align::Start;
        })
        .child(field)
        .build(gui);
    gui.set_root(root);
    gui.layout();
    gui.set_focus(field);
}

#[test]
fn typing_inserts_text_and_reports_it() {
    let mut gui = test_gui();
    let (field, changes) = field_gui(&mut gui, TextField::builder("Name"));
    type_chars(&mut gui, "hi");
    assert_eq!(field.text(&gui), "hi");
    assert_eq!(*changes.borrow(), ["h", "hi"]);
    // Text goes only to the focused widget.
    gui.clear_focus();
    let (_, unhandled) = send(&mut gui, typed("x"));
    assert!(unhandled.is_some());
    assert_eq!(field.text(&gui), "hi");
}

#[test]
fn editing_keys() {
    let mut gui = test_gui();
    let (field, _) = field_gui(&mut gui, TextField::builder("Name").text("one two three"));
    // Ctrl+Backspace deletes a word, Backspace a character.
    send(&mut gui, key(Modifiers::WORD, Key::Backspace));
    assert_eq!(field.text(&gui), "one two ");
    send(&mut gui, tap(Key::Backspace));
    assert_eq!(field.text(&gui), "one two");
    // Home, then Delete.
    send(&mut gui, tap(Key::Home));
    send(&mut gui, tap(Key::Delete));
    assert_eq!(field.text(&gui), "ne two");
    // Shift+Right selects, and typing replaces the selection.
    send(&mut gui, key(Modifiers::SHIFT, Key::ArrowRight));
    send(&mut gui, key(Modifiers::SHIFT, Key::ArrowRight));
    type_chars(&mut gui, "X");
    assert_eq!(field.text(&gui), "X two");
    // End, then Left: the caret is before the last character.
    send(&mut gui, tap(Key::End));
    send(&mut gui, tap(Key::ArrowLeft));
    type_chars(&mut gui, "-");
    assert_eq!(field.text(&gui), "X tw-o");
}

#[test]
fn single_line_fields_have_no_line_breaks() {
    let mut gui = test_gui();
    let submitted = Rc::new(RefCell::new(None));
    let builder = {
        let submitted = submitted.clone();
        TextField::builder("Search")
            .text("a\nb")
            .on_submit(move |_, text| *submitted.borrow_mut() = Some(text))
    };
    let (field, _) = field_gui(&mut gui, builder);
    assert_eq!(field.text(&gui), "a b");
    let (_, unhandled) = send(&mut gui, tap(Key::Enter));
    assert_eq!(unhandled, None);
    assert_eq!(submitted.borrow().as_deref(), Some("a b"));
    assert_eq!(field.text(&gui), "a b");
}

#[test]
fn enter_submits_a_multi_line_field_that_can_be() {
    let mut gui = test_gui();
    let submitted = Rc::new(RefCell::new(Vec::new()));
    let builder = {
        let submitted = submitted.clone();
        TextField::builder("Message")
            .multi_line(2)
            .on_submit(move |mut context, text| {
                submitted.borrow_mut().push(text);
                let field = context.widget();
                field.set_text(context.gui(), "");
            })
    };
    let (field, _) = field_gui(&mut gui, builder);
    type_chars(&mut gui, "a");
    send(&mut gui, key(Modifiers::SHIFT, Key::Enter));
    type_chars(&mut gui, "b");
    assert_eq!(field.text(&gui), "a\nb");
    assert!(submitted.borrow().is_empty());
    // Enter is the input method's while it is composing.
    let preedit = |text: &str| InputEvent::Preedit {
        text: text.into(),
        cursor: None,
    };
    send(&mut gui, preedit("c"));
    let (_, unhandled) = send(&mut gui, tap(Key::Enter));
    assert_eq!(unhandled, None);
    assert!(submitted.borrow().is_empty());
    assert_eq!(field.text(&gui), "a\nb");
    send(&mut gui, preedit(""));
    let (_, unhandled) = send(&mut gui, tap(Key::Enter));
    assert_eq!(unhandled, None);
    assert_eq!(*submitted.borrow(), ["a\nb"]);
    assert_eq!(field.text(&gui), "");
}

#[test]
fn multi_line_fields_grow_with_their_text() {
    let mut gui = test_gui();
    let (field, _) = field_gui(&mut gui, TextField::builder("Notes").multi_line(2));
    let height = |gui: &Gui| gui.area(field).unwrap().content_rect.height();
    let two_rows = height(&gui);
    type_chars(&mut gui, "a");
    for _ in 0..3 {
        send(&mut gui, tap(Key::Enter));
        type_chars(&mut gui, "b");
    }
    assert_eq!(field.text(&gui), "a\nb\nb\nb");
    gui.layout();
    assert!(height(&gui) > two_rows);
    // Up moves to the line above.
    send(&mut gui, tap(Key::ArrowUp));
    type_chars(&mut gui, "c");
    assert_eq!(field.text(&gui), "a\nb\nbc\nb");
}

#[test]
fn clipboard() {
    let mut gui = test_gui();
    let (field, changes) = field_gui(&mut gui, TextField::builder("Name").text("copy me"));
    send(&mut gui, key(Modifiers::COMMAND, Key::A));
    send(&mut gui, key(Modifiers::COMMAND, Key::C));
    assert_eq!(gui.clipboard().text().as_deref(), Some("copy me"));
    send(&mut gui, key(Modifiers::COMMAND, Key::X));
    assert_eq!(field.text(&gui), "");
    send(&mut gui, key(Modifiers::COMMAND, Key::V));
    send(&mut gui, key(Modifiers::COMMAND, Key::V));
    assert_eq!(field.text(&gui), "copy mecopy me");
    assert_eq!(changes.borrow().last().map(String::as_str), Some("copy mecopy me"));
}

#[test]
fn primary_selection() {
    let mut gui = test_gui();
    let (field, _) = field_gui(&mut gui, TextField::builder("Name").text("one two"));
    // Selecting with the keyboard makes the selection primary, and so does a drag, once it ends.
    send(&mut gui, key(Modifiers::COMMAND, Key::A));
    assert_eq!(gui.clipboard().primary_text().as_deref(), Some("one two"));
    let rect = gui.area(field).unwrap().content_rect;
    send(&mut gui, motion(rect.min_x(), rect.center().y));
    send(&mut gui, press());
    send(&mut gui, motion(rect.min_x() + 20, rect.center().y));
    assert_eq!(gui.clipboard().primary_text().as_deref(), Some("one two"));
    send(&mut gui, release());
    let primary = gui.clipboard().primary_text().unwrap();
    assert!(!primary.is_empty() && "one two".starts_with(&primary) && primary != "one two");
    // A middle click pastes it where it is clicked, without touching the clipboard.
    gui.clipboard().set_primary_text("X");
    send(&mut gui, motion(rect.min_x(), rect.center().y));
    send(&mut gui, middle(true));
    send(&mut gui, middle(false));
    assert_eq!(field.text(&gui), "Xone two");
    assert_eq!(gui.clipboard().text(), None);
    // A password never becomes the primary selection.
    let mut gui = test_gui();
    password_gui(&mut gui, "secret");
    send(&mut gui, key(Modifiers::COMMAND, Key::A));
    assert_eq!(gui.clipboard().primary_text(), None);
}

fn middle(pressed: bool) -> Event {
    InputEvent::MouseButton(Mouse {
        button: PointerButton::Middle,
        pressed,
    })
}

#[test]
fn undo_and_redo_by_words() {
    let mut gui = test_gui();
    let (field, changes) = field_gui(&mut gui, TextField::builder("Name"));
    type_chars(&mut gui, "hello world");
    send(&mut gui, key(Modifiers::COMMAND, Key::Z));
    assert_eq!(field.text(&gui), "hello");
    send(&mut gui, key(Modifiers::COMMAND, Key::Z));
    assert_eq!(field.text(&gui), "");
    send(&mut gui, key(Modifiers::COMMAND.with(Modifiers::SHIFT), Key::Z));
    assert_eq!(field.text(&gui), "hello");
    assert_eq!(changes.borrow().last().map(String::as_str), Some("hello"));
    // A new edit drops what could be redone.
    type_chars(&mut gui, "!");
    send(&mut gui, key(Modifiers::COMMAND, Key::Y));
    assert_eq!(field.text(&gui), "hello!");
}

#[test]
fn preedit_is_shown_but_not_part_of_the_text() {
    let mut gui = test_gui();
    let (field, changes) = field_gui(&mut gui, TextField::builder("Name").text("a"));
    let preedit = |text: &str| InputEvent::Preedit {
        text: text.to_string(),
        cursor: Some((text.len(), text.len())),
    };
    send(&mut gui, preedit("ni"));
    send(&mut gui, preedit("nih"));
    assert_eq!(field.text(&gui), "a");
    // While composing, keys belong to the input method.
    send(&mut gui, tap(Key::Backspace));
    assert_eq!(field.text(&gui), "a");
    // The input method commits the composed text.
    send(&mut gui, preedit(""));
    send(&mut gui, typed("你"));
    assert_eq!(field.text(&gui), "a你");
    assert_eq!(*changes.borrow(), ["a你"]);
}

/// What a field shows, which for a password field is its mask: the value assistive technology reads.
fn shown(gui: &Gui, field: impl Into<NodeId>) -> String {
    let update = gui.accessibility_tree();
    let id = crate::accessibility::access_id(field.into());
    let node = &update.nodes.iter().find(|(node, _)| *node == id).unwrap().1;
    node.value().unwrap_or_default().to_string()
}

#[test]
fn password_fields_mask_their_text() {
    let mut gui = test_gui();
    let field = password_gui(&mut gui, "pässwörd");
    assert_eq!(shown(&gui, field), "••••••••");
    // Editing in the middle changes the right characters, including ones longer than a byte.
    for _ in 0..3 {
        send(&mut gui, tap(Key::ArrowLeft));
    }
    send(&mut gui, tap(Key::Backspace));
    type_chars(&mut gui, "W");
    assert_eq!(*field.text(&gui), "pässWörd");
    send(&mut gui, key(Modifiers::SHIFT, Key::Home));
    type_chars(&mut gui, "ñ");
    // Shift+Home selected from after the W.
    assert_eq!(*field.text(&gui), "ñörd");
    assert_eq!(shown(&gui, field), "••••");
    send(&mut gui, key(Modifiers::COMMAND, Key::Z));
    assert_eq!(*field.text(&gui), "pässWörd");
    // The mask is one word, so deleting a word deletes everything before the caret.
    send(&mut gui, key(Modifiers::COMMAND, Key::End));
    send(&mut gui, key(Modifiers::WORD, Key::Backspace));
    assert_eq!(*field.text(&gui), "");
}

#[test]
fn password_fields_cant_be_copied() {
    let mut gui = test_gui();
    let field = password_gui(&mut gui, "secret");
    send(&mut gui, key(Modifiers::COMMAND, Key::A));
    send(&mut gui, key(Modifiers::COMMAND, Key::C));
    send(&mut gui, key(Modifiers::COMMAND, Key::X));
    assert_eq!(gui.clipboard().text(), None);
    assert_eq!(*field.text(&gui), "secret");
    // Pasting still works, replacing the selection.
    gui.clipboard().set_text("pasted");
    send(&mut gui, key(Modifiers::COMMAND, Key::V));
    assert_eq!(*field.text(&gui), "pasted");
}

#[test]
fn password_fields_mask_preedits() {
    let mut gui = test_gui();
    let field = password_gui(&mut gui, "a");
    send(
        &mut gui,
        InputEvent::Preedit {
            text: "ni".to_string(),
            cursor: Some((2, 2)),
        },
    );
    // The text being composed is masked too, and isn't part of the text until it is committed.
    let runs = gui.accessibility_tree();
    let run = runs
        .nodes
        .iter()
        .find(|(_, node)| node.role() == crate::accessibility::accesskit::Role::TextRun);
    assert_eq!(run.unwrap().1.value(), Some("•••"));
    assert_eq!(*field.text(&gui), "a");
    send(
        &mut gui,
        InputEvent::Preedit {
            text: String::new(),
            cursor: None,
        },
    );
    send(&mut gui, typed("你"));
    assert_eq!(*field.text(&gui), "a你");
}

#[test]
fn clicking_places_the_caret() {
    let mut gui = test_gui();
    let (field, _) = field_gui(&mut gui, TextField::builder("Name").text("abc"));
    let rect = gui.area(field).unwrap().content_rect;
    // Click at the left edge, then type: the text goes first.
    send(&mut gui, motion(rect.min_x(), rect.center().y));
    send(&mut gui, press());
    send(&mut gui, release());
    type_chars(&mut gui, "X");
    assert_eq!(field.text(&gui), "Xabc");
    // A double click selects the word.
    send(&mut gui, motion(rect.min_x() + 8, rect.center().y));
    send(&mut gui, press());
    send(&mut gui, release());
    send(&mut gui, press());
    send(&mut gui, release());
    type_chars(&mut gui, "Y");
    assert_eq!(field.text(&gui), "Y");
    assert_eq!(gui.cursor(), CursorIcon::Text);
}

#[test]
fn the_app_selects_part_of_the_text() {
    let mut gui = test_gui();
    let (field, changes) = field_gui(&mut gui, TextField::builder("Name").text("né à"));
    field.set_selection(&mut gui, 0..3);
    assert!(changes.borrow().is_empty());
    type_chars(&mut gui, "x");
    assert_eq!(field.text(&gui), "x à");
}

#[test]
fn the_app_reads_what_is_selected() {
    let mut gui = test_gui();
    let (field, _) = field_gui(&mut gui, TextField::builder("Name").text("né à"));
    // The caret, which is at the end at first, and then where the user moves it.
    assert_eq!(field.selection(&gui), Some(6..6));
    send(&mut gui, tap(Key::Home));
    assert_eq!(field.selection(&gui), Some(0..0));
    // Whichever end the caret is at.
    send(&mut gui, key(Modifiers::SHIFT, Key::ArrowRight));
    send(&mut gui, key(Modifiers::SHIFT, Key::ArrowRight));
    assert_eq!(field.selection(&gui), Some(0..3));
    send(&mut gui, tap(Key::End));
    send(&mut gui, key(Modifiers::SHIFT, Key::ArrowLeft));
    assert_eq!(field.selection(&gui), Some(4..6));
    // Text being composed replaces the selection, and isn't in the text yet.
    send(
        &mut gui,
        InputEvent::Preedit {
            text: "xyz".to_string(),
            cursor: Some((3, 3)),
        },
    );
    assert_eq!(field.text(&gui), "né ");
    assert_eq!(field.selection(&gui), Some(4..4));
    gui.delete(field);
    assert_eq!(field.selection(&gui), None);
}

#[test]
#[should_panic(expected = "0..2 isn't a range of the field's text")]
fn selecting_part_of_a_character_panics() {
    let mut gui = test_gui();
    TextField::builder("Name")
        .text("né")
        .selection(0..2)
        .build(&mut gui, |_, _| {});
}

#[test]
fn typing_doesnt_trigger_plain_shortcuts() {
    let mut gui = test_gui();
    let clicks = Rc::new(Cell::new(0));
    let make = |gui: &mut Gui, name: &str, shortcut: Shortcut| {
        let clicks = clicks.clone();
        Command::builder(name)
            .shortcut(shortcut)
            .build(gui, move |_| clicks.set(clicks.get() + 1))
    };
    make(&mut gui, "Plain", Shortcut::key(Key::S));
    make(&mut gui, "With Ctrl", Shortcut::new(Modifiers::COMMAND, Key::D));
    let (field, _) = field_gui(&mut gui, TextField::builder("Name"));
    send(&mut gui, tap(Key::S));
    assert_eq!(clicks.get(), 0, "typing S doesn't run the command");
    send(&mut gui, key(Modifiers::COMMAND, Key::D));
    assert_eq!(clicks.get(), 1, "shortcuts with Ctrl still work");
    // Without the focus in a text field, the plain shortcut works.
    gui.clear_focus();
    send(&mut gui, tap(Key::S));
    assert_eq!(clicks.get(), 2);
    assert_eq!(field.text(&gui), "");
}

#[test]
fn text_input_follows_the_focus() {
    let mut gui = test_gui();
    let (field, _) = field_gui(&mut gui, TextField::builder("Name"));
    let input = gui.text_input().unwrap();
    assert!(gui.area(field).unwrap().background_rect.contains(input.area.origin));
    assert_eq!(input.purpose, InputPurpose::Normal);
    gui.clear_focus();
    assert_eq!(gui.text_input(), None);
    // Input methods are told when a password is typed.
    let password = password_gui(&mut gui, "");
    assert_eq!(gui.focused(), Some(password.into()));
    assert_eq!(gui.text_input().unwrap().purpose, InputPurpose::Password);
}

#[test]
fn scroll_areas_follow_the_caret_and_the_focus() {
    let mut gui = test_gui();
    let field = TextField::builder("Notes").multi_line(1).build(&mut gui, |_, _| {});
    let below = Button::builder("Below").build(&mut gui, |_| {});
    let filler = gui.create_node(Style {
        min_size: Size::new(10, 300),
        ..Default::default()
    });
    let size = Size::new(300, 100);
    let container = ScrollArea::builder()
        .modify_style(|style| {
            style.min_size = size;
            style.max_size = size.into();
        })
        .child(field)
        .child(filler)
        .child(below)
        .vertical_scroll()
        .build(&mut gui);
    gui.set_root(container);
    gui.layout();
    let area = container;

    // Tab to the button below the visible part (after the scroll area itself and the field): the scroll area follows
    // the focus.
    for _ in 0..3 {
        send(&mut gui, tap(Key::Tab));
    }
    assert_eq!(gui.focused(), Some(below.into()));
    gui.layout();
    assert_eq!(area.scroll(&gui, Axis::Vertical), 1.0);
    // Back in the field at the top, the scroll area follows the focus back.
    send(&mut gui, key(Modifiers::SHIFT, Key::Tab));
    gui.layout();
    assert_eq!(area.scroll(&gui, Axis::Vertical), 0.0);
    // Typing new lines moves the caret down past the visible part, and the scroll area follows it.
    for _ in 0..6 {
        send(&mut gui, tap(Key::Enter));
    }
    gui.layout();
    let caret_followed = area.scroll(&gui, Axis::Vertical);
    assert!(caret_followed > 0.0);
    send(&mut gui, key(Modifiers::COMMAND, Key::Home));
    gui.layout();
    assert!(area.scroll(&gui, Axis::Vertical) < caret_followed);
}

#[test]
fn accessibility() {
    use crate::accessibility::{
        access_id,
        accesskit::{Action, ActionData, ActionRequest, Role, TreeId},
    };
    let mut gui = test_gui();
    let (field, changes) = field_gui(&mut gui, TextField::builder("Name").text("abc"));
    let update = gui.accessibility_tree();
    let node = &update
        .nodes
        .iter()
        .find(|(id, _)| *id == access_id(field.into()))
        .unwrap()
        .1;
    assert_eq!(
        (node.role(), node.label(), node.value()),
        (Role::TextInput, Some("Name"), Some("abc"))
    );
    let request = ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node: access_id(field.into()),
        data: Some(ActionData::Value("xyz".into())),
    };
    let executor = gui.handle_accessibility_action(&request);
    executor.execute(&mut gui, &mut ());
    assert_eq!(field.text(&gui), "xyz");
    assert_eq!(changes.borrow().last().map(String::as_str), Some("xyz"));
    // A password field is a password input, whose value is only mask characters.
    let password = TextField::password_builder("Password")
        .text("abc")
        .build(&mut gui, |_, _| {});
    gui.set_root(password);
    gui.layout();
    let update = gui.accessibility_tree();
    let node = &update
        .nodes
        .iter()
        .find(|(id, _)| *id == access_id(password.into()))
        .unwrap()
        .1;
    assert_eq!((node.role(), node.value()), (Role::PasswordInput, Some("•••")));
}

#[test]
fn selection_highlights_only_selected_lines() {
    let mut gui = test_gui();
    let (field, _) = field_gui(
        &mut gui,
        TextField::builder("Notes").multi_line(3).text("one\ntwo\nthree"),
    );
    // Select the middle line.
    send(&mut gui, key(Modifiers::COMMAND, Key::Home));
    send(&mut gui, tap(Key::ArrowDown));
    send(&mut gui, key(Modifiers::SHIFT, Key::End));
    let area = gui.area(field).unwrap().clone();
    let widget = gui.get_widget(field).unwrap();
    let highlights = widget.highlights(area.content_rect, true);
    let line_height = widget.line_height();
    assert_eq!(highlights.len(), 1, "{highlights:?}");
    let (rect, underline) = highlights[0];
    assert!(!underline);
    // It is on the second line.
    let line = ((rect.min_y() - area.content_rect.min_y()) as f32 / line_height).round();
    assert_eq!(line, 1.0);
}

mod text_runs {
    use super::*;
    use crate::accessibility::{
        AccessibilityContext, access_id,
        accesskit::{
            Action, ActionData, ActionRequest, Node, NodeId as AccessId, Role, TextPosition, TextSelection, TreeId,
        },
    };

    /// The field's node and its text runs.
    fn field_nodes(gui: &Gui, field: WidgetId<TextField>) -> (Node, Vec<(AccessId, Node)>) {
        let update = gui.accessibility_tree();
        let find = |id: AccessId| {
            update
                .nodes
                .iter()
                .find(|(node_id, _)| *node_id == id)
                .unwrap()
                .1
                .clone()
        };
        let node = find(access_id(field.into()));
        let runs = node.children().iter().map(|id| (*id, find(*id))).collect();
        (node, runs)
    }

    fn values(runs: &[(AccessId, Node)]) -> Vec<String> {
        runs.iter().map(|(_, run)| run.value().unwrap().to_string()).collect()
    }

    #[test]
    fn single_line() {
        let mut gui = test_gui();
        let (field, _) = field_gui(&mut gui, TextField::builder("Name").text("ab c"));
        let (node, runs) = field_nodes(&gui, field);
        assert_eq!(values(&runs), ["ab c"]);
        let run = &runs[0].1;
        assert_eq!(run.role(), Role::TextRun);
        assert_eq!(run.character_lengths(), [1, 1, 1, 1]);
        assert_eq!(run.word_starts(), [3]);
        assert_eq!(run.character_positions().unwrap().len(), 4);
        // The caret is at the end.
        let selection = node.text_selection().unwrap();
        assert_eq!(
            selection.focus,
            TextPosition {
                node: runs[0].0,
                character_index: 4
            }
        );
        assert_eq!(selection.anchor, selection.focus);
        // Run ids never collide with widget ids.
        assert_eq!(AccessibilityContext::child_index(runs[0].0), Some(0));
        assert_eq!(AccessibilityContext::child_index(access_id(field.into())), None);
    }

    #[test]
    fn lines_and_selection() {
        let mut gui = test_gui();
        let (field, _) = field_gui(&mut gui, TextField::builder("Notes").multi_line(2).text("one\ntwo"));
        // Select from the end of the first line back to its second character.
        send(&mut gui, key(Modifiers::COMMAND, Key::Home));
        send(&mut gui, tap(Key::End));
        send(&mut gui, key(Modifiers::SHIFT, Key::ArrowLeft));
        send(&mut gui, key(Modifiers::SHIFT, Key::ArrowLeft));
        let (node, runs) = field_nodes(&gui, field);
        // The newline ends the first run, as one character.
        assert_eq!(values(&runs), ["one\n", "two"]);
        assert_eq!(runs[0].1.character_lengths(), [1, 1, 1, 1]);
        let selection = node.text_selection().unwrap();
        assert_eq!(
            selection.anchor,
            TextPosition {
                node: runs[0].0,
                character_index: 3
            }
        );
        assert_eq!(
            selection.focus,
            TextPosition {
                node: runs[0].0,
                character_index: 1
            }
        );
    }

    #[test]
    fn wrapped_lines_are_separate_runs() {
        let mut gui = test_gui();
        let text = "a fairly long line of text that wraps in a narrow field";
        let (field, _) = field_gui(
            &mut gui,
            TextField::builder("Notes")
                .multi_line(1)
                .modify_style(|style| style.max_size.width = Limit::Max(120))
                .text(text),
        );
        gui.layout();
        let (_, runs) = field_nodes(&gui, field);
        assert!(runs.len() > 1);
        assert_eq!(values(&runs).concat(), text);
    }

    #[test]
    fn screen_readers_can_select() {
        let mut gui = test_gui();
        let (field, _) = field_gui(&mut gui, TextField::builder("Name").text("hello"));
        let (_, runs) = field_nodes(&gui, field);
        let at = |character_index| TextPosition {
            node: runs[0].0,
            character_index,
        };
        let request = ActionRequest {
            action: Action::SetTextSelection,
            target_tree: TreeId::ROOT,
            target_node: access_id(field.into()),
            data: Some(ActionData::SetTextSelection(TextSelection {
                anchor: at(1),
                focus: at(4),
            })),
        };
        let executor = gui.handle_accessibility_action(&request);
        executor.execute(&mut gui, &mut ());
        type_chars(&mut gui, "X");
        assert_eq!(field.text(&gui), "hXo");
    }
}
