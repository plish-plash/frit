//! Showing the app's state: functions that say what a widget shows, given the state, run again whenever the state may
//! have changed.

use std::{any::Any, cell::RefCell, rc::Rc};

use crate::{events::downcast_app_ref, *};

/// The app state that functions following it read, with its type's name for error messages.
#[derive(Clone, Copy)]
pub(crate) struct StateRef<'a> {
    pub(crate) value: &'a dyn Any,
    pub(crate) type_name: &'static str,
}

impl<'a> StateRef<'a> {
    fn get<A: 'static>(self) -> &'a A {
        downcast_app_ref(self.value, self.type_name)
    }
}

type FollowFn = Rc<dyn Fn(&mut Gui, StateRef)>;

/// A function that shows the app's state in a node.
pub(crate) struct Follower {
    /// Its place among the functions, in the order they were added.
    number: u64,
    /// Whether it hasn't run yet.
    is_new: bool,
    show: FollowFn,
}

/// Which functions have yet to run.
#[derive(Default)]
pub(crate) struct FollowState {
    /// The state may have changed since they last ran, so all of them do.
    changed: bool,
    /// Some were added since then.
    added: bool,
    /// How many functions there have been.
    count: u64,
    /// Whether handlers ran since the host last asked.
    handled: bool,
}

/// Decides whether a command is enabled, from the state.
pub(crate) type CommandCondition = Rc<dyn Fn(&Gui, StateRef) -> bool>;

/// `condition` for a command, reading the app state as an `A`.
pub(crate) fn command_condition<A: 'static>(condition: impl Fn(&Gui, &A) -> bool + 'static) -> CommandCondition {
    Rc::new(move |gui, state| condition(gui, state.get()))
}

impl Gui {
    /// Keeps `node` showing the app's state: runs `show` with the state (what handlers reach with
    /// [`EventContext::app`]) before the next frame, and again whenever the state may have changed. `show` belongs to
    /// `node`, and is deleted with it.
    ///
    /// With this, handlers only change the state. They don't have to know what shows it, and nothing that does can be
    /// forgotten. Most widgets that show a value have a `follow` method of their own, which only takes what to show,
    /// such as `label.follow(gui, |state: &Mail| state.subject.clone())`; this is for anything else, such as hiding a
    /// node or building others. A command is enabled by the state with [`CommandBuilder::enabled_if`].
    ///
    /// ```no_run
    /// # use frit::*;
    /// # struct Settings { autosave: bool }
    /// # fn example(gui: &mut Gui, interval: WidgetId<Slider>) {
    /// gui.follow_state(interval, move |gui, settings: &Settings| {
    ///     gui.set_enabled(interval, settings.autosave);
    /// });
    /// # }
    /// ```
    ///
    /// **When it runs.** All of a GUI's functions run after each batch of event handlers, before
    /// [`EventExecutor::execute`] returns, and when the app or the host says that the state changed otherwise
    /// ([`state_changed`](Self::state_changed)), which the desktop backends do after every callback of the app. So
    /// `show` runs often, usually with nothing to do. The setters of frit's widgets do nothing when the widget shows
    /// the value already. For anything slower than looking a value up, or that isn't a setter, such as building nodes
    /// or a list's items, use [`follow_changes`](Self::follow_changes).
    ///
    /// The functions of outer nodes run before those of the nodes inside them, so one that deletes nodes for something
    /// that is gone from the state does so before theirs look for it. They run whether or not the node is shown.
    ///
    /// The state is only read here: changing it is up to handlers, so what the GUI shows never depends on what it
    /// showed before. A node can have several functions, which run in the order they were added. Does nothing if the
    /// node has been deleted.
    ///
    /// # Panics
    ///
    /// When `show` runs, panics if the app state isn't an `A`, with a message naming both types, as
    /// [`EventContext::app`] does. That is before the first frame, since `show` runs for the first time then.
    pub fn follow_state<A, F>(&mut self, node: impl Into<NodeId>, show: F)
    where
        A: 'static,
        F: Fn(&mut Gui, &A) + 'static,
    {
        self.add_follower(node.into(), Rc::new(move |gui, state| show(gui, state.get())));
    }
    /// Runs `show` as [`follow_state`](Self::follow_state) does, but only the first time and when what `key` returns
    /// has changed since the last, for what takes longer than setting a value, or shouldn't happen again without a
    /// reason: building nodes, or the items of a list.
    ///
    /// `key` is everything that `show` depends on, or something that changes whenever that does, such as a number the
    /// app counts up with each change, and `show` gets it too. It runs as often as `follow_state`'s function, so it
    /// should be quick. It can also read the GUI, for what widgets know themselves, such as which item of a list is
    /// selected.
    ///
    /// ```no_run
    /// # use frit::*;
    /// # struct Message { id: u32, body: String }
    /// # struct Mail { messages: Vec<Message> }
    /// # impl Mail { fn message(&self, id: u32) -> Option<&Message> { None } }
    /// # fn example(gui: &mut Gui, list: WidgetId<ListView<u32>>, pane: NodeId) {
    /// // Builds the pane again for another message, and not while the user reads it.
    /// gui.follow_changes(
    ///     pane,
    ///     move |gui, _: &Mail| list.item(gui, list.selected_index(gui)?),
    ///     move |gui, mail, selected| {
    ///         gui.delete_children(pane);
    ///         if let Some(message) = selected.and_then(|id| mail.message(id)) {
    ///             Label::builder(&message.body).parent(pane).build(gui);
    ///         }
    ///     },
    /// );
    /// # }
    /// ```
    ///
    /// # Panics
    ///
    /// Panics as [`follow_state`](Self::follow_state) does.
    pub fn follow_changes<A, K, F>(&mut self, node: impl Into<NodeId>, key: impl Fn(&Gui, &A) -> K + 'static, show: F)
    where
        A: 'static,
        K: PartialEq + 'static,
        F: Fn(&mut Gui, &A, &K) + 'static,
    {
        let last: RefCell<Option<K>> = RefCell::new(None);
        self.follow_state(node, move |gui, state| {
            let key = key(gui, state);
            if last.borrow().as_ref() != Some(&key) {
                show(gui, state, &key);
                last.replace(Some(key));
            }
        });
    }
    /// Says that the app's state may have changed outside event handlers, such as in a game's own update, so that what
    /// [follows](Self::follow_state) it runs again in the next [`EventExecutor::execute`]:
    /// [`has_queued_events`](Self::has_queued_events) is `true` until then, if anything does.
    ///
    /// The desktop backends call this after every callback of the app, so only other hosts need to.
    pub fn state_changed(&mut self) {
        self.follow.changed = true;
    }
    /// Whether handlers have run since this was last called, so that the app's state may have changed. For a host with
    /// several GUIs that show the same state: it calls [`state_changed`](Self::state_changed) on the others.
    pub fn take_handlers_ran(&mut self) -> bool {
        std::mem::take(&mut self.follow.handled)
    }

    fn add_follower(&mut self, node: NodeId, show: FollowFn) {
        if !self.nodes.contains_key(node) {
            return;
        }
        let follower = Follower {
            number: self.follow.count,
            is_new: true,
            show,
        };
        self.follow.count += 1;
        self.follow.added = true;
        if let Some(followers) = self.tables.followers.get_mut(node) {
            followers.push(follower);
        } else {
            self.tables.followers.insert(node, vec![follower]);
        }
    }
    /// Notes that a command was added whose condition hasn't been asked yet.
    pub(crate) fn command_condition_added(&mut self) {
        self.follow.added = true;
    }
    /// Notes that event handlers ran.
    pub(crate) fn handlers_ran(&mut self) {
        self.follow.changed = true;
        self.follow.handled = true;
    }
    /// Whether functions that follow the state have yet to run.
    pub(crate) fn needs_to_follow(&self) -> bool {
        (self.follow.changed || self.follow.added)
            && (!self.tables.followers.is_empty() || self.commands.values().any(Command::has_condition))
    }
    /// Runs the functions that follow the state, all of them if it may have changed, or else those added since.
    pub(crate) fn run_followers(&mut self, state: StateRef) {
        let all = std::mem::take(&mut self.follow.changed);
        self.follow.added = false;
        let depth = |node: NodeId| std::iter::successors(Some(node), |node| self.parents.get(*node).copied()).count();
        let mut due: Vec<(usize, u64, NodeId, FollowFn)> = Vec::new();
        for (node, followers) in &self.tables.followers {
            for follower in followers.iter().filter(|follower| all || follower.is_new) {
                due.push((depth(node), follower.number, node, follower.show.clone()));
            }
        }
        for followers in self.tables.followers.values_mut() {
            for follower in followers {
                follower.is_new = false;
            }
        }
        due.sort_unstable_by_key(|(depth, number, ..)| (*depth, *number));
        for (_, _, node, show) in due {
            // One that ran before may have deleted it.
            if self.nodes.contains_key(node) {
                show(self, state);
            }
        }
        // Conditions can depend on what widgets show now, such as which items of a list are selected.
        let conditions: Vec<(CommandId, CommandCondition)> = (self.commands.iter())
            .filter_map(|(id, command)| Some((id, command.condition(all)?)))
            .collect();
        for (command, condition) in conditions {
            let holds = condition(self, state);
            command.set_condition_holds(self, holds);
        }
    }
}
