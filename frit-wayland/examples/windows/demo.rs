//! The example's app, on platforms with Wayland.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use frit::*;
use frit_wayland::{App, AppContext, MessageSender, WindowId, WindowOptions};

/// The files each window lists at first: this crate's folders and its own source files, so that dragging them out of
/// the list drags real files.
fn starting_files() -> Vec<PathBuf> {
    let list = |folder: &Path| {
        let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
            .map(|entries| entries.filter_map(|entry| Some(entry.ok()?.path())).collect())
            .unwrap_or_default();
        files.sort();
        files
    };
    let package = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = list(package);
    files.retain(|path| path.is_dir());
    files.extend(list(&package.join("src")));
    files
}

/// The name a file is listed by.
fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// The icon a file is listed with if the icon theme has none for it: a plain page, in color.
const FILE_SVG: &[u8] = br##"<svg width="16" height="16" xmlns="http://www.w3.org/2000/svg">
  <path d="M3.5,1.5 H10 L12.5,4 V14.5 H3.5 Z" fill="#fafafa" stroke="#888"/>
</svg>"##;

/// The icon theme's names for the icon of a file like `path`, as a file browser would give them from its mime type: the
/// type's own icon, then its generic one.
fn icon_names(path: &Path) -> &'static [&'static str] {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("rs") => &["text-rust", "text-x-generic"],
        Some("md") => &["text-markdown", "text-x-generic"],
        Some("png") => &["image-png", "image-x-generic"],
        Some("jpg" | "jpeg") => &["image-jpeg", "image-x-generic"],
        Some("toml" | "txt") => &["text-x-generic"],
        _ if path.is_dir() => &["folder"],
        _ => &["application-octet-stream", "unknown"],
    }
}

/// A window's list of files.
type FileList = WidgetId<ListView<PathBuf, MultipleSelection>>;

/// What the windows' handlers ask the app to do.
enum Message {
    SetTitle(String),
    SetMaximized(bool),
    SetFullscreen(bool),
    NewWindow,
}

#[derive(Default)]
struct Demo {
    sender: Option<MessageSender<Message>>,
    main: Option<WindowId>,
    /// Each window's list of files. Handles hold a `Gui`'s node, so they stay in the app, and messages, which must be
    /// `Send`, name windows instead.
    files: HashMap<WindowId, FileList>,
    opened: u32,
}

impl Demo {
    /// Sends the app `message`, from a handler.
    fn send(&self, message: Message) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(message);
        }
    }
    /// Opens a window with [`Demo::main_window`] and keeps its list of files.
    fn open_main_window(&mut self, context: &mut AppContext<Self>, title: &str) -> Option<WindowId> {
        let options = WindowOptions::new(title).app_id("org.frit.Windows");
        let mut files = None;
        let window = context.open_window(&options, |gui| {
            let (root, list) = Demo::main_window(gui);
            files = Some(list);
            root
        })?;
        self.files.extend(files.map(|files| (window, files)));
        Some(window)
    }
    fn main_window(gui: &mut Gui) -> (NodeId, FileList) {
        const FONTS: [&str; 24] = [
            "Andika",
            "Cantarell",
            "Carlito",
            "Comfortaa",
            "Courier Prime",
            "DejaVu Sans",
            "Fira Sans",
            "Gelasio",
            "Inter",
            "Jost",
            "Lato",
            "Liberation Sans",
            "Merriweather",
            "Noto Sans",
            "Nunito",
            "Open Sans",
            "Oxygen",
            "Poppins",
            "Raleway",
            "Roboto",
            "Source Sans",
            "Ubuntu",
            "Work Sans",
            "Zilla Slab",
        ];
        let font = DropdownButton::builder("Font", FONTS.iter().map(|font| (*font, *font))).build(gui, |_, _| {});
        let title = TextField::builder("Window title")
            .text("Windows")
            .build(gui, |mut context, title| {
                context.app::<Demo>().send(Message::SetTitle(title))
            });
        let form = Form::builder().row(font).row(title).build(gui);
        let maximized = Button::checkbox_builder("Maximized").build(gui, |mut context, on| {
            context.app::<Demo>().send(Message::SetMaximized(on));
        });
        let fullscreen = Button::checkbox_builder("Fullscreen").build(gui, |mut context, on| {
            context.app::<Demo>().send(Message::SetFullscreen(on));
        });
        // Each file is listed with its icon from the desktop's icon theme, in color.
        let file_icon = Image::from_svg(FILE_SVG).unwrap();
        let files = ListView::multiple_builder("Files", move |gui, path: &PathBuf| {
            let icon = Picture::decorative_builder(file_icon.clone())
                .named(icon_names(path))
                .size(Size::new(4, 4))
                .build(gui);
            let name = Label::builder(&file_name(path)).build(gui);
            Gui::row()
                .cross_align(Align::Center)
                .gap(MetricRole::SPACING_RELATED)
                .child(icon)
                .child(name)
                .build(gui)
        })
        .items(starting_files())
        .min_height(50)
        .align_self(Align::Stretch)
        .grow()
        .build(gui, |_, _| {});
        // Deleting acts on the selected files, so it is a selection action, shown above the list and enabled while
        // something is selected. It is destructive, so its command has the delete role, and its button is red.
        let delete = Command::builder("Delete")
            .icon(IconRole::EDIT_DELETE)
            .role(CommandRole::DELETE)
            .shortcut(Shortcut::new(Modifiers::NONE, Key::Delete))
            .build(gui, move |mut context| Demo::confirm_delete(context.gui(), files));
        // Copy puts the selected files on the clipboard, for a file manager or another window to paste. Dragging them
        // out of the list does the same with the pointer, and Copy is its keyboard alternative. Cut says that they are
        // to be moved, and they stay where they are until they are pasted.
        let copy = Command::builder("Copy")
            .icon(IconRole::EDIT_COPY)
            .shortcut(Shortcut::new(Modifiers::COMMAND, Key::C))
            .build(gui, move |mut context| {
                let gui = context.gui();
                let paths = Demo::selected_files(gui, files);
                gui.clipboard().set_files(ClipboardFiles::copied(paths));
            });
        let cut = Command::builder("Cut")
            .icon(IconRole::EDIT_CUT)
            .shortcut(Shortcut::new(Modifiers::COMMAND, Key::X))
            .build(gui, move |mut context| {
                let gui = context.gui();
                let paths = Demo::selected_files(gui, files);
                gui.clipboard().set_files(ClipboardFiles::cut(paths));
            });
        // Renaming needs a name, so its command asks for one in a small form, below its button or the current file. (It
        // only renames the file in the list.)
        let rename = Command::builder("Rename")
            .shortcut(Shortcut::new(Modifiers::NONE, Key::F2))
            .build_form(
                gui,
                move |mut context| {
                    let gui = context.gui();
                    let selected = files.selected_indices(gui);
                    let name = selected.first().and_then(|index| files.item(gui, *index));
                    let name = name.map(|path| file_name(&path)).unwrap_or_default();
                    // Typing replaces the name, but not the extension.
                    let stem = Path::new(&name).file_stem().map_or(0, |stem| stem.len());
                    let field = TextField::builder("Name")
                        .text(&name)
                        .selection(0..stem)
                        .build(gui, |_, _| {});
                    (field, field)
                },
                move |mut context, field| {
                    let gui = context.gui();
                    let name = field.text(gui).to_string();
                    Demo::rename(gui, files, &name)
                },
            );
        files.set_selection_actions(gui, [rename, cut, copy, delete]);
        // A list has no context menu of its own, since it would repeat the action bar beside it, but an app
        // can give it one. This one shows that context menus extend past the window: right-click a file near the
        // window's edge, or press the Menu key or Shift+F10. The secondary button selects the file first.
        gui.set_context_menu(files, [rename, cut, copy, delete]);
        files.set_drag(gui, copy, |paths| {
            let files = ClipboardFiles::copied(paths.iter().map(|path| path.to_path_buf()));
            let text = files.to_text();
            DragData::new().with_files(files.into_paths()).with_text(text)
        });
        // Opening a window acts on the app, so it is a command in the app action bar, which the title bar shows. It
        // has no icon, so its button shows its name.
        let new_window = Command::builder("New Window")
            .shortcut(Shortcut::new(Modifiers::COMMAND, Key::N))
            .build(gui, |mut context| context.app::<Demo>().send(Message::NewWindow));
        gui.set_app_actions([new_window]);
        // Adding files acts on the list, so it is one of the list's own actions, after those on the selected files. It
        // asks for the files in the desktop's file dialog.
        let add_files = Command::builder("Add Files")
            .icon(IconRole::LIST_ADD)
            .shortcut(Shortcut::new(Modifiers::COMMAND, Key::O))
            .build(gui, move |mut context| {
                FileDialog::open_builder("Add Files")
                    .multiple()
                    .show(context.gui(), move |mut context, paths| {
                        Demo::add_files(context.gui(), files, paths)
                    });
            });
        // Paste adds the files on the clipboard, and is enabled while there are some. (It only lists them: an app would
        // copy them here, or move them if `files.is_cut()`.) Dropping files on the list does the same.
        let paste = Command::builder("Paste")
            .icon(IconRole::EDIT_PASTE)
            .shortcut(Shortcut::new(Modifiers::COMMAND, Key::V))
            .build_file_paste(gui, move |mut context, pasted| {
                println!(
                    "pasted {} files:\n{}",
                    if pasted.is_cut() { "cut" } else { "copied" },
                    pasted.to_text()
                );
                Demo::add_files(context.gui(), files, pasted.into_paths());
            });
        files.set_drop_target(
            gui,
            Some(DropTarget::files(paste, move |mut context, paths| {
                Demo::add_files(context.gui(), files, paths)
            })),
        );
        // Files dropped on a folder go into it, not the list. (It only prints what an app would do: whether to move or
        // copy them is the app's choice.)
        files.set_item_drop_targets(gui, move |path| {
            let folder = path.clone();
            let target = DropTarget::files(paste, move |_, dropped| {
                println!("dropped on {}:", file_name(&folder));
                for path in dropped {
                    println!("{}", path.display());
                }
            });
            path.is_dir().then_some(target)
        });
        files.set_list_actions(gui, [add_files, paste]);
        // A list has a frame of its own. Stretched across the window, it extends to the window's edges, where its
        // frame merges with them, and the controls above it are padded from its frame.
        //
        // How the files are listed is a setting of the list, not an action, so it is in a popover above it. The
        // dropdown in it opens a popup from a popup.
        let tools = ActionBar::builder()
            .popover(PopoverButton::builder("View"), move |mut context| {
                let order = DropdownButton::builder("Sort by", [(false, "Name"), (true, "Type")])
                    .build(context.gui(), move |mut context, by_type| {
                        Demo::sort(context.gui(), files, by_type)
                    });
                Form::builder().row(order).build(context.gui())
            })
            .build(gui);
        let root = column(
            gui,
            &[
                form.into(),
                maximized.into(),
                fullscreen.into(),
                tools.into(),
                files.into(),
            ],
        );
        (root, files)
    }
    /// Lists `files` by name, or by extension and then name.
    fn sort(gui: &mut Gui, files: FileList, by_type: bool) {
        let mut paths: Vec<PathBuf> = (0..files.len(gui)).filter_map(|index| files.item(gui, index)).collect();
        paths.sort_by_key(|path| {
            (
                path.extension().filter(|_| by_type).map(ToOwned::to_owned),
                file_name(path),
            )
        });
        files.set_items(gui, paths);
    }
    /// Renames the file selected in `files`, or says why it can't.
    fn rename(gui: &mut Gui, files: FileList, name: &str) -> Result<(), String> {
        let &[index] = files.selected_indices(gui).as_slice() else {
            return Err("Select one file to rename.".to_string());
        };
        let Some(path) = files.item(gui, index) else {
            return Ok(());
        };
        if name.is_empty() || name.contains('/') {
            return Err("A name can't be empty or have a slash in it.".to_string());
        }
        let renamed = path.with_file_name(name);
        let taken =
            (0..files.len(gui)).any(|other| other != index && files.item(gui, other).as_ref() == Some(&renamed));
        if taken {
            return Err(format!("There is already a file named {name}."));
        }
        files.set_item(gui, index, renamed);
        Ok(())
    }
    /// The paths of the files selected in `files`.
    fn selected_files(gui: &Gui, files: FileList) -> Vec<PathBuf> {
        (files.selected_indices(gui).into_iter())
            .filter_map(|index| files.item(gui, index))
            .collect()
    }
    /// Adds `paths` to the end of `files`.
    fn add_files(gui: &mut Gui, files: FileList, paths: Vec<PathBuf>) {
        files.insert_items(gui, files.len(gui), paths);
    }
    /// Asks whether to remove the files selected in `files`, and removes them from the list if the user confirms.
    fn confirm_delete(gui: &mut Gui, files: FileList) {
        let names: Vec<String> = (Demo::selected_files(gui, files).iter())
            .map(|path| file_name(path))
            .collect();
        let builder = match &names[..] {
            [] => return,
            [name] => Dialog::confirmation_builder(&format!("Delete {name}?"), "This can't be undone.", "Delete"),
            // The dialog's window fits its content, so it grows when the details are shown and shrinks when they're
            // hidden.
            names => Dialog::confirmation_builder(
                &format!("Delete {} Files?", names.len()),
                "This can't be undone.",
                "Delete",
            )
            .details(&names.join("\n")),
        };
        // A destructive action: its button is red, and Enter doesn't press it.
        builder.destructive().show(gui, move |mut context, response| {
            // The dialog is modal, so the selection is still the one it asked about.
            if response == DialogResponse::Confirmed {
                let gui = context.gui();
                let selected = files.selected_indices(gui);
                files.remove_items(gui, selected);
            }
        });
    }
}

fn column(gui: &mut Gui, children: &[NodeId]) -> NodeId {
    Gui::column()
        .cross_align(Align::Start)
        .gap(MetricRole::SPACING_UNRELATED)
        .children(children.iter().copied())
        .build(gui)
}

impl App for Demo {
    type Message = Message;

    fn start(&mut self, context: &mut AppContext<Self>) {
        self.sender = Some(context.sender());
        self.main = self.open_main_window(context, "Windows");
    }
    fn message(&mut self, context: &mut AppContext<Self>, message: Message) {
        let Some(main) = self.main else {
            return;
        };
        match message {
            Message::SetTitle(title) => context.set_title(main, &title),
            Message::SetMaximized(on) => context.set_maximized(main, on),
            Message::SetFullscreen(on) => context.set_fullscreen(main, on),
            Message::NewWindow => {
                self.opened += 1;
                if self
                    .open_main_window(context, &format!("Window {}", self.opened))
                    .is_none()
                {
                    log::warn!("this backend has one window only");
                }
            }
        }
    }
    fn unhandled_key(&mut self, context: &mut AppContext<Self>, _: WindowId, key: KeyInput) {
        if key.is_first_press(Key::Escape) {
            context.exit();
        }
    }
    fn close_requested(&mut self, context: &mut AppContext<Self>, window: WindowId) {
        self.files.remove(&window);
        // Closing the main window closes the app, with the windows it opened.
        if Some(window) == self.main {
            context.exit();
        }
        context.close_window(window);
    }
}

pub fn main() {
    frit_wayland::run_app(Themes::built_in(), Demo::default());
}
