//! What the runtime does with each kind of Wayland event, as smithay-client-toolkit's handlers.

use silica_app::{App, WindowId};
use silica_gui::{PhysicalPoint, WheelDelta};
use smithay_client_toolkit::{
    activation::{ActivationHandler, RequestData},
    compositor::CompositorHandler,
    data_device_manager::{WritePipe, data_source::DataSourceHandler},
    delegate_registry,
    output::{OutputHandler, OutputState},
    primary_selection::{device::PrimarySelectionDeviceHandler, selection::PrimarySelectionSourceHandler},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers as SctkModifiers, RawModifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler, ThemeSpec},
    },
    session_lock::{SessionLock, SessionLockHandler, SessionLockSurface, SessionLockSurfaceConfigure},
    shell::{
        WaylandSurface,
        wlr_layer::{LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
        xdg::{
            popup::{Popup, PopupConfigure, PopupHandler},
            window::{Window, WindowConfigure, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler},
};
use wayland_client::{
    Connection, QueueHandle,
    protocol::{
        wl_data_device_manager::DndAction, wl_data_source::WlDataSource, wl_keyboard::WlKeyboard, wl_output,
        wl_pointer::WlPointer, wl_seat::WlSeat, wl_surface::WlSurface,
    },
};
use wayland_protocols::wp::primary_selection::zv1::client::{
    zwp_primary_selection_device_v1::ZwpPrimarySelectionDeviceV1,
    zwp_primary_selection_source_v1::ZwpPrimarySelectionSourceV1,
};

use crate::{
    LockState,
    input::{self, InputEvent, KeyboardEvent, MouseButtonEvent},
    runtime::Runtime,
    window::Role,
};

impl<A: App> Runtime<A> {
    /// The compositor gave a window its size, in logical pixels; zero along an axis leaves it to the window.
    fn configured(&mut self, wl_surface: &WlSurface, size: (u32, u32)) {
        let state = &mut self.state;
        let Some(window) = state
            .windows
            .iter_mut()
            .find(|window| window.wl_surface() == wl_surface)
        else {
            return;
        };
        window.logical_size = (
            if size.0 > 0 {
                size.0
            } else {
                window.logical_size.0.max(1)
            },
            if size.1 > 0 {
                size.1
            } else {
                window.logical_size.1.max(1)
            },
        );
        window.configured = true;
        window.reconfigure(&state.gpu);
    }
    /// Notes that the window `left` doesn't have the keyboard focus any more.
    fn keyboard_left(&mut self, left: Option<WindowId>) {
        if left.is_some() && self.state.keyboard_focus == left {
            self.state.keyboard_focus = None;
        }
        if let Some(window) = left.and_then(|id| self.state.window_mut(id)) {
            window.set_focused(false);
        }
    }
    /// A key event, for the window with the keyboard focus.
    fn key(&mut self, event: KeyEvent, pressed: bool, repeat: bool) {
        // smithay-client-toolkit drops `wl_keyboard.enter` when it arrives before a keymap it can read (as with
        // sway's virtual keyboards), so without a known focus, keys go to the one window that takes the keyboard, if
        // there is one, which then has the focus.
        if self.state.keyboard_focus.is_none() {
            let mut wanting = self.state.windows.iter().filter(|window| window.takes_keyboard());
            if let (Some(window), None) = (wanting.next(), wanting.next()) {
                let id = window.id;
                self.state.keyboard_focus = Some(id);
                if let Some(window) = self.state.window_mut(id) {
                    window.set_focused(true);
                }
            }
        }
        let Some(id) = self.state.keyboard_focus else {
            return;
        };
        let modifiers = self.state.modifiers;
        let mut events = vec![InputEvent::Keyboard(KeyboardEvent {
            key: input::key(event.keysym, event.raw_code),
            modifiers,
            pressed,
            repeat,
        })];
        if pressed {
            events.extend(silica_gui::typed_text(event.utf8.as_deref(), modifiers).map(InputEvent::Text));
        }
        self.input(id, None, events);
    }
    /// Handles a pointer event on the resize border around a window's frame: shows the cursor for the edge it grabs,
    /// and starts resizing on a press. Returns whether the event was the border's, which the GUI doesn't see.
    fn resize_border_event(&mut self, id: WindowId, event: &PointerEvent) -> bool {
        let Some(window) = self.state.window(id) else {
            return false;
        };
        let edge = window.resize_edge(event.position);
        let current = self
            .state
            .pointer_edge
            .filter(|(window, _)| *window == id)
            .map(|(_, edge)| edge);
        match event.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                let Some(edge) = edge else {
                    if current.is_some() {
                        self.state.pointer_edge = None;
                    }
                    return false;
                };
                self.state.pointer_edge = Some((id, edge));
                self.state.pointer_focus = Some((id, None));
                if current.is_none() {
                    // The pointer left the GUI's area, which is inside the border.
                    self.input(id, None, vec![InputEvent::MouseOut]);
                }
                self.state.update_cursor();
                true
            }
            PointerEventKind::Press { serial, .. } if current.is_some() => {
                self.pressed(serial);
                if let (Some(seat), Some(edge), Some(Role::Toplevel(toplevel))) = (
                    &self.state.seat,
                    current,
                    self.state.window(id).map(|window| &window.role),
                ) {
                    toplevel.resize(seat, serial, edge);
                }
                true
            }
            PointerEventKind::Release { .. } | PointerEventKind::Axis { .. } => current.is_some(),
            PointerEventKind::Leave { .. } => {
                if current.is_some() {
                    self.state.pointer_edge = None;
                }
                false
            }
            _ => false,
        }
    }
    /// The latest key or button press, which popup grabs, selections and activation tokens cite.
    fn pressed(&mut self, serial: u32) {
        self.state.last_serial = Some(serial);
        self.state.selections.borrow_mut().serial = Some(serial);
    }
}

impl<A: App> CompositorHandler for Runtime<A> {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, wl_surface: &WlSurface, factor: i32) {
        let state = &mut self.state;
        // With a viewport, the fractional scale says the scale instead.
        if let Some(window) = state
            .windows
            .iter_mut()
            .find(|window| window.wl_surface() == wl_surface)
            && !window.has_viewport()
            && window.scale != factor as f64
        {
            window.set_scale(factor as f64, &state.gpu);
        }
    }
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, wl_surface: &WlSurface, _time: u32) {
        if let Some(window) = self
            .state
            .windows
            .iter_mut()
            .find(|window| window.wl_surface() == wl_surface)
        {
            window.frame_pending = false;
        }
    }
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &wl_output::WlOutput) {}
}

impl<A: App> OutputHandler for Runtime<A> {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.state.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        if self.started {
            self.output_added(output);
        }
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.output_removed(output);
    }
}

impl<A: App> WindowHandler for Runtime<A> {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, toplevel: &Window) {
        if let Some((id, _)) = self.state.find(toplevel.wl_surface()) {
            self.close_requested(id);
        }
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        toplevel: &Window,
        configure: WindowConfigure,
        _serial: u32,
    ) {
        let wl_surface = toplevel.wl_surface();
        let (width, height) = configure.new_size;
        // Without a size from the compositor, the window takes the size it asked for.
        let Some(window) = self
            .state
            .windows
            .iter_mut()
            .find(|window| window.wl_surface() == wl_surface)
        else {
            return;
        };
        window.sized_by_compositor = width.is_some() && height.is_some();
        let requested = window.default_size;
        window.apply_toplevel_state(&configure, &self.state.gpu);
        let default = window.default_size;
        let mut size = (
            width.map_or(default.0, |width| width.get()),
            height.map_or(default.1, |height| height.get()),
        );
        // A compositor may give a floating window the size it asked for, which is too small once this configure has
        // added a frame (the first one usually asks for client-side decorations). The window then takes the size it
        // asks for now, with its new size limits in the same commit, rather than drawing a clipped frame and growing
        // on the next configure.
        let state = window.toplevel_state;
        let floating = !(state.maximized || state.fullscreen || state.tiled);
        if floating && size == requested {
            size = default;
        }
        self.configured(wl_surface, size);
    }
}

impl<A: App> PopupHandler for Runtime<A> {
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, popup: &Popup, config: PopupConfigure) {
        let state = &mut self.state;
        for window in &mut state.windows {
            let factor = window.scale;
            let offset = window.geometry_offset();
            let format = window.format();
            if let Some(surface) = window
                .popups
                .iter_mut()
                .find(|surface| surface.popup.wl_surface() == popup.wl_surface())
            {
                // A popup of the window is placed relative to its geometry, inside the resize border.
                let offset = if surface.of_window { offset } else { Default::default() };
                let size = (config.width, config.height);
                let rect = surface.configure(&mut state.gpu, format, factor, config.position, size, offset);
                let node = surface.node;
                window.gui.place_popup(node, rect);
                return;
            }
        }
    }
    fn done(&mut self, _: &Connection, _: &QueueHandle<Self>, popup: &Popup) {
        if let Some((id, Some(node))) = self.state.find(popup.wl_surface())
            && let Some(window) = self.state.window_mut(id)
        {
            let executor = window.gui.dismiss_popup(node);
            self.execute(id, executor);
        }
    }
}

impl<A: App> LayerShellHandler for Runtime<A> {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if let Some((id, _)) = self.state.find(layer.wl_surface()) {
            self.state.windows.retain(|window| window.id != id);
            let closed = self.hooks.surface_closed;
            self.call(|app, context| closed(app, context, id));
        }
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        self.configured(layer.wl_surface(), configure.new_size);
    }
}

impl<A: App> SessionLockHandler for Runtime<A> {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        let changed = self.hooks.lock_changed;
        self.call(|app, context| changed(app, context, LockState::Locked));
    }
    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.state.lock = None;
        self.state
            .windows
            .retain(|window| !matches!(window.role, crate::window::Role::Lock(..)));
        let changed = self.hooks.lock_changed;
        self.call(|app, context| changed(app, context, LockState::Finished));
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _serial: u32,
    ) {
        self.configured(surface.wl_surface(), configure.new_size);
    }
}

impl<A: App> SeatHandler for Runtime<A> {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.state.seats
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: WlSeat, capability: Capability) {
        // Input from every seat reaches the GUIs, but grabs, selections and tokens cite the latest seat's
        // (https://github.com/plish-plash/silica/issues/11).
        self.state.seat = Some(seat.clone());
        self.state.selections.borrow_mut().add_seat(&seat);
        self.state.add_text_input(&seat);
        let state = &mut self.state;
        if capability == Capability::Keyboard && state.keyboard.is_none() {
            let repeat = Box::new(|runtime: &mut Self, _: &WlKeyboard, event: KeyEvent| runtime.key(event, true, true));
            state.keyboard = state
                .seats
                .get_keyboard_with_repeat(qh, &seat, None, state.loop_handle(), repeat)
                .ok();
        }
        if capability == Capability::Pointer && state.pointer.is_none() {
            let surface = state.create_surface();
            state.pointer = state
                .seats
                .get_pointer_with_theme::<Self, ()>(qh, &seat, state.shm.wl_shm(), surface, ThemeSpec::default())
                .ok();
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat, capability: Capability) {
        if capability == Capability::Keyboard
            && let Some(keyboard) = self.state.keyboard.take()
        {
            keyboard.release();
            // Without a keyboard, no surface is told that it left.
            self.keyboard_left(self.state.keyboard_focus);
        }
        if capability == Capability::Pointer
            && let Some(pointer) = self.state.pointer.take()
        {
            pointer.pointer().release();
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

impl<A: App> KeyboardHandler for Runtime<A> {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        wl_surface: &WlSurface,
        _serial: u32,
        _raw: &[u32],
        _keysyms: &[Keysym],
    ) {
        let focus = self.state.find(wl_surface).map(|(id, _)| id);
        self.state.keyboard_focus = focus;
        if let Some(window) = focus.and_then(|id| self.state.window_mut(id)) {
            window.set_focused(true);
        }
    }
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, wl_surface: &WlSurface, _: u32) {
        // A popup that has closed is no longer found, but the keyboard left the window it belonged to.
        let left = self.state.find(wl_surface).map(|(id, _)| id);
        self.keyboard_left(left.or(self.state.keyboard_focus));
    }
    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, serial: u32, event: KeyEvent) {
        self.pressed(serial);
        self.key(event, true, false);
    }
    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        self.key(event, true, true);
    }
    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        self.key(event, false, false);
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _serial: u32,
        modifiers: SctkModifiers,
        _raw: RawModifiers,
        _layout: u32,
    ) {
        let modifiers = input::modifiers(&modifiers);
        self.state.modifiers = modifiers;
        // Every GUI keeps the modifiers for its pointer events (Shift+click in a list), whichever window has the
        // keyboard.
        self.input_all(|| InputEvent::ModifiersChanged(modifiers));
    }
}

impl<A: App> PointerHandler for Runtime<A> {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlPointer, events: &[PointerEvent]) {
        for event in events {
            let Some((id, popup)) = self.state.find(&event.surface) else {
                continue;
            };
            if let PointerEventKind::Enter { .. } = event.kind {
                // The cursor is set again on every surface the pointer enters, even onto the resize border.
                self.state.cursor = None;
            }
            if popup.is_none() && self.resize_border_event(id, event) {
                continue;
            }
            let Some(scale) = self.state.window_mut(id).map(|window| window.scale) else {
                continue;
            };
            let position = PhysicalPoint::new(
                (event.position.0 * scale).round() as i32,
                (event.position.1 * scale).round() as i32,
            );
            let input = match event.kind {
                PointerEventKind::Enter { .. } => {
                    self.state.pointer_focus = Some((id, popup));
                    InputEvent::MouseMotion(position)
                }
                PointerEventKind::Leave { .. } => {
                    if self.state.pointer_focus == Some((id, popup)) {
                        self.state.pointer_focus = None;
                    }
                    InputEvent::MouseOut
                }
                PointerEventKind::Motion { .. } => InputEvent::MouseMotion(position),
                PointerEventKind::Press { button, serial, .. } => {
                    self.pressed(serial);
                    InputEvent::MouseButton(MouseButtonEvent { button, pressed: true })
                }
                PointerEventKind::Release { button, .. } => {
                    InputEvent::MouseButton(MouseButtonEvent { button, pressed: false })
                }
                PointerEventKind::Axis {
                    horizontal, vertical, ..
                } => {
                    // Wayland's axes grow down and to the right; silica's wheel deltas grow toward the content's start.
                    let delta = if vertical.value120 != 0 || horizontal.value120 != 0 {
                        WheelDelta::Lines(euclid::Vector2D::new(
                            -horizontal.value120 as f32 / 120.0,
                            -vertical.value120 as f32 / 120.0,
                        ))
                    } else if vertical.discrete != 0 || horizontal.discrete != 0 {
                        WheelDelta::Lines(euclid::Vector2D::new(
                            -horizontal.discrete as f32,
                            -vertical.discrete as f32,
                        ))
                    } else {
                        WheelDelta::Pixels(euclid::Vector2D::new(
                            (-horizontal.absolute * scale) as f32,
                            (-vertical.absolute * scale) as f32,
                        ))
                    };
                    InputEvent::MouseWheel(delta)
                }
            };
            self.input(id, popup, vec![input]);
        }
    }
}

impl<A: App> ShmHandler for Runtime<A> {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.state.shm
    }
}

impl<A: App> ActivationHandler for Runtime<A> {
    type RequestUdata = u64;
    fn new_token(&mut self, token: String, data: &RequestData<u64>) {
        if let Some(then) = self.state.token_callbacks.remove(&data.udata) {
            self.call(|app, context| then(app, context, Some(token)));
        }
    }
}

// Selections, and the source of the app's own drags. Drags over the app's windows are handled in `drag.rs`.

impl<A: App> DataSourceHandler for Runtime<A> {
    fn accept_mime(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: Option<String>) {}
    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &WlDataSource,
        mime: String,
        pipe: WritePipe,
    ) {
        let selections = self.state.selections.borrow();
        if selections.is_drag_source(source) {
            selections.send_drag(&mime, pipe);
        } else {
            selections.send_clipboard(source, &mime, pipe);
        }
    }
    // A drag's source is cancelled when it is dropped where nothing accepts it, as well as when it is replaced.
    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        if !self.drag_source_ended(source) {
            self.state.selections.borrow_mut().clipboard_cancelled(source);
        }
        self.update();
    }
    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}
    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        self.drag_source_ended(source);
    }
    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: DndAction) {}
}

impl<A: App> PrimarySelectionDeviceHandler for Runtime<A> {
    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &ZwpPrimarySelectionDeviceV1) {}
}

impl<A: App> PrimarySelectionSourceHandler for Runtime<A> {
    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &ZwpPrimarySelectionSourceV1,
        mime: String,
        pipe: WritePipe,
    ) {
        self.state.selections.borrow().send_primary(source, &mime, pipe);
    }
    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &ZwpPrimarySelectionSourceV1) {
        self.state.selections.borrow_mut().primary_cancelled(source);
    }
}

impl<A: App> ProvidesRegistryState for Runtime<A> {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.state.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_registry!(@<A: App> Runtime<A>);
smithay_client_toolkit::delegate_dispatch2!(@<A: App> Runtime<A>);
