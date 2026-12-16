//! The clipboard and the primary selection, through `wl_data_device` and the primary selection protocol. Drag and drop,
//! through the same data device, is in `drag.rs`.

use std::{
    cell::RefCell,
    fs::File,
    io::{Read, Write},
    os::fd::{AsFd, OwnedFd},
    rc::Rc,
    sync::mpsc,
    time::Duration,
};

use silica_app::App;
use silica_gui::ClipboardFiles;
use smithay_client_toolkit::{
    data_device_manager::{
        DataDeviceManagerState, ReadPipe, WritePipe, data_device::DataDevice, data_offer::SelectionOffer,
        data_source::CopyPasteSource,
    },
    primary_selection::{
        PrimarySelectionManagerState, device::PrimarySelectionDevice, selection::PrimarySelectionSource,
    },
};
use wayland_client::{
    Connection, QueueHandle,
    protocol::{wl_data_source::WlDataSource, wl_seat::WlSeat},
};
use wayland_protocols::wp::primary_selection::zv1::client::zwp_primary_selection_source_v1::ZwpPrimarySelectionSourceV1;

use crate::{
    files::{GNOME_FILES, KDE_CUT, URI_LIST, gnome_files, parse_gnome_files, parse_marked_files, uri_list},
    runtime::Runtime,
};

/// The text types offered, and accepted in this order of preference.
pub(crate) const MIME_TYPES: [&str; 5] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "TEXT",
    "STRING",
];

/// How long reading another app's selection may take before it is given up.
const READ_TIMEOUT: Duration = Duration::from_millis(500);

/// What the app has on the clipboard.
enum Content {
    Text(String),
    Files(ClipboardFiles),
}

impl Content {
    /// The types it is offered as. Files are offered as a list of URIs, with GNOME's and KDE's marks of whether they
    /// were cut, and as their paths in text.
    fn mimes(&self) -> Vec<&'static str> {
        let files: &[&str] = match self {
            Content::Text(_) => &[],
            Content::Files(_) => &[URI_LIST, GNOME_FILES, KDE_CUT],
        };
        [files, &MIME_TYPES].concat()
    }
    /// It as text.
    fn text(&self) -> String {
        match self {
            Content::Text(text) => text.clone(),
            Content::Files(files) => files.to_text(),
        }
    }
    /// It as `mime`, if it is offered as that.
    fn as_mime(&self, mime: &str) -> Option<String> {
        match self {
            _ if MIME_TYPES.contains(&mime) => Some(self.text()),
            Content::Files(files) => match mime {
                URI_LIST => Some(uri_list(files.paths())),
                GNOME_FILES => Some(gnome_files(files)),
                KDE_CUT => Some(if files.is_cut() { "1" } else { "0" }.to_string()),
                _ => None,
            },
            Content::Text(_) => None,
        }
    }
}

/// The app's side of both selections: the devices of the seat, and what the app offers, if it owns a selection.
pub(crate) struct Selections<A: App> {
    pub(crate) conn: Connection,
    pub(crate) qh: QueueHandle<Runtime<A>>,
    pub(crate) data_manager: Option<DataDeviceManagerState>,
    primary_manager: Option<PrimarySelectionManagerState>,
    pub(crate) data_device: Option<DataDevice>,
    primary_device: Option<PrimarySelectionDevice>,
    /// The serial of the latest key or button press, which setting a selection must cite.
    pub serial: Option<u32>,
    clipboard: Option<(CopyPasteSource, Content)>,
    /// Whether the app emptied the clipboard, and nothing has been offered since: the compositor may not have taken
    /// another app's offer back yet.
    cleared: bool,
    /// Whether the clipboard may have changed since the windows' GUIs were last told.
    changed: bool,
    /// Whether something was offered on the clipboard when it was last looked at ([`Selections::check_emptied`]).
    offered: bool,
    primary: Option<(PrimarySelectionSource, String)>,
    /// The app's own drag, while the compositor runs it.
    pub(crate) drag: Option<crate::drag::OwnDrag>,
}

pub(crate) type SharedSelections<A> = Rc<RefCell<Selections<A>>>;

impl<A: App> Selections<A> {
    pub fn new(
        conn: &Connection,
        qh: &QueueHandle<Runtime<A>>,
        data_manager: Option<DataDeviceManagerState>,
        primary_manager: Option<PrimarySelectionManagerState>,
    ) -> Self {
        Selections {
            conn: conn.clone(),
            qh: qh.clone(),
            data_manager,
            primary_manager,
            data_device: None,
            primary_device: None,
            serial: None,
            clipboard: None,
            cleared: false,
            changed: false,
            offered: false,
            primary: None,
            drag: None,
        }
    }
    /// Gets the devices of `seat`, if there are none yet. Only the first seat has selections.
    pub fn add_seat(&mut self, seat: &WlSeat) {
        if self.data_device.is_none()
            && let Some(manager) = &self.data_manager
        {
            self.data_device = Some(manager.get_data_device(&self.qh, seat));
        }
        if self.primary_device.is_none()
            && let Some(manager) = &self.primary_manager
        {
            self.primary_device = Some(manager.get_selection_device(&self.qh, seat));
        }
    }
    /// Writes what the app has on the clipboard to another app that asked for it with `mime`.
    pub fn send_clipboard(&self, source: &WlDataSource, mime: &str, pipe: WritePipe) {
        if let Some((own, content)) = &self.clipboard
            && own.inner() == source
            && let Some(text) = content.as_mime(mime)
        {
            write_in_background(pipe.into(), text);
        }
    }
    /// Writes the app's primary selection to another app that asked for it with `mime`.
    pub fn send_primary(&self, source: &ZwpPrimarySelectionSourceV1, mime: &str, pipe: WritePipe) {
        if let Some((own, text)) = &self.primary
            && own.inner() == source
            && MIME_TYPES.contains(&mime)
        {
            write_in_background(pipe.into(), text.clone());
        }
    }
    /// Another app took the clipboard.
    pub fn clipboard_cancelled(&mut self, source: &WlDataSource) {
        if self.clipboard.as_ref().is_some_and(|(own, _)| own.inner() == source) {
            self.clipboard = None;
            self.changed = true;
        }
    }
    /// The compositor offered what is now on the clipboard, the app's own or another app's.
    pub fn selection_offered(&mut self) {
        self.cleared = false;
        self.changed = true;
    }
    /// Notices that the clipboard was emptied, which smithay-client-toolkit doesn't report: it only drops the offer.
    /// Compositors say so when a window gets the focus, before or after the focus itself, so this is called after every
    /// batch of events. Returns whether the windows must be told.
    pub fn check_emptied(&mut self) -> bool {
        let device = self.data_device.as_ref();
        let offered = device.is_some_and(|device| device.data().selection_offer().is_some());
        let emptied = self.offered && !offered;
        self.offered = offered;
        self.changed |= emptied;
        emptied
    }
    /// Whether the clipboard may have changed since this was last asked.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// Another app's offer of what is on the clipboard, if there is one.
    fn clipboard_offer(&self) -> Option<SelectionOffer> {
        if self.cleared {
            return None;
        }
        self.data_device.as_ref()?.data().selection_offer()
    }
    /// Reads `offer` as `mime`.
    fn read_offer(&self, offer: &SelectionOffer, mime: &str) -> Option<String> {
        read(&self.conn, offer.receive(mime.to_string()).ok()?)
    }
    /// Puts `content` on the clipboard.
    fn set_clipboard(&mut self, content: Content) {
        let (Some(manager), Some(device), Some(serial)) = (&self.data_manager, &self.data_device, self.serial) else {
            log::warn!("can't write to the clipboard: the compositor has no data device, or there was no input yet");
            return;
        };
        let source = manager.create_copy_paste_source(&self.qh, content.mimes());
        source.set_selection(device, serial);
        self.clipboard = Some((source, content));
        self.cleared = false;
        self.changed = true;
    }
    /// Another app took the primary selection.
    pub fn primary_cancelled(&mut self, source: &ZwpPrimarySelectionSourceV1) {
        if self.primary.as_ref().is_some_and(|(own, _)| own.inner() == source) {
            self.primary = None;
        }
    }
}

/// Writes `text` to `fd` on a thread of its own, so that a slow reader doesn't hold up the UI.
pub(crate) fn write_in_background(fd: OwnedFd, text: String) {
    std::thread::spawn(move || {
        let _ = File::from(fd).write_all(text.as_bytes());
    });
}

/// Reads another app's selection from `pipe`, waiting at most [`READ_TIMEOUT`].
pub(crate) fn read(conn: &Connection, pipe: ReadPipe) -> Option<String> {
    let file = File::from(pipe.as_fd().try_clone_to_owned().ok()?);
    drop(pipe);
    // The other app is asked for the text only once the request reaches the compositor.
    conn.flush().ok()?;
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut file = file;
        let mut bytes = Vec::new();
        let _ = sender.send(file.read_to_end(&mut bytes).map(|_| bytes));
    });
    let bytes = receiver.recv_timeout(READ_TIMEOUT).ok()?.ok()?;
    String::from_utf8(bytes).ok()
}

/// The text type to ask for among those offered.
pub(crate) fn pick_mime(offered: &[String]) -> Option<String> {
    MIME_TYPES
        .iter()
        .find(|mime| offered.iter().any(|offered| offered == *mime))
        .map(|mime| mime.to_string())
}

/// The clipboard that each GUI of the app is given.
pub(crate) struct WaylandClipboard<A: App>(pub SharedSelections<A>);

impl<A: App> silica_gui::Clipboard for WaylandClipboard<A> {
    fn text(&mut self) -> Option<String> {
        let selections = self.0.borrow();
        // Reading the app's own selection through a pipe would wait for the app itself.
        if let Some((_, content)) = &selections.clipboard {
            return Some(content.text());
        }
        let offer = selections.clipboard_offer()?;
        let mime = offer.with_mime_types(pick_mime)?;
        selections.read_offer(&offer, &mime)
    }
    fn set_text(&mut self, text: &str) {
        self.0.borrow_mut().set_clipboard(Content::Text(text.to_string()));
    }
    fn files(&mut self) -> Option<ClipboardFiles> {
        let selections = self.0.borrow();
        if let Some((_, content)) = &selections.clipboard {
            return match content {
                Content::Files(files) => Some(files.clone()),
                Content::Text(_) => None,
            };
        }
        let offer = selections.clipboard_offer()?;
        let offered = |mime: &str| offer.with_mime_types(|mimes| mimes.iter().any(|offered| offered == mime));
        let files = if offered(GNOME_FILES) {
            parse_gnome_files(&selections.read_offer(&offer, GNOME_FILES)?)
        } else if offered(URI_LIST) {
            let list = selections.read_offer(&offer, URI_LIST)?;
            let mark = offered(KDE_CUT).then(|| selections.read_offer(&offer, KDE_CUT));
            parse_marked_files(&list, mark.flatten().as_deref())
        } else {
            return None;
        };
        (!files.paths().is_empty()).then_some(files)
    }
    fn set_files(&mut self, files: ClipboardFiles) {
        if !files.paths().is_empty() {
            self.0.borrow_mut().set_clipboard(Content::Files(files));
        }
    }
    fn has_files(&mut self) -> bool {
        let selections = self.0.borrow();
        if let Some((_, content)) = &selections.clipboard {
            return matches!(content, Content::Files(_));
        }
        // The offer says what it has without asking the other app for it, though not whether the URIs are of local
        // files.
        selections.clipboard_offer().is_some_and(|offer| {
            offer.with_mime_types(|mimes| mimes.iter().any(|mime| mime == GNOME_FILES || mime == URI_LIST))
        })
    }
    fn clear(&mut self) {
        let mut selections = self.0.borrow_mut();
        if let (Some(device), Some(serial)) = (&selections.data_device, selections.serial) {
            device.unset_selection(serial);
        }
        selections.clipboard = None;
        selections.cleared = true;
        selections.changed = true;
    }
    fn primary_text(&mut self) -> Option<String> {
        let selections = self.0.borrow();
        if let Some((_, text)) = &selections.primary {
            return Some(text.clone());
        }
        let offer = selections.primary_device.as_ref()?.data().selection_offer()?;
        let mime = offer.with_mime_types(pick_mime)?;
        read(&selections.conn, offer.receive(mime).ok()?)
    }
    fn set_primary_text(&mut self, text: &str) {
        let mut selections = self.0.borrow_mut();
        let selections = &mut *selections;
        let (Some(manager), Some(device), Some(serial)) = (
            &selections.primary_manager,
            &selections.primary_device,
            selections.serial,
        ) else {
            return;
        };
        let source = manager.create_selection_source(&selections.qh, MIME_TYPES);
        source.set_selection(device, serial);
        selections.primary = Some((source, text.to_string()));
    }
}
