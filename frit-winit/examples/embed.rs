//! Embedding frit in a host that owns the window, the GPU device and the render loop, as a game engine does.
//!
//! ```sh
//! cargo run -p frit-winit --example embed
//! ```
//!
//! This example doesn't use [`frit_winit::run`]. It is its own host, which draws a scene (a triangle on a colored
//! background) and the GUI over it, following the embedding contract in the `frit` docs:
//!
//! - The host creates the device and the surface, and passes frit a borrowed [`Gpu`] and the surface's format. It picks
//!   a format that isn't sRGB if it can, as many games do; frit's colors come out the same either way.
//! - Each frame, it calls [`Gui::prepare`] before the render pass, draws its scene, then calls [`Gui::render`] in the
//!   same pass, so the GUI is drawn on top.
//! - It passes input to [`Gui::handle_input`] (using `frit_winit`'s winit conversions), runs the GUI's events with its
//!   own state, and uses the input that the GUI returns unhandled: a click outside the panel changes the scene.
//! - It says when it changed its own state ([`Gui::state_changed`]), which the GUI follows, so the panel always shows
//!   it.
//! - It draws only when the GUI or the scene changed, asking [`Gui::needs_redraw`].
//! - It wakes when the GUI's next timer is due ([`Gui::next_timer`]), such as a caret's blink, and runs the timers
//!   ([`Gui::handle_timers`]). A game that draws every frame would run them once per frame instead.

use std::{sync::Arc, time::Instant};

use frit::{
    render::{Gpu, GuiResources, TargetSize, wgpu},
    *,
};
// The winit that frit-winit's conversions take the types of, so a host needs no dependency of its own on it.
use frit_winit::winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::ModifiersState,
    window::{Window, WindowId},
};
use frit_winit::{input_events, winit_cursor};

/// The host's own state, which the GUI's event handlers change through [`EventContext::app`].
struct Scene {
    /// Which of [`Scene::COLORS`] the background is.
    color: usize,
    /// The triangle's size, from 0 to 1.
    size: f32,
    /// Clicks that missed the GUI.
    clicks: u32,
    changed: bool,
}

impl Scene {
    /// Background colors, in the surface's encoding.
    const COLORS: [wgpu::Color; 3] = [
        wgpu::Color {
            r: 0.1,
            g: 0.2,
            b: 0.3,
            a: 1.0,
        },
        wgpu::Color {
            r: 0.3,
            g: 0.1,
            b: 0.2,
            a: 1.0,
        },
        wgpu::Color {
            r: 0.1,
            g: 0.3,
            b: 0.15,
            a: 1.0,
        },
    ];
}

/// The triangle's shader. Its uniform is the size, in the first component.
const SCENE_SHADER: &str = r"
@group(0) @binding(0) var<uniform> size: vec4f;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corners = array(vec2f(0.0, 0.8), vec2f(-0.7, -0.6), vec2f(0.7, -0.6));
    return vec4f(corners[index] * (0.2 + 0.8 * size.x), 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4f {
    return vec4f(0.9, 0.7, 0.2, 1.0);
}
";

/// The GUI: a panel at the top left with a label, a slider and a button. The label and the slider follow the scene.
fn build_gui(gui: &mut Gui) {
    let status = Label::builder("").build(gui);
    status.follow(gui, |scene: &Scene| match scene.clicks {
        0 => "Click outside this panel to change the color.".to_string(),
        clicks => format!("Clicks outside the panel: {clicks}"),
    });
    let size = Slider::builder("Triangle size", 0.0..=1.0)
        // In the theme's grid units: 60 units are 240 pixels in the built-in themes.
        .min_width(60)
        .build(gui, |mut context, value| {
            let scene = context.app::<Scene>();
            scene.size = value as f32;
            scene.changed = true;
        });
    size.follow(gui, |scene: &Scene| scene.size);
    let reset = Button::builder("Reset").build(gui, |mut context| {
        let scene = context.app::<Scene>();
        scene.color = 0;
        scene.size = 0.5;
        scene.changed = true;
    });
    // A panel, like any container with a surface, consumes clicks, so they don't reach the scene.
    let panel = Gui::column()
        .gap(MetricRole::SPACING_RELATED)
        .surface(SurfaceRole::PANEL)
        .child(status)
        .child(size)
        .child(reset)
        .build(gui);
    // The root has no background, so clicks outside the panel go through the GUI to the host. The GUI's edges pad the
    // panel, which keeps its whole frame, since it doesn't stretch to them.
    let root = Gui::row()
        .main_align(Align::Start)
        .cross_align(Align::Start)
        .child(panel)
        .build(gui);
    gui.set_root(root);
}

/// Everything the host owns once the window exists.
struct Host {
    gui: Gui,
    resources: GuiResources,
    scene: Scene,
    scene_pipeline: wgpu::RenderPipeline,
    scene_uniform: wgpu::Buffer,
    scene_bind_group: wgpu::BindGroup,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    surface: wgpu::Surface<'static>,
    window: Arc<Window>,
    modifiers: ModifiersState,
}

impl Host {
    fn new(event_loop: &ActiveEventLoop) -> Self {
        let window = Arc::new(
            event_loop
                .create_window(Window::default_attributes().with_title("Embedding frit"))
                .unwrap(),
        );
        // The host's own GPU setup, as a game engine has.
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(
            event_loop.owned_display_handle(),
        )));
        let surface = instance.create_surface(window.clone()).unwrap();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .expect("no suitable GPU adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("can't create a GPU device");
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .unwrap();
        // Prefer a format that isn't sRGB, as many games do.
        let capabilities = surface.get_capabilities(&adapter);
        if let Some(format) = capabilities
            .formats
            .iter()
            .copied()
            .find(|format| !format.has_srgb_suffix())
        {
            config.format = format;
        }
        surface.configure(&device, &config);
        println!("Rendering to {:?}", config.format);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene"),
            source: wgpu::ShaderSource::Wgsl(SCENE_SHADER.into()),
        });
        let scene_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene uniform"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let scene_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: scene_uniform.as_entire_binding(),
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let scene_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("scene"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(config.format.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        // Frit borrows the host's device, and renders into the surface's format.
        let gpu = Gpu::new(&device, &queue);
        let mut resources = GuiResources::new(gpu, config.format);
        resources.resize(TargetSize::new(config.width, config.height));
        let mut gui = Gui::new(std::rc::Rc::new(Theme::dark()));
        gui.set_scale_factor(window.scale_factor() as f32);
        gui.set_root_area(PhysicalRect::new(
            PhysicalPoint::origin(),
            PhysicalSize::new(config.width as i32, config.height as i32),
        ));
        build_gui(&mut gui);
        let mut host = Host {
            gui,
            resources,
            scene: Scene {
                color: 0,
                size: 0.5,
                clicks: 0,
                changed: true,
            },
            scene_pipeline,
            scene_uniform,
            scene_bind_group,
            device,
            queue,
            config,
            surface,
            window,
            modifiers: ModifiersState::empty(),
        };
        host.update();
        host
    }
    fn resize(&mut self, width: u32, height: u32) {
        self.config.width = width.max(1);
        self.config.height = height.max(1);
        self.surface.configure(&self.device, &self.config);
        self.resources
            .resize(TargetSize::new(self.config.width, self.config.height));
        self.gui.set_root_area(PhysicalRect::new(
            PhysicalPoint::origin(),
            PhysicalSize::new(self.config.width as i32, self.config.height as i32),
        ));
    }
    fn render(&mut self) {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            _ => {
                // Try again with a fresh configuration.
                self.surface.configure(&self.device, &self.config);
                self.window.request_redraw();
                return;
            }
        };
        let view = frame.texture.create_view(&Default::default());
        let gpu = Gpu::new(&self.device, &self.queue);
        // Outside the render pass: lay out the GUI and upload what it draws.
        self.gui.prepare(gpu, &mut self.resources);
        // The uniform is the size, padded to 16 bytes.
        let mut uniform = [0u8; 16];
        uniform[..4].copy_from_slice(&self.scene.size.to_le_bytes());
        self.queue.write_buffer(&self.scene_uniform, 0, &uniform);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(Scene::COLORS[self.scene.color]),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        // The scene first, then the GUI over it, in the same pass.
        pass.set_pipeline(&self.scene_pipeline);
        pass.set_bind_group(0, &self.scene_bind_group, &[]);
        pass.draw(0..3, 0..1);
        self.gui.render(&self.resources, &mut pass);
        drop(pass);
        self.queue.submit([encoder.finish()]);
        self.window.pre_present_notify();
        self.queue.present(frame);
    }
    fn input(&mut self, event: &WindowEvent) {
        for input in input_events(event, self.modifiers) {
            let (executor, unhandled) = self.gui.handle_input(input);
            // The GUI's handlers run with the host's own state.
            executor.execute(&mut self.gui, &mut self.scene);
            // Input the GUI didn't use is the host's: a click outside the panel changes the scene.
            if let Some(InputEvent::MouseButton(button)) = unhandled
                && MouseButtonEvent::button(&button) == PointerButton::Primary
                && button.is_pressed()
            {
                self.scene.color = (self.scene.color + 1) % Scene::COLORS.len();
                self.scene.clicks += 1;
                self.scene.changed = true;
                self.gui.state_changed();
            }
        }
        self.update();
        self.window.set_cursor(winit_cursor(self.gui.cursor()));
    }
    /// Has the GUI show the scene if that changed outside its handlers, and asks for a frame if one is needed.
    fn update(&mut self) {
        if self.gui.has_queued_events() {
            EventExecutor::new().execute(&mut self.gui, &mut self.scene);
        }
        if self.gui.needs_redraw() || std::mem::take(&mut self.scene.changed) {
            self.window.request_redraw();
        }
    }
}

#[derive(Default)]
struct App(Option<Host>);

impl ApplicationHandler for App {
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(host) = self.0.as_mut() else {
            return;
        };
        let now = Instant::now();
        if host.gui.next_timer().is_some_and(|at| at <= now) {
            host.gui.handle_timers(now).execute(&mut host.gui, &mut host.scene);
            host.update();
        }
        event_loop.set_control_flow(host.gui.next_timer().map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.0.is_none() {
            self.0 = Some(Host::new(event_loop));
        }
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(host) = self.0.as_mut() else {
            return;
        };
        match &event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                host.resize(size.width, size.height);
                host.window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                host.gui.set_scale_factor(*scale_factor as f32);
                host.window.request_redraw();
            }
            WindowEvent::RedrawRequested => host.render(),
            // The caret and the focus indicator show only while the window has the keyboard.
            WindowEvent::Focused(focused) => {
                host.gui.set_window_active(*focused);
                host.window.request_redraw();
            }
            // Kept for the key events that follow, and passed on to the GUI for the pointer events.
            WindowEvent::ModifiersChanged(modifiers) => {
                host.modifiers = modifiers.state();
                host.input(&event);
            }
            _ => host.input(&event),
        }
    }
}

fn main() {
    let event_loop = EventLoop::new().unwrap();
    event_loop.run_app(&mut App::default()).unwrap();
}
