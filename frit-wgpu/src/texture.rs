use wgpu::util::DeviceExt;

use crate::{Gpu, MipmapPipeline};

/// A size in texels.
pub type TextureSize = euclid::Size2D<u32, Texture>;
/// A rectangle in texels.
pub type TextureRect = euclid::Box2D<u32, Texture>;

/// The bind group layout and sampler shared by every [`Texture`] that a pipeline samples.
///
/// Create one per filter mode. Pipelines use [`bind_group_layout`](Self::bind_group_layout) as the layout of their
/// texture bind group.
pub struct TextureConfig {
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

impl TextureConfig {
    /// Creates the layout and a sampler with the given filter (`Linear` for smooth scaling, `Nearest` for pixel art).
    /// With `Linear`, textures with mip levels are filtered between those too.
    pub fn new(gpu: Gpu, filter: wgpu::FilterMode) -> Self {
        use wgpu::*;
        let bind_group_layout = gpu.device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("frit texture bind group layout"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::VERTEX | ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        multisampled: false,
                        view_dimension: TextureViewDimension::D2,
                        sample_type: TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = gpu.device.create_sampler(&SamplerDescriptor {
            label: Some("frit texture sampler"),
            mag_filter: filter,
            min_filter: filter,
            mipmap_filter: match filter {
                FilterMode::Nearest => MipmapFilterMode::Nearest,
                FilterMode::Linear => MipmapFilterMode::Linear,
            },
            ..Default::default()
        });
        TextureConfig {
            bind_group_layout,
            sampler,
        }
    }
    /// The layout of a texture bind group: the texture at binding 0, and the sampler at binding 1.
    pub fn bind_group_layout(&self) -> &wgpu::BindGroupLayout {
        &self.bind_group_layout
    }
}

/// A 2D texture together with the bind group used to sample it.
///
/// Cloning is cheap: wgpu resources are reference-counted.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Texture {
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

impl Texture {
    fn convert_size(size: TextureSize) -> wgpu::Extent3d {
        wgpu::Extent3d {
            width: size.width,
            height: size.height,
            depth_or_array_layers: 1,
        }
    }
    fn create_texture(device: &wgpu::Device, size: TextureSize, format: wgpu::TextureFormat) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: Self::convert_size(size),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }
    fn create_texture_with_data(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: TextureSize,
        format: wgpu::TextureFormat,
        data: &[u8],
    ) -> wgpu::Texture {
        device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: None,
                size: Self::convert_size(size),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            data,
        )
    }
    fn create_bind_group(gpu: Gpu, config: &TextureConfig, texture: &wgpu::Texture) -> wgpu::BindGroup {
        let texture_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &config.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&texture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&config.sampler),
                },
            ],
        })
    }
    /// Creates an uninitialized texture.
    pub fn new(gpu: Gpu, config: &TextureConfig, size: TextureSize, format: wgpu::TextureFormat) -> Self {
        let texture = Self::create_texture(gpu.device, size, format);
        let bind_group = Self::create_bind_group(gpu, config, &texture);
        Texture { texture, bind_group }
    }
    /// Creates a texture filled with `data`, which must hold exactly `size` texels in `format`, row by row.
    pub fn new_with_data(
        gpu: Gpu,
        config: &TextureConfig,
        size: TextureSize,
        format: wgpu::TextureFormat,
        data: &[u8],
    ) -> Self {
        let texture = Self::create_texture_with_data(gpu.device, gpu.queue, size, format, data);
        let bind_group = Self::create_bind_group(gpu, config, &texture);
        Texture { texture, bind_group }
    }
    /// Creates a texture of `mipmaps`' format with mip levels, for an image that is also drawn smaller than it is, from
    /// the texels of `data`, which starts `offset` bytes in and has `stride` bytes between the starts of rows.
    ///
    /// Submits the work that fills the levels to the queue. Texels written later with [`write_data`](Self::write_data) don't reach the smaller levels.
    pub fn new_with_mipmaps(
        gpu: Gpu,
        config: &TextureConfig,
        mipmaps: &MipmapPipeline,
        size: TextureSize,
        data: &[u8],
        offset: u64,
        stride: u32,
    ) -> Self {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: Self::convert_size(size),
            mip_level_count: MipmapPipeline::level_count(size.width, size.height),
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: mipmaps.format(),
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let bind_group = Self::create_bind_group(gpu, config, &texture);
        let texture = Texture { texture, bind_group };
        texture.write_data(gpu, TextureRect::from_size(size), data, offset, stride);
        mipmaps.generate(gpu, &texture.texture);
        texture
    }
    /// A texture the caller created and draws into itself, to be sampled with `config`. It must be a 2D texture of one
    /// layer, not multisampled, in a format that can be filtered, with the `TEXTURE_BINDING` usage.
    pub fn from_wgpu(gpu: Gpu, config: &TextureConfig, texture: wgpu::Texture) -> Self {
        let bind_group = Self::create_bind_group(gpu, config, &texture);
        Texture { texture, bind_group }
    }
    /// The width in texels.
    pub fn width(&self) -> u32 {
        self.texture.width()
    }
    /// The height in texels.
    pub fn height(&self) -> u32 {
        self.texture.height()
    }
    /// The size in texels.
    pub fn size(&self) -> TextureSize {
        TextureSize::new(self.width(), self.height())
    }
    /// The texel format.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.texture.format()
    }
    /// Writes texels into `rect` from `data`, starting `offset` bytes in, with `stride` bytes between the starts of
    /// rows.
    pub fn write_data(&self, gpu: Gpu, rect: TextureRect, data: &[u8], offset: u64, stride: u32) {
        let mut texture_copy_info = self.texture.as_image_copy();
        texture_copy_info.origin = wgpu::Origin3d {
            x: rect.min.x,
            y: rect.min.y,
            z: 0,
        };
        gpu.queue.write_texture(
            texture_copy_info,
            data,
            wgpu::TexelCopyBufferLayout {
                offset,
                bytes_per_row: Some(stride),
                rows_per_image: None,
            },
            Self::convert_size(rect.size()),
        );
    }
    /// Copies all of this texture, which [`new`](Self::new) created, to the top left corner of `other`, which is at
    /// least as large and has the same format. What was written to this one before is copied, and what is written to
    /// `other` afterwards replaces it.
    pub fn copy_to(&self, gpu: Gpu, other: &Texture) {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_texture(
            self.texture.as_image_copy(),
            other.texture.as_image_copy(),
            Self::convert_size(self.size()),
        );
        // Submitted at once, so that it runs before the writes that follow.
        gpu.queue.submit([encoder.finish()]);
    }
    /// The bind group for sampling this texture, laid out by [`TextureConfig::bind_group_layout`].
    pub fn bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group
    }
}
