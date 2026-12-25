use crate::Gpu;

/// The pipeline that fills the smaller copies (the mip levels) of textures of one format, which they are drawn from
/// when they are scaled down, so that no texel is skipped.
///
/// Used by [`Texture::new_with_mipmaps`](crate::Texture::new_with_mipmaps).
pub struct MipmapPipeline {
    pipeline: wgpu::RenderPipeline,
    format: wgpu::TextureFormat,
}

impl MipmapPipeline {
    /// Creates the pipeline for textures of `format`, a color format that can be rendered to. Their alpha is straight,
    /// and they are averaged as linear colors if the format is sRGB.
    pub fn new(gpu: Gpu, format: wgpu::TextureFormat) -> Self {
        use wgpu::*;
        let shader = gpu.device.create_shader_module(ShaderModuleDescriptor {
            label: Some("frit mipmap shader"),
            source: ShaderSource::Wgsl(include_str!("mipmap.wgsl").into()),
        });
        let pipeline = gpu.device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("frit mipmap pipeline"),
            layout: None,
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(format.into())],
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        MipmapPipeline { pipeline, format }
    }
    /// The texture format the pipeline is for.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }
    /// The number of mip levels of a texture `width` by `height` texels large, down to one texel.
    pub(crate) fn level_count(width: u32, height: u32) -> u32 {
        width.max(height).max(1).ilog2() + 1
    }
    /// Draws every level of `texture` but the first from the one above it.
    pub(crate) fn generate(&self, gpu: Gpu, texture: &wgpu::Texture) {
        use wgpu::*;
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let view = |level| {
            texture.create_view(&TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        for level in 1..texture.mip_level_count() {
            let bind_group = gpu.device.create_bind_group(&BindGroupDescriptor {
                label: Some("frit mipmap bind group"),
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &[BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&view(level - 1)),
                }],
            });
            let target = view(level);
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("frit mipmap pass"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::TRANSPARENT),
                        store: StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.queue.submit([encoder.finish()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_go_down_to_one_texel() {
        assert_eq!(MipmapPipeline::level_count(1, 1), 1);
        assert_eq!(MipmapPipeline::level_count(3, 2), 2);
        assert_eq!(MipmapPipeline::level_count(256, 1), 9);
    }
}
