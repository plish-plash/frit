use std::{borrow::Cow, collections::HashMap, num::NonZeroU64, ops::Range, rc::Rc, sync::OnceLock};

use bytemuck::{Pod, Zeroable};
/// The geometry library that frit's sizes, positions and rectangles are types of (such as [`PhysicalRect`], and
/// [`Quad::rect`]).
pub use euclid;
use euclid::{Box2D, point2, size2};
use frit_asset::{Bitmap, Image};
use frit_layout::{PhysicalPoint, PhysicalRect, PhysicalVector, ScaleFactor};
use frit_theme::{PartColors, TextBrush};
pub use frit_wgpu::{Gpu, TargetSize, Texture, TextureConfig, TextureRect, TextureSize, Uv, UvRect, wgpu};
use frit_wgpu::{MipmapPipeline, ResizableBuffer, draw::DrawQuad};
use parley::Layout;

pub use crate::text_atlas::{TextAtlas, TextQuad};
use crate::{
    ColorRole, Physical, Rgba, TextLayout, Theme, ToPhysical,
    glyph::GlyphImage,
    glyph_atlas::{AtlasKey, GlyphAtlas, WhenFull},
    icon_provider::IconLookup,
    tiles::Tile,
};

/// A rectangle drawn by the GUI pipeline: a region of a texture, multiplied by a color.
///
/// Use [`GuiRenderer::UV_WHITE`] as the texture coordinates for a solid color.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct Quad {
    /// The rectangle to fill, in layout coordinates.
    pub rect: Box2D<i32, Physical>,
    /// The region of the texture to draw, or [`GuiRenderer::UV_WHITE`] for none.
    pub uv: UvRect,
    /// The color the texture is multiplied by (or the solid color).
    pub color: Rgba,
}

impl Quad {
    /// The same quad moved by `offset`.
    pub fn offset(mut self, offset: PhysicalVector) -> Self {
        self.rect = self.rect.translate(offset);
        self
    }
}

/// A rectangle drawn from a template image in the theme's atlas: each part of the template painted in its color (see
/// [`PartColors`]).
#[derive(Clone, Copy)]
pub struct TemplateQuad {
    /// The rectangle to fill, in layout coordinates.
    pub rect: Box2D<i32, Physical>,
    /// The region of the theme's atlas to draw.
    pub uv: UvRect,
    /// The color of each part.
    pub colors: PartColors,
}

/// A quad as the GPU sees it: either a texture multiplied by a color (or a solid color), or a template whose channels
/// are painted in four colors.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct QuadInstance {
    rect: Box2D<i32, Physical>,
    uv: UvRect,
    /// The color the texture is multiplied by, or for a template, the color of each channel.
    colors: [Rgba; 4],
    /// A [`QuadKind`], as a number.
    kind: u32,
}

/// What the texture of a quad holds. The shader has the same numbers.
#[derive(Clone, Copy)]
enum QuadKind {
    /// Colors with straight alpha, or nothing if the quad is a solid color.
    Color = 0,
    /// The coverage of a template's parts.
    Template = 1,
    /// Colors premultiplied by their alpha.
    Premultiplied = 2,
    /// Colors with straight alpha, whose texels are drawn as squares.
    Sharp = 3,
    /// Nothing: the quad is a checkerboard of its first two colors, with the texture coordinates counting its squares.
    Checkerboard = 4,
}

/// How [`GuiRenderer::draw_zoomed_image`] draws a bitmap larger than it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Enlarged {
    /// Smoothly, as pictures are.
    #[default]
    Smooth,
    /// With each pixel as a square, to see exactly what is there. For images drawn at least twice as large as they are:
    /// below that, the squares are visibly uneven.
    Sharp,
}

impl From<Quad> for QuadInstance {
    fn from(quad: Quad) -> Self {
        QuadInstance {
            rect: quad.rect,
            uv: quad.uv,
            colors: [quad.color, Rgba::NONE, Rgba::NONE, Rgba::NONE],
            kind: QuadKind::Color as u32,
        }
    }
}
impl From<TemplateQuad> for QuadInstance {
    fn from(quad: TemplateQuad) -> Self {
        let colors = quad.colors;
        QuadInstance {
            rect: quad.rect,
            uv: quad.uv,
            colors: [colors.fill, colors.border, colors.highlight, colors.shadow],
            kind: QuadKind::Template as u32,
        }
    }
}

/// Whether `format` stores colors as they are written, gamma-encoded, so frit encodes its linear colors as sRGB
/// itself: the integer formats that aren't sRGB. On sRGB formats the GPU encodes on write (and decodes to blend, so
/// blending is linear), and float formats are linear. On a target that stores gamma, blending happens in gamma space,
/// as it does for most game UIs.
fn stores_gamma(format: wgpu::TextureFormat) -> bool {
    use wgpu::TextureFormat::*;
    !format.has_srgb_suffix()
        && !matches!(
            format,
            R16Float | Rg16Float | Rgba16Float | R32Float | Rg32Float | Rgba32Float | Rg11b10Ufloat
        )
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Pod, Zeroable)]
struct Params {
    screen_resolution: TargetSize,
    /// Non-zero when the target stores gamma-encoded values (see `stores_gamma`), so the shader encodes its linear
    /// output as sRGB itself.
    encode_srgb: u32,
    _pad: u32,
}

struct QuadPipeline {
    pipeline: wgpu::RenderPipeline,
    /// The layout of each frame's [`Params`], which hold the size of the target the frame is drawn into.
    uniforms_layout: wgpu::BindGroupLayout,
    /// Whether the target stores gamma-encoded values (see `stores_gamma`).
    encode_srgb: bool,
}

impl QuadPipeline {
    fn new(gpu: Gpu, texture_config: &TextureConfig, format: wgpu::TextureFormat) -> Self {
        use wgpu::*;
        let device = gpu.device;

        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("frit shader"),
            source: ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let vertex_buffer_layout = VertexBufferLayout {
            array_stride: std::mem::size_of::<QuadInstance>() as u64,
            step_mode: VertexStepMode::Instance,
            attributes: &vertex_attr_array![
                0 => Sint32x4,
                1 => Float32x4,
                2 => Float32x4,
                3 => Float32x4,
                4 => Float32x4,
                5 => Float32x4,
                6 => Uint32,
            ],
        };
        let uniforms_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("frit uniforms bind group layout"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX | ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(std::mem::size_of::<Params>() as u64),
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&uniforms_layout), Some(texture_config.bind_group_layout())],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("frit pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(vertex_buffer_layout)],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(BlendState::ALPHA_BLENDING),
                    write_mask: ColorWrites::default(),
                })],
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        QuadPipeline {
            pipeline,
            uniforms_layout,
            encode_srgb: stores_gamma(format),
        }
    }
    fn bind(&self, pass: &mut wgpu::RenderPass, params: &wgpu::BindGroup, buffer: &wgpu::Buffer) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, params, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
    }
}

/// The GPU resources the GUI renders with, for one render target format: the quad pipeline, the texture
/// configuration and the glyph atlas, which holds the icons too.
///
/// Create one with the format of the target you render the GUI into, and call [`resize`](Self::resize) whenever the
/// target's size changes, including once before the first frame. The same resources draw the popups that have surfaces
/// of their own, at their own sizes.
///
/// Any color format works, and colors come out the same. On an sRGB format, which desktop apps use, blending is
/// linear. On a format that isn't sRGB, which games often use, frit encodes its colors as sRGB itself, and blending
/// happens in gamma space, as for the host's own drawing. Float (HDR) formats are taken to be linear.
pub struct GuiResources {
    format: wgpu::TextureFormat,
    size: TargetSize,
    texture_config: TextureConfig,
    quad_pipeline: QuadPipeline,
    glyph_atlas: GlyphAtlas,
    /// Fills the smaller copies that bitmaps are drawn from when they are scaled down. Created for the first bitmap.
    mipmaps: OnceLock<MipmapPipeline>,
    /// The longest side of an image's textures (see [`MAX_TEXTURE_SIZE`]).
    max_texture_size: u32,
    /// The textures of images too large for the glyph atlas, by image id and size (0 by 0 for a bitmap, which is
    /// uploaded at its own size).
    images: HashMap<(u64, u32, u32), ImageTexture>,
    /// The frame being drawn, counted by [`begin_frame`](Self::begin_frame).
    frame: u64,
}

/// The longest side of the textures images are drawn from, if the device allows it. Larger ones than this would be
/// possible on most devices, but they take hundreds of megabytes each, and the parts of an image out of view needn't be
/// uploaded.
const MAX_TEXTURE_SIZE: u32 = 8192;

/// The textures of an image drawn by [`GuiRenderer::draw_image`], and the frame it was last drawn in.
struct ImageTexture {
    /// The texture of each tile, row by row, once it has been in view. Images that fit in a texture have one tile.
    tiles: Vec<Option<Texture>>,
    used: u64,
}

impl GuiResources {
    /// Creates the resources for a render target of `format`.
    pub fn new(gpu: Gpu, format: wgpu::TextureFormat) -> Self {
        let texture_config = TextureConfig::new(gpu, wgpu::FilterMode::Linear);
        let quad_pipeline = QuadPipeline::new(gpu, &texture_config, format);
        let glyph_atlas = GlyphAtlas::new(gpu, &texture_config, WhenFull::StartOver);
        GuiResources {
            format,
            size: TargetSize::zero(),
            texture_config,
            quad_pipeline,
            glyph_atlas,
            mipmaps: OnceLock::new(),
            max_texture_size: gpu.device.limits().max_texture_dimension_2d.min(MAX_TEXTURE_SIZE),
            images: HashMap::new(),
            frame: 0,
        }
    }
    /// The render target size last given to [`resize`](Self::resize).
    pub fn size(&self) -> TargetSize {
        self.size
    }
    /// The render target format the resources were created for.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }
    /// The texture configuration that textures drawn with [`GuiRenderer::draw_quad`] must be created with.
    pub fn texture_config(&self) -> &TextureConfig {
        &self.texture_config
    }
    /// Uploads `bitmap` to a new texture that can be drawn with [`GuiRenderer::draw_quad`], smoothly also when it is
    /// drawn smaller than it is. A bitmap larger than a texture can be on the device, or than 8192 pixels on a side, is
    /// scaled down to that ([`GuiRenderer::draw_image`] draws one in full detail).
    pub fn upload_bitmap(&self, gpu: Gpu, bitmap: &Bitmap) -> Texture {
        let size = self.limit_size(bitmap.size().width, bitmap.size().height);
        let bitmap = if bitmap.size().to_tuple() == size {
            Cow::Borrowed(bitmap)
        } else {
            Cow::Owned(bitmap.reduced(size.0, size.1))
        };
        let size = bitmap.size();
        self.upload_part(gpu, &bitmap, 0..size.width, 0..size.height)
    }
    /// Uploads the pixels of `bitmap` in `columns` and `rows`, which must fit in a texture.
    fn upload_part(&self, gpu: Gpu, bitmap: &Bitmap, columns: Range<u32>, rows: Range<u32>) -> Texture {
        let mipmaps = (self.mipmaps).get_or_init(|| MipmapPipeline::new(gpu, wgpu::TextureFormat::Rgba8UnormSrgb));
        let stride = bitmap.size().width * 4;
        Texture::new_with_mipmaps(
            gpu,
            &self.texture_config,
            mipmaps,
            TextureSize::new(columns.end - columns.start, rows.end - rows.start),
            bitmap.data(),
            rows.start as u64 * stride as u64 + columns.start as u64 * 4,
            stride,
        )
    }
    /// `width` by `height`, scaled down to fit in a texture if it doesn't.
    fn limit_size(&self, width: u32, height: u32) -> (u32, u32) {
        let (longest, max) = (width.max(height) as u64, self.max_texture_size as u64);
        if longest <= max {
            return (width, height);
        }
        let limit = |side: u32| ((side as u64 * max / longest) as u32).max(1);
        (limit(width), limit(height))
    }
    /// Uploads a theme's atlas. Its channels are coverage, not colors, so they are stored as they are, without sRGB
    /// decoding.
    pub(crate) fn upload_atlas(&self, gpu: Gpu, image: &Bitmap) -> Texture {
        Texture::new_with_data(
            gpu,
            &self.texture_config,
            image.size().cast_unit(),
            wgpu::TextureFormat::Rgba8Unorm,
            image.data(),
        )
    }
    /// Updates the resources for a new render target size, in physical pixels.
    pub fn resize(&mut self, size: TargetSize) {
        self.size = size;
    }
    /// Starts a frame of the glyph atlas: glyphs drawn before this can be evicted. Drops the textures of the images
    /// that weren't drawn in the frame before. Called once for every surface the GUI draws, before any of them.
    pub(crate) fn begin_frame(&mut self) {
        self.glyph_atlas.begin_frame();
        let previous = self.frame;
        self.images.retain(|_, image| image.used == previous);
        self.frame += 1;
    }
}

/// A step of drawing a prepared frame.
enum Command {
    /// Clip what follows to this rectangle, in render target pixels.
    Scissor(Box2D<u32, Physical>),
    /// Draw a run of quads that sample the same texture.
    Quads {
        texture: wgpu::BindGroup,
        range: Range<u32>,
    },
}

/// The uniforms a frame is drawn with, created with the layout of the resources that drew it.
struct FrameParams {
    layout: wgpu::BindGroupLayout,
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    value: Params,
}

/// What [`Gui::prepare`](crate::Gui::prepare) records and [`Gui::render`](crate::Gui::render) draws, for one surface:
/// the quads in one buffer, the commands that draw them in order, and the size of the target they are drawn into.
pub(crate) struct Frame {
    quads: Vec<QuadInstance>,
    buffer: ResizableBuffer<QuadInstance>,
    commands: Vec<Command>,
    size: TargetSize,
    params: Option<FrameParams>,
    /// The parts of the target that take pointer input (see [`Gui::input_region`](crate::Gui::input_region)).
    input_region: Vec<PhysicalRect>,
}

impl Frame {
    pub fn new(gpu: Gpu) -> Self {
        Frame {
            quads: Vec::new(),
            buffer: ResizableBuffer::new(gpu),
            commands: Vec::new(),
            size: TargetSize::zero(),
            params: None,
            input_region: Vec::new(),
        }
    }
    /// The parts of the target that take pointer input, as rectangles that may overlap.
    pub fn input_region(&self) -> &[PhysicalRect] {
        &self.input_region
    }
    /// Starts recording a frame for a target of `size`.
    pub(crate) fn begin(&mut self, size: TargetSize) {
        self.quads.clear();
        self.commands.clear();
        self.input_region.clear();
        self.size = size;
    }
    /// Records a quad, in render target coordinates, that samples `texture`.
    fn push_quad(&mut self, texture: &wgpu::BindGroup, quad: QuadInstance) {
        let index = self.quads.len() as u32;
        self.quads.push(quad);
        if let Some(Command::Quads { texture: last, range }) = self.commands.last_mut()
            && last == texture
            && range.end == index
        {
            range.end += 1;
            return;
        }
        self.commands.push(Command::Quads {
            texture: texture.clone(),
            range: index..index + 1,
        });
    }
    /// Uploads the quads and the target's size. Called at the end of preparing.
    pub fn upload(&mut self, gpu: Gpu, resources: &GuiResources) {
        self.buffer.set_data(gpu, &self.quads);
        let pipeline = &resources.quad_pipeline;
        let value = Params {
            screen_resolution: self.size,
            encode_srgb: pipeline.encode_srgb as u32,
            _pad: 0,
        };
        match &mut self.params {
            Some(params) if params.layout == pipeline.uniforms_layout => {
                if params.value != value {
                    params.value = value;
                    gpu.queue.write_buffer(&params.buffer, 0, bytemuck::bytes_of(&value));
                }
            }
            params => {
                let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("frit uniforms"),
                    size: std::mem::size_of::<Params>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                gpu.queue.write_buffer(&buffer, 0, bytemuck::bytes_of(&value));
                let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("frit uniforms bind group"),
                    layout: &pipeline.uniforms_layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    }],
                });
                *params = Some(FrameParams {
                    layout: pipeline.uniforms_layout.clone(),
                    buffer,
                    bind_group,
                    value,
                });
            }
        }
    }
    /// Draws the frame into `pass`, and leaves the scissor rectangle covering the whole target.
    pub fn render(&self, resources: &GuiResources, pass: &mut wgpu::RenderPass) {
        let size = self.size;
        if let Some(params) = &self.params
            && !self.quads.is_empty()
        {
            resources
                .quad_pipeline
                .bind(pass, &params.bind_group, self.buffer.buffer());
            pass.set_scissor_rect(0, 0, size.width, size.height);
            for command in &self.commands {
                match command {
                    Command::Scissor(rect) => {
                        pass.set_scissor_rect(rect.min.x, rect.min.y, rect.width(), rect.height())
                    }
                    Command::Quads { texture, range } => {
                        pass.set_bind_group(1, texture, &[]);
                        pass.draw(0..4, range.clone());
                    }
                }
            }
        }
        pass.set_scissor_rect(0, 0, size.width, size.height);
    }
}

/// The clip region and offset that apply to a node: the combination of every scroll area it is inside.
///
/// `offset` is added to layout coordinates to get the position on the render target. `clip` is in render target
/// coordinates; `None` means nothing clips.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ScrollRegion {
    pub clip: Option<PhysicalRect>,
    pub offset: PhysicalVector,
}

impl ScrollRegion {
    /// The scroll region inside a scroll area whose content box is `content_rect` (in layout coordinates, seen through
    /// `self`) and which offsets its children by `offset`. The clips intersect and the offsets add up.
    pub fn enter(self, content_rect: PhysicalRect, offset: PhysicalVector) -> ScrollRegion {
        let clip = content_rect.translate(self.offset);
        let clip = match self.clip {
            Some(parent) => parent.intersection(&clip).unwrap_or_default(),
            None => clip,
        };
        ScrollRegion {
            clip: Some(clip),
            offset: self.offset + offset,
        }
    }
    /// Whether `point`, in render target coordinates, is visible: inside the clip, if there is one.
    pub fn contains(&self, point: PhysicalPoint) -> bool {
        self.clip.is_none_or(|clip| clip.contains(point))
    }
}

/// What [`Widget::draw`](crate::Widget::draw) draws with. [`Gui::prepare`](crate::Gui::prepare) creates one.
///
/// Drawing records quads in order, text included (its glyphs are quads from a glyph atlas), to be drawn by
/// [`Gui::render`](crate::Gui::render) inside the host's render pass. Everything drawn is offset and clipped by the
/// innermost scroll area.
pub struct GuiRenderer<'a> {
    pub(crate) theme: Rc<Theme>,
    /// The color of text and icons, which widgets set for what they draw on (see [`DrawContext`](crate::DrawContext)).
    pub(crate) foreground: Rgba,
    /// Whether the node being drawn is disabled, itself or by an ancestor. Visuals are then drawn in their disabled
    /// state.
    pub(crate) disabled: bool,
    /// Whether what is drawn is on a highlight, such as a hovered menu item, where dimmed text is drawn in the
    /// foreground (see [`DrawContext::set_highlighted`](crate::DrawContext::set_highlighted)).
    pub(crate) highlighted: bool,
    pub(crate) theme_texture: wgpu::BindGroup,
    pub(crate) gpu: Gpu<'a>,
    pub(crate) resources: &'a mut GuiResources,
    pub(crate) frame: &'a mut Frame,
    pub(crate) scroll: Vec<ScrollRegion>,
    /// The rectangle that the nearest node around the one being drawn added to the frame's input region, in render
    /// target coordinates: what is inside it needn't be added again.
    pub(crate) input_cover: PhysicalRect,
    pub(crate) scale: ScaleFactor,
    /// The timers widgets asked for while they were drawn: when each widget's [`timer`](crate::Widget::timer) is due.
    pub(crate) timers: Vec<(crate::NodeId, web_time::Instant)>,
    /// Where icons are found: the GUI's icon provider, then the theme.
    pub(crate) icons: &'a mut IconLookup,
    /// The widgets that get the focus back when the modal popups that are open close.
    pub(crate) returns_focus: Vec<crate::NodeId>,
}

impl<'a> GuiRenderer<'a> {
    /// The longest side, in physical pixels, of the images [`draw_image`](Self::draw_image) keeps in the glyph atlas.
    pub const ATLAS_IMAGE_SIZE: u32 = 256;
    /// Texture coordinates that tell the shader to skip the texture and draw a solid color.
    pub const UV_WHITE: UvRect = UvRect::new(point2(-2.0, 0.0), point2(-2.0, 0.0));

    pub(crate) fn new(
        theme: Rc<Theme>,
        theme_texture: wgpu::BindGroup,
        gpu: Gpu<'a>,
        resources: &'a mut GuiResources,
        frame: &'a mut Frame,
        icons: &'a mut IconLookup,
        scale: ScaleFactor,
    ) -> Self {
        let foreground = crate::theme::role_color(&theme, ColorRole::FOREGROUND);
        GuiRenderer {
            theme,
            foreground,
            disabled: false,
            highlighted: false,
            theme_texture,
            gpu,
            resources,
            frame,
            scroll: Vec::new(),
            input_cover: PhysicalRect::zero(),
            scale,
            timers: Vec::new(),
            icons,
            returns_focus: Vec::new(),
        }
    }
    /// The scale factor the GUI is drawn at. Themes and widgets convert their logical sizes with it.
    pub fn scale(&self) -> ScaleFactor {
        self.scale
    }
    /// Whether any of `rect`, in layout coordinates, is in view in the scroll areas around it. A widget can skip costly
    /// work for what isn't; quads that aren't in view needn't be left out.
    pub fn shows(&self, rect: PhysicalRect) -> bool {
        let region = self.region();
        (region.clip).is_none_or(|clip| clip.intersects(&rect.translate(region.offset)))
    }
    /// The theme, for drawing with.
    pub fn theme(&self) -> &Rc<Theme> {
        &self.theme
    }
    /// The color of text and icons where the renderer is drawing: the theme's foreground, unless a widget around it set
    /// another (see [`DrawContext::set_foreground`](crate::DrawContext::set_foreground)).
    pub fn foreground(&self) -> Rgba {
        self.foreground
    }
    /// The color to draw text of the color role `role` in here: the theme's color, faded inside a disabled control as
    /// the foreground is. On a highlight, [`ColorRole::FOREGROUND_DIM`] and [`ColorRole::LINK`] are the foreground
    /// instead, since they may not be readable there, and [`ColorRole::CODE_BACKGROUND`] is transparent.
    ///
    /// # Panics
    ///
    /// Panics if `role` isn't declared, as for [`color`](Self::color).
    pub fn text_color(&self, role: ColorRole) -> Rgba {
        self.text_colors().color(role)
    }
    fn text_colors(&self) -> TextColors {
        TextColors {
            theme: self.theme.clone(),
            foreground: self.foreground,
            disabled: self.disabled,
            highlighted: self.highlighted,
        }
    }
    /// Draws a solid color: `quad.uv` should be [`UV_WHITE`](Self::UV_WHITE). The theme's atlas holds templates, which
    /// are drawn with [`draw_template`](Self::draw_template).
    pub fn draw_theme_quad(&mut self, quad: Quad) {
        let texture = self.theme_texture.clone();
        self.push_quad(texture, quad.into());
    }
    /// Draws a template image from the theme's atlas, painting each of its parts in its color.
    pub fn draw_template(&mut self, quad: TemplateQuad) {
        let texture = self.theme_texture.clone();
        self.push_quad(texture, quad.into());
    }
    /// Uploads `bitmap` to a texture for [`draw_quad`](Self::draw_quad), for a widget that draws a texture of its own.
    /// Keep the texture and draw it in later frames, along with the [`target_format`](Self::target_format) it was
    /// uploaded for: a host that renders to targets of another format draws with other resources, which need their own
    /// texture. A bitmap too large for a texture is scaled down (see [`GuiResources::upload_bitmap`]). To draw an
    /// [`Image`], [`draw_image`](Self::draw_image) does this itself.
    pub fn upload_bitmap(&mut self, bitmap: &Bitmap) -> Texture {
        self.resources.upload_bitmap(self.gpu, bitmap)
    }
    /// The format of the render target the frame is drawn to, which [`upload_bitmap`](Self::upload_bitmap)'s textures
    /// are for.
    pub fn target_format(&self) -> wgpu::TextureFormat {
        self.resources.format()
    }
    /// Draws a quad from another texture, such as an image that is content. The texture must have been created with
    /// [`GuiResources::texture_config`], for example by [`GuiResources::upload_bitmap`].
    pub fn draw_quad(&mut self, texture: &Texture, quad: Quad) {
        self.push_quad(texture.bind_group().clone(), quad.into());
    }
    /// Draws a quad as [`draw_quad`](Self::draw_quad) does, from a texture whose colors are premultiplied by their
    /// alpha: what blending over a transparent background leaves in one that was drawn into.
    pub fn draw_premultiplied_quad(&mut self, texture: &Texture, quad: Quad) {
        let quad = QuadInstance {
            kind: QuadKind::Premultiplied as u32,
            ..quad.into()
        };
        self.push_quad(texture.bind_group().clone(), quad);
    }
    /// Fills `rect` with the theme's checkerboard for behind an image with transparent parts: squares of
    /// [`ColorRole::IMAGE_BACKGROUND`] and [`ColorRole::IMAGE_CHECK`], starting from the top left corner.
    pub fn draw_checkerboard(&mut self, rect: PhysicalRect) {
        /// The size of a square, in logical pixels.
        const SQUARE: i32 = 8;
        let square = SQUARE.to_physical(self.scale).max(1) as f32;
        let colors = [
            self.color(ColorRole::IMAGE_BACKGROUND),
            self.color(ColorRole::IMAGE_CHECK),
            Rgba::NONE,
            Rgba::NONE,
        ];
        let quad = QuadInstance {
            rect: rect.to_box2d(),
            uv: UvRect::new(
                point2(0.0, 0.0),
                point2(rect.width() as f32 / square, rect.height() as f32 / square),
            ),
            colors,
            kind: QuadKind::Checkerboard as u32,
        };
        self.push_quad(self.theme_texture.clone(), quad);
    }
    /// The device and queue the frame is drawn with, for a widget that draws into a texture of its own, as a
    /// [`Canvas`](crate::Canvas) does. Submit the work that draws it before [`Widget::draw`](crate::Widget::draw)
    /// returns, and show it with [`wrap_texture`](Self::wrap_texture).
    pub fn gpu(&self) -> Gpu<'a> {
        self.gpu
    }
    /// Makes a texture that the widget created itself one it can draw quads from, with
    /// [`draw_quad`](Self::draw_quad) or [`draw_premultiplied_quad`](Self::draw_premultiplied_quad). See
    /// [`Texture::from_wgpu`] for what it must be, and [`upload_bitmap`](Self::upload_bitmap) for how long to keep it.
    pub fn wrap_texture(&self, texture: wgpu::Texture) -> Texture {
        Texture::from_wgpu(self.gpu, &self.resources.texture_config, texture)
    }
    fn push_quad(&mut self, texture: wgpu::BindGroup, mut quad: QuadInstance) {
        quad.rect = quad.rect.translate(self.scroll_offset());
        self.frame.push_quad(&texture, quad);
    }
    /// Draws `text` with the top left corner of its layout at `origin`, in `color`, except for spans with a color of
    /// their own. Lay the text out first ([`TextLayout::layout`]).
    pub fn draw_text(&mut self, text: &TextLayout, origin: PhysicalPoint, color: Rgba) {
        self.draw_layout(text.parley(), text.text(), (origin.x as f32, origin.y as f32), color);
    }
    /// Draws the parley layout of `text` with its top left corner at `origin`, in layout coordinates. Glyphs are
    /// rasterized into the glyph atlas the first time they are drawn, at a quarter-pixel horizontal position, and lines
    /// outside the current clip are skipped.
    pub(crate) fn draw_layout(&mut self, layout: &Layout<TextBrush>, text: &str, origin: (f32, f32), color: Rgba) {
        let region = self.region();
        // The clip in layout coordinates, for skipping lines that can't be seen.
        let visible = region.clip.map(|clip| {
            let clip = clip.translate(-region.offset);
            (clip.min_y() as f32, clip.max_y() as f32)
        });
        let colors = self.text_colors();
        let frame = &mut *self.frame;
        self.resources.glyph_atlas.place(
            self.gpu,
            &self.resources.texture_config,
            layout,
            text,
            origin,
            visible,
            |role| role.map_or(color, |role| colors.color(role)),
            |texture, glyph| {
                let quad = Quad {
                    rect: glyph.rect.translate(region.offset),
                    uv: Uv::normalize(glyph.uv, texture.size()),
                    color: glyph.color,
                };
                frame.push_quad(texture.bind_group(), quad.into());
            },
        );
    }
    /// Draws `icon` as a mask `size` physical pixels square with its top left corner at `origin`, in `color`. It is
    /// rendered into the glyph atlas the first time it is drawn at that size.
    pub(crate) fn draw_icon_image(&mut self, icon: &Image, size: u32, origin: PhysicalPoint, color: Rgba) {
        let rect = Box2D::from_origin_and_size(origin, size2(size as i32, size as i32));
        let key = AtlasKey::Mask { id: icon.id(), size };
        self.draw_from_atlas(key, rect, color, || icon.render_mask(size));
    }
    /// Draws `image` in its own colors, stretched over `rect`, in physical pixels. Keep its proportions by choosing
    /// `rect`, as a [`Picture`](crate::Picture) does.
    ///
    /// An SVG is rendered at the size it is drawn, so it is sharp at any scale, and a bitmap is scaled. Small images
    /// (up to [`ATLAS_IMAGE_SIZE`](Self::ATLAS_IMAGE_SIZE) pixels on their longer side) are rendered into the glyph
    /// atlas once for each size, and drawn with the text, so many of them, such as the icons of a grid of files, cost
    /// little. Larger ones get textures of their own, kept while the image is drawn in every frame.
    ///
    /// A bitmap is uploaded at its own size, however large: one larger than a texture can be is split into several, of
    /// which only those in view are uploaded. An SVG drawn larger than 8192 pixels on a side (or than a texture can be,
    /// if that is less) is rendered at that size and stretched.
    pub fn draw_image(&mut self, image: &Image, rect: PhysicalRect) {
        if rect.is_empty() {
            return;
        }
        let (width, height) = (rect.width() as u32, rect.height() as u32);
        if width.max(height) <= Self::ATLAS_IMAGE_SIZE {
            let key = AtlasKey::Image {
                id: image.id(),
                width,
                height,
            };
            self.draw_from_atlas(key, rect.to_box2d(), Rgba::WHITE, || image.render(width, height));
            return;
        }
        self.draw_zoomed_image(image, rect, Enlarged::Smooth);
    }
    /// Draws `image` as [`draw_image`](Self::draw_image) does, for one whose size changes all the time, as in a view that
    /// zooms: it is drawn from its own textures however small it is, rather than rendered again at each size for the
    /// glyph atlas. A bitmap drawn larger than it is can have sharp pixels.
    ///
    /// An SVG is still rendered at each size, which can take long: render it with [`Svg::render_part`](crate::Svg::render_part) once
    /// the size settles, and draw that with [`upload_bitmap`](Self::upload_bitmap) and [`draw_quad`](Self::draw_quad).
    pub fn draw_zoomed_image(&mut self, image: &Image, rect: PhysicalRect, enlarged: Enlarged) {
        if rect.is_empty() {
            return;
        }
        let (width, height) = (rect.width() as u32, rect.height() as u32);
        let kind = match enlarged {
            Enlarged::Smooth => QuadKind::Color,
            Enlarged::Sharp => QuadKind::Sharp,
        };
        // A bitmap is uploaded once at its own size, whatever size it is drawn at.
        let max = self.resources.max_texture_size;
        let (key, (image_width, image_height)) = match image.bitmap() {
            Some(bitmap) => ((image.id(), 0, 0), bitmap.size().to_tuple()),
            None => {
                let size = self.resources.limit_size(width, height);
                ((image.id(), size.0, size.1), size)
            }
        };
        if image_width == 0 || image_height == 0 {
            return;
        }
        let (columns, rows) = (Tile::split(image_width, max), Tile::split(image_height, max));
        let frame = self.resources.frame;
        let entry = self.resources.images.entry(key).or_insert_with(|| ImageTexture {
            tiles: vec![None; columns.len() * rows.len()],
            used: frame,
        });
        // Also if no tile is in view, so that those that were are kept.
        entry.used = frame;
        for (y, row) in rows.iter().enumerate() {
            let Some((y_edges, v)) = row.place(image_height, rect.height()) else {
                continue;
            };
            for (x, column) in columns.iter().enumerate() {
                let Some((x_edges, u)) = column.place(image_width, rect.width()) else {
                    continue;
                };
                let tile_rect = Box2D::new(point2(x_edges.start, y_edges.start), point2(x_edges.end, y_edges.end))
                    .translate(rect.origin.to_vector());
                if !self.shows(tile_rect.to_rect()) {
                    continue;
                }
                let index = y * columns.len() + x;
                let texture = match self.resources.images[&key].tiles[index].clone() {
                    Some(texture) => texture,
                    None => {
                        let texture = match image.bitmap() {
                            Some(bitmap) => {
                                self.resources
                                    .upload_part(self.gpu, bitmap, column.stored.clone(), row.stored.clone())
                            }
                            None => {
                                let Some(bitmap) = image.render(image_width, image_height) else {
                                    return;
                                };
                                // Never drawn smaller than it is rendered, so it needs no mip levels.
                                Texture::new_with_data(
                                    self.gpu,
                                    &self.resources.texture_config,
                                    bitmap.size().cast_unit(),
                                    wgpu::TextureFormat::Rgba8UnormSrgb,
                                    bitmap.data(),
                                )
                            }
                        };
                        if let Some(entry) = self.resources.images.get_mut(&key) {
                            entry.tiles[index] = Some(texture.clone());
                        }
                        texture
                    }
                };
                let quad = Quad {
                    rect: tile_rect,
                    uv: UvRect::new(point2(u.start, v.start), point2(u.end, v.end)),
                    color: Rgba::WHITE,
                };
                let quad = QuadInstance {
                    kind: kind as u32,
                    ..quad.into()
                };
                self.push_quad(texture.bind_group().clone(), quad);
            }
        }
    }
    /// The image the GUI's [`IconProvider`](crate::IconProvider) gives for the first of `names` it has, each falling
    /// back along its dashes before the next, to be drawn `size` logical pixels square in its colors (see
    /// [`IconProvider::picture`](crate::IconProvider::picture)); `None` without a provider, or if it has none of them.
    /// What it finds is kept until the provider or the theme changes, so this is cheap to call in every frame.
    pub fn find_picture(&mut self, names: &[impl AsRef<str>], size: u32) -> Option<Image> {
        self.icons.find_picture(names, size, self.scale)
    }
    /// Draws what `render` renders (white with coverage for a mask, or colors) over `rect`, from the glyph atlas under
    /// `key`, rendering it into the atlas if it isn't there yet.
    fn draw_from_atlas(
        &mut self,
        key: AtlasKey,
        rect: Box2D<i32, Physical>,
        color: Rgba,
        render: impl FnOnce() -> Option<Bitmap>,
    ) {
        let atlas = &mut self.resources.glyph_atlas;
        let glyph = atlas.get(self.gpu, &self.resources.texture_config, key, |_| {
            let bitmap = render()?;
            Some(GlyphImage {
                left: 0,
                top: 0,
                width: bitmap.width() as u32,
                height: bitmap.height() as u32,
                color: !matches!(key, AtlasKey::Mask { .. }),
                data: bitmap.data().to_vec(),
            })
        });
        let Some(glyph) = glyph else {
            return;
        };
        let texture = atlas.texture();
        let uv = Uv::normalize(glyph.uv, texture.size());
        let texture = texture.bind_group().clone();
        let quad = Quad { rect, uv, color };
        self.push_quad(texture, quad.into());
    }

    /// The number of quads drawn so far, for [`add_input_region`](Self::add_input_region).
    pub(crate) fn quad_count(&self) -> usize {
        self.frame.quads.len()
    }
    /// Adds a node to the frame's input region, seen through `region`: its border box, `rect`, if it is `focusable`,
    /// or else the part of it that the quads drawn since `first_quad` cover, the gaps between them (such as those
    /// between letters) included.
    pub(crate) fn add_input_region(
        &mut self,
        region: ScrollRegion,
        rect: PhysicalRect,
        focusable: bool,
        first_quad: usize,
    ) {
        let size = self.frame.size;
        let target = PhysicalRect::new(point2(0, 0), size2(size.width as i32, size.height as i32));
        let Some(mut visible) = rect
            .translate(region.offset)
            .intersection(&region.clip.unwrap_or(target))
            .and_then(|rect| rect.intersection(&target))
            .filter(|rect| !self.input_cover.contains_rect(rect))
        else {
            return;
        };
        if !focusable {
            let drawn = self.frame.quads[first_quad..]
                .iter()
                .filter(|quad| quad.colors.iter().any(|color| color.a > 0.0))
                .map(|quad| quad.rect)
                .reduce(|a, b| a.union(&b));
            match drawn.and_then(|drawn| drawn.to_rect().intersection(&visible)) {
                Some(drawn) => visible = drawn,
                None => return,
            }
        }
        self.frame.input_region.push(visible);
        self.input_cover = visible;
    }

    pub(crate) fn region(&self) -> ScrollRegion {
        self.scroll.last().copied().unwrap_or_default()
    }
    fn scroll_offset(&self) -> PhysicalVector {
        self.region().offset
    }
    fn set_scissor_rect(&mut self) {
        let size = self.frame.size;
        let target = PhysicalRect::new(point2(0, 0), size2(size.width as i32, size.height as i32));
        // Clamp to the render target, which wgpu requires, so the rectangle is never negative.
        let rect = match self.region().clip {
            Some(clip) => clip.intersection(&target).unwrap_or_default(),
            None => target,
        };
        self.frame.commands.push(Command::Scissor(rect.to_box2d().to_u32()));
    }
    /// Clips everything drawn after this to `clip`, and offsets it by `offset`, until the matching
    /// [`pop_scroll_area`](Self::pop_scroll_area).
    ///
    /// `clip` is in layout coordinates, so it is moved by the enclosing scroll areas' offsets and intersected with
    /// their clips; `offset` is added to theirs. [`Gui`](crate::Gui) calls this for widgets that return
    /// [`Widget::scroll_offset`](crate::Widget::scroll_offset), and pops any scroll areas a widget pushed after drawing
    /// its children.
    pub fn push_scroll_area(&mut self, clip: PhysicalRect, offset: PhysicalVector) {
        let region = self.region().enter(clip, offset);
        self.scroll.push(region);
        self.set_scissor_rect();
    }
    /// Ends the innermost scroll area, restoring the previous clip and offset.
    pub fn pop_scroll_area(&mut self) {
        self.scroll.pop();
        self.set_scissor_rect();
    }
}

/// The colors that color roles have in text where a [`GuiRenderer`] is drawing (see
/// [`text_color`](GuiRenderer::text_color)).
struct TextColors {
    theme: Rc<Theme>,
    foreground: Rgba,
    disabled: bool,
    highlighted: bool,
}

impl TextColors {
    fn color(&self, role: ColorRole) -> Rgba {
        if self.highlighted {
            // These are only readable, or only show, on the theme's backgrounds.
            match role {
                ColorRole::FOREGROUND_DIM | ColorRole::LINK => return self.foreground,
                ColorRole::CODE_BACKGROUND => return Rgba::NONE,
                _ => {}
            }
        }
        let color = crate::theme::role_color(&self.theme, role);
        if self.disabled {
            self.theme.states().disabled.apply_opacity(color)
        } else {
            color
        }
    }
}

impl DrawQuad<i32, Physical> for GuiRenderer<'_> {
    fn draw_quad(&mut self, rect: Box2D<i32, Physical>, uv: UvRect, color: Rgba) {
        self.draw_theme_quad(Quad { rect, uv, color });
    }
}
impl DrawQuad<i32, Physical, PartColors> for GuiRenderer<'_> {
    fn draw_quad(&mut self, rect: Box2D<i32, Physical>, uv: UvRect, colors: PartColors) {
        self.draw_template(TemplateQuad { rect, uv, colors });
    }
}
