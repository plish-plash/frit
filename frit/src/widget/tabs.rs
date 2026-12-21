use std::{marker::PhantomData, rc::Rc};

use crate::*;

/// A tab bar on top of a panel: each tab shows a page of related controls in the panel, and one tab is active.
///
/// Create one with [`TabView::builder`], which gives each tab its own page and switches between them itself, or with
/// [`TabView::event_builder`], whose tabs share one content and call a handler, which updates the content, when the
/// user selects one. From the keyboard, the tab bar is a single stop for Tab, and the arrow keys select the previous or
/// next tab.
///
/// The tabs sit directly on the panel, and are drawn after it, so the active tab's look covers the panel's top border
/// beneath it (see [`VisualRole::BUTTON_TAB`]). When the tab view is too narrow for them, the longest tabs are
/// [squeezed](Shrink::Squeeze), their labels ending in an ellipsis.
///
/// Tabs can be added, removed and renamed while the tab view is shown, through its [`WidgetId`]. It always has at least
/// one, so an app whose last tab is closed puts something else in the tab view's place, which says what to do next.
///
/// `M` is what the tabs show, [`PageTabs`] or [`EventTabs`], so each kind has the right methods on its [`WidgetId`].
pub struct TabView<M = PageTabs> {
    /// The node the tabs are in.
    bar: NodeId,
    /// The node the pages or the shared content are in.
    panel: NodeId,
    /// The tabs. Set when the tab view is built, since the group's handler needs the tab view's id.
    group: Option<Rc<ExclusiveGroup<Tab>>>,
    /// The page of each tab, if the tab view switches pages itself. Empty if the tabs share one content.
    pages: Vec<NodeId>,
    mode: PhantomData<M>,
}

/// A [`TabView`] that gives each tab a page of its own and switches between them itself.
pub struct PageTabs;
/// A [`TabView`] whose tabs share one content, and call a handler when selected.
pub struct EventTabs;

impl TabView<PageTabs> {
    /// A builder for a tab view with no tabs yet, which gives each tab a page of its own and shows the active tab's
    /// page. Add tabs with [`page`](TabViewBuilder::<PageTabs>::page).
    pub fn builder() -> TabViewBuilder<PageTabs> {
        TabViewBuilder::new(None)
    }
}
impl TabView<EventTabs> {
    /// A builder for a tab view with no tabs yet, whose tabs share `content`. Selecting a tab calls the handler given
    /// to its `build`, which updates the content. Add tabs with
    /// [`tab`](TabViewBuilder::<EventTabs>::tab).
    pub fn event_builder(content: impl Into<NodeId>) -> TabViewBuilder<EventTabs> {
        TabViewBuilder::new(Some(content.into()))
    }
}

/// Shows the page at `index` of `pages`, if there are any, and hides the others.
fn show_page(gui: &mut Gui, pages: &[NodeId], index: usize) {
    for (page_index, page) in pages.iter().enumerate() {
        // Hidden pages keep their space, so the panel is as large as the largest page, and doesn't change size when the
        // tab changes.
        let visibility = if page_index == index {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        gui.set_visibility(*page, visibility);
    }
}

impl<M: 'static> Widget for TabView<M> {
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn framing(&self) -> Framing {
        Framing::Attached
    }
}
impl<M: 'static> WidgetId<TabView<M>> {
    /// The tabs, or `None` if the tab view has been deleted.
    fn group(&self, gui: &Gui) -> Option<Rc<ExclusiveGroup<Tab>>> {
        gui.get_widget(*self)?.group.clone()
    }
    /// The tab at `index`, or `None` if the tab view has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    fn tab(&self, gui: &Gui, index: usize) -> Option<WidgetId<Button<Tab>>> {
        let tabs = self.group(gui)?.buttons();
        assert!(
            index < tabs.len(),
            "tab index {index} is out of range for {} tabs",
            tabs.len()
        );
        Some(tabs[index])
    }
    /// Makes the tab at `index`, which is in range, active and shows its page.
    fn show(&self, gui: &mut Gui, index: usize) {
        let Some(view) = gui.get_widget(*self) else {
            return;
        };
        let (group, pages) = (view.group.clone(), view.pages.clone());
        if let Some(group) = group {
            group.select(gui, index);
            // Hiding a page takes the focus from it, so it moves to the tab: the keyboard stays where the user was.
            let leaves_page = std::iter::successors(gui.focused(), |node| gui.parent(*node)).any(|node| {
                pages
                    .iter()
                    .enumerate()
                    .any(|(other, page)| other != index && *page == node)
            });
            if leaves_page && let Some(tab) = group.buttons().get(index) {
                gui.set_focus(*tab);
            }
        }
        show_page(gui, &pages, index);
    }
    /// Adds a tab at `index`, which is off.
    fn add_tab(&self, gui: &mut Gui, index: usize, label: &str) {
        let Some(view) = gui.get_widget(*self) else {
            return;
        };
        let bar = view.bar;
        if let Some(group) = view.group.clone() {
            let tab = Button::tab_builder(label).build(gui, &group, index);
            gui.insert_child(bar, index, tab);
        }
    }
    /// How many tabs there are. `0` if the tab view has been deleted.
    pub fn tab_count(&self, gui: &Gui) -> usize {
        self.group(gui).map_or(0, |group| group.buttons().len())
    }
    /// The index of the active tab. `None` if the tab view has been deleted.
    pub fn selected_index(&self, gui: &Gui) -> Option<usize> {
        self.group(gui)?.selected(gui)
    }
    /// Makes the tab at `index` active and shows its page, without calling the handler. If the keyboard focus was in
    /// the page that is hidden, it moves to the tab. Does nothing if the tab view has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn set_selected_index(&self, gui: &mut Gui, index: usize) {
        if self.tab(gui, index).is_some() {
            self.show(gui, index);
        }
    }
    /// The label of the tab at `index`. This is the whole label, even where the tab shortens it. Empty if the tab view
    /// has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn tab_label(&self, gui: &Gui, index: usize) -> String {
        self.tab(gui, index)
            .and_then(|tab| tab.text_label(gui))
            .map(|label| label.text(gui))
            .unwrap_or_default()
    }
    /// Replaces the label of the tab at `index`, such as when the document it shows is renamed. Does nothing if the tab
    /// already shows `label`, so an app can set it from its state in every frame without laying out again, or if the
    /// tab view has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn set_tab_label(&self, gui: &mut Gui, index: usize, label: &str) {
        if let Some(text) = self.tab(gui, index).and_then(|tab| tab.text_label(gui)) {
            text.set_text(gui, label);
        }
    }
    /// Removes the tab at `index`, moving the tabs after it back, and deletes its page if it has one of its own. To
    /// keep the page's node, detach it first ([`Gui::remove_child`]).
    ///
    /// The active tab stays active. If it is the one removed, the tab after it becomes active, or the one before it if
    /// it was the last. The handler isn't called, since it is for the user's choices, so an app whose tabs share one
    /// content updates it for the [`selected_index`](Self::selected_index) afterwards. If the keyboard focus was on the
    /// tab or in its page, it moves to the active tab. Events that are queued, such as a field in the page committing
    /// what was typed in it, run before the page is deleted.
    ///
    /// Does nothing if the tab view has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range, or if it is the only tab: delete the tab view, or put something else in its
    /// place, instead.
    pub fn remove_tab(&self, gui: &mut Gui, index: usize) {
        let (Some(tab), Some(group)) = (self.tab(gui, index), self.group(gui)) else {
            return;
        };
        assert!(self.tab_count(gui) > 1, "a tab view needs at least one tab");
        let page = gui.get_widget_mut(*self).and_then(|view| {
            let has_page = index < view.pages.len();
            has_page.then(|| view.pages.remove(index))
        });
        // An app that detached the page keeps it.
        let page = page.filter(|page| gui.get_widget(*self).map(|view| view.panel) == gui.parent(*page));
        let focused = std::iter::successors(gui.focused(), |node| gui.parent(*node))
            .any(|node| node == tab.into() || Some(node) == page);
        group.remove(gui, index);
        let active = group.selected(gui).unwrap_or(index.min(group.buttons().len() - 1));
        self.show(gui, active);
        if focused {
            gui.set_focus(group.buttons()[active]);
        }
        gui.delete(tab);
        if let Some(page) = page
            && let Some(panel) = gui.parent(page)
        {
            gui.remove_child(panel, page);
            gui.delete_after_events(page);
        }
    }
}
impl WidgetId<TabView<PageTabs>> {
    /// Adds a tab with a text label at `index`, moving the tabs after it along, which shows `page` when it is active.
    /// The active tab stays active: to show the new one, [select](Self::set_selected_index) it.
    ///
    /// The page must be detached; it is deleted with the tab view or its tab. Does nothing if the tab view has been
    /// deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is greater than the number of tabs, or if the page already has a parent.
    pub fn insert_page(&self, gui: &mut Gui, index: usize, label: &str, page: impl Into<NodeId>) {
        let page = page.into();
        if let Some(parent) = gui.parent(page) {
            panic!("{page:?} already has a parent ({parent:?}); a tab view's pages must be detached");
        }
        let (count, selected) = (self.tab_count(gui), self.selected_index(gui));
        let Some(view) = gui.get_widget_mut(*self) else {
            return;
        };
        assert!(index <= count, "tab index {index} is out of range for {count} tabs");
        view.pages.insert(index, page);
        let panel = view.panel;
        gui.insert_child(panel, index, page);
        self.add_tab(gui, index, label);
        if let Some(selected) = selected {
            self.show(gui, if selected < index { selected } else { selected + 1 });
        }
    }
}
impl WidgetId<TabView<EventTabs>> {
    /// Adds a tab with a text label at `index`, moving the tabs after it along. The active tab stays active: to make
    /// the new one active, [select](Self::set_selected_index) it. Does nothing if the tab view has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is greater than the number of tabs.
    pub fn insert_tab(&self, gui: &mut Gui, index: usize, label: &str) {
        if gui.get_widget(*self).is_none() {
            return;
        }
        let count = self.tab_count(gui);
        assert!(index <= count, "tab index {index} is out of range for {count} tabs");
        self.add_tab(gui, index, label);
    }
}

/// Builds a [`TabView`]. Create one with [`TabView::builder`] or [`TabView::event_builder`].
///
/// The builder's style is the tab view's, the node placed in the parent. The builder arranges the tab bar and the panel
/// inside it, so the style's direction is replaced. The panel grows to fill the tab view below the tab bar.
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui, general: NodeId, appearance: NodeId) -> WidgetId<TabView> {
/// TabView::builder()
///     .page("General", general)
///     .page("Appearance", appearance)
///     .build(gui)
/// # }
/// ```
#[must_use]
pub struct TabViewBuilder<M> {
    node: NodeBuilder,
    labels: Vec<String>,
    pages: Vec<NodeId>,
    /// The content the tabs share, for a tab view built with [`TabView::event_builder`].
    content: Option<NodeId>,
    selected: usize,
    mode: PhantomData<M>,
}

impl<M: 'static> TabViewBuilder<M> {
    fn new(content: Option<NodeId>) -> Self {
        TabViewBuilder {
            node: NodeBuilder::new(),
            labels: Vec::new(),
            pages: Vec::new(),
            content,
            selected: 0,
            mode: PhantomData,
        }
    }
    /// Makes the tab at `index` active at first. The default is the first tab.
    pub fn selected_index(mut self, index: usize) -> Self {
        self.selected = index;
        self
    }
    /// Creates the tab view, which calls `on_selected`, if there is one, with the tab the user selects.
    fn finish(
        self,
        gui: &mut Gui,
        on_selected: Option<EventFn<WidgetId<Button<Tab>>, TabView<M>>>,
    ) -> WidgetId<TabView<M>> {
        let TabViewBuilder {
            node,
            labels,
            pages,
            content,
            selected,
            ..
        } = self;
        assert!(!labels.is_empty(), "a tab view needs at least one tab");
        assert!(
            selected < labels.len(),
            "tab index {selected} is out of range for {} tabs",
            labels.len()
        );
        // The pages overlap in the panel, and only the active tab's is visible.
        let panel = NodeBuilder::new()
            .surface(SurfaceRole::PANEL)
            .modify_style(|style| {
                style.layout = Layout::Stack;
                style.grow = true;
            })
            .metric_style(MetricStyle::new().padding(MetricRole::PANEL_PADDING))
            .children(content.into_iter().chain(pages.iter().copied()))
            .build_widget(gui, TabPanel);
        let bar = NodeBuilder::new()
            .modify_style(|style| style.main_align = Align::Start)
            .metric_style(MetricStyle {
                gap: Some(MetricRole::TAB_GAP),
                ..Default::default()
            })
            .build_widget(gui, TabBar);
        let view = node
            .modify_style(|style| style.direction = Direction::ColumnReverse)
            .child(panel)
            .child(bar)
            .build_widget(
                gui,
                TabView {
                    bar: bar.into(),
                    panel: panel.into(),
                    group: None,
                    pages,
                    mode: PhantomData,
                },
            );
        let group = ExclusiveGroup::new(move |mut context, index| {
            let tab = context.widget();
            view.show(context.gui(), index);
            if let Some(on_selected) = &on_selected {
                context.executor().queue_from(view, on_selected, tab);
            }
        });
        if let Some(view) = gui.get_widget_mut(view) {
            view.group = Some(group);
        }
        for (index, label) in labels.iter().enumerate() {
            view.add_tab(gui, index, label);
        }
        view.show(gui, selected);
        view
    }
}
impl TabViewBuilder<PageTabs> {
    /// Adds a tab with a text label, which shows `page` when it is active. The page must be detached; the tab view
    /// shows and hides it with its [`Style::visibility`].
    pub fn page(mut self, label: &str, page: impl Into<NodeId>) -> Self {
        self.labels.push(label.to_string());
        self.pages.push(page.into());
        self
    }
    /// Creates the tab view.
    ///
    /// # Panics
    ///
    /// Panics if it has no tabs, if the selected index is out of range, or if a page already has a parent.
    pub fn build(self, gui: &mut Gui) -> WidgetId<TabView> {
        self.finish(gui, None)
    }
}
impl TabViewBuilder<EventTabs> {
    /// Adds a tab with a text label.
    pub fn tab(mut self, label: &str) -> Self {
        self.labels.push(label.to_string());
        self
    }
    /// Adds a tab for each label, in order.
    pub fn tabs<'a>(mut self, labels: impl IntoIterator<Item = &'a str>) -> Self {
        self.labels.extend(labels.into_iter().map(str::to_string));
        self
    }
    /// Creates the tab view, which calls `on_selected` with the index of the tab the user selects.
    ///
    /// # Panics
    ///
    /// Panics if it has no tabs, if the selected index is out of range, or if the content already has a parent.
    pub fn build<F>(self, gui: &mut Gui, on_selected: F) -> WidgetId<TabView<EventTabs>>
    where
        F: Fn(EventContext<TabView<EventTabs>>, usize) + 'static,
    {
        let on_selected = EventFn::new(move |mut context: EventContext<TabView<EventTabs>>, tab| {
            let view = context.widget();
            // An earlier handler may have added or removed tabs, this one included.
            let index = view.group(context.gui()).and_then(|group| group.index_of(tab));
            if let Some(index) = index {
                on_selected(context, index);
            }
        });
        self.finish(gui, Some(on_selected))
    }
}
impl<M> Builder for TabViewBuilder<M> {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}

/// The row of tabs in a [`TabView`], which tells assistive technology that the buttons in it are tabs.
struct TabBar;

impl Widget for TabBar {
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(accessibility::accesskit::Role::TabList);
    }
}

/// The panel of a [`TabView`], which holds the pages and tells assistive technology that it is a tab panel.
struct TabPanel;

impl Widget for TabPanel {
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn framing(&self) -> Framing {
        Framing::Region
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(accessibility::accesskit::Role::TabPanel);
    }
}
