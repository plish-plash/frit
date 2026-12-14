use std::marker::PhantomData;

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
pub struct TabView {
    tabs: Vec<WidgetId<Button<Tab>>>,
    /// The page of each tab, if the tab view switches pages itself. Empty if the tabs share one content.
    pages: Vec<NodeId>,
}

impl TabView {
    /// A builder for a tab view with no tabs yet, which gives each tab a page of its own and shows the active tab's
    /// page. Add tabs with [`page`](TabViewBuilder::<PageTabs>::page).
    pub fn builder() -> TabViewBuilder<PageTabs> {
        TabViewBuilder::new(None)
    }
    /// A builder for a tab view with no tabs yet, whose tabs share `content`. Selecting a tab calls the handler given
    /// to its `build`, which updates the content. Add tabs with
    /// [`tab`](TabViewBuilder::<EventTabs>::tab).
    pub fn event_builder(content: impl Into<NodeId>) -> TabViewBuilder<EventTabs> {
        TabViewBuilder::new(Some(content.into()))
    }
}

/// Turns the tab at `index` on and the other `tabs` off, and shows its page of `pages` (if any) and hides the others.
fn show(gui: &mut Gui, tabs: &[WidgetId<Button<Tab>>], pages: &[NodeId], index: usize) {
    for (tab_index, tab) in tabs.iter().enumerate() {
        tab.set_on(gui, tab_index == index);
    }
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

impl Widget for TabView {
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn framing(&self) -> Framing {
        Framing::Attached
    }
}
impl WidgetId<TabView> {
    /// The index of the active tab. `None` if the tab view has been deleted.
    pub fn selected_index(&self, gui: &Gui) -> Option<usize> {
        let view = gui.get_widget(*self)?;
        view.tabs.iter().position(|tab| tab.is_on(gui))
    }
    /// Makes the tab at `index` active and shows its page, without calling the handler. Does nothing if the tab view
    /// has been deleted.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    pub fn set_selected_index(&self, gui: &mut Gui, index: usize) {
        let Some(view) = gui.get_widget(*self) else {
            return;
        };
        assert!(
            index < view.tabs.len(),
            "tab index {index} is out of range for {} tabs",
            view.tabs.len()
        );
        let (tabs, pages) = (view.tabs.clone(), view.pages.clone());
        show(gui, &tabs, &pages, index);
    }
}

/// Builds a [`TabView`]. Create one with [`TabView::builder`] or [`TabView::event_builder`].
///
/// The builder's style is the tab view's, the node placed in the parent. The builder arranges the tab bar and the panel
/// inside it, so the style's direction is replaced. The panel grows to fill the tab view below the tab bar.
///
/// ```no_run
/// # use silica_gui::*;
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

/// A [`TabViewBuilder`] for a tab view that gives each tab a page of its own and switches between them itself.
pub struct PageTabs;
/// A [`TabViewBuilder`] for a tab view whose tabs share one content, and call a handler when selected.
pub struct EventTabs;

impl<M> TabViewBuilder<M> {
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
    fn finish(self, gui: &mut Gui, on_selected: Option<EventFn<usize, TabView>>) -> WidgetId<TabView> {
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
        let view = node
            .modify_style(|style| style.direction = Direction::ColumnReverse)
            .build_widget(
                gui,
                TabView {
                    tabs: Vec::new(),
                    pages: pages.clone(),
                },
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
        gui.add_child(view, panel);
        gui.add_child(view, bar);
        // The group has already turned the other tabs off.
        let group_pages = pages.clone();
        let group = ExclusiveGroup::new(move |mut context, index| {
            show(context.gui(), &[], &group_pages, index);
            if let Some(on_selected) = &on_selected {
                context.executor().queue_from(view, on_selected, index);
            }
        });
        let tabs: Vec<WidgetId<Button<Tab>>> = labels
            .iter()
            .enumerate()
            .map(|(index, label)| {
                Button::tab_builder(label)
                    .parent(bar)
                    .toggled(index == selected)
                    .build(gui, &group)
            })
            .collect();
        show(gui, &tabs, &pages, selected);
        if let Some(view) = gui.get_widget_mut(view) {
            view.tabs = tabs;
        }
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
    pub fn build<F>(self, gui: &mut Gui, on_selected: F) -> WidgetId<TabView>
    where
        F: Fn(EventContext<TabView>, usize) + 'static,
    {
        self.finish(gui, Some(EventFn::new(on_selected)))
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
