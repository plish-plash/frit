//! File dialogs: each platform's own, through rfd (on Linux, the XDG desktop portal's file chooser).

use std::{future::Future, path::PathBuf, pin::Pin};

use frit::{FileDialogKind, FileDialogRequest};
use rfd::{AsyncFileDialog, FileHandle};
use winit::{event_loop::EventLoopProxy, window::Window};

use crate::app::UserEvent;

/// Shows `request`'s dialog over `window`, and sends what the user chose with `proxy`, as a [`UserEvent::FileDialog`].
pub(crate) fn show<M: Send + 'static>(
    window: &Window,
    request: FileDialogRequest,
    proxy: EventLoopProxy<UserEvent<M>>,
) {
    let FileDialogRequest { id, dialog, .. } = request;
    let mut builder = AsyncFileDialog::new().set_title(dialog.title()).set_parent(window);
    for filter in dialog.filters() {
        // Only patterns of an extension, `*.png`, have an equivalent on every platform.
        let extensions: Vec<&str> = (filter.patterns.iter())
            .filter_map(|pattern| pattern.strip_prefix("*."))
            .collect();
        builder = builder.add_filter(&filter.name, &extensions);
    }
    if let Some(folder) = dialog.folder() {
        builder = builder.set_directory(folder);
    }
    if let Some(name) = dialog.file_name() {
        builder = builder.set_file_name(name);
    }
    type Chosen = Pin<Box<dyn Future<Output = Vec<FileHandle>> + Send>>;
    // The dialog is created here, on the event loop's thread, as macOS needs, and waited for on a thread of its own.
    let chosen: Chosen = match dialog.kind() {
        FileDialogKind::Open { multiple: false } => {
            let file = builder.pick_file();
            Box::pin(async move { file.await.into_iter().collect() })
        }
        FileDialogKind::Open { multiple: true } => {
            let files = builder.pick_files();
            Box::pin(async move { files.await.unwrap_or_default() })
        }
        FileDialogKind::Folder => {
            let folder = builder.pick_folder();
            Box::pin(async move { folder.await.into_iter().collect() })
        }
        FileDialogKind::Save => {
            let file = builder.save_file();
            Box::pin(async move { file.await.into_iter().collect() })
        }
    };
    let spawned = std::thread::Builder::new().name("frit-file-dialog".to_string()).spawn({
        let proxy = proxy.clone();
        move || {
            let paths: Vec<PathBuf> = pollster::block_on(chosen)
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect();
            let _ = proxy.send_event(UserEvent::FileDialog(id, paths));
        }
    });
    if spawned.is_err() {
        let _ = proxy.send_event(UserEvent::FileDialog(id, Vec::new()));
    }
}
