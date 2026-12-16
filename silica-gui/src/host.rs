//! What the host offers the GUI, and what the GUI asks of the host.

use crate::*;

/// What a host does for the GUI, beyond the input, frames and events every host handles (see the crate docs,
/// Embedding). Each is off by default, so a host that offers none, such as a game, needs to do nothing about them: the
/// GUI then does what it can on its own. Set them once, before the GUI shows anything, with
/// [`Gui::set_host_capabilities`].
///
/// What the host offers comes back as [`HostRequest`]s, which it takes with [`Gui::take_host_requests`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostCapabilities {
    /// The host gives popups surfaces of their own, so they can extend past the GUI's area, as a Wayland host does
    /// with `xdg_popup`s: every popup opened is announced with a [`HostRequest::Popup`], and isn't drawn until the
    /// host places it ([`Gui::place_popup`]) or refuses it ([`Gui::refuse_popup`]). Without it, popups are drawn
    /// inside the GUI's area.
    pub popup_surfaces: bool,
    /// The host gives dialogs windows of their own: every dialog shown is a [`HostRequest::OpenDialog`], which the
    /// host opens as a modal window over this GUI's. Without it, dialogs are modal popups centered in the GUI's area.
    pub dialog_windows: bool,
    /// The host shows file dialogs: every [`FileDialog`] shown is a [`HostRequest::FileDialog`], which the host
    /// answers with [`Gui::respond_to_file_dialog`]. Without it, file dialogs are cancelled as soon as they are shown,
    /// with a warning.
    pub file_dialogs: bool,
    /// The host runs the drags that start in the GUI, so that they can leave the window, as `silica-wayland` does
    /// through the platform's drag and drop: each is a [`HostRequest::Drag`]. Without it, the GUI runs them inside its
    /// area.
    pub platform_drags: bool,
}

/// Something the GUI asks of its host, which only the host can do. Take them with [`Gui::take_host_requests`], in the
/// order they were asked, after each [`Gui::handle_input`] (and its [`EventExecutor::execute`]), after app code changed
/// the GUI, and after [`Gui::prepare`], which lays out and can move popups.
///
/// Only [`Window`](Self::Window) and [`DialogResponse`](Self::DialogResponse) come without a [`HostCapabilities`]; a
/// host that offers nothing, and doesn't decorate windows itself, can ignore them all.
#[derive(Debug, Clone)]
pub enum HostRequest {
    /// Something to do about a popup's surface, if the host gives popups surfaces
    /// ([`HostCapabilities::popup_surfaces`]). See [`PopupEvent`].
    Popup(PopupEvent),
    /// Something to do with the window, such as to close it, which a [`TitleBar`] asks for. See [`WindowRequest`].
    Window(WindowRequest),
    /// A dialog to open a window for, if the host gives dialogs windows ([`HostCapabilities::dialog_windows`]). Open a
    /// modal window over this GUI's, whose GUI's root is [`Dialog::build`]. Closing that window answers
    /// [`DialogResponse::Cancelled`].
    OpenDialog(DialogRequest),
    /// In a dialog's own window, built with [`Dialog::build`]: the user's answer. Close the window and give the answer
    /// to the GUI that showed the dialog with [`Gui::respond_to_dialog`], running the executor it returns.
    DialogResponse(DialogResponse),
    /// A file dialog to show, if the host shows them ([`HostCapabilities::file_dialogs`]). Show it for this GUI's
    /// window, and pass what the user chose to [`Gui::respond_to_file_dialog`] (no paths if they cancelled), running
    /// the executor it returns. Until then, the GUI ignores input.
    FileDialog(FileDialogRequest),
    /// A drag that started in the GUI, if the host runs drags ([`HostCapabilities::platform_drags`]). Start the
    /// platform's drag with it, citing the press of the primary button that is still held. The GUI then sees it as a
    /// drag from elsewhere (with [`Gui::drag_enter`] and the rest) wherever it goes over the GUI, and the host gives
    /// the data to [`Gui::drag_drop`] if it is dropped there. The press is the platform's from then: the GUI isn't told
    /// of its release. Call [`Gui::drag_ended`] when the platform says the drag is over, wherever it ended.
    Drag(DragData),
}

impl Gui {
    /// What the host does for the GUI. See [`HostCapabilities`].
    pub fn host_capabilities(&self) -> HostCapabilities {
        self.host
    }
    /// Sets what the host does for the GUI. Set it once, before the GUI shows anything: popups, dialogs and drags
    /// already shown or started stay as they are. See [`HostCapabilities`].
    pub fn set_host_capabilities(&mut self, capabilities: HostCapabilities) {
        self.host = capabilities;
    }
    /// Takes what the GUI asked of its host since the last call, in the order it was asked. See [`HostRequest`].
    pub fn take_host_requests(&mut self) -> Vec<HostRequest> {
        std::mem::take(&mut self.host_requests)
    }
    /// Asks the host for `request`.
    pub(crate) fn request_host(&mut self, request: HostRequest) {
        self.host_requests.push(request);
    }
}
