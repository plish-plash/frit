//! The shape of a tree view's items: which are inside which, which are expanded, and so which are shown, in what order.
//! It knows nothing of what the items are, or of rows.

use std::ops::Range;

use slotmap::{SlotMap, new_key_type};

new_key_type! {
    /// An item of a [`TreeView`](crate::TreeView), for as long as it is in the tree: it stays the same when the items
    /// around it change, or when it is [moved](crate::WidgetId::move_item), and isn't used again once the item is
    /// removed. It belongs to the tree that returned it, and says nothing in another one.
    pub struct TreeItemId;
}

struct Entry {
    parent: Option<TreeItemId>,
    children: Vec<TreeItemId>,
    expanded: bool,
    /// Whether the app said it has children that aren't in the tree yet.
    expects_children: bool,
}

/// Items inside items, and which of them are shown: those whose ancestors are all expanded.
#[derive(Default)]
pub(super) struct Outline {
    entries: SlotMap<TreeItemId, Entry>,
    top: Vec<TreeItemId>,
    /// The items shown, from the top.
    shown: Vec<TreeItemId>,
}

impl Outline {
    /// How many items there are, shown or not.
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn contains(&self, id: TreeItemId) -> bool {
        self.entries.contains_key(id)
    }
    /// The items inside `parent`, or at the top level for `None`.
    pub fn children(&self, parent: Option<TreeItemId>) -> &[TreeItemId] {
        match parent {
            Some(parent) => self.entries.get(parent).map_or(&[], |entry| &entry.children),
            None => &self.top,
        }
    }
    fn children_mut(&mut self, parent: Option<TreeItemId>) -> &mut Vec<TreeItemId> {
        match parent {
            Some(parent) => &mut self.entries[parent].children,
            None => &mut self.top,
        }
    }
    pub fn parent(&self, id: TreeItemId) -> Option<TreeItemId> {
        self.entries.get(id)?.parent
    }
    /// The items around `id`, nearest first.
    fn ancestors(&self, id: TreeItemId) -> impl Iterator<Item = TreeItemId> {
        std::iter::successors(self.parent(id), |id| self.parent(*id))
    }
    /// Whether `id` is `ancestor` or inside it.
    pub fn is_inside(&self, id: TreeItemId, ancestor: TreeItemId) -> bool {
        id == ancestor || self.ancestors(id).any(|id| id == ancestor)
    }
    /// How many items `id` is inside.
    pub fn level(&self, id: TreeItemId) -> usize {
        self.ancestors(id).count()
    }
    /// Where `id` is among the items with the same parent.
    pub fn position(&self, id: TreeItemId) -> Option<usize> {
        self.children(self.parent(id)).iter().position(|other| *other == id)
    }
    /// Whether `id` has children, or is said to.
    pub fn has_children(&self, id: TreeItemId) -> bool {
        (self.entries.get(id)).is_some_and(|entry| entry.expects_children || !entry.children.is_empty())
    }
    pub fn set_expects_children(&mut self, id: TreeItemId, expects_children: bool) {
        self.entries[id].expects_children = expects_children;
    }
    pub fn is_expanded(&self, id: TreeItemId) -> bool {
        self.entries.get(id).is_some_and(|entry| entry.expanded)
    }
    /// Whether the children of `parent` are shown, if it has any.
    fn shows_children(&self, parent: Option<TreeItemId>) -> bool {
        parent.is_none_or(|parent| self.is_expanded(parent) && self.is_shown(parent))
    }
    fn is_shown(&self, id: TreeItemId) -> bool {
        self.contains(id) && self.ancestors(id).all(|ancestor| self.is_expanded(ancestor))
    }
    /// The items shown, from the top.
    pub fn shown(&self) -> &[TreeItemId] {
        &self.shown
    }
    /// The index of `id` among the items shown.
    pub fn index(&self, id: TreeItemId) -> Option<usize> {
        // From the end, where items are added while a tree is filled.
        (self.is_shown(id)).then(|| self.shown.iter().rposition(|shown| *shown == id))?
    }
    /// `id` if it is shown, or else the nearest item around it that is. `None` if it was removed.
    pub fn nearest_shown(&self, id: TreeItemId) -> Option<TreeItemId> {
        if !self.contains(id) {
            return None;
        }
        // Everything inside the outermost collapsed item is hidden.
        let outermost = self
            .ancestors(id)
            .filter(|ancestor| !self.is_expanded(*ancestor))
            .last();
        Some(outermost.unwrap_or(id))
    }
    /// `id` and everything inside it, or with `shown`, only what shows while `id` does, in order.
    pub fn subtree(&self, id: TreeItemId, shown: bool) -> Vec<TreeItemId> {
        let mut items = Vec::new();
        let mut next = vec![id];
        while let Some(id) = next.pop() {
            items.push(id);
            if !shown || self.is_expanded(id) {
                next.extend(self.entries[id].children.iter().rev());
            }
        }
        items
    }

    /// Adds an item at `position` among the children of `parent`, which must be in the tree. It isn't among the items
    /// shown yet (see [`show`](Self::show)).
    pub fn insert(&mut self, parent: Option<TreeItemId>, position: usize) -> TreeItemId {
        let id = self.entries.insert(Entry {
            parent: None,
            children: Vec::new(),
            expanded: false,
            expects_children: false,
        });
        self.attach(id, parent, position);
        id
    }
    /// Puts `id` at `position` among the children of `parent`.
    pub fn attach(&mut self, id: TreeItemId, parent: Option<TreeItemId>, position: usize) {
        self.entries[id].parent = parent;
        self.children_mut(parent).insert(position, id);
        if let Some(parent) = parent {
            self.entries[parent].expects_children = false;
        }
    }
    /// Takes `id` from among the children of its parent, for [`attach`](Self::attach) to put elsewhere.
    pub fn detach(&mut self, id: TreeItemId) {
        self.children_mut(self.parent(id)).retain(|other| *other != id);
        self.entries[id].parent = None;
    }
    /// Removes `id` and everything inside it, once it isn't among the items shown, and returns what was removed.
    pub fn remove(&mut self, id: TreeItemId) -> Vec<TreeItemId> {
        let removed = self.subtree(id, false);
        self.detach(id);
        for id in &removed {
            self.entries.remove(*id);
        }
        removed
    }
    pub fn clear(&mut self) {
        *self = Outline::default();
    }
    /// Expands `id`. Returns where the items that show for it are among those shown, if any do.
    pub fn expand(&mut self, id: TreeItemId) -> Option<Range<usize>> {
        self.entries[id].expanded = true;
        let children = self.children(Some(id));
        self.show(*children.first()?, children.len())
    }
    /// Collapses `id`. Returns where the items that no longer show were among those shown, if any did.
    pub fn collapse(&mut self, id: TreeItemId) -> Option<Range<usize>> {
        let range = self
            .index(id)
            .map(|index| index + 1..index + self.subtree(id, true).len());
        self.entries[id].expanded = false;
        self.shown.drain(range.clone()?);
        range.filter(|range| !range.is_empty())
    }
    /// Adds `count` siblings from `id` on, and what shows inside them, to the items shown, if they should be. Returns
    /// where they are among them.
    pub fn show(&mut self, id: TreeItemId, count: usize) -> Option<Range<usize>> {
        let parent = self.parent(id);
        if !self.shows_children(parent) {
            return None;
        }
        let position = self.position(id)?;
        let siblings = self.children(parent);
        // After the sibling before it and everything that shows inside that, or else right after the parent.
        let after = match position.checked_sub(1) {
            Some(before) => {
                let mut last = siblings[before];
                while let Some(child) = (self.children(Some(last)).last()).filter(|_| self.is_expanded(last)) {
                    last = *child;
                }
                Some(last)
            }
            None => parent,
        };
        let start = after.and_then(|after| self.index(after)).map_or(0, |index| index + 1);
        let items: Vec<TreeItemId> = (siblings[position..position + count].iter())
            .flat_map(|id| self.subtree(*id, true))
            .collect();
        let range = start..start + items.len();
        self.shown.splice(start..start, items);
        Some(range)
    }
    /// Takes `id`, and everything that shows inside it, from the items shown. Returns where they were among them.
    pub fn hide(&mut self, id: TreeItemId) -> Option<Range<usize>> {
        let start = self.index(id)?;
        let range = start..start + self.subtree(id, true).len();
        self.shown.drain(range.clone());
        Some(range)
    }
}
