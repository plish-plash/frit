//! Input: the events hosts pass in, what widgets see, and routing.

use std::{rc::Rc, time::Duration};

use euclid::Vector2D;
use slotmap::{SecondaryMap, SlotMap};
use web_time::Instant;

use crate::{context_menu::ContextMenuAt, popup::PopupState, render::ScrollRegion, *};

/// A host keyboard event, as seen by frit: a key going down, repeating while held, or going up. The text a key
/// types is a separate event, [`InputEvent::Text`].
///
/// Hosts implement this for their own event type (`frit-winit` implements it for winit's).
pub trait KeyboardEvent {
    /// The key, or `None` for a key frit doesn't know. Events for unknown keys aren't routed to widgets, and are
    /// returned to the host.
    fn key(&self) -> Option<Key>;
    /// The modifiers held.
    fn modifiers(&self) -> Modifiers;
    /// Whether the key went down or is repeating (`true`), or went up (`false`).
    fn is_pressed(&self) -> bool;
    /// Whether this is a repeat of a key being held down.
    fn is_repeat(&self) -> bool;
}

/// A host mouse button event, as seen by frit.
///
/// Hosts implement this for their own event type (`frit-winit` implements it for winit's).
pub trait MouseButtonEvent {
    /// Which button changed.
    fn button(&self) -> PointerButton;
    /// Whether the button went down (`true`) or up (`false`).
    fn is_pressed(&self) -> bool;
}

/// A mouse button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointerButton {
    /// The button that clicks: usually the left one, or the right one if the user swapped them.
    Primary,
    /// The button that opens context menus: usually the right one.
    Secondary,
    /// The middle button, often the wheel.
    Middle,
    /// The button that goes back, usually at the side by the thumb. A command can run on it
    /// ([`CommandBuilder::pointer_button`]).
    Back,
    /// The button that goes forward, usually in front of the back button. A command can run on it, as on
    /// [`Back`](Self::Back).
    Forward,
    /// Any other button.
    Other,
}

/// What kind of text a widget takes, for the platform's input method (IME).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InputPurpose {
    /// Ordinary text.
    #[default]
    Normal,
    /// A password: the input method shouldn't learn from it, suggest words or show what is typed.
    Password,
}

/// Where and what the focused widget takes as text input. See [`Gui::text_input`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextInput {
    /// The caret, in the coordinates of [`Gui::set_root_area`], with scrolling applied. For a widget in a popup on a
    /// surface of its own, they are still the root surface's: the popup's position is added. From
    /// [`Gui::popup_text_input`], they are the popup surface's.
    pub area: PhysicalRect,
    /// What kind of text it is.
    pub purpose: InputPurpose,
}

/// How far the mouse wheel or touchpad scrolled. Positive values move the content right and down, toward its start,
/// as turning the wheel away from you does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WheelDelta {
    /// In lines, as a mouse wheel reports it: usually 1 per notch.
    Lines(Vector2D<f32, Physical>),
    /// In pixels, as a touchpad reports it.
    Pixels(Vector2D<f32, Physical>),
}

impl WheelDelta {
    /// How far to scroll, in physical pixels at `scale`: a line is [`ScrollArea::LINE_HEIGHT`], so that everything
    /// scrolls as fast.
    pub fn pixels(self, scale: ScaleFactor) -> Vector2D<f32, Physical> {
        match self {
            WheelDelta::Lines(lines) => lines * ScrollArea::LINE_HEIGHT.to_physical(scale),
            WheelDelta::Pixels(pixels) => pixels,
        }
    }
}

/// An input event passed to [`Gui::handle_input`], generic over the host's keyboard and mouse button events.
#[non_exhaustive]
pub enum InputEvent<Keyboard, MouseButton> {
    /// A key was pressed, repeated or released.
    Keyboard(Keyboard),
    /// Text was typed, or committed by an input method (IME). Hosts send it after the key event that typed it, without
    /// control characters, and not for keys pressed with Ctrl, Alt or the logo key. It goes only to the focused widget.
    Text(String),
    /// An input method (IME) is composing text that isn't committed yet. Text fields show it at the caret, replacing
    /// the previous preedit; an empty `text` ends the composition. `cursor` is the byte range of the input method's
    /// cursor within `text`, if it shows one. It goes only to the focused widget.
    Preedit {
        /// The text being composed.
        text: String,
        /// The input method's cursor, as a byte range in `text`.
        cursor: Option<(usize, usize)>,
    },
    /// The pointer moved to this position, in the same coordinates as [`Gui::set_root_area`], or in a popup surface's
    /// own coordinates when passed to [`Gui::handle_popup_input`].
    MouseMotion(PhysicalPoint),
    /// The pointer left the window, or the popup surface when passed to [`Gui::handle_popup_input`]. Until the next
    /// `MouseMotion`, it is over no widget.
    MouseOut,
    /// A mouse button was pressed or released.
    MouseButton(MouseButton),
    /// The wheel was scrolled.
    MouseWheel(WheelDelta),
    /// The modifier keys held changed. `Gui` keeps them for the pointer events that follow, such as a Shift+click, so
    /// hosts send this whenever a modifier key is pressed or released (winit's `ModifiersChanged`), including when the
    /// window loses the focus. Widgets don't see it, so [`Gui::handle_input`] returns it. Key events carry their own
    /// modifiers, which also update what `Gui` keeps.
    ModifiersChanged(Modifiers),
}

/// A key event, as widgets see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyInput {
    /// The key.
    pub key: Key,
    /// The modifiers held.
    pub modifiers: Modifiers,
    /// Whether the key went down or is repeating (`true`), or went up (`false`).
    pub pressed: bool,
    /// Whether this is a repeat of a key being held down.
    pub repeat: bool,
}

impl KeyInput {
    /// Whether this is `key` going down or repeating, with no modifiers. For keys that step through something, such
    /// as the arrow keys of a slider.
    pub fn is_press(&self, key: Key) -> bool {
        self.pressed && self.key == key && self.modifiers == Modifiers::NONE
    }
    /// Whether this is `key` going down, not repeating, with no modifiers. For keys that activate something once.
    pub fn is_first_press(&self, key: Key) -> bool {
        self.is_press(key) && !self.repeat
    }
}

/// The event a widget is seeing, as part of [`GuiInput`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum InputKind {
    /// A key went down, repeated or went up.
    Key(KeyInput),
    /// Text was typed. Only the focused widget sees it.
    Text(Rc<str>),
    /// An input method is composing text (see [`InputEvent::Preedit`]). Only the focused widget sees it.
    Preedit {
        /// The text being composed. Empty when the composition ends.
        text: Rc<str>,
        /// The input method's cursor, as a byte range in `text`.
        cursor: Option<(usize, usize)>,
    },
    /// The pointer moved.
    PointerMove,
    /// The pointer left the window. It is over no widget until it moves again.
    PointerLeave,
    /// A mouse button went down. `clicks` is 1 for a single click, 2 for the second press of a double click, and so
    /// on: presses of the same button close together in time and space count up.
    PointerDown {
        /// The button.
        button: PointerButton,
        /// How many presses in a row this is.
        clicks: u32,
    },
    /// A mouse button went up.
    PointerUp {
        /// The button.
        button: PointerButton,
    },
    /// The wheel was scrolled. Widgets that scroll handle it in [`Widget::wheel`], not in [`Widget::input`].
    Wheel(WheelDelta),
}

impl InputKind {
    /// Whether this is a pointer event (anything but a key or text event).
    pub fn is_pointer(&self) -> bool {
        !matches!(self, InputKind::Key(_) | InputKind::Text(_) | InputKind::Preedit { .. })
    }
    /// Whether this is text or a preedit, which only the focused widget sees.
    pub fn is_text(&self) -> bool {
        matches!(self, InputKind::Text(_) | InputKind::Preedit { .. })
    }
    /// The key event, if this is one.
    pub fn key(&self) -> Option<&KeyInput> {
        match self {
            InputKind::Key(key) => Some(key),
            _ => None,
        }
    }
    /// Whether this is the primary button going down.
    pub fn is_primary_down(&self) -> bool {
        matches!(
            self,
            InputKind::PointerDown {
                button: PointerButton::Primary,
                ..
            }
        )
    }
    /// Whether this is the primary button going up.
    pub fn is_primary_up(&self) -> bool {
        matches!(
            self,
            InputKind::PointerUp {
                button: PointerButton::Primary
            }
        )
    }
}

/// What [`Widget::input`] sees: the event, and where the pointer is relative to the widget.
///
/// Persistent input state (the focus, the pointer capture, the previous press for counting clicks) is kept by [`Gui`];
/// this only describes the current event as it reaches one widget.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct GuiInput {
    /// The event.
    pub event: InputKind,
    /// The last known pointer position, in the layout coordinates of the widget receiving the event: the offsets of
    /// the scroll areas it is inside are already removed, so compare it with the widget's [`Area`] directly.
    pub pointer: PhysicalPoint,
    /// The pointer isn't over this widget, whatever its position says: a widget above it already consumed the event,
    /// the pointer is outside a scroll area or clip region the widget is inside, the pointer is outside the window,
    /// a modal popup is open, or another widget has captured the pointer. Don't react to the event, but do clear
    /// hover state.
    pub blocked: bool,
    /// The widget above it that consumed the event is inside this one, such as a button in a panel. Always `false`
    /// while a widget has captured the pointer.
    pub taken_inside: bool,
    /// This widget has captured the pointer: it consumed a press of the primary button, or of another one it asked to
    /// capture with ([`InputContext::capture_pointer`]), and the button hasn't been released yet. It sees every
    /// pointer event first, wherever the pointer is, including the release.
    pub captured: bool,
    /// This widget has keyboard focus, and is seeing a key or text event as the focused widget, before anyone else.
    /// Widgets handle the keys that operate them (Space for a button, arrow keys for a slider) only when this is set.
    pub focused: bool,
    /// This widget is the focused widget or one of its ancestors, and is seeing a key or text event on its way up from
    /// the focused widget. Containers that handle keys for their content, such as a scroll area with arrow keys,
    /// check this.
    pub focus_within: bool,
    /// The modifier keys held, as of the last key event. Pointer events carry them too, for Shift+click.
    pub modifiers: Modifiers,
}

impl GuiInput {
    /// Whether the pointer is over `rect` (usually the widget's `area.content_rect`) and nothing blocks it.
    pub fn pointer_over(&self, rect: PhysicalRect) -> bool {
        !self.blocked && rect.contains(self.pointer)
    }
}

/// What a widget did with an input event, returned from [`Widget::input`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputAction {
    /// The widget didn't consume the event. Routing continues normally.
    Pass,
    /// The widget consumed the event. Widgets later in the routing still see it, with [`GuiInput::blocked`] set, so
    /// they can clear their hover state. The event isn't returned to the host.
    ///
    /// Consuming a press of the primary button captures the pointer until the button is released.
    Block,
}

/// The pointer's shape, chosen by the widget under the pointer (see [`Widget::cursor`]) and applied by the host.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CursorIcon {
    /// The platform's usual arrow. Buttons use this too: on the desktop, the pointing hand is for links.
    #[default]
    Default,
    /// A pointing hand, for links.
    Pointer,
    /// A text beam, over text that can be selected or edited.
    Text,
    /// The action isn't allowed here.
    NotAllowed,
    /// Something can be moved in any direction.
    Move,
    /// An open hand: what is under the pointer can be dragged around in place, such as a map or a 3D model.
    Grab,
    /// A closed hand, while what [`Grab`](Self::Grab) offered is dragged.
    Grabbing,
    /// What is being dragged would be copied here if it were dropped.
    Copy,
    /// What is being dragged can't be dropped here.
    NoDrop,
    /// Something can be resized horizontally, such as a column or a vertical splitter.
    ResizeHorizontal,
    /// Something can be resized vertically, such as a row or a horizontal splitter.
    ResizeVertical,
    /// Something can be resized diagonally, from the top left or bottom right corner.
    ResizeDiagonal,
    /// Something can be resized diagonally, from the top right or bottom left corner.
    ResizeAntiDiagonal,
}

/// A press of a mouse button, remembered to count clicks.
#[derive(Clone, Copy)]
pub(crate) struct Press {
    button: PointerButton,
    time: Instant,
    position: PhysicalPoint,
    clicks: u32,
}

impl Press {
    /// How far, in pixels on each axis, the pointer may move between the presses of a double click.
    const DISTANCE: i32 = 4;
}

/// The state of routing one event through the tree.
struct Dispatch<'a> {
    nodes: &'a mut SlotMap<NodeId, Node>,
    theme: &'a Theme,
    parents: &'a SecondaryMap<NodeId, NodeId>,
    children: &'a SecondaryMap<NodeId, Vec<NodeId>>,
    surfaces: &'a SecondaryMap<NodeId, SurfaceRole>,
    /// The nodes disabled themselves, whose subtrees don't take input.
    disabled: &'a SecondaryMap<NodeId, ()>,
    /// The tooltips set on nodes.
    tooltips: &'a SecondaryMap<NodeId, String>,
    input: GuiInput,
    executor: EventExecutor,
    /// The focused node and its ancestors, for [`InputContext::focus_within`].
    focus_within: Vec<NodeId>,
    /// The nodes that have already seen the event: the captured node, or the focused node and its ancestors.
    skip: Vec<NodeId>,
    /// The topmost node that consumed the event: the first to return `Block` while the event wasn't blocked.
    hit: Option<NodeId>,
    /// The cursor chosen by the hit node.
    cursor: Option<CursorIcon>,
    /// For a pointer event, the node whose tooltip shows: that of the topmost node under the pointer, down to the hit
    /// node, that has a tooltip or is inside a node with one, whether or not it takes input.
    tooltip_owner: Option<NodeId>,
}

impl Dispatch<'_> {
    /// Routes the event to `id`'s subtree: children first, later children before earlier ones, then `id` itself.
    /// `disabled` is whether an ancestor of `id` is disabled.
    fn tree(&mut self, id: NodeId, region: ScrollRegion, disabled: bool) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        if node.area.hidden {
            return;
        }
        let disabled = disabled || self.disabled.contains_key(id);
        let taken = self.hit.is_some();
        if let Some(node_children) = self.children.get(id) {
            let child_region = Gui::child_region(node, region);
            for child in node_children.iter().rev() {
                self.tree(*child, child_region, disabled);
            }
        }
        if !self.skip.contains(&id) {
            self.input.taken_inside = !taken && self.hit.is_some();
            self.node(id, region, disabled);
            self.input.taken_inside = false;
        }
    }
    /// Routes the event to `id` alone. A `disabled` widget sees pointer events only, always blocked, so it clears its
    /// hover state, and consumes those over it, so they don't reach what is under it; it sees no other events.
    fn node(&mut self, id: NodeId, region: ScrollRegion, disabled: bool) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        // The node sees the pointer in its own layout coordinates. Outside the clip, the pointer isn't over anything,
        // which widgets already handle for blocked events.
        let pointer = self.input.pointer;
        let blocked = self.input.blocked;
        // Under the pointer, before anything above it took the event.
        let under = self.input.event.is_pointer()
            && !blocked
            && region.contains(pointer)
            && node.area.border_rect().contains(pointer - region.offset);
        self.input.pointer = pointer - region.offset;
        if self.input.event.is_pointer() {
            self.input.blocked |= !region.contains(pointer);
        }
        let action = if disabled {
            if let Some(widget) = node.widget.as_mut()
                && self.input.event.is_pointer()
            {
                let input = GuiInput {
                    blocked: true,
                    ..self.input.clone()
                };
                self.executor.current = Some(CurrentWidget::of(id, widget.as_ref()));
                widget.input(
                    &input,
                    &mut InputContext::new(&node.area, &mut self.executor, self.theme, false),
                );
            }
            let over = self.input.pointer_over(node.area.border_rect());
            let consumes = node.widget.is_some() || self.surfaces.contains_key(id);
            if over && consumes && self.input.event.is_pointer() {
                InputAction::Block
            } else {
                InputAction::Pass
            }
        } else if let Some(widget) = node.widget.as_mut() {
            self.executor.current = Some(CurrentWidget::of(id, widget.as_ref()));
            widget.input(
                &self.input,
                &mut InputContext::new(
                    &node.area,
                    &mut self.executor,
                    self.theme,
                    self.focus_within.contains(&id),
                ),
            )
        } else if self.input.pointer_over(node.area.border_rect())
            && self.surfaces.contains_key(id)
            && self.input.event.is_pointer()
        {
            InputAction::Block
        } else {
            InputAction::Pass
        };
        let hit = action == InputAction::Block && !self.input.blocked && self.hit.is_none();
        if hit || self.input.captured {
            self.hit = Some(id);
            let cursor = node
                .widget
                .as_ref()
                .filter(|_| !disabled)
                .map(|widget| widget.cursor(self.input.pointer, &node.area));
            self.cursor = Some(cursor.unwrap_or_default());
        }
        self.input.pointer = pointer;
        self.input.blocked = blocked || action == InputAction::Block;
        if under && self.tooltip_owner.is_none() {
            self.tooltip_owner = Gui::tooltip_owner_in(self.nodes, self.parents, self.tooltips, id);
        }
    }
    /// Offers a wheel event to the hit node and then its ancestors, until one scrolls, skipping disabled ones.
    /// Returns whether one did.
    fn wheel(&mut self, delta: WheelDelta) -> bool {
        let mut next = self.hit;
        while let Some(id) = next {
            if !Gui::disabled_in(self.disabled, self.parents, id)
                && let Some(node) = self.nodes.get_mut(id)
                && let Some(widget) = node.widget.as_mut()
            {
                self.executor.current = Some(CurrentWidget::of(id, widget.as_ref()));
                if widget.wheel(
                    delta,
                    &mut InputContext::new(
                        &node.area,
                        &mut self.executor,
                        self.theme,
                        self.focus_within.contains(&id),
                    ),
                ) {
                    return true;
                }
            }
            next = self.parents.get(id).copied();
        }
        false
    }
    /// Routes the event to the widget that captured the pointer, which then has seen it, and blocks it for everything
    /// else.
    fn captured(&mut self, id: NodeId, region: ScrollRegion) {
        self.input.captured = true;
        // Only enabled widgets capture the pointer, and disabling a widget releases it.
        self.node(id, region, false);
        self.input.captured = false;
        self.input.blocked = true;
        self.skip.push(id);
    }
    /// Routes the event to the focused node and then its ancestors (`chain`, nearest first), until one consumes it.
    /// They have then seen it.
    fn focus_chain(&mut self, chain: &[NodeId], region: ScrollRegion) {
        for (index, id) in chain.iter().enumerate() {
            if self.input.blocked {
                break;
            }
            self.input.focused = index == 0;
            self.input.focus_within = true;
            // The focused widget and its ancestors are enabled: disabling one takes the focus away.
            self.node(*id, region, false);
            self.input.focused = false;
            self.input.focus_within = false;
            self.skip.push(*id);
        }
    }
    /// Routes the event through the popups, topmost first, then the root's tree. Everything below a modal popup sees
    /// it blocked.
    fn popups_and_root(&mut self, popups: &[RoutedPopup], root: NodeId, root_region: ScrollRegion) {
        for popup in popups {
            if !popup.skipped {
                self.tree(popup.node, popup.region, false);
            }
            if popup.modal {
                self.input.blocked = true;
            }
        }
        self.tree(root, root_region, false);
    }
}

/// A popup an event is routed through.
struct RoutedPopup {
    node: NodeId,
    /// The region it is seen through.
    region: ScrollRegion,
    /// Whether the event skips it: it is waiting for a surface, or takes no input, as a tooltip.
    skipped: bool,
    /// Whether it is the topmost modal popup, below which everything sees the event blocked.
    modal: bool,
}

/// What a key does if neither the focused widget nor its ancestors use it.
#[derive(Clone, Copy)]
enum KeyAction {
    /// Tab or Shift+Tab: move the focus forward or back.
    MoveFocus { forward: bool },
    /// A command's shortcut: run it.
    RunCommand(CommandId),
    /// The Menu key or Shift+F10: open `owner`'s context menu, below the `focused` widget.
    OpenContextMenu { owner: NodeId, focused: NodeId },
}

/// Where one event goes, worked out before anything sees it.
struct Route {
    root: NodeId,
    root_region: ScrollRegion,
    /// The popups, topmost first.
    popups: Vec<RoutedPopup>,
    /// Whether a modal popup is open: it sees every event first, and commands and context menus don't run.
    modal: bool,
    /// The widget that captured the pointer, with its region, for a pointer event.
    captured: Option<(NodeId, ScrollRegion)>,
    /// The focused node and its ancestors, nearest first, which see a key or text event first. Empty for a pointer
    /// event, and while a modal popup is open with the focus outside it.
    focus_chain: Vec<NodeId>,
    /// The focused node and its ancestors, whatever the event, for [`InputContext::focus_within`].
    focus_within: Vec<NodeId>,
    /// Whether the event is typing in a widget that takes text: then it doesn't reach shortcuts or the tree.
    typing: bool,
    /// What the event does if it is a key the focus chain doesn't use.
    key_action: Option<KeyAction>,
}

/// What routing an event through the tree did.
struct Dispatched {
    executor: EventExecutor,
    /// The topmost node that consumed the event.
    hit: Option<NodeId>,
    /// The cursor the hit node chose.
    cursor: Option<CursorIcon>,
    /// For a pointer event, the node whose tooltip shows.
    tooltip_owner: Option<NodeId>,
    /// Whether something consumed the event.
    handled: bool,
    /// The focus moves forward (`true`) or back, for Tab and Shift+Tab.
    move_focus: Option<bool>,
}

impl Gui {
    /// Turns a host event on `surface` (the root's, or a popup's own) into what widgets see, and updates the persistent
    /// input state it changes. `None` for an event widgets don't see: a key frit doesn't know, or the pointer leaving
    /// a surface it had already left for another.
    fn input_kind<K: KeyboardEvent, M: MouseButtonEvent>(
        &mut self,
        surface: Option<NodeId>,
        event: &InputEvent<K, M>,
    ) -> Option<InputKind> {
        Some(match event {
            InputEvent::Keyboard(keyboard) => InputKind::Key(KeyInput {
                key: {
                    // Modifier keys themselves aren't keys frit routes, but they change the modifiers.
                    self.modifiers = keyboard.modifiers();
                    keyboard.key()?
                },
                modifiers: keyboard.modifiers(),
                pressed: keyboard.is_pressed(),
                repeat: keyboard.is_repeat(),
            }),
            InputEvent::Text(text) => InputKind::Text(text.as_str().into()),
            InputEvent::Preedit { text, cursor } => InputKind::Preedit {
                text: text.as_str().into(),
                cursor: *cursor,
            },
            InputEvent::MouseMotion(point) => {
                self.pointer = *point + self.surface_origin(surface);
                self.pointer_surface = surface;
                self.pointer_inside = true;
                InputKind::PointerMove
            }
            InputEvent::MouseOut => {
                if self.pointer_surface != surface {
                    return None;
                }
                self.pointer_inside = false;
                InputKind::PointerLeave
            }
            InputEvent::ModifiersChanged(modifiers) => {
                self.modifiers = *modifiers;
                return None;
            }
            InputEvent::MouseButton(mouse) if mouse.is_pressed() => {
                // A drag the platform ran has ended by the next press, wherever it was dropped.
                self.drag_source = None;
                let button = mouse.button();
                let now = Instant::now();
                let clicks = match self.last_press {
                    Some(last)
                        if last.button == button
                            && now.duration_since(last.time) <= self.double_click_time
                            && (last.position.x - self.pointer.x).abs() <= Press::DISTANCE
                            && (last.position.y - self.pointer.y).abs() <= Press::DISTANCE =>
                    {
                        last.clicks + 1
                    }
                    _ => 1,
                };
                self.last_press = Some(Press {
                    button,
                    time: now,
                    position: self.pointer,
                    clicks,
                });
                InputKind::PointerDown { button, clicks }
            }
            InputEvent::MouseButton(mouse) => InputKind::PointerUp { button: mouse.button() },
            InputEvent::MouseWheel(delta) => InputKind::Wheel(*delta),
        })
    }

    /// The longest time between the presses of a double click. The default is 500 milliseconds.
    pub fn set_double_click_time(&mut self, time: Duration) {
        self.double_click_time = time;
    }
    /// The cursor the host should show: chosen by the widget that captured the pointer, or else by the topmost widget
    /// under it (see [`Widget::cursor`]). Hosts check it after [`handle_input`](Self::handle_input) and apply it when
    /// it changes.
    pub fn cursor(&self) -> CursorIcon {
        self.cursor
    }

    /// Routes one input event to the widgets, and returns the events they raised and, if no widget consumed it, the
    /// input event itself.
    ///
    /// Routing is depth-first, children before their parent and later children before earlier ones, so the topmost
    /// widget sees the event first. Popups are routed to first, the most recent first, then the root. Every visible
    /// widget sees every pointer and key event (see [`Widget::input`]), so widgets can clear their hover state, but
    /// only the widgets before the first one that consumes it see it unblocked:
    ///
    /// - A widget that consumes a press of the primary button **captures** the pointer until the button is released. It
    ///   sees each pointer event first, with [`GuiInput::captured`] set, and everyone else sees it blocked. Pressing
    ///   the primary button on a [focusable](Widget::focusable) widget also focuses it. A press of another button
    ///   captures only if the widget asks ([`InputContext::capture_pointer`]).
    /// - **Key events** go first to the [focused](Self::focused) widget, with [`GuiInput::focused`] set, then to its
    ///   ancestors, so containers and popups can handle keys such as Escape. If none of them consumes it, Tab and
    ///   Shift+Tab move the focus, or the shortcut of an enabled [`Command`] runs it (unless a modal popup is open).
    ///   Then the event is routed through the tree as above (which is how the default button sees Enter), blocked if it
    ///   was already consumed.
    /// - **Text** and IME preedits go only to the focused widget. While a widget that takes text (a text field) has the
    ///   focus, key events without Ctrl, Alt or the logo key don't go through the tree, so typing never triggers a
    ///   shortcut. Enter does, if the field didn't use it, so that it reaches the [default
    ///   button](Self::set_default_button).
    /// - While a **modal** popup is open, it sees every event first, and everything below it sees the event blocked.
    ///   Focus stays inside it.
    /// - A press of the mouse's **back or forward button** runs the enabled [`Command`] with it
    ///   ([`CommandBuilder::pointer_button`]), wherever the pointer is, and the widgets don't see it. Without such a
    ///   command, while a modal popup is open or while the pointer is captured, it is like any other button's.
    /// - A **wheel** event is offered, through [`Widget::wheel`], to the topmost widget under the pointer and then to
    ///   its ancestors, until one scrolls.
    ///
    /// Scroll areas move and clip the pointer for the widgets inside them, as they do when drawing. A container
    /// without a widget but with a background consumes pointer events over it, so clicks don't fall through panels.
    ///
    /// The returned [`EventExecutor`] must be run with [`EventExecutor::execute`]. An unconsumed event can be used by
    /// the host, for example a game reacting to clicks that missed the GUI. Events are always consumed while a modal
    /// popup is open, and pointer events while the pointer is captured.
    ///
    /// Pass pointer events on a popup's own surface to [`handle_popup_input`](Self::handle_popup_input) instead.
    pub fn handle_input<K: KeyboardEvent, M: MouseButtonEvent>(
        &mut self,
        event: InputEvent<K, M>,
    ) -> (EventExecutor, Option<InputEvent<K, M>>) {
        self.handle_input_on(None, event)
    }
    /// Routes one input event on `popup`'s own surface, which the host gave it (see
    /// [`HostCapabilities::popup_surfaces`]), as [`handle_input`](Self::handle_input) does on the root's.
    /// Pointer positions are in the popup surface's coordinates. Key and text events don't belong to a surface, and are
    /// routed the same way whichever of the two gets them.
    ///
    /// Pointer events are returned unconsumed if `popup` isn't on a surface of its own.
    pub fn handle_popup_input<K: KeyboardEvent, M: MouseButtonEvent>(
        &mut self,
        popup: impl Into<NodeId>,
        event: InputEvent<K, M>,
    ) -> (EventExecutor, Option<InputEvent<K, M>>) {
        let popup = popup.into();
        let placed = self
            .popup_index(popup)
            .is_some_and(|index| matches!(self.popups[index].state, PopupState::Placed(_)));
        let pointer_event = matches!(
            event,
            InputEvent::MouseMotion(_) | InputEvent::MouseOut | InputEvent::MouseButton(_) | InputEvent::MouseWheel(_)
        );
        if pointer_event && !placed {
            return (EventExecutor::new(), Some(event));
        }
        self.handle_input_on(Some(popup), event)
    }
    /// Routes one input event on `surface`, the root's or a popup's own. See [`handle_input`](Self::handle_input).
    fn handle_input_on<K: KeyboardEvent, M: MouseButtonEvent>(
        &mut self,
        surface: Option<NodeId>,
        event: InputEvent<K, M>,
    ) -> (EventExecutor, Option<InputEvent<K, M>>) {
        if self.ignores_input(&event) {
            return (EventExecutor::new(), None);
        }
        let Some(kind) = self.input_kind(surface, &event) else {
            return (EventExecutor::new(), Some(event));
        };
        self.check_clipboard();
        // While something from this GUI is dragged, the pointer carries it rather than operating widgets.
        if self.dragging_inside() {
            return (self.drag_input(&kind), None);
        }
        if let Some(command) = self.command_for_press(&kind) {
            return (self.run_command_on_press(&kind, command), None);
        }
        let route = self.route(&kind);
        let Dispatched {
            mut executor,
            hit,
            cursor,
            tooltip_owner,
            mut handled,
            move_focus,
        } = self.dispatch(&kind, &route);
        let captured = route.captured.is_some();
        if kind.is_pointer() {
            self.cursor = cursor.unwrap_or_default();
        }
        if !captured {
            handled |= self.open_context_menu_on_press(&kind, hit, &mut executor);
        }
        self.update_capture(&kind, hit, captured, executor.capture.take());
        if let Some(forward) = move_focus {
            self.move_focus(forward);
        }
        // A modal popup consumes everything.
        handled |= route.modal;
        self.update_tooltip(&kind, tooltip_owner, captured);
        executor.current = None;
        executor.take_events(&mut self.deferred);
        executor.apply_requests(self);
        let unhandled_event = if handled { None } else { Some(event) };
        (executor, unhandled_event)
    }
    /// Whether the GUI ignores `event` because a file dialog is shown. It still sees what ends what was going on: the
    /// pointer leaving, a button's release and the modifiers.
    fn ignores_input<K: KeyboardEvent, M: MouseButtonEvent>(&self, event: &InputEvent<K, M>) -> bool {
        let ends = match event {
            InputEvent::MouseOut | InputEvent::ModifiersChanged(_) => true,
            InputEvent::MouseButton(button) => !button.is_pressed(),
            _ => false,
        };
        self.is_file_dialog_shown() && !ends
    }
    /// The enabled command that `kind` runs, if it is a press of a mouse button with one. None does while a modal popup
    /// is open, since commands belong to the window under it, or while a widget has captured the pointer, as in a drag.
    fn command_for_press(&self, kind: &InputKind) -> Option<CommandId> {
        let InputKind::PointerDown { button, .. } = kind else {
            return None;
        };
        let blocked = self.captured.is_some() || self.popups.iter().any(|popup| popup.modal);
        command::command_for_button(&self.commands, *button).filter(|_| !blocked)
    }
    /// Runs `command` for the press `kind`, which the widgets don't see: it isn't a press of what is under the pointer,
    /// which keeps its hover state and the cursor.
    fn run_command_on_press(&mut self, kind: &InputKind, command: CommandId) -> EventExecutor {
        let mut executor = EventExecutor::new();
        executor.queue_command(command);
        executor.take_events(&mut self.deferred);
        self.update_tooltip(kind, None, false);
        executor
    }
    /// Works out where `kind` goes: through which popups, to which captured widget, along which focus chain, and what
    /// it does as a key if nothing uses it.
    fn route(&self, kind: &InputKind) -> Route {
        let modal = self.popups.iter().rposition(|popup| popup.modal);
        let popups = (0..self.popups.len())
            .rev()
            .map(|index| {
                let popup = &self.popups[index];
                RoutedPopup {
                    node: popup.node,
                    region: self.base_region(popup.node),
                    skipped: popup.state == PopupState::Pending || !self.popup_takes_input(popup.node),
                    modal: Some(index) == modal,
                }
            })
            .collect();
        let captured = self
            .captured
            .filter(|_| kind.is_pointer())
            .map(|id| (id, self.region_of(id)));
        // While a modal popup is open, key and text events go to the focus only if it is inside the popup.
        let focus_within = self.focus_ancestors();
        let focus_chain = match self.focused.filter(|id| self.is_shown(*id)) {
            Some(focused)
                if !kind.is_pointer() && modal.is_none_or(|index| self.is_inside(focused, self.popups[index].node)) =>
            {
                focus_within.clone()
            }
            _ => Vec::new(),
        };
        // While a widget that takes text has the focus, keys without Ctrl, Alt or the logo key are typing, so they
        // don't reach shortcuts. Enter isn't typing in a field that passes it on, so it reaches the default button.
        let typing = match kind {
            InputKind::Key(key) => {
                let Modifiers { ctrl, alt, logo, .. } = key.modifiers;
                !ctrl && !alt && !logo && key.key != Key::Enter && self.focused.is_some_and(|id| self.takes_text(id))
            }
            _ => false,
        };
        let key_action = match kind {
            InputKind::Key(key) => self.key_action(key, typing, modal.is_some()),
            _ => None,
        };
        Route {
            root: self.top_node(),
            root_region: self.base_region(self.top_node()),
            popups,
            modal: modal.is_some(),
            captured,
            focus_chain,
            focus_within,
            typing,
            key_action,
        }
    }
    /// What `key` does if the focused widget and its ancestors don't use it: Tab moves the focus, a command's shortcut
    /// runs it, and the Menu key or Shift+F10 opens the context menu of the focused widget or its nearest ancestor with
    /// one, below the widget. Shortcuts don't work while `typing` (but the Menu key does, for a text field's own menu),
    /// and no shortcuts under a `modal` popup, since commands belong to the window under it, nor the context menus of
    /// what is under it.
    fn key_action(&self, key: &KeyInput, typing: bool, modal: bool) -> Option<KeyAction> {
        if key.pressed && key.key == Key::Tab && (key.modifiers == Modifiers::NONE || key.modifiers == Modifiers::SHIFT)
        {
            return Some(KeyAction::MoveFocus {
                forward: key.modifiers == Modifiers::NONE,
            });
        }
        if !modal
            && !typing
            && let Some(command) = command::command_for_key(&self.commands, key)
        {
            return Some(KeyAction::RunCommand(command));
        }
        let menu_key = key.key == Key::ContextMenu && key.modifiers == Modifiers::NONE
            || key.key == Key::F10 && key.modifiers == Modifiers::SHIFT;
        if key.pressed && !key.repeat && menu_key {
            let focused = self.focused?;
            let owner = (self.context_menu_owner(focused)).filter(|owner| self.takes_context_menu(*owner))?;
            return Some(KeyAction::OpenContextMenu { owner, focused });
        }
        None
    }
    /// A dispatch of `event` through the tree, as nothing has seen it yet.
    fn dispatcher(&mut self, event: InputKind, focus_within: Vec<NodeId>) -> Dispatch<'_> {
        Dispatch {
            nodes: &mut self.nodes,
            theme: &self.theme,
            parents: &self.parents,
            children: &self.children,
            surfaces: &self.tables.surfaces,
            disabled: &self.tables.disabled,
            tooltips: &self.tables.tooltips,
            input: GuiInput {
                event,
                pointer: self.pointer,
                blocked: false,
                taken_inside: false,
                captured: false,
                focused: false,
                focus_within: false,
                modifiers: self.modifiers,
            },
            executor: EventExecutor::new(),
            focus_within,
            skip: Vec::new(),
            hit: None,
            cursor: None,
            tooltip_owner: None,
        }
    }
    /// Routes `kind` along `route`: to the captured widget, then the focus chain, then, if nothing used it, as a key
    /// action, then through the popups and the tree, and last as a wheel event to what is under the pointer.
    fn dispatch(&mut self, kind: &InputKind, route: &Route) -> Dispatched {
        let mut dispatch = self.dispatcher(kind.clone(), route.focus_within.clone());
        if let Some((id, region)) = route.captured {
            dispatch.captured(id, region);
        }
        dispatch.focus_chain(&route.focus_chain, route.root_region);
        let mut handled = dispatch.input.blocked;
        let mut move_focus = None;
        if !handled && let Some(action) = route.key_action {
            match action {
                KeyAction::MoveFocus { forward } => move_focus = Some(forward),
                KeyAction::RunCommand(command) => dispatch.executor.queue_command(command),
                KeyAction::OpenContextMenu { owner, focused } => dispatch
                    .executor
                    .queue_context_menu(owner, ContextMenuAt::Node(focused)),
            }
            dispatch.input.blocked = true;
            handled = true;
        }
        if !kind.is_text() && !route.typing {
            dispatch.popups_and_root(&route.popups, route.root, route.root_region);
            handled = dispatch.input.blocked;
            if let InputKind::Wheel(delta) = kind
                && route.captured.is_none()
            {
                // The wheel scrolls something under the pointer, so it is consumed even if nothing scrolls.
                dispatch.wheel(*delta);
            }
        }
        Dispatched {
            executor: dispatch.executor,
            hit: dispatch.hit,
            cursor: dispatch.cursor,
            tooltip_owner: dispatch.tooltip_owner,
            handled,
            move_focus,
        }
    }
    /// For a press of the secondary button, opens the context menu of what it `hit`, or its nearest ancestor with one,
    /// at the pointer, after the widgets' own events for the press (a list selects the row first). Returns whether it
    /// did.
    fn open_context_menu_on_press(&self, kind: &InputKind, hit: Option<NodeId>, executor: &mut EventExecutor) -> bool {
        let secondary_press = matches!(
            kind,
            InputKind::PointerDown {
                button: PointerButton::Secondary,
                ..
            }
        );
        let Some(owner) = hit
            .filter(|_| secondary_press)
            .and_then(|id| self.context_menu_owner(id))
            .filter(|owner| self.takes_context_menu(*owner))
        else {
            return false;
        };
        let surface = self.pointer_surface;
        let point = self.pointer - self.surface_origin(surface);
        let at = ContextMenuAt::Rect(surface, PhysicalRect::new(point, PhysicalSize::new(1, 1)));
        executor.queue_context_menu(owner, at);
        true
    }
    /// Releases the pointer when the button that captured it is released, or, when one is pressed, gives the capture to
    /// the widget it `hit`, if the button is the primary one or the widget `asked` for it. The primary button also
    /// gives it the focus if it is focusable.
    fn update_capture(&mut self, kind: &InputKind, hit: Option<NodeId>, captured: bool, asked: Option<NodeId>) {
        if captured && matches!(kind, InputKind::PointerUp { button } if *button == self.capture_button) {
            self.captured = None;
            // A slider that was dragged shows the state again.
            self.state_changed();
        } else if !captured
            && let InputKind::PointerDown { button, .. } = kind
            && (*button == PointerButton::Primary || (asked.is_some() && asked == hit))
        {
            // The hit node consumed the press. A container without a widget doesn't capture, nor does a disabled
            // widget.
            self.captured = hit.filter(|id| self.nodes[*id].widget.is_some() && self.is_enabled(*id));
            self.capture_button = *button;
            if *button != PointerButton::Primary {
                return;
            }
            // Clicking a focusable widget focuses it. Either way, the focus indicator stops showing.
            let focused = hit.filter(|id| self.is_focusable(*id)).or(self.focused);
            self.set_focus_state(focused, false);
        }
    }

    /// Clears the hover state of every widget, as if the pointer had left them, when a drag starts or ends.
    pub(crate) fn clear_hover(&mut self) {
        let popups: Vec<_> = self
            .popups
            .iter()
            .rev()
            .map(|popup| RoutedPopup {
                node: popup.node,
                region: self.base_region(popup.node),
                skipped: popup.state == PopupState::Pending,
                modal: false,
            })
            .collect();
        let (root, root_region) = (self.top_node(), self.base_region(self.top_node()));
        let mut dispatch = self.dispatcher(InputKind::PointerLeave, Vec::new());
        dispatch.input.blocked = true;
        dispatch.popups_and_root(&popups, root, root_region);
        let mut executor = dispatch.executor;
        executor.current = None;
        self.deferred.take_events(&mut executor);
        executor.apply_requests(self);
    }

    /// The focused widget and its ancestors, nearest first. Empty without a focused widget.
    pub(crate) fn focus_ancestors(&self) -> Vec<NodeId> {
        let mut ancestors = Vec::new();
        let mut node = self.focused;
        while let Some(id) = node {
            ancestors.push(id);
            node = self.parents.get(id).copied();
        }
        ancestors
    }
    /// The widget with keyboard focus, if any. It sees key and text events first.
    pub fn focused(&self) -> Option<NodeId> {
        self.focused
    }
    /// The widget that captured the pointer by using a press of the primary button (or of another it asked to capture
    /// with), until the button is released. A drag from a widget keeps it until the drag ends. See
    /// [`GuiInput::captured`].
    pub fn pointer_capture(&self) -> Option<NodeId> {
        self.captured.or(self.drag_source)
    }
    /// Whether the theme draws the focus indicator around the focused widget. It does after keyboard navigation (Tab,
    /// or keys that move the focus, like the arrow keys in a menu), and stops after a click. In an inactive window
    /// ([`set_window_active`](Self::set_window_active)) it isn't drawn meanwhile, which doesn't change this.
    pub fn is_focus_visible(&self) -> bool {
        self.focus_visible
    }
    /// Whether the window has the keyboard, as the host last said (see [`set_window_active`](Self::set_window_active)).
    pub fn is_window_active(&self) -> bool {
        self.window_active
    }
    /// Says whether the window the GUI is in has the keyboard, so that keys typed now go to the GUI. While it doesn't,
    /// the focused widget keeps the focus, but the focus indicator and the caret aren't shown, and the caret doesn't
    /// wake the app to blink. A popup on a surface of its own counts as the window.
    ///
    /// A GUI starts with the keyboard, so a host that never says otherwise, such as a game whose GUI is part of its
    /// only window, always shows them.
    pub fn set_window_active(&mut self, active: bool) {
        if self.window_active == active {
            return;
        }
        self.window_active = active;
        if let Some(focused) = self.focused {
            self.tell_focus(focused, |widget, context| widget.window_active_changed(active, context));
            self.needs_redraw = true;
        }
    }
    /// Tells the widget of `id` about its focus with `tell`. Events it queues run with the next events the host runs.
    fn tell_focus(&mut self, id: NodeId, tell: impl FnOnce(&mut dyn Widget, &mut FocusContext)) {
        let Some(widget) = self.nodes.get_mut(id).and_then(|node| node.widget.as_mut()) else {
            return;
        };
        self.deferred.current = Some(CurrentWidget::of(id, widget.as_ref()));
        tell(widget.as_mut(), &mut FocusContext::new(&mut self.deferred));
        self.deferred.current = None;
        let timers = std::mem::take(&mut self.deferred.timers);
        self.add_timers(timers);
    }
    /// Gives `node` keyboard focus. Does nothing if the node isn't [focusable](Widget::focusable) or isn't
    /// shown: show a hidden one ([`set_visibility`](Self::set_visibility)) first.
    /// Whether the focus indicator shows doesn't change.
    ///
    /// A list or tree view gives the focus to its rows ([`Widget::focus_target`]), so that the arrow keys go on from
    /// the selected item; one without items doesn't take it. [`focused`](Self::focused) is then the node inside it.
    /// For other widgets made of several, such as a spin box, use [`set_focus_within`](Self::set_focus_within). A debug
    /// build warns about a node that never takes the focus.
    pub fn set_focus(&mut self, node: impl Into<NodeId>) {
        let node = node.into();
        let target = self.focus_target(node);
        if self.can_focus(target) {
            self.set_focus_state(Some(target), self.focus_visible);
        } else if cfg!(debug_assertions)
            && target == node
            && let Some(widget) = self.nodes.get(node).map(|node| node.widget.as_ref())
            && !widget.is_some_and(|widget| widget.focusable())
        {
            log::warn!("{node:?} was given the focus, but isn't focusable: a control inside it may be");
        }
    }
    /// The node that takes the focus given to `node`: the one its widget names, or itself.
    fn focus_target(&self, node: NodeId) -> NodeId {
        (self.nodes.get(node))
            .and_then(|node| node.widget.as_ref()?.focus_target())
            .unwrap_or(node)
    }
    /// Gives `node` keyboard focus as keyboard navigation does: the focus indicator shows, and the node is scrolled
    /// into view, also if it had the focus already. For app code that takes the user somewhere, such as to the setting
    /// they chose in a search, however they chose it: the indicator shows them where they are. And for widgets that
    /// move the focus with keys of their own, such as the arrow keys in a group of tabs.
    ///
    /// The node can be any control: if it isn't focusable itself, what is inside it gets the focus, as with
    /// [`set_focus_within`](Self::set_focus_within), such as a spin box's text field or a list's rows. Does nothing if
    /// nothing in the node can take the focus or it isn't shown: show the page it is on first.
    pub fn set_focus_from_keyboard(&mut self, node: impl Into<NodeId>) {
        if let Some(target) = self.focus_target_within(node.into()) {
            self.set_focus_state(Some(target), true);
            self.reveal(target);
        }
    }
    /// Gives keyboard focus to `node` if it is focusable, otherwise to its [`focus_target`](Widget::focus_target), such
    /// as a list's rows, or to the first focusable widget inside it in tree order, such as a spin box's text field. For
    /// a label that focuses its control when clicked, as a [`Form`]'s labels do. Whether the focus indicator shows
    /// doesn't change, and the widget is scrolled into view only if it does:
    /// [`set_focus_from_keyboard`](Self::set_focus_from_keyboard) always does both. Does nothing if nothing in `node`
    /// can take the focus or it isn't shown.
    pub fn set_focus_within(&mut self, node: impl Into<NodeId>) {
        if let Some(target) = self.focus_target_within(node.into()) {
            self.set_focus_state(Some(target), self.focus_visible);
        }
    }
    /// What takes the focus given to `node` or anything inside it, if something can.
    fn focus_target_within(&self, node: NodeId) -> Option<NodeId> {
        if !self.is_shown(node) || self.is_hidden(node) {
            return None;
        }
        let target = self.focus_target(node);
        if target != node && self.can_focus(target) {
            return Some(target);
        }
        // What was just shown, such as another page, isn't laid out yet.
        self.focusable_by(node, !self.needs_layout).first().copied()
    }
    /// Takes keyboard focus away from whichever widget has it.
    pub fn clear_focus(&mut self) {
        self.set_focus_state(None, self.focus_visible);
    }
    /// Moves the focus to the next focusable widget in tree order, or the previous one if `forward` is false, wrapping
    /// around, and shows the focus indicator. This is what Tab and Shift+Tab do; widgets such as menus call it for the
    /// arrow keys.
    ///
    /// While a modal popup is open, only the widgets inside it take part. Without a focused widget, the first (or last)
    /// one is focused.
    pub fn move_focus(&mut self, forward: bool) {
        let order = self.focus_order();
        if order.is_empty() {
            return;
        }
        let next = match self.focused.and_then(|id| order.iter().position(|node| *node == id)) {
            Some(index) if forward => order[(index + 1) % order.len()],
            Some(index) => order[(index + order.len() - 1) % order.len()],
            None if forward => order[0],
            None => order[order.len() - 1],
        };
        self.set_focus_state(Some(next), true);
    }
    pub(crate) fn set_focus_state(&mut self, focused: Option<NodeId>, visible: bool) {
        if self.focused != focused {
            // A field that was being typed in shows the state again.
            self.state_changed();
            if let Some(id) = self.focused {
                self.tell_focus(id, |widget, context| widget.focus_changed(false, context));
            }
            if let Some(id) = focused {
                let window_active = self.window_active;
                self.tell_focus(id, |widget, context| {
                    widget.focus_changed(true, context);
                    if !window_active {
                        widget.window_active_changed(false, context);
                    }
                });
            }
            if visible {
                // Keyboard navigation scrolls the newly focused widget into view.
                self.reveal = focused.map(Reveal::node);
            }
        }
        if self.focused != focused || self.focus_visible != visible {
            self.focused = focused;
            self.focus_visible = visible;
            self.needs_redraw = true;
        }
    }
    /// Whether the widget of `id` takes text input (see [`Widget::text_input_area`]).
    pub(crate) fn takes_text(&self, id: NodeId) -> bool {
        self.nodes
            .get(id)
            .and_then(|node| Some(node.widget.as_ref()?.text_input_area(&node.area).is_some()))
            .unwrap_or(false)
    }
    /// Where and what the focused widget takes as text input: the caret, in the coordinates of
    /// [`set_root_area`](Self::set_root_area), with scrolling applied, and the kind of text. `None` if the focused
    /// widget doesn't take text, or nothing has the focus.
    ///
    /// Hosts enable the platform's input method (IME) while this is `Some`, tell it the area, so that its candidate
    /// window appears next to the caret, and tell it the purpose, so that it doesn't learn from or suggest a password.
    pub fn text_input(&self) -> Option<TextInput> {
        let id = self.focused.filter(|id| self.is_shown(*id))?;
        let node = self.nodes.get(id)?;
        let widget = node.widget.as_ref()?;
        let rect = widget.text_input_area(&node.area)?;
        Some(TextInput {
            area: rect.translate(self.region_of(id).offset),
            purpose: widget.text_input_purpose(),
        })
    }
    /// As [`text_input`](Self::text_input), but with the area in the coordinates of `popup`'s own surface (see
    /// [`HostCapabilities::popup_surfaces`]), wherever the focused widget is.
    ///
    /// For hosts whose windowing system takes the area relative to the surface with the text input focus, as Wayland
    /// does: while that is a popup's surface, this is the area to give it. Which surface it is, is the windowing
    /// system's choice: some give a popup with a grab the focus, and others leave it with the window.
    pub fn popup_text_input(&self, popup: impl Into<NodeId>) -> Option<TextInput> {
        let input = self.text_input()?;
        Some(TextInput {
            area: input.area.translate(-self.surface_origin(Some(popup.into()))),
            ..input
        })
    }
    pub(crate) fn is_focusable(&self, id: NodeId) -> bool {
        self.nodes
            .get(id)
            .and_then(|node| node.widget.as_ref())
            .is_some_and(|widget| widget.focusable())
            && self.is_enabled(id)
    }
    /// Whether `node` accepts input: it exists, and neither it nor any of its ancestors is disabled (see
    /// [`set_enabled`](Self::set_enabled)).
    pub fn is_enabled(&self, node: impl Into<NodeId>) -> bool {
        let node = node.into();
        self.nodes.contains_key(node) && !Self::disabled_in(&self.tables.disabled, &self.parents, node)
    }
    /// Enables or disables `node` and everything inside it, and requests a redraw. A disabled widget is drawn in its
    /// disabled state, can't take the focus, sees no input but pointer events (always blocked, so it clears its hover
    /// state), and assistive technology sees it disabled and can't act on it; widgets need no code of their own for
    /// it. Disabling a node takes the focus and the pointer capture from anything inside it. Does nothing if the node
    /// has been deleted.
    ///
    /// A node is enabled only if it and all its ancestors are, so disabling a container disables every control in it,
    /// such as the settings that only apply while a check box is on. Builders take the starting state with
    /// [`Builder::enabled`].
    pub fn set_enabled(&mut self, node: impl Into<NodeId>, enabled: bool) {
        let node = node.into();
        if !self.nodes.contains_key(node) || enabled != self.tables.disabled.contains_key(node) {
            return;
        }
        if enabled {
            self.tables.disabled.remove(node);
        } else {
            self.tables.disabled.insert(node, ());
            if self.focused.is_some_and(|id| self.is_inside(id, node)) {
                self.set_focus_state(None, self.focus_visible);
            }
            if self.captured.is_some_and(|id| self.is_inside(id, node)) {
                self.captured = None;
            }
        }
        self.needs_redraw = true;
    }
    /// The default button, which Enter triggers, if there is one and it hasn't been deleted.
    pub fn default_button(&self) -> Option<WidgetId<Button>> {
        self.default_button
            .filter(|button| self.nodes.contains_key((*button).into()))
    }
    /// Makes `button` the default button, the one Enter triggers, or removes the default with `None`. There is one
    /// default button, so this replaces the one before. The default button is drawn as
    /// [`VisualRole::BUTTON_DEFAULT`] (green in the built-in themes), whatever its role.
    ///
    /// Enter triggers it when nothing used the key first: a focused multi-line text field or other button uses
    /// Enter itself, but a single-line text field without an [`on_submit`](TextFieldBuilder::on_submit) handler
    /// doesn't, nor does a list without an [`on_activated`](ListViewBuilder::on_activated) handler, so Enter in a form
    /// triggers its default button. A double-click on an item of such a list does too. Like any key, it doesn't reach a
    /// default button below a modal popup, or a disabled one. A dialog makes its confirming button the default while it
    /// is shown.
    ///
    /// Only a push button can be the default, so a check box doesn't compile:
    ///
    /// ```compile_fail,E0308
    /// # use frit::*;
    /// # fn example(gui: &mut Gui) {
    /// let check = Button::checkbox_builder("Remember me").build(gui, |_, _| {});
    /// gui.set_default_button(Some(check));
    /// # }
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if the button's command role is destructive ([`CommandRole::is_destructive`]): a destructive action is
    /// never the default (DESIGN.md, principle 9).
    pub fn set_default_button(&mut self, button: Option<WidgetId<Button>>) {
        if let Some(old) = self.default_button.take()
            && let Some(widget) = self.get_widget_mut(old)
        {
            widget.is_default = false;
        }
        if let Some(button) = button
            && let Some(widget) = self.get_widget_mut(button)
        {
            assert!(
                widget.can_be_default(),
                "the default button's role can't be destructive"
            );
            widget.is_default = true;
            self.default_button = Some(button);
        }
    }
    /// Does what Enter does when nothing used it: presses the default button, if there is one that is enabled and
    /// shown. Its events run with the next events the host runs, or in the same run if a handler called this. For
    /// widgets with another way to say that the user is done, such as a double-click on an item of a list.
    pub fn press_default_button(&mut self) {
        if let Some(button) = self.default_button().map(NodeId::from)
            && self.can_focus(button)
        {
            let mut executor = self.handle_accessibility_action(&crate::accessibility::click(button));
            self.deferred.take_events(&mut executor);
        }
    }
    /// Whether `node` or one of its ancestors is in `disabled`.
    pub(crate) fn disabled_in(
        disabled: &SecondaryMap<NodeId, ()>,
        parents: &SecondaryMap<NodeId, NodeId>,
        node: NodeId,
    ) -> bool {
        let mut next = Some(node);
        while let Some(id) = next {
            if disabled.contains_key(id) {
                return true;
            }
            next = parents.get(id).copied();
        }
        false
    }
    /// Whether `id` is `ancestor` or one of its descendants.
    pub(crate) fn is_inside(&self, id: NodeId, ancestor: NodeId) -> bool {
        let mut node = Some(id);
        while let Some(current) = node {
            if current == ancestor {
                return true;
            }
            node = self.parents.get(current).copied();
        }
        false
    }
    /// The focusable widgets in tree order: in the topmost modal popup if one is open, otherwise in the root. Hidden
    /// nodes and their children are left out.
    ///
    /// Tree order follows the visual order: the children of a box or grid with a reversed direction, whose first child
    /// is at the right or bottom, are visited last to first.
    pub(crate) fn focus_order(&self) -> Vec<NodeId> {
        let scope = self
            .popups
            .iter()
            .rev()
            .find(|popup| popup.modal)
            .map_or(self.top_node(), |popup| popup.node);
        self.focusable_in(scope)
    }
    /// The focusable widgets in tree order in `scope`, including `scope` itself, leaving out hidden nodes and their
    /// children, as in [`focus_order`](Self::focus_order).
    pub(crate) fn focusable_in(&self, scope: NodeId) -> Vec<NodeId> {
        self.focusable_by(scope, true)
    }
    /// As [`focusable_in`](Self::focusable_in), but what the last layout hid, for lack of space or because of its style
    /// then, is left out only if `laid_out`.
    fn focusable_by(&self, scope: NodeId, laid_out: bool) -> Vec<NodeId> {
        fn visit(gui: &Gui, id: NodeId, laid_out: bool, order: &mut Vec<NodeId>) {
            let Some(node) = gui.nodes.get(id) else {
                return;
            };
            if (laid_out && node.area.hidden) || node.style.visibility != Visibility::Visible {
                return;
            }
            if gui.is_focusable(id) {
                order.push(id);
            }
            let reversed = matches!(node.style.direction, Direction::RowReverse | Direction::ColumnReverse)
                && node.style.layout != Layout::Stack;
            let children = gui.children.get(id).map(Vec::as_slice).unwrap_or_default();
            if reversed {
                children
                    .iter()
                    .rev()
                    .for_each(|child| visit(gui, *child, laid_out, order));
            } else {
                children.iter().for_each(|child| visit(gui, *child, laid_out, order));
            }
        }
        let mut order = Vec::new();
        visit(self, scope, laid_out, &mut order);
        order
    }
}
