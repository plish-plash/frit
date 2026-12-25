//! Tests that run without a GPU device or a window.

mod accessibility;
mod action_bar;
mod breadcrumbs;
mod button;
mod canvas;
mod clipboard;
mod command;
mod context_menu;
mod default_button;
mod dialog;
mod document;
mod drag;
mod enabled;
mod events;
mod expander;
mod feed;
mod file_dialog;
mod focus;
mod follow;
mod form;
mod framing;
mod group;
mod image_view;
mod input;
mod list;
mod more;
mod paragraph;
mod picture;
mod popover;
mod popup;
mod progress;
mod scroll;
mod segmented;
mod setters;
mod shrink;
mod slider;
mod spin;
mod split;
mod splitter;
mod table;
mod text;
mod text_scroll;
mod timer;
mod titlebar;
mod tooltip;
mod tree;
mod tree_view;

use std::{cell::RefCell, rc::Rc};

use crate::*;

/// The built-in light theme with a grid unit of one logical pixel, so that style lengths in tests are pixels, and no
/// window or panel padding, so that the root's content and a scroll area's are where tests put them; tests of padding
/// use [`padded_gui`]. Loading it parses the font and decodes the atlas, so it is loaded once per test thread.
fn theme() -> Rc<Theme> {
    thread_local! {
        static THEME: Rc<Theme> = {
            let extension = Extension::from_bytes(
                "test grid",
                b"metrics:\n  grid: 1\n  window.padding: 0\n  panel.padding: 0\n",
            )
            .unwrap();
            Rc::new(Theme::light().extend(&extension).unwrap())
        };
    }
    THEME.with(Rc::clone)
}

/// The built-in light theme with a grid unit of one logical pixel, and its own window and panel padding.
fn padded_theme() -> Rc<Theme> {
    thread_local! {
        static THEME: Rc<Theme> = {
            let extension = Extension::from_bytes("test grid", b"metrics:\n  grid: 1\n").unwrap();
            Rc::new(Theme::light().extend(&extension).unwrap())
        };
    }
    THEME.with(Rc::clone)
}

/// The theme's value for `role`, in logical pixels, so that tests don't depend on the built-in theme's sizes.
pub(crate) fn metric(gui: &Gui, role: MetricRole) -> i32 {
    gui.theme().metric(role).unwrap() as i32
}

/// A GUI with the bundled light theme, a grid unit of one logical pixel and no window or panel padding, laid out in an
/// 800 × 600 area. No GPU device is needed.
pub(crate) fn test_gui() -> Gui {
    let mut gui = Gui::new(theme());
    gui.set_root_area(PhysicalRect::new(PhysicalPoint::origin(), PhysicalSize::new(800, 600)));
    gui
}

/// A GUI like [`test_gui`]'s, with the theme's window and panel padding, for tests of borders and padding.
pub(crate) fn padded_gui() -> Gui {
    let mut gui = Gui::new(padded_theme());
    gui.set_root_area(PhysicalRect::new(PhysicalPoint::origin(), PhysicalSize::new(800, 600)));
    gui
}

/// The sides of `node`'s surface that aren't drawn, since they merged with the borders around it.
pub(crate) fn open_sides(gui: &Gui, node: impl Into<NodeId>) -> Sides {
    gui.tables.open_sides.get(node.into()).copied().unwrap_or(Sides::NONE)
}

/// A synthetic keyboard event.
#[derive(Debug, PartialEq)]
pub(crate) struct Keyboard {
    pub key: Option<Key>,
    pub modifiers: Modifiers,
    pub pressed: bool,
    pub repeat: bool,
}

impl KeyboardEvent for Keyboard {
    fn key(&self) -> Option<Key> {
        self.key
    }
    fn modifiers(&self) -> Modifiers {
        self.modifiers
    }
    fn is_pressed(&self) -> bool {
        self.pressed
    }
    fn is_repeat(&self) -> bool {
        self.repeat
    }
}

/// A synthetic mouse button event.
#[derive(Debug, PartialEq)]
pub(crate) struct Mouse {
    pub button: PointerButton,
    pub pressed: bool,
}

impl MouseButtonEvent for Mouse {
    fn button(&self) -> PointerButton {
        self.button
    }
    fn is_pressed(&self) -> bool {
        self.pressed
    }
}

pub(crate) type Event = InputEvent<Keyboard, Mouse>;

impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InputEvent::Keyboard(key) => write!(f, "Keyboard({key:?})"),
            InputEvent::Text(text) => write!(f, "Text({text:?})"),
            InputEvent::Preedit { text, cursor } => write!(f, "Preedit({text:?}, {cursor:?})"),
            InputEvent::MouseMotion(point) => write!(f, "MouseMotion({point:?})"),
            InputEvent::MouseButton(mouse) => write!(f, "MouseButton({mouse:?})"),
            InputEvent::MouseOut => write!(f, "MouseOut"),
            InputEvent::MouseWheel(delta) => write!(f, "MouseWheel({delta:?})"),
            InputEvent::ModifiersChanged(modifiers) => write!(f, "ModifiersChanged({modifiers:?})"),
        }
    }
}

impl PartialEq for Event {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (InputEvent::Keyboard(a), InputEvent::Keyboard(b)) => a == b,
            (InputEvent::Text(a), InputEvent::Text(b)) => a == b,
            (InputEvent::Preedit { text: a, cursor: c }, InputEvent::Preedit { text: b, cursor: d }) => {
                a == b && c == d
            }
            (InputEvent::MouseMotion(a), InputEvent::MouseMotion(b)) => a == b,
            (InputEvent::MouseButton(a), InputEvent::MouseButton(b)) => a == b,
            (InputEvent::MouseOut, InputEvent::MouseOut) => true,
            (InputEvent::MouseWheel(a), InputEvent::MouseWheel(b)) => a == b,
            (InputEvent::ModifiersChanged(a), InputEvent::ModifiersChanged(b)) => a == b,
            _ => false,
        }
    }
}

pub(crate) fn motion(x: i32, y: i32) -> Event {
    InputEvent::MouseMotion(PhysicalPoint::new(x, y))
}
pub(crate) fn press() -> Event {
    InputEvent::MouseButton(Mouse {
        button: PointerButton::Primary,
        pressed: true,
    })
}
pub(crate) fn release() -> Event {
    InputEvent::MouseButton(Mouse {
        button: PointerButton::Primary,
        pressed: false,
    })
}
/// The wheel turned by `lines` toward the user, which scrolls down.
pub(crate) fn wheel_down(lines: f32) -> Event {
    InputEvent::MouseWheel(WheelDelta::Lines(euclid::Vector2D::new(0.0, -lines)))
}
/// A GUI whose root is a column holding `children` at their measured sizes, from the top left. Laid out.
pub(crate) fn column_gui(gui: &mut Gui, children: &[NodeId]) {
    let root = NodeBuilder::new()
        .modify_style(|style| {
            style.direction = Direction::Column;
            style.cross_align = Align::Start;
        })
        .children(children.iter().copied())
        .build(gui);
    gui.set_root(root);
    gui.layout();
}
/// An anchor that places a popup with its top left corner at `(x, y)`, if it fits there: the pointer, just above that
/// point. The pointer is only moved, without an event.
pub(crate) fn anchor_at(gui: &mut Gui, x: i32, y: i32) -> PopupAnchor {
    gui.pointer = PhysicalPoint::new(x, y - 1);
    PopupAnchor::Pointer
}
/// What a button shows: its children, or those of the row inside it that holds an icon and a label, or a content
/// button's children.
pub(crate) fn button_content(gui: &Gui, button: impl Into<NodeId>) -> Vec<NodeId> {
    let children = gui.children(button.into());
    match children {
        [row] if gui.nodes.get(*row).is_some_and(|node| node.widget.is_none()) && !gui.children(*row).is_empty() => {
            gui.children(*row).to_vec()
        }
        _ => children.to_vec(),
    }
}
/// Moves the pointer to the center of `node`, presses the primary button and releases it.
pub(crate) fn click(gui: &mut Gui, node: impl Into<NodeId>) {
    let center = gui.area(node.into()).unwrap().content_rect.center();
    send(gui, InputEvent::MouseMotion(center));
    send(gui, press());
    send(gui, release());
}
/// The items of the open menu `menu`, in order.
pub(crate) fn menu_items(gui: &Gui, menu: NodeId) -> Vec<NodeId> {
    gui.widget_id::<PopupMenu>(menu).unwrap().items(gui)
}
/// A press of `key` with `modifiers`.
pub(crate) fn key(modifiers: Modifiers, key: Key) -> Event {
    InputEvent::Keyboard(Keyboard {
        key: Some(key),
        modifiers,
        pressed: true,
        repeat: false,
    })
}
/// A repeat of `key`, held with no modifiers.
pub(crate) fn key_repeat(key: Key) -> Event {
    InputEvent::Keyboard(Keyboard {
        key: Some(key),
        modifiers: Modifiers::NONE,
        pressed: true,
        repeat: true,
    })
}
/// A release of `key`, with no modifiers.
pub(crate) fn key_up(key: Key) -> Event {
    InputEvent::Keyboard(Keyboard {
        key: Some(key),
        modifiers: Modifiers::NONE,
        pressed: false,
        repeat: false,
    })
}
/// A press of `key` with no modifiers.
pub(crate) fn tap(key: Key) -> Event {
    self::key(Modifiers::NONE, key)
}

/// Does what [`Gui::render`] does to the invalidation flags, without a GPU: lays out if needed, and clears the redraw
/// request.
pub(crate) fn draw(gui: &mut Gui) {
    gui.layout();
    gui.needs_redraw = false;
}

/// Draws a frame, as a host would before the next event, then routes `event` and runs the events it raised. Returns
/// whether a new frame is needed and the unhandled event.
pub(crate) fn send(gui: &mut Gui, event: Event) -> (bool, Option<Event>) {
    draw(gui);
    let (executor, unhandled) = gui.handle_input(event);
    executor.execute(gui, &mut ());
    (gui.needs_redraw(), unhandled)
}

/// What a [`Probe`] saw: its name and the flags of the event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Seen {
    pub name: &'static str,
    pub blocked: bool,
    pub captured: bool,
    pub focused: bool,
}

pub(crate) type Log = Rc<RefCell<Vec<Seen>>>;

/// A widget that records every event it sees, and responds with `respond`.
pub(crate) struct Probe {
    name: &'static str,
    size: PhysicalSize,
    log: Log,
    respond: fn(&GuiInput, &Area) -> InputAction,
    pub focusable: bool,
}

impl Probe {
    /// Passes every event.
    pub fn pass(_: &GuiInput, _: &Area) -> InputAction {
        InputAction::Pass
    }
    /// Blocks events when the pointer is over it, like a button.
    pub fn block_over(input: &GuiInput, area: &Area) -> InputAction {
        if input.pointer_over(area.content_rect) {
            InputAction::Block
        } else {
            InputAction::Pass
        }
    }

    pub fn create(
        gui: &mut Gui,
        log: &Log,
        name: &'static str,
        size: PhysicalSize,
        respond: fn(&GuiInput, &Area) -> InputAction,
    ) -> WidgetId<Probe> {
        gui.create_widget(
            Style::default(),
            Probe {
                name,
                size,
                log: log.clone(),
                respond,
                focusable: false,
            },
        )
    }
}
impl Widget for Probe {
    fn measure(&mut self, _available_space: PhysicalSizeLimit, _context: &mut LayoutContext) -> PhysicalSize {
        self.size
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let area = context.area();
        self.log.borrow_mut().push(Seen {
            name: self.name,
            blocked: input.blocked,
            captured: input.captured,
            focused: input.focused,
        });
        (self.respond)(input, area)
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn focusable(&self) -> bool {
        self.focusable
    }
}

/// The names of the probes that saw events, in order, and clears the log.
pub(crate) fn take_names(log: &Log) -> Vec<&'static str> {
    log.borrow_mut().drain(..).map(|seen| seen.name).collect()
}

#[test]
fn gui_without_device() {
    let mut gui = test_gui();
    let label = Label::builder("Hello").build(&mut gui);
    let root = NodeBuilder::new().child(label).build(&mut gui);
    gui.set_root(root);
    gui.layout();
    let area = gui.area(label).unwrap();
    assert!(!area.hidden);
    assert!(area.content_rect.width() > 0 && area.content_rect.height() > 0);
}

#[test]
fn label_draws_text_wrapped_as_measured() {
    let mut gui = test_gui();
    let label = Label::builder("Several words that wrap onto more than one line at this width").build(&mut gui);
    let root = NodeBuilder::new()
        .modify_style(|style| {
            style.cross_align = Align::Start;
            style.max_size = SizeLimit::new(Limit::Max(150), Limit::Unbounded);
        })
        .child(label)
        .build(&mut gui);
    gui.set_root(root);
    gui.layout();
    let area = gui.area(label).unwrap().clone();
    assert!(area.content_rect.width() <= 150);
    let drawn = gui.get_widget_mut(label).unwrap().drawn_size();
    assert_eq!(drawn, area.content_rect.size);
}

#[test]
fn a_labels_text_is_read_and_changed_through_its_handle() {
    let mut gui = test_gui();
    let label = Label::builder("Old").build(&mut gui);
    gui.set_root(label);
    gui.layout();
    assert_eq!(label.text(&gui), "Old");
    label.set_text(&mut gui, "New");
    assert!(gui.needs_layout());
    assert_eq!(label.text(&gui), "New");
    gui.layout();
    label.set_rich_text(
        &mut gui,
        [("Very ", SpanStyle::default()), ("new", SpanStyle::weight(700))],
    );
    assert!(gui.needs_layout());
    assert_eq!(label.text(&gui), "Very new");
    gui.delete(label);
    assert_eq!(label.text(&gui), "");
}

#[test]
fn a_word_wider_than_its_label_is_broken() {
    let mut gui = test_gui();
    let path = "/home/me/a/very/long/path/without/any/spaces/to/break/it/at.txt";
    let size = |gui: &mut Gui, text: &str, width: Limit| {
        let label = Label::builder(text).build(gui);
        let root = NodeBuilder::new()
            .modify_style(|style| {
                style.cross_align = Align::Start;
                style.max_size = SizeLimit::new(width, Limit::Unbounded);
            })
            .child(label)
            .build(gui);
        gui.set_root(root);
        gui.layout();
        gui.area(label).unwrap().content_rect.size
    };
    let line = size(&mut gui, path, Limit::Unbounded);
    let broken = size(&mut gui, path, Limit::Max(150));
    assert!(line.width > 150 && broken.width <= 150);
    assert!(broken.height >= line.height * (line.width / 150));
    // Words that fit on a line aren't broken: the second goes on a line of its own.
    let word = size(&mut gui, "unbroken", Limit::Unbounded);
    let two = size(&mut gui, "unbroken unbroken", Limit::Max(word.width * 3 / 2));
    assert_eq!(two, PhysicalSize::new(word.width, word.height * 2));
}

// Scaling

#[test]
fn scale_factor_change_requests_layout() {
    let mut gui = test_gui();
    draw(&mut gui);
    gui.set_scale_factor(1.0);
    assert!(!gui.needs_layout(), "the scale didn't change");
    gui.set_scale_factor(1.5);
    assert!(gui.needs_layout());
}

#[test]
fn widgets_scale_with_the_gui() {
    let mut gui = test_gui();
    let label = Label::builder("Hello").build(&mut gui);
    let button = Button::builder("OK").build(&mut gui, |_| {});
    let root = NodeBuilder::new()
        .modify_style(|style| {
            style.direction = Direction::Column;
            style.cross_align = Align::Start;
        })
        .child(label)
        .child(button)
        .build(&mut gui);
    gui.set_root(root);
    gui.layout();
    let size = |gui: &Gui, node: NodeId| gui.area(node).unwrap().content_rect.size;
    let label_1x = size(&gui, label.into());
    let button_size = PhysicalSize::new(
        metric(&gui, MetricRole::BUTTON_MIN_WIDTH),
        metric(&gui, MetricRole::CONTROL_HEIGHT),
    );
    assert_eq!(size(&gui, button.into()), button_size);

    gui.set_scale_factor(2.0);
    gui.layout();
    // The button's minimum size is in logical pixels.
    assert_eq!(size(&gui, button.into()), button_size * 2);
    // Text is shaped at twice the size, so it is about twice as large, give or take a pixel of rounding.
    let label_2x = size(&gui, label.into());
    assert!(
        (label_2x.width - 2 * label_1x.width).abs() <= 2,
        "{label_1x:?} at 2x is {label_2x:?}"
    );
    assert!(
        (label_2x.height - 2 * label_1x.height).abs() <= 2,
        "{label_1x:?} at 2x is {label_2x:?}"
    );
    // The label draws the text it measured.
    let drawn = gui.get_widget_mut(label).unwrap().drawn_size();
    assert_eq!(drawn, label_2x);
}

#[test]
#[should_panic(expected = "scale factor must be positive")]
fn zero_scale_factor_panics() {
    test_gui().set_scale_factor(0.0);
}

#[test]
fn set_theme_lays_out_again() {
    let mut gui = test_gui();
    let label = Label::builder("Hello").build(&mut gui);
    let field = TextField::builder("Name").text("Ada").build(&mut gui, |_, _| {});
    let root = NodeBuilder::new()
        .modify_style(|style| {
            style.direction = Direction::Column;
            style.cross_align = Align::Start;
        })
        .child(label)
        .child(field)
        .build(&mut gui);
    gui.set_root(root);
    gui.layout();
    let size = |gui: &Gui, node: NodeId| gui.area(node).unwrap().measured_size;
    let (label_size, field_size) = (size(&gui, label.into()), size(&gui, field.into()));
    let light_background = gui.background_color();

    gui.set_theme(Rc::new(Theme::dark())).unwrap();
    assert_ne!(gui.background_color(), light_background);
    assert!(gui.needs_layout && gui.needs_redraw());
    gui.layout();
    // The built-in themes share their fonts and sizes, so the text is shaped and laid out the same.
    assert_eq!(size(&gui, label.into()), label_size);
    assert_eq!(size(&gui, field.into()), field_size);
    assert_eq!(field.text(&gui), "Ada");
}

#[test]
fn set_theme_checks_the_roles() {
    const ROLES: RoleSet = RoleSet {
        colors: &[ColorRole::new("status.error")],
        ..RoleSet::EMPTY
    };
    let mut source = frit_asset::MemorySource::new("test").with("extension.yaml", b"colors: { status.error: accent }");
    let extension = Extension::load(&mut source, "extension.yaml").unwrap();
    let mut gui = Gui::new(Rc::new(Theme::light()));
    // The plain light theme lacks the app's role.
    assert_eq!(gui.set_roles(ROLES).unwrap_err().roles, ["color status.error"]);
    gui.set_theme(Rc::new(Theme::light().extend(&extension).unwrap()))
        .unwrap();
    gui.set_roles(ROLES).unwrap();
    // A theme without the role is refused, and the current one stays.
    let current = gui.theme().clone();
    assert!(gui.set_theme(Rc::new(Theme::dark())).is_err());
    assert!(Rc::ptr_eq(gui.theme(), &current));
    gui.set_theme(Rc::new(Theme::dark().extend(&extension).unwrap()))
        .unwrap();
}

#[test]
#[should_panic(expected = "surface role `sidebar` isn't in the app's RoleSet")]
fn a_role_the_app_didnt_declare_panics() {
    let mut gui = Gui::new(Rc::new(Theme::light()));
    // Falling back to a built-in role, it needs no declaring.
    Gui::column().surface(SurfaceRole::new("panel.sidebar")).build(&mut gui);
    Gui::column().surface(SurfaceRole::new("sidebar")).build(&mut gui);
}

/// Takes `gui`'s host requests, and keeps those `f` picks.
fn host_requests<T>(gui: &mut Gui, f: impl FnMut(HostRequest) -> Option<T>) -> Vec<T> {
    gui.take_host_requests().into_iter().filter_map(f).collect()
}
/// Takes `gui`'s host requests, and keeps its popup events.
fn popup_events(gui: &mut Gui) -> Vec<PopupEvent> {
    host_requests(gui, |request| match request {
        HostRequest::Popup(event) => Some(event),
        _ => None,
    })
}
/// Takes `gui`'s host requests, and keeps what it asked of its window.
fn window_requests(gui: &mut Gui) -> Vec<WindowRequest> {
    host_requests(gui, |request| match request {
        HostRequest::Window(request) => Some(request),
        _ => None,
    })
}
/// Takes `gui`'s host requests, and keeps the dialogs it asked windows for.
fn dialog_requests(gui: &mut Gui) -> Vec<DialogRequest> {
    host_requests(gui, |request| match request {
        HostRequest::OpenDialog(request) => Some(request),
        _ => None,
    })
}
/// Takes `gui`'s host requests, and keeps the first dialog response, in a dialog's window.
fn dialog_response(gui: &mut Gui) -> Option<DialogResponse> {
    host_requests(gui, |request| match request {
        HostRequest::DialogResponse(response) => Some(response),
        _ => None,
    })
    .into_iter()
    .next()
}
/// Takes `gui`'s host requests, and keeps the file dialogs it asked for.
fn file_dialog_requests(gui: &mut Gui) -> Vec<FileDialogRequest> {
    host_requests(gui, |request| match request {
        HostRequest::FileDialog(request) => Some(request),
        _ => None,
    })
}
/// Takes `gui`'s host requests, and keeps the first drag for the host to run.
fn platform_drag(gui: &mut Gui) -> Option<DragData> {
    host_requests(gui, |request| match request {
        HostRequest::Drag(data) => Some(data),
        _ => None,
    })
    .into_iter()
    .next()
}
