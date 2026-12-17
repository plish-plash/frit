//! The wgpu instance, adapter, device and queue that every surface of an app shares.

use std::ptr::NonNull;

use frit_wgpu::{Gpu, SurfaceTarget, TargetSize, wgpu};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle,
    WaylandWindowHandle,
};
use wayland_client::{Connection, Proxy, protocol::wl_surface::WlSurface};

/// The Wayland display, as wgpu wants it for the instance (EGL needs it up front).
#[derive(Debug)]
struct Display(Connection);

impl HasDisplayHandle for Display {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        // SAFETY: the connection, and so the display pointer, lives as long as `self`.
        Ok(unsafe { DisplayHandle::borrow_raw(raw_display_handle(&self.0)) })
    }
}

fn raw_display_handle(conn: &Connection) -> RawDisplayHandle {
    let display = NonNull::new(conn.backend().display_ptr().cast()).expect("a system Wayland backend");
    RawDisplayHandle::Wayland(WaylandDisplayHandle::new(display))
}

/// The instance, and once the first surface exists, the adapter, device and queue.
pub(crate) struct GpuContext {
    conn: Connection,
    instance: wgpu::Instance,
    device: Option<(wgpu::Adapter, wgpu::Device, wgpu::Queue)>,
}

impl GpuContext {
    pub fn new(conn: &Connection) -> Self {
        let descriptor = wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(Display(conn.clone())));
        GpuContext {
            conn: conn.clone(),
            instance: wgpu::Instance::new(descriptor),
            device: None,
        }
    }

    /// Creates a wgpu surface for `wl_surface`, and the device on first use, on an adapter that can present to it.
    ///
    /// The returned surface must be dropped before `wl_surface` is destroyed.
    fn create_surface(&mut self, wl_surface: &WlSurface) -> wgpu::Surface<'static> {
        let window = NonNull::new(wl_surface.id().as_ptr().cast()).expect("a live wl_surface");
        // SAFETY: the owner of the surface keeps the `wl_surface` alive until after the wgpu surface is dropped.
        let surface = unsafe {
            self.instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: Some(raw_display_handle(&self.conn)),
                    raw_window_handle: RawWindowHandle::Wayland(WaylandWindowHandle::new(window)),
                })
                .expect("failed to create a wgpu surface")
        };
        if self.device.is_none() {
            self.device = Some(pollster::block_on(async {
                let adapter = self
                    .instance
                    .request_adapter(&wgpu::RequestAdapterOptions {
                        compatible_surface: Some(&surface),
                        ..Default::default()
                    })
                    .await
                    .expect("no GPU adapter can present to Wayland surfaces");
                let (device, queue) = frit_wgpu::request_device(&adapter, Some("frit-wayland"))
                    .await
                    .expect("failed to create a GPU device");
                (adapter, device, queue)
            }));
        }
        surface
    }

    /// A surface target for `wl_surface`, at `size` in physical pixels. It must be dropped before `wl_surface` is
    /// destroyed.
    ///
    /// A surface drawn with the resources of another, such as a popup's with its window's, must be given that
    /// surface's `format` (see [`SurfaceTarget::with_format`]); `None` picks one.
    pub fn create_target(
        &mut self,
        wl_surface: &WlSurface,
        size: TargetSize,
        format: Option<wgpu::TextureFormat>,
    ) -> SurfaceTarget {
        let first = self.device.is_none();
        let surface = self.create_surface(wl_surface);
        let (adapter, device, _) = self.parts();
        let target = match format {
            Some(format) => SurfaceTarget::with_format(surface, adapter, device, size, format),
            None => SurfaceTarget::new(surface, adapter, device, size),
        };
        if first {
            log::info!("Rendering to {:?}", target.format());
        }
        target
    }

    /// Replaces a lost surface of `target`, which is `wl_surface`'s.
    pub fn replace_surface(&mut self, target: &mut SurfaceTarget, wl_surface: &WlSurface) {
        let surface = self.create_surface(wl_surface);
        target.replace(self.device(), surface);
    }

    fn parts(&self) -> &(wgpu::Adapter, wgpu::Device, wgpu::Queue) {
        self.device.as_ref().expect("`create_surface` creates the device first")
    }
    pub fn device(&self) -> &wgpu::Device {
        &self.parts().1
    }
    pub fn gpu(&self) -> Gpu<'_> {
        let (_, device, queue) = self.parts();
        Gpu::new(device, queue)
    }
}
