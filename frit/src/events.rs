//! Deferred events: handlers, the queue that runs them, and what they receive.

use std::{
    any::{Any, TypeId},
    marker::PhantomData,
    rc::Rc,
};

use crate::{follow::StateRef, *};

/// What an event handler receives: access to the GUI, to the app state, to the widget that raised the event, and to
/// the queue for raising more events.
///
/// `W` is the type of the widget that raised the event, such as [`Button`] or [`Slider`], and [`widget`](Self::widget)
/// returns a handle to it. Events that no widget raised have `W = ()`, and no `widget` method.
pub struct EventContext<'a, W = ()> {
    gui: &'a mut Gui,
    app: &'a mut dyn Any,
    app_type: &'static str,
    executor: &'a mut EventExecutor,
    source: NodeId,
    widget: PhantomData<W>,
}

impl<W> EventContext<'_, W> {
    /// The GUI.
    pub fn gui(&mut self) -> &mut Gui {
        self.gui
    }
    /// The application state passed to [`EventExecutor::execute`].
    ///
    /// # Panics
    ///
    /// Panics if the host passed app state of another type, with a message naming both types.
    pub fn app<A: 'static>(&mut self) -> &mut A {
        downcast_app(self.app, self.app_type)
    }
    /// The GUI and the application state at once, for handlers that read one while changing the other, such as
    /// reading a list's selection into the app state.
    ///
    /// # Panics
    ///
    /// Panics if the host passed app state of another type, as [`app`](Self::app) does.
    pub fn gui_and_app<A: 'static>(&mut self) -> (&mut Gui, &mut A) {
        (self.gui, downcast_app(self.app, self.app_type))
    }
    /// The same context again, to pass to another function and go on using this one after it returns.
    pub fn reborrow(&mut self) -> EventContext<'_, W> {
        EventContext {
            gui: self.gui,
            app: self.app,
            app_type: self.app_type,
            executor: self.executor,
            source: self.source,
            widget: PhantomData,
        }
    }
    /// The same context as one no widget raised, for a function that isn't told which did.
    pub(crate) fn without_widget(&mut self) -> EventContext<'_> {
        EventContext {
            gui: self.gui,
            app: self.app,
            app_type: self.app_type,
            executor: self.executor,
            source: NodeId::default(),
            widget: PhantomData,
        }
    }
    /// The event queue, for raising further events. They run before [`EventExecutor::execute`] returns.
    pub fn executor(&mut self) -> &mut EventExecutor {
        self.executor
    }
}
impl<W: Widget> EventContext<'_, W> {
    /// The widget that raised this event. It may have been deleted by an earlier handler, in which case its
    /// `WidgetId` methods do nothing.
    pub fn widget(&self) -> WidgetId<W> {
        WidgetId(self.source, PhantomData)
    }
}

/// `app` as an `A`, panicking with both types' names if it is another type, `type_name`.
fn downcast_app<'a, A: 'static>(app: &'a mut dyn Any, type_name: &str) -> &'a mut A {
    app.downcast_mut()
        .unwrap_or_else(|| wrong_app_state::<A>("an event handler", type_name))
}
/// The same for a function that only reads the state (see [`Gui::follow_state`]).
pub(crate) fn downcast_app_ref<'a, A: 'static>(app: &'a dyn Any, type_name: &str) -> &'a A {
    app.downcast_ref()
        .unwrap_or_else(|| wrong_app_state::<A>("a function that follows the app state", type_name))
}
fn wrong_app_state<A>(asker: &str, type_name: &str) -> ! {
    panic!(
        "{asker} asked for app state of type `{}`, but the host passed `{type_name}`",
        std::any::type_name::<A>()
    )
}

impl Gui {
    /// Queues `event` with `param`, raised by `widget`, to run with the next events the host runs with
    /// [`EventExecutor::execute`]: in the same `execute`, after the events queued before it, if a handler is running.
    ///
    /// For the methods of a widget's handle that run app code, which needs the app state: outside a handler, the
    /// widget can't call it at once.
    pub fn queue_event<P: 'static, W: Widget>(&mut self, widget: WidgetId<W>, event: &EventFn<P, W>, param: P) {
        self.deferred.queue_from(widget, event, param);
    }
    /// Whether events are waiting for the host to run them: queued by app code outside a handler, such as by moving
    /// the focus from a spin box, which commits what was typed, or functions that [follow](Self::follow_state) the
    /// app's state, after it [changed](Self::state_changed) or they were added. A host whose app code changes the GUI
    /// outside handlers asks this afterwards, and runs an empty [`EventExecutor`] if so, rather than leaving them until
    /// the next input.
    pub fn has_queued_events(&self) -> bool {
        !self.deferred.events.is_empty() || self.needs_to_follow()
    }
    /// Deletes `node` once every queued event has run, at the end of the host's next (or current)
    /// [`EventExecutor::execute`].
    ///
    /// For closing something the user may have been typing in, such as a popover: a field commits its text when it
    /// loses the focus, with events that do nothing once it is deleted. Remove the popup, or detach the node, at once,
    /// and delete it with this.
    pub fn delete_after_events(&mut self, node: impl Into<NodeId>) {
        self.delete_after_events.push(node.into());
        // An event that does nothing, so that the host has something to run.
        self.deferred.events.push(Box::new(|_, _, _| {}));
    }
}

/// The app state passed to [`EventExecutor::execute`], with its type's name for error messages.
struct AppState<'a> {
    value: &'a mut dyn Any,
    type_name: &'static str,
}

/// An event handler that takes a parameter of type `P`, raised by a widget of type `W`.
///
/// Widgets take handlers as closures and wrap them in an `EventFn`; apps rarely build one directly. A widget that
/// raises an event binds the handler to its parameter when it queues it with [`EventExecutor::queue`], so the handler
/// always gets a `P`. Use `P = ()` for an event without a parameter, and `W = ()` for one that no widget raises.
///
/// Cloning is cheap: the handler is shared between the widget and the queue.
///
/// When the closure doesn't say what raised it, name the types: `EventFn::<()>::new(|context, ()| ...)` for an event
/// that no widget raises.
pub struct EventFn<P, W = ()>(Rc<Handler<P, W>>);

type Handler<P, W> = dyn Fn(EventContext<W>, P);

impl<P, W> EventFn<P, W> {
    /// A handler that runs `f`.
    pub fn new<F>(f: F) -> Self
    where
        F: Fn(EventContext<W>, P) + 'static,
    {
        EventFn(Rc::new(f))
    }
}
impl<P, W> Clone for EventFn<P, W> {
    fn clone(&self) -> Self {
        EventFn(self.0.clone())
    }
}

/// A queued event: a handler bound to its parameter and source.
type QueuedEvent = Box<dyn FnOnce(&mut Gui, &mut AppState, &mut EventExecutor)>;

/// The widget currently handling input or raising events, which events queued with [`EventExecutor::queue`] come
/// from.
#[derive(Clone, Copy)]
pub(crate) struct CurrentWidget {
    pub(crate) node: NodeId,
    type_id: TypeId,
    type_name: &'static str,
}

impl CurrentWidget {
    pub(crate) fn of(node: NodeId, widget: &dyn Widget) -> Self {
        CurrentWidget {
            node,
            type_id: widget.as_any().type_id(),
            type_name: widget.type_name(),
        }
    }
}

/// The queue of events raised while routing one input event.
///
/// [`Gui::handle_input`] returns one. The host runs it with [`execute`](Self::execute) once dispatch is finished, so
/// handlers never run while the tree is being traversed.
#[must_use]
#[derive(Default)]
pub struct EventExecutor {
    pub(crate) current: Option<CurrentWidget>,
    events: Vec<QueuedEvent>,
    redraw: bool,
    /// The widgets whose measured size may have changed.
    layout: Vec<NodeId>,
    /// Whether a measured size may have changed outside a widget, so that every measurement is forgotten.
    layout_all: bool,
    reveal: Option<NodeId>,
    window_requests: Vec<WindowRequest>,
    /// The timers widgets asked for: when each widget's [`timer`](Widget::timer) is due.
    pub(crate) timers: Vec<(NodeId, web_time::Instant)>,
    /// The widget that asked to capture the pointer with the press being routed.
    pub(crate) capture: Option<NodeId>,
    /// The drag a widget started, with the command that does the same without a pointer.
    drag: Option<(CommandId, DragData)>,
}

impl EventExecutor {
    /// Creates an empty queue.
    pub fn new() -> Self {
        EventExecutor::default()
    }
    /// Queues `event` with `param`.
    ///
    /// For an event raised by a widget (`W` is a widget type), the source is the widget currently handling input, or
    /// the widget that raised the event whose handler is running.
    ///
    /// # Panics
    ///
    /// Panics if `W` is a widget type that isn't the type of the current widget, or if there is no current widget: a
    /// widget may only raise its own events. Use [`queue_from`](Self::queue_from) to raise an event for another widget.
    pub fn queue<P: 'static, W: 'static>(&mut self, event: &EventFn<P, W>, param: P) {
        let source = if TypeId::of::<W>() == TypeId::of::<()>() {
            NodeId::default()
        } else {
            match self.current {
                Some(current) if current.type_id == TypeId::of::<W>() => current.node,
                Some(current) => panic!(
                    "a `{}` queued an event raised by a `{}`; use `queue_from` to raise another widget's events",
                    current.type_name,
                    std::any::type_name::<W>()
                ),
                None => panic!(
                    "an event raised by a `{}` was queued outside its input handling; use `queue_from`",
                    std::any::type_name::<W>()
                ),
            }
        };
        self.push(source, event, param);
    }
    /// Queues running `command`, as its shortcut or a control built from it does. Its handler runs only if the command
    /// is still enabled then.
    ///
    /// A command that asks for input first ([`CommandBuilder::build_form`]) opens its form as its shortcut does; a
    /// widget that offers one runs it with [`InputContext::run_command`], so that the form opens below the widget.
    pub fn queue_command(&mut self, command: CommandId) {
        self.queue_command_from(command, CommandSource::Shortcut);
    }
    /// Queues running `command`, offered by `source`.
    pub(crate) fn queue_command_from(&mut self, command: CommandId, source: CommandSource) {
        self.events.push(Box::new(move |gui, app, executor| {
            let Some(handler) = gui.command_handler(command) else {
                return;
            };
            executor.current = None;
            let context = EventContext {
                gui,
                app: &mut *app.value,
                app_type: app.type_name,
                executor,
                source: NodeId::default(),
                widget: PhantomData,
            };
            (handler.0)(context, source);
        }));
    }
    /// Queues opening `owner`'s context menu at `at`, after the events queued before it, so that what a press selected
    /// is selected first.
    pub(crate) fn queue_context_menu(&mut self, owner: NodeId, at: crate::context_menu::ContextMenuAt) {
        self.events
            .push(Box::new(move |gui, _, _| gui.open_context_menu(owner, at)));
    }
    /// Queues `event` with `param`, raised by `widget`.
    pub fn queue_from<P: 'static, W: Widget>(&mut self, widget: WidgetId<W>, event: &EventFn<P, W>, param: P) {
        self.push(widget.into(), event, param);
    }
    fn push<P: 'static, W: 'static>(&mut self, source: NodeId, event: &EventFn<P, W>, param: P) {
        let handler = event.0.clone();
        let current = (source != NodeId::default()).then(|| CurrentWidget {
            node: source,
            type_id: TypeId::of::<W>(),
            type_name: std::any::type_name::<W>(),
        });
        self.events.push(Box::new(move |gui, app, executor| {
            executor.current = current;
            let context = EventContext {
                gui,
                app: &mut *app.value,
                app_type: app.type_name,
                executor,
                source,
                widget: PhantomData,
            };
            handler(context, param);
        }));
    }
    /// Moves the events queued on `other` to the end of this queue.
    pub(crate) fn take_events(&mut self, other: &mut EventExecutor) {
        self.events.append(&mut other.events);
    }
    /// Queues doing what activating `node` does, as when assistive technology clicks it, once the events queued before
    /// have run.
    pub(crate) fn queue_activation(&mut self, node: NodeId) {
        self.events.push(Box::new(move |gui, _app, executor| {
            let mut events = gui.handle_accessibility_action(&accessibility::click(node));
            executor.take_events(&mut events);
        }));
    }
    /// Runs every queued handler in order, passing each the `gui` and the app state `app`, which handlers reach with
    /// [`EventContext::app`]. Pass `&mut ()` if the app keeps no state there. Handlers may queue more events, which
    /// also run before this returns, and so do events widgets queued when the focus changed (see [`FocusContext`]).
    ///
    /// Then, if any ran, or the state [changed](Gui::state_changed) otherwise, what [follows](Gui::follow_state) the
    /// state shows it.
    ///
    /// Afterwards, ask [`Gui::needs_redraw`] whether a frame is needed.
    pub fn execute<A: 'static>(mut self, gui: &mut Gui, app: &mut A) {
        let mut app = AppState {
            value: app,
            type_name: std::any::type_name::<A>(),
        };
        /// The most times that what follows the state shows it, so that functions that never settle, by having widgets
        /// raise events whose handlers change what they show, can't stop the app.
        const PASSES: usize = 10;
        // Events widgets queued when the focus changed outside input, such as from app code, run first.
        self.take_events(&mut gui.deferred);
        for _ in 0..PASSES {
            self.run_events(gui, &mut app);
            if !gui.needs_to_follow() {
                break;
            }
            self.current = None;
            gui.run_followers(StateRef {
                value: &*app.value,
                type_name: app.type_name,
            });
            // One that disabled or hid what had the focus may have made its widget queue events.
            self.take_events(&mut gui.deferred);
        }
        self.run_events(gui, &mut app);
        gui.check_clipboard();
    }
    /// Runs the queued handlers, and those they queue, until there are none.
    fn run_events(&mut self, gui: &mut Gui, app: &mut AppState) {
        if !self.events.is_empty() {
            gui.handlers_ran();
        }
        while !self.events.is_empty() {
            for event in std::mem::take(&mut self.events) {
                event(gui, app, self);
                // A handler that moved the focus may have made widgets queue events.
                self.take_events(&mut gui.deferred);
                self.apply_requests(gui);
            }
            if self.events.is_empty() {
                // Nothing is left that could need the nodes deleted after the events.
                for node in std::mem::take(&mut gui.delete_after_events) {
                    gui.delete(node);
                }
                self.take_events(&mut gui.deferred);
            }
        }
    }
    /// Asks for a new frame, because the current widget's appearance changed. Widgets call this through
    /// [`InputContext::request_redraw`], and handlers call [`Gui::request_redraw`].
    pub(crate) fn request_redraw(&mut self) {
        self.redraw = true;
    }
    /// Asks for layout, because the current widget's measured size may have changed. Widgets call this through
    /// [`InputContext::request_layout`], and handlers call [`Gui::request_layout`]. Layout implies a redraw.
    pub(crate) fn request_layout(&mut self) {
        match self.current {
            Some(current) => self.layout.push(current.node),
            None => self.layout_all = true,
        }
    }
    /// Asks for the current widget's [`reveal_rect`](Widget::reveal_rect), such as a text field's caret, to be scrolled
    /// into view in the scroll areas around it, after the next layout. Widgets call this through
    /// [`InputContext::request_reveal`], and handlers call [`Gui::reveal`].
    pub(crate) fn request_reveal(&mut self) {
        if let Some(current) = self.current {
            self.reveal = Some(current.node);
        }
    }
    /// Asks for the current widget's [`timer`](Widget::timer) to be called after `delay`. Widgets call this through
    /// [`InputContext::request_timer`] and [`FocusContext::request_timer`].
    pub(crate) fn request_timer(&mut self, delay: std::time::Duration) {
        if let Some(current) = self.current {
            self.timers.push((current.node, web_time::Instant::now() + delay));
        }
    }
    /// Asks the host to do something with the window. Widgets call this through [`InputContext::request_window`], and
    /// handlers call [`Gui::request_window`].
    pub(crate) fn request_window(&mut self, request: WindowRequest) {
        self.window_requests.push(request);
    }
    /// Asks for a drag of `data` to start. Widgets call this through [`InputContext::start_drag`].
    pub(crate) fn request_drag(&mut self, alternative: CommandId, data: DragData) {
        self.drag = Some((alternative, data));
    }
    /// Passes the requests made so far on to `gui`, which keeps them until it is laid out or rendered, or for those
    /// asked of the window, until the host takes them.
    pub(crate) fn apply_requests(&mut self, gui: &mut Gui) {
        for request in self.window_requests.drain(..) {
            gui.request_window(request);
        }
        gui.add_timers(self.timers.drain(..));
        if let Some((alternative, data)) = self.drag.take() {
            gui.start_drag(alternative, data);
        }
        for node in self.layout.drain(..) {
            gui.request_layout(node);
        }
        if std::mem::take(&mut self.layout_all) {
            gui.forget_all_measurements();
        }
        if let Some(node) = self.reveal.take() {
            gui.reveal = Some(Reveal::node(node));
            gui.needs_redraw = true;
        }
        if std::mem::take(&mut self.redraw) {
            gui.needs_redraw = true;
        }
    }
}
