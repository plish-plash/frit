//! The clipboard: the text that text fields copy and paste, and the files that apps do.

use std::path::PathBuf;

/// Where text fields copy text to and paste it from, and apps files. Hosts provide the system clipboard; embedded apps
/// can keep the default [`MemoryClipboard`]. See [`Gui::set_clipboard`](crate::Gui::set_clipboard).
///
/// The clipboard holds one thing at a time, text or files, and setting either replaces what was there. The methods for
/// files have defaults for clipboards that hold only text.
pub trait Clipboard {
    /// The text on the clipboard, or `None` if it holds no text or can't be read. Files have text too, for pasting them
    /// into a text field: their paths.
    fn text(&mut self) -> Option<String>;
    /// Puts `text` on the clipboard. Failures are ignored.
    fn set_text(&mut self, text: &str);
    /// The files on the clipboard, or `None` if it holds no files or can't be read. Apps paste them with a command
    /// built with [`CommandBuilder::build_file_paste`](crate::CommandBuilder::build_file_paste) rather than asking for them.
    /// The default has none.
    fn files(&mut self) -> Option<ClipboardFiles> {
        None
    }
    /// Puts `files` on the clipboard, where a file manager, or another window or app, can paste them, along with their
    /// paths as text. Does nothing if there are no files in it. Failures are ignored. The default puts only the text
    /// there.
    fn set_files(&mut self, files: ClipboardFiles) {
        if !files.paths().is_empty() {
            self.set_text(&files.to_text());
        }
    }
    /// Whether there are files on the clipboard. The default reads them, so a clipboard that can tell without reading
    /// them from the app that put them there should.
    fn has_files(&mut self) -> bool {
        self.files().is_some()
    }
    /// Empties the clipboard, whichever app put there what it holds. The default puts an empty text on it.
    fn clear(&mut self) {
        self.set_text("");
    }
    /// The text of the primary selection: on Linux, what was last selected in any app, which a middle click pastes.
    /// `None` if it holds no text, or the host has no primary selection, as the default doesn't.
    fn primary_text(&mut self) -> Option<String> {
        None
    }
    /// Makes `text` the primary selection, as selecting it does. The default does nothing, for hosts without one.
    fn set_primary_text(&mut self, text: &str) {
        let _ = text;
    }
}

/// Files on the clipboard, and whether they were copied or cut: pasting copied files copies them, and pasting cut files
/// moves them. See [`Clipboard::set_files`] and [`CommandBuilder::build_file_paste`].
///
/// Cutting files does nothing to them until they are pasted.
///
/// [`CommandBuilder::build_file_paste`]: crate::CommandBuilder::build_file_paste
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardFiles {
    paths: Vec<PathBuf>,
    cut: bool,
}

impl ClipboardFiles {
    /// Files to paste copies of. Give absolute paths, since another app may paste them.
    pub fn copied(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        ClipboardFiles {
            paths: paths.into_iter().collect(),
            cut: false,
        }
    }
    /// Files that pasting moves. Give absolute paths, since another app may paste them.
    pub fn cut(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        ClipboardFiles {
            cut: true,
            ..Self::copied(paths)
        }
    }
    /// The files' paths, which may be folders'.
    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }
    /// The files' paths, taken out.
    pub fn into_paths(self) -> Vec<PathBuf> {
        self.paths
    }
    /// Whether the files were cut, so that pasting them moves them rather than copying them.
    pub fn is_cut(&self) -> bool {
        self.cut
    }
    /// What pasting the files as text gives: their paths, one to a line, with any part that isn't Unicode replaced. For
    /// implementations of [`Clipboard`].
    pub fn to_text(&self) -> String {
        let paths: Vec<_> = self.paths.iter().map(|path| path.to_string_lossy()).collect();
        paths.join("\n")
    }
}

/// A clipboard and primary selection that only the GUI itself can see, for tests and for hosts without a system
/// clipboard.
#[derive(Debug, Default)]
pub struct MemoryClipboard {
    text: Option<String>,
    files: Option<ClipboardFiles>,
    primary: Option<String>,
}

impl Clipboard for MemoryClipboard {
    fn text(&mut self) -> Option<String> {
        self.text
            .clone()
            .or_else(|| self.files.as_ref().map(ClipboardFiles::to_text))
    }
    fn set_text(&mut self, text: &str) {
        self.text = Some(text.to_string());
        self.files = None;
    }
    fn files(&mut self) -> Option<ClipboardFiles> {
        self.files.clone()
    }
    fn set_files(&mut self, files: ClipboardFiles) {
        if !files.paths().is_empty() {
            self.files = Some(files);
            self.text = None;
        }
    }
    fn clear(&mut self) {
        self.text = None;
        self.files = None;
    }
    fn primary_text(&mut self) -> Option<String> {
        self.primary.clone()
    }
    fn set_primary_text(&mut self, text: &str) {
        self.primary = Some(text.to_string());
    }
}
