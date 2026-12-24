//! Commands: actions defined once, which every control that offers them shows.

use crate::{
    follow::{CommandCondition, command_condition},
    *,
};

new_key_type! {
    /// Identifies a [`Command`] in a [`Gui`].
    pub struct CommandId;
}

/// An action defined once, with its name, an optional icon, shortcut and role, whether it is enabled, and its handler.
///
/// Controls are built from a command ([`Button::command_builder`]), and take everything from it: they show its name and
/// icon, they are enabled and disabled with it, and they report its shortcut to assistive technology. Its shortcut
/// works anywhere in its window while it is enabled, whether or not a control shows it, and so does its mouse button,
/// if it goes back or forward ([`CommandBuilder::pointer_button`]). Create one with [`Command::builder`]; its handle is
/// a [`CommandId`].
///
/// Commands belong to a [`Gui`], so each window has its own. They aren't deleted with the controls that show them,
/// but stay until the `Gui` is dropped, unless a node owns them ([`CommandBuilder::owner`]).
pub struct Command {
    name: String,
    icon: Option<IconRole>,
    /// Whether its buttons show its icon alone.
    icon_only: bool,
    shortcut: Option<Shortcut>,
    /// Whether the window runs the command on its shortcut, rather than a widget handling the key itself
    /// ([`CommandBuilder::widget_shortcut`]).
    window_shortcut: bool,
    pointer_button: Option<PointerButton>,
    role: Option<CommandRole>,
    /// Whether the app has it enabled. See [`Command::is_enabled`].
    enabled: bool,
    /// What has to hold of the app's state for it to be enabled, if anything ([`CommandBuilder::enabled_if`]).
    condition: Option<Condition>,
    /// Whether it pastes files ([`CommandBuilder::build_file_paste`]), and so needs some on the clipboard.
    pastes_files: bool,
    /// Whether it needs files on the clipboard and there were none when it was last looked at.
    lacks_files: bool,
    /// Runs the command, or opens its form.
    on_run: EventFn<CommandSource>,
    /// Whether running it opens a form ([`CommandBuilder::build_form`]).
    form: bool,
    /// Its form, while it is open.
    pub(crate) popover: Option<WidgetId<Popover>>,
    /// The nodes enabled and disabled with the command. Deleted nodes stay until the next change prunes them.
    controls: Vec<NodeId>,
    /// The node the command is deleted with, if any.
    owner: Option<NodeId>,
}

impl Command {
    /// A builder for a command named `name`, which controls built from it show as their label, and assistive
    /// technology reads, such as "Save" or "Delete".
    pub fn builder(name: &str) -> CommandBuilder {
        CommandBuilder {
            name: name.to_string(),
            icon: None,
            icon_only: false,
            shortcut: None,
            window_shortcut: true,
            pointer_button: None,
            role: None,
            enabled: true,
            condition: None,
            owner: None,
        }
    }
    /// Whether the command can run: the app has it enabled, and it has the files it pastes, if it does.
    fn is_enabled(&self) -> bool {
        self.is_enabled_by_app() && !self.lacks_files
    }
    /// Whether the app has the command enabled, itself and by its condition.
    fn is_enabled_by_app(&self) -> bool {
        self.enabled
            && self
                .condition
                .as_ref()
                .is_none_or(|condition| condition.holds == Some(true))
    }
    /// Whether the app's state decides whether the command is enabled.
    pub(crate) fn has_condition(&self) -> bool {
        self.condition.is_some()
    }
    /// The condition, if there is one and it is due: `all` are, or only those that weren't asked yet.
    pub(crate) fn condition(&self, all: bool) -> Option<CommandCondition> {
        let condition = self.condition.as_ref()?;
        (all || condition.holds.is_none()).then(|| condition.asks.clone())
    }
}

/// What has to hold of the app's state for a command to be enabled.
struct Condition {
    asks: CommandCondition,
    /// Whether it held when it was last asked. `None` before that.
    holds: Option<bool>,
}

/// Builds a [`Command`]. Create one with [`Command::builder`].
#[must_use]
pub struct CommandBuilder {
    name: String,
    icon: Option<IconRole>,
    icon_only: bool,
    shortcut: Option<Shortcut>,
    window_shortcut: bool,
    pointer_button: Option<PointerButton>,
    role: Option<CommandRole>,
    enabled: bool,
    condition: Option<CommandCondition>,
    owner: Option<NodeId>,
}

impl CommandBuilder {
    /// Sets the icon that controls built from the command show, before its name. Replaces [`icon_only`]'s.
    ///
    /// [`icon_only`]: Self::icon_only
    pub fn icon(mut self, icon: IconRole) -> Self {
        self.icon = Some(icon);
        self.icon_only = false;
        self
    }
    /// Sets the icon that controls built from the command show, and makes its buttons show it alone, in a
    /// [`MetricRole::CONTROL_HEIGHT`] square, for actions whose icon says what they do as well as their name, such as
    /// Undo or Zoom In. Replaces [`icon`](Self::icon)'s.
    ///
    /// The name still names the buttons for assistive technology, and is their tooltip, with the shortcut if the
    /// command has one. It applies wherever the command is a button: in an [`ActionBar`], as the main part of a
    /// [`SplitButton`], or alone ([`Button::command_builder`]). Menu items show the icon and the name whatever this is,
    /// and the app action bar ([`Gui::set_app_actions`]) shows every command's icon alone where it has one.
    pub fn icon_only(mut self, icon: IconRole) -> Self {
        self.icon = Some(icon);
        self.icon_only = true;
        self
    }
    /// Sets the keyboard shortcut that runs the command, anywhere in its window, while it is enabled. Shortcuts
    /// without Ctrl, Alt or the logo key don't work while a text field has the focus, since they are typing.
    ///
    /// Replaces a [`widget_shortcut`](Self::widget_shortcut).
    pub fn shortcut(mut self, shortcut: Shortcut) -> Self {
        self.shortcut = Some(shortcut);
        self.window_shortcut = true;
        self
    }
    /// Sets a keyboard shortcut that a widget handles itself while it has the focus, rather than one the window runs,
    /// such as a text field's Ctrl+C for the Copy of its context menu, which belongs to the field
    /// ([`owner`](Self::owner)). Menu items and tooltips show it, and assistive technology hears it, as they would a
    /// [`shortcut`](Self::shortcut), but pressing it doesn't run the command: the focused widget uses the key as it
    /// always does. So it can be the same as another command's shortcut, and a window shortcut works wherever that
    /// widget doesn't have the focus.
    ///
    /// Replaces a [`shortcut`](Self::shortcut).
    pub fn widget_shortcut(mut self, shortcut: Shortcut) -> Self {
        self.shortcut = Some(shortcut);
        self.window_shortcut = false;
        self
    }
    /// Sets the mouse button that runs the command, for one that goes back or forward: [`PointerButton::Back`] or
    /// [`PointerButton::Forward`]. A press of it works anywhere in the window, whatever is under the pointer, while the
    /// command is enabled, but not while a modal popup is open, like a [`shortcut`](Self::shortcut), or during a drag.
    ///
    /// Many mice have no such buttons, so offer the command in a control too, and give it a shortcut.
    ///
    /// # Panics
    ///
    /// Panics if `button` is any other, since those belong to what is under the pointer.
    pub fn pointer_button(mut self, button: PointerButton) -> Self {
        assert!(
            matches!(button, PointerButton::Back | PointerButton::Forward),
            "the command \"{}\" can't run on {button:?}: only Back and Forward belong to the window",
            self.name
        );
        self.pointer_button = Some(button);
        self
    }
    /// Sets what the command does, which the buttons built from it show by color, such as [`CommandRole::DELETE`] or
    /// an app's own role. Menu items built from it look like any other. Without one, its buttons are drawn as
    /// [`VisualRole::BUTTON`]. Most commands have none: a role is for the few actions worth telling apart at a glance.
    ///
    /// The default button, which Enter triggers, isn't a role: see [`Gui::set_default_button`].
    pub fn role(mut self, role: CommandRole) -> Self {
        self.role = Some(role);
        self
    }
    /// Makes `owner` own the command, which is deleted from the `Gui` when the node is, for commands that come and go
    /// with part of the GUI, such as the actions of a notification. The default is none: the command stays until the
    /// `Gui` is dropped.
    ///
    /// Once deleted, the command is taken out of the app action bar and every context menu, and its id is stale: its
    /// getters return `None` or `false`, and its controls elsewhere do nothing (they belong inside `owner`).
    pub fn owner(mut self, owner: impl Into<NodeId>) -> Self {
        self.owner = Some(owner.into());
        self
    }
    /// Sets whether the command starts enabled. The default is `true`.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    /// Enables the command only while `condition` holds of the app's state, such as Save while there are changes. It is
    /// asked before the first frame, and again whenever the state may have changed, as the functions of
    /// [`Gui::follow_state`] are, so nothing else has to enable or disable the command. It can also read the GUI, for
    /// what widgets know themselves, such as how many items of a list are selected.
    ///
    /// ```no_run
    /// # use frit::*;
    /// # struct Document { is_changed: bool }
    /// # fn example(gui: &mut Gui, list: WidgetId<ListView<String, MultipleSelection>>) {
    /// let save = Command::builder("Save")
    ///     .enabled_if(|_, document: &Document| document.is_changed)
    ///     .build(gui, |mut context| {
    ///         context.app::<Document>().is_changed = false
    ///     });
    /// let rename = Command::builder("Rename")
    ///     .enabled_if(move |gui, _: &Document| list.selected_indices(gui).len() == 1)
    ///     .build(gui, |_context| {});
    /// # }
    /// ```
    ///
    /// [`CommandId::set_enabled`] can still disable it, and a list view still does so while nothing is selected if it
    /// is one of its [selection actions](WidgetId::set_selection_actions).
    pub fn enabled_if<A, F>(mut self, condition: F) -> Self
    where
        A: 'static,
        F: Fn(&Gui, &A) -> bool + 'static,
    {
        self.condition = Some(command_condition(condition));
        self
    }
    /// Creates the command, which calls `on_run` each time it runs: when a control built from it is activated, or its
    /// shortcut is pressed. Like every event handler, it runs after input dispatch, and only if the command is still
    /// enabled then.
    ///
    /// # Panics
    ///
    /// Panics if another command in `gui` has the same [`shortcut`](Self::shortcut), which would make one of them
    /// unreachable from the keyboard, or the same [`pointer_button`](Self::pointer_button).
    /// [Widget shortcuts](Self::widget_shortcut) can be the same as any other.
    pub fn build<F>(self, gui: &mut Gui, on_run: F) -> CommandId
    where
        F: Fn(EventContext) + 'static,
    {
        self.insert(gui, false, |_| EventFn::new(move |context, _| on_run(context)))
    }
    /// Creates a command for an action that needs input first, such as Rename, which needs the new name. Running it
    /// opens a small form, and confirming the form does the action.
    ///
    /// `content` builds the form each time it opens, from the state the app has then, and returns its root, which must
    /// be detached, and a value for `confirm`, usually the handles of its fields. Under it, frit adds a button with
    /// the command's name and role, which is the default button, so Enter presses it, unless the role is
    /// [destructive](CommandRole::is_destructive). Escape or a press outside the form closes it without doing
    /// anything, so it needs no Cancel.
    ///
    /// In a list or tree view without an `on_activated` handler, a double-click or Enter on an item presses that button
    /// too, so choosing the item confirms the form.
    ///
    /// `confirm` does the action, and returns `Ok(())` to close the form, or `Err` with a message to show in it,
    /// leaving it open, such as that the name is taken.
    ///
    /// ```no_run
    /// # use frit::*;
    /// # fn example(gui: &mut Gui, list: WidgetId<ListView<String>>) {
    /// let rename = Command::builder("Rename")
    ///     .shortcut(Shortcut::new(Modifiers::NONE, Key::F2))
    ///     .build_form(
    ///         gui,
    ///         |mut context| {
    ///             let name = TextField::builder("Name").build(context.gui(), |_, _| {});
    ///             (name, name)
    ///         },
    ///         |mut context, name| {
    ///             if name.text(context.gui()).is_empty() {
    ///                 return Err("The name can't be empty.".to_string());
    ///             }
    ///             // Rename the selected item.
    ///             Ok(())
    ///         },
    ///     );
    /// list.set_selection_actions(gui, [rename]);
    /// # }
    /// ```
    ///
    /// The command goes wherever others do, and its buttons and menu items show its name followed by "…", since
    /// choosing it does nothing yet. The form opens below the button that ran it, where the menu was if a menu item
    /// did, and for its shortcut or mouse button, below the focused widget's current item ([`Widget::reveal_rect`]),
    /// such as a list's current row. The focus moves to its first control; if that is a single-line text field, its
    /// text is selected. The form closes if the command is disabled.
    ///
    /// A form is a few controls. An action that needs more, or a decision the user must make before going on, is a
    /// [`Dialog`]; settings, which apply at once, go in a [`PopoverButton`] (DESIGN.md, principle 12).
    ///
    /// # Panics
    ///
    /// Panics as [`build`](Self::build) does.
    pub fn build_form<N, T, C, F>(self, gui: &mut Gui, content: C, confirm: F) -> CommandId
    where
        N: Into<NodeId>,
        T: Clone + 'static,
        C: Fn(EventContext) -> (N, T) + 'static,
        F: Fn(EventContext, T) -> Result<(), String> + 'static,
    {
        let confirm = std::rc::Rc::new(confirm);
        self.insert(gui, true, |command| {
            EventFn::new(move |mut context: EventContext, source| {
                if command.open_form(context.gui()).is_some() {
                    return;
                }
                let (content, value) = content(context.reborrow());
                let confirm = confirm.clone();
                let on_confirm = EventFn::new(move |mut context: EventContext, confirmed: FormConfirmed| {
                    // The form may have closed since its button was pressed.
                    let Some(form) = command.open_form(context.gui()) else {
                        return;
                    };
                    match confirm(context.reborrow(), value.clone()) {
                        Ok(()) => context.gui().close_popover(form),
                        Err(message) => {
                            let gui = context.gui();
                            confirmed.error.set_text(gui, &message);
                            gui.set_visibility(confirmed.error, Visibility::Visible);
                            if let Some(focused) = confirmed.focused {
                                gui.set_focus(focused);
                            }
                        }
                    }
                });
                (context.gui()).open_command_form(command, content.into(), source, on_confirm);
            })
        })
    }
    /// Creates a command that pastes the files on the clipboard, such as the Paste of a file list, which calls
    /// `on_paste` with them. It is enabled only while there are files on the clipboard, and while the app has it
    /// enabled ([`CommandId::set_enabled`]).
    ///
    /// ```no_run
    /// # use frit::*;
    /// # fn example(gui: &mut Gui, list: WidgetId<ListView<std::path::PathBuf>>) {
    /// let paste = Command::builder("Paste")
    ///     .icon(IconRole::EDIT_PASTE)
    ///     .shortcut(Shortcut::new(Modifiers::COMMAND, Key::V))
    ///     .build_file_paste(gui, |mut context, files| {
    ///         if files.is_cut() {
    ///             // Move files.paths() here.
    ///         } else {
    ///             // Copy files.paths() here.
    ///         }
    ///     });
    /// // Dropping files does the same as pasting them.
    /// list.set_drop_target(
    ///     gui,
    ///     Some(DropTarget::files(paste, |mut context, paths| {
    ///         // Copy paths here.
    ///     })),
    /// );
    /// # }
    /// ```
    ///
    /// Copy and Cut are ordinary commands, which put the files there with [`Clipboard::set_files`]. While a text field
    /// has the focus, Ctrl+V pastes text in it, as ever, and this command's shortcut does nothing.
    ///
    /// Cut files are taken off the clipboard as `on_paste` is called, before it has moved anything, so that they can't
    /// be pasted a second time from where they no longer are. Copied files stay, to be pasted again.
    ///
    /// A [`DropTarget`] whose alternative the command is accepts drops whatever is on the clipboard, as long as the
    /// app has the command enabled.
    ///
    /// # Panics
    ///
    /// Panics as [`build`](Self::build) does.
    pub fn build_file_paste<F>(self, gui: &mut Gui, on_paste: F) -> CommandId
    where
        F: Fn(EventContext, ClipboardFiles) + 'static,
    {
        let command = self.insert(gui, false, |_| {
            EventFn::new(move |mut context: EventContext, _| {
                let clipboard = context.gui().clipboard();
                let Some(files) = clipboard.files() else {
                    return;
                };
                if files.is_cut() {
                    clipboard.clear();
                }
                on_paste(context, files);
            })
        });
        let has_files = gui.clipboard.has_files();
        let entry = &mut gui.commands[command];
        entry.pastes_files = true;
        entry.lacks_files = !has_files;
        command
    }
    /// Creates the command, which `on_run` runs, made from its id.
    fn insert(self, gui: &mut Gui, form: bool, on_run: impl FnOnce(CommandId) -> EventFn<CommandSource>) -> CommandId {
        if let Some(shortcut) = self.shortcut.filter(|_| self.window_shortcut)
            && let Some(other) =
                (gui.commands.values()).find(|command| command.window_shortcut && command.shortcut == Some(shortcut))
        {
            panic!(
                "the commands \"{}\" and \"{}\" both have the shortcut {shortcut}",
                other.name, self.name
            );
        }
        if let Some(button) = self.pointer_button
            && let Some(other) = (gui.commands.values()).find(|command| command.pointer_button == Some(button))
        {
            panic!(
                "the commands \"{}\" and \"{}\" both run on the mouse button {button:?}",
                other.name, self.name
            );
        }
        if self.condition.is_some() {
            gui.command_condition_added();
        }
        gui.commands.insert_with_key(|id| Command {
            name: self.name,
            icon: self.icon,
            icon_only: self.icon_only,
            shortcut: self.shortcut,
            window_shortcut: self.window_shortcut,
            pointer_button: self.pointer_button,
            role: self.role,
            enabled: self.enabled,
            condition: self.condition.map(|asks| Condition { asks, holds: None }),
            pastes_files: false,
            lacks_files: false,
            on_run: on_run(id),
            form,
            popover: None,
            controls: Vec::new(),
            owner: self.owner,
        })
    }
}

impl CommandId {
    /// The command's name, or `None` if it isn't in `gui`.
    pub fn name<'a>(&self, gui: &'a Gui) -> Option<&'a str> {
        gui.commands.get(*self).map(|command| command.name.as_str())
    }
    /// The name that controls offering the command show: its name, followed by "…" if running it asks for input first
    /// ([`CommandBuilder::build_form`]), since choosing it does nothing yet. `None` if it isn't in `gui`.
    pub fn offered_name(&self, gui: &Gui) -> Option<String> {
        gui.commands.get(*self).map(|command| {
            if command.form {
                format!("{}…", command.name)
            } else {
                command.name.clone()
            }
        })
    }
    /// Changes the command's name, in every control built from it: its buttons' labels, tooltips (unless the app gave
    /// them others) and accessible names. This is for an action whose name says what it does now, such as "Undo Delete"
    /// and then "Undo Move", or "Show Sidebar" and then "Hide Sidebar". An open menu or form keeps the name it opened
    /// with. Does nothing if that is the command's name already, so that it can be set from the app's state, or if the
    /// command isn't in `gui`.
    ///
    /// ```no_run
    /// # use frit::*;
    /// # struct Document { last_change: String }
    /// # fn example(gui: &mut Gui, undo: CommandId) {
    /// let root = gui.root();
    /// gui.follow_state(root, move |gui, document: &Document| {
    ///     undo.set_name(gui, &format!("Undo {}", document.last_change));
    /// });
    /// # }
    /// ```
    pub fn set_name(&self, gui: &mut Gui, name: &str) {
        let Some(command) = gui.commands.get(*self).filter(|command| command.name != name) else {
            return;
        };
        let controls: Vec<NodeId> = (command.controls.iter().copied())
            .filter(|node| gui.nodes.contains_key(*node))
            .collect();
        let buttons: Vec<_> = (controls.iter())
            .filter_map(|node| NamedByCommand::of(gui, *self, *node))
            .collect();
        gui.commands[*self].name = name.to_string();
        for button in buttons {
            button.update(gui, *self);
        }
        for node in controls {
            SplitButton::command_renamed(gui, *self, node);
            // An app's own widget may show the name.
            gui.request_layout(node);
        }
    }
    /// Whether running the command asks for input first ([`CommandBuilder::build_form`]). `false` if it isn't in `gui`.
    pub fn has_form(&self, gui: &Gui) -> bool {
        gui.commands.get(*self).is_some_and(|command| command.form)
    }
    /// The command's form, if it is open.
    fn open_form(&self, gui: &Gui) -> Option<WidgetId<Popover>> {
        let popover = gui.commands.get(*self)?.popover?;
        gui.nodes.contains_key(popover.into()).then_some(popover)
    }
    /// The command's icon, if it has one.
    pub fn icon(&self, gui: &Gui) -> Option<IconRole> {
        gui.commands.get(*self).and_then(|command| command.icon)
    }
    /// Whether the command's buttons show its icon alone ([`CommandBuilder::icon_only`]). `false` if it isn't in
    /// `gui`.
    pub fn is_icon_only(&self, gui: &Gui) -> bool {
        gui.commands.get(*self).is_some_and(|command| command.icon_only)
    }
    /// The command's shortcut, if it has one, whether the window runs it or a widget handles it
    /// ([`CommandBuilder::widget_shortcut`]).
    pub fn shortcut(&self, gui: &Gui) -> Option<Shortcut> {
        gui.commands.get(*self).and_then(|command| command.shortcut)
    }
    /// The command's role, if it has one.
    pub fn role(&self, gui: &Gui) -> Option<CommandRole> {
        gui.commands.get(*self).and_then(|command| command.role)
    }
    /// Whether the command is enabled: its controls can be used and its shortcut works. `false` if it isn't in `gui`.
    ///
    /// One that pastes files ([`CommandBuilder::build_file_paste`]) isn't while there are none on the clipboard, even
    /// if the app has it enabled.
    pub fn is_enabled(&self, gui: &Gui) -> bool {
        gui.commands.get(*self).is_some_and(Command::is_enabled)
    }
    /// Whether the app has the command enabled, whatever is on the clipboard: what decides whether the drop targets it
    /// is the alternative of accept drops, since those bring what they need.
    pub(crate) fn is_enabled_by_app(&self, gui: &Gui) -> bool {
        gui.commands.get(*self).is_some_and(Command::is_enabled_by_app)
    }
    /// Notes whether the command's condition holds now.
    pub(crate) fn set_condition_holds(&self, gui: &mut Gui, holds: bool) {
        let condition = gui
            .commands
            .get_mut(*self)
            .and_then(|command| command.condition.as_mut());
        if let Some(condition) = condition
            && condition.holds.replace(holds) != Some(holds)
        {
            self.enabled_changed(gui);
        }
    }
    /// Enables or disables the command, and with it every control built from it (see [`Gui::set_enabled`]), such as
    /// Delete while nothing is selected. A control of several commands, such as a split button's arrow, stays enabled
    /// while another of them is. Disabling it closes its form ([`CommandBuilder::build_form`]). Does nothing if the
    /// command isn't in `gui`.
    pub fn set_enabled(&self, gui: &mut Gui, enabled: bool) {
        let Some(command) = gui.commands.get_mut(*self) else {
            return;
        };
        command.enabled = enabled;
        self.enabled_changed(gui);
    }
    /// Enables or disables the command's controls after what decides whether it is enabled changed, and closes its form
    /// if it no longer is.
    fn enabled_changed(&self, gui: &mut Gui) {
        let Some(command) = gui.commands.get_mut(*self) else {
            return;
        };
        let enabled = command.is_enabled();
        let mut controls = std::mem::take(&mut command.controls);
        controls.retain(|node| gui.nodes.contains_key(*node));
        for node in &controls {
            // The command's own controls are out of its entry while this runs, so this finds only the others.
            let enabled = enabled || gui.enabled_by_command(*node);
            gui.set_enabled(*node, enabled);
        }
        if let Some(command) = gui.commands.get_mut(*self) {
            command.controls = controls;
        }
        if !enabled && let Some(form) = self.open_form(gui) {
            gui.close_popover(form);
        }
    }
    /// Makes `node` a control of the command, which is enabled and disabled with it, starting now. Controls built from
    /// a command already are; this is for custom widgets that offer one, which run it with
    /// [`InputContext::run_command`]. A node can be a control of several commands, which it offers together, such as a
    /// split button's arrow, which lists its variations: it is enabled while any of them is. Does nothing if the
    /// command isn't in `gui`.
    pub fn add_control(&self, gui: &mut Gui, node: impl Into<NodeId>) {
        let node = node.into();
        let Some(command) = gui.commands.get_mut(*self) else {
            return;
        };
        command.controls.push(node);
        let enabled = gui.enabled_by_command(node);
        gui.set_enabled(node, enabled);
    }
}

impl Gui {
    /// Calls `create`, and returns what it returned, with the commands it created that have no
    /// [owner](CommandBuilder::owner) yet, which `owner` now is.
    pub(crate) fn own_new_commands<R>(
        context: &mut EventContext,
        owner: NodeId,
        create: impl FnOnce(EventContext) -> R,
    ) -> (R, Vec<CommandId>) {
        let before: std::collections::HashSet<CommandId> = context.gui().commands.keys().collect();
        let result = create(context.reborrow());
        let mut created = Vec::new();
        for (id, command) in &mut context.gui().commands {
            if !before.contains(&id) && command.owner.is_none() {
                command.owner = Some(owner);
                created.push(id);
            }
        }
        (result, created)
    }
    /// Deletes `commands`, as if their owner had been deleted.
    pub(crate) fn delete_commands(&mut self, commands: &[CommandId]) {
        for command in commands {
            if let Some(command) = self.commands.get_mut(*command) {
                // The null node, which is never in the tree.
                command.owner = Some(NodeId::default());
            }
        }
        if !commands.is_empty() {
            self.forget_owned_commands();
        }
    }
    /// Deletes the commands whose owner was deleted, and takes them out of the app action bar and the context menus.
    pub(crate) fn forget_owned_commands(&mut self) {
        let before = self.commands.len();
        let nodes = &self.nodes;
        let mut forms = Vec::new();
        self.commands.retain(|_, command| {
            let keep = command.owner.is_none_or(|owner| nodes.contains_key(owner));
            if !keep {
                forms.extend(command.popover);
            }
            keep
        });
        if self.commands.len() == before {
            return;
        }
        for form in forms {
            self.close_popover(form);
        }
        let commands = &self.commands;
        self.app_actions.retain(|command| commands.contains_key(*command));
        for menu in self.tables.context_menus.values_mut() {
            menu.retain(|command| commands.contains_key(*command));
        }
        self.tables.context_menus.retain(|_, menu| !menu.is_empty());
    }
    /// Tells the GUI that what is on the clipboard may have changed, so that commands that paste files
    /// ([`CommandBuilder::build_file_paste`]) are enabled only while there are some. Hosts with a system clipboard call
    /// it when the system says so, or if it doesn't, when the window gets the focus. The clipboard is looked at only if
    /// there is such a command. Changes made through [`Gui::clipboard`] are noticed without it.
    pub fn clipboard_changed(&mut self) {
        self.clipboard_used = false;
        if !self.pastes_files() {
            return;
        }
        let lacks_files = !self.clipboard.has_files();
        let changed: Vec<CommandId> = (self.commands.iter())
            .filter(|(_, command)| command.pastes_files && command.lacks_files != lacks_files)
            .map(|(id, _)| id)
            .collect();
        for id in changed {
            self.commands[id].lacks_files = lacks_files;
            id.enabled_changed(self);
        }
    }
    /// Looks at the clipboard again if app code or a text field has used it since it was last looked at.
    pub(crate) fn check_clipboard(&mut self) {
        if self.clipboard_used {
            self.clipboard_changed();
        }
    }
    /// Whether a command pastes files.
    pub(crate) fn pastes_files(&self) -> bool {
        self.commands.values().any(|command| command.pastes_files)
    }
    /// Whether an enabled command has `node` as one of its controls.
    fn enabled_by_command(&self, node: NodeId) -> bool {
        (self.commands.values()).any(|command| command.is_enabled() && command.controls.contains(&node))
    }
    /// The first control of `command` that is shown.
    pub(crate) fn shown_control(&self, command: CommandId) -> Option<NodeId> {
        let controls = &self.commands.get(command)?.controls;
        controls.iter().copied().find(|node| self.node_anchor(*node).is_some())
    }
    /// The handler of `command`, if it is in the GUI and enabled.
    pub(crate) fn command_handler(&self, command: CommandId) -> Option<EventFn<CommandSource>> {
        self.commands
            .get(command)
            .filter(|command| command.is_enabled())
            .map(|command| command.on_run.clone())
    }
}

/// The enabled command in `commands` whose window shortcut `key` presses.
pub(crate) fn command_for_key(commands: &SlotMap<CommandId, Command>, key: &KeyInput) -> Option<CommandId> {
    commands.iter().find_map(|(id, command)| {
        let runs = command.is_enabled() && command.window_shortcut;
        (runs && command.shortcut.is_some_and(|shortcut| shortcut.matches(key))).then_some(id)
    })
}

/// The enabled command in `commands` that a press of the mouse button `button` runs.
pub(crate) fn command_for_button(commands: &SlotMap<CommandId, Command>, button: PointerButton) -> Option<CommandId> {
    (commands.iter())
        .find(|(_, command)| command.is_enabled() && command.pointer_button == Some(button))
        .map(|(id, _)| id)
}
