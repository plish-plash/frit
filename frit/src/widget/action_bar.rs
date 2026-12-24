use crate::*;

/// What an action bar is for, which decides how its buttons look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ActionBarKind {
    /// A toolbar, or a list view's action bar: each button shows its command's icon and name, or its icon
    /// alone if the command prefers it.
    Toolbar,
    /// The app action bar, in the title bar or along the top of the window: each button shows its command's icon alone
    /// where it has one, since there is little room.
    App,
}

/// A row of buttons built from [`Command`]s, offering actions where their objects are (DESIGN.md, principle 12).
///
/// It has no background or border of its own: it is a row of buttons, spaced by [`MetricRole::SPACING_RELATED`], each
/// showing its command's icon and name (or its icon alone, if the command is
/// [`icon_only`](CommandBuilder::icon_only)), enabled with it. A command with variations is a [`SplitButton`]
/// ([`ActionBarItem::split`]), and a toolbar can also hold buttons that open the settings of what it is for
/// ([`ActionBarBuilder::popover`]). Place one wherever its commands act, as a toolbar above the
/// content they act on. Frit makes the other two kinds itself:
///
/// - the **list action bar** above a list or tree view: the commands that act on its selected items, enabled while
///   something is selected ([`set_selection_actions`](WidgetId::set_selection_actions) on its handle), then those that
///   act on the list itself ([`set_list_actions`](WidgetId::set_list_actions));
/// - the **app action bar**, a few app-wide commands in the title bar, or along the top of the window where frit draws
///   no title bar ([`Gui::set_app_actions`]).
///
/// An action bar that is too narrow for its buttons drops the last ones into the menu of a "…" button at its end (a
/// [`MoreButton`]), so put the most important first. No button is shortened.
///
/// Assistive technology sees a toolbar. Create one with [`ActionBar::builder`].
pub struct ActionBar;

impl ActionBar {
    /// The most commands the app action bar holds ([`Gui::set_app_actions`]), so that it stays a few common actions
    /// rather than a toolbar of everything.
    pub const MAX_APP_ACTIONS: usize = 4;

    /// A builder for an action bar, with no commands until [`command`](ActionBarBuilder::command) or
    /// [`split`](ActionBarBuilder::split) adds them.
    pub fn builder() -> ActionBarBuilder {
        ActionBarBuilder {
            // It can make room down to its "…" button.
            node: Self::node_builder().modify_style(|style| style.shrink = Shrink::Squeeze),
            items: Vec::new(),
        }
    }
    /// A node builder with an action bar's style: a row, centered across, spaced by
    /// [`MetricRole::SPACING_RELATED`].
    pub(crate) fn node_builder() -> NodeBuilder {
        NodeBuilder::new()
            .modify_style(|style| style.cross_align = Align::Center)
            .metric_style(MetricStyle::new().gap(MetricRole::SPACING_RELATED))
    }
    /// Creates an action bar of `kind` from `node` (see [`node_builder`](Self::node_builder)), with a button or split
    /// button for each of `items`.
    pub(crate) fn build_kind(
        gui: &mut Gui,
        node: NodeBuilder,
        kind: ActionBarKind,
        items: &[ActionBarItem],
    ) -> WidgetId<ActionBar> {
        Self::build_groups(gui, node, kind, &[items])
    }
    /// Creates an action bar as [`build_kind`](Self::build_kind) does, of `groups` of items, with more space between
    /// the groups than in them.
    pub(crate) fn build_groups(
        gui: &mut Gui,
        node: NodeBuilder,
        kind: ActionBarKind,
        groups: &[&[ActionBarItem]],
    ) -> WidgetId<ActionBar> {
        let bar = node.build_widget(gui, ActionBar);
        for (index, items) in groups.iter().filter(|items| !items.is_empty()).enumerate() {
            if index > 0 {
                NodeBuilder::new().parent(bar).build_widget(gui, GroupGap);
            }
            for item in *items {
                let node = item.build(gui, kind);
                gui.add_child(bar, node);
            }
        }
        Self::let_items_drop(gui, bar);
        bar
    }
    /// Lets `bar` drop the items that don't fit, the last first, into the menu of a "…" button at its end.
    fn let_items_drop(gui: &mut Gui, bar: WidgetId<ActionBar>) {
        let items = gui.children(bar).to_vec();
        if items.is_empty() {
            return;
        }
        for item in items {
            gui.modify_style(item, |style| {
                // A popover button's builder may have said otherwise.
                if style.shrink == Shrink::No {
                    style.shrink = Shrink::Drop(0);
                }
            });
        }
        MoreButton::builder("More").parent(bar).build(gui);
    }
}

impl Widget for ActionBar {
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(accessibility::accesskit::Role::Toolbar);
    }
}

/// Makes the space between two groups of an action bar's items [`MetricRole::SPACING_SECTION`], with the bar's own gaps
/// on either side of it.
struct GroupGap;

impl Widget for GroupGap {
    fn measure(&mut self, _available_space: PhysicalSizeLimit, context: &mut LayoutContext) -> PhysicalSize {
        let metric = |role| {
            let length = context.theme().metric(role).unwrap_or(0.0).round() as i32;
            length.to_physical(context.scale())
        };
        let width = metric(MetricRole::SPACING_SECTION) - 2 * metric(MetricRole::SPACING_RELATED);
        PhysicalSize::new(width.max(0), 0)
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_hidden();
    }
}

/// What an [`ActionBar`] holds: a button for a command, or a [`SplitButton`] for a command and its variations. A
/// [`CommandId`] converts into a button's item.
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui, list: WidgetId<ListView<String>>, copy: CommandId, delete: CommandId, delete_forever: CommandId) {
/// list.set_selection_actions(gui, [copy.into(), ActionBarItem::split(delete, [delete_forever])]);
/// # }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionBarItem {
    command: CommandId,
    variations: ItemVariations,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ItemVariations {
    /// It is a button.
    None,
    Fixed(Vec<CommandId>),
    /// Given by a function each time they are listed.
    With(VariationsFn),
}

impl ActionBarItem {
    /// A split button that runs `command`, with `variations` in its arrow's menu (see [`SplitButton`]).
    ///
    /// # Panics
    ///
    /// Panics if `variations` is empty: without them, the command is a button (a [`CommandId`] converts into one).
    pub fn split(command: CommandId, variations: impl IntoIterator<Item = CommandId>) -> Self {
        let variations: Vec<CommandId> = variations.into_iter().collect();
        assert!(
            !variations.is_empty(),
            "a split button needs variations; without them, use the command alone"
        );
        ActionBarItem {
            command,
            variations: ItemVariations::Fixed(variations),
        }
    }
    /// A split button that runs `command`, whose arrow's menu lists the commands `variations` returns each time it
    /// opens, for variations that depend on the app's data: see [`SplitButtonBuilder::variations_with`].
    pub fn split_with<I, F>(command: CommandId, variations: F) -> Self
    where
        I: IntoIterator<Item = CommandId>,
        F: Fn(EventContext) -> I + 'static,
    {
        ActionBarItem {
            command,
            variations: ItemVariations::With(VariationsFn::new(variations)),
        }
    }
    /// Creates the item's button or split button, for an action bar of `kind`.
    fn build(&self, gui: &mut Gui, kind: ActionBarKind) -> NodeId {
        match &self.variations {
            ItemVariations::Fixed(variations) => SplitButton::builder(self.command)
                .variations(variations.iter().copied())
                .build(gui)
                .into(),
            ItemVariations::With(variations) => SplitButton::builder(self.command)
                .variations_fn(variations.clone())
                .build(gui)
                .into(),
            ItemVariations::None => {
                let builder = Button::command_builder(self.command);
                let button = if kind == ActionBarKind::App {
                    builder.icon_only().build(gui)
                } else {
                    builder.build(gui)
                };
                button.into()
            }
        }
    }
    /// The commands the item always offers: its command, then its variations, but for those a function gives.
    pub(crate) fn commands(&self) -> impl Iterator<Item = CommandId> + '_ {
        let variations = match &self.variations {
            ItemVariations::Fixed(variations) => &variations[..],
            ItemVariations::None | ItemVariations::With(_) => &[],
        };
        std::iter::once(self.command).chain(variations.iter().copied())
    }
}

impl From<CommandId> for ActionBarItem {
    fn from(command: CommandId) -> Self {
        ActionBarItem {
            command,
            variations: ItemVariations::None,
        }
    }
}

/// Builds an [`ActionBar`]. Create one with [`ActionBar::builder`].
#[must_use]
pub struct ActionBarBuilder {
    node: NodeBuilder,
    items: Vec<ToolbarItem>,
}

/// What a toolbar holds.
enum ToolbarItem {
    Action(ActionBarItem),
    /// Creates a popover button.
    Popover(Box<dyn FnOnce(&mut Gui) -> NodeId>),
}

impl ActionBarBuilder {
    /// Adds a button for `command`, after the ones added before.
    pub fn command(mut self, command: CommandId) -> Self {
        self.items.push(ToolbarItem::Action(command.into()));
        self
    }
    /// Adds a button for each of `commands`, in order.
    pub fn commands(mut self, commands: impl IntoIterator<Item = CommandId>) -> Self {
        self.items
            .extend(commands.into_iter().map(|command| ToolbarItem::Action(command.into())));
        self
    }
    /// Adds a [`SplitButton`] that runs `command`, with `variations` in its arrow's menu, after the buttons added
    /// before.
    ///
    /// # Panics
    ///
    /// Panics if `variations` is empty: without them, use [`command`](Self::command).
    pub fn split(mut self, command: CommandId, variations: impl IntoIterator<Item = CommandId>) -> Self {
        self.items
            .push(ToolbarItem::Action(ActionBarItem::split(command, variations)));
        self
    }
    /// Adds a [`SplitButton`] that runs `command`, whose arrow's menu lists the commands `variations` returns each time
    /// it opens (see [`SplitButtonBuilder::variations_with`]), after the buttons added before.
    pub fn split_with<I, F>(mut self, command: CommandId, variations: F) -> Self
    where
        I: IntoIterator<Item = CommandId>,
        F: Fn(EventContext) -> I + 'static,
    {
        self.items
            .push(ToolbarItem::Action(ActionBarItem::split_with(command, variations)));
        self
    }
    /// Adds a button that opens a popover of `content`, as [`PopoverButtonBuilder::build`] does, after the buttons
    /// added before: for settings of what the toolbar is for, such as a view options button over a list. An action that
    /// needs input is a command, whatever its form holds ([`CommandBuilder::build_form`]).
    pub fn popover<K, N, F>(mut self, button: PopoverButtonBuilder<K>, content: F) -> Self
    where
        K: 'static,
        N: Into<NodeId>,
        F: Fn(EventContext<PopoverButton>) -> N + 'static,
    {
        self.items.push(ToolbarItem::Popover(Box::new(move |gui| {
            button.build(gui, content).into()
        })));
        self
    }
    /// Creates the action bar.
    ///
    /// # Panics
    ///
    /// Panics if a command isn't in `gui`, because it was created in another one.
    pub fn build(self, gui: &mut Gui) -> WidgetId<ActionBar> {
        let bar = self.node.build_widget(gui, ActionBar);
        for item in self.items {
            let node = match item {
                ToolbarItem::Action(item) => item.build(gui, ActionBarKind::Toolbar),
                ToolbarItem::Popover(build) => build(gui),
            };
            gui.add_child(bar, node);
        }
        ActionBar::let_items_drop(gui, bar);
        bar
    }
}

impl Builder for ActionBarBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
