//! A retained-mode GUI that enforces good UI practice: widgets, layout, input routing, deferred events,
//! theming and rendering.
//!
//! **This crate doesn't open windows.** A desktop app also needs a backend, which does: `frit-winit`, for simple
//! cross-platform apps, or `frit-wayland`, for apps that should feel native on Linux. Both run apps written against
//! `frit-app`.
//!
//! `frit` doesn't depend on a windowing library. Its host converts input events into [`InputEvent`]s, runs the events
//! that widgets queue, and renders the GUI with its own wgpu device (see [Embedding](#embedding)). The backends are
//! ready-made hosts, and a game engine can be a host too.
//!
//! This crate re-exports what apps need from the crates below it (colors, layout styles, asset sources and images, and
//! the theme's roles), so `use frit::*` is usually all an app needs to build its GUI, and hosts find the GPU types they
//! pass in [`render`]. See DESIGN.md in the repository for the principles behind the API.
//!
//! # Concepts
//!
//! - **The tree.** A [`Gui`] owns a tree of nodes. Each node has a layout [`Style`], a computed [`Area`] and optionally
//!   a [`Widget`]. A node without a widget is a plain container. Nodes are identified by [`NodeId`], and nodes with a
//!   widget also by a typed [`WidgetId<T>`]. Apps never hold references to widgets; they change them through methods on
//!   `WidgetId<T>` that take `&mut Gui`.
//! - **Builders.** Trees are built bottom-up with builders, which each widget type creates (`Button::builder(label)`,
//!   `Label::builder(text)`, ...), and [`Gui::column`], [`Gui::row`], [`Gui::grid`] and [`Gui::stack`] for plain
//!   containers. A builder's `build` creates the node and returns its id, so it can be passed to a parent's `child`.
//!   The methods every builder shares, such as `grow` and `parent`, come from the [`Builder`] and [`ContainerBuilder`]
//!   traits.
//! - **Layout** is constraint-based, with no absolute positioning: see [`Style`], [`Layout`] and [`Align`]. The tree is
//!   laid out again before rendering whenever something changed, measuring again only the nodes that changed, their
//!   ancestors, and those offered a different space.
//! - **Input.** [`Gui::handle_input`] routes an event to the widgets, topmost first. Each returns an [`InputAction`].
//!   Events no widget consumed are given back to the host.
//! - **Deferred events.** Widgets never call app code while input is being routed. They queue [`EventFn`]s through
//!   their [`InputContext`] on an [`EventExecutor`], and the host runs them afterwards with [`EventExecutor::execute`].
//!   Handlers get an [`EventContext`] with mutable access to the [`Gui`] and to app state.
//! - **Showing the app's state.** A handler can change what widgets show itself, but it is simpler for it to change
//!   only the app's state, which widgets follow: `label.follow(gui, |app: &App| app.status())` runs again after every
//!   batch of handlers, so nothing that shows a value can be forgotten when it changes. See [`Gui::follow_state`].
//! - **Commands.** An action the app offers, such as Save, is a [`Command`]: defined once with its name, icon, shortcut
//!   and handler, and shown by the controls built from it ([`Button::command_builder`]), which are enabled and disabled
//!   with it, by the app's state if it says how ([`CommandBuilder::enabled_if`]). Its shortcut works anywhere in the
//!   window, and so does the mouse's back or forward button, if it has one.
//! - **Accessibility.** Widgets describe themselves to assistive technology; see [`accessibility`].
//! - **Theming.** Widgets don't choose colors or images: they name roles ([`ColorRole`], [`VisualRole`]), and the
//!   [`Theme`] (from `frit-theme`) says how each looks. It has built-in light and dark themes, and loads others from
//!   any asset source, without a GPU device. Widgets draw roles through their [`DrawContext`].
//!
//! # Example
//!
//! A function that builds a small UI for an app whose state is a `Document`. Pass both to `frit_winit::run` to show it
//! in a window.
//!
//! ```no_run
//! use frit::*;
//!
//! struct Document {
//!     saved: bool,
//! }
//!
//! fn build_gui(gui: &mut Gui) -> NodeId {
//!     let status = Label::builder("").build(gui);
//!     // The label shows this from now on, whatever changes the document.
//!     status.follow(gui, |document: &Document| {
//!         if document.saved { "Saved" } else { "Not saved yet" }
//!     });
//!     let save = Button::builder("Save").build(gui, |mut context| {
//!         // Runs after input dispatch, with mutable access to the app's state (and to the whole GUI).
//!         context.app::<Document>().saved = true;
//!     });
//!     // Enter presses it, and the theme draws it as the default button.
//!     gui.set_default_button(Some(save));
//!     // The theme spaces the layout, by what each space separates.
//!     Gui::column()
//!         .gap(MetricRole::SPACING_RELATED)
//!         .child(status)
//!         .child(save)
//!         .build(gui)
//! }
//! ```

//!
//! # Embedding
//!
//! A host that owns the window, the GPU device and the render loop, such as a game engine, uses a [`Gui`] directly.
//! The desktop backends are themselves hosts that do the same; the `embed` example in `frit-winit` shows a minimal
//! one.
//!
//! **The host owns** the window, the event loop, the wgpu device and queue, the frame, the render pass and timing.
//! Frit never blocks, never starts threads and never takes over the event loop. **Frit owns** the tree, layout,
//! input routing, focus, its own GPU resources ([`GuiResources`](render::GuiResources)) and its accessibility tree.
//!
//! **The host uses frit's wgpu.** The device, queue and render pass a host passes in are `wgpu` types, so the host
//! must depend on the same version of wgpu as frit: use the one re-exported as [`render::wgpu`] rather than a version
//! of its own (see [Versions](#versions)).
//!
//! **Setting up:**
//!
//! 1. Create a [`Gui`] with a theme. A built-in theme ([`Theme::light`]) needs no files; to bundle a theme of your own
//!    without files, load it from a [`MemorySource`].
//! 2. Create [`GuiResources`](render::GuiResources) with the borrowed device and queue ([`render::Gpu`]) and the format
//!    of the target the GUI is drawn into. The format may be sRGB or not.
//! 3. Tell the `Gui` the area it covers ([`Gui::set_root_area`]) and the scale factor ([`Gui::set_scale_factor`]), and
//!    the resources the target's size ([`GuiResources::resize`](render::GuiResources::resize)), now and whenever they
//!    change.
//!
//! **On each input event**, the host:
//!
//! 1. converts it into an [`InputEvent`] (`frit_winit::input_events` does this for winit) and passes it to
//!    [`Gui::handle_input`], including changes to the modifier keys held ([`InputEvent::ModifiersChanged`]), which
//!    pointer events such as Shift+click use;
//! 2. uses the event itself if `handle_input` returns it, because no widget consumed it (a click that missed the GUI,
//!    for example);
//! 3. runs the returned [`EventExecutor`] with its application state ([`EventExecutor::execute`]), which handlers reach
//!    with [`EventContext::app`];
//! 4. asks [`Gui::needs_redraw`] whether a frame is needed. App code that changes the GUI at other times (on a timer or
//!    an async result) asks too.
//!
//! App code that changes the GUI outside a handler may queue events too, such as by closing a popover: the host runs
//! an empty [`EventExecutor`] afterwards if [`Gui::has_queued_events`]. So it does after building the GUI, and after
//! app code changed the application's state outside a handler, which it says with [`Gui::state_changed`], for what
//! [follows](Gui::follow_state) that state. A host with several GUIs that show the same state asks each whether its
//! handlers ran ([`Gui::take_handlers_ran`]), and tells the others.
//!
//! **On each frame**, the host calls [`Gui::prepare`] before beginning its render pass (it lays out the GUI and
//! uploads what it draws), draws its scene, then calls [`Gui::render`] in the same pass, so the GUI is drawn on top.
//!
//! **Text in the host's own drawing**, such as names in a game's world, needs no widget: a
//! [`TextAtlas`](render::TextAtlas) gives the host the quads of a [`TextLayout`], to draw in its own pass, under or over
//! whatever else it draws, in fonts of its own if it likes.
//!
//! **What else the host does** is declared once, before the GUI shows anything, with [`Gui::set_host_capabilities`]:
//! each of the [`HostCapabilities`] is optional, and a host that offers none, as a game may, needs to do nothing about
//! them. What the host offers comes back as [`HostRequest`]s, which it takes with [`Gui::take_host_requests`] after
//! [`Gui::handle_input`] and [`EventExecutor::execute`], after app code changed the GUI, and after [`Gui::prepare`],
//! and does in the order they were asked. The calls that answer them are on [`Gui`]. Window requests (from a
//! [`TitleBar`]) come too, for hosts that draw their own decorations.
//!
//! **Popup surfaces.** Popups, such as a dropdown's menu, are drawn inside the GUI's area unless the host gives them
//! surfaces of their own ([`HostCapabilities::popup_surfaces`]), so that they can extend past it, as a Wayland host
//! does with `xdg_popup`s. Such a host:
//!
//! 1. for each [`HostRequest::Popup`], creates a surface for each opened popup, placed by its [`PopupPlacement`], and
//!    calls [`Gui::place_popup`] once it knows where the surface went (or [`Gui::refuse_popup`], to have the popup
//!    drawn inside the GUI's area after all); it moves the surface when the popup moves, and destroys it when the popup
//!    closes;
//! 2. calls [`Gui::dismiss_popup`] when its windowing system dismisses a popup, such as when the user clicks outside a
//!    menu, and runs the executor it returns;
//! 3. passes pointer events on a popup's surface to [`Gui::handle_popup_input`], in that surface's coordinates, and
//!    while the surface has the text input focus, gives its input method the area from [`Gui::popup_text_input`];
//! 4. after [`Gui::prepare`], which prepares every surface, renders each popup's surface with [`Gui::render_popup`],
//!    with the same resources as the root, so with the same format.
//!
//! **Dialog windows.** A [`Dialog`] is a modal popup centered in the GUI's area unless the host gives dialogs windows
//! of their own ([`HostCapabilities::dialog_windows`]). Such a host opens a modal window for each
//! [`HostRequest::OpenDialog`], whose GUI's root is [`Dialog::build`]. When that window's GUI asks with a
//! [`HostRequest::DialogResponse`], it closes the window and passes the answer to the GUI that showed the dialog with
//! [`Gui::respond_to_dialog`], running the executor it returns. Closing the dialog's window answers
//! [`DialogResponse::Cancelled`].
//!
//! **File dialogs** are the platform's, so the host shows them ([`HostCapabilities::file_dialogs`]): for each
//! [`HostRequest::FileDialog`], it shows the [`FileDialog`] for its window, and passes what the user chose to
//! [`Gui::respond_to_file_dialog`] (no paths if they cancelled), running the executor it returns. Until then, the GUI
//! ignores input. Without them, as in a game, file dialogs are cancelled as soon as they are shown.
//!
//! **Drags** that start in the GUI are run by the GUI inside its area, unless the host runs them
//! ([`HostCapabilities::platform_drags`]) with the platform's drag and drop, so that they can leave the window: see
//! [`HostRequest::Drag`].
//!
//! **Optionally**, the host applies [`Gui::cursor`], enables its input method while [`Gui::text_input`] is `Some`
//! (telling it the caret's area and whether a password is typed), installs a system clipboard ([`Gui::set_clipboard`];
//! the default is private to the GUI) and says when it changes ([`Gui::clipboard_changed`]), puts icons of its own in
//! front of the theme's ([`Gui::set_icon_provider`]), says when its window loses and gets the keyboard
//! ([`Gui::set_window_active`]), so that the caret and the focus indicator show only while it has it, gives
//! [`Gui::accessibility_tree`] to AccessKit, and runs widget timers: it wakes when [`Gui::next_timer`] is due, if no
//! input came first, and calls [`Gui::handle_timers`], running the executor it returns. Without timers, a text field's
//! caret doesn't blink and a spin box's held button doesn't repeat.
//!
//! **Self-contained.** An embedded app takes nothing from the system: with a built-in or embedded theme and its
//! bundled fonts, frit reads no files, settings or fonts of the system. Leave the `system` feature off, so that
//! [`SystemFonts`] can't be created and nothing can load system fonts.
//!
//! # Versions
//!
//! Types from these libraries are part of frit's API. Each is re-exported, to be used instead of a dependency of your
//! own, which could be another version, whose types are different ones:
//!
//! | Library | Re-exported as | Where its types appear |
//! |---|---|---|
//! | wgpu | [`render::wgpu`] | the device, queue and render pass a host passes in |
//! | euclid | [`render::euclid`] | sizes, positions and rectangles, such as [`PhysicalRect`] |
//! | parley | [`frit_theme::parley`] | the text layout contexts of a [`FontSystem`] |
//! | accesskit | [`accessibility::accesskit`] | the accessibility tree, and [`Widget::accessibility`] |
//! | zeroize | [`Zeroizing`] | the text of a [`TextField<Password>`] |
//!
//! The ids ([`NodeId`], [`CommandId`], ...) are also keys of the slotmap library, version 1, so an app that uses it can
//! keep values of its own by them in a `SecondaryMap`. Only that uses its types, so it isn't re-exported.
//!
//! A release of frit that moves to an incompatible version of one of them is a breaking release (0.2 after 0.1), like
//! any other incompatible change to the API. So is a release of a backend that does so with the libraries its own docs
//! name.
//!
//! Any release can add a field to a struct that has a default and whose fields are public, such as [`SpanStyle`] or
//! [`HostCapabilities`]. So end one that you write out with `..Default::default()` (`..RoleSet::EMPTY` for a
//! [`RoleSet`]), even if it names every field there is now.

#![warn(missing_docs)]

/// Accessibility: the tree that assistive technology reads, built from the widget tree, and the actions it requests.
pub mod accessibility;
mod clipboard;
mod command;
mod context;
mod context_menu;
mod dialog;
mod drag;
mod dropped;
mod events;
mod file_dialog;
mod follow;
mod framing;
mod glyph;
mod glyph_atlas;
mod host;
mod icon_provider;
mod input;
mod metric_style;
mod popover;
mod popup;
/// Drawing: the renderer passed to [`Widget::draw`], the GPU resources it uses, and the GPU types a host passes in
/// (the borrowed device and queue, [`Gpu`], and [`wgpu`] itself, so that the host uses the
/// same version).
pub mod render;
mod selectable_text;
mod shortcut;
#[cfg(test)]
mod tests;
mod text_atlas;
mod text_layout;
mod text_runs;
mod theme;
mod tiles;
mod timer;
mod tooltip;
mod tree;
mod widget;
mod window;

use std::{any::Any, marker::PhantomData, rc::Rc};

pub use frit_color::*;
/// Layout: the [`Style`] of a node and the types in it, and lengths and positions in each unit. What lays the tree
/// out with them is internal.
pub use frit_layout::{
    Align, Area, Axis, Columns, Direction, FixedSize, Grid, Layout, Limit, Logical, LogicalPoint, LogicalRect,
    LogicalSideOffsets, LogicalSize, LogicalSizeLimit, LogicalVector, Physical, PhysicalPoint, PhysicalRect,
    PhysicalSideOffsets, PhysicalSize, PhysicalSizeLimit, PhysicalVector, ScaleFactor, Shrink, Size, SizeLimit, Style,
    ToPhysical, Visibility,
};
use frit_layout::{GridScale, LayoutWidget, Units, measure_and_layout};
/// Theme data, re-exported for its value types, such as [`Look`](frit_theme::Look).
pub use frit_theme;
/// Loading from zip archives, with the `zip` cargo feature.
#[cfg(feature = "zip")]
pub use frit_theme::ArchiveSource;
/// Where themes, extensions and images are loaded from, and images: what a [`Picture`] shows and an [`Icon`]
/// draws, from decoded pixels or SVGs.
pub use frit_theme::{
    AssetError, AssetSource, Bitmap, BitmapRect, BitmapSize, DirectorySource, Image, ImageSize, MemorySource,
    SubdirectorySource, Svg, SvgError, load_bitmap, load_image, load_svg,
};
pub use frit_theme::{
    ColorRole, CommandRole, Extension, ExtensionError, Font, FontRole, FontSystem, IconRole, Interaction, Metric,
    MetricRole, MissingRoles, PartColors, RoleSet, SurfaceRole, SystemFonts, Theme, Themes, Variant, VariantMismatch,
    VisualRole, VisualState,
};
pub use frit_wgpu::draw::Sides;
use frit_wgpu::{Gpu, Texture, wgpu};
use slotmap::{SecondaryMap, SlotMap, new_key_type};
/// A value cleared from memory when it is dropped, such as the text a password field gives the app
/// ([`TextField<Password>`]).
pub use zeroize::Zeroizing;

pub(crate) use crate::events::CurrentWidget;
pub use crate::{
    clipboard::*, command::*, context::*, dialog::*, drag::*, dropped::*, events::*, file_dialog::*, framing::Framing,
    host::*, icon_provider::IconProvider, input::*, metric_style::*, popup::*, selectable_text::*, shortcut::*,
    text_layout::*, widget::*, window::*,
};
use crate::{
    popover::{CommandSource, FormConfirmed, Popover, PopoverOwner},
    popup::{Popup, PopupState},
    render::{GuiRenderer, ScrollRegion},
};

/// Something to scroll into view in the scroll areas around it.
struct Reveal {
    node: NodeId,
    /// The part of the node to show, in the coordinates of its area. `None` for the one its widget chooses
    /// ([`Widget::reveal_rect`]).
    part: Option<PhysicalRect>,
    /// Whether it goes at the top, rather than being scrolled to as little as possible.
    at_top: bool,
}

impl Reveal {
    fn node(node: NodeId) -> Self {
        Reveal {
            node,
            part: None,
            at_top: false,
        }
    }
}

/// The nodes that indicators are drawn around.
#[derive(Clone, Copy)]
struct Indicators {
    /// The node the focus indicator is drawn around.
    focus: Option<NodeId>,
    /// The node the drop ring is drawn around: the target of the drag in progress.
    drop_target: Option<NodeId>,
}

new_key_type! {
    /// Identifies a node in a [`Gui`]'s tree.
    ///
    /// Ids are versioned, so an id for a deleted node is never reused for a new one.
    pub struct NodeId;
}

/// Identifies a node whose widget is a `T`.
///
/// Only [`Gui`] creates these, so the type is always correct. Widgets add their own methods to their `WidgetId`, such
/// as `WidgetId<Label>::set_text`, and those methods do nothing if the node has been deleted. A `WidgetId` converts
/// into a [`NodeId`] wherever one is expected.
pub struct WidgetId<T>(NodeId, PhantomData<T>);

impl<T> Clone for WidgetId<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for WidgetId<T> {}
impl<T> PartialEq for WidgetId<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}
impl<T> Eq for WidgetId<T> {}
impl<T> std::hash::Hash for WidgetId<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}
impl<T> std::fmt::Debug for WidgetId<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "WidgetId<{}>({:?})", std::any::type_name::<T>(), self.0)
    }
}
impl<T> From<WidgetId<T>> for NodeId {
    fn from(value: WidgetId<T>) -> Self {
        value.0
    }
}

/// `theme` given the app's `roles` ([`Theme::with_roles`]): itself if it has them already, or a copy.
fn requiring(theme: Rc<Theme>, roles: RoleSet) -> Result<Rc<Theme>, MissingRoles> {
    if theme.roles() == Some(roles) {
        return Ok(theme);
    }
    Ok(Rc::new(Rc::unwrap_or_clone(theme).with_roles(roles)?))
}

/// A node in a [`Gui`]'s tree, holding a boxed [`Widget`].
pub(crate) type Node = frit_layout::Node<NodeId, Box<dyn Widget>>;

/// The widget tree, plus the state needed to lay it out, route input to it and draw it.
///
/// # Building the tree
///
/// Create nodes with builders: each widget's (such as [`Label::builder`]), [`Gui::column`] and the like for containers,
/// and [`NodeBuilder::build_widget`] for custom widgets. New nodes are detached: they belong to no parent until
/// [`add_child`](Self::add_child) (or a builder's `child` or `parent`) attaches them. Make the top node the root with
/// [`set_root`](Self::set_root), which deletes the previous root, so that building the GUI again is building a new
/// root and setting it; [`swap_root`](Self::swap_root) keeps the previous root, to switch between trees built once.
///
/// A node removed with [`remove_child`](Self::remove_child) is detached, not destroyed, and may be attached again later
/// (to swap the content of a tab, for example). [`delete`](Self::delete) destroys a node and its whole subtree.
///
/// # Each frame
///
/// 1. Pass input to [`handle_input`](Self::handle_input), then run the returned [`EventExecutor`].
/// 2. If [`needs_redraw`](Self::needs_redraw) is true, call [`prepare`](Self::prepare), which lays out the tree if
///    anything changed and records what to draw, and then [`render`](Self::render) inside a render pass, which draws
///    it.
///
/// # Invalidation
///
/// `Gui` keeps track of whether a frame is needed, so the host never has to guess. Changes made through `Gui` (and so
/// through `WidgetId` methods, which take `&mut Gui`) request a redraw or a layout themselves:
///
/// - getting a widget mutably with [`get_widget_mut`](Self::get_widget_mut) requests a redraw;
/// - changing the tree or a style, and widget methods that can change a size, such as `WidgetId<Label>::set_text`,
///   request layout, which implies a redraw.
///
/// During input, widgets request them through their [`InputContext`]. The host can ask
/// [`needs_redraw`](Self::needs_redraw) at any time: after input, after running events, or after app code changed the
/// GUI in response to a timer or an async result.
pub struct Gui {
    theme: Rc<Theme>,
    /// The app's roles, which every theme the GUI is drawn with must define.
    roles: RoleSet,
    nodes: SlotMap<NodeId, Node>,
    parents: SecondaryMap<NodeId, NodeId>,
    children: SecondaryMap<NodeId, Vec<NodeId>>,
    /// What `Gui` keeps beside each node.
    tables: tree::NodeTables,
    /// The button Enter triggers, if any.
    default_button: Option<WidgetId<Button>>,
    /// The app's root.
    root: NodeId,
    /// The node a host's [`WindowFrame`] puts around the root, holding it, while there is one: the top of the tree.
    window_frame: Option<NodeId>,
    popups: Vec<Popup>,
    /// What the host does for the GUI.
    host: HostCapabilities,
    /// What the GUI asked of the host, until it takes it.
    host_requests: Vec<HostRequest>,
    /// The dialogs shown and not answered yet.
    dialogs: SlotMap<DialogId, dialog::ShownDialog>,
    /// What the tooltip is doing.
    tooltip_state: tooltip::TooltipState,
    /// The drag in progress, if any.
    drag: Option<drag::DragState>,
    /// The widget the last drag that started in the GUI started from, until it ends or the next press: it and the
    /// nodes around it don't take the drag back.
    drag_source: Option<NodeId>,
    /// The file dialogs shown and not answered yet, with their handlers.
    file_dialogs: SlotMap<FileDialogId, EventFn<Vec<std::path::PathBuf>>>,
    /// The last known pointer position, in the root surface's coordinates.
    pointer: PhysicalPoint,
    /// The surface the pointer is on: the root's, or a popup's own.
    pointer_surface: Option<NodeId>,
    /// Whether the pointer is in the window: it has moved, and hasn't left since.
    pointer_inside: bool,
    /// The node that captured the pointer, until the primary button is released.
    captured: Option<NodeId>,
    /// The button whose press captured the pointer, while a widget has it.
    capture_button: PointerButton,
    focused: Option<NodeId>,
    focus_visible: bool,
    /// Whether the window has the keyboard, so that the focus shows.
    window_active: bool,
    /// Events widgets queued when the focus changed, run with the next events the host runs.
    pub(crate) deferred: EventExecutor,
    /// The nodes to delete once every queued event has run (see [`delete_after_events`](Self::delete_after_events)).
    pub(crate) delete_after_events: Vec<NodeId>,
    /// The modifier keys held, as of the last key event.
    modifiers: Modifiers,
    /// What to scroll into view after the next layout.
    reveal: Option<Reveal>,
    clipboard: Box<dyn Clipboard>,
    /// Whether the clipboard was used, and so may have changed, since commands that paste files last looked at it.
    clipboard_used: bool,
    last_press: Option<input::Press>,
    double_click_time: std::time::Duration,
    cursor: CursorIcon,
    layout_area: PhysicalRect,
    scale: ScaleFactor,
    needs_layout: bool,
    needs_redraw: bool,
    frame: Option<render::Frame>,
    theme_texture: Option<Texture>,
    icons: icon_provider::IconLookup,
    exit_requested: bool,
    commands: SlotMap<CommandId, Command>,
    /// The commands of the app action bar, which the host shows.
    app_actions: Vec<CommandId>,
    /// Which functions that show the app's state have yet to run.
    follow: follow::FollowState,
}

impl Gui {
    /// Creates a GUI with an empty root node, drawn with `theme`.
    ///
    /// This needs no GPU device: the theme's atlas is uploaded by the first [`prepare`](Self::prepare). So a `Gui` can
    /// be built, laid out and sent input in tests.
    pub fn new(theme: Rc<Theme>) -> Self {
        let roles = theme.roles().unwrap_or(RoleSet::EMPTY);
        let theme = requiring(theme, roles).expect("a theme defines its own roles, and every theme defines no roles");
        let mut nodes = SlotMap::with_key();
        let root = nodes.insert(Node::default());
        Gui {
            theme,
            roles,
            nodes,
            parents: SecondaryMap::new(),
            children: SecondaryMap::new(),
            tables: tree::NodeTables::default(),
            default_button: None,
            root,
            window_frame: None,
            popups: Vec::new(),
            host: HostCapabilities::default(),
            host_requests: Vec::new(),
            dialogs: SlotMap::with_key(),
            tooltip_state: Default::default(),
            drag: None,
            drag_source: None,
            file_dialogs: SlotMap::with_key(),
            pointer: PhysicalPoint::origin(),
            pointer_surface: None,
            pointer_inside: false,
            captured: None,
            capture_button: PointerButton::Primary,
            focused: None,
            focus_visible: false,
            window_active: true,
            deferred: EventExecutor::new(),
            delete_after_events: Vec::new(),
            modifiers: Modifiers::NONE,
            reveal: None,
            clipboard: Box::new(MemoryClipboard::default()),
            clipboard_used: false,
            last_press: None,
            double_click_time: std::time::Duration::from_millis(500),
            cursor: CursorIcon::Default,
            layout_area: PhysicalRect::zero(),
            scale: ScaleFactor::identity(),
            needs_layout: false,
            needs_redraw: true,
            frame: None,
            theme_texture: None,
            icons: Default::default(),
            exit_requested: false,
            commands: SlotMap::with_key(),
            app_actions: Vec::new(),
            follow: Default::default(),
        }
    }

    /// The clipboard that text fields copy to and paste from, and that apps copy files to ([`Clipboard::set_files`]).
    pub fn clipboard(&mut self) -> &mut dyn Clipboard {
        // What is done with it shows in the commands that paste files, which the next `execute` or frame looks after.
        self.clipboard_used = true;
        self.needs_redraw |= self.pastes_files();
        self.clipboard.as_mut()
    }
    /// Replaces the clipboard. The default is a [`MemoryClipboard`], which is private to the GUI; `frit-winit`
    /// installs the system clipboard.
    pub fn set_clipboard(&mut self, clipboard: Box<dyn Clipboard>) {
        self.clipboard = clipboard;
        self.clipboard_changed();
    }
    /// The icons the host puts in front of the theme's, if any.
    pub fn icon_provider(&self) -> Option<&Rc<dyn IconProvider>> {
        self.icons.provider()
    }
    /// Puts the icons of `provider` in front of the theme's (see [`IconProvider`]), or with `None`, draws only the
    /// theme's icons, which is the default. Icons are looked up again, and drawn at the next frame.
    pub fn set_icon_provider(&mut self, provider: Option<Rc<dyn IconProvider>>) {
        self.icons.set_provider(provider);
        self.needs_redraw = true;
    }
    /// The theme the GUI is drawn with.
    pub fn theme(&self) -> &Rc<Theme> {
        &self.theme
    }
    /// The app's roles, which every theme the GUI is drawn with must define: the theme's own ([`Theme::roles`]) when
    /// the GUI was created, or those set later. Empty unless set.
    pub fn roles(&self) -> RoleSet {
        self.roles
    }
    /// Sets the app's roles, beyond the built-in ones, which every theme the GUI is drawn with must define: the current
    /// one now, and any later one in [`set_theme`](Self::set_theme). `frit_winit::run_app` sets the roles its [`Themes`]
    /// were checked against.
    ///
    /// # Errors
    ///
    /// Returns an error naming every role the current theme lacks, and keeps the previous roles.
    ///
    /// The theme is given the roles ([`Theme::with_roles`]): from then on, using a role that is neither built in nor
    /// one of them, nor falls back to one, panics.
    pub fn set_roles(&mut self, roles: RoleSet) -> Result<(), MissingRoles> {
        self.theme = requiring(self.theme.clone(), roles)?;
        self.roles = roles;
        Ok(())
    }
    /// Replaces the theme, for example when the user picks another one or the system switches between light and dark.
    /// Does nothing if `theme` is the current theme.
    ///
    /// Every widget is told ([`Widget::theme_changed`]), so that text is shaped again with the new theme's fonts,
    /// surfaces get the new theme's borders, the new atlas is uploaded at the next frame, and the whole tree is laid
    /// out again. Widgets hold roles rather than values resolved from the theme, so nothing else needs to change.
    ///
    /// # Errors
    ///
    /// Returns an error naming every role of the app's [`roles`](Self::roles) that `theme` lacks, and keeps the current
    /// theme.
    pub fn set_theme(&mut self, theme: Rc<Theme>) -> Result<(), MissingRoles> {
        if Rc::ptr_eq(&theme, &self.theme) {
            return Ok(());
        }
        self.theme = requiring(theme, self.roles)?;
        self.theme_texture = None;
        self.icons.clear();
        for node in self.nodes.values_mut() {
            if let Some(widget) = node.widget.as_mut() {
                widget.theme_changed(&self.theme);
            }
        }
        let surfaces: Vec<_> = self.tables.surfaces.iter().map(|(node, role)| (node, *role)).collect();
        for (node, role) in surfaces {
            self.set_surface(node, Some(role));
        }
        // Fonts, metrics and the grid unit may all have changed.
        self.forget_all_measurements();
        self.needs_redraw = true;
        Ok(())
    }
    /// The theme's font system, for laying out text in a custom widget ([`TextLayout::layout`]).
    pub fn font_system(&self) -> &FontSystem {
        self.theme.font_system()
    }
    /// The theme's background color. Hosts clear the frame to this color before rendering.
    pub fn background_color(&self) -> Rgba {
        theme::role_color(&self.theme, ColorRole::BACKGROUND)
    }
    /// The app's root node, which is laid out to fill the area set by [`set_root_area`](Self::set_root_area), inside
    /// the window's frame if the host puts one around it ([`WindowFrame`]).
    pub fn root(&self) -> NodeId {
        self.root
    }
    /// Makes `root` the root node, and deletes the previous root with its whole subtree, as when the app builds its GUI
    /// again. A `root` inside the previous root is kept: it is detached first. To keep the previous root, use
    /// [`swap_root`](Self::swap_root). Does nothing if `root` is already the root.
    ///
    /// Inside a window's frame, `root` takes the previous root's place in it.
    ///
    /// # Panics
    ///
    /// Panics if `root` has been deleted, or has a parent outside the previous root.
    pub fn set_root(&mut self, root: impl Into<NodeId>) {
        if let Some(previous) = self.replace_root(root.into()) {
            self.delete(previous);
        }
    }
    /// Makes `root` the root node, and returns the previous root, detached but not deleted, so that it can be made the
    /// root again later, as a game switches between screens it built once. Returns `root` if it is already the root.
    /// To delete the previous root instead, use [`set_root`](Self::set_root).
    ///
    /// Inside a window's frame, `root` takes the previous root's place in it.
    ///
    /// # Panics
    ///
    /// Panics if `root` has been deleted, or has a parent outside the previous root.
    pub fn swap_root(&mut self, root: impl Into<NodeId>) -> NodeId {
        let root = root.into();
        self.replace_root(root).unwrap_or(root)
    }
    /// Makes `root` the root node, in the previous root's place in the window's frame if it is in one, and returns the
    /// previous root, detached, or `None` if `root` was already the root.
    fn replace_root(&mut self, root: NodeId) -> Option<NodeId> {
        let previous = self.root;
        if root == previous {
            return None;
        }
        assert!(self.nodes.contains_key(root), "the new root {root:?} has been deleted");
        let parent = self.parents.get(root).copied();
        if let Some(parent) = parent {
            let mut ancestor = Some(parent);
            while ancestor.is_some_and(|node| node != previous) {
                ancestor = ancestor.and_then(|node| self.parents.get(node).copied());
            }
            assert!(
                ancestor.is_some(),
                "the new root {root:?} already has a parent ({parent:?}) outside the root"
            );
        }
        // The new root is the root before it is moved, so that what it holds stays shown and keeps the focus.
        self.root = root;
        if let Some(parent) = parent {
            self.remove_child(parent, root);
        }
        if let Some(slot) = self.parents.get(previous).copied() {
            let index = self.children(slot).iter().position(|child| *child == previous).unwrap();
            self.remove_child(slot, previous);
            self.insert_child(slot, index, root);
        }
        self.request_layout(root);
        self.forget_hidden_nodes();
        Some(previous)
    }
    /// The node at the top of the tree: the window's frame if a host put one around the root, else the root.
    pub(crate) fn top_node(&self) -> NodeId {
        self.window_frame.unwrap_or(self.root)
    }
    /// Makes `frame`, which holds the root, the node at the top of the tree, or the root again for `None`. A
    /// [`WindowFrame`] does this.
    pub(crate) fn set_window_frame(&mut self, frame: Option<NodeId>) {
        self.window_frame = frame;
        self.request_layout(self.top_node());
        self.forget_hidden_nodes();
    }
    /// Deletes every node and creates a new, empty root. Every existing id becomes stale, and every popup is removed.
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.parents.clear();
        self.children.clear();
        self.tables.clear();
        self.forget_owned_commands();
        self.default_button = None;
        self.close_all_popups();
        self.dialogs.clear();
        self.file_dialogs.clear();
        self.tooltip_state = Default::default();
        self.drag = None;
        self.drag_source = None;
        // Popups closed above, the window's own requests and a dialog's answer still go to the host.
        self.host_requests.retain(|request| {
            matches!(
                request,
                HostRequest::Popup(_) | HostRequest::Window(_) | HostRequest::DialogResponse(_)
            )
        });
        self.captured = None;
        self.focused = None;
        self.root = self.nodes.insert(Node::default());
        self.window_frame = None;
        self.needs_layout = true;
    }
    /// Whether a frame is needed: something's appearance or layout changed since the last [`prepare`](Self::prepare).
    pub fn needs_redraw(&self) -> bool {
        self.needs_redraw || self.needs_layout
    }
    /// Asks for a new frame, for a change in appearance that `Gui` can't see, such as app data that a custom widget
    /// draws.
    pub fn request_redraw(&mut self) {
        self.needs_redraw = true;
    }
    /// Whether the tree needs layout: something that can change a measured size or a position changed since the last
    /// [`layout`](Self::layout).
    pub fn needs_layout(&self) -> bool {
        self.needs_layout
    }
    /// Asks for layout because the measured size of `node` may have changed. Widget methods that can change a size
    /// call this, so apps only need it after changing a widget directly (through
    /// [`get_widget_mut`](Self::get_widget_mut)).
    ///
    /// What `node` and its ancestors measured is forgotten, since their sizes depend on it; the rest of the tree keeps
    /// its measurements, and is only measured again where it is offered a different space. Changes `Gui` makes itself
    /// (to styles, children, surfaces and metric styles) need no request.
    pub fn request_layout(&mut self, node: impl Into<NodeId>) {
        let mut next = Some(node.into());
        while let Some(id) = next {
            if let Some(entry) = self.nodes.get_mut(id) {
                entry.forget_measurements();
            }
            next = self.parents.get(id).copied();
        }
        self.needs_layout = true;
    }
    /// Forgets what every node measured and requests layout, for a change to what every measurement depends on: the
    /// scale, the theme's fonts and metrics.
    pub(crate) fn forget_all_measurements(&mut self) {
        for node in self.nodes.values_mut() {
            node.forget_measurements();
        }
        self.needs_layout = true;
    }
    /// Whether [`request_exit`](Self::request_exit) has been called.
    pub fn exit_requested(&self) -> bool {
        self.exit_requested
    }
    /// Asks the host to close the application.
    pub fn request_exit(&mut self) {
        self.exit_requested = true;
    }

    /// The scale factor: how many physical pixels each logical pixel of a [`Style`] or theme metric is.
    pub fn scale_factor(&self) -> ScaleFactor {
        self.scale
    }
    /// Sets the scale factor, usually the window's (1.5 at 150%). If it changed, every style is converted to physical
    /// pixels again, all text is reshaped at its new size, and the whole tree is laid out again.
    ///
    /// # Panics
    ///
    /// Panics if `scale` isn't positive and finite.
    pub fn set_scale_factor(&mut self, scale: f32) {
        assert!(
            scale.is_finite() && scale > 0.0,
            "scale factor must be positive and finite, not {scale}"
        );
        if self.scale.get() != scale {
            self.scale = ScaleFactor::new(scale);
            self.forget_all_measurements();
        }
    }
    /// Sets the rectangle the root is laid out in, usually the whole window in physical pixels.
    pub fn set_root_area(&mut self, area: PhysicalRect) {
        if self.layout_area != area {
            self.layout_area = area;
            self.needs_layout = true;
        }
    }
    /// What layout converts lengths with: the scale factor, and the theme's grid unit for style lengths.
    fn units(&self) -> Units {
        Units::new(self.scale, GridScale::new(self.theme.grid()))
    }
    /// Lays out the tree and the popups if they have changed, in one pass, and again if something changed the tree once
    /// it knew where it is (see [`set_after_layout`](Self::set_after_layout)), such as a list that scrolled to rows
    /// that aren't built yet. [`prepare`](Self::prepare) calls this, so hosts rarely need to.
    pub fn layout(&mut self) {
        self.layout_until_settled();
        self.content_moved_under_drag();
    }
    /// Lays out until nothing that runs after a layout changes the tree.
    fn layout_until_settled(&mut self) {
        /// The most passes, so that handlers that never settle can't stop the app.
        const PASSES: usize = 10;
        self.check_clipboard();
        for _ in 0..PASSES {
            self.layout_once();
            if self.tables.after_layout.is_empty() {
                return;
            }
            self.run_after_layout();
            if !self.needs_layout && self.reveal.is_none() {
                return;
            }
        }
        self.layout_once();
    }
    /// Lays out the tree if it has changed, then moves the focus and scrolls to what was to be revealed.
    fn layout_once(&mut self) {
        if self.needs_layout {
            self.apply_lengths();
            self.measure_and_layout_all();
            #[cfg(test)]
            self.check_kept_measurements();
            self.needs_layout = false;
            self.needs_redraw = true;
        }
        self.keep_focus_shown();
        if let Some(reveal) = self.reveal.take() {
            self.scroll_into_view(reveal);
        }
    }
    /// Measures and lays out the root and the popups, with the lengths [`apply_lengths`](Self::apply_lengths) wrote.
    fn measure_and_layout_all(&mut self) {
        let units = self.units();
        let mut context = LayoutContext::new(self.scale, self.theme.clone());
        let top = self.top_node();
        measure_and_layout(
            &mut self.nodes,
            &self.children,
            top,
            self.layout_area,
            false,
            units,
            &mut context,
        );
        for index in 0..self.popups.len() {
            self.layout_popup(index);
        }
    }
    /// Checks, in tests, that the measurements kept from earlier passes laid the tree out as measuring everything again
    /// does: that every change that can change a size forgot what it affects.
    #[cfg(test)]
    fn check_kept_measurements(&mut self) {
        let areas: Vec<_> = self.nodes.iter().map(|(id, node)| (id, node.area.clone())).collect();
        self.forget_all_measurements();
        self.measure_and_layout_all();
        for (id, area) in areas {
            assert_eq!(
                area, self.nodes[id].area,
                "kept measurements laid out {id:?} differently"
            );
        }
    }
    /// The size the root takes when it is offered `limit`, in physical pixels: for hosts that size a surface to fit its
    /// content, such as a panel or a dialog, and then [`set_root_area`](Self::set_root_area) to it. An axis whose limit
    /// is [`Limit::Unbounded`] gets the root's preferred length. The tree is laid out again before it is next drawn.
    pub fn measure_root(&mut self, limit: PhysicalSizeLimit) -> PhysicalSize {
        self.measure_node(self.top_node(), limit)
    }
    /// The size `node` takes when it is offered `limit`, in physical pixels, its margin included. The tree is laid out
    /// again before it is next drawn.
    pub(crate) fn measure_node(&mut self, node: impl Into<NodeId>, limit: PhysicalSizeLimit) -> PhysicalSize {
        self.apply_lengths();
        let units = self.units();
        let mut context = LayoutContext::new(self.scale, self.theme.clone());
        self.needs_layout = true;
        frit_layout::measure(&mut self.nodes, &self.children, node.into(), limit, units, &mut context)
    }
    /// Asks for `node`'s [`reveal_rect`](Widget::reveal_rect) to be scrolled into view in the scroll areas around it,
    /// after the next layout, and requests a redraw. Widgets do this during input with
    /// [`InputContext::request_reveal`]; this is for handlers and app code.
    pub fn reveal(&mut self, node: impl Into<NodeId>) {
        self.reveal = Some(Reveal::node(node.into()));
        self.needs_redraw = true;
    }
    /// As [`reveal`](Self::reveal), but for `part` of the node, in the coordinates of its [`area`](Self::area), such as
    /// a word that was searched for, instead of the part its widget chooses.
    pub fn reveal_part(&mut self, node: impl Into<NodeId>, part: PhysicalRect) {
        self.reveal = Some(Reveal {
            part: Some(part),
            ..Reveal::node(node.into())
        });
        self.needs_redraw = true;
    }
    /// As [`reveal`](Self::reveal), but the node is put at the top of the scroll areas around it, even if it is in view
    /// already, or as near to it as they can scroll. For going to where something starts that is read from there on,
    /// such as a section of a text by its heading.
    pub fn reveal_at_top(&mut self, node: impl Into<NodeId>) {
        self.reveal = Some(Reveal {
            at_top: true,
            ..Reveal::node(node.into())
        });
        self.needs_redraw = true;
    }
    /// Scrolls the scroll areas around what is to be revealed, innermost first, so that it is visible, or as much of it
    /// as fits.
    fn scroll_into_view(&mut self, reveal: Reveal) {
        let Reveal { node, part, at_top } = reveal;
        let Some(n) = self.nodes.get(node) else {
            return;
        };
        let mut rect = part.unwrap_or_else(|| {
            let rect = (n.widget.as_ref()).map_or(n.area.border_rect(), |widget| widget.reveal_rect(&n.area));
            // With the frame that shows its focus, such as a spin box's around its field, but not a list's around its
            // rows, which scroll in it.
            let frame = (self.focus_indicator())
                .filter(|frame| self.focused == Some(node) && *frame != node)
                .map(|frame| &self.nodes[frame])
                .filter(|frame| Self::children_clip(frame).is_none());
            frame.map_or(rect, |frame| rect.union(&frame.area.border_rect()))
        });
        let mut id = node;
        while let Some(parent) = self.parents.get(id).copied() {
            let parent_node = &mut self.nodes[parent];
            let mut shown = rect;
            if at_top {
                // Only from the top does something as high as the view fit in it.
                shown.size.height = parent_node.area.content_rect.height();
            }
            if let Some(widget) = parent_node.widget.as_mut()
                && widget.scroll_to_reveal(shown, &parent_node.area)
            {
                self.needs_redraw = true;
            }
            // Further out, what matters is where the rectangle is shown in this node, and only the part that is.
            if let Some((clip, offset)) = Self::children_clip(&self.nodes[parent]) {
                rect = rect
                    .translate(offset)
                    .intersection(&clip)
                    .unwrap_or(rect.translate(offset));
            }
            id = parent;
        }
    }

    /// Draws `id` and its subtree, with the focus indicator and the drop ring around the nodes in `indicators`.
    fn render_node(
        id: NodeId,
        nodes: &mut SlotMap<NodeId, Node>,
        children: &SecondaryMap<NodeId, Vec<NodeId>>,
        tables: &tree::NodeTables,
        renderer: &mut GuiRenderer,
        indicators: Indicators,
    ) {
        let node = nodes.get_mut(id).unwrap();
        if node.area.hidden {
            return;
        }
        let scroll_count = renderer.scroll.len();
        // The foreground set by a surface or a widget applies to the node's content only.
        let foreground = renderer.foreground;
        let highlighted = renderer.highlighted;
        let parent_disabled = renderer.disabled;
        let input_cover = renderer.input_cover;
        let (region, first_quad) = (renderer.region(), renderer.quad_count());
        if !parent_disabled && tables.disabled.contains_key(id) {
            // Everything inside is disabled: text and icons are faded once, here, and visuals drawn disabled.
            renderer.disabled = true;
            renderer.foreground = renderer.faded_if_disabled(foreground);
        }
        if let Some(surface) = tables.surfaces.get(id) {
            let open = tables.open_sides.get(id).copied().unwrap_or(Sides::NONE);
            renderer.draw_surface(*surface, node.area.border_rect(), open);
        }
        if let Some(widget) = node.widget.as_mut() {
            widget.draw(&mut DrawContext::new(id, renderer, &node.area));
        }
        let focusable = node.widget.as_ref().is_some_and(|widget| widget.focusable());
        renderer.add_input_region(region, node.area.border_rect(), focusable, first_quad);
        if let Some((clip, offset)) = Self::children_clip(node) {
            renderer.push_scroll_area(clip, offset);
        }
        if let Some(node_children) = children.get(id) {
            for child in node_children.iter() {
                Self::render_node(*child, nodes, children, tables, renderer, indicators);
            }
        }
        while renderer.scroll.len() > scroll_count {
            renderer.pop_scroll_area();
        }
        renderer.foreground = foreground;
        renderer.highlighted = highlighted;
        renderer.disabled = parent_disabled;
        renderer.input_cover = input_cover;
        if indicators.focus == Some(id) {
            let node = &nodes[id];
            let (role, rects) = node
                .widget
                .as_ref()
                .map_or((VisualRole::FOCUS, vec![node.area.border_rect()]), |widget| {
                    (widget.focus_role(), widget.focus_rects(&node.area, &renderer.theme))
                });
            for rect in rects {
                renderer.draw_visual(role, VisualState::default(), rect);
            }
        }
        // The drop ring has the shape of the focus indicator, and a node without a widget, such as a panel, is square.
        if indicators.drop_target == Some(id) {
            let node = &nodes[id];
            let (role, rect) =
                node.widget
                    .as_ref()
                    .map_or((VisualRole::DROP_SQUARE, node.area.border_rect()), |widget| {
                        (
                            drag::drop_role(widget.focus_role()),
                            widget.focus_rect(&node.area, &renderer.theme),
                        )
                    });
            renderer.draw_visual(role, VisualState::default(), rect);
        }
    }
    /// The node the focus indicator is drawn around, if it shows, which it doesn't in an inactive window: the focused
    /// widget, or the nearest ancestor that [shows the focus for its descendants](Widget::shows_focus_for_descendants), such as a spin box around its text field.
    pub(crate) fn focus_indicator(&self) -> Option<NodeId> {
        let focused = self
            .focused
            .filter(|id| self.window_active && self.focus_visible && self.is_focusable(*id) && self.is_shown(*id))?;
        let frame = self.focus_ancestors().into_iter().skip(1).find(|id| {
            self.nodes[*id]
                .widget
                .as_ref()
                .is_some_and(|widget| widget.shows_focus_for_descendants())
        });
        Some(frame.unwrap_or(focused))
    }
    /// Prepares a frame, outside any render pass: lays out the tree if needed, then records the drawing of the root
    /// and the popups and uploads it, for [`render`](Self::render) to draw. It also prepares the frame of each popup on
    /// a surface of its own, for [`render_popup`](Self::render_popup).
    ///
    /// `resources` must be for the render target the frame is drawn into, and kept up to date with its size (see
    /// [`GuiResources::resize`](render::GuiResources::resize)). Popup surfaces are drawn with the same resources, so
    /// they must have the same format. The first call uploads the theme's atlas with `gpu`, so always use a `Gui` with
    /// the same device.
    pub fn prepare(&mut self, gpu: Gpu, resources: &mut render::GuiResources) {
        self.layout();
        let theme_texture = self
            .theme_texture
            .get_or_insert_with(|| resources.upload_atlas(gpu, self.theme.atlas()))
            .bind_group()
            .clone();
        let indicators = Indicators {
            focus: self.focus_indicator(),
            drop_target: self.drop_indicator(),
        };
        // Every surface is drawn in the same frame of the glyph atlas, so that drawing one doesn't evict the glyphs of
        // another.
        resources.begin_frame();
        let mut targets = vec![(None, resources.size())];
        for (index, popup) in self.popups.iter().enumerate() {
            if let PopupState::Placed(rect) = popup.state {
                let size = rect.size.max(PhysicalSize::zero()).cast::<u32>().cast_unit();
                targets.push((Some(index), size));
            }
        }
        let mut timers = Vec::new();
        let returns_focus = self.returns_focus();
        for (target, size) in targets {
            let surface = target.map(|index| self.popups[index].node);
            let mut tops = Vec::new();
            if surface.is_none() {
                tops.push(self.top_node());
            }
            for (index, popup) in self.popups.iter().enumerate() {
                if popup.state != PopupState::Pending && self.popup_surface(index) == surface {
                    tops.push(popup.node);
                }
            }
            let frame = match target {
                None => &mut self.frame,
                Some(index) => &mut self.popups[index].frame,
            }
            .get_or_insert_with(|| render::Frame::new(gpu));
            frame.begin(size);
            let mut renderer = GuiRenderer::new(
                self.theme.clone(),
                theme_texture.clone(),
                gpu,
                resources,
                frame,
                &mut self.icons,
                self.scale,
            );
            renderer.returns_focus = returns_focus.clone();
            for top in tops {
                Self::render_node(
                    top,
                    &mut self.nodes,
                    &self.children,
                    &self.tables,
                    &mut renderer,
                    indicators,
                );
            }
            timers.append(&mut renderer.timers);
            drop(renderer);
            frame.upload(gpu, resources);
        }
        self.add_timers(timers);
        self.needs_redraw = false;
    }
    /// Draws the frame that [`prepare`](Self::prepare) prepared into `pass`, which the host has begun on the render
    /// target that `resources` are for. Draws nothing before the first `prepare`.
    ///
    /// The GUI draws over what is already in the target, so a host can draw its scene first. It sets its own pipeline
    /// and scissor rectangle; afterwards, the scissor rectangle covers the whole target.
    pub fn render(&self, resources: &render::GuiResources, pass: &mut wgpu::RenderPass) {
        if let Some(frame) = &self.frame {
            frame.render(resources, pass);
        }
    }
    /// The parts of the root surface that take pointer input, as of the last [`prepare`](Self::prepare): rectangles in
    /// physical pixels, which may overlap. `None` means all of it, while a modal popup is open (it takes every event)
    /// and before the first `prepare`.
    ///
    /// A host whose surface shows what is below it where the GUI draws nothing uses this to let clicks there through
    /// (an input region, on Wayland). The region is what each node draws, as a rectangle around it, and the whole of
    /// each focusable widget, which may draw nothing until it is hovered.
    pub fn input_region(&self) -> Option<&[PhysicalRect]> {
        if self.popups.iter().any(|popup| popup.modal) {
            return None;
        }
        self.frame.as_ref().map(render::Frame::input_region)
    }
    /// Draws `popup`'s frame, which [`prepare`](Self::prepare) prepared, into `pass`, which the host has begun on the
    /// popup's own surface, as [`render`](Self::render) does for the root. Draws nothing unless the popup is on a
    /// surface of its own ([`place_popup`](Self::place_popup)) and has been prepared since.
    pub fn render_popup(
        &self,
        popup: impl Into<NodeId>,
        resources: &render::GuiResources,
        pass: &mut wgpu::RenderPass,
    ) {
        let frame = self
            .popup_index(popup.into())
            .map(|index| &self.popups[index])
            .filter(|popup| matches!(popup.state, PopupState::Placed(_)))
            .and_then(|popup| popup.frame.as_ref());
        if let Some(frame) = frame {
            frame.render(resources, pass);
        }
    }

    /// If the children of `node` are clipped, what to, and the offset they are moved by. A widget that scrolls them
    /// clips them to its content box. Children that [overflowed](Area::overflowed) are clipped to the padding box, not
    /// the content box, since regions and lines extend over the padding to merge with the border (`framing.rs`).
    fn children_clip(node: &Node) -> Option<(PhysicalRect, PhysicalVector)> {
        let scroll_offset = node.widget.as_ref().and_then(|widget| widget.scroll_offset(&node.area));
        match scroll_offset {
            Some(offset) => Some((node.area.content_rect, offset)),
            None if node.area.overflowed => Some((node.area.background_rect, PhysicalVector::zero())),
            None => None,
        }
    }
    /// The region the children of `node` are seen through.
    fn child_region(node: &Node, region: ScrollRegion) -> ScrollRegion {
        match Self::children_clip(node) {
            Some((clip, offset)) => region.enter(clip, offset),
            None => region,
        }
    }
    /// The region that `top`, the root or a popup, is seen through: offset by where its surface is, since input is
    /// routed in the root surface's coordinates. When the pointer is outside every surface, it clips everything, so the
    /// pointer is over no widget.
    fn base_region(&self, top: NodeId) -> ScrollRegion {
        ScrollRegion {
            clip: (!self.pointer_inside).then(PhysicalRect::zero),
            offset: self.surface_origin(self.top_surface(top)),
        }
    }
    /// Where `node`'s border box is shown, in the coordinates of the [`area`](Self::area) of `ancestor`, a node around
    /// it: moved by the scroll areas from `ancestor` down to it, and only the part they don't clip. `None` if they clip
    /// all of it, or if it isn't inside `ancestor`. A node hidden by its [`Visibility`] is where it was last laid out.
    pub fn shown_rect(&self, node: impl Into<NodeId>, ancestor: impl Into<NodeId>) -> Option<PhysicalRect> {
        let node = node.into();
        let region = self.region_inside(node, ancestor.into())?;
        let rect = self.nodes.get(node)?.area.border_rect().translate(region.offset);
        match region.clip {
            Some(clip) => rect.intersection(&clip),
            None => Some(rect),
        }
    }
    /// How far the scroll areas from `ancestor`, a node around `node`, down to `node` have moved it: what to add to a
    /// point in the coordinates of `node`'s [`area`](Self::area), such as the pointer in [`GuiInput`], for the same
    /// place in those of `ancestor`'s. `None` if it isn't inside `ancestor`.
    pub fn scroll_offset(&self, node: impl Into<NodeId>, ancestor: impl Into<NodeId>) -> Option<PhysicalVector> {
        Some(self.region_inside(node.into(), ancestor.into())?.offset)
    }
    /// The region `id` is seen through from `ancestor`, a node around it or itself: the combination of the scroll areas
    /// from `ancestor` down to it. `None` if it isn't inside `ancestor`.
    fn region_inside(&self, id: NodeId, ancestor: NodeId) -> Option<ScrollRegion> {
        let mut around = Vec::new();
        let mut node = id;
        while node != ancestor {
            node = *self.parents.get(node)?;
            around.push(node);
        }
        let region = around.iter().rev().fold(ScrollRegion::default(), |region, node| {
            Self::child_region(&self.nodes[*node], region)
        });
        Some(region)
    }
    /// The region `id` is seen through: the combination of its surface's offset and the scroll areas among its
    /// ancestors.
    fn region_of(&self, id: NodeId) -> ScrollRegion {
        self.region_from(id, self.base_region(self.top_of(id)))
    }
    /// The region `id` is seen through, starting from `base` for its top: the combination of the scroll areas among
    /// its ancestors.
    fn region_from(&self, id: NodeId, base: ScrollRegion) -> ScrollRegion {
        let mut ancestors = Vec::new();
        let mut node = id;
        while let Some(parent) = self.parents.get(node) {
            ancestors.push(*parent);
            node = *parent;
        }
        ancestors.iter().rev().fold(base, |region, ancestor| {
            Self::child_region(&self.nodes[*ancestor], region)
        })
    }
}
