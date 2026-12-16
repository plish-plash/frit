//! What a row that is too narrow drops ([`Shrink::Drop`]): what each widget becomes in the menu of the dropped ones
//! (a [`MoreButton`]'s), and what stands for it while it isn't shown.

use crate::*;

/// What a widget becomes in a [`MoreButton`]'s menu while its row drops it (see [`Widget::when_dropped`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhenDropped {
    /// It isn't in the menu, so it can't be reached until the row is wide enough. Nothing else can stand for a control
    /// that isn't an action: a setting is never an item in a menu (DESIGN.md, principle 12). Put such controls in a
    /// [popover](PopoverButton), or don't let their row drop them.
    Unlisted,
    /// An item with the widget's accessible name, which does what activating the widget does: it performs its
    /// [`Click`](accessibility::accesskit::Action::Click) action ([`Widget::accessibility_action`]).
    Activate,
    /// An item for each of these commands, with its icon, name and shortcut.
    Commands(Vec<CommandId>),
}

impl Gui {
    /// The drop indicator shown in `row` ([`Shrink::DropIndicator`]), while the row drops some of its other children.
    fn shown_indicator(&self, row: NodeId) -> Option<NodeId> {
        self.children(row).iter().copied().find(|child| {
            let node = &self.nodes[*child];
            node.style.shrink == Shrink::DropIndicator && !node.area.dropped && !node.area.hidden
        })
    }
    /// The outermost of `id` and its ancestors that its row dropped, with the row, as of the last layout.
    fn dropped_around(&self, id: NodeId) -> Option<(NodeId, NodeId)> {
        let mut found = None;
        let mut node = id;
        while let Some(parent) = self.parents.get(node).copied() {
            if self.nodes[node].area.dropped {
                found = Some((node, parent));
            }
            node = parent;
        }
        found
    }
    /// What shows where `id` is: `id` itself, or if its row dropped it, the row's drop indicator, such as a
    /// [`MoreButton`]. `None` if it is dropped from a row without one.
    pub(crate) fn shown_in_place_of(&self, id: NodeId) -> Option<NodeId> {
        match self.dropped_around(id) {
            None => Some(id),
            Some((_, row)) => self.shown_indicator(row),
        }
    }
    /// After a layout, if the focused widget's row dropped it, moves the focus to the row's drop indicator. If the
    /// indicator itself had the focus, and isn't shown any more, moves it to the last widget in the row, next to which
    /// the indicator usually was.
    pub(crate) fn keep_focus_shown(&mut self) {
        let Some((dropped, row)) = self.focused.and_then(|focused| self.dropped_around(focused)) else {
            return;
        };
        let next = if let Some(indicator) = self.shown_indicator(row) {
            self.focusable_in(indicator).first().copied()
        } else if self.nodes[dropped].style.shrink == Shrink::DropIndicator {
            self.focusable_in(row).last().copied()
        } else {
            None
        };
        if next.is_some() {
            self.set_focus_state(next, self.focus_visible);
        }
    }
    /// The children that the row `indicator` is in dropped in the last layout and a menu can offer, in order, and what
    /// each is there.
    pub(crate) fn dropped_beside(&self, indicator: NodeId) -> Vec<(NodeId, WhenDropped)> {
        let mut dropped = Vec::new();
        let Some(row) = self.parents.get(indicator).copied() else {
            return dropped;
        };
        for child in self.children(row) {
            let node = &self.nodes[*child];
            if !node.area.dropped || node.style.shrink == Shrink::DropIndicator {
                continue;
            }
            match node.widget.as_ref().map(|widget| widget.when_dropped()) {
                Some(WhenDropped::Unlisted) | None => {
                    if cfg!(debug_assertions) && self.has_control(*child) {
                        log::warn!("the row dropped {child:?}, which its menu can't offer, so it can't be reached");
                    }
                }
                Some(when_dropped) => dropped.push((*child, when_dropped)),
            }
        }
        dropped
    }
    /// Whether `id` or a node inside it is focusable, whether or not it is shown.
    fn has_control(&self, id: NodeId) -> bool {
        let widget = self.nodes[id].widget.as_ref();
        widget.is_some_and(|widget| widget.focusable())
            || self.children(id).iter().any(|child| self.has_control(*child))
    }
    /// The name assistive technology reads for a control that is named by its own name or by the labels in it.
    pub(crate) fn name_or_text(&self, id: NodeId) -> String {
        if let Some(name) = self.name(id) {
            return name.to_string();
        }
        let widget = self.nodes.get(id).and_then(|node| node.widget.as_ref());
        if let Some(label) = widget.and_then(|widget| widget.as_any().downcast_ref::<Label>()) {
            return label.text();
        }
        let texts: Vec<String> = (self.children(id).iter())
            .map(|child| self.name_or_text(*child))
            .filter(|text| !text.is_empty())
            .collect();
        texts.join(" ")
    }
}
