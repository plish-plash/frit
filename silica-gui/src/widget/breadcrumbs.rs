use crate::*;

/// A path, such as the folders from a drive to the one a file browser shows, as a row of joined segments: one for each
/// item, the last of which is the current item and has the selection color. Activating an earlier item goes back to
/// it: the items after it are removed, and the handler is called with its option.
///
/// When the row is too narrow for every item, the items after the first are dropped, nearest the first one first, and
/// an ellipsis segment after the first item lists them in a menu ([`Shrink::Drop`], [`MoreButton`]). The
/// first and the current item are always shown, and no item's text is shortened.
///
/// `T` is the app's own item type, as in a [`SegmentedControl`]. Create one with [`Breadcrumbs::builder`].
pub struct Breadcrumbs<T> {
    items: Vec<T>,
    labels: Vec<String>,
    /// A segment for each item, in order.
    pub(crate) segments: Vec<WidgetId<Button<Segment>>>,
    on_selected: EventFn<T, Self>,
}

impl<T: Clone + 'static> Breadcrumbs<T> {
    /// The name of the ellipsis segment, for assistive technology.
    const MORE: &str = "More";

    /// A builder for breadcrumbs named `name` showing `items`, each an option and the label of its segment, from the
    /// first (a drive or home folder) to the current item, which is the last.
    ///
    /// The name is what assistive technology reads for the breadcrumbs as a whole, such as "Location"; each segment is
    /// named by its label.
    pub fn builder<S>(name: &str, items: impl IntoIterator<Item = (T, S)>) -> BreadcrumbsBuilder<T>
    where
        S: Into<String>,
    {
        let (items, labels) = items.into_iter().map(|(item, label)| (item, label.into())).unzip();
        BreadcrumbsBuilder {
            node: NodeBuilder::new().name(name),
            items,
            labels,
        }
    }
}

/// Builds [`Breadcrumbs`]. Create one with [`Breadcrumbs::builder`].
///
/// The builder's style is the breadcrumbs'. The builder arranges the segments, which are joined in a row, so the
/// style's direction, cross alignment and gap are replaced.
///
/// ```no_run
/// # use silica_gui::*;
/// # use std::path::PathBuf;
/// # fn example(gui: &mut Gui) {
/// let folders = [("/", "Computer"), ("/home", "home"), ("/home/ada", "ada")];
/// Breadcrumbs::builder(
///     "Location",
///     folders.map(|(path, label)| (PathBuf::from(path), label)),
/// )
/// .build(gui, |_context, folder| {
///     println!("Go to {}", folder.display())
/// });
/// # }
/// ```
#[must_use]
pub struct BreadcrumbsBuilder<T> {
    node: NodeBuilder,
    items: Vec<T>,
    labels: Vec<String>,
}

impl<T: Clone + 'static> BreadcrumbsBuilder<T> {
    /// Creates the breadcrumbs, which call `on_selected` with the item the user goes back to.
    ///
    /// # Panics
    ///
    /// Panics if there are no items.
    pub fn build<F>(self, gui: &mut Gui, on_selected: F) -> WidgetId<Breadcrumbs<T>>
    where
        F: Fn(EventContext<Breadcrumbs<T>>, T) + 'static,
    {
        assert!(!self.items.is_empty(), "breadcrumbs need at least one item");
        let crumbs = self
            .node
            .modify_style(|style| {
                style.direction = Direction::Row;
                style.cross_align = Align::Stretch;
            })
            .build_widget(
                gui,
                Breadcrumbs {
                    items: self.items,
                    labels: self.labels,
                    segments: Vec::new(),
                    on_selected: EventFn::new(on_selected),
                },
            );
        crumbs.build_segments(gui);
        crumbs
    }
}
impl<T> Builder for BreadcrumbsBuilder<T> {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}

impl<T: 'static> Widget for Breadcrumbs<T> {
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(accessibility::accesskit::Role::Navigation);
    }
}

/// How the segment at `index` of `count` makes room: the first and last are always shown, and the others are dropped
/// nearest the first one first.
fn segment_shrink(index: usize, count: usize) -> Shrink {
    if index == 0 || index + 1 == count {
        Shrink::No
    } else {
        // Paths deeper than this drop the deepest of the rest in no particular order.
        Shrink::Drop(index.min(u8::MAX as usize) as u8)
    }
}

impl<T: Clone + 'static> WidgetId<Breadcrumbs<T>> {
    /// Replaces the segments with one for each item, and the ellipsis segment after the first.
    fn build_segments(&self, gui: &mut Gui) {
        let crumbs = *self;
        let Some(breadcrumbs) = gui.get_widget(crumbs) else {
            return;
        };
        let labels = breadcrumbs.labels.clone();
        let on_selected = breadcrumbs.on_selected.clone();
        gui.delete_children(crumbs);
        let count = labels.len();
        let mut segments = Vec::new();
        for (index, label) in labels.iter().enumerate() {
            let joined = Sides {
                left: index > 0,
                right: index + 1 < count,
                ..Sides::NONE
            };
            let on_selected = on_selected.clone();
            let segment = Button::segment_builder(label, joined)
                .toggled(index + 1 == count)
                .shrink(segment_shrink(index, count))
                .parent(crumbs)
                .build_action(gui, move |mut context| {
                    if let Some(item) = crumbs.go_back(context.gui(), index) {
                        context.executor().queue_from(crumbs, &on_selected, item);
                    }
                });
            segments.push(segment);
        }
        // Joined on both sides: it is shown only when items after the first are dropped, and the last never is.
        let more = MoreButton::builder(Breadcrumbs::<T>::MORE)
            .joined(Sides {
                left: true,
                right: true,
                ..Sides::NONE
            })
            .build(gui);
        gui.insert_child(crumbs, 1, more);
        if let Some(breadcrumbs) = gui.get_widget_mut(crumbs) {
            breadcrumbs.segments = segments;
        }
    }
    /// Goes back to the item at `index`, removing the items after it, and returns it. `None` if it is already the
    /// current item, or the breadcrumbs have been deleted.
    fn go_back(&self, gui: &mut Gui, index: usize) -> Option<T> {
        let breadcrumbs = gui.get_widget_mut(*self)?;
        if index + 1 >= breadcrumbs.items.len() {
            return None;
        }
        breadcrumbs.items.truncate(index + 1);
        breadcrumbs.labels.truncate(index + 1);
        let item = breadcrumbs.items[index].clone();
        // The segment activated, or the ellipsis that listed it, is deleted with the others, so its focus goes to the
        // new current item.
        let focused = gui.focused().is_some_and(|node| gui.children(*self).contains(&node));
        self.build_segments(gui);
        if focused && let Some(current) = gui.get_widget(*self).and_then(|crumbs| crumbs.segments.last().copied()) {
            gui.set_focus(current);
        }
        Some(item)
    }
    /// The items, from the first to the current one. Empty if the breadcrumbs have been deleted.
    pub fn items(&self, gui: &Gui) -> Vec<T> {
        gui.get_widget(*self)
            .map_or_else(Vec::new, |breadcrumbs| breadcrumbs.items.clone())
    }
    /// The current item, the last, or `None` if the breadcrumbs have been deleted.
    pub fn current(&self, gui: &Gui) -> Option<T> {
        gui.get_widget(*self)?.items.last().cloned()
    }
    /// Shows `items`, each an option and the label of its segment, from the first to the current item, in place of
    /// those shown, as when the user opens a folder. The handler isn't called: it is for the user's choices. Does
    /// nothing if the breadcrumbs have been deleted.
    ///
    /// # Panics
    ///
    /// Panics if there are no items.
    pub fn set_items<S>(&self, gui: &mut Gui, items: impl IntoIterator<Item = (T, S)>)
    where
        S: Into<String>,
    {
        let (items, labels): (Vec<T>, Vec<String>) =
            items.into_iter().map(|(item, label)| (item, label.into())).unzip();
        assert!(!items.is_empty(), "breadcrumbs need at least one item");
        let Some(breadcrumbs) = gui.get_widget_mut(*self) else {
            return;
        };
        breadcrumbs.items = items;
        breadcrumbs.labels = labels;
        self.build_segments(gui);
    }
}
