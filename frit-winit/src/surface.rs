//! The window surface and the GPU device of a desktop app.

use std::sync::Arc;

use frit::Rgba;
use frit_wgpu::{Gpu, Presented, SurfaceTarget, TargetSize, wgpu};
use wgpu::wgt::WgpuHasDisplayHandle;

/// The wgpu instance, adapter, device and queue of a desktop app, and its window's surface.
pub(crate) struct Surface<W> {
    instance: wgpu::Instance,
    _adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    target: SurfaceTarget,
    window: Arc<W>,
}

impl<W: wgpu::DisplayAndWindowHandle + 'static> Surface<W> {
    /// Creates a surface for `window`, and a device, choosing an adapter that can present to it.
    ///
    /// `size` is the initial surface size in physical pixels.
    ///
    /// # Panics
    ///
    /// Panics if no suitable adapter or device is available.
    pub fn new(display: Box<dyn WgpuHasDisplayHandle>, window: Arc<W>, size: TargetSize) -> Self {
        pollster::block_on(async {
            log::info!("Initializing wgpu...");
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(display));
            let surface = instance.create_surface(window.clone()).unwrap();
            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    compatible_surface: Some(&surface),
                    ..Default::default()
                })
                .await
                .expect("Failed to find an appropriate adapter");
            let (device, queue) = frit_wgpu::request_device(&adapter, None)
                .await
                .expect("Failed to create device");
            let target = SurfaceTarget::new(surface, &adapter, &device, size);
            log::info!("Rendering to {:?}", target.format());
            Surface {
                instance,
                _adapter: adapter,
                device,
                queue,
                target,
                window,
            }
        })
    }

    /// The device and queue, for rendering.
    pub fn gpu(&self) -> Gpu<'_> {
        Gpu::new(&self.device, &self.queue)
    }
    /// The format of the window surface. Pipelines that draw to it must use this format.
    pub fn surface_format(&self) -> wgpu::TextureFormat {
        self.target.format()
    }
    /// Reconfigures the surface for a new window size in physical pixels.
    pub fn resize(&mut self, size: TargetSize) {
        self.target.resize(&self.device, size);
    }
    /// Draws a frame and presents it, as [`SurfaceTarget::present`] does, recreating the surface if it was lost.
    /// Returns whether a frame was presented; if not, the caller should try again later.
    pub fn present(
        &mut self,
        clear: Rgba,
        draw: impl FnOnce(&mut wgpu::RenderPass),
        before_present: impl FnOnce(),
    ) -> bool {
        let gpu = Gpu::new(&self.device, &self.queue);
        match self.target.present(gpu, clear, draw, before_present) {
            Presented::Yes => true,
            Presented::Skipped => false,
            Presented::Lost => {
                let surface = self.instance.create_surface(self.window.clone()).unwrap();
                self.target.replace(&self.device, surface);
                false
            }
        }
    }
}
