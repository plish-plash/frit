//! How files are written for other apps, on the clipboard and in drags: as `file://` URIs, with the marks that file
//! managers add for files that were cut.

use std::{
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

use silica_gui::ClipboardFiles;

/// The type of a list of files, as `file://` URIs, one to a line.
pub(crate) const URI_LIST: &str = "text/uri-list";

/// GNOME's type for files on the clipboard, which other GTK file managers use too: `copy` or `cut`, then the files'
/// URIs, a line each.
pub(crate) const GNOME_FILES: &str = "x-special/gnome-copied-files";

/// KDE's type that says, beside a [`URI_LIST`], whether the files were cut: `1` if so.
pub(crate) const KDE_CUT: &str = "application/x-kde-cutselection";

/// `files` as [`GNOME_FILES`].
pub(crate) fn gnome_files(files: &ClipboardFiles) -> String {
    let mut text = if files.is_cut() { "cut" } else { "copy" }.to_string();
    for path in files.paths() {
        text.push('\n');
        text.push_str(&file_uri(path));
    }
    text
}

/// The local files of [`GNOME_FILES`] data.
pub(crate) fn parse_gnome_files(text: &str) -> ClipboardFiles {
    let (mark, uris) = text.split_once('\n').unwrap_or((text, ""));
    clipboard_files(parse_uri_list(uris), mark.trim() == "cut")
}

/// The local files of [`URI_LIST`] data, with its [`KDE_CUT`] mark, if it was offered.
pub(crate) fn parse_marked_files(list: &str, mark: Option<&str>) -> ClipboardFiles {
    clipboard_files(parse_uri_list(list), mark.is_some_and(|mark| mark.trim() == "1"))
}

fn clipboard_files(paths: Vec<PathBuf>, cut: bool) -> ClipboardFiles {
    if cut {
        ClipboardFiles::cut(paths)
    } else {
        ClipboardFiles::copied(paths)
    }
}

/// `paths` as a `text/uri-list`: `file://` URIs, percent-encoded, each ending with CRLF.
pub(crate) fn uri_list(paths: &[PathBuf]) -> String {
    paths.iter().map(|path| file_uri(path) + "\r\n").collect()
}

/// `path` as a `file://` URI, percent-encoded.
fn file_uri(path: &Path) -> String {
    let mut uri = "file://".to_string();
    for byte in path.as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => uri.push(*byte as char),
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

/// The local files of a `text/uri-list`: its `file://` URIs on this host, decoded, leaving out comments and other
/// schemes.
pub(crate) fn parse_uri_list(list: &str) -> Vec<PathBuf> {
    list.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|uri| {
            let rest = uri.strip_prefix("file://")?;
            // The host is empty or localhost: a file on another host can't be opened as a path.
            let path = match rest.find('/')? {
                0 => rest,
                at if &rest[..at] == "localhost" => &rest[at..],
                _ => return None,
            };
            Some(PathBuf::from(std::ffi::OsString::from_vec(percent_decode(path)?)))
        })
        .collect()
}

/// Decodes `%XX` escapes. `None` if one is malformed.
fn percent_decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = std::str::from_utf8(bytes.get(index + 1..index + 3)?).ok()?;
            decoded.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    Some(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_lists_round_trip() {
        let paths = [PathBuf::from("/home/me/a file.txt"), PathBuf::from("/tmp/50%é")];
        let list = uri_list(&paths);
        assert_eq!(list, "file:///home/me/a%20file.txt\r\nfile:///tmp/50%25%C3%A9\r\n");
        assert_eq!(parse_uri_list(&list), paths);
        // Comments, other schemes and other hosts are left out; localhost is this host.
        let list = "# a comment\nhttps://example.com/a\nfile://elsewhere/b\nfile://localhost/c\n";
        assert_eq!(parse_uri_list(list), [Path::new("/c")]);
    }
    #[test]
    fn copied_and_cut_files_are_marked_for_file_managers() {
        let paths = [PathBuf::from("/home/me/a file.txt"), PathBuf::from("/tmp/#é")];
        let copied = ClipboardFiles::copied(paths.clone());
        let cut = ClipboardFiles::cut(paths.clone());
        assert_eq!(
            gnome_files(&cut),
            "cut\nfile:///home/me/a%20file.txt\nfile:///tmp/%23%C3%A9"
        );
        for files in [&copied, &cut] {
            assert_eq!(parse_gnome_files(&gnome_files(files)), *files);
        }
        let list = uri_list(&paths);
        assert_eq!(parse_marked_files(&list, Some("1")), cut);
        assert_eq!(parse_marked_files(&list, Some("0")), copied);
        assert_eq!(parse_marked_files(&list, None), copied);
    }
}
