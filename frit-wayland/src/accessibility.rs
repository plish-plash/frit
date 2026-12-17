//! Accessibility, through AccessKit's Unix adapter, which talks to assistive technology over AT-SPI.

use accesskit::{ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, TreeUpdate};
use calloop::channel::Sender;
use frit_app::WindowId;

use crate::runtime::Internal;

/// Passes the adapter's requests for a window, which come on another thread, to the UI thread.
#[derive(Clone)]
struct Handler {
    window: WindowId,
    sender: Sender<Internal>,
}

impl ActivationHandler for Handler {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        // The tree is built on the UI thread, which gives it to the adapter.
        let _ = self.sender.send(Internal::InitialTree(self.window));
        None
    }
}
impl ActionHandler for Handler {
    fn do_action(&mut self, request: ActionRequest) {
        let _ = self.sender.send(Internal::Action(self.window, request));
    }
}
impl DeactivationHandler for Handler {
    fn deactivate_accessibility(&mut self) {}
}

/// The adapter of `window`, whose requests are sent with `sender`.
pub(crate) fn adapter(window: WindowId, sender: &Sender<Internal>) -> accesskit_unix::Adapter {
    let handler = Handler {
        window,
        sender: sender.clone(),
    };
    accesskit_unix::Adapter::new(handler.clone(), handler.clone(), handler)
}
