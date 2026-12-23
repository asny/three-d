use super::*;

const BLIT_SHADER: &str = "
struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

fn full_screen_triangle(index: u32) -> vec2f {
    return vec2f(f32((index << 1u) & 2u), f32(index & 2u));
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = full_screen_triangle(index);
    return Vertex(vec4f(2.0 * uv.x - 1.0, 1.0 - 2.0 * uv.y, 0.0, 1.0), uv);
}

@vertex
fn vertex_flip(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = full_screen_triangle(index);
    return Vertex(vec4f(2.0 * uv - 1.0, 0.0, 1.0), uv);
}

@group(0) @binding(0) var color: texture_2d<f32>;

@fragment
fn copy(vertex: Vertex) -> @location(0) vec4f {
    return textureLoad(color, vec2i(vertex.uv * vec2f(textureDimensions(color))), 0);
}

@fragment
fn half_size(vertex: Vertex) -> @location(0) vec4f {
    let p = 2 * vec2i(vertex.position.xy);
    let max = vec2i(textureDimensions(color)) - 1;
    return 0.25 * (
        textureLoad(color, min(p, max), 0) +
        textureLoad(color, min(p + vec2i(1, 0), max), 0) +
        textureLoad(color, min(p + vec2i(0, 1), max), 0) +
        textureLoad(color, min(p + vec2i(1, 1), max), 0));
}

@group(0) @binding(0) var depth: texture_depth_2d;

@fragment
fn copy_depth(vertex: Vertex) -> @builtin(frag_depth) f32 {
    return textureLoad(depth, vec2i(vertex.uv * vec2f(textureDimensions(depth))), 0);
}

@group(0) @binding(0) var depth_multisampled: texture_depth_multisampled_2d;

@fragment
fn copy_depth_multisampled(vertex: Vertex) -> @builtin(frag_depth) f32 {
    return textureLoad(depth_multisampled, vec2i(vertex.uv * vec2f(textureDimensions(depth_multisampled))), 0);
}
";

/// The different ways to copy a texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Blit {
    Copy,
    /// Copy and turn upside down.
    Flip,
    /// Turn upside down and blend with the target, the colors must be multiplied with alpha.
    #[cfg(feature = "egui-gui-wgpu")]
    Overlay,
    /// Copy to a target that is half the size of the source.
    HalfSize,
    Depth,
    DepthMultisampled,
}

/// The view, with the given format and number of samples, to copy into.
pub(super) struct BlitTarget<'a> {
    pub view: &'a wgpu::TextureView,
    pub format: wgpu::TextureFormat,
    pub sample_count: u32,
    /// The size of the part to copy into or `None` to copy into all of the target.
    pub viewport: Option<(u32, u32)>,
}

impl<'a> BlitTarget<'a> {
    pub fn new(attachment: &WgpuAttachment, view: &'a wgpu::TextureView) -> Self {
        Self {
            view,
            format: attachment.texture.format(),
            sample_count: attachment.texture.sample_count(),
            viewport: None,
        }
    }
}

type BlitKey = (Blit, wgpu::TextureFormat, u32);

/// Color formats, depth format, number of samples, the color channels to write and whether to write depth.
type ClearKey = (
    Vec<wgpu::TextureFormat>,
    Option<wgpu::TextureFormat>,
    u32,
    wgpu::ColorWrites,
    bool,
);

/// Draws a full screen triangle for the operations which are part of OpenGL but not of wgpu.
pub(super) struct Blitter {
    shader: wgpu::ShaderModule,
    blit_pipelines: RwLock<HashMap<BlitKey, wgpu::RenderPipeline>>,
    clear_pipelines: RwLock<HashMap<ClearKey, wgpu::RenderPipeline>>,
}

impl Blitter {
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            shader: device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: None,
                source: wgpu::ShaderSource::Wgsl(BLIT_SHADER.into()),
            }),
            blit_pipelines: Default::default(),
            clear_pipelines: Default::default(),
        }
    }

    pub fn blit(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        blit: Blit,
        source: &wgpu::TextureView,
        target: BlitTarget<'_>,
    ) {
        let pipeline = self
            .blit_pipelines
            .write()
            .unwrap()
            .entry((blit, target.format, target.sample_count))
            .or_insert_with(|| self.blit_pipeline(device, blit, target.format, target.sample_count))
            .clone();
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(source),
            }],
        });
        let view = target.view;
        let is_depth = target.format.is_depth_stencil_format();
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[(!is_depth).then_some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })][is_depth as usize..],
            depth_stencil_attachment: is_depth.then_some(wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        if let Some((width, height)) = target.viewport {
            pass.set_viewport(0.0, 0.0, width as f32, height as f32, 0.0, 1.0);
        }
        pass.draw(0..3, 0..1);
    }

    fn blit_pipeline(
        &self,
        device: &wgpu::Device,
        blit: Blit,
        format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> wgpu::RenderPipeline {
        let (vertex, fragment, is_depth) = match blit {
            Blit::Copy => ("vertex", "copy", false),
            Blit::Flip => ("vertex_flip", "copy", false),
            #[cfg(feature = "egui-gui-wgpu")]
            Blit::Overlay => ("vertex_flip", "copy", false),
            Blit::HalfSize => ("vertex", "half_size", false),
            Blit::Depth => ("vertex", "copy_depth", true),
            Blit::DepthMultisampled => ("vertex", "copy_depth_multisampled", true),
        };
        let blend = match blit {
            #[cfg(feature = "egui-gui-wgpu")]
            Blit::Overlay => Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            _ => None,
        };
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some(vertex),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: is_depth.then(|| depth_state(format, true)),
            multisample: wgpu::MultisampleState {
                count: sample_count,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some(fragment),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })][is_depth as usize..],
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    /// Clears the given color channels, and the depth if specified, inside the scissor box of the render pass.
    pub fn clear(
        &self,
        device: &wgpu::Device,
        pass: &mut wgpu::RenderPass<'_>,
        target: &WgpuFramebuffer,
        color: wgpu::Color,
        color_writes: wgpu::ColorWrites,
        depth: Option<f32>,
    ) {
        let key = (
            target.color.iter().map(|a| a.texture.format()).collect(),
            target.depth.as_ref().map(|a| a.texture.format()),
            target.sample_count(),
            color_writes,
            depth.is_some(),
        );
        let pipeline = self
            .clear_pipelines
            .write()
            .unwrap()
            .entry(key)
            .or_insert_with_key(|key| clear_pipeline(device, key))
            .clone();
        let values = [
            color.r as f32,
            color.g as f32,
            color.b as f32,
            color.a as f32,
            depth.unwrap_or(0.0),
            0.0,
            0.0,
            0.0,
        ];
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: as_bytes(&values),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn clear_pipeline(device: &wgpu::Device, key: &ClearKey) -> wgpu::RenderPipeline {
    let (color_formats, depth_format, sample_count, color_writes, write_depth) = key;
    // At least one output is needed to create a valid shader
    let outputs = color_formats.len().max(1);
    let fields = (0..outputs)
        .map(|i| format!("@location({i}) color{i}: vec4f,"))
        .collect::<String>();
    let values = vec!["clear.color"; outputs].join(", ");
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(
            format!(
                "
struct Clear {{ color: vec4f, depth: f32 }}
struct Output {{ {fields} }}

@group(0) @binding(0) var<uniform> clear: Clear;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {{
    let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(2.0 * uv - 1.0, clear.depth, 1.0);
}}

@fragment
fn fragment() -> Output {{
    return Output({values});
}}
"
            )
            .into(),
        ),
    });
    let targets = color_formats
        .iter()
        .map(|format| {
            Some(wgpu::ColorTargetState {
                format: *format,
                blend: None,
                write_mask: *color_writes,
            })
        })
        .collect::<Vec<_>>();
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: depth_format.map(|format| depth_state(format, *write_depth)),
        multisample: wgpu::MultisampleState {
            count: *sample_count,
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fragment"),
            compilation_options: Default::default(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn depth_state(format: wgpu::TextureFormat, write: bool) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format,
        depth_write_enabled: Some(write),
        depth_compare: Some(wgpu::CompareFunction::Always),
        stencil: Default::default(),
        bias: Default::default(),
    }
}
