//! Presenting to a window's surface, for the desktop backends.

use frit_color::Rgba;

use crate::{Gpu, TargetSize};

/// Asks `adapter` for the device and queue that a desktop backend draws with: no optional features, the limits of
/// WebGL 2 with the adapter's texture and buffer sizes (so that images the size of the screen and large 3D models fit),
/// and a preference for using little memory.
///
/// # Errors
///
/// Returns wgpu's error if the adapter can't create the device.
pub async fn request_device(
    adapter: &wgpu::Adapter,
    label: Option<&str>,
) -> Result<(wgpu::Device, wgpu::Queue), wgpu::RequestDeviceError> {
    adapter
        .request_device(&wgpu::DeviceDescriptor {
            label,
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits {
                // Large models have more vertices than the default allows.
                max_buffer_size: adapter.limits().max_buffer_size,
                ..wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits())
            },
            default_queue: wgpu::QueueDescriptor::default(),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            trace: wgpu::Trace::Off,
        })
        .await
}

/// What [`SurfaceTarget::present`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presented {
    /// The frame was drawn and presented.
    Yes,
    /// No frame was available (the window is hidden, the surface timed out or had to be configured again). Try again
    /// later.
    Skipped,
    /// The surface was lost. Create a new one for the window and give it to [`SurfaceTarget::replace`], then try
    /// again.
    Lost,
}

/// A window's wgpu surface, with its configuration: what frit's desktop backends present frames to.
///
/// The format is an sRGB format if the surface supports one, so that the GPU encodes frit's linear colors and blends
/// linearly. Otherwise frit encodes its colors itself, and blending happens in gamma space.
///
/// The surface is opaque unless it is made transparent with [`set_transparent`](Self::set_transparent).
pub struct SurfaceTarget {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// The opaque alpha mode the surface was configured with first.
    opaque_mode: wgpu::CompositeAlphaMode,
    /// Whether the surface supports premultiplied alpha, which frit's blending produces.
    premultiplied: bool,
}

impl SurfaceTarget {
    /// Configures `surface` at `size`, in physical pixels (zero sizes are raised to 1).
    ///
    /// # Panics
    ///
    /// Panics if `adapter` can't present to `surface`.
    pub fn new(
        surface: wgpu::Surface<'static>,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        size: TargetSize,
    ) -> Self {
        Self::configure(surface, adapter, device, size, None)
    }
    /// Configures `surface` at `size`, in physical pixels (zero sizes are raised to 1), with `format`, the format of
    /// another target. A surface drawn with the resources of another, such as a popup's with its window's, must have
    /// its format: two surfaces of the same app may list their formats in different orders (on Wayland, the order can
    /// come from the compositor's feedback for each surface, which changes over time), so [`new`](Self::new) may pick
    /// different ones.
    ///
    /// # Panics
    ///
    /// Panics if `adapter` can't present to `surface`, or not in `format`.
    pub fn with_format(
        surface: wgpu::Surface<'static>,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        size: TargetSize,
        format: wgpu::TextureFormat,
    ) -> Self {
        Self::configure(surface, adapter, device, size, Some(format))
    }
    fn configure(
        surface: wgpu::Surface<'static>,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        size: TargetSize,
        format: Option<wgpu::TextureFormat>,
    ) -> Self {
        let mut config = surface
            .get_default_config(adapter, size.width.max(1), size.height.max(1))
            .expect("the adapter can't present to the surface");
        let capabilities = surface.get_capabilities(adapter);
        let mut formats = capabilities.formats.iter().copied();
        let chosen = match format {
            Some(format) => Some(
                formats
                    .find(|&supported| supported == format)
                    .unwrap_or_else(|| panic!("the surface can't present in {format:?}")),
            ),
            None => formats.find(|format| format.has_srgb_suffix()),
        };
        if let Some(format) = chosen {
            config.format = format;
        }
        surface.configure(device, &config);
        SurfaceTarget {
            surface,
            opaque_mode: config.alpha_mode,
            premultiplied: capabilities
                .alpha_modes
                .contains(&wgpu::CompositeAlphaMode::PreMultiplied),
            config,
        }
    }
    /// The surface's format. Whatever draws to it, such as `frit`'s `GuiResources`, must use this format.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.config.format
    }
    /// The surface's size, in physical pixels.
    pub fn size(&self) -> TargetSize {
        TargetSize::new(self.config.width, self.config.height)
    }
    /// Configures the surface for a new size in physical pixels (zero sizes are raised to 1). Does nothing if the size
    /// is the same.
    pub fn resize(&mut self, device: &wgpu::Device, size: TargetSize) {
        let (width, height) = (size.width.max(1), size.height.max(1));
        if (width, height) != (self.config.width, self.config.height) {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(device, &self.config);
        }
    }
    /// Whether the surface can be [made transparent](Self::set_transparent).
    pub fn can_be_transparent(&self) -> bool {
        self.premultiplied
    }
    /// Makes the surface transparent, so that the windowing system shows what is behind it wherever the frame isn't
    /// opaque (such as the invisible resize border around a window that draws its own decorations), or opaque again.
    /// The frame's colors are taken as premultiplied by their alpha, which is what frit's drawing produces. Returns
    /// whether the surface is now transparent: never if it [can't be](Self::can_be_transparent).
    pub fn set_transparent(&mut self, device: &wgpu::Device, transparent: bool) -> bool {
        let mode = if transparent && self.premultiplied {
            wgpu::CompositeAlphaMode::PreMultiplied
        } else {
            self.opaque_mode
        };
        if mode != self.config.alpha_mode {
            self.config.alpha_mode = mode;
            self.surface.configure(device, &self.config);
        }
        mode == wgpu::CompositeAlphaMode::PreMultiplied
    }
    /// Replaces a lost surface (see [`Presented::Lost`]) with a new one for the same window, configured as the old one
    /// was.
    pub fn replace(&mut self, device: &wgpu::Device, surface: wgpu::Surface<'static>) {
        self.surface = surface;
        self.surface.configure(device, &self.config);
    }
    /// Draws a frame and presents it: begins a render pass on the surface's next texture, cleared to `clear`, lets
    /// `draw` draw into it, submits it, calls `before_present` (where a backend tells its windowing system a frame is
    /// coming, such as winit's `pre_present_notify`, or requests a Wayland frame callback), and presents it.
    ///
    /// Neither `draw` nor `before_present` is called unless a texture was available.
    pub fn present(
        &mut self,
        gpu: Gpu,
        clear: Rgba,
        draw: impl FnOnce(&mut wgpu::RenderPass),
        before_present: impl FnOnce(),
    ) -> Presented {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => return Presented::Skipped,
            wgpu::CurrentSurfaceTexture::Suboptimal(_) | wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(gpu.device, &self.config);
                return Presented::Skipped;
            }
            wgpu::CurrentSurfaceTexture::Lost => return Presented::Lost,
            wgpu::CurrentSurfaceTexture::Validation => {
                unreachable!("no error scope is registered, so validation errors panic")
            }
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: clear.r as f64,
                        g: clear.g as f64,
                        b: clear.b as f64,
                        a: clear.a as f64,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        draw(&mut pass);
        drop(pass);
        gpu.queue.submit([encoder.finish()]);
        before_present();
        gpu.queue.present(frame);
        Presented::Yes
    }
}
