//! The custom widget guide: how to write a widget of your own, step by step, with a toggle switch as the example.
//!
//! Run it with:
//!
//! ```sh
//! cargo run -p silica-winit --example custom_widget
//! ```
//!
//! A custom widget can do anything a built-in one can: the built-in widgets use only `Gui`'s public API. It follows
//! the same rules too (ARCHITECTURE.md, Custom widgets), and this guide shows each of them as it comes up. Read it from
//! top to bottom: each step is a comment headed with its number, before the code it explains.
//!
//! 1. Compose first: many widgets are built-in widgets arranged together, and need no code of their own.
//! 2. The widget's state: a struct holding what it shows and its typed event.
//! 3. Measure: how big it wants to be, from the theme's metrics.
//! 4. Draw: with the theme's visual roles, never literal colors.
//! 5. Input: pointer and keyboard, with the events queued rather than called.
//! 6. Accessibility: what assistive technology reads, and the actions it can perform.
//! 7. Changing it from the app: methods on `WidgetId<Switch>`.
//! 8. The builder: created by `Switch::builder`, with required inputs as parameters so they can't be forgotten.
//! 9. Using it.
//!
//! # 1. Compose first
//!
//! Before writing a widget, check whether built-in widgets arranged in a container do the job: a slider showing its
//! value is a `Slider` and a `Label` in a row, and a form row is a `Form`'s (as in the settings example). Composition
//! needs no drawing, input or accessibility code, and the result follows every theme. Compose with nodes: a widget
//! can't hold a built-in widget inside itself, since built-in widgets are only created by their builders, as nodes of
//! the tree. Write a widget when the control's behavior or appearance is its own, as a switch's is: a handle that
//! slides along a track.
//!
//! A switch turns a setting on or off at once, like a light switch. In a form whose changes are applied together with
//! a button (OK, Save), use a check box instead.

use silica_app::WindowOptions;
use silica_gui::*;
use silica_winit::run;

// # 2. The widget's state
//
// A widget is a struct that implements `Widget`. It holds what it shows (whether the switch is on), its interaction
// state, and its events. It never holds anything resolved from the theme, such as a color or a size: the theme can be
// replaced while the app runs, so roles are resolved each time the widget measures or draws.
//
// Events are `EventFn`s, typed by their parameter and by the widget that raises them, so the handler gets an
// `EventContext<Switch>` and can reach the switch with `context.widget()`. Widgets never call app code while handling
// input: they queue the event, and the host runs it afterwards with access to the app's state.

/// A switch that turns a setting on or off: a handle that slides along a track. Clicking it, or pressing Space or Enter
/// while it has the focus, flips it.
pub struct Switch {
    on: bool,
    /// Hover and press, tracked by the same state machine as buttons. Whether it is enabled is kept by `Gui`.
    state: ButtonState,
    on_changed: EventFn<bool, Switch>,
}

// The switch's visual roles. A widget names what it draws by role, and the theme decides how each looks. These are
// the switch's own roles, so a theme (or the app's theme extension) can give switches a look of their own, but no theme
// has to: roles fall back along their dot-separated names, so `track.switch` is drawn as `track` and
// `button.handle.switch` as `button.handle` until a theme defines them. A widget whose roles have no built-in role to
// fall back to (`status.ok` in the settings example) adds them with a theme extension, and must list them in the app's
// `RoleSet`, so that every theme is checked for them before the app starts: using one that isn't listed panics.

/// The switch's track.
const TRACK: VisualRole = VisualRole::new("track.switch");
/// The switch's handle, at the track's start when the switch is off and at its end when it is on.
const HANDLE: VisualRole = VisualRole::new("button.handle.switch");

impl Switch {
    /// A builder for a switch that is off. A switch has no text of its own, so `name` is what assistive technology
    /// reads for it, usually the same as the text next to it.
    pub fn builder(name: &str) -> SwitchBuilder {
        SwitchBuilder {
            node: NodeBuilder::new().name(name),
            on: false,
        }
    }
    /// A switch that queues `on_changed` with its new value whenever the user flips it.
    fn new<F>(on: bool, on_changed: F) -> Self
    where
        F: Fn(EventContext<Switch>, bool) + 'static,
    {
        Switch {
            on,
            state: ButtonState::Normal,
            on_changed: EventFn::new(on_changed),
        }
    }
    /// Flips the switch, as the user does: queues the event and asks for a redraw.
    fn flip(&mut self, context: &mut InputContext) {
        self.on = !self.on;
        context.queue(&self.on_changed, self.on);
        context.request_redraw();
    }
}

impl Widget for Switch {
    // # 3. Measure
    //
    // `measure` returns the size of the widget's content in physical pixels. Its sizes come from the theme's metrics,
    // which are in logical pixels: convert them with `to_physical` at the scale factor, so the switch is the same size
    // on every display. A switch is one control height tall, like the buttons and fields next to it, and two wide.
    //
    // The contract: return the same size for the same input, and a finite size even if an axis of
    // `available_space` is unbounded. `measure` may be called several times in a layout, in different spaces (a row
    // that doesn't fit asks how small its children get), and the layout may still give the widget more or less room
    // than it asked for, so `draw` and `input` work from the area they are given, not from what `measure` returned.
    // What it returns is kept for later layouts until the widget requests layout, so request it whenever that may
    // change.
    //
    // A widget whose minimum size is just a metric doesn't need `measure`: give its node a `MetricStyle` instead, as
    // `Separator::builder` does with `MetricStyle::square`. (Nor does a switch need `layout`, which is called with the
    // final area, for widgets that cache something sized to it.)
    //
    // Nor does a switch give its own margin or padding: `Gui` sets them from where it is. A switch is content, the
    // default of `Widget::framing`, so it is padded from the borders around it. A widget with a frame of its own around
    // content that fills part of a window, as a scroll area has, returns `Framing::Region` instead, and its frame
    // merges with the borders it reaches (DESIGN.md, Surfaces and borders).
    fn measure(&mut self, _available_space: PhysicalSizeLimit, context: &mut LayoutContext) -> PhysicalSize {
        let height = context
            .theme()
            .metric(MetricRole::CONTROL_HEIGHT)
            .unwrap_or_default()
            .round() as i32;
        let height = height.to_physical(context.scale());
        PhysicalSize::new(2 * height, height)
    }

    // # 4. Draw
    //
    // `draw` is called every frame, after the node's surface and before its children. Draw within the widget's area,
    // with the theme's roles: `draw_visual` draws a visual role in an interaction state (normal, hover, press) and a
    // toggled state. Inside a disabled node, `draw_visual` draws the disabled state instead, so the widget doesn't
    // track it. States the theme doesn't draw are derived from the normal look, so a hover or disabled switch looks
    // right in every theme. Literal colors are only for content, such as a color swatch's color,
    // never for the widget's own appearance; for a color, use a `ColorRole` with `context.color`.
    //
    // The theme draws the focus indicator over the widget's border box, so the widget doesn't draw it. (A widget that
    // draws beyond its border box returns what it draws from `focus_rect`, so the indicator follows it.)
    //
    // `draw_visual` returns the foreground color for text and icons drawn on what it drew. A widget with children,
    // such as a button with a label, passes it on with `context.set_foreground`. The switch has none.
    fn draw(&mut self, context: &mut DrawContext) {
        let rect = context.area().content_rect;
        let interaction = Interaction::from(self.state);
        context.draw_visual(TRACK, VisualState::new(interaction, self.on), rect);
        // The handle is a square at one end of the track. Being on is shown by its position, not by color alone.
        let size = rect.size.height;
        let x = if self.on { rect.max_x() - size } else { rect.min_x() };
        let handle = PhysicalRect::new(PhysicalPoint::new(x, rect.min_y()), PhysicalSize::new(size, size));
        context.draw_visual(HANDLE, VisualState::new(interaction, false), handle);
    }

    // # 5. Input
    //
    // `input` sees every event routed through the tree, including events another widget has already consumed
    // (`input.blocked`), so the widget can clear its hover state. Hit-test with `input.pointer_over` against the area.
    // Return `InputAction::Block` to consume an event: consuming a press of the primary button also captures the
    // pointer until it is released.
    //
    // Every pointer action needs a keyboard equivalent. A focusable widget handles the keys that operate it while
    // `input.focused` is set. `ButtonState::handle_input` does all of this for button-like widgets: hover, press,
    // capture, a click on release over the widget, and Space and Enter while focused. Shortcuts aren't a widget's:
    // they belong to commands (`Command`), and a widget that offers one runs it with `context.run_command`.
    //
    // When the appearance changes, request a redraw; when the measured size may change, request layout. Both go
    // through the context, which also queues the widget's events.
    //
    // A disabled widget needs no checks: `Gui` keeps whether each node is enabled (`Gui::set_enabled`, and
    // `Builder::enabled`), and a disabled widget only sees pointer events, blocked, so `ButtonState` clears its hover.
    // It can't take the focus either, and assistive technology sees it disabled, with no actions.
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let result = self.state.handle_input(input, context.area().content_rect);
        if result.changed {
            context.request_redraw();
        }
        if result.clicked {
            self.flip(context);
        }
        result.action
    }
    /// The switch takes keyboard focus, through Tab or a click (unless it is disabled, which `Gui` checks).
    fn focusable(&self) -> bool {
        true
    }

    // # 6. Accessibility
    //
    // `accessibility` describes the widget to assistive technology: its role, its state and the actions it supports.
    // Its name is the node's, which `Gui` keeps and reads out (`NodeBuilder::name`, in the builder below).
    // `accessibility_action` performs those actions, the same way input does. A screen reader user can then find the
    // switch, hear "Notifications, switch, on", and flip it.
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        use accessibility::accesskit::{Action, Role, Toggled};
        node.set_role(Role::Switch);
        node.set_toggled(Toggled::from(self.on));
        node.add_action(Action::Click);
    }
    fn accessibility_action(
        &mut self,
        request: &accessibility::accesskit::ActionRequest,
        context: &mut InputContext,
    ) -> bool {
        if request.action == accessibility::accesskit::Action::Click {
            self.flip(context);
            true
        } else {
            false
        }
    }
}

// # 7. Changing it from the app
//
// The app holds a `WidgetId<Switch>`, a typed handle to the node, and changes the widget through methods on it that
// take the `Gui`. Inside silica-gui, built-in widgets add these methods directly (`impl WidgetId<Slider>`), but Rust
// only allows that in the crate that defines `WidgetId`. Elsewhere, define a trait with the methods and implement it
// for `WidgetId<Switch>`; code that imports the trait calls them the same way, as `switch.set_on(gui, true)`.
//
// `get_widget_mut` requests a redraw, and returns `None` if the widget has been deleted, so a stale handle is
// harmless. A method that may change the widget's size calls `gui.request_layout(node)` too. Setting the value from
// the app doesn't call the handler: the app already knows.

/// The methods of a switch's [`WidgetId`].
pub trait SwitchExt {
    /// Whether the switch is on. `false` if it has been deleted.
    fn is_on(&self, gui: &Gui) -> bool;
    /// Turns the switch on or off, without calling its handler. Does nothing if it has been deleted.
    fn set_on(&self, gui: &mut Gui, on: bool);
}

impl SwitchExt for WidgetId<Switch> {
    fn is_on(&self, gui: &Gui) -> bool {
        gui.get_widget(*self).is_some_and(|switch| switch.on)
    }
    fn set_on(&self, gui: &mut Gui, on: bool) {
        if let Some(switch) = gui.get_widget_mut(*self) {
            switch.on = on;
        }
    }
}

// # 8. The builder
//
// Widgets come with a builder, created by a `builder` function on the widget's type (`Switch::builder`, above), so
// that every widget is created the same way. The widget's own constructor (`Switch::new`) stays private: the builder
// is the only way to create a switch, so every switch is a node with a name and a handler. Everything the widget can't
// work without is a parameter, so it can't be forgotten: the switch's name is a parameter of `Switch::builder`, and
// its handler of `build`. Everything else has a default and a method.
//
// The name goes on the node, with `NodeBuilder::name`, rather than in the widget: `Gui` gives it to assistive
// technology, and a `Form` shows it as the switch's label. Implementing `Named` tells forms that the switch's node has
// its name.
//
// The builder wraps a `NodeBuilder` (from `NodeBuilder::new`) for the node's style and place in the tree, and creates
// the node with `build_widget`. A switch's style is the default one; a widget with a style or metrics of its own (a
// minimum size from the theme, say) would set them here with `NodeBuilder::modify_style` and `metric_style`, out of
// the app's reach. Implementing `Builder` with `node_builder` gives it the methods that place the node in its parent
// (`grow`, `align_self`, `min_width`, ...), `enabled`, `tooltip` and `parent`, the same as every built-in builder. A
// widget with children (content, like the icon of a content button) would implement `ContainerBuilder` too, for `child`
// and `children`; a switch has none.

/// Builds a [`Switch`]. Create one with [`Switch::builder`].
#[must_use]
pub struct SwitchBuilder {
    node: NodeBuilder,
    on: bool,
}

impl SwitchBuilder {
    /// Sets whether the switch starts on.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    /// Creates the switch, which queues `on_changed` with its new value whenever the user flips it.
    pub fn build<F>(self, gui: &mut Gui, on_changed: F) -> WidgetId<Switch>
    where
        F: Fn(EventContext<Switch>, bool) + 'static,
    {
        let switch = Switch::new(self.on, on_changed);
        self.node.build_widget(gui, switch)
    }
}

impl Builder for SwitchBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}

impl Named for Switch {}

// # 9. Using it
//
// The switch is used like any built-in widget. Here, a notifications setting with a sounds setting that only applies
// while notifications are on, so the sounds switch is disabled while they are off.

/// The app's state, which the switches' handlers keep up to date.
#[derive(Debug)]
struct Settings {
    notifications: bool,
    sounds: bool,
}

fn build_gui(gui: &mut Gui) -> NodeId {
    let sounds = Switch::builder("Sounds").on(true).build(gui, |mut context, on| {
        context.app::<Settings>().sounds = on;
    });
    let notifications = Switch::builder("Notifications")
        .on(true)
        .build(gui, move |mut context, on| {
            context.app::<Settings>().notifications = on;
            // Any node can be disabled, with everything in it.
            context.gui().set_enabled(sounds, on);
        });
    // A form labels each switch with its name. As the root, it is padded from the window's edges.
    Form::builder().row(notifications).row(sounds).build(gui).into()
}

fn main() {
    let options = WindowOptions::new("Custom Widget Example").size(LogicalSize::new(400, 200));
    let settings = Settings {
        notifications: true,
        sounds: true,
    };
    run(options, Themes::built_in(), settings, build_gui);
}
