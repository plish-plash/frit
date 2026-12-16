//! The system clipboard.

use std::path::PathBuf;

use silica_gui::ClipboardFiles;

/// The system clipboard, for [`Gui::set_clipboard`](silica_gui::Gui::set_clipboard). [`run`](crate::run) installs it.
///
/// It holds text, and files. The platform's clipboard is told only where the files are, not whether they were cut, so
/// only this clipboard knows that: files cut in the app are copied by a paste in another, and files cut in another app
/// are copied by a paste in this one. Other apps get their paths with links resolved on Linux and macOS, and may get no
/// text for them. `silica-wayland` has none of these limits.
///
/// On Linux under Wayland, it needs a compositor with the data control protocol (most have it); elsewhere it uses the
/// platform's clipboard. On Linux and the BSDs it has the primary selection too, under Wayland only if the compositor's
/// data control protocol does. If the clipboard can't be opened, reading it gives nothing and writing to it does
/// nothing.
pub struct SystemClipboard {
    system: Option<arboard::Clipboard>,
    /// The files last put on the clipboard, until something else is, and their paths as the platform may give them
    /// back, with links resolved.
    own_files: Option<(ClipboardFiles, Vec<PathBuf>)>,
}

impl SystemClipboard {
    /// Opens the system clipboard.
    pub fn new() -> Self {
        SystemClipboard {
            system: arboard::Clipboard::new()
                .inspect_err(|error| log::warn!("can't open the system clipboard: {error}"))
                .ok(),
            own_files: None,
        }
    }
}
impl Default for SystemClipboard {
    fn default() -> Self {
        Self::new()
    }
}
impl silica_gui::Clipboard for SystemClipboard {
    fn text(&mut self) -> Option<String> {
        // For files, the platform's clipboard has their URIs as text, or none.
        if self.own_files.is_some()
            && let Some(files) = self.files()
        {
            return Some(files.to_text());
        }
        self.system.as_mut()?.get_text().ok()
    }
    fn set_text(&mut self, text: &str) {
        self.own_files = None;
        if let Some(clipboard) = self.system.as_mut()
            && let Err(error) = clipboard.set_text(text)
        {
            log::warn!("can't write to the system clipboard: {error}");
        }
    }
    fn files(&mut self) -> Option<ClipboardFiles> {
        let paths = self.system.as_mut()?.get().file_list().ok()?;
        if let Some((own, resolved)) = &self.own_files
            && (paths == own.paths() || paths == *resolved)
        {
            return Some(own.clone());
        }
        (!paths.is_empty()).then(|| ClipboardFiles::copied(paths))
    }
    fn set_files(&mut self, files: ClipboardFiles) {
        if files.paths().is_empty() {
            return;
        }
        self.own_files = None;
        let Some(clipboard) = self.system.as_mut() else {
            return;
        };
        match clipboard.set().file_list(files.paths()) {
            Ok(()) => {
                let resolved = files.paths().iter().filter_map(|path| path.canonicalize().ok());
                let resolved = resolved.collect();
                self.own_files = Some((files, resolved));
            }
            Err(error) => log::warn!("can't put files on the system clipboard: {error}"),
        }
    }
    fn clear(&mut self) {
        self.own_files = None;
        if let Some(clipboard) = self.system.as_mut()
            && let Err(error) = clipboard.clear()
        {
            log::warn!("can't empty the system clipboard: {error}");
        }
    }
    #[cfg(any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    fn primary_text(&mut self) -> Option<String> {
        use arboard::{GetExtLinux, LinuxClipboardKind};
        self.system
            .as_mut()?
            .get()
            .clipboard(LinuxClipboardKind::Primary)
            .text()
            .ok()
    }
    #[cfg(any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    fn set_primary_text(&mut self, text: &str) {
        use arboard::{LinuxClipboardKind, SetExtLinux};
        if let Some(clipboard) = self.system.as_mut()
            && let Err(error) = clipboard.set().clipboard(LinuxClipboardKind::Primary).text(text)
        {
            // Every selection sets it, so a compositor without it would fill the log.
            log::debug!("can't set the primary selection: {error}");
        }
    }
}
