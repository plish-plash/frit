//! File dialogs: the system's dialog for choosing files to open, a folder, or where to save, which the host shows.

use std::{marker::PhantomData, path::PathBuf};

use crate::*;

new_key_type! {
    /// Identifies a [`FileDialog`] shown by a [`Gui`], until the host answers it.
    pub struct FileDialogId;
}

/// What a [`FileDialog`] asks the user to choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileDialogKind {
    /// Files to open: one, or several if `multiple`.
    Open {
        /// Whether the user can choose several files.
        multiple: bool,
    },
    /// A folder to open.
    Folder,
    /// Where to save a file: a new file's name in a folder, or a file to replace.
    Save,
}

/// A filter of a [`FileDialog`], which shows only the files that match one of its patterns, such as "Images" for
/// `*.png` and `*.jpg`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileFilter {
    /// What the files are, shown in the dialog.
    pub name: String,
    /// Glob patterns of file names, such as `*.png`. Only `*` followed by an extension is understood on every
    /// platform, so patterns are best kept to that.
    pub patterns: Vec<String>,
}

/// The system's file dialog: for choosing files to open, a folder, or where to save a file.
///
/// Frit doesn't draw file dialogs: the host shows the platform's own, so the user gets the dialog they know, with its
/// places, recent files and previews. `frit-wayland` uses the desktop's file chooser portal, and `frit-winit` the
/// dialog of each platform. Show one with [`FileDialog::open_builder`], [`FileDialog::folder_builder`] or
/// [`FileDialog::save_builder`], from an event handler or from app code. While it is shown, the window it belongs to
/// ignores input. The handler given to [`show`](FileDialogBuilder::show) runs once, with what the user chose, or with
/// nothing if they cancelled.
///
/// A host that shows no file dialogs, such as a game that embeds frit, needs to do nothing about them: they are then
/// cancelled at once (see [`HostCapabilities::file_dialogs`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDialog {
    kind: FileDialogKind,
    title: String,
    filters: Vec<FileFilter>,
    folder: Option<PathBuf>,
    file_name: Option<String>,
}

impl FileDialog {
    /// A builder for a dialog titled `title` (such as "Open Image") that asks for a file to open. Call
    /// [`multiple`](FileDialogBuilder::multiple) to let the user choose several.
    pub fn open_builder(title: &str) -> FileDialogBuilder<OpenFile> {
        FileDialogBuilder::new(FileDialogKind::Open { multiple: false }, title)
    }
    /// A builder for a dialog titled `title` that asks for a folder to open.
    pub fn folder_builder(title: &str) -> FileDialogBuilder<OpenFolder> {
        FileDialogBuilder::new(FileDialogKind::Folder, title)
    }
    /// A builder for a dialog titled `title` (such as "Save Drawing") that asks where to save a file. The platform's
    /// dialog asks before replacing a file, so the app doesn't.
    pub fn save_builder(title: &str) -> FileDialogBuilder<SaveFile> {
        FileDialogBuilder::new(FileDialogKind::Save, title)
    }
    /// What the dialog asks for.
    pub fn kind(&self) -> FileDialogKind {
        self.kind
    }
    /// The dialog's title, for its window.
    pub fn title(&self) -> &str {
        &self.title
    }
    /// The filters the user picks from, the first one picked at first. Empty if every file is shown.
    pub fn filters(&self) -> &[FileFilter] {
        &self.filters
    }
    /// The folder the dialog shows first, or `None` for the platform's choice (usually the last one used).
    pub fn folder(&self) -> Option<&std::path::Path> {
        self.folder.as_deref()
    }
    /// For a save dialog, the file name suggested, such as "Untitled.txt".
    pub fn file_name(&self) -> Option<&str> {
        self.file_name.as_deref()
    }
}

/// What a [`FileDialogBuilder`] asks for, which decides what its handler gets.
pub trait FileDialogMode: sealed::Sealed {
    /// What the handler gets: what the user chose, or what says they cancelled.
    type Response: 'static;
    /// The response for the paths the user chose, empty if they cancelled.
    #[doc(hidden)]
    fn response(paths: Vec<PathBuf>) -> Self::Response;
}

mod sealed {
    pub trait Sealed {}
    impl Sealed for super::OpenFile {}
    impl Sealed for super::OpenFiles {}
    impl Sealed for super::OpenFolder {}
    impl Sealed for super::SaveFile {}
}

/// A [`FileDialogBuilder`] for one file to open: the handler gets its path, or `None` if the user cancelled.
pub struct OpenFile;
/// A [`FileDialogBuilder`] for files to open: the handler gets their paths, empty if the user cancelled.
pub struct OpenFiles;
/// A [`FileDialogBuilder`] for a folder to open: the handler gets its path, or `None` if the user cancelled.
pub struct OpenFolder;
/// A [`FileDialogBuilder`] for where to save a file: the handler gets its path, or `None` if the user cancelled.
pub struct SaveFile;

impl FileDialogMode for OpenFile {
    type Response = Option<PathBuf>;
    fn response(paths: Vec<PathBuf>) -> Option<PathBuf> {
        paths.into_iter().next()
    }
}
impl FileDialogMode for OpenFiles {
    type Response = Vec<PathBuf>;
    fn response(paths: Vec<PathBuf>) -> Vec<PathBuf> {
        paths
    }
}
impl FileDialogMode for OpenFolder {
    type Response = Option<PathBuf>;
    fn response(paths: Vec<PathBuf>) -> Option<PathBuf> {
        paths.into_iter().next()
    }
}
impl FileDialogMode for SaveFile {
    type Response = Option<PathBuf>;
    fn response(paths: Vec<PathBuf>) -> Option<PathBuf> {
        paths.into_iter().next()
    }
}

/// Builds a [`FileDialog`] and shows it. Create one with [`FileDialog::open_builder`], [`FileDialog::folder_builder`]
/// or [`FileDialog::save_builder`].
#[must_use]
pub struct FileDialogBuilder<K> {
    dialog: FileDialog,
    kind: PhantomData<K>,
}

impl<K: FileDialogMode> FileDialogBuilder<K> {
    fn new(kind: FileDialogKind, title: &str) -> Self {
        FileDialogBuilder {
            dialog: FileDialog {
                kind,
                title: title.to_string(),
                filters: Vec::new(),
                folder: None,
                file_name: None,
            },
            kind: PhantomData,
        }
    }
    /// Shows the dialog first in `folder`, rather than where the platform chooses.
    pub fn folder(mut self, folder: impl Into<PathBuf>) -> Self {
        self.dialog.folder = Some(folder.into());
        self
    }
    /// The dialog, to show later or to compare.
    pub fn dialog(self) -> FileDialog {
        self.dialog
    }
    /// Shows the dialog for `gui`'s window, and calls `on_response` once, after the user chose or cancelled. Like any
    /// event handler, it gets the GUI and the app's state.
    pub fn show<F>(self, gui: &mut Gui, on_response: F) -> FileDialogId
    where
        F: Fn(EventContext, K::Response) + 'static,
    {
        let on_response = EventFn::new(move |context, paths| on_response(context, K::response(paths)));
        gui.show_file_dialog(self.dialog, on_response)
    }
}

impl<K: FileDialogMode> FileDialogBuilder<K>
where
    K: Filtered,
{
    /// Adds a filter named `name` that shows only the files that match one of `patterns`, such as `["*.png",
    /// "*.jpg"]`. The first filter added is picked at first. Without filters, every file is shown.
    pub fn filter(mut self, name: &str, patterns: &[&str]) -> Self {
        self.dialog.filters.push(FileFilter {
            name: name.to_string(),
            patterns: patterns.iter().map(|pattern| pattern.to_string()).collect(),
        });
        self
    }
}

/// The kinds of [`FileDialogBuilder`] that choose files, and so take filters.
pub trait Filtered: FileDialogMode {}
impl Filtered for OpenFile {}
impl Filtered for OpenFiles {}
impl Filtered for SaveFile {}

impl FileDialogBuilder<OpenFile> {
    /// Lets the user choose several files: the handler gets every path.
    pub fn multiple(self) -> FileDialogBuilder<OpenFiles> {
        let mut dialog = self.dialog;
        dialog.kind = FileDialogKind::Open { multiple: true };
        FileDialogBuilder {
            dialog,
            kind: PhantomData,
        }
    }
}

impl FileDialogBuilder<SaveFile> {
    /// Suggests `name` for the file, such as "Untitled.txt", which the user can change.
    pub fn file_name(mut self, name: &str) -> Self {
        self.dialog.file_name = Some(name.to_string());
        self
    }
}

/// A file dialog the host should show. The host takes these as [`HostRequest::FileDialog`]s.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FileDialogRequest {
    /// The dialog, to answer with [`Gui::respond_to_file_dialog`].
    pub id: FileDialogId,
    /// What to show.
    pub dialog: FileDialog,
}

impl Gui {
    /// Whether a file dialog is waiting for its answer. Until it is answered, the GUI ignores input.
    pub fn is_file_dialog_shown(&self) -> bool {
        !self.file_dialogs.is_empty()
    }
    /// Gives the file dialog `id` what the user chose: the paths, or none if they cancelled or the dialog couldn't be
    /// shown. Its handler is queued; run the returned [`EventExecutor`], as after [`handle_input`](Self::handle_input).
    /// Does nothing if the dialog was answered already.
    pub fn respond_to_file_dialog(&mut self, id: FileDialogId, paths: Vec<PathBuf>) -> EventExecutor {
        if let Some(on_response) = self.file_dialogs.remove(id) {
            self.deferred.queue(&on_response, paths);
        }
        let mut executor = EventExecutor::new();
        executor.take_events(&mut self.deferred);
        executor
    }
    /// Shows `dialog`, which answers `on_response`.
    fn show_file_dialog(&mut self, dialog: FileDialog, on_response: EventFn<Vec<PathBuf>>) -> FileDialogId {
        self.hide_tooltip();
        self.close_popovers();
        let id = self.file_dialogs.insert(on_response);
        if self.host.file_dialogs {
            self.request_host(HostRequest::FileDialog(FileDialogRequest { id, dialog }));
        } else {
            log::warn!("this host shows no file dialogs, so \"{}\" is cancelled", dialog.title);
            if let Some(on_response) = self.file_dialogs.remove(id) {
                self.deferred.queue(&on_response, Vec::new());
            }
        }
        id
    }
}
