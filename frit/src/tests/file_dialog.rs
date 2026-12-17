//! File dialogs: requested from the host, which answers with what the user chose; the window ignores input meanwhile.

use std::{cell::RefCell, path::PathBuf, rc::Rc};

use super::*;

#[test]
fn the_host_shows_file_dialogs_and_answers_them() {
    let mut gui = test_gui();
    gui.set_host_capabilities(HostCapabilities {
        file_dialogs: true,
        ..Default::default()
    });
    let chosen = Rc::new(RefCell::new(None));
    let id = {
        let chosen = chosen.clone();
        FileDialog::open_builder("Open Image")
            .filter("Images", &["*.png", "*.jpg"])
            .folder("/tmp")
            .show(&mut gui, move |_, path| *chosen.borrow_mut() = Some(path))
    };
    let [request] = &file_dialog_requests(&mut gui)[..] else {
        panic!("one request");
    };
    assert_eq!(request.id, id);
    assert_eq!(request.dialog.kind(), FileDialogKind::Open { multiple: false });
    assert_eq!(request.dialog.title(), "Open Image");
    assert_eq!(request.dialog.filters()[0].patterns, ["*.png", "*.jpg"]);
    assert_eq!(request.dialog.folder(), Some(std::path::Path::new("/tmp")));
    assert!(gui.is_file_dialog_shown());

    let path = PathBuf::from("/tmp/a.png");
    gui.respond_to_file_dialog(id, vec![path.clone(), "/tmp/b.png".into()])
        .execute(&mut gui, &mut ());
    // One file, the first.
    assert_eq!(chosen.take(), Some(Some(path)));
    assert!(!gui.is_file_dialog_shown());
    // Only once.
    gui.respond_to_file_dialog(id, Vec::new()).execute(&mut gui, &mut ());
    assert_eq!(chosen.take(), None);
}

#[test]
fn the_window_ignores_input_until_the_dialog_is_answered() {
    let mut gui = test_gui();
    gui.set_host_capabilities(HostCapabilities {
        file_dialogs: true,
        ..Default::default()
    });
    let clicks = Rc::new(RefCell::new(0));
    let button = {
        let clicks = clicks.clone();
        Button::builder("Save").build(&mut gui, move |_| *clicks.borrow_mut() += 1)
    };
    column_gui(&mut gui, &[button.into()]);
    let id = FileDialog::save_builder("Save Drawing")
        .file_name("Untitled.png")
        .show(&mut gui, |_, _| {});
    click(&mut gui, button);
    assert_eq!(
        send(&mut gui, tap(Key::Escape)),
        (false, None),
        "keys aren't the app's either"
    );
    assert_eq!(*clicks.borrow(), 0);

    gui.respond_to_file_dialog(id, Vec::new()).execute(&mut gui, &mut ());
    click(&mut gui, button);
    assert_eq!(*clicks.borrow(), 1);
}

#[test]
fn without_a_host_file_dialogs_are_cancelled() {
    let mut gui = test_gui();
    let chosen = Rc::new(RefCell::new(None));
    {
        let chosen = chosen.clone();
        FileDialog::open_builder("Open")
            .multiple()
            .show(&mut gui, move |_, paths| *chosen.borrow_mut() = Some(paths));
    }
    assert!(file_dialog_requests(&mut gui).is_empty());
    assert!(!gui.is_file_dialog_shown());
    EventExecutor::new().execute(&mut gui, &mut ());
    assert_eq!(chosen.take(), Some(Vec::new()));
}

#[test]
fn host_requests_keep_the_order_they_were_asked_in() {
    let mut gui = test_gui();
    gui.set_host_capabilities(HostCapabilities {
        file_dialogs: true,
        ..Default::default()
    });
    gui.request_window(WindowRequest::Minimize);
    FileDialog::open_builder("Open").show(&mut gui, |_, _| {});
    gui.request_window(WindowRequest::Close);
    let requests = gui.take_host_requests();
    assert!(matches!(
        requests[..],
        [
            HostRequest::Window(WindowRequest::Minimize),
            HostRequest::FileDialog(_),
            HostRequest::Window(WindowRequest::Close)
        ]
    ));
    assert!(gui.take_host_requests().is_empty());
}
