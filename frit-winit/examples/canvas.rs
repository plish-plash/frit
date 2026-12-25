//! A canvas: a 3D model the app draws itself with wgpu, to turn, move and zoom, with faces to select.
//!
//! Run it with:
//!
//! ```sh
//! cargo run -p frit-winit --example canvas
//! ```
//!
//! Drag to turn the model, drag with the middle button or Shift to move it, and scroll to zoom. Click a face to select
//! it. The arrow keys turn it, with Shift they move it, and Plus and Minus zoom.
//!
//! It shows how to:
//! - draw in a canvas (`CanvasContent::draw`): create pipelines and buffers the first time and keep them, draw with a
//!   depth buffer and multisampling, which are textures of the content's own that follow the canvas's size, and take
//!   colors that should match the interface from the theme;
//! - keep the camera in the content, so that turning the model doesn't go through the app's state, and handle the
//!   pointer and the keys (`CanvasContent::input`);
//! - tell the app what was clicked, with an event of the content's own, and show the app's state in the canvas;
//! - offer what the pointer does another way too: a command selects the next face, and another resets the view;
//! - draw something that moves by itself only while it is shown (`CanvasContext::request_redraw_after`).

use std::time::{Duration, Instant};

use frit::{
    render::{Gpu, TargetSize, wgpu},
    *,
};
use frit_winit::{WindowOptions, run};

type Vec3 = [f32; 3];

fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn normalize(a: Vec3) -> Vec3 {
    a.map(|x| x / dot(a, a).sqrt())
}

/// The normals of the faces of a dodecahedron.
fn face_normals() -> Vec<Vec3> {
    let golden = (1.0 + 5f32.sqrt()) / 2.0;
    let mut normals = Vec::new();
    for a in [-1.0, 1.0] {
        for b in [-golden, golden] {
            normals.extend([[0.0, a, b], [a, b, 0.0], [b, 0.0, a]].map(normalize));
        }
    }
    normals
}

/// How far the faces are from the center.
const FACE_DISTANCE: f32 = 0.8;

/// The triangles of the model: for each corner, its position, its normal and the number of its face.
fn model_vertices() -> Vec<[f32; 7]> {
    let normals = face_normals();
    let mut vertices = Vec::new();
    for (face, normal) in normals.iter().enumerate() {
        // A corner is where this face meets two neighbors, which are around it in a circle.
        let side = normalize(cross(*normal, [0.31, 0.52, 0.79]));
        let up = cross(*normal, side);
        let mut neighbors: Vec<_> = (normals.iter().copied())
            .filter(|other| (0.1..0.9).contains(&dot(*normal, *other)))
            .collect();
        let angle = |other: &Vec3| dot(*other, up).atan2(dot(*other, side));
        neighbors.sort_by(|a, b| angle(a).total_cmp(&angle(b)));
        let corners: Vec<Vec3> = (0..neighbors.len())
            .map(|index| {
                let (a, b) = (neighbors[index], neighbors[(index + 1) % neighbors.len()]);
                // By symmetry, it is along the sum of the three normals.
                let sum = [0, 1, 2].map(|axis| normal[axis] + a[axis] + b[axis]);
                sum.map(|x| x * FACE_DISTANCE / dot(sum, *normal))
            })
            .collect();
        for index in 1..corners.len() - 1 {
            for [x, y, z] in [corners[0], corners[index], corners[index + 1]] {
                vertices.push([x, y, z, normal[0], normal[1], normal[2], face as f32]);
            }
        }
    }
    vertices
}

/// Where the model is looked at from.
#[derive(Clone, Copy)]
struct Camera {
    /// How far the model is turned, in radians: around the vertical, and then toward the viewer.
    yaw: f32,
    pitch: f32,
    /// Where the model's center is, right and up from the middle of the view.
    pan: [f32; 2],
    distance: f32,
}

impl Camera {
    const START: Camera = Camera {
        yaw: 0.6,
        pitch: 0.4,
        pan: [0.0, 0.0],
        distance: 4.0,
    };
    /// How narrow the view is: the size at a distance of 1 that fills half of its height is 1 over this.
    const FOCAL_LENGTH: f32 = 2.0;
    const NEAR: f32 = 0.1;
    const FAR: f32 = 100.0;

    /// The rows of the rotation.
    fn rotation(&self) -> [Vec3; 3] {
        let ((sy, cy), (sp, cp)) = (self.yaw.sin_cos(), self.pitch.sin_cos());
        [[cy, 0.0, sy], [sp * sy, cp, -sp * cy], [-cp * sy, sp, cp * cy]]
    }
    fn offset(&self) -> Vec3 {
        [self.pan[0], self.pan[1], -self.distance]
    }
    fn turn(&mut self, x: f32, y: f32) {
        self.yaw += x;
        self.pitch = (self.pitch + y).clamp(-1.5, 1.5);
    }
    /// Moves the model by a part of the view's height.
    fn slide(&mut self, x: f32, y: f32) {
        let height = 2.0 * self.distance / Self::FOCAL_LENGTH;
        self.pan[0] += x * height;
        self.pan[1] -= y * height;
    }
    /// Zooms in by `steps`, or out if it is negative.
    fn zoom(&mut self, steps: f32) {
        self.distance = (self.distance * 0.9f32.powf(steps)).clamp(1.5, 40.0);
    }
    /// The face of the model at `pointer`, in a view of `size`.
    fn face_at(&self, pointer: PhysicalPoint, size: PhysicalSize) -> Option<usize> {
        let (width, height) = (size.width as f32, size.height as f32);
        let ray = [
            (2.0 * pointer.x as f32 - width) / height / Self::FOCAL_LENGTH,
            (height - 2.0 * pointer.y as f32) / height / Self::FOCAL_LENGTH,
            -1.0,
        ];
        let rotation = self.rotation();
        // The model is convex: the ray goes in through the last of the faces that it crosses from the front, unless it
        // has gone out through another by then.
        let (mut enter, mut leave) = ((0.0, None), f32::INFINITY);
        for (face, normal) in face_normals().into_iter().enumerate() {
            let normal = rotation.map(|row| dot(row, normal));
            let along = dot(normal, ray);
            let at = (FACE_DISTANCE + dot(normal, self.offset())) / along;
            if along < 0.0 && at > enter.0 {
                enter = (at, Some(face));
            } else if along > 0.0 {
                leave = leave.min(at);
            }
        }
        enter.1.filter(|_| enter.0 < leave)
    }
}

/// What the canvas shows.
struct ModelView {
    camera: Camera,
    selected: Option<usize>,
    /// When the model last turned by itself, while it does.
    spinning: Option<Instant>,
    /// Raised with the face that was clicked, or `None` beside the model.
    clicked: EventFn<Option<usize>, Canvas<ModelView>>,
    drawing: Option<Drawing>,
}

impl ModelView {
    fn new(clicked: impl Fn(EventContext<Canvas<ModelView>>, Option<usize>) + 'static) -> Self {
        ModelView {
            camera: Camera::START,
            selected: None,
            spinning: None,
            clicked: EventFn::new(clicked),
            drawing: None,
        }
    }
}

impl CanvasContent for ModelView {
    fn draw(&mut self, context: &mut CanvasContext) {
        if let Some(last) = &mut self.spinning {
            let now = Instant::now();
            // It goes on from where it was if it has been out of view.
            let seconds = (now - *last).as_secs_f32().min(0.1);
            self.camera.turn(seconds * 0.6, 0.0);
            *last = now;
            context.request_redraw_after(Duration::ZERO);
        }
        let (gpu, size) = (context.gpu(), context.size());
        let drawing = self.drawing.get_or_insert_with(|| Drawing::new(gpu, size));
        if drawing.size != size {
            drawing.size = size;
            (drawing.color, drawing.depth) = Drawing::targets(gpu, size);
        }

        let camera = &self.camera;
        let (near, far) = (Camera::NEAR, Camera::FAR);
        let aspect = size.width as f32 / size.height as f32;
        let highlight = context.color(ColorRole::ACCENT);
        let row = |[x, y, z]: Vec3| [x, y, z, 0.0];
        let [a, b, c] = camera.rotation().map(row);
        let scene: [[f32; 4]; 7] = [
            a,
            b,
            c,
            row(camera.offset()),
            [
                Camera::FOCAL_LENGTH / aspect,
                Camera::FOCAL_LENGTH,
                far / (near - far),
                near * far / (near - far),
            ],
            [highlight.r, highlight.g, highlight.b, 1.0],
            [self.selected.map_or(-1.0, |face| face as f32), 0.0, 0.0, 0.0],
        ];
        gpu.queue.write_buffer(&drawing.scene, 0, &bytes(scene.as_flattened()));

        // The multisampled picture is resolved into the canvas's own texture. What isn't covered stays transparent, so
        // the interface's background shows behind the model.
        let view = context.view();
        let mut pass = context.encoder().begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("model"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &drawing.color,
                depth_slice: None,
                resolve_target: Some(view),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &drawing.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&drawing.pipeline);
        pass.set_bind_group(0, &drawing.bind_group, &[]);
        pass.set_vertex_buffer(0, drawing.vertices.slice(..));
        pass.draw(0..drawing.vertex_count, 0..1);
    }

    fn input(&mut self, input: &CanvasInput, context: &mut InputContext) -> bool {
        let shift = input.modifiers.shift;
        match &input.event {
            CanvasEvent::PointerMove if input.held.is_some() => {
                // By the height of the view, so that it is the same at any scale.
                let moved = input.moved.to_f32() / input.size.height as f32;
                if shift || input.held == Some(PointerButton::Middle) {
                    self.camera.slide(moved.x, moved.y);
                } else {
                    self.camera.turn(moved.x * 4.0, moved.y * 4.0);
                }
                true
            }
            CanvasEvent::PointerUp {
                button: PointerButton::Primary,
                click: true,
            } => {
                let face = self.camera.face_at(input.pointer, input.size);
                context.queue(&self.clicked, face);
                false
            }
            CanvasEvent::Wheel(delta) => {
                let steps = match delta {
                    WheelDelta::Lines(lines) => lines.y,
                    WheelDelta::Pixels(pixels) => pixels.y / 50.0,
                };
                self.camera.zoom(steps);
                true
            }
            CanvasEvent::Key(key) if key.pressed && (key.modifiers == Modifiers::NONE || shift) => {
                let (x, y) = match key.key {
                    Key::ArrowLeft => (-1.0, 0.0),
                    Key::ArrowRight => (1.0, 0.0),
                    Key::ArrowUp => (0.0, -1.0),
                    Key::ArrowDown => (0.0, 1.0),
                    // Plus is Shift and Equal on many keyboards.
                    Key::Equal => {
                        self.camera.zoom(1.0);
                        return true;
                    }
                    Key::Minus => {
                        self.camera.zoom(-1.0);
                        return true;
                    }
                    _ => return false,
                };
                if shift {
                    self.camera.slide(x * 0.05, y * 0.05);
                } else {
                    self.camera.turn(x * 0.15, y * 0.15);
                }
                true
            }
            _ => false,
        }
    }

    fn cursor(&self, _pointer: PhysicalPoint, held: Option<PointerButton>) -> CursorIcon {
        match held {
            Some(_) => CursorIcon::Grabbing,
            None => CursorIcon::Grab,
        }
    }
}

/// The GPU's part of the view.
struct Drawing {
    pipeline: wgpu::RenderPipeline,
    vertices: wgpu::Buffer,
    vertex_count: u32,
    scene: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    /// The size of the textures below.
    size: TargetSize,
    /// The multisampled picture and its depth buffer.
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
}

impl Drawing {
    const SAMPLES: u32 = 4;
    const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

    fn new(gpu: Gpu, size: TargetSize) -> Self {
        let device = gpu.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("model"),
            source: wgpu::ShaderSource::Wgsl(include_str!("canvas.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("model"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 7 * 4,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(Canvas::FORMAT.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: Self::DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: Self::SAMPLES,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        });
        let buffer = |size: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("model"),
                size: size as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let model = model_vertices();
        let data = bytes(model.as_flattened());
        let vertices = buffer(data.len(), wgpu::BufferUsages::VERTEX);
        gpu.queue.write_buffer(&vertices, 0, &data);
        let scene = buffer(7 * 16, wgpu::BufferUsages::UNIFORM);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("model"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: scene.as_entire_binding(),
            }],
        });
        let (color, depth) = Self::targets(gpu, size);
        Drawing {
            pipeline,
            vertices,
            vertex_count: model.len() as u32,
            scene,
            bind_group,
            size,
            color,
            depth,
        }
    }
    /// The multisampled picture and its depth buffer, as large as the canvas.
    fn targets(gpu: Gpu, size: TargetSize) -> (wgpu::TextureView, wgpu::TextureView) {
        let target = |format| {
            gpu.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("model"),
                    size: wgpu::Extent3d {
                        width: size.width,
                        height: size.height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: Self::SAMPLES,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default())
        };
        (target(Canvas::FORMAT), target(Self::DEPTH_FORMAT))
    }
}

/// Numbers as the GPU reads them.
fn bytes(numbers: &[f32]) -> Vec<u8> {
    numbers.iter().flat_map(|number| number.to_ne_bytes()).collect()
}

/// The app's state. The camera isn't part of it: it belongs to the view.
#[derive(Default)]
struct App {
    selected: Option<usize>,
    spinning: bool,
}

fn build_gui(gui: &mut Gui) -> NodeId {
    let view = ModelView::new(|mut context, face| context.app::<App>().selected = face);
    let canvas = Canvas::builder("Dodecahedron", view)
        .interactive()
        .grow()
        .min_size(Size::new(40, 40))
        .build(gui);
    // The canvas shows the app's state, as other widgets do, but only what changed of it, since a change draws it
    // again.
    gui.follow_changes(
        canvas,
        |_, app: &App| (app.selected, app.spinning),
        move |gui, _, (selected, spinning)| {
            canvas.change(gui, |view| {
                view.selected = *selected;
                view.spinning = spinning.then(Instant::now);
            });
        },
    );

    let next_face = Command::builder("Next Face")
        .shortcut(Shortcut::new(Modifiers::NONE, Key::N))
        .build(gui, |mut context| {
            let app = context.app::<App>();
            app.selected = Some(app.selected.map_or(0, |face| (face + 1) % 12));
        });
    let reset_view = Command::builder("Reset View")
        .shortcut(Shortcut::new(Modifiers::NONE, Key::Home))
        .build(gui, move |mut context| {
            canvas.change(context.gui(), |view| view.camera = Camera::START);
        });
    // The secondary button opens a context menu, as everywhere, so it isn't used to move the model.
    gui.set_context_menu(canvas, [next_face, reset_view]);
    let toolbar = ActionBar::builder().command(next_face).command(reset_view).build(gui);

    let spin = Button::checkbox_builder("Spin").build(gui, |mut context, on| context.app::<App>().spinning = on);
    spin.follow(gui, |app: &App| app.spinning);
    let status = Label::builder("").build(gui);
    status.follow(gui, |app: &App| match app.selected {
        Some(face) => format!("Face {} selected", face + 1),
        None => "No face selected".to_string(),
    });
    let below = Gui::row()
        .cross_align(Align::Center)
        .gap(MetricRole::SPACING_UNRELATED)
        .child(spin)
        .child(status)
        .build(gui);

    Gui::column()
        .gap(MetricRole::SPACING_RELATED)
        .child(toolbar)
        .child(canvas)
        .child(below)
        .build(gui)
}

fn main() {
    run(
        WindowOptions::new("Canvas"),
        Themes::built_in(),
        App::default(),
        build_gui,
    );
}
