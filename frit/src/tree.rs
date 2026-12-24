//! Building and changing the tree: nodes, widgets, children and styles.

use std::{marker::PhantomData, rc::Rc};

use crate::{follow::Follower, *};

/// What runs after each layout for a node.
pub(crate) type AfterLayout = Rc<dyn Fn(&mut Gui)>;

/// What `Gui` keeps beside each node, other than its place in the tree: everything a node loses when it is deleted.
/// Add a map here, rather than to `Gui`, so that deleting a node can't forget it.
#[derive(Default)]
pub(crate) struct NodeTables {
    /// The surface of each node that has one.
    pub(crate) surfaces: SecondaryMap<NodeId, SurfaceRole>,
    /// The style lengths of each node that come from the theme's metrics.
    pub(crate) metric_styles: SecondaryMap<NodeId, MetricStyle>,
    /// The name of each node that has one of its own, which assistive technology reads.
    pub(crate) names: SecondaryMap<NodeId, String>,
    /// The commands of each node's context menu.
    pub(crate) context_menus: SecondaryMap<NodeId, Vec<CommandId>>,
    /// The nodes disabled themselves. Their descendants are disabled too.
    pub(crate) disabled: SecondaryMap<NodeId, ()>,
    /// The node that labels each node that has one, for assistive technology.
    pub(crate) labelled_by: SecondaryMap<NodeId, NodeId>,
    /// Each node's tooltip.
    pub(crate) tooltips: SecondaryMap<NodeId, String>,
    /// What each node that accepts drops accepts.
    pub(crate) drop_targets: SecondaryMap<NodeId, DropTarget>,
    /// When each widget's timer is due.
    pub(crate) timers: SecondaryMap<NodeId, web_time::Instant>,
    /// The sides of each node's surface that are left out, where it merges with a border it lies against. Worked out
    /// again before every layout.
    pub(crate) open_sides: SecondaryMap<NodeId, Sides>,
    /// What runs after each layout for each node that has something to do then.
    pub(crate) after_layout: SecondaryMap<NodeId, AfterLayout>,
    /// The functions that show the app's state in each node, in the order they were added.
    pub(crate) followers: SecondaryMap<NodeId, Vec<Follower>>,
}

impl NodeTables {
    /// Forgets everything kept for `node`.
    pub(crate) fn remove(&mut self, node: NodeId) {
        self.surfaces.remove(node);
        self.metric_styles.remove(node);
        self.names.remove(node);
        self.context_menus.remove(node);
        self.disabled.remove(node);
        self.labelled_by.remove(node);
        self.tooltips.remove(node);
        self.drop_targets.remove(node);
        self.timers.remove(node);
        self.open_sides.remove(node);
        self.after_layout.remove(node);
        self.followers.remove(node);
    }
    /// Forgets everything kept for every node.
    pub(crate) fn clear(&mut self) {
        self.surfaces.clear();
        self.metric_styles.clear();
        self.names.clear();
        self.context_menus.clear();
        self.disabled.clear();
        self.labelled_by.clear();
        self.tooltips.clear();
        self.drop_targets.clear();
        self.timers.clear();
        self.open_sides.clear();
        self.after_layout.clear();
        self.followers.clear();
    }
}

impl Gui {
    /// Whether `id` is shown: it exists and is the root, a popup, or a descendant of one. (It may still be hidden by
    /// its style or for lack of space.)
    pub(crate) fn is_shown(&self, id: NodeId) -> bool {
        let mut node = id;
        loop {
            if !self.nodes.contains_key(node) {
                return false;
            }
            if node == self.root
                || Some(node) == self.window_frame
                || self.popups.iter().any(|popup| popup.node == node)
            {
                return true;
            }
            match self.parents.get(node) {
                Some(parent) => node = *parent,
                None => return false,
            }
        }
    }
    /// Whether `id` or a node around it is hidden by its [`Visibility`], whether or not it was laid out since. (It may
    /// also be hidden for lack of space, which passes.)
    pub(crate) fn is_hidden(&self, id: NodeId) -> bool {
        std::iter::successors(Some(id), |node| self.parents.get(*node).copied()).any(|node| {
            let node = self.nodes.get(node);
            node.is_some_and(|node| node.style.visibility != Visibility::Visible)
        })
    }
    /// Whether `id` can have the keyboard focus: it is [focusable](Widget::focusable) and in the tree, and nothing
    /// hides it.
    pub(crate) fn can_focus(&self, id: NodeId) -> bool {
        self.is_focusable(id) && self.is_shown(id) && !self.is_hidden(id)
    }
    /// Whether `id` was shown by the last layout: it and everything around it are in the tree, and none is hidden.
    fn is_laid_out(&self, id: NodeId) -> bool {
        let around = std::iter::successors(Some(id), |node| self.parents.get(*node).copied());
        self.is_shown(id) && around.into_iter().all(|node| !self.nodes[node].area.hidden)
    }
    /// Runs the handlers of [`set_after_layout`](Self::set_after_layout) whose nodes are shown, outer nodes first. Those
    /// inside a node whose handler changed the layout wait for the next one, since where they are is about to change.
    pub(crate) fn run_after_layout(&mut self) {
        let depth = |node: NodeId| std::iter::successors(Some(node), |node| self.parents.get(*node).copied()).count();
        let mut nodes: Vec<(usize, NodeId)> = (self.tables.after_layout.keys())
            .map(|node| (depth(node), node))
            .collect();
        nodes.sort_by_key(|(depth, _)| *depth);
        let mut changed: Vec<NodeId> = Vec::new();
        for (_, node) in nodes {
            // One may have deleted or hidden another's node.
            if let Some(handler) = self.tables.after_layout.get(node).cloned()
                && self.is_laid_out(node)
                && !changed.iter().any(|outer| self.is_inside(node, *outer))
            {
                let needed_layout = std::mem::take(&mut self.needs_layout);
                handler(self);
                if self.needs_layout {
                    changed.push(node);
                }
                self.needs_layout |= needed_layout;
            }
        }
    }
    /// Runs `handler` at the end of every [`layout`](Self::layout) while `node` is shown, whether or not anything had
    /// to be laid out, so before every frame: after scrolling too. It replaces the node's handler, if it has one. Does
    /// nothing if the node has been deleted.
    ///
    /// For a widget whose nodes depend on where they are, such as a list that has rows only for the items in view.
    /// Where the handler changes the tree or scrolls, the tree is laid out again before it is drawn, and the handlers
    /// run again, up to a limit (those of nodes inside `node` only then), so a handler should change nothing once
    /// everything is as it should be. It runs often, so it should find that out quickly.
    pub fn set_after_layout<F>(&mut self, node: impl Into<NodeId>, handler: F)
    where
        F: Fn(&mut Gui) + 'static,
    {
        let node = node.into();
        if self.nodes.contains_key(node) {
            self.tables.after_layout.insert(node, Rc::new(handler));
            self.needs_redraw = true;
        }
    }
    /// Drops the references `Gui` keeps to nodes that were deleted or are no longer shown: popups, the pointer
    /// capture and the focus (also that of a node hidden by its [`Visibility`]), and deletes the commands of deleted
    /// owners.
    pub(crate) fn forget_hidden_nodes(&mut self) {
        self.forget_deleted_popups();
        self.forget_owned_commands();
        if self.captured.is_some_and(|node| !self.is_shown(node)) {
            self.captured = None;
        }
        if self
            .focused
            .is_some_and(|node| !self.is_shown(node) || self.is_hidden(node))
        {
            self.set_focus_state(None, self.focus_visible);
        }
    }

    /// The widget of `id`, or `None` if the node has been deleted.
    pub fn get_widget<W: Widget>(&self, id: WidgetId<W>) -> Option<&W> {
        self.nodes
            .get(id.into())
            .and_then(|node| node.widget.as_ref())
            .map(|widget| widget.as_any().downcast_ref().expect("WidgetId has incorrect type"))
    }
    /// The widget of `id` mutably, or `None` if the node has been deleted.
    ///
    /// This requests a redraw, since the widget may be changed. If the change can affect the widget's measured size,
    /// also call [`request_layout`](Self::request_layout).
    pub fn get_widget_mut<W: Widget>(&mut self, id: WidgetId<W>) -> Option<&mut W> {
        let widget = self
            .nodes
            .get_mut(id.into())
            .and_then(|node| node.widget.as_mut())
            .map(|widget| widget.as_any_mut().downcast_mut().expect("WidgetId has incorrect type"));
        if widget.is_some() {
            self.needs_redraw = true;
        }
        widget
    }
    /// The typed id of `node`, if its widget is a `W`, for code that finds a node in the tree. `None` if it is another
    /// widget or none, or if the node has been deleted.
    pub fn widget_id<W: Widget>(&self, node: impl Into<NodeId>) -> Option<WidgetId<W>> {
        let node = node.into();
        let widget = self.nodes.get(node)?.widget.as_ref()?;
        (widget.as_any().is::<W>()).then_some(WidgetId(node, PhantomData))
    }
    /// The text of `node`'s widget that a [`Document`] around it lets the user select, if it has some (see
    /// [`Widget::selectable_text`]).
    pub fn selectable_text(&self, node: impl Into<NodeId>) -> Option<&SelectableText> {
        self.nodes.get(node.into())?.widget.as_ref()?.selectable_text()
    }
    /// Creates a detached node holding `widget`. Builders use this, and then add the node's surface, metric style and
    /// name.
    #[must_use]
    pub(crate) fn create_widget<W: Widget>(&mut self, style: Style, widget: W) -> WidgetId<W> {
        WidgetId(self.nodes.insert(Node::new(style, Some(Box::new(widget)))), PhantomData)
    }
    /// Creates a detached container node. Builders use this.
    #[must_use]
    pub(crate) fn create_node(&mut self, style: Style) -> NodeId {
        self.nodes.insert(Node::new(style, None))
    }
    /// Gives a new node its children. Builders use this.
    ///
    /// # Panics
    ///
    /// Panics if `node` already has children, or a child already has a parent.
    pub(crate) fn set_node_children(&mut self, node: impl Into<NodeId>, children: Vec<NodeId>) {
        if !children.is_empty() {
            let node = node.into();
            assert!(
                !self.children.contains_key(node),
                "{node:?} already has children; set_node_children is only for new nodes"
            );
            for child in children.iter() {
                if let Some(parent) = self.parents.get(*child) {
                    panic!("{child:?} already has a parent ({parent:?}); a builder's children must be detached");
                }
                self.parents.insert(*child, node);
            }
            self.children.insert(node, children);
            self.request_layout(node);
        }
    }
    /// Destroys `node` and its whole subtree, detaching it from its parent first. A deleted popup stops being shown,
    /// and a deleted node loses the pointer capture.
    ///
    /// Ids for the deleted nodes become stale: accessors return `None` for them and `WidgetId` methods do nothing.
    pub fn delete(&mut self, node: impl Into<NodeId>) {
        let node = node.into();
        self.forget_tooltip_in(node);
        if let Some(parent) = self.parents.remove(node) {
            self.remove_child(parent, node);
        }
        self.delete_children(node);
        self.nodes.remove(node);
        self.tables.remove(node);
        self.forget_hidden_nodes();
    }
    /// Destroys every child of `parent`, and their subtrees.
    pub fn delete_children(&mut self, parent: impl Into<NodeId>) {
        let parent = parent.into();
        if let Some(children) = self.children.remove(parent) {
            for child in children {
                self.delete_children(child);
                self.parents.remove(child);
                self.nodes.remove(child);
                self.tables.remove(child);
            }
            self.request_layout(parent);
            self.forget_hidden_nodes();
        }
    }

    /// Appends `child` to `parent`'s children. If `child` already has a parent, it is moved.
    ///
    /// Does nothing if either node has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `child` is `parent` or one of its ancestors, since that would make a cycle.
    pub fn add_child(&mut self, parent: impl Into<NodeId>, child: impl Into<NodeId>) {
        self.attach(parent.into(), None, child.into());
    }
    /// Inserts `child` among `parent`'s children at `index`. If `child` already has a parent, it is moved; `index`
    /// counts the children without it.
    ///
    /// Does nothing if either node has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is greater than the number of children, or if `child` is `parent` or one of its ancestors,
    /// since that would make a cycle.
    pub fn insert_child(&mut self, parent: impl Into<NodeId>, index: usize, child: impl Into<NodeId>) {
        self.attach(parent.into(), Some(index), child.into());
    }
    /// Attaches `child` to `parent` at `index`, or last for `None`. See [`insert_child`](Self::insert_child).
    fn attach(&mut self, parent: NodeId, index: Option<usize>, child: NodeId) {
        if !self.nodes.contains_key(parent) || !self.nodes.contains_key(child) {
            return;
        }
        let count = self.children(parent).iter().filter(|c| **c != child).count();
        let index = index.unwrap_or(count);
        assert!(
            index <= count,
            "child index {index} is out of range for {parent:?}, which has {count} other children"
        );
        let mut ancestor = Some(parent);
        while let Some(node) = ancestor {
            assert!(
                node != child,
                "can't add {child:?} as a child of {parent:?}: it is that node or one of its ancestors"
            );
            ancestor = self.parents.get(node).copied();
        }
        if let Some(prev_parent) = self.parents.remove(child)
            && let Some(siblings) = self.children.get_mut(prev_parent)
        {
            siblings.retain(|c| *c != child);
            self.request_layout(prev_parent);
        }
        self.parents.insert(child, parent);
        let siblings = self.children.entry(parent).unwrap().or_default();
        siblings.insert(index, child);
        self.request_layout(parent);
        self.forget_hidden_nodes();
    }
    /// Detaches `child` from `parent`. The child stays allocated and can be attached again. If the child or one of its
    /// descendants had captured the pointer, the capture is released.
    pub fn remove_child(&mut self, parent: impl Into<NodeId>, child: impl Into<NodeId>) {
        let parent = parent.into();
        if let Some(children) = self.children.get_mut(parent) {
            let child = child.into();
            children.retain(|c| *c != child);
            self.parents.remove(child);
            self.request_layout(parent);
            self.forget_hidden_nodes();
        }
    }
    /// The children of `parent`, in order. Empty if it has none or has been deleted.
    pub fn children(&self, parent: impl Into<NodeId>) -> &[NodeId] {
        self.children.get(parent.into()).map_or(&[], Vec::as_slice)
    }
    /// The parent of `child`, or `None` if it is detached or is the top of the tree (the root, or a window's frame).
    pub fn parent(&self, child: impl Into<NodeId>) -> Option<NodeId> {
        self.parents.get(child.into()).copied()
    }

    /// The style of `node`, or `None` if it has been deleted.
    pub fn style(&self, node: impl Into<NodeId>) -> Option<&Style> {
        self.nodes.get(node.into()).map(|node| &node.style)
    }
    /// The surface `node` is drawn with, or `None` if it has none or has been deleted.
    pub fn surface(&self, node: impl Into<NodeId>) -> Option<SurfaceRole> {
        self.tables.surfaces.get(node.into()).copied()
    }
    /// Sets the surface `node` is drawn with: the theme draws it behind the node's content, over its border and
    /// padding, and its border becomes the node's border in layout. `None` removes it, leaving no border and drawing
    /// nothing. Requests layout. Does nothing if the node has been deleted.
    ///
    /// A container with a surface and no widget blocks pointer input to whatever is behind it.
    pub fn set_surface(&mut self, node: impl Into<NodeId>, surface: Option<SurfaceRole>) {
        let node = node.into();
        let Some(entry) = self.nodes.get_mut(node) else {
            return;
        };
        entry.border = surface.map_or(LogicalSideOffsets::zero(), |role| {
            framing::surface_border(&self.theme, role)
        });
        match surface {
            Some(role) => self.tables.surfaces.insert(node, role),
            None => self.tables.surfaces.remove(node),
        };
        self.request_layout(node);
    }
    /// Whether `node` is shown, and whether it takes up space when it isn't. `None` if it has been deleted.
    pub fn visibility(&self, node: impl Into<NodeId>) -> Option<Visibility> {
        self.nodes.get(node.into()).map(|node| node.style.visibility)
    }
    /// Shows or hides `node` and everything inside it, and requests layout. Hiding a node takes the keyboard focus from
    /// anything inside it, since the user couldn't see what the keys do. Does nothing if the node has been deleted.
    pub fn set_visibility(&mut self, node: impl Into<NodeId>, visibility: Visibility) {
        let node = node.into();
        if (self.nodes.get(node)).is_some_and(|node| node.style.visibility != visibility) {
            self.modify_style(node, |style| style.visibility = visibility);
        }
    }
    /// Changes the style of `node` in place, and requests layout. Does nothing if the node has been deleted.
    ///
    /// This is for a widget's own nodes, which its builder created. Apps place nodes with their builders' [`Builder`]
    /// methods, and show and hide them with [`set_visibility`](Self::set_visibility).
    pub fn modify_style<F>(&mut self, node: impl Into<NodeId>, f: F)
    where
        F: FnOnce(&mut Style),
    {
        let node = node.into();
        if let Some(entry) = self.nodes.get_mut(node) {
            f(&mut entry.style);
            let hidden = entry.style.visibility != Visibility::Visible;
            self.request_layout(node);
            if hidden {
                self.forget_hidden_nodes();
            }
        }
    }
    /// The area computed for `node` by the last layout, or `None` if it has been deleted.
    pub fn area(&self, node: impl Into<NodeId>) -> Option<&Area> {
        self.nodes.get(node.into()).map(|node| &node.area)
    }
}
