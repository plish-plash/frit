//! Tooltips: a short description of a widget, shown below it while the pointer rests on it.

use std::time::Duration;

use web_time::Instant;

use crate::*;

/// How long the pointer rests on a widget before its tooltip shows.
const TOOLTIP_DELAY: Duration = Duration::from_millis(500);
/// The longest a line of a tooltip is, in grid units: 75 units are 300 pixels in the built-in themes.
const TOOLTIP_MAX_WIDTH: i32 = 75;

/// What the tooltip is doing, for the node whose tooltip it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum TooltipState {
    /// The pointer isn't on a node with a tooltip.
    #[default]
    Idle,
    /// The pointer is on `owner`, whose tooltip shows at `at`.
    Waiting { owner: NodeId, at: Instant },
    /// `owner`'s tooltip is shown, as the popup `popup`.
    Shown { owner: NodeId, popup: NodeId },
    /// The pointer is on `owner`, but the user pressed something, so its tooltip doesn't show until the pointer leaves.
    Suppressed { owner: NodeId },
}

impl TooltipState {
    fn owner(self) -> Option<NodeId> {
        match self {
            TooltipState::Idle => None,
            TooltipState::Waiting { owner, .. }
            | TooltipState::Shown { owner, .. }
            | TooltipState::Suppressed { owner } => Some(owner),
        }
    }
}

impl Gui {
    /// Gives `node` a tooltip: `text`, a short description that shows below it once the pointer has rested on it for
    /// a moment, and hides when the pointer leaves it or the user presses a button or a key. `None` removes it. Does
    /// nothing if the node has been deleted. Builders set it with [`Builder::tooltip`].
    ///
    /// The tooltip shows while the pointer is on the node, or a node inside it, whether or not it takes input: a
    /// button, but also a container, a label or an icon, which doesn't become focusable or clickable for it. A tooltip
    /// set on a node inside it shows there instead, and so does one over it, such as on a widget drawn above it. It
    /// replaces a widget's own tooltip ([`Widget::tooltip`]), such as a shortened label's whole text, of the node or
    /// any node inside it. Assistive technology reads it as the node's description. A tooltip
    /// describes; it never holds the only way to learn something needed to use the window, since touch and keyboard
    /// users don't see it. The buttons of commands that show only an icon, as in the app action bar, get the command's
    /// name and shortcut as their tooltip.
    pub fn set_tooltip(&mut self, node: impl Into<NodeId>, text: Option<&str>) {
        let node = node.into();
        if !self.nodes.contains_key(node) || self.tables.tooltips.get(node).map(String::as_str) == text {
            return;
        }
        match text {
            Some(text) => {
                self.tables.tooltips.insert(node, text.to_string());
            }
            None => {
                self.tables.tooltips.remove(node);
                if self.tooltip_state.owner() == Some(node) {
                    self.hide_tooltip();
                }
            }
        }
        self.needs_redraw = true;
    }
    /// Whether the popup `popup` takes pointer input. A tooltip doesn't: the pointer goes through it to what is below,
    /// so a host that gives it a surface of its own gives the surface an empty input region.
    pub fn popup_takes_input(&self, popup: impl Into<NodeId>) -> bool {
        !matches!(self.tooltip_state, TooltipState::Shown { popup: shown, .. } if shown == popup.into())
    }
    /// `node`'s tooltip, if it has one (see [`set_tooltip`](Self::set_tooltip)). A widget's own tooltip
    /// ([`Widget::tooltip`]) isn't included.
    pub fn tooltip(&self, node: impl Into<NodeId>) -> Option<&str> {
        self.tables.tooltips.get(node.into()).map(String::as_str)
    }
    /// The node whose tooltip shows over `node`: `node` or its nearest ancestor with a tooltip set on it, or if none
    /// has one, `node` or its nearest ancestor whose widget has a tooltip of its own ([`Widget::tooltip`]).
    pub(crate) fn tooltip_owner_in(
        nodes: &SlotMap<NodeId, Node>,
        parents: &SecondaryMap<NodeId, NodeId>,
        tooltips: &SecondaryMap<NodeId, String>,
        node: NodeId,
    ) -> Option<NodeId> {
        let chain = || std::iter::successors(Some(node), |id| parents.get(*id).copied());
        chain().find(|id| tooltips.contains_key(*id)).or_else(|| {
            chain().find(|id| {
                nodes
                    .get(*id)
                    .and_then(|node| node.widget.as_ref())
                    .is_some_and(|widget| widget.tooltip().is_some())
            })
        })
    }
    /// The text of `owner`'s tooltip: the one set on it, or its widget's own.
    fn tooltip_text(&self, owner: NodeId) -> Option<String> {
        self.tables.tooltips.get(owner).cloned().or_else(|| {
            let widget = self.nodes.get(owner)?.widget.as_ref()?;
            widget.tooltip()
        })
    }
    /// Follows an input event that the widgets saw: the tooltip waits while the pointer is on a node with one (the
    /// pointer event's tooltip `owner`), and hides when it leaves or the user presses something. Called with
    /// `captured` while a widget has captured the pointer, as in a drag, when no tooltip shows.
    pub(crate) fn update_tooltip(&mut self, kind: &InputKind, owner: Option<NodeId>, captured: bool) {
        let state = self.tooltip_state;
        match kind {
            InputKind::PointerMove if captured => self.hide_tooltip(),
            InputKind::PointerMove if owner == state.owner() => {}
            InputKind::PointerMove => {
                let shown = matches!(state, TooltipState::Shown { .. });
                self.hide_tooltip();
                if let Some(owner) = owner {
                    // Once one tooltip shows, moving to the next widget shows its tooltip at once, so that the user can
                    // read along a row of icons.
                    if shown {
                        self.show_tooltip(owner);
                    } else {
                        self.tooltip_state = TooltipState::Waiting {
                            owner,
                            at: Instant::now() + TOOLTIP_DELAY,
                        };
                    }
                }
            }
            InputKind::PointerLeave => self.hide_tooltip(),
            // Presses, the wheel, keys and text: the user is doing something, so the tooltip gets out of the way.
            _ => {
                let owner = state.owner();
                self.hide_tooltip();
                if let Some(owner) = owner {
                    self.tooltip_state = TooltipState::Suppressed { owner };
                }
            }
        }
    }
    /// When the waiting tooltip shows, if one is waiting.
    pub(crate) fn tooltip_due(&self) -> Option<Instant> {
        match self.tooltip_state {
            TooltipState::Waiting { at, .. } => Some(at),
            _ => None,
        }
    }
    /// Shows the waiting tooltip, if it is due at `now`.
    pub(crate) fn show_due_tooltip(&mut self, now: Instant) {
        if let TooltipState::Waiting { owner, at } = self.tooltip_state
            && at <= now
        {
            self.show_tooltip(owner);
        }
    }
    /// Shows `owner`'s tooltip below it, at the pointer, unless a dialog or file dialog is shown.
    fn show_tooltip(&mut self, owner: NodeId) {
        self.tooltip_state = TooltipState::Idle;
        let Some(text) = self.tooltip_text(owner) else {
            return;
        };
        if self.is_file_dialog_shown()
            || self
                .popups
                .iter()
                .any(|popup| popup.modal && !self.is_inside(owner, popup.node))
        {
            return;
        }
        let Some((surface, rect)) = self.tooltip_anchor(owner) else {
            return;
        };
        let label = Label::builder(&text).max_width(TOOLTIP_MAX_WIDTH).build(self);
        let popup = NodeBuilder::new()
            .surface(SurfaceRole::POPUP_TOOLTIP)
            .metric_style(MetricStyle::new().padding(MetricRole::FIELD_PADDING))
            .child(label)
            .build(self);
        self.add_popup_below(popup, surface, rect, false);
        self.tooltip_state = TooltipState::Shown { owner, popup };
    }
    /// Where `owner`'s tooltip goes: below it, at the pointer if the pointer is over it, on its surface and in its
    /// coordinates.
    fn tooltip_anchor(&self, owner: NodeId) -> Option<(Option<NodeId>, PhysicalRect)> {
        let (surface, rect) = self.node_anchor(owner)?;
        let pointer = self.pointer - self.surface_origin(surface);
        let x = pointer.x.clamp(rect.min_x(), (rect.max_x() - 1).max(rect.min_x()));
        Some((
            surface,
            PhysicalRect::new(PhysicalPoint::new(x, rect.min_y()), PhysicalSize::new(1, rect.height())),
        ))
    }
    /// Before `node` is deleted: hides the tooltip if it is the tooltip of `node` or a node inside it, and forgets it
    /// if `node` is the tooltip's own popup.
    pub(crate) fn forget_tooltip_in(&mut self, node: NodeId) {
        match self.tooltip_state {
            TooltipState::Shown { popup, .. } if popup == node => self.tooltip_state = TooltipState::Idle,
            state
                if state
                    .owner()
                    .is_some_and(|owner| owner == node || self.is_inside(owner, node)) =>
            {
                self.hide_tooltip()
            }
            _ => {}
        }
    }
    /// Hides the tooltip, or stops waiting for it.
    pub(crate) fn hide_tooltip(&mut self) {
        if let TooltipState::Shown { popup, .. } = std::mem::take(&mut self.tooltip_state) {
            self.remove_popup(popup);
            self.delete(popup);
        }
    }
}
