//! File dialogs, from the XDG desktop portal's file chooser.

use std::{
    collections::HashMap,
    ffi::OsStr,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};

use calloop::channel::Sender;
use frit::{FileDialog, FileDialogKind, FileDialogRequest};
use frit_app::WindowId;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use crate::runtime::Internal;

/// Asks the portal to show `request`'s dialog on a thread of its own, for `window`, and sends what the user chose with
/// `sender`. `parent` is the window's handle exported through `xdg-foreign`, if it has one, for the portal to make the
/// dialog belong to it. If the portal can't show the dialog, the answer is that the user chose nothing.
pub(crate) fn show(window: WindowId, request: FileDialogRequest, parent: Option<String>, sender: Sender<Internal>) {
    let FileDialogRequest { id, dialog, .. } = request;
    let title = dialog.title().to_string();
    let spawned = std::thread::Builder::new()
        .name("frit-file-chooser".to_string())
        .spawn({
            let sender = sender.clone();
            move || {
                let paths = choose(&dialog, parent.as_deref()).unwrap_or_else(|error| {
                    log::warn!("can't show the file dialog \"{title}\": {error}");
                    Vec::new()
                });
                let _ = sender.send(Internal::FileDialog(window, id, paths));
            }
        });
    if spawned.is_err() {
        let _ = sender.send(Internal::FileDialog(window, id, Vec::new()));
    }
}

/// Shows `dialog` and waits for the user: returns the paths they chose, empty if they cancelled.
fn choose(dialog: &FileDialog, parent: Option<&str>) -> zbus::Result<Vec<PathBuf>> {
    static NEXT_TOKEN: AtomicU32 = AtomicU32::new(0);

    let connection = zbus::blocking::Connection::session()?;
    let chooser = zbus::blocking::Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.FileChooser",
    )?;
    // The portal answers on a request object whose path it derives from the connection's name and a token. Listening
    // to it before calling means the answer can't come first.
    let token = format!("frit{}", NEXT_TOKEN.fetch_add(1, Ordering::Relaxed));
    let sender = connection
        .unique_name()
        .map(|name| name.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
    let request = zbus::blocking::Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        path.as_str(),
        "org.freedesktop.portal.Request",
    )?;
    let mut responses = request.receive_signal("Response")?;

    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("handle_token", token.as_str().into());
    options.insert("modal", true.into());
    let filters: Vec<(String, Vec<(u32, String)>)> = dialog
        .filters()
        .iter()
        // 0 marks a glob pattern, rather than a MIME type.
        .map(|filter| {
            (
                filter.name.clone(),
                filter.patterns.iter().map(|p| (0, p.clone())).collect(),
            )
        })
        .collect();
    if let Some(first) = filters.first() {
        options.insert("current_filter", Value::from(first.clone()));
        options.insert("filters", filters.into());
    }
    if let Some(folder) = dialog.folder() {
        options.insert("current_folder", nul_terminated(folder.as_os_str()).into());
    }
    let method = match dialog.kind() {
        FileDialogKind::Open { multiple } => {
            options.insert("multiple", multiple.into());
            "OpenFile"
        }
        FileDialogKind::Folder => {
            options.insert("directory", true.into());
            "OpenFile"
        }
        FileDialogKind::Save => {
            if let Some(name) = dialog.file_name() {
                options.insert("current_name", name.into());
            }
            "SaveFile"
        }
    };
    let parent = parent.map(|handle| format!("wayland:{handle}")).unwrap_or_default();
    // Older portals ignore the handle token, and answer on the path they return instead.
    let returned: OwnedObjectPath = chooser.call(method, &(parent.as_str(), dialog.title(), options))?;
    if returned.as_str() != path {
        let request = zbus::blocking::Proxy::new(
            &connection,
            "org.freedesktop.portal.Desktop",
            returned.as_str(),
            "org.freedesktop.portal.Request",
        )?;
        responses = request.receive_signal("Response")?;
    }
    let Some(message) = responses.next() else {
        return Ok(Vec::new());
    };
    // 0 is success, 1 cancelled, 2 failed otherwise.
    let (response, results): (u32, HashMap<String, OwnedValue>) = message.body().deserialize()?;
    if response != 0 {
        return Ok(Vec::new());
    }
    let uris = results
        .get("uris")
        .and_then(|uris| Vec::<String>::try_from(uris.try_clone().ok()?).ok())
        .unwrap_or_default();
    Ok(uris.iter().filter_map(|uri| file_path(uri)).collect())
}

/// `path`'s bytes followed by a NUL, as the portal takes paths.
fn nul_terminated(path: &OsStr) -> Vec<u8> {
    let mut bytes = path.as_bytes().to_vec();
    bytes.push(0);
    bytes
}

/// The path of a `file://` URI, or `None` for another scheme or a file on another host.
fn file_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // An empty host, or `localhost`, is this machine.
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    if !path.starts_with('/') {
        return None;
    }
    let bytes: Vec<u8> = percent_encoding::percent_decode_str(path).collect();
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uris_are_decoded() {
        assert_eq!(
            file_path("file:///home/a/My%20File.txt"),
            Some("/home/a/My File.txt".into())
        );
        assert_eq!(file_path("file://localhost/tmp/x"), Some("/tmp/x".into()));
        assert_eq!(file_path("file://other/tmp/x"), None);
        assert_eq!(file_path("https://example.com/x"), None);
    }
}
