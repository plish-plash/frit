//! Context menus: the commands a node offers in a menu at the pointer or at the focused item.

use crate::*;

/// Where a context menu opens.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ContextMenuAt {
    /// Below `rect` on `surface` (the root's, or a popup's own), in its coordinates: the pointer, as a rectangle of one
    /// pixel.
    Rect(Option<NodeId>, PhysicalRect),
    /// Below the part of this node it reveals ([`Widget::reveal_rect`]), such as a list's current row: for the
    /// keyboard and assistive technology.
    Node(NodeId),
}

impl Gui {
    /// Gives `node` a context menu of `commands`, replacing the one it had; `[]` removes it. Nodes have none until
    /// this gives them one.
    ///
    /// The menu opens at the pointer when the secondary button is pressed over the node, or over a node inside it that
    /// has no context menu of its own and consumes the press (a widget, or a container with a
    /// [surface](SurfaceRole)), after the widgets' own handlers for the press have run, so a list selects the row
    /// clicked first. It opens below the focused widget's current item ([`Widget::reveal_rect`]) with the Menu key or
    /// Shift+F10 while the node or a widget inside it has the focus, unless the focused widget used the key, and from
    /// assistive technology's show context menu action on the node. Not while a modal popup is open that the node
    /// isn't in, nor while the node is disabled.
    ///
    /// Each item shows its command's icon, name and shortcut, and is enabled with it; a disabled command is shown
    /// disabled rather than left out, so the menu keeps its shape. A context menu is a shortcut for the pointer and
    /// the keyboard, never the only way to an action: its commands should also be on the item or in an action bar
    /// (DESIGN.md, principle 12), so a list view's selection actions aren't its context menu, which would repeat the
    /// bar beside it, until the app makes them one. A text field has a menu of its own (see [`TextField`]), which this
    /// replaces.
    ///
    /// The commands are deleted from the node's menu with the node, not from the `Gui`.
    pub fn set_context_menu(&mut self, node: impl Into<NodeId>, commands: impl IntoIterator<Item = CommandId>) {
        let node = node.into();
        let commands: Vec<CommandId> = commands.into_iter().collect();
        if commands.is_empty() {
            self.tables.context_menus.remove(node);
        } else if self.nodes.contains_key(node) {
            self.tables.context_menus.insert(node, commands);
        }
    }
    /// The commands of `node`'s context menu (see [`set_context_menu`](Self::set_context_menu)). Empty if it has
    /// none.
    pub fn context_menu(&self, node: impl Into<NodeId>) -> &[CommandId] {
        self.tables.context_menus.get(node.into()).map_or(&[], Vec::as_slice)
    }
    /// The nearest of `node` and its ancestors with a context menu, if it is enabled.
    pub(crate) fn context_menu_owner(&self, node: NodeId) -> Option<NodeId> {
        let mut next = Some(node);
        while let Some(id) = next {
            if self.tables.context_menus.contains_key(id) {
                return self.is_enabled(id).then_some(id);
            }
            next = self.parents.get(id).copied();
        }
        None
    }
    /// Whether `owner`'s context menu can open now: it is enabled, and not under a modal popup.
    pub(crate) fn takes_context_menu(&self, owner: NodeId) -> bool {
        let modal = self.popups.iter().rfind(|popup| popup.modal);
        self.is_enabled(owner) && modal.is_none_or(|popup| self.is_inside(owner, popup.node))
    }
    /// Opens `owner`'s context menu at `at`, as a modal popup, unless it has none or is under a modal popup.
    pub(crate) fn open_context_menu(&mut self, owner: NodeId, at: ContextMenuAt) {
        if !self.takes_context_menu(owner) {
            return;
        }
        let commands = self.context_menu(owner).to_vec();
        if commands.is_empty() {
            return;
        }
        let (surface, rect) = match at {
            ContextMenuAt::Rect(surface, rect) => (surface, rect),
            ContextMenuAt::Node(id) => match self.reveal_anchor(id) {
                Some(anchor) => anchor,
                None => return,
            },
        };
        let close = EventFn::new(|mut context: EventContext<PopupMenu>, ()| {
            let menu = context.widget();
            let gui = context.gui();
            gui.remove_popup(menu);
            gui.delete(menu);
        });
        let menu = PopupMenu::build_for_commands(self, &commands, close);
        self.add_popup_below(menu, surface, rect, true);
    }
}
