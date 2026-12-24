//! Popups: nodes shown above the tree, placed against an anchor, either inside the GUI's area or on surfaces of their
//! own that the host gives them.

use frit_layout::measure;

use crate::{render::Frame, *};

/// What a popup is placed against: something on screen, never coordinates (DESIGN.md, principle 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PopupAnchor {
    /// Below the node, from its left edge, as a dropdown's menu opens. Above it if there is no room below.
    Below(NodeId),
    /// Beside the node, from its right edge and level with its top, as a submenu opens. On its left if there is no
    /// room on its right.
    Beside(NodeId),
    /// Below and to the right of the pointer, as a context menu opens. Above it if there is no room below.
    Pointer,
}

/// Which way a popup opens from its anchor rectangle (see [`PopupPlacement`]). Where it doesn't fit, it first flips
/// to the other side of the anchor, then slides along both axes until it fits, then shrinks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupSide {
    /// The popup's top left corner at the anchor's bottom left corner, flipping above the anchor. As an
    /// `xdg_positioner`: anchor `bottom_left`, gravity `bottom_right`, and the adjustments `flip_y`, `slide_x`,
    /// `slide_y`, `resize_x` and `resize_y`.
    Below,
    /// The popup's top left corner at the anchor's top right corner, flipping to the left of the anchor. As an
    /// `xdg_positioner`: anchor `top_right`, gravity `bottom_right`, and the adjustments `flip_x`, `slide_x`,
    /// `slide_y`, `resize_x` and `resize_y`.
    Beside,
}

/// Where a popup should go: what a host gives its windowing system to place a popup's surface (Wayland's
/// `xdg_positioner`), and what [`Gui`] uses to place a popup inside the GUI's area itself
/// ([`place_in`](Self::place_in)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct PopupPlacement {
    /// The surface the popup is placed against: the root's (`None`), or the surface of the popup with this node.
    pub parent: Option<NodeId>,
    /// The rectangle the popup is placed against, in physical pixels in the parent surface's coordinates: the anchor
    /// node's border box, with scrolling applied, or a 1 × 1 rectangle at the pointer.
    pub anchor_rect: PhysicalRect,
    /// Which way the popup opens.
    pub side: PopupSide,
    /// The popup's measured size, in physical pixels.
    pub size: PhysicalSize,
}

impl PopupPlacement {
    /// Where the popup goes inside `bounds`, which are in the same coordinates as the anchor rectangle: on its side of
    /// the anchor if it fits, otherwise flipped to the other side if it fits there, otherwise slid until it fits,
    /// shrunk to `bounds` if it is larger.
    pub fn place_in(&self, bounds: PhysicalRect) -> PhysicalRect {
        /// The start along one axis of a popup of length `len`: moved back inside `min..max`, as far as it fits.
        fn slide(start: i32, len: i32, min: i32, max: i32) -> i32 {
            start.min(max - len).max(min)
        }
        /// The start along one axis of a popup of length `len`, after the anchor if it fits, else before it if it
        /// fits, else slid from after it.
        fn flip(after: i32, before: i32, len: i32, min: i32, max: i32) -> i32 {
            let start = if after + len <= max || before < min {
                after
            } else {
                before
            };
            slide(start, len, min, max)
        }
        let size = self.size.min(bounds.size);
        let anchor = self.anchor_rect;
        let (x_range, y_range) = ((bounds.min_x(), bounds.max_x()), (bounds.min_y(), bounds.max_y()));
        let origin = match self.side {
            PopupSide::Below => PhysicalPoint::new(
                slide(anchor.min_x(), size.width, x_range.0, x_range.1),
                flip(
                    anchor.max_y(),
                    anchor.min_y() - size.height,
                    size.height,
                    y_range.0,
                    y_range.1,
                ),
            ),
            PopupSide::Beside => PhysicalPoint::new(
                flip(
                    anchor.max_x(),
                    anchor.min_x() - size.width,
                    size.width,
                    x_range.0,
                    x_range.1,
                ),
                slide(anchor.min_y(), size.height, y_range.0, y_range.1),
            ),
        };
        PhysicalRect::new(origin, size)
    }
}

/// What the host should do about a popup's surface. Hosts that give popups surfaces of their own
/// ([`HostCapabilities::popup_surfaces`]) take these as [`HostRequest::Popup`]s. Every `Opened` is followed by exactly
/// one `Closed` for the same popup, and the popups opened from inside a popup close before it does.
#[derive(Debug, Clone, PartialEq)]
pub enum PopupEvent {
    /// A popup opened. Give it a surface of its own, placed by `placement`, and call [`Gui::place_popup`] once it is
    /// placed; or call [`Gui::refuse_popup`], and it is drawn inside its parent surface. Until either, it isn't drawn.
    Opened {
        /// The popup's node.
        popup: NodeId,
        /// Where it should go.
        placement: PopupPlacement,
        /// Whether it is modal, such as a menu, and should grab the input (an `xdg_popup` grab): while it is open,
        /// a click outside every surface of the app dismisses it ([`Gui::dismiss_popup`]).
        modal: bool,
    },
    /// The popup's placement changed after layout: its size, or where its anchor is. Move its surface (Wayland's
    /// `xdg_popup.reposition`) and call [`Gui::place_popup`] again.
    Moved {
        /// The popup's node.
        popup: NodeId,
        /// Where it should go now.
        placement: PopupPlacement,
    },
    /// The popup closed. Destroy its surface.
    Closed {
        /// The popup's node.
        popup: NodeId,
    },
}

/// Where a popup is shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PopupState {
    /// Inside its parent surface, placed by `Gui`.
    Inline,
    /// The host is giving it a surface, and hasn't placed it yet. It isn't drawn and gets no pointer input.
    Pending,
    /// On a surface of its own, at this rectangle in its parent surface's coordinates.
    Placed(PhysicalRect),
}

/// What a popup's placement is resolved from, each layout.
#[derive(Debug, Clone, Copy)]
enum Anchor {
    Node(NodeId, PopupSide),
    /// A rectangle on this surface, in its coordinates, which the popup opens below: the pointer when it opened (a
    /// rectangle of one pixel), or the part of a widget a context menu belongs to.
    Rect(Option<NodeId>, PhysicalRect),
    /// Centered in the root surface, as a dialog inside the window.
    Center,
}

/// A node shown above the tree.
pub(crate) struct Popup {
    pub node: NodeId,
    anchor: Anchor,
    pub modal: bool,
    /// The focus before the popup was shown, given back when it is removed.
    pub prev_focus: Option<NodeId>,
    /// The popup the anchor is in. This popup closes with it.
    owner: Option<NodeId>,
    pub state: PopupState,
    /// The placement as of the last layout.
    placement: PopupPlacement,
    /// Whether the host was told it opened ([`PopupEvent::Opened`]), so it must be told it closed.
    announced: bool,
    /// The frame drawn on the popup's own surface.
    pub frame: Option<Frame>,
}

impl Gui {
    /// Shows `popup` above the rest of the GUI, at its measured size, placed against `anchor` (see [`PopupSide`]).
    ///
    /// If the host gives popups surfaces of their own ([`HostCapabilities::popup_surfaces`]), the popup
    /// can extend past the GUI's area. Otherwise it is kept inside the area set by
    /// [`set_root_area`](Self::set_root_area), or inside the surface of the popup its anchor is in. Popups are laid out
    /// again whenever the tree is, so they follow their anchor and stay inside the area when it changes.
    ///
    /// Popups are drawn after the root, in the order they were added, and receive input before it, the most recent
    /// first.
    ///
    /// A `modal` popup, such as a menu, receives every event first while it is shown, and everything below it sees the
    /// events blocked, so nothing below reacts. The popup decides when to close, for example when the user clicks
    /// outside it or presses Escape, and is told if the host dismisses it ([`Widget::dismissed`]). The focus moves to
    /// the first focusable widget in it, and stays inside it, and when the popup is removed, the widget that had the
    /// focus before gets it back. If the anchor node is deleted, the popup stops being shown, as if the host had
    /// dismissed it.
    ///
    /// Does nothing if the node has been deleted or is already a popup, or if the anchor node has been deleted or isn't
    /// shown.
    pub fn add_popup(&mut self, popup: impl Into<NodeId>, anchor: PopupAnchor, modal: bool) {
        let anchor = match anchor {
            PopupAnchor::Below(id) => Anchor::Node(id, PopupSide::Below),
            PopupAnchor::Beside(id) => Anchor::Node(id, PopupSide::Beside),
            PopupAnchor::Pointer => {
                let surface = self.pointer_surface;
                let point = self.pointer - self.surface_origin(surface);
                Anchor::Rect(surface, PhysicalRect::new(point, PhysicalSize::new(1, 1)))
            }
        };
        self.add_popup_anchored(popup.into(), anchor, modal);
    }
    /// Shows `popup` below `rect`, on `surface` (the root's, or a popup's own) and in its coordinates, as
    /// [`add_popup`](Self::add_popup) does.
    pub(crate) fn add_popup_below(
        &mut self,
        popup: impl Into<NodeId>,
        surface: Option<NodeId>,
        rect: PhysicalRect,
        modal: bool,
    ) {
        self.add_popup_anchored(popup.into(), Anchor::Rect(surface, rect), modal);
    }
    /// Shows `popup` centered in the root surface, modal and always inside it, as a dialog is.
    pub(crate) fn add_popup_centered(&mut self, popup: impl Into<NodeId>) {
        self.add_popup_anchored(popup.into(), Anchor::Center, true);
    }
    fn add_popup_anchored(&mut self, node: NodeId, anchor: Anchor, modal: bool) {
        if !self.nodes.contains_key(node) || self.popup_index(node).is_some() {
            return;
        }
        let owner = match anchor {
            Anchor::Node(id, _) => Some(self.top_of(id)).filter(|top| self.popup_index(*top).is_some()),
            Anchor::Rect(surface, _) => surface,
            Anchor::Center => None,
        };
        // A centered popup is a dialog, which stays inside the window: on a surface of its own, it would take a grab
        // that a click outside the app ends.
        let inline = !self.host.popup_surfaces || matches!(anchor, Anchor::Center);
        let Some(placement) = self.measure_popup(node, anchor, inline, self.popups.len(), None) else {
            return;
        };
        let index = self.popups.len();
        self.popups.push(Popup {
            node,
            anchor,
            modal,
            prev_focus: self.focused,
            owner,
            state: if inline {
                PopupState::Inline
            } else {
                PopupState::Pending
            },
            placement,
            announced: !inline,
            frame: None,
        });
        // Now that it is a popup, its padding and its content's borders are known. Measured without them, it would open
        // on a surface of the wrong size.
        self.apply_lengths();
        let placement = (self.measure_popup(node, anchor, inline, index, Some(placement))).unwrap_or(placement);
        self.popups[index].placement = placement;
        if !inline {
            self.request_host(HostRequest::Popup(PopupEvent::Opened {
                popup: node,
                placement,
                modal,
            }));
        }
        self.layout_popup(index);
        if modal && let Some(first) = self.focus_order().first() {
            self.set_focus_state(Some(*first), self.focus_visible);
        }
        self.needs_redraw = true;
    }
    /// Stops showing `popup`, and first the popups opened from inside it, which are told they were dismissed
    /// ([`Widget::dismissed`]). The node is not deleted.
    pub fn remove_popup(&mut self, popup: impl Into<NodeId>) {
        if let Some(index) = self.popup_index(popup.into()) {
            self.close_popup(index, false);
            self.forget_hidden_nodes();
        }
    }

    /// Tells the GUI where the host placed `popup`'s surface: `rect` is in physical pixels in its parent surface's
    /// coordinates (see [`PopupPlacement::parent`]), and its size is the surface's, which may be smaller than the
    /// popup's measured size if it didn't fit. The popup is then laid out to fill its surface, and drawn by
    /// [`render_popup`](Self::render_popup).
    ///
    /// Does nothing unless `popup` was announced with [`PopupEvent::Opened`] and is still shown.
    pub fn place_popup(&mut self, popup: impl Into<NodeId>, rect: PhysicalRect) {
        if let Some(index) = self.popup_index(popup.into())
            && self.popups[index].announced
        {
            let resized = match self.popups[index].state {
                PopupState::Placed(old) => old.size != rect.size,
                _ => true,
            };
            self.popups[index].state = PopupState::Placed(rect);
            self.needs_layout = true;
            // In less space, what has the focus may be scrolled out of view, such as a dropdown's selected option.
            if resized
                && self.reveal.is_none()
                && let Some(focused) = self.focused
                && self.top_of(focused) == self.popups[index].node
            {
                self.reveal = Some(Reveal::node(focused));
            }
        }
    }
    /// Tells the GUI that the host won't give `popup` a surface of its own after all: it is drawn inside its parent
    /// surface instead. Does nothing unless `popup` was announced with [`PopupEvent::Opened`] and is still shown.
    pub fn refuse_popup(&mut self, popup: impl Into<NodeId>) {
        let popup = popup.into();
        if let Some(index) = self.popup_index(popup)
            && self.popups[index].announced
        {
            self.popups[index].state = PopupState::Inline;
            self.leave_surface(popup);
            self.needs_layout = true;
        }
    }
    /// Tells the GUI that the host dismissed `popup`'s surface, for example because the user clicked outside the app
    /// while a modal popup had the grab (Wayland's `xdg_popup.popup_done`). The popup stops being shown, with the
    /// popups opened from inside it, and each is told it was dismissed ([`Widget::dismissed`]), so that what opened it
    /// can clean up.
    ///
    /// Run the returned [`EventExecutor`], as after [`handle_input`](Self::handle_input). Does nothing if `popup`
    /// isn't shown.
    pub fn dismiss_popup(&mut self, popup: impl Into<NodeId>) -> EventExecutor {
        if let Some(index) = self.popup_index(popup.into()) {
            self.close_popup(index, true);
            self.forget_hidden_nodes();
        }
        let mut executor = EventExecutor::new();
        executor.take_events(&mut self.deferred);
        executor
    }

    /// The widgets that get the focus back when the modal popups that are open close.
    pub(crate) fn returns_focus(&self) -> Vec<NodeId> {
        let modal = self.popups.iter().filter(|popup| popup.modal);
        modal.filter_map(|popup| popup.prev_focus).collect()
    }
    /// The index of the popup with `node`.
    pub(crate) fn popup_index(&self, node: NodeId) -> Option<usize> {
        self.popups.iter().position(|popup| popup.node == node)
    }
    /// The topmost ancestor of `id`, or `id` itself: the root or a popup if `id` is shown.
    pub(crate) fn top_of(&self, id: NodeId) -> NodeId {
        let mut node = id;
        while let Some(parent) = self.parents.get(node) {
            node = *parent;
        }
        node
    }
    /// The surface that the popup at `index` is drawn on: its own, unless it is inline.
    pub(crate) fn popup_surface(&self, index: usize) -> Option<NodeId> {
        let popup = &self.popups[index];
        match popup.state {
            PopupState::Inline => popup.placement.parent,
            _ => Some(popup.node),
        }
    }
    /// The surface that `top`, the root or a popup, is drawn on.
    pub(crate) fn top_surface(&self, top: NodeId) -> Option<NodeId> {
        self.popup_index(top).and_then(|index| self.popup_surface(index))
    }
    /// Where `surface` is, relative to the root surface: what is added to positions on it to get positions on the
    /// root surface. Input is routed in the root surface's coordinates, so that it works the same on every surface.
    pub(crate) fn surface_origin(&self, surface: Option<NodeId>) -> PhysicalVector {
        let mut origin = PhysicalVector::zero();
        let mut next = surface;
        while let Some(index) = next.and_then(|node| self.popup_index(node)) {
            let popup = &self.popups[index];
            if let PopupState::Placed(rect) = popup.state {
                origin += rect.origin.to_vector();
            }
            next = popup.placement.parent;
        }
        origin
    }
    /// The rectangle that popups drawn inside `surface` stay in, in its coordinates.
    fn surface_bounds(&self, surface: Option<NodeId>) -> PhysicalRect {
        match surface
            .and_then(|node| self.popup_index(node))
            .map(|index| &self.popups[index])
        {
            Some(popup) => match popup.state {
                PopupState::Placed(rect) => PhysicalRect::from_size(rect.size),
                _ => PhysicalRect::from_size(popup.placement.size),
            },
            None => self.layout_area,
        }
    }
    /// After `popup` stops having a surface of its own, forgets that the pointer was on it.
    fn leave_surface(&mut self, popup: NodeId) {
        if self.pointer_surface == Some(popup) {
            self.pointer_surface = None;
            self.pointer_inside = false;
        }
    }

    /// Where the part of `id` that it reveals is ([`Widget::reveal_rect`], such as a list's current row), for a popup
    /// opened from it now: its surface, and the rectangle in the surface's coordinates. `None` if it isn't shown.
    pub(crate) fn reveal_anchor(&self, id: NodeId) -> Option<(Option<NodeId>, PhysicalRect)> {
        let id = self.shown_in_place_of(id)?;
        let (surface, border) = self.anchor_rect(id, self.popups.len())?;
        let node = &self.nodes[id];
        let Some(widget) = node.widget.as_ref() else {
            return Some((surface, border));
        };
        // The reveal rectangle is in the node's layout coordinates, as its border box is.
        let offset = border.origin - node.area.border_rect().origin;
        Some((surface, widget.reveal_rect(&node.area).translate(offset)))
    }
    /// Where node `id` is, to anchor a new popup to: its surface, and its border box in the surface's coordinates.
    /// `None` if it isn't shown.
    pub(crate) fn node_anchor(&self, id: NodeId) -> Option<(Option<NodeId>, PhysicalRect)> {
        self.anchor_rect(id, self.popups.len())
    }
    /// Where the anchor node `id` of the popup at `index` is: its surface, and its border box in the surface's
    /// coordinates. `None` if it isn't shown, or is in that popup or a later one. For a node its row dropped, it is
    /// where the row's drop indicator is.
    fn anchor_rect(&self, id: NodeId, index: usize) -> Option<(Option<NodeId>, PhysicalRect)> {
        if !self.is_shown(id) {
            return None;
        }
        let id = self.shown_in_place_of(id)?;
        let top = self.top_of(id);
        let surface = match self.popup_index(top) {
            Some(top_index) if top_index < index => self.popup_surface(top_index),
            Some(_) => return None,
            None => None,
        };
        let scroll = self.region_from(id, ScrollRegion::default()).offset;
        Some((surface, self.nodes[id].area.border_rect().translate(scroll)))
    }
    /// Measures the popup `node`, at `index`, and resolves its anchor, keeping `prev`'s anchor if the anchor node isn't
    /// shown. An inline popup is measured in the space of its parent surface, and one on a surface of its own without
    /// a limit. `None` if the anchor can't be resolved and there is no `prev`.
    fn measure_popup(
        &mut self,
        node: NodeId,
        anchor: Anchor,
        inline: bool,
        index: usize,
        prev: Option<PopupPlacement>,
    ) -> Option<PopupPlacement> {
        let (parent, anchor_rect, side) = match anchor {
            Anchor::Node(id, side) => match self.anchor_rect(id, index) {
                Some((parent, rect)) => (parent, rect, side),
                None => prev.map(|prev| (prev.parent, prev.anchor_rect, prev.side))?,
            },
            Anchor::Rect(surface, rect) => (surface, rect, PopupSide::Below),
            Anchor::Center => (None, self.surface_bounds(None), PopupSide::Below),
        };
        let limit = if inline {
            self.surface_bounds(parent).size.into()
        } else {
            PhysicalSizeLimit::new(Limit::Unbounded, Limit::Unbounded)
        };
        let mut context = LayoutContext::new(self.scale, self.theme.clone());
        let units = self.units();
        let size = measure(&mut self.nodes, &self.children, node, limit, units, &mut context);
        Some(PopupPlacement {
            parent,
            anchor_rect,
            side,
            size,
        })
    }
    /// Lays out the popup at `index`: inline inside its parent surface, or filling its own surface. Tells the host if
    /// its placement changed.
    pub(crate) fn layout_popup(&mut self, index: usize) {
        let Popup {
            node,
            anchor,
            state,
            placement: prev,
            ..
        } = self.popups[index];
        let inline = state == PopupState::Inline;
        let mut placement = self
            .measure_popup(node, anchor, inline, index, Some(prev))
            .unwrap_or(prev);
        // On a surface that had to be less high, a menu has a scrollbar, and needs the width for it too.
        if let PopupState::Placed(rect) = state
            && rect.height() < placement.size.height
        {
            let limit = PhysicalSizeLimit::new(Limit::Unbounded, Limit::Max(rect.height()));
            let mut context = LayoutContext::new(self.scale, self.theme.clone());
            let units = self.units();
            let size = measure(&mut self.nodes, &self.children, node, limit, units, &mut context);
            placement.size.width = placement.size.width.max(size.width);
        }
        let rect = match state {
            PopupState::Inline if matches!(anchor, Anchor::Center) => {
                let bounds = self.surface_bounds(None);
                let size = placement.size.min(bounds.size);
                let offset = (bounds.size - size) / 2;
                PhysicalRect::new(bounds.origin + offset.to_vector(), size)
            }
            PopupState::Inline => placement.place_in(self.surface_bounds(placement.parent)),
            PopupState::Pending => PhysicalRect::from_size(placement.size),
            PopupState::Placed(rect) => PhysicalRect::from_size(rect.size),
        };
        let units = self.units();
        let mut context = LayoutContext::new(self.scale, self.theme.clone());
        frit_layout::layout(&mut self.nodes, &self.children, node, rect, units, &mut context);
        let popup = &mut self.popups[index];
        let moved = popup.announced && placement != popup.placement;
        popup.placement = placement;
        if moved {
            self.request_host(HostRequest::Popup(PopupEvent::Moved { popup: node, placement }));
        }
    }
    /// Stops showing the popup at `index`, after the popups opened from inside it, topmost first. Those are told they
    /// were dismissed, and so is the popup at `index` if `dismissed`.
    fn close_popup(&mut self, index: usize, dismissed: bool) {
        let node = self.popups[index].node;
        let mut closing = vec![node];
        for popup in &self.popups[index + 1..] {
            if popup.owner.is_some_and(|owner| closing.contains(&owner)) {
                closing.push(popup.node);
            }
        }
        for id in closing.into_iter().rev() {
            let Some(index) = self.popup_index(id) else {
                continue;
            };
            let popup = self.popups.remove(index);
            if popup.announced {
                self.request_host(HostRequest::Popup(PopupEvent::Closed { popup: id }));
            }
            self.leave_surface(id);
            self.give_back_focus(&popup);
            if (id != node || dismissed)
                && let Some(widget) = self.nodes.get_mut(id).and_then(|node| node.widget.as_mut())
            {
                // Events the widget queues run with the next events the host runs.
                self.deferred.current = Some(CurrentWidget::of(id, widget.as_ref()));
                widget.dismissed(&mut FocusContext::new(&mut self.deferred));
                self.deferred.current = None;
                let timers = std::mem::take(&mut self.deferred.timers);
                self.add_timers(timers);
            }
        }
        self.needs_redraw = true;
    }
    /// Stops showing every popup, topmost first, telling the host. For [`clear`](Self::clear).
    pub(crate) fn close_all_popups(&mut self) {
        for popup in std::mem::take(&mut self.popups).into_iter().rev() {
            if popup.announced {
                self.request_host(HostRequest::Popup(PopupEvent::Closed { popup: popup.node }));
            }
        }
        self.pointer_surface = None;
    }
    /// Stops showing the popups whose node was deleted, and those whose anchor node was, which are told they were
    /// dismissed, with the popups opened from inside them.
    pub(crate) fn forget_deleted_popups(&mut self) {
        let is_orphan = |gui: &Gui, popup: &Popup| {
            !gui.nodes.contains_key(popup.node)
                || matches!(popup.anchor, Anchor::Node(id, _) if !gui.nodes.contains_key(id))
        };
        while let Some(index) = self.popups.iter().position(|popup| is_orphan(self, popup)) {
            self.close_popup(index, true);
        }
    }
    /// What the popup `node` was placed against as of the last layout: a surface, and a rectangle in its coordinates.
    pub(crate) fn popup_anchor(&self, node: NodeId) -> Option<(Option<NodeId>, PhysicalRect)> {
        let placement = self.popups[self.popup_index(node)?].placement;
        Some((placement.parent, placement.anchor_rect))
    }
    /// After `popup` stops being shown, gives the focus back to the widget that had it before, if the focus was in the
    /// popup (or nowhere).
    pub(crate) fn give_back_focus(&mut self, popup: &Popup) {
        let focus_in_popup = self
            .focused
            .is_none_or(|id| !self.nodes.contains_key(id) || self.is_inside(id, popup.node));
        if focus_in_popup {
            let prev = popup.prev_focus.filter(|id| self.can_focus(*id));
            self.set_focus_state(prev, self.focus_visible);
        }
    }
}
