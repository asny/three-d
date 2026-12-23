use super::*;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use wgpu::util::DeviceExt;

mod shader;

mod blit;
use blit::*;

const GLOBALS_BUFFER_SIZE: u64 = 1024 * 1024;

///
/// The location of a uniform in a [WgpuProgram].
///
#[allow(missing_docs)]
#[derive(Clone, Debug)]
pub enum WgpuUniformLocation {
    /// The position in bytes in the uniform block that contains all of the uniforms that are not textures.
    Value { offset: u32, size: u32 },
    /// The binding of a texture, the corresponding sampler has the next binding.
    Texture { binding: u32 },
}

///
/// A texture on the GPU together with the sampler to use when sampling it.
///
#[derive(Clone, Debug)]
pub struct WgpuTexture {
    /// The low-level texture.
    pub texture: wgpu::Texture,
    sampler: Arc<RwLock<wgpu::Sampler>>,
}

///
/// The textures that are rendered to and read from.
///
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WgpuFramebuffer {
    /// The color attachments.
    pub color: Vec<WgpuAttachment>,
    /// The depth attachment.
    pub depth: Option<WgpuAttachment>,
}

///
/// A single image in a texture that is part of a [WgpuFramebuffer].
///
#[derive(Clone, Debug, PartialEq)]
pub struct WgpuAttachment {
    /// The low-level texture.
    pub texture: wgpu::Texture,
    /// The mip level.
    pub level: u32,
    /// The layer or the side of a cube map.
    pub layer: u32,
}

impl WgpuAttachment {
    fn new(attachment: &FramebufferAttachment<'_>) -> Self {
        let (texture, level, layer) = match attachment {
            FramebufferAttachment::Texture {
                texture_target,
                texture,
                level,
            } => {
                let layer = match texture_target {
                    TextureTarget::TextureCubeMapNegativeX => 1,
                    TextureTarget::TextureCubeMapPositiveY => 2,
                    TextureTarget::TextureCubeMapNegativeY => 3,
                    TextureTarget::TextureCubeMapPositiveZ => 4,
                    TextureTarget::TextureCubeMapNegativeZ => 5,
                    TextureTarget::TextureCubeMapPositiveX
                    | TextureTarget::TextureCubeMap
                    | TextureTarget::Texture2D
                    | TextureTarget::Texture2DArray
                    | TextureTarget::Texture3D => 0,
                };
                (&texture.wgpu().texture, *level, layer)
            }
            FramebufferAttachment::TextureLayer {
                texture,
                level,
                layer,
            } => (&texture.wgpu().texture, *level, *layer),
            FramebufferAttachment::Renderbuffer { renderbuffer } => (renderbuffer.wgpu(), 0, 0),
        };
        Self {
            texture: texture.clone(),
            level,
            layer,
        }
    }

    fn view(&self) -> wgpu::TextureView {
        self.texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2),
            base_mip_level: self.level,
            mip_level_count: Some(1),
            base_array_layer: self.layer,
            array_layer_count: Some(1),
            ..Default::default()
        })
    }

    fn width(&self) -> u32 {
        (self.texture.width() >> self.level).max(1)
    }

    fn height(&self) -> u32 {
        (self.texture.height() >> self.level).max(1)
    }
}

/// Pixels that are being copied to a buffer.
#[derive(Clone, Debug)]
pub struct WgpuPixelRead {
    buffer: wgpu::Buffer,
    /// Whether the buffer can be read.
    mapped: Arc<AtomicBool>,
    area: ScissorBox,
    format: PixelFormat,
    data_type: ComponentType,
    /// The part of the source that is copied to the buffer.
    source_area: ScissorBox,
    source_format: wgpu::TextureFormat,
}

impl WgpuPixelRead {
    /// Converts the content of the buffer to the requested format. Pixels outside of the source are zero.
    fn pixels(&self) -> Vec<u8> {
        let data = self.buffer.get_mapped_range(..);
        let source_bytes = bytes_per_pixel(self.source_format) as usize;
        let bytes_per_row = bytes_per_row(self.source_area.width, self.source_format) as usize;
        let channels = self.format.channels() as usize;
        let bytes_per_component = self.data_type.size_in_bytes() as usize;
        let ScissorBox {
            x,
            y,
            width,
            height,
        } = self.area;
        let mut pixels =
            vec![0u8; width as usize * height as usize * channels * bytes_per_component];
        let copied = self.area.intersection(self.source_area);
        for row in copied.y..copied.y + copied.height as i32 {
            for column in copied.x..copied.x + copied.width as i32 {
                let source = (row - self.source_area.y) as usize * bytes_per_row
                    + (column - self.source_area.x) as usize * source_bytes;
                let color = decode_pixel(self.source_format, &data[source..source + source_bytes]);
                let pixel = (row - y) as usize * width as usize + (column - x) as usize;
                for (channel, value) in color.into_iter().enumerate().take(channels) {
                    let start = (pixel * channels + channel) * bytes_per_component;
                    let output = &mut pixels[start..start + bytes_per_component];
                    match self.data_type {
                        ComponentType::U8 => output[0] = (value * 255.0).round() as u8,
                        ComponentType::F16 => {
                            output.copy_from_slice(&crate::core::f16::from_f32(value).to_ne_bytes())
                        }
                        ComponentType::F32 => output.copy_from_slice(&value.to_ne_bytes()),
                        _ => panic!("Cannot read pixels as {:?}", self.data_type),
                    }
                }
            }
        }
        pixels
    }
}

///
/// A compiled shader program.
///
#[derive(Clone, Debug)]
pub struct WgpuProgram(Arc<ProgramData>);

#[derive(Debug)]
struct ProgramData {
    vertex: wgpu::ShaderModule,
    fragment: wgpu::ShaderModule,
    uniform_blocks: HashMap<String, u32>,
    textures: Vec<(u32, wgpu::TextureViewDimension)>,
    output_locations: HashSet<u32>,
    uniforms: RwLock<Uniforms>,
    pipelines: RwLock<HashMap<PipelineKey, wgpu::RenderPipeline>>,
}

/// The current values of the uniforms in a program.
#[derive(Debug)]
struct Uniforms {
    globals: Vec<u8>,
    /// The buffer for the binding of each uniform block.
    blocks: HashMap<u32, wgpu::Buffer>,
    /// The texture unit for the binding of each texture.
    texture_units: HashMap<u32, u32>,
}

/// Everything except the program that a render pipeline depends on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct PipelineKey {
    topology: wgpu::PrimitiveTopology,
    strip_index_format: Option<wgpu::IndexFormat>,
    cull_mode: Option<wgpu::Face>,
    depth_compare: wgpu::CompareFunction,
    depth_write: bool,
    blend: Option<wgpu::BlendState>,
    color_writes: wgpu::ColorWrites,
    color_formats: Vec<wgpu::TextureFormat>,
    depth_format: Option<wgpu::TextureFormat>,
    sample_count: u32,
    attributes: Vec<(u32, wgpu::VertexFormat, wgpu::VertexStepMode)>,
    bindings: Vec<wgpu::BindGroupLayoutEntry>,
}

struct Attribute {
    location: u32,
    buffer: wgpu::Buffer,
    format: wgpu::VertexFormat,
    step_mode: wgpu::VertexStepMode,
}

/// The state set up between draw calls and the commands that are not submitted yet.
#[derive(Default)]
struct State {
    // Must be dropped before the encoder
    pass: Option<wgpu::RenderPass<'static>>,
    encoder: Option<wgpu::CommandEncoder>,
    /// The number of commands in the encoder.
    commands: u32,
    /// The content of the globals buffer for the draw calls in the encoder.
    globals: Vec<u8>,
    program: Option<WgpuProgram>,
    attributes: Vec<Attribute>,
    /// The texture bound to each texture unit.
    textures: HashMap<u32, WgpuTexture>,
    scissor: Option<ScissorBox>,
    draw_framebuffer: Option<WgpuFramebuffer>,
    read_framebuffer: Option<WgpuFramebuffer>,
    screen: WgpuFramebuffer,
}

impl State {
    fn draw_target(&self) -> &WgpuFramebuffer {
        self.draw_framebuffer.as_ref().unwrap_or(&self.screen)
    }

    fn read_target(&self) -> &WgpuFramebuffer {
        self.read_framebuffer.as_ref().unwrap_or(&self.screen)
    }

    /// The scissor box clipped to the current draw target or `None` if nothing is visible.
    fn clipped_scissor(&self) -> Option<(u32, u32, u32, u32)> {
        let target = self.draw_target();
        let Some(attachment) = target.color.first().or(target.depth.as_ref()) else {
            panic!("Cannot render to the screen before WgpuContext::resize_screen is called");
        };
        let (width, height) = (attachment.width(), attachment.height());
        let Some(scissor) = self.scissor else {
            return Some((0, 0, width, height));
        };
        let clip = |start: i32, size: u32, max: u32| {
            let min = (start.max(0) as u32).min(max);
            let max = (start as i64 + size as i64).clamp(0, max as i64) as u32;
            (min, max.saturating_sub(min))
        };
        let (x, width) = clip(scissor.x, scissor.width, width);
        let (y, height) = clip(scissor.y, scissor.height, height);
        (width > 0 && height > 0).then_some((x, y, width, height))
    }

    /// Records commands outside of a render pass.
    fn encoder(&mut self, device: &wgpu::Device) -> &mut wgpu::CommandEncoder {
        self.pass = None;
        self.encoder
            .get_or_insert_with(|| device.create_command_encoder(&Default::default()))
    }

    /// Starts a new render pass that renders into the current draw target.
    fn begin_pass(
        &mut self,
        device: &wgpu::Device,
        color_load: wgpu::LoadOp<wgpu::Color>,
        depth_load: wgpu::LoadOp<f32>,
    ) -> &mut wgpu::RenderPass<'static> {
        let target = self.draw_target();
        let color = target.color.iter().map(|a| a.view()).collect::<Vec<_>>();
        let depth = target.depth.as_ref().map(|a| a.view());
        let color_attachments = color
            .iter()
            .map(|view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: color_load,
                        store: wgpu::StoreOp::Store,
                    },
                })
            })
            .collect::<Vec<_>>();
        let pass = self
            .encoder(device)
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &color_attachments,
                depth_stencil_attachment: depth.as_ref().map(|view| {
                    wgpu::RenderPassDepthStencilAttachment {
                        view,
                        depth_ops: Some(wgpu::Operations {
                            load: depth_load,
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }
                }),
                ..Default::default()
            })
            .forget_lifetime();
        self.pass.insert(pass)
    }
}

///
/// The WebGPU, Vulkan, Metal and DirectX backend.
///
#[derive(Clone)]
pub struct WgpuContext {
    /// The low-level wgpu device.
    pub device: wgpu::Device,
    /// The low-level wgpu queue.
    pub queue: wgpu::Queue,
    /// The values of the uniforms that are not textures for all of the draw calls in a submission.
    globals_buffer: wgpu::Buffer,
    state: Arc<RwLock<State>>,
    blitter: Arc<Blitter>,
}

impl std::fmt::Debug for WgpuContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WgpuContext")
            .field("device", &self.device)
            .field("queue", &self.queue)
            .finish()
    }
}

impl WgpuContext {
    ///
    /// Creates a new backend from a wgpu device and queue. Use [Self::device_descriptor] to create the device.
    ///
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self {
            blitter: Arc::new(Blitter::new(&device)),
            globals_buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: GLOBALS_BUFFER_SIZE,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            device,
            queue,
            state: Arc::new(RwLock::new(State::default())),
        }
    }

    ///
    /// Describes a device with the features and limits that this crate is able to utilize.
    ///
    pub fn device_descriptor(adapter: &wgpu::Adapter) -> wgpu::DeviceDescriptor<'static> {
        wgpu::DeviceDescriptor {
            required_features: adapter.features()
                & (wgpu::Features::FLOAT32_FILTERABLE | wgpu::Features::FLOAT32_BLENDABLE),
            required_limits: adapter.limits(),
            ..Default::default()
        }
    }

    ///
    /// Sets the size and the number of samples of the screen render target.
    /// This needs to be called before rendering to the screen and it clears everything rendered to the screen so far.
    ///
    pub fn resize_screen(&self, width: u32, height: u32, number_of_samples: u32) {
        let attachment = |format| WgpuAttachment {
            texture: self.create_attachment_texture(format, width, height, number_of_samples),
            level: 0,
            layer: 0,
        };
        let mut state = self.state.write().unwrap();
        state.pass = None;
        state.screen = WgpuFramebuffer {
            color: vec![attachment(wgpu::TextureFormat::Rgba8Unorm)],
            depth: Some(attachment(wgpu::TextureFormat::Depth32Float)),
        };
        state.draw_framebuffer = None;
        state.begin_pass(
            &self.device,
            wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            wgpu::LoadOp::Clear(1.0),
        );
    }

    ///
    /// Copies everything rendered to the screen render target into the given texture view, usually a view of a surface texture,
    /// and submits all commands to the GPU.
    ///
    pub fn present(&self, target: &wgpu::TextureView, format: wgpu::TextureFormat) {
        let mut state = self.state.write().unwrap();
        let screen = state.screen.color[0].clone();
        let encoder = state.encoder(&self.device);
        let source = self.resolve(encoder, &screen);
        self.blitter.blit(
            &self.device,
            encoder,
            Blit::Flip,
            &source.view(),
            BlitTarget {
                view: target,
                format,
                sample_count: 1,
                viewport: None,
            },
        );
        self.submit_state(&mut state);
    }

    ///
    /// Submits all commands recorded so far to the GPU. This is only needed if the result is used outside of this crate.
    ///
    pub fn submit(&self) {
        self.submit_state(&mut self.state.write().unwrap());
    }

    /// Submits the commands regularly to avoid building up commands if the screen is never presented.
    fn count_command(&self, state: &mut State) {
        state.commands += 1;
        if state.commands > 1000 {
            self.submit_state(state);
        }
    }

    fn submit_state(&self, state: &mut State) {
        state.pass = None;
        state.commands = 0;
        if !state.globals.is_empty() {
            self.queue
                .write_buffer(&self.globals_buffer, 0, &state.globals);
            state.globals.clear();
        }
        if let Some(encoder) = state.encoder.take() {
            self.queue.submit([encoder.finish()]);
        }
    }

    /// Returns an attachment with a single sample with the same content as the given color attachment.
    fn resolve(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        source: &WgpuAttachment,
    ) -> WgpuAttachment {
        if source.texture.sample_count() == 1 {
            return source.clone();
        }
        let target = WgpuAttachment {
            texture: self.create_attachment_texture(
                source.texture.format(),
                source.width(),
                source.height(),
                1,
            ),
            level: 0,
            layer: 0,
        };
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &source.view(),
                depth_slice: None,
                resolve_target: Some(&target.view()),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        target
    }

    fn create_attachment_texture(
        &self,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        number_of_samples: u32,
    ) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            // Only 1 and 4 samples are guaranteed to be supported
            sample_count: if number_of_samples > 1 { 4 } else { 1 },
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | if number_of_samples > 1 {
                    wgpu::TextureUsages::empty()
                } else {
                    wgpu::TextureUsages::COPY_SRC
                },
            view_formats: &[],
        })
    }

    pub(super) fn create_buffer(
        &self,
        target: BufferTarget,
        size_bytes: u32,
        _dynamic: bool,
    ) -> wgpu::Buffer {
        let usage = match target {
            BufferTarget::Vertex => wgpu::BufferUsages::VERTEX,
            BufferTarget::Element(_) => wgpu::BufferUsages::INDEX,
            BufferTarget::Uniform => wgpu::BufferUsages::UNIFORM,
        };
        let size = match target {
            // The indices are stored as u32 since the size and offset of a write must be a multiple of 4 bytes
            BufferTarget::Element(data_type) => 4 * (size_bytes / data_type.size_in_bytes()) as u64,
            _ => size_bytes as u64,
        };
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: size
                .next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT)
                .max(wgpu::COPY_BUFFER_ALIGNMENT),
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    pub(super) fn write_buffer(
        &self,
        target: BufferTarget,
        buffer: &wgpu::Buffer,
        offset_bytes: u32,
        data: &[u8],
    ) {
        if data.is_empty() {
            return;
        }
        // The data is written before the commands that are not submitted yet
        self.submit();
        let (offset, mut data) = match target {
            BufferTarget::Element(data_type @ (ComponentType::U8 | ComponentType::U16)) => {
                let indices = data
                    .chunks_exact(data_type.size_in_bytes() as usize)
                    .flat_map(|index| match index {
                        [a] => (*a as u32).to_ne_bytes(),
                        [a, b] => (u16::from_ne_bytes([*a, *b]) as u32).to_ne_bytes(),
                        _ => unreachable!(),
                    });
                let offset = 4 * (offset_bytes / data_type.size_in_bytes());
                (offset, Cow::Owned(indices.collect::<Vec<_>>()))
            }
            _ => (offset_bytes, Cow::Borrowed(data)),
        };
        let alignment = wgpu::COPY_BUFFER_ALIGNMENT as usize;
        if data.len() % alignment != 0 {
            let size = data.len().next_multiple_of(alignment);
            data.to_mut().resize(size, 0);
        }
        self.queue.write_buffer(buffer, offset as u64, &data);
    }

    fn create_texture(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth_or_array_layers: u32,
        mip_levels: u32,
        dimension: wgpu::TextureDimension,
    ) -> WgpuTexture {
        let copy_dst = if format.is_depth() {
            wgpu::TextureUsages::empty()
        } else {
            wgpu::TextureUsages::COPY_DST
        };
        WgpuTexture {
            texture: self.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: width.max(1),
                    height: height.max(1),
                    depth_or_array_layers,
                },
                mip_level_count: mip_levels,
                sample_count: 1,
                dimension,
                format: texture_format_to_wgpu(format),
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | copy_dst,
                view_formats: &[],
            }),
            sampler: Arc::new(RwLock::new(self.device.create_sampler(&Default::default()))),
        }
    }

    fn write_texture(
        &self,
        texture: &WgpuTexture,
        format: TextureFormat,
        origin: wgpu::Origin3d,
        size: wgpu::Extent3d,
        data: &[u8],
    ) {
        if data.is_empty() {
            return;
        }
        // The data is written before the commands that are not submitted yet
        self.submit();
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture.texture,
                mip_level: 0,
                origin,
                aspect: wgpu::TextureAspect::All,
            },
            &add_alpha(format, data),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(
                    size.width
                        * format.channels().next_power_of_two()
                        * format.bytes_per_component(),
                ),
                rows_per_image: Some(size.height),
            },
            size,
        );
        self.generate_mip_maps(&texture.texture);
    }

    pub(super) fn delete_texture(&self, texture: &WgpuTexture) {
        self.state
            .write()
            .unwrap()
            .textures
            .retain(|_, t| t.texture != texture.texture);
    }

    pub(super) fn create_texture_2d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
    ) -> WgpuTexture {
        let dimension = wgpu::TextureDimension::D2;
        self.create_texture(format, width, height, 1, mip_levels, dimension)
    }

    pub(super) fn write_texture_2d(
        &self,
        texture: &WgpuTexture,
        format: TextureFormat,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        data: &[u8],
    ) {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let origin = wgpu::Origin3d { x, y, z: 0 };
        self.write_texture(texture, format, origin, size, data);
    }

    pub(super) fn create_texture_2d_array(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
    ) -> WgpuTexture {
        let dimension = wgpu::TextureDimension::D2;
        self.create_texture(format, width, height, depth, mip_levels, dimension)
    }

    pub(super) fn write_texture_2d_array(
        &self,
        texture: &WgpuTexture,
        format: TextureFormat,
        layer: u32,
        width: u32,
        height: u32,
        data: &[u8],
    ) {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let origin = wgpu::Origin3d {
            x: 0,
            y: 0,
            z: layer,
        };
        self.write_texture(texture, format, origin, size, data);
    }

    pub(super) fn create_texture_3d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
    ) -> WgpuTexture {
        // Mip maps are not supported for 3D textures
        self.create_texture(format, width, height, depth, 1, wgpu::TextureDimension::D3)
    }

    pub(super) fn write_texture_3d(
        &self,
        texture: &WgpuTexture,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        data: &[u8],
    ) {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: depth,
        };
        self.write_texture(texture, format, wgpu::Origin3d::ZERO, size, data);
    }

    pub(super) fn create_texture_cube_map(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
    ) -> WgpuTexture {
        let dimension = wgpu::TextureDimension::D2;
        self.create_texture(format, width, height, 6, mip_levels, dimension)
    }

    pub(super) fn write_texture_cube_map(
        &self,
        texture: &WgpuTexture,
        format: TextureFormat,
        width: u32,
        height: u32,
        sides: [&[u8]; 6],
    ) {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 6,
        };
        self.write_texture(texture, format, wgpu::Origin3d::ZERO, size, &sides.concat());
    }

    pub(super) fn create_depth_texture(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        layers: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        wrap_r: Option<Wrapping>,
    ) -> WgpuTexture {
        let dimension = wgpu::TextureDimension::D2;
        let texture = self.create_texture(format, width, height, layers, 1, dimension);
        let filter = Interpolation::Nearest;
        self.set_parameters(&texture, filter, filter, None, wrap_s, wrap_t, wrap_r);
        texture
    }

    pub(super) fn create_renderbuffer_multisample(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        samples: u32,
    ) -> wgpu::Texture {
        self.create_attachment_texture(texture_format_to_wgpu(format), width, height, samples)
    }

    pub(super) fn use_texture(
        &self,
        location: &WgpuUniformLocation,
        unit: u32,
        texture: &WgpuTexture,
    ) {
        let WgpuUniformLocation::Texture { binding } = location else {
            panic!("a texture is sent to a uniform that is not a texture");
        };
        let mut state = self.state.write().unwrap();
        state.textures.insert(unit, texture.clone());
        let mut uniforms = state.current_program().0.uniforms.write().unwrap();
        uniforms.texture_units.insert(*binding, unit);
    }

    pub(super) fn set_parameters(
        &self,
        texture: &WgpuTexture,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        wrap_r: Option<Wrapping>,
    ) {
        let filterable = self.is_filterable(texture.texture.format());
        let filter = |interpolation| match interpolation {
            Interpolation::Linear if filterable => wgpu::FilterMode::Linear,
            Interpolation::Linear | Interpolation::Nearest => wgpu::FilterMode::Nearest,
            _ => panic!("Can only sample textures using 'NEAREST' or 'LINEAR' interpolation"),
        };
        let min_filter = filter(min_filter);
        let mag_filter = filter(mag_filter);
        let mipmap_filter = match mipmap.map(|m| filter(m.filter)) {
            Some(wgpu::FilterMode::Linear) => wgpu::MipmapFilterMode::Linear,
            Some(wgpu::FilterMode::Nearest) | None => wgpu::MipmapFilterMode::Nearest,
        };
        let is_linear = min_filter == wgpu::FilterMode::Linear
            && mag_filter == wgpu::FilterMode::Linear
            && mipmap_filter == wgpu::MipmapFilterMode::Linear;
        *texture.sampler.write().unwrap() = self.device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wrapping_to_wgpu(wrap_s),
            address_mode_v: wrapping_to_wgpu(wrap_t),
            address_mode_w: wrapping_to_wgpu(wrap_r.unwrap_or(Wrapping::ClampToEdge)),
            min_filter,
            mag_filter,
            mipmap_filter,
            // Anisotropic filtering requires linear filtering
            anisotropy_clamp: match mipmap {
                Some(Mipmap { max_ratio, .. }) if is_linear => max_ratio.clamp(1, 16) as u16,
                _ => 1,
            },
            ..Default::default()
        });
    }

    fn is_filterable(&self, format: wgpu::TextureFormat) -> bool {
        format.sample_type(None, Some(self.device.features()))
            == Some(wgpu::TextureSampleType::Float { filterable: true })
    }

    pub(super) fn generate_mipmap(&self, texture: &WgpuTexture) {
        self.generate_mip_maps(&texture.texture);
    }

    fn generate_mip_maps(&self, texture: &wgpu::Texture) {
        if texture.mip_level_count() == 1 {
            return;
        }
        let mut state = self.state.write().unwrap();
        let encoder = state.encoder(&self.device);
        for layer in 0..texture.depth_or_array_layers() {
            for level in 1..texture.mip_level_count() {
                let attachment = |level| WgpuAttachment {
                    texture: texture.clone(),
                    level,
                    layer,
                };
                self.blitter.blit(
                    &self.device,
                    encoder,
                    Blit::HalfSize,
                    &attachment(level - 1).view(),
                    BlitTarget::new(&attachment(level), &attachment(level).view()),
                );
            }
        }
    }

    pub(super) fn use_framebuffer(
        &self,
        target: FramebufferTarget,
        framebuffer: Option<&WgpuFramebuffer>,
        color_attachments: &[FramebufferAttachment<'_>],
        depth_attachment: Option<FramebufferAttachment<'_>>,
    ) {
        let framebuffer = framebuffer.map(|framebuffer| {
            if color_attachments.is_empty() && depth_attachment.is_none() {
                framebuffer.clone()
            } else {
                WgpuFramebuffer {
                    color: color_attachments.iter().map(WgpuAttachment::new).collect(),
                    depth: depth_attachment.as_ref().map(WgpuAttachment::new),
                }
            }
        });
        let mut state = self.state.write().unwrap();
        match target {
            FramebufferTarget::Draw => {
                if state.draw_framebuffer != framebuffer {
                    state.pass = None;
                    state.draw_framebuffer = framebuffer;
                }
            }
            FramebufferTarget::Read => state.read_framebuffer = framebuffer,
        }
    }

    pub(super) fn read_pixels(
        &self,
        area: ScissorBox,
        format: PixelFormat,
        data_type: ComponentType,
    ) -> WgpuPixelRead {
        let mut state = self.state.write().unwrap();
        let is_depth = format == PixelFormat::DepthComponent;
        let source = if is_depth {
            state.read_target().depth.clone()
        } else {
            state.read_target().color.first().cloned()
        };
        let source = source.expect("Cannot read from a render target without attachments");
        let encoder = state.encoder(&self.device);
        let source = if is_depth && source.texture.sample_count() > 1 {
            let target = WgpuAttachment {
                texture: self.create_attachment_texture(
                    source.texture.format(),
                    source.width(),
                    source.height(),
                    1,
                ),
                level: 0,
                layer: 0,
            };
            self.blitter.blit(
                &self.device,
                encoder,
                Blit::DepthMultisampled,
                &source.view(),
                BlitTarget::new(&target, &target.view()),
            );
            target
        } else {
            self.resolve(encoder, &source)
        };

        let all = ScissorBox::new_at_origo(source.width(), source.height());
        let source_area = if is_depth {
            all
        } else {
            area.intersection(all)
        };
        let source_format = source.texture.format();
        let bytes_per_row = bytes_per_row(source_area.width, source_format);
        let size = bytes_per_row as u64 * source_area.height as u64;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: size.max(wgpu::COPY_BUFFER_ALIGNMENT),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        if size > 0 {
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &source.texture,
                    mip_level: source.level,
                    origin: wgpu::Origin3d {
                        x: source_area.x as u32,
                        y: source_area.y as u32,
                        z: source.layer,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(bytes_per_row),
                        rows_per_image: None,
                    },
                },
                wgpu::Extent3d {
                    width: source_area.width,
                    height: source_area.height,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.submit_state(&mut state);
        let mapped = Arc::new(AtomicBool::new(false));
        buffer.map_async(wgpu::MapMode::Read, .., {
            let mapped = mapped.clone();
            move |result| mapped.store(result.is_ok(), Ordering::Release)
        });
        WgpuPixelRead {
            buffer,
            mapped,
            area,
            format,
            data_type,
            source_area,
            source_format,
        }
    }

    pub(super) fn get_pixels(&self, read: &WgpuPixelRead) -> Option<Vec<u8>> {
        self.device
            .poll(wgpu::PollType::Poll)
            .expect("Failed reading from the GPU");
        read.mapped.load(Ordering::Acquire).then(|| read.pixels())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn wait_for_pixels(&self, read: &WgpuPixelRead) -> Vec<u8> {
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("Failed reading from the GPU");
        if !read.mapped.load(Ordering::Acquire) {
            panic!("Failed reading from the GPU");
        }
        read.pixels()
    }

    pub(super) fn blit_framebuffer(&self, target_width: u32, target_height: u32, mask: ClearMask) {
        let mut state = self.state.write().unwrap();
        let source = state.read_target().clone();
        let target = state.draw_target().clone();
        let encoder = state.encoder(&self.device);
        let viewport = Some((target_width, target_height));
        if mask.color {
            let source = self.resolve(encoder, &source.color[0]);
            for target in &target.color {
                self.blitter.blit(
                    &self.device,
                    encoder,
                    Blit::Copy,
                    &source.view(),
                    BlitTarget {
                        viewport,
                        ..BlitTarget::new(target, &target.view())
                    },
                );
            }
        }
        if let (true, Some(source), Some(target)) = (mask.depth, &source.depth, &target.depth) {
            let blit = if source.texture.sample_count() > 1 {
                Blit::DepthMultisampled
            } else {
                Blit::Depth
            };
            self.blitter.blit(
                &self.device,
                encoder,
                blit,
                &source.view(),
                BlitTarget {
                    viewport,
                    ..BlitTarget::new(target, &target.view())
                },
            );
        }
    }

    pub(super) fn create_program(
        &self,
        vertex_shader_source: &str,
        fragment_shader_source: &str,
    ) -> Result<CompiledProgram, CoreError> {
        let shader = shader::compile(vertex_shader_source, fragment_shader_source)?;
        let create_module = |source| {
            self.device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: None,
                    source,
                })
        };
        Ok(CompiledProgram {
            program: Program::Wgpu(WgpuProgram(Arc::new(ProgramData {
                vertex: create_module(shader.vertex),
                fragment: create_module(shader.fragment),
                uniform_blocks: shader.uniform_blocks,
                textures: shader.textures,
                output_locations: shader.output_locations,
                uniforms: RwLock::new(Uniforms {
                    globals: vec![0; shader.globals_size as usize],
                    blocks: HashMap::new(),
                    texture_units: HashMap::new(),
                }),
                pipelines: RwLock::new(HashMap::new()),
            }))),
            attributes: shader.attributes,
            uniforms: shader
                .uniforms
                .into_iter()
                .map(|(name, location)| (name, UniformLocation::Wgpu(location)))
                .collect(),
        })
    }

    pub(super) fn use_program(&self, program: Option<&WgpuProgram>) {
        self.state.write().unwrap().program = program.cloned();
    }

    pub(super) fn use_uniform_block(
        &self,
        program: &WgpuProgram,
        name: &str,
        buffer: &wgpu::Buffer,
    ) {
        let binding = *program.0.uniform_blocks.get(name).unwrap_or_else(|| {
            panic!("the uniform block {name} is sent to the shader but not defined")
        });
        let mut uniforms = program.0.uniforms.write().unwrap();
        uniforms.blocks.insert(binding, buffer.clone());
    }

    pub(super) fn use_attribute_buffer(
        &self,
        location: u32,
        buffer: &wgpu::Buffer,
        data_type: ComponentType,
        size: u32,
        normalized: bool,
        step_mode: wgpu::VertexStepMode,
    ) {
        let mut state = self.state.write().unwrap();
        state.attributes.retain(|a| a.location != location);
        state.attributes.push(Attribute {
            location,
            buffer: buffer.clone(),
            format: vertex_format(data_type, size, normalized),
            step_mode,
        });
    }

    pub(super) fn clear_vertex_attributes(&self) {
        self.state.write().unwrap().attributes.clear();
    }

    pub(super) fn use_uniform(&self, location: &WgpuUniformLocation, data: UniformData<'_>) {
        let WgpuUniformLocation::Value { offset, size } = location else {
            panic!("a value is sent to a uniform that is a texture");
        };
        // The number of components in each column and the number of components from one column to the next.
        let (bytes, components, stride) = match data {
            UniformData::UInt(v) => (as_bytes(v), 1, 4),
            UniformData::UVec2(v) => (as_bytes(v), 2, 4),
            UniformData::UVec3(v) => (as_bytes(v), 3, 4),
            UniformData::UVec4(v) => (as_bytes(v), 4, 4),
            UniformData::Int(v) => (as_bytes(v), 1, 4),
            UniformData::IVec2(v) => (as_bytes(v), 2, 4),
            UniformData::IVec3(v) => (as_bytes(v), 3, 4),
            UniformData::IVec4(v) => (as_bytes(v), 4, 4),
            UniformData::Float(v) => (as_bytes(v), 1, 4),
            UniformData::Vec2(v) => (as_bytes(v), 2, 4),
            UniformData::Vec3(v) => (as_bytes(v), 3, 4),
            UniformData::Vec4(v) => (as_bytes(v), 4, 4),
            UniformData::Mat2(v) => (as_bytes(v), 2, 2),
            UniformData::Mat3(v) => (as_bytes(v), 3, 4),
            UniformData::Mat4(v) => (as_bytes(v), 4, 4),
        };
        let state = self.state.read().unwrap();
        let globals = &mut state.current_program().0.uniforms.write().unwrap().globals;
        let uniform = &mut globals[*offset as usize..(offset + size) as usize];
        for (output, column) in uniform
            .chunks_mut(4 * stride)
            .zip(bytes.chunks(4 * components))
        {
            let length = column.len().min(output.len());
            output[..length].copy_from_slice(&column[..length]);
        }
    }

    pub(super) fn set_scissor(&self, scissor_box: ScissorBox) {
        self.state.write().unwrap().scissor =
            (scissor_box.width > 0 && scissor_box.height > 0).then_some(scissor_box);
    }

    pub(super) fn clear(&self, clear_state: ClearState) {
        let mut state = self.state.write().unwrap();
        self.count_command(&mut state);
        let Some(scissor) = state.clipped_scissor() else {
            return;
        };
        let target = state.draw_target().clone();
        let attachment = target.color.first().or(target.depth.as_ref());
        let clears_everything =
            attachment.is_some_and(|a| scissor == (0, 0, a.width(), a.height()));
        let ClearState {
            red,
            green,
            blue,
            alpha,
            depth,
        } = clear_state;
        let clears_no_color = [red, green, blue, alpha].iter().all(|c| c.is_none());
        let color = wgpu::Color {
            r: red.unwrap_or(0.0) as f64,
            g: green.unwrap_or(0.0) as f64,
            b: blue.unwrap_or(0.0) as f64,
            a: alpha.unwrap_or(1.0) as f64,
        };
        let color_writes = color_writes(
            red.is_some(),
            green.is_some(),
            blue.is_some(),
            alpha.is_some(),
        );
        if clears_everything && (clears_no_color || color_writes == wgpu::ColorWrites::ALL) {
            let color_load = if clears_no_color {
                wgpu::LoadOp::Load
            } else {
                wgpu::LoadOp::Clear(color)
            };
            let depth_load = match depth {
                Some(depth) => wgpu::LoadOp::Clear(depth),
                None => wgpu::LoadOp::Load,
            };
            state.begin_pass(&self.device, color_load, depth_load);
        } else {
            let pass = state.begin_pass(&self.device, wgpu::LoadOp::Load, wgpu::LoadOp::Load);
            let (x, y, width, height) = scissor;
            pass.set_scissor_rect(x, y, width, height);
            self.blitter
                .clear(&self.device, pass, &target, color, color_writes, depth);
            state.pass = None;
        }
    }

    pub(super) unsafe fn draw(&self, draw_call: DrawCall<'_>) {
        let mut state = self.state.write().unwrap();
        self.count_command(&mut state);
        let DrawCall {
            render_states,
            viewport,
            primitive,
            indices,
            first,
            count,
            instance_count,
        } = draw_call;
        let Some((x, y, width, height)) = state.clipped_scissor() else {
            return;
        };
        if count == 0
            || instance_count == Some(0)
            || viewport.width == 0
            || viewport.height == 0
            || render_states.cull == Cull::FrontAndBack
        {
            return;
        }

        let program = state.current_program().clone();
        let globals_offset = self.push_globals(&mut state, &program);
        let (bindings, bind_group_layout, bind_group) = self.create_bind_group(&state, &program);
        let index_format = wgpu::IndexFormat::Uint32;
        let pipeline = self.pipeline(
            &state,
            &program,
            render_states,
            primitive,
            indices.map(|_| index_format),
            bindings,
            &bind_group_layout,
        );

        let state = &mut *state;
        if state.pass.is_none() {
            state.begin_pass(&self.device, wgpu::LoadOp::Load, wgpu::LoadOp::Load);
        }
        let pass = state.pass.as_mut().unwrap();
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, globals_offset.as_slice());
        pass.set_viewport(
            viewport.x as f32,
            viewport.y as f32,
            viewport.width as f32,
            viewport.height as f32,
            0.0,
            1.0,
        );
        pass.set_scissor_rect(x, y, width, height);
        for (slot, attribute) in state.attributes.iter().enumerate() {
            pass.set_vertex_buffer(slot as u32, attribute.buffer.slice(..));
        }
        let instances = 0..instance_count.unwrap_or(1);
        if let Some((buffer, _)) = indices {
            pass.set_index_buffer(buffer.wgpu().slice(..), index_format);
            pass.draw_indexed(first..first + count, 0, instances);
        } else {
            pass.draw(first..first + count, instances);
        }
    }

    /// Adds the current globals of the program to the globals buffer and returns the offset,
    /// or `None` if the program does not have any globals.
    fn push_globals(&self, state: &mut State, program: &WgpuProgram) -> Option<u32> {
        let globals = &program.0.uniforms.read().unwrap().globals;
        if globals.is_empty() {
            return None;
        }
        let alignment = self.device.limits().min_uniform_buffer_offset_alignment as usize;
        let mut offset = state.globals.len().next_multiple_of(alignment);
        if (offset + globals.len()) as u64 > GLOBALS_BUFFER_SIZE {
            self.submit_state(state);
            offset = 0;
        }
        state.globals.resize(offset, 0);
        state.globals.extend_from_slice(globals);
        Some(offset as u32)
    }

    fn create_bind_group(
        &self,
        state: &State,
        program: &WgpuProgram,
    ) -> (
        Vec<wgpu::BindGroupLayoutEntry>,
        wgpu::BindGroupLayout,
        wgpu::BindGroup,
    ) {
        let uniforms = program.0.uniforms.read().unwrap();
        let mut buffers = Vec::new();
        if let Some(size) = wgpu::BufferSize::new(uniforms.globals.len() as u64) {
            let binding = wgpu::BufferBinding {
                buffer: &self.globals_buffer,
                offset: 0,
                size: Some(size),
            };
            buffers.push((shader::GLOBALS_BINDING, true, binding));
        }
        for (name, binding) in &program.0.uniform_blocks {
            let buffer = uniforms.blocks.get(binding).unwrap_or_else(|| {
                panic!("the uniform block {name} is used in the shader but never set")
            });
            buffers.push((*binding, false, buffer.as_entire_buffer_binding()));
        }
        let textures = program
            .0
            .textures
            .iter()
            .map(|(binding, dimension)| {
                let texture = uniforms
                    .texture_units
                    .get(binding)
                    .and_then(|unit| state.textures.get(unit))
                    .expect("a texture is used in the shader but never set");
                let view = texture.texture.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(*dimension),
                    ..Default::default()
                });
                let sampler = texture.sampler.read().unwrap().clone();
                let filterable = self.is_filterable(texture.texture.format());
                (*binding, *dimension, view, sampler, filterable)
            })
            .collect::<Vec<_>>();

        let layout_entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let mut layout_entries = Vec::new();
        let mut entries = Vec::new();
        for (binding, has_dynamic_offset, buffer) in buffers {
            layout_entries.push(layout_entry(
                binding,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset,
                    min_binding_size: None,
                },
            ));
            entries.push(wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::Buffer(buffer),
            });
        }
        for (binding, view_dimension, view, sampler, filterable) in &textures {
            layout_entries.push(layout_entry(
                *binding,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float {
                        filterable: *filterable,
                    },
                    view_dimension: *view_dimension,
                    multisampled: false,
                },
            ));
            entries.push(wgpu::BindGroupEntry {
                binding: *binding,
                resource: wgpu::BindingResource::TextureView(view),
            });
            layout_entries.push(layout_entry(
                binding + 1,
                wgpu::BindingType::Sampler(if *filterable {
                    wgpu::SamplerBindingType::Filtering
                } else {
                    wgpu::SamplerBindingType::NonFiltering
                }),
            ));
            entries.push(wgpu::BindGroupEntry {
                binding: binding + 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            });
        }
        let layout = self
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: None,
                entries: &layout_entries,
            });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &entries,
        });
        (layout_entries, layout, bind_group)
    }

    fn pipeline(
        &self,
        state: &State,
        program: &WgpuProgram,
        render_states: RenderStates,
        primitive: Primitive,
        index_format: Option<wgpu::IndexFormat>,
        bindings: Vec<wgpu::BindGroupLayoutEntry>,
        bind_group_layout: &wgpu::BindGroupLayout,
    ) -> wgpu::RenderPipeline {
        let topology = match primitive {
            Primitive::Points => wgpu::PrimitiveTopology::PointList,
            Primitive::Lines => wgpu::PrimitiveTopology::LineList,
            Primitive::LineStrip => wgpu::PrimitiveTopology::LineStrip,
            Primitive::Triangles => wgpu::PrimitiveTopology::TriangleList,
            Primitive::TriangleStrip => wgpu::PrimitiveTopology::TriangleStrip,
        };
        let mask = render_states.write_mask;
        let target = state.draw_target();
        let key = PipelineKey {
            topology,
            strip_index_format: index_format.filter(|_| topology.is_strip()),
            cull_mode: match render_states.cull {
                Cull::None | Cull::FrontAndBack => None,
                Cull::Back => Some(wgpu::Face::Back),
                Cull::Front => Some(wgpu::Face::Front),
            },
            depth_compare: depth_test_to_wgpu(render_states.depth_test),
            depth_write: mask.depth,
            blend: blend_to_wgpu(render_states.blend),
            color_writes: color_writes(mask.red, mask.green, mask.blue, mask.alpha),
            color_formats: target.color.iter().map(|a| a.texture.format()).collect(),
            depth_format: target.depth.as_ref().map(|a| a.texture.format()),
            sample_count: target.sample_count(),
            attributes: state
                .attributes
                .iter()
                .map(|a| (a.location, a.format, a.step_mode))
                .collect(),
            bindings,
        };
        let mut pipelines = program.0.pipelines.write().unwrap();
        pipelines
            .entry(key)
            .or_insert_with_key(|key| self.create_pipeline(program, key, bind_group_layout))
            .clone()
    }

    fn create_pipeline(
        &self,
        program: &WgpuProgram,
        key: &PipelineKey,
        bind_group_layout: &wgpu::BindGroupLayout,
    ) -> wgpu::RenderPipeline {
        let layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                bind_group_layouts: &[Some(bind_group_layout)],
                ..Default::default()
            });
        let targets = key
            .color_formats
            .iter()
            .enumerate()
            .map(|(location, format)| {
                Some(wgpu::ColorTargetState {
                    format: *format,
                    blend: key.blend,
                    write_mask: if program.0.output_locations.contains(&(location as u32)) {
                        key.color_writes
                    } else {
                        wgpu::ColorWrites::empty()
                    },
                })
            })
            .collect::<Vec<_>>();
        let attributes = key
            .attributes
            .iter()
            .map(|(shader_location, format, _)| {
                [wgpu::VertexAttribute {
                    format: *format,
                    offset: 0,
                    shader_location: *shader_location,
                }]
            })
            .collect::<Vec<_>>();
        let buffers = key
            .attributes
            .iter()
            .zip(&attributes)
            .map(
                |((_, format, step_mode), attributes)| wgpu::VertexBufferLayout {
                    array_stride: format.size(),
                    step_mode: *step_mode,
                    attributes,
                },
            )
            .collect::<Vec<_>>();
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &program.0.vertex,
                    entry_point: None,
                    compilation_options: Default::default(),
                    buffers: &buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology: key.topology,
                    strip_index_format: key.strip_index_format,
                    // Everything is rendered upside down
                    front_face: wgpu::FrontFace::Cw,
                    cull_mode: key.cull_mode,
                    ..Default::default()
                },
                depth_stencil: key.depth_format.map(|format| wgpu::DepthStencilState {
                    format,
                    depth_write_enabled: Some(key.depth_write),
                    depth_compare: Some(key.depth_compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: key.sample_count,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &program.0.fragment,
                    entry_point: None,
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                multiview_mask: None,
                cache: None,
            })
    }

    pub(super) fn max_samples(&self) -> u32 {
        4
    }
}

impl State {
    fn current_program(&self) -> &WgpuProgram {
        self.program
            .as_ref()
            .expect("a program must be in use to send uniforms and draw")
    }
}

impl WgpuFramebuffer {
    fn sample_count(&self) -> u32 {
        self.color
            .first()
            .or(self.depth.as_ref())
            .map_or(1, |a| a.texture.sample_count())
    }
}

fn as_bytes<T: Copy>(values: &[T]) -> &[u8] {
    unsafe {
        std::slice::from_raw_parts(values.as_ptr() as *const u8, std::mem::size_of_val(values))
    }
}

fn texture_format_to_wgpu(format: TextureFormat) -> wgpu::TextureFormat {
    match format {
        TextureFormat::R8 => wgpu::TextureFormat::R8Unorm,
        TextureFormat::Rg8 => wgpu::TextureFormat::Rg8Unorm,
        // There are no formats with three channels, so an alpha channel is added
        TextureFormat::Rgb8 | TextureFormat::Rgba8 => wgpu::TextureFormat::Rgba8Unorm,
        TextureFormat::R16F => wgpu::TextureFormat::R16Float,
        TextureFormat::Rg16F => wgpu::TextureFormat::Rg16Float,
        TextureFormat::Rgb16F | TextureFormat::Rgba16F => wgpu::TextureFormat::Rgba16Float,
        TextureFormat::R32F => wgpu::TextureFormat::R32Float,
        TextureFormat::Rg32F => wgpu::TextureFormat::Rg32Float,
        TextureFormat::Rgb32F | TextureFormat::Rgba32F => wgpu::TextureFormat::Rgba32Float,
        TextureFormat::Depth16 => wgpu::TextureFormat::Depth16Unorm,
        // It is not possible to read from a 24 bit depth texture
        TextureFormat::Depth24 | TextureFormat::Depth32F => wgpu::TextureFormat::Depth32Float,
    }
}

/// Adds an opaque alpha channel to texture data with three channels.
fn add_alpha(format: TextureFormat, data: &[u8]) -> Cow<'_, [u8]> {
    let alpha: &[u8] = match format {
        TextureFormat::Rgb8 => &[u8::MAX],
        TextureFormat::Rgb16F => &crate::core::f16::ONE.to_ne_bytes(),
        TextureFormat::Rgb32F => &1.0f32.to_ne_bytes(),
        _ => return Cow::Borrowed(data),
    };
    Cow::Owned(
        data.chunks_exact(3 * alpha.len())
            .flat_map(|pixel| pixel.iter().chain(alpha))
            .copied()
            .collect(),
    )
}

fn bytes_per_pixel(format: wgpu::TextureFormat) -> u32 {
    format
        .block_copy_size(None)
        .expect("Reading from this texture format is not supported")
}

/// The number of bytes in each row when copying a texture of the given width to a buffer.
fn bytes_per_row(width: u32, format: wgpu::TextureFormat) -> u32 {
    (width * bytes_per_pixel(format)).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
}

fn decode_pixel(format: wgpu::TextureFormat, data: &[u8]) -> [f32; 4] {
    let bytes_per_component = match format {
        wgpu::TextureFormat::R8Unorm
        | wgpu::TextureFormat::Rg8Unorm
        | wgpu::TextureFormat::Rgba8Unorm => 1,
        wgpu::TextureFormat::R16Float
        | wgpu::TextureFormat::Rg16Float
        | wgpu::TextureFormat::Rgba16Float
        | wgpu::TextureFormat::Depth16Unorm => 2,
        wgpu::TextureFormat::R32Float
        | wgpu::TextureFormat::Rg32Float
        | wgpu::TextureFormat::Rgba32Float
        | wgpu::TextureFormat::Depth32Float => 4,
        _ => panic!("Reading from a texture with format {format:?} is not supported"),
    };
    let mut color = [0.0, 0.0, 0.0, 1.0];
    for (output, value) in color.iter_mut().zip(data.chunks_exact(bytes_per_component)) {
        *output = match *value {
            [a] => a as f32 / u8::MAX as f32,
            [a, b] if format == wgpu::TextureFormat::Depth16Unorm => {
                u16::from_ne_bytes([a, b]) as f32 / u16::MAX as f32
            }
            [a, b] => crate::core::f16::from_ne_bytes([a, b]).to_f32(),
            [a, b, c, d] => f32::from_ne_bytes([a, b, c, d]),
            _ => unreachable!(),
        };
    }
    color
}

fn vertex_format(data_type: ComponentType, size: u32, normalized: bool) -> wgpu::VertexFormat {
    use wgpu::VertexFormat::*;
    match (data_type, size, normalized) {
        (ComponentType::U8, 4, false) => Uint8x4,
        (ComponentType::U8, 4, true) => Unorm8x4,
        (ComponentType::I8, 4, false) => Sint8x4,
        (ComponentType::I8, 4, true) => Snorm8x4,
        (ComponentType::U16, 2, false) => Uint16x2,
        (ComponentType::U16, 2, true) => Unorm16x2,
        (ComponentType::U16, 4, false) => Uint16x4,
        (ComponentType::U16, 4, true) => Unorm16x4,
        (ComponentType::I16, 2, false) => Sint16x2,
        (ComponentType::I16, 2, true) => Snorm16x2,
        (ComponentType::I16, 4, false) => Sint16x4,
        (ComponentType::I16, 4, true) => Snorm16x4,
        (ComponentType::U32, 1, false) => Uint32,
        (ComponentType::U32, 2, false) => Uint32x2,
        (ComponentType::U32, 3, false) => Uint32x3,
        (ComponentType::U32, 4, false) => Uint32x4,
        (ComponentType::I32, 1, false) => Sint32,
        (ComponentType::I32, 2, false) => Sint32x2,
        (ComponentType::I32, 3, false) => Sint32x3,
        (ComponentType::I32, 4, false) => Sint32x4,
        (ComponentType::F16, 2, _) => Float16x2,
        (ComponentType::F16, 4, _) => Float16x4,
        (ComponentType::F32, 1, _) => Float32,
        (ComponentType::F32, 2, _) => Float32x2,
        (ComponentType::F32, 3, _) => Float32x3,
        (ComponentType::F32, 4, _) => Float32x4,
        _ => panic!(
            "Vertex attributes with {size} components of type {data_type:?} are not supported by the wgpu backend, the size must be a multiple of 4 bytes"
        ),
    }
}

fn wrapping_to_wgpu(wrapping: Wrapping) -> wgpu::AddressMode {
    match wrapping {
        Wrapping::Repeat => wgpu::AddressMode::Repeat,
        Wrapping::MirroredRepeat => wgpu::AddressMode::MirrorRepeat,
        Wrapping::ClampToEdge => wgpu::AddressMode::ClampToEdge,
    }
}

fn depth_test_to_wgpu(depth_test: DepthTest) -> wgpu::CompareFunction {
    match depth_test {
        DepthTest::Never => wgpu::CompareFunction::Never,
        DepthTest::Less => wgpu::CompareFunction::Less,
        DepthTest::Equal => wgpu::CompareFunction::Equal,
        DepthTest::LessOrEqual => wgpu::CompareFunction::LessEqual,
        DepthTest::Greater => wgpu::CompareFunction::Greater,
        DepthTest::NotEqual => wgpu::CompareFunction::NotEqual,
        DepthTest::GreaterOrEqual => wgpu::CompareFunction::GreaterEqual,
        DepthTest::Always => wgpu::CompareFunction::Always,
    }
}

fn color_writes(red: bool, green: bool, blue: bool, alpha: bool) -> wgpu::ColorWrites {
    let mut writes = wgpu::ColorWrites::empty();
    writes.set(wgpu::ColorWrites::RED, red);
    writes.set(wgpu::ColorWrites::GREEN, green);
    writes.set(wgpu::ColorWrites::BLUE, blue);
    writes.set(wgpu::ColorWrites::ALPHA, alpha);
    writes
}

fn blend_to_wgpu(blend: Blend) -> Option<wgpu::BlendState> {
    let Blend::Enabled {
        source_rgb_multiplier,
        source_alpha_multiplier,
        destination_rgb_multiplier,
        destination_alpha_multiplier,
        rgb_equation,
        alpha_equation,
    } = blend
    else {
        return None;
    };
    Some(wgpu::BlendState {
        color: blend_component(
            source_rgb_multiplier,
            destination_rgb_multiplier,
            rgb_equation,
        ),
        alpha: blend_component(
            source_alpha_multiplier,
            destination_alpha_multiplier,
            alpha_equation,
        ),
    })
}

fn blend_component(
    source: BlendMultiplierType,
    destination: BlendMultiplierType,
    equation: BlendEquationType,
) -> wgpu::BlendComponent {
    let factor = |multiplier| match (equation, multiplier) {
        // The multipliers are not used
        (BlendEquationType::Min | BlendEquationType::Max, _) => wgpu::BlendFactor::One,
        (_, BlendMultiplierType::Zero) => wgpu::BlendFactor::Zero,
        (_, BlendMultiplierType::One) => wgpu::BlendFactor::One,
        (_, BlendMultiplierType::SrcColor) => wgpu::BlendFactor::Src,
        (_, BlendMultiplierType::OneMinusSrcColor) => wgpu::BlendFactor::OneMinusSrc,
        (_, BlendMultiplierType::DstColor) => wgpu::BlendFactor::Dst,
        (_, BlendMultiplierType::OneMinusDstColor) => wgpu::BlendFactor::OneMinusDst,
        (_, BlendMultiplierType::SrcAlpha) => wgpu::BlendFactor::SrcAlpha,
        (_, BlendMultiplierType::OneMinusSrcAlpha) => wgpu::BlendFactor::OneMinusSrcAlpha,
        (_, BlendMultiplierType::DstAlpha) => wgpu::BlendFactor::DstAlpha,
        (_, BlendMultiplierType::OneMinusDstAlpha) => wgpu::BlendFactor::OneMinusDstAlpha,
        (_, BlendMultiplierType::SrcAlphaSaturate) => wgpu::BlendFactor::SrcAlphaSaturated,
    };
    wgpu::BlendComponent {
        src_factor: factor(source),
        dst_factor: factor(destination),
        operation: match equation {
            BlendEquationType::Add => wgpu::BlendOperation::Add,
            BlendEquationType::Subtract => wgpu::BlendOperation::Subtract,
            BlendEquationType::ReverseSubtract => wgpu::BlendOperation::ReverseSubtract,
            BlendEquationType::Min => wgpu::BlendOperation::Min,
            BlendEquationType::Max => wgpu::BlendOperation::Max,
        },
    }
}

#[cfg(test)]
mod tests {
    use crate::core::*;

    const SIZE: u32 = 4;

    const FULL_SCREEN: &str = "
        out vec2 uv;
        void main() {
            uv = 2.0 * vec2(gl_VertexID & 1, gl_VertexID / 2);
            gl_Position = vec4(2.0 * uv - 1.0, 0.0, 1.0);
        }";

    const RED: [u8; 4] = [255, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const BLACK: [u8; 4] = [0, 0, 0, 255];

    /// Returns `None` if there is no GPU available.
    fn context() -> Option<Context> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .ok();
        if adapter.is_none() && std::env::var_os("CI").is_some() {
            panic!("no GPU available to run the tests on");
        }
        let adapter = adapter?;
        let (device, queue) = pollster::block_on(
            adapter.request_device(&super::WgpuContext::device_descriptor(&adapter)),
        )
        .unwrap();
        Some(Context::from_wgpu_context(super::WgpuContext::new(
            device, queue,
        )))
    }

    fn texture(context: &Context) -> Texture2D {
        let interpolation = Interpolation::Nearest;
        let wrapping = Wrapping::ClampToEdge;
        Texture2D::new_empty::<[u8; 4]>(
            context,
            SIZE,
            SIZE,
            interpolation,
            interpolation,
            None,
            wrapping,
            wrapping,
        )
    }

    fn viewport() -> Viewport {
        Viewport::new_at_origo(SIZE, SIZE)
    }

    /// Runs the given fragment shader for all pixels.
    fn render(
        context: &Context,
        fragment_shader: &str,
        uniforms: impl Fn(&Program),
    ) -> Vec<[u8; 4]> {
        let program = Program::from_source(context, FULL_SCREEN, fragment_shader).unwrap();
        let target = texture(context);
        target
            .as_color_target(None)
            .clear(ClearState::default())
            .write::<CoreError>(|| {
                uniforms(&program);
                full_screen_draw(&program, RenderStates::default(), viewport());
                Ok(())
            })
            .unwrap()
            .read()
            .wait()
    }

    #[test]
    fn position_and_depth_follow_opengl() {
        let Some(context) = context() else { return };
        let program = Program::from_source(
            &context,
            "in vec3 position; void main() { gl_Position = vec4(position, 1.0); }",
            "uniform vec4 color; out vec4 result; void main() { result = color; }",
        )
        .unwrap();
        let color = texture(&context);
        let depth = DepthTexture2D::new::<f32>(
            &context,
            SIZE,
            SIZE,
            Wrapping::ClampToEdge,
            Wrapping::ClampToEdge,
        );
        let target = RenderTarget::new(color.as_color_target(None), depth.as_depth_target());
        // Covers the lower half of the screen, counter clockwise
        let draw = |z: f32, color: Vec4| {
            let positions = [
                vec3(-1.0, -1.0, z),
                vec3(1.0, -1.0, z),
                vec3(1.0, 0.0, z),
                vec3(-1.0, -1.0, z),
                vec3(1.0, 0.0, z),
                vec3(-1.0, 0.0, z),
            ];
            let positions = VertexBuffer::new_with_data(&context, &positions);
            program.use_vertex_attribute("position", &positions);
            program.use_uniform("color", color);
            let render_states = RenderStates {
                cull: Cull::Back,
                ..Default::default()
            };
            program.draw_arrays(render_states, viewport(), 6);
        };
        target.clear(ClearState::default());
        target
            .write::<CoreError>(|| {
                draw(-0.5, vec4(1.0, 0.0, 0.0, 1.0));
                draw(0.5, vec4(0.0, 1.0, 0.0, 1.0));
                Ok(())
            })
            .unwrap();

        let half = (SIZE * SIZE / 2) as usize;
        let color: Vec<[u8; 4]> = target.read_color().wait();
        assert_eq!(color[..half], vec![BLACK; half]);
        assert_eq!(color[half..], vec![RED; half]);
        let depth = target.read_depth().wait();
        assert_eq!(depth[..half], vec![1.0; half]);
        assert_eq!(depth[half..], vec![0.25; half]);
    }

    #[test]
    fn new_screen_is_cleared() {
        let Some(context) = context() else { return };
        context.wgpu().unwrap().resize_screen(SIZE, SIZE, 1);
        let screen = RenderTarget::screen(&context, SIZE, SIZE);
        let pixels = (SIZE * SIZE) as usize;
        assert_eq!(screen.read_color::<[u8; 4]>().wait(), vec![BLACK; pixels]);
        assert_eq!(screen.read_depth().wait(), vec![1.0; pixels]);
    }

    #[test]
    fn textures_keep_their_orientation() {
        let Some(context) = context() else { return };
        let data = (0..SIZE * SIZE)
            .map(|i| [i as u8 * 10, 0, 0, 255])
            .collect::<Vec<_>>();
        let image = texture(&context);
        image.fill(&data);
        let result = render(
            &context,
            "uniform sampler2D image;
            in vec2 uv;
            layout (location = 0) out vec4 color;
            vec4 sample_image(sampler2D s, vec2 p) { return texture(s, p); }
            void main() { color = sample_image(image, uv); }",
            |program| program.use_texture("image", &image),
        );
        assert_eq!(result, data);
    }

    #[test]
    fn textures_can_be_filled_partially() {
        let Some(context) = context() else { return };
        let image = texture(&context);
        image.fill(&[BLACK; (SIZE * SIZE) as usize]);
        let scissor_box = ScissorBox {
            x: 1,
            y: 0,
            width: 1,
            height: 2,
        };
        image.fill_partially(scissor_box, &[RED, GREEN]);

        let target = image.as_color_target(None);
        assert_eq!(
            target.read_partially::<[u8; 4]>(scissor_box).wait(),
            [RED, GREEN]
        );
        // The last two rows of the image are the bottom rows
        let pixels: Vec<[u8; 4]> = target.read().wait();
        assert_eq!(pixels[..8], [BLACK; 8]);
        assert_eq!(pixels[8..12], [BLACK, RED, BLACK, BLACK]);
        assert_eq!(pixels[12..], [BLACK, GREEN, BLACK, BLACK]);
    }

    #[test]
    fn uniforms_have_the_expected_layout() {
        let Some(context) = context() else { return };
        let result = render(
            &context,
            "
            #define ENABLED
            uniform float a[3];
            #ifdef ENABLED
            uniform mat3 b;
            #else
            uniform sampler2D b;
            #endif
            uniform vec3 c[2]; // A comment; with a semicolon
            uniform mat2 d;
            out vec4 color;
            void main() {
                bool correct = a[0] == 1.0 && a[2] == 3.0 && b[1] == vec3(4.0, 5.0, 6.0)
                    && c[1] == vec3(4.0, 5.0, 6.0) && d * vec2(1.0, 0.0) == vec2(1.0, 2.0);
                color = correct ? vec4(0.0, 1.0, 0.0, 1.0) : vec4(1.0, 0.0, 0.0, 1.0);
            }",
            |program| {
                program.use_uniform_array("a", &[1.0, 2.0, 3.0]);
                program.use_uniform("b", Mat3::new(1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0));
                program.use_uniform_array("c", &[vec3(1.0, 2.0, 3.0), vec3(4.0, 5.0, 6.0)]);
                program.use_uniform("d", Mat2::new(1.0, 2.0, 3.0, 4.0));
            },
        );
        assert_eq!(result, vec![GREEN; result.len()]);
    }

    #[test]
    fn clear_only_affects_the_given_part_and_channels() {
        let Some(context) = context() else { return };
        let texture = texture(&context);
        let target = texture.as_color_target(None);
        target.clear(ClearState::color(0.0, 1.0, 0.0, 1.0));
        let bottom_left = ScissorBox::new_at_origo(1, 1);
        target.clear_partially(bottom_left, ClearState::color(1.0, 0.0, 0.0, 1.0));
        let pixels: Vec<[u8; 4]> = target.read().wait();
        let bottom_left = (SIZE * (SIZE - 1)) as usize;
        assert_eq!(pixels[bottom_left], RED);
        assert_eq!(pixels.iter().filter(|p| **p == GREEN).count(), 15);

        target.clear(ClearState {
            green: Some(0.0),
            blue: Some(1.0),
            ..ClearState::none()
        });
        let pixels: Vec<[u8; 4]> = target.read().wait();
        assert_eq!(pixels[bottom_left], [255, 0, 255, 255]);
        assert_eq!(pixels[0], BLUE);
    }

    #[test]
    fn buffers_can_be_updated_between_draws() {
        let Some(context) = context() else { return };
        let program = Program::from_source(
            &context,
            "in vec3 position; void main() { gl_Position = vec4(position, 1.0); }",
            "out vec4 color; void main() { color = vec4(0.25); }",
        )
        .unwrap();
        let triangle = |x: f32| {
            [
                vec3(x, -1.0, 0.0),
                vec3(x + 2.0, -1.0, 0.0),
                vec3(x, 3.0, 0.0),
            ]
        };
        let mut positions = VertexBuffer::new_with_data(&context, &triangle(-1.0));
        let texture = texture(&context);
        let target = texture.as_color_target(None);
        target.clear(ClearState::color(0.0, 0.0, 0.0, 0.0));
        target
            .write::<CoreError>(|| {
                for x in [-1.0, 0.0] {
                    positions.fill_subset(0, &triangle(x));
                    program.use_vertex_attribute("position", &positions);
                    let render_states = RenderStates {
                        blend: Blend::ADD,
                        ..Default::default()
                    };
                    program.draw_arrays(render_states, viewport(), 3);
                }
                Ok(())
            })
            .unwrap();
        // The bottom row where only the right half is covered by both triangles
        let pixels: Vec<[u8; 4]> = target.read().wait();
        assert_eq!(pixels[12], [64; 4]);
        assert_eq!(pixels[14], [128; 4]);
    }

    #[test]
    fn subsets_are_offset_by_number_of_values() {
        let Some(context) = context() else { return };
        let program = Program::from_source(
            &context,
            "in vec3 position; void main() { gl_Position = vec4(position, 1.0); }",
            "out vec4 color; void main() { color = vec4(0.0, 1.0, 0.0, 1.0); }",
        )
        .unwrap();
        // The last three positions cover the screen
        let mut positions = VertexBuffer::new_with_data(&context, &[vec3(0.0, 0.0, 0.0); 4]);
        positions.fill_subset(
            1,
            &[
                vec3(-1.0, -1.0, 0.0),
                vec3(3.0, -1.0, 0.0),
                vec3(-1.0, 3.0, 0.0),
            ],
        );
        // Only the last triangle has an area
        let mut indices = ElementBuffer::new_with_data(&context, &[0u16; 6]);
        indices.fill_subset(3, &[1, 2, 3]);

        let texture = texture(&context);
        let target = texture.as_color_target(None);
        let draw = |first| {
            target
                .clear(ClearState::default())
                .write::<CoreError>(|| {
                    program.use_vertex_attribute("position", &positions);
                    let render_states = RenderStates::default();
                    program.draw_subset_of_elements(render_states, viewport(), &indices, first, 3);
                    Ok(())
                })
                .unwrap()
                .read::<[u8; 4]>()
                .wait()
        };
        let pixels = (SIZE * SIZE) as usize;
        assert_eq!(draw(0), vec![BLACK; pixels]);
        assert_eq!(draw(3), vec![GREEN; pixels]);
    }

    #[test]
    fn multisample_targets_can_be_resolved() {
        let Some(context) = context() else { return };
        let target = ColorTargetMultisample::<[u8; 4]>::new(&context, SIZE, SIZE, 4);
        target.clear(ClearState::color(0.0, 0.0, 1.0, 1.0));
        let texture = target.resolve();
        let pixels: Vec<[u8; 4]> = texture.as_color_target(None).read().wait();
        assert_eq!(pixels, vec![BLUE; pixels.len()]);
    }

    #[test]
    fn rays_hit_the_closest_instance() {
        use crate::renderer::*;
        let Some(context) = context() else { return };
        let square = CpuMesh::square();
        let far = InstancedMesh::new(
            &context,
            &Instances {
                transformations: [-3.0, 0.0]
                    .map(|x| Mat4::from_translation(vec3(x, 0.0, -2.0)))
                    .to_vec(),
                ..Default::default()
            },
            &square,
        );
        let mut near = InstancedMesh::new(
            &context,
            &Instances {
                transformations: [3.0, -3.0, 0.0]
                    .map(|x| Mat4::from_translation(vec3(x, 0.0, 0.0)))
                    .to_vec(),
                ..Default::default()
            },
            &square,
        );
        let intersect = |near: &InstancedMesh| {
            let direction = vec3(0.0, 0.0, -1.0);
            ray_intersect(
                &context,
                vec3(0.0, 0.0, 2.0),
                direction,
                10.0,
                [&far, near],
                Cull::None,
            )
            .unwrap()
            .wait()
        };
        let hit = intersect(&near).unwrap();
        assert_eq!((hit.geometry_id, hit.instance_id), (1, 2));
        assert!(hit.position.distance(vec3(0.0, 0.0, 0.0)) < 0.001);

        near.set_transformation(Mat4::from_translation(vec3(0.0, 10.0, 0.0)));
        let hit = intersect(&near).unwrap();
        assert_eq!((hit.geometry_id, hit.instance_id), (0, 1));
        assert!(hit.position.distance(vec3(0.0, 0.0, -2.0)) < 0.001);
    }

    #[test]
    fn invalid_shaders_return_an_error() {
        let Some(context) = context() else { return };
        let result = Program::from_source(&context, FULL_SCREEN, "void main() { undefined(); }");
        assert!(matches!(
            result,
            Err(CoreError::ShaderCompilation(stage, ..)) if stage == "fragment"
        ));
    }
}
