//! Frit describes its widgets to assistive technology, such as screen readers, through
//! [AccessKit](https://accesskit.dev). [`Gui::accessibility_tree`] builds an AccessKit tree from the widget tree, and
//! [`Gui::handle_accessibility_action`] performs the actions assistive technology requests. The host connects them to
//! the platform: `frit-winit` does this with `accesskit_winit`.
//!
//! Each node of the widget tree that is shown becomes an AccessKit node with the same id, under a node for the window.
//! Widgets fill in their role, state and actions in [`Widget::accessibility`]. Containers without a widget are
//! generic containers.
//!
//! # Names
//!
//! Every control needs a name that assistive technology can read. Frit makes sure it has one:
//!
//! - Buttons, tabs, check boxes and menu items without a name of their own are named after the text of the labels
//!   inside them.
//! - Check boxes are named by their label, which [`Button::checkbox_builder`](crate::Button::checkbox_builder) takes.
//! - Where there is no such text, the name is a required parameter: buttons with content of their own
//!   ([`Button::content_builder`](crate::Button::content_builder)), sliders and dropdowns take a name when their
//!   builder is created.

pub use accesskit;
use accesskit::{Action, ActionRequest, Node as AccessNode, NodeId as AccessId, Rect as AccessRect, Role, TreeId};
use slotmap::{Key, KeyData};

use crate::{popup::PopupState, render::ScrollRegion, *};

/// The AccessKit id of the node for the window, which holds the root and the popups. Ids of widget nodes are never
/// zero, since slotmap versions of occupied slots are odd.
const WINDOW: AccessId = AccessId(0);

/// The AccessKit id of a node.
pub fn access_id(id: NodeId) -> AccessId {
    AccessId(id.data().as_ffi())
}
/// A request to click `node`.
pub(crate) fn click(node: NodeId) -> ActionRequest {
    ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: access_id(node),
        data: None,
    }
}
/// The node of an AccessKit id. The node may not exist.
fn node_id(id: AccessId) -> NodeId {
    KeyData::from_ffi(id.0).into()
}

/// What [`Widget::accessibility`] gets besides its node: the widget's area, a way to convert its rectangles to the
/// bounds AccessKit expects, and a way to add nodes of its own as children, such as a text field's text runs.
pub struct AccessibilityContext<'a> {
    node: NodeId,
    area: &'a Area,
    offset: PhysicalVector,
    /// The nodes the widget added, each with where it goes among the node's children.
    children: Vec<(AccessId, AccessNode, Place)>,
}

/// Where a node that a widget added goes among the children of the widget's node.
#[derive(Clone, Copy)]
enum Place {
    Last,
    At(usize),
    /// It isn't one of them: the widget made it a child of another node it added.
    Elsewhere,
}

impl AccessibilityContext<'_> {
    /// The widget's area.
    pub fn area(&self) -> &Area {
        self.area
    }
    /// `rect`, in the same coordinates as [`area`](Self::area), as bounds for an AccessKit node: where it is shown,
    /// with scrolling applied.
    pub fn bounds(&self, rect: PhysicalRect) -> AccessRect {
        access_rect(rect.translate(self.offset))
    }
    /// The id that the child added as the `index`th by [`add_child`](Self::add_child) has, or will have. Widgets need
    /// it to refer to their children before adding them, as a text field's selection refers to its text runs.
    pub fn child_id(&self, index: usize) -> AccessId {
        // Widget nodes have the slotmap key as their id, whose version (the high half) is always odd. Children keep
        // the widget's slot index in the low half and an even number in the high half, so the two never collide.
        let slot = self.node.data().as_ffi() & 0xffff_ffff;
        AccessId(slot | (((index as u64 + 1) * 2) << 32))
    }
    /// The index of a child added with [`add_child`](Self::add_child), counting only those, from its id, or `None` if the id isn't one of a
    /// child added this way. Widgets use it to find which of their children an action is for.
    pub fn child_index(id: AccessId) -> Option<usize> {
        let high = id.0 >> 32;
        (high >= 2 && high.is_multiple_of(2)).then(|| (high / 2 - 1) as usize)
    }
    /// Adds `node` as the next child of the widget's node, after the nodes of its children in the tree, and returns
    /// its id.
    pub fn add_child(&mut self, node: AccessNode) -> AccessId {
        self.push(node, Place::Last)
    }
    /// Adds `node` as [`add_child`](Self::add_child) does, but as the `index`th child of the widget's node, before the
    /// children that are there by then: those of the widget's children in the tree that are shown, and what was added
    /// before. A paragraph puts its text between its links with it.
    ///
    /// # Panics
    ///
    /// Panics if `index` is greater than the number of children by then, once the widget returns.
    pub fn insert_child(&mut self, index: usize, node: AccessNode) -> AccessId {
        self.push(node, Place::At(index))
    }
    /// Adds `node` without making it a child of the widget's node, and returns its id, which counts as an added child's
    /// does ([`child_id`](Self::child_id)). Make it a child of another node, such as the text of a paragraph between two
    /// links of its text runs, before adding that one: AccessKit needs every node to have a parent.
    pub fn add_node(&mut self, node: AccessNode) -> AccessId {
        self.push(node, Place::Elsewhere)
    }
    fn push(&mut self, node: AccessNode, place: Place) -> AccessId {
        let id = self.child_id(self.children.len());
        self.children.push((id, node, place));
        id
    }
}

/// The text that a node of the kinds that show text adds to the name of what it is inside.
fn label_text(node: &AccessNode) -> Option<&str> {
    match node.role() {
        Role::Label => node.value(),
        Role::Link => node.label(),
        _ => None,
    }
}

/// Roles whose name, when they have none of their own, is the text inside them.
fn named_by_content(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::DefaultButton
            | Role::CheckBox
            | Role::RadioButton
            | Role::Tab
            | Role::MenuItem
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
            | Role::Switch
            | Role::ListBoxOption
            | Role::TreeItem
            | Role::Row
            | Role::GridCell
            | Role::Heading
    )
}

impl Gui {
    /// The name `node` has of its own, which assistive technology reads for it: the name its builder took, such as a
    /// text field's or a slider's. `None` for a node without one, such as a button, which is named by its label, or
    /// if the node has been deleted.
    pub fn name(&self, node: impl Into<NodeId>) -> Option<&str> {
        self.tables.names.get(node.into()).map(String::as_str)
    }
    /// Gives `node` a name of its own, replacing the one it had, and requests a redraw, so assistive technology hears
    /// of it. Does nothing if the node has been deleted. A name can be replaced but not removed, so a control whose
    /// builder required one keeps one.
    ///
    /// Builders set the name they take with [`NodeBuilder::name`]; this is for widgets whose name changes, such as a
    /// group box whose title changes.
    pub fn set_name(&mut self, node: impl Into<NodeId>, name: &str) {
        let node = node.into();
        if self.nodes.contains_key(node) && self.name(node) != Some(name) {
            self.tables.names.insert(node, name.to_string());
            self.needs_redraw = true;
        }
    }
    /// The node that labels `node` for assistive technology, if one does (see
    /// [`set_labelled_by`](Self::set_labelled_by)).
    pub fn labelled_by(&self, node: impl Into<NodeId>) -> Option<NodeId> {
        self.tables.labelled_by.get(node.into()).copied()
    }
    /// Tells assistive technology that `label`, a node showing text, labels `node`, such as a form's label for its
    /// control. Does nothing if either node has been deleted.
    pub fn set_labelled_by(&mut self, node: impl Into<NodeId>, label: impl Into<NodeId>) {
        let (node, label) = (node.into(), label.into());
        if self.nodes.contains_key(node) && self.nodes.contains_key(label) {
            self.tables.labelled_by.insert(node, label);
            self.needs_redraw = true;
        }
    }
    /// The whole accessibility tree, for the host to give to AccessKit: after each frame, and when AccessKit asks for
    /// the initial tree.
    ///
    /// Bounds are in physical pixels, in the coordinates of [`set_root_area`](Self::set_root_area), with scrolling
    /// applied, and the position of a popup on a surface of its own added. The whole tree is built each time; sending
    /// only what changed is a later optimization.
    pub fn accessibility_tree(&self) -> accesskit::TreeUpdate {
        let mut nodes = Vec::new();
        let mut window = AccessNode::new(Role::Window);
        window.set_bounds(access_rect(self.layout_area));
        // Popups waiting for a surface of their own aren't shown yet.
        let popups = self.popups.iter().filter(|popup| popup.state != PopupState::Pending);
        let tops = std::iter::once(self.top_node()).chain(popups.map(|popup| popup.node));
        for top in tops {
            // A popup on a surface of its own is placed relative to the root's.
            let base = ScrollRegion {
                clip: None,
                offset: self.surface_origin(self.top_surface(top)),
            };
            if let Some((child, _)) = self.access_node(top, base, &mut nodes) {
                window.push_child(child);
            }
        }
        nodes.push((WINDOW, window));
        // Text can be selected in nodes that were hidden since, and AccessKit needs what a selection refers to.
        let is_shown = |position: &accesskit::TextPosition| nodes.iter().any(|(id, _)| *id == position.node);
        let hidden: Vec<usize> = (nodes.iter().enumerate())
            .filter(|(_, (_, node))| {
                let selection = node.text_selection();
                selection.is_some_and(|selection| !is_shown(&selection.anchor) || !is_shown(&selection.focus))
            })
            .map(|(index, _)| index)
            .collect();
        for index in hidden {
            nodes[index].1.clear_text_selection();
        }
        // AccessKit panics if the focus isn't in the tree, as it isn't while the popup it is in waits for a surface.
        let focus = self
            .focused
            .filter(|id| self.is_focusable(*id) && self.is_shown(*id))
            .map(access_id)
            .filter(|focus| nodes.iter().any(|(id, _)| id == focus))
            .unwrap_or(WINDOW);
        let mut tree = accesskit::TreeInfo::new(WINDOW);
        tree.toolkit_name = Some("frit".to_string());
        tree.toolkit_version = Some(env!("CARGO_PKG_VERSION").to_string());
        accesskit::TreeUpdate {
            nodes,
            tree: Some(tree),
            tree_id: TreeId::ROOT,
            focus,
        }
    }
    /// Adds the AccessKit nodes for `id` and its subtree to `nodes`, and returns the id of `id`'s node and the text of
    /// the labels in the subtree. Nodes that aren't visible are left out.
    fn access_node(
        &self,
        id: NodeId,
        region: ScrollRegion,
        nodes: &mut Vec<(AccessId, AccessNode)>,
    ) -> Option<(AccessId, String)> {
        let node = self.nodes.get(id)?;
        if node.area.hidden || node.style.visibility != Visibility::Visible {
            return None;
        }
        if let Some(text) = node.widget.as_ref().and_then(|widget| widget.selectable_text()) {
            text.forget_runs();
        }
        let mut access = AccessNode::new(Role::GenericContainer);
        access.set_bounds(access_rect(node.area.content_rect.translate(region.offset)));
        if let Some(tooltip) = self.tables.tooltips.get(id) {
            access.set_description(tooltip.as_str());
        }
        if let Some(name) = self.tables.names.get(id) {
            access.set_label(name.as_str());
        }
        if let Some(label) = self.tables.labelled_by.get(id)
            && self.nodes.contains_key(*label)
        {
            access.push_labelled_by(access_id(*label));
        }
        // The text in each child, in the order of the children.
        let mut text = Vec::new();
        let child_region = Gui::child_region(node, region);
        for child in self.children.get(id).into_iter().flatten() {
            if let Some((child_id, child_text)) = self.access_node(*child, child_region, nodes) {
                access.push_child(child_id);
                text.push(child_text);
            }
        }
        if let Some(widget) = node.widget.as_ref() {
            if widget.focusable() {
                access.add_action(Action::Focus);
            }
            let mut context = AccessibilityContext {
                node: id,
                area: &node.area,
                offset: region.offset,
                children: Vec::new(),
            };
            widget.accessibility(&mut access, &mut context);
            // A disabled widget can't be operated, so it offers no actions, whatever it declared.
            if !self.is_enabled(id) {
                access.set_disabled();
                access.clear_actions();
            }
            if !context.children.is_empty() {
                let mut children = access.children().to_vec();
                for (child_id, child, place) in context.children {
                    let index = match place {
                        Place::Last => Some(children.len()),
                        Place::At(index) => Some(index),
                        Place::Elsewhere => None,
                    };
                    if let Some(index) = index {
                        children.insert(index, child_id);
                        text.insert(index, label_text(&child).unwrap_or_default().to_string());
                    }
                    nodes.push((child_id, child));
                }
                access.set_children(children);
            }
            if let Some(text) = widget.selectable_text() {
                text.join_lines(nodes);
            }
        }
        if self.tables.context_menus.contains_key(id) && self.is_enabled(id) {
            access.add_action(Action::ShowContextMenu);
        }
        if access.is_hidden() {
            text.clear();
        } else if let Some(value) = label_text(&access) {
            text.insert(0, value.to_string());
        }
        // The parts of a paragraph have their own spaces, and so do those of one that is a heading.
        let text = if matches!(access.role(), Role::Paragraph | Role::Heading) {
            text.concat()
        } else {
            text.retain(|text| !text.is_empty());
            text.join(" ")
        };
        if access.label().is_none() && named_by_content(access.role()) && !text.is_empty() {
            access.set_label(text.clone());
        }
        let access_id = access_id(id);
        nodes.push((access_id, access));
        Some((access_id, text))
    }

    /// Performs an action that assistive technology requested, and returns the events it raised. Run them with
    /// [`EventExecutor::execute`], as for input.
    ///
    /// [`Focus`](Action::Focus) focuses a focusable widget, and [`ShowContextMenu`](Action::ShowContextMenu) opens a
    /// node's context menu ([`Gui::set_context_menu`]); other actions go to the widget (see
    /// [`Widget::accessibility_action`]). Requests for nodes that no longer exist, or are disabled, are ignored.
    pub fn handle_accessibility_action(&mut self, request: &ActionRequest) -> EventExecutor {
        let id = node_id(request.target_node);
        let mut executor = EventExecutor::new();
        let focus_within = self.focus_ancestors().contains(&id);
        if !self.is_enabled(id) {
            // Disabled widgets offer no actions; a request may still arrive from an older tree.
        } else if request.action == Action::Focus {
            self.set_focus(id);
        } else if request.action == Action::ShowContextMenu && self.tables.context_menus.contains_key(id) {
            // Below the focused item if the focus is inside the node, as from the keyboard.
            let at = self.focused.filter(|_| focus_within).unwrap_or(id);
            executor.queue_context_menu(id, crate::context_menu::ContextMenuAt::Node(at));
        } else if let Some(node) = self.nodes.get_mut(id)
            && let Some(widget) = node.widget.as_mut()
        {
            executor.current = Some(CurrentWidget::of(id, widget.as_ref()));
            widget.accessibility_action(
                request,
                &mut InputContext::new(&node.area, &mut executor, &self.theme, focus_within),
            );
            executor.current = None;
        }
        executor.take_events(&mut self.deferred);
        executor.apply_requests(self);
        executor
    }
}

fn access_rect(rect: PhysicalRect) -> AccessRect {
    AccessRect::new(
        rect.min_x() as f64,
        rect.min_y() as f64,
        rect.max_x() as f64,
        rect.max_y() as f64,
    )
}
