//! A surface with a GUI: a window, a layer surface or a lock surface, with the surfaces of its popups.

use silica_app::WindowId;
use silica_gui::{
    DialogId, FileDialogRequest, Gui, MetricRole, NodeId, PhysicalPoint, PhysicalRect, PhysicalSize, PhysicalVector,
    Rgba, TextInput, WindowControls, WindowFrame, render::GuiResources,
};
use silica_wgpu::{Presented, SurfaceTarget, TargetSize};
use smithay_client_toolkit::{
    compositor::{CompositorState, Region},
    reexports::csd_frame::WindowManagerCapabilities,
    session_lock::SessionLockSurface,
    shell::{
        WaylandSurface,
        wlr_layer::{KeyboardInteractivity, LayerSurface},
        xdg::{
            XdgSurface,
            popup::Popup,
            window::{DecorationMode, Window, WindowConfigure},
        },
    },
    shm::slot::Buffer,
};
use wayland_client::protocol::{wl_output::WlOutput, wl_surface::WlSurface};
use wayland_protocols::xdg::{
    dialog::v1::client::xdg_dialog_v1::XdgDialogV1,
    foreign::zv2::client::{zxdg_exported_v2::ZxdgExportedV2, zxdg_imported_v2::ZxdgImportedV2},
    shell::client::xdg_toplevel::ResizeEdge,
};

use crate::{LayerOptions, gpu::GpuContext, protocols::SurfaceScale};

/// How far along the resize border from a corner the pointer grabs the corner, in logical pixels.
const CORNER: f64 = 16.0;

/// What kind of surface a window is.
pub(crate) enum Role {
    /// An ordinary window (`xdg_toplevel`).
    Toplevel(Window),
    /// A layer surface (`wlr-layer-shell`): a panel, an overlay.
    Layer(LayerSurface),
    /// A lock surface (`ext-session-lock`), and the output it covers.
    Lock(SessionLockSurface, WlOutput),
}

impl Role {
    pub fn wl_surface(&self) -> &WlSurface {
        match self {
            Role::Toplevel(window) => window.wl_surface(),
            Role::Layer(layer) => layer.wl_surface(),
            Role::Lock(lock, _) => lock.wl_surface(),
        }
    }
}

/// How a surface's buffer is scaled: by its viewport, at a fractional scale, or by an integer buffer scale.
fn apply_scale(wl_surface: &WlSurface, scale: &SurfaceScale, factor: f64, logical: (u32, u32)) -> TargetSize {
    match &scale.viewport {
        Some(viewport) => {
            viewport.set_destination(logical.0.max(1) as i32, logical.1.max(1) as i32);
            TargetSize::new(
                (logical.0 as f64 * factor).round().max(1.0) as u32,
                (logical.1 as f64 * factor).round().max(1.0) as u32,
            )
        }
        None => {
            let factor = factor.round().max(1.0) as u32;
            wl_surface.set_buffer_scale(factor as i32);
            TargetSize::new((logical.0 * factor).max(1), (logical.1 * factor).max(1))
        }
    }
}

/// A popup on a surface of its own (`xdg_popup`). The fields are in drop order: the wgpu surface goes before the
/// Wayland one.
pub(crate) struct PopupSurface {
    /// The popup's node in the window's GUI.
    pub node: NodeId,
    /// Created when the popup is first configured.
    target: Option<SurfaceTarget>,
    scale: SurfaceScale,
    pub popup: Popup,
    /// Whether the popup is placed, and so drawn.
    placed: bool,
    /// Whether the popup's parent is the window, rather than another popup: its position is then relative to the
    /// window's geometry, which a window that draws its own frame offsets by its resize border.
    pub of_window: bool,
    /// Whether it is modal, and so has a grab.
    pub modal: bool,
}

impl PopupSurface {
    pub fn new(node: NodeId, popup: Popup, scale: SurfaceScale, of_window: bool, modal: bool) -> Self {
        PopupSurface {
            node,
            target: None,
            scale,
            popup,
            placed: false,
            of_window,
            modal,
        }
    }
    /// Applies the compositor's placement, `position` and `size` in logical pixels relative to the parent's geometry,
    /// at the window's scale `factor`. `offset` is where the parent's geometry is on its surface, in physical pixels.
    /// The popup is drawn with the window's resources, so its surface has the window's `format`. Returns the popup's
    /// rectangle in physical pixels, for [`Gui::place_popup`].
    pub fn configure(
        &mut self,
        gpu: &mut GpuContext,
        format: silica_wgpu::wgpu::TextureFormat,
        factor: f64,
        position: (i32, i32),
        size: (i32, i32),
        offset: PhysicalVector,
    ) -> PhysicalRect {
        let logical = (size.0.max(1) as u32, size.1.max(1) as u32);
        let physical = apply_scale(self.popup.wl_surface(), &self.scale, factor, logical);
        match &mut self.target {
            Some(target) => target.resize(gpu.device(), physical),
            None => self.target = Some(gpu.create_target(self.popup.wl_surface(), physical, Some(format))),
        }
        self.placed = true;
        let origin = PhysicalPoint::new(
            (position.0 as f64 * factor).round() as i32,
            (position.1 as f64 * factor).round() as i32,
        );
        PhysicalRect::new(origin + offset, physical.to_i32().cast_unit())
    }
}

/// The toplevel state from the last configure that decorations depend on.
#[derive(Clone, Copy, Default)]
pub(crate) struct ToplevelState {
    /// Whether the compositor asked for client-side decorations.
    pub client_side: bool,
    pub maximized: bool,
    pub fullscreen: bool,
    pub tiled: bool,
    /// Whether the window is the active one, which its frame shows.
    pub activated: bool,
}

impl ToplevelState {
    pub fn new(configure: &WindowConfigure) -> Self {
        ToplevelState {
            client_side: configure.decoration_mode == DecorationMode::Client,
            maximized: configure.is_maximized(),
            fullscreen: configure.is_fullscreen(),
            tiled: configure.is_tiled(),
            activated: configure.is_activated(),
        }
    }
}

/// A surface with a GUI. The fields are in drop order: popups before their window, and wgpu surfaces before Wayland
/// ones.
pub(crate) struct AppWindow {
    pub id: WindowId,
    /// The popups on surfaces of their own, in the order they opened, so that a popup opened from inside another comes
    /// after it.
    pub popups: Vec<PopupSurface>,
    target: SurfaceTarget,
    accessibility: accesskit_unix::Adapter,
    resources: GuiResources,
    pub gui: Gui,
    /// The window this one belongs to, and whether it blocks it.
    pub parent: Option<WindowId>,
    pub modal: bool,
    /// The size in logical pixels: from the last configure, or what the window asks for until then. For an ordinary
    /// window, the size of its geometry, without the resize border around a frame silica draws.
    pub logical_size: (u32, u32),
    /// The size an ordinary window takes when the compositor leaves it to the window.
    pub default_size: (u32, u32),
    /// The size of an ordinary window's content that the app asked for, without a frame. `None` if it fits its GUI.
    pub content_size: Option<(u32, u32)>,
    /// The minimum size of an ordinary window's content that the app asked for, without a frame.
    pub min_size: Option<(u32, u32)>,
    /// An ordinary window's title.
    pub title: String,
    /// What silica puts around an ordinary window's content: the app action bar, and a title bar while the
    /// compositor leaves the decorations to it. Only ordinary windows have one.
    pub frame: Option<WindowFrame>,
    /// How much a frame adds to the content's size, in logical pixels.
    frame_size: (u32, u32),
    /// The controls the title bar was last given, once it has been.
    controls: Option<WindowControls>,
    /// The invisible border around a frame where the pointer resizes the window, in logical pixels: zero unless the
    /// window has a frame, floats, and its surface can be transparent.
    pub resize_border: u32,
    /// Where the pointer resizes a floating window with a frame whose surface can't be transparent, so that it has no
    /// border around it: this far inside the frame's edge, in logical pixels.
    grab_inside: u32,
    /// An ordinary window's state from its last configure.
    pub toplevel_state: ToplevelState,
    /// Along which axes the window is sized to fit its GUI: a layer surface's axes of size 0 that aren't stretched,
    /// and both axes of an ordinary window opened without a size.
    pub fit_content: (bool, bool),
    /// How a layer surface is placed.
    pub layer_options: Option<LayerOptions>,
    /// Whether a layer surface that takes no keyboard input takes it now, for a modal popup.
    popup_keyboard: bool,
    /// Whether the surface shows what is behind it where nothing is drawn: a layer surface made transparent.
    transparent: bool,
    /// The input region the surface has, in logical pixels, or `None` if it takes input everywhere.
    input_region: Option<Vec<LogicalRect>>,
    /// Whether the user can resize an ordinary window.
    pub resizable: bool,
    /// Whether the compositor chose the size of an ordinary window in its last configure.
    pub sized_by_compositor: bool,
    /// The scale factor: physical pixels per logical pixel.
    pub scale: f64,
    pub configured: bool,
    /// Waiting for a frame callback before drawing again.
    pub frame_pending: bool,
    /// Whether the surface takes keyboard input (windows, lock surfaces, and layer surfaces that ask for it).
    pub wants_keyboard: bool,
    /// The text input last given to the input method, while it is enabled.
    pub ime: Option<TextInput>,
    pub exported: Option<ZxdgExportedV2>,
    /// The handle the window was exported with, once the compositor gave it.
    pub export_handle: Option<String>,
    /// The file dialogs waiting for [`export_handle`](Self::export_handle), to belong to the window.
    pub waiting_file_dialogs: Vec<FileDialogRequest>,
    pub imported: Option<ZxdgImportedV2>,
    pub dialog: Option<XdgDialogV1>,
    /// For the window of a [`Dialog`](silica_gui::Dialog), the window that showed it and the dialog's ID there, which
    /// its answer goes to.
    pub shows_dialog: Option<(WindowId, DialogId)>,
    /// The app ID the window was opened with, which the windows of its dialogs share.
    pub app_id: Option<String>,
    /// The buffers of the window's icon, which must outlive it.
    pub icon_buffers: Vec<Buffer>,
    scale_objects: SurfaceScale,
    pub role: Role,
}

/// A rectangle in logical pixels: x, y, width and height.
type LogicalRect = (i32, i32, i32, i32);

/// The smallest rectangle in whole logical pixels around `rect`.
fn logical_rect(rect: PhysicalRect, scale: f64) -> LogicalRect {
    let floor = |physical: i32| (physical as f64 / scale).floor() as i32;
    let ceil = |physical: i32| (physical as f64 / scale).ceil() as i32;
    let (x, y) = (floor(rect.min_x()), floor(rect.min_y()));
    (x, y, ceil(rect.max_x()) - x, ceil(rect.max_y()) - y)
}

impl AppWindow {
    /// The format of the window's surface, which its resources draw in.
    pub fn format(&self) -> silica_wgpu::wgpu::TextureFormat {
        self.target.format()
    }
    /// A window with `gui` on the surface of `role`, at `logical_size` until it is configured.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: WindowId,
        role: Role,
        gui: Gui,
        gpu: &mut GpuContext,
        scale_objects: SurfaceScale,
        accessibility: accesskit_unix::Adapter,
        logical_size: (u32, u32),
        scale: f64,
    ) -> Self {
        let target = gpu.create_target(role.wl_surface(), TargetSize::new(1, 1), None);
        let resources = GuiResources::new(gpu.gpu(), target.format());
        AppWindow {
            id,
            popups: Vec::new(),
            target,
            accessibility,
            resources,
            gui,
            parent: None,
            modal: false,
            logical_size,
            default_size: logical_size,
            content_size: None,
            min_size: None,
            title: String::new(),
            frame: None,
            frame_size: (0, 0),
            controls: None,
            resize_border: 0,
            grab_inside: 0,
            toplevel_state: ToplevelState::default(),
            fit_content: (false, false),
            layer_options: None,
            popup_keyboard: false,
            transparent: false,
            input_region: None,
            resizable: true,
            sized_by_compositor: false,
            scale,
            configured: false,
            frame_pending: false,
            wants_keyboard: true,
            ime: None,
            exported: None,
            imported: None,
            dialog: None,
            shows_dialog: None,
            export_handle: None,
            waiting_file_dialogs: Vec::new(),
            app_id: None,
            icon_buffers: Vec::new(),
            scale_objects,
            role,
        }
    }
    pub fn wl_surface(&self) -> &WlSurface {
        self.role.wl_surface()
    }
    /// Whether `wl_surface` is this window's surface or one of its popups'. If it is a popup's, its node.
    pub fn owns(&self, wl_surface: &WlSurface) -> Option<Option<NodeId>> {
        if self.wl_surface() == wl_surface {
            return Some(None);
        }
        self.popups
            .iter()
            .find(|popup| popup.popup.wl_surface() == wl_surface)
            .map(|popup| Some(popup.node))
    }
    /// Lets a layer surface that takes no keyboard input, such as a panel, take it while a modal popup is `open`, so
    /// that a menu or a popover works from the keyboard, and give it back when the popup closes. A popup's grab alone
    /// doesn't: compositors (sway, niri) give it the keyboard only if its layer surface can have it.
    ///
    /// Giving it back clears the focus, which closing the popup gave to the button that opened it: no key reaches the
    /// surface now, so it shouldn't show a focus ring.
    pub fn take_keyboard_for_popups(&mut self, open: bool) {
        let Role::Layer(layer) = &self.role else {
            return;
        };
        let takes_none =
            (self.layer_options.as_ref()).is_some_and(|options| options.keyboard == KeyboardInteractivity::None);
        if takes_none && self.popup_keyboard != open {
            self.popup_keyboard = open;
            layer.set_keyboard_interactivity(self.layer_keyboard());
            layer.commit();
            // The focus stays where it is in a popup that is about to open in place of the closed one, such as the form
            // of a command chosen in a menu.
            if !open && self.focus_in_root() {
                self.gui.clear_focus();
            }
        }
    }
    /// Whether the widget with the focus is in the root's tree, rather than in a popup.
    fn focus_in_root(&self) -> bool {
        let root = self.gui.root();
        std::iter::successors(self.gui.focused(), |node| self.gui.get_parent(*node)).any(|node| node == root)
    }
    /// How a layer surface takes the keyboard now: as its options say, or exclusively while a popup needs it.
    pub fn layer_keyboard(&self) -> KeyboardInteractivity {
        match &self.layer_options {
            Some(options) if options.keyboard != KeyboardInteractivity::None => options.keyboard,
            _ if self.popup_keyboard => KeyboardInteractivity::Exclusive,
            _ => KeyboardInteractivity::None,
        }
    }
    /// Whether the surface takes keyboard input now.
    pub fn takes_keyboard(&self) -> bool {
        self.wants_keyboard || self.popup_keyboard
    }
    /// Whether the scale is fractional, through a viewport.
    pub fn has_viewport(&self) -> bool {
        self.scale_objects.viewport.is_some()
    }
    /// Where the window's geometry is on its surface, in physical pixels: inside the resize border.
    pub fn geometry_offset(&self) -> PhysicalVector {
        let border = (self.resize_border as f64 * self.scale).round() as i32;
        PhysicalVector::new(border, border)
    }
    /// Applies a new logical size or scale: configures the surface and tells the GUI its area, which is the window's
    /// geometry, inside the resize border.
    pub fn reconfigure(&mut self, gpu: &GpuContext) {
        let border = self.resize_border;
        let surface = (self.logical_size.0 + 2 * border, self.logical_size.1 + 2 * border);
        let size = apply_scale(self.role.wl_surface(), &self.scale_objects, self.scale, surface);
        self.target.resize(gpu.device(), size);
        self.gui.set_scale_factor(self.scale as f32);
        let offset = self.geometry_offset();
        let area = PhysicalSize::new(size.width as i32 - 2 * offset.x, size.height as i32 - 2 * offset.y);
        self.gui.set_area(PhysicalRect::new(
            PhysicalPoint::origin() + offset,
            area.max(PhysicalSize::new(1, 1)),
        ));
        if let Role::Toplevel(toplevel) = &self.role {
            let (width, height) = self.logical_size;
            toplevel.set_window_geometry(border, border, width, height);
        }
        self.resources.resize(size);
        self.gui.request_redraw();
    }
    /// Applies an ordinary window's state from a configure: shows or hides the frame, and the resize border. Call
    /// before taking the configure's size, since the frame changes the size the window asks for.
    pub fn apply_toplevel_state(&mut self, configure: &WindowConfigure, gpu: &GpuContext) {
        let state = ToplevelState::new(configure);
        self.toplevel_state = state;
        let framed = state.client_side && !state.fullscreen;
        let changed = self
            .frame
            .as_mut()
            .is_some_and(|frame| frame.set_decorated(&mut self.gui, framed));
        if changed {
            self.frame_size = self.measure_frame();
        }
        if let Some(frame) = &mut self.frame {
            frame.set_active(&mut self.gui, state.activated);
        }
        let mut controls_changed = false;
        if let Some(titlebar) = self.frame.as_ref().and_then(WindowFrame::titlebar) {
            let capabilities = configure.capabilities;
            let controls = WindowControls {
                minimize: capabilities.contains(WindowManagerCapabilities::MINIMIZE),
                maximize: self.resizable && capabilities.contains(WindowManagerCapabilities::MAXIMIZE),
                close: true,
            };
            controls_changed = self.controls.replace(controls) != Some(controls);
            titlebar.set_maximized(&mut self.gui, state.maximized);
            titlebar.set_controls(&mut self.gui, controls);
        }
        let floating = !(state.maximized || state.fullscreen || state.tiled);
        let border = match self.gui.theme().metric(MetricRole::WINDOW_RESIZE_BORDER) {
            Some(border) if framed && floating => border.round().max(0.0) as u32,
            _ => 0,
        };
        let transparent = self.target.set_transparent(gpu.device(), border > 0);
        (self.resize_border, self.grab_inside) = if transparent { (border, 0) } else { (0, border / 2) };
        // The title bar's controls are part of the window's minimum width.
        if changed || controls_changed {
            self.update_default_size();
        }
    }
    /// How much the frame adds to the content's size, in logical pixels: the title bar or the app action bar, and the
    /// frame's border. This lays the GUI out at its preferred size: reconfigure the window before drawing it.
    pub fn measure_frame(&mut self) -> (u32, u32) {
        let Some(frame) = &self.frame else {
            return (0, 0);
        };
        let (node, content) = (frame.node(), frame.content());
        if node == content {
            return (0, 0);
        }
        let scale = self.scale;
        // Laid out at its preferred size, where nothing overflows. The window's own size is set again before it is
        // drawn.
        let size = self.gui.measure_root(silica_gui::PhysicalSizeLimit::new(
            silica_gui::Limit::Unbounded,
            silica_gui::Limit::Unbounded,
        ));
        self.gui.set_area(PhysicalRect::new(PhysicalPoint::origin(), size));
        self.gui.layout();
        let outer = self.gui.get_area(node).map(|area| area.border_rect().size);
        let inner = self.gui.get_area(content).map(|area| area.border_rect().size);
        let (Some(outer), Some(inner)) = (outer, inner) else {
            return (0, 0);
        };
        let logical = |physical: i32| (physical.max(0) as f64 / scale).ceil() as u32;
        (logical(outer.width - inner.width), logical(outer.height - inner.height))
    }
    /// Works out the size an ordinary window asks for, with its frame if it has one, and its size limits.
    pub fn update_default_size(&mut self) {
        let Role::Toplevel(toplevel) = &self.role else {
            return;
        };
        let toplevel = toplevel.clone();
        let (extra_width, extra_height) = self.frame_size;
        // However small the app wants the window, its title bar's controls fit in it.
        let frame_width = match &self.frame {
            Some(frame) => frame.min_width(&mut self.gui),
            None => 0,
        };
        self.default_size = match self.content_size {
            Some((width, height)) => ((width + extra_width).max(frame_width), height + extra_height),
            None => self.fitted_size(),
        };
        if self.resizable {
            // Zero is no minimum along that axis.
            toplevel.set_min_size(match self.min_size {
                Some((width, height)) => Some(((width + extra_width).max(frame_width), height + extra_height)),
                None => Some((frame_width, 0)),
            });
        } else {
            toplevel.set_min_size(Some(self.default_size));
            toplevel.set_max_size(Some(self.default_size));
        }
        if !self.sized_by_compositor {
            self.logical_size = self.default_size;
        }
    }
    /// Puts an ordinary window's content in a frame, undecorated until a configure asks for client-side decorations,
    /// showing the app's actions.
    pub fn add_frame(&mut self, title: &str) {
        self.frame = Some(WindowFrame::new(&mut self.gui, title));
        self.frame_size = self.measure_frame();
    }
    /// Shows the app actions the GUI has now, after the app may have changed them, and takes the size the frame then
    /// asks for.
    pub fn update_frame(&mut self, gpu: &GpuContext) {
        if !self.frame.as_mut().is_some_and(|frame| frame.update(&mut self.gui)) {
            return;
        }
        self.frame_size = self.measure_frame();
        self.update_default_size();
        if self.configured {
            self.reconfigure(gpu);
        }
    }
    /// Applies a new scale factor. An ordinary window's frame and a GUI it fits are measured again, since text doesn't
    /// scale exactly, and the window takes the new size if the compositor leaves its size to it.
    pub fn set_scale(&mut self, scale: f64, gpu: &GpuContext) {
        self.scale = scale;
        self.gui.set_scale_factor(scale as f32);
        if let Role::Toplevel(_) = &self.role {
            self.frame_size = self.measure_frame();
            self.update_default_size();
        }
        if self.configured {
            self.reconfigure(gpu);
        }
    }
    /// The size the GUI fits in along the axes it is fitted to, in logical pixels, given the window's size along the
    /// others.
    pub fn fitted_size(&mut self) -> (u32, u32) {
        let scale = self.scale;
        let limit = |fit: bool, logical: u32| {
            if fit || logical == 0 {
                silica_gui::Limit::Unbounded
            } else {
                silica_gui::Limit::Max((logical as f64 * scale).round() as i32)
            }
        };
        let measured: PhysicalSize = self.gui.measure_root(silica_gui::PhysicalSizeLimit::new(
            limit(self.fit_content.0, self.logical_size.0),
            limit(self.fit_content.1, self.logical_size.1),
        ));
        let logical = |physical: i32| (physical as f64 / scale).ceil().max(1.0) as u32;
        (
            if self.fit_content.0 {
                logical(measured.width)
            } else {
                self.logical_size.0
            },
            if self.fit_content.1 {
                logical(measured.height)
            } else {
                self.logical_size.1
            },
        )
    }
    /// Makes the surface transparent where nothing is drawn, or opaque, filled with the background color, if it can't
    /// be transparent.
    pub fn set_transparent(&mut self, gpu: &GpuContext, transparent: bool) {
        self.transparent = self.target.set_transparent(gpu.device(), transparent);
        self.gui.request_redraw();
    }
    /// Draws a frame on the window's surface and each placed popup's, and gives assistive technology the new tree.
    /// Returns whether the window's frame was presented; if not, it should be drawn again soon.
    pub fn draw(&mut self, gpu: &mut GpuContext, compositor: &CompositorState) -> bool {
        self.gui.prepare(gpu.gpu(), &mut self.resources);
        self.update_input_region(compositor);
        let (gui, resources) = (&self.gui, &self.resources);
        let background = gui.background_color();
        // The resize border is transparent; the frame inside it draws the window's background.
        let clear = if self.resize_border > 0 || self.transparent {
            Rgba::NONE
        } else {
            background
        };
        let presented = self
            .target
            .present(gpu.gpu(), clear, |pass| gui.render(resources, pass), || {});
        if presented == Presented::Lost {
            gpu.replace_surface(&mut self.target, self.role.wl_surface());
        }
        // A popup that missed its frame is drawn again with the next one, or what changed on it isn't shown until
        // it changes again (such as the hover of the item under the pointer when a menu opens).
        let mut popups_presented = true;
        for popup in &mut self.popups {
            let (Some(target), true) = (&mut popup.target, popup.placed) else {
                continue;
            };
            let node = popup.node;
            let result = target.present(
                gpu.gpu(),
                background,
                |pass| gui.render_popup(node, resources, pass),
                || {},
            );
            if result == Presented::Lost {
                gpu.replace_surface(target, popup.popup.wl_surface());
            }
            popups_presented &= result == Presented::Yes;
        }
        self.accessibility.update_if_active(|| gui.accessibility_tree());
        if presented != Presented::Yes || !popups_presented {
            self.gui.request_redraw();
        }
        presented == Presented::Yes
    }
    /// Lets the pointer through the parts of a transparent surface where the GUI draws nothing, to what is shown there.
    /// The region applies with the surface's next commit, when the frame is presented.
    fn update_input_region(&mut self, compositor: &CompositorState) {
        let rects = if self.transparent {
            self.gui.input_region()
        } else {
            None
        };
        let rects = rects.map(|rects| {
            let rects = rects.iter().map(|rect| logical_rect(*rect, self.scale));
            rects.collect::<Vec<_>>()
        });
        if rects == self.input_region {
            return;
        }
        match &rects {
            Some(rects) => {
                let Ok(region) = Region::new(compositor) else {
                    return;
                };
                for (x, y, width, height) in rects {
                    region.add(*x, *y, *width, *height);
                }
                self.wl_surface().set_input_region(Some(region.wl_region()));
            }
            None => self.wl_surface().set_input_region(None),
        }
        self.input_region = rects;
    }
    /// Changes an ordinary window's title, on the compositor's decorations and on its frame.
    pub fn set_title(&mut self, title: &str) {
        self.title = title.to_string();
        if let Role::Toplevel(toplevel) = &self.role {
            toplevel.set_title(title);
        }
        if let Some(frame) = &mut self.frame {
            frame.set_title(&mut self.gui, title);
        }
    }
    /// Which edge of the window the pointer at `position` (logical pixels on the surface) grabs, if it is on the resize
    /// border (or close inside the frame's edge, without one). Near a corner, it grabs the corner.
    pub fn resize_edge(&self, position: (f64, f64)) -> Option<ResizeEdge> {
        let grab = (self.resize_border + self.grab_inside) as f64;
        if grab == 0.0 {
            return None;
        }
        let border = self.resize_border as f64;
        let (width, height) = (
            self.logical_size.0 as f64 + 2.0 * border,
            self.logical_size.1 as f64 + 2.0 * border,
        );
        let (x, y) = position;
        if x >= grab && x < width - grab && y >= grab && y < height - grab {
            return None;
        }
        // Along an edge, the part within this distance of a corner grabs the corner.
        let corner = grab + CORNER;
        let (left, right, top, bottom) = (x < corner, x >= width - corner, y < corner, y >= height - corner);
        Some(match (top, bottom, left, right) {
            (true, _, true, _) => ResizeEdge::TopLeft,
            (true, _, _, true) => ResizeEdge::TopRight,
            (_, true, true, _) => ResizeEdge::BottomLeft,
            (_, true, _, true) => ResizeEdge::BottomRight,
            (true, ..) => ResizeEdge::Top,
            (_, true, ..) => ResizeEdge::Bottom,
            (_, _, true, _) => ResizeEdge::Left,
            _ => ResizeEdge::Right,
        })
    }
    /// Gives assistive technology the whole tree, if it asks for one.
    pub fn update_accessibility(&mut self) {
        let gui = &self.gui;
        self.accessibility.update_if_active(|| gui.accessibility_tree());
    }
    /// Tells the GUI and assistive technology whether the window, or one of its popups, has the keyboard focus.
    pub fn set_focused(&mut self, focused: bool) {
        self.gui.set_window_active(focused);
        self.accessibility.update_window_focus_state(focused);
    }
}

impl Drop for AppWindow {
    fn drop(&mut self) {
        // A popup must be destroyed before the popup it was opened from, and all before the window.
        while self.popups.pop().is_some() {}
        if let Some(exported) = self.exported.take() {
            exported.destroy();
        }
        if let Some(imported) = self.imported.take() {
            imported.destroy();
        }
        if let Some(dialog) = self.dialog.take() {
            dialog.destroy();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logical_rects_cover_the_physical_ones() {
        let rect = PhysicalRect::new(PhysicalPoint::new(10, 15), PhysicalSize::new(20, 30));
        assert_eq!(logical_rect(rect, 1.0), (10, 15, 20, 30));
        assert_eq!(logical_rect(rect, 1.5), (6, 10, 14, 20));
    }
}
