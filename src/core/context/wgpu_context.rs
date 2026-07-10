use super::*;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

pub struct Pass {
    encoder: wgpu::CommandEncoder,
    render_pass: wgpu::RenderPass<'static>,
}

#[derive(Clone)]
pub struct WgpuContext {
    pub device: Arc<wgpu::Device>,
    pub queue: Arc<wgpu::Queue>,
    pass: Arc<RwLock<Option<Pass>>>,
    /// A cache of programs to avoid recompiling a [Program] every frame.
    programs: Arc<RwLock<HashMap<Vec<u8>, Program<WgpuContext>>>>,
}

fn buffer_usage(target: BufferTarget) -> wgpu::BufferUsages {
    let base = wgpu::BufferUsages::COPY_DST;
    match target {
        BufferTarget::Vertex => base | wgpu::BufferUsages::VERTEX,
        BufferTarget::Element => base | wgpu::BufferUsages::INDEX,
        BufferTarget::Uniform => base | wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_SRC,
    }
}

fn texture_format_to_wgpu(format: TextureFormat) -> wgpu::TextureFormat {
    // wgpu has no 3-channel color formats, so RGB formats are backed by their RGBA counterpart
    // (the data is expanded when written).
    match format {
        TextureFormat::R8 => wgpu::TextureFormat::R8Unorm,
        TextureFormat::Rg8 => wgpu::TextureFormat::Rg8Unorm,
        TextureFormat::Rgb8 | TextureFormat::Rgba8 => wgpu::TextureFormat::Rgba8Unorm,
        TextureFormat::R16F => wgpu::TextureFormat::R16Float,
        TextureFormat::Rg16F => wgpu::TextureFormat::Rg16Float,
        TextureFormat::Rgb16F | TextureFormat::Rgba16F => wgpu::TextureFormat::Rgba16Float,
        TextureFormat::R32F => wgpu::TextureFormat::R32Float,
        TextureFormat::Rg32F => wgpu::TextureFormat::Rg32Float,
        TextureFormat::Rgb32F | TextureFormat::Rgba32F => wgpu::TextureFormat::Rgba32Float,
        TextureFormat::Depth16 => wgpu::TextureFormat::Depth16Unorm,
        TextureFormat::Depth24 => wgpu::TextureFormat::Depth24Plus,
        TextureFormat::Depth32F => wgpu::TextureFormat::Depth32Float,
    }
}

fn create_wgpu_texture(
    device: &wgpu::Device,
    format: TextureFormat,
    width: u32,
    height: u32,
    layers: u32,
    mip_levels: u32,
    dimension: wgpu::TextureDimension,
) -> wgpu::Texture {
    let usage = if format.is_depth() {
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT
    } else {
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT
    };
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: layers.max(1),
        },
        mip_level_count: mip_levels.max(1),
        sample_count: 1,
        dimension,
        format: texture_format_to_wgpu(format),
        usage,
        view_formats: &[],
    })
}

#[allow(clippy::too_many_arguments)]
fn write_wgpu_texture_region(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    format: TextureFormat,
    origin: wgpu::Origin3d,
    width: u32,
    height: u32,
    depth: u32,
    data: &[u8],
) {
    if data.is_empty() {
        return;
    }
    let data = expand_rgb_to_rgba(format, data);
    let channels = if format.channels() == 3 {
        4
    } else {
        format.channels()
    };
    let bytes_per_row = width * channels * format.bytes_per_component();
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin,
            aspect: wgpu::TextureAspect::All,
        },
        &data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(bytes_per_row),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: depth,
        },
    );
}

/// wgpu has no 3-channel formats, so pixel data for RGB formats is expanded to RGBA by appending
/// an opaque alpha component to each texel.
fn expand_rgb_to_rgba(format: TextureFormat, data: &[u8]) -> Cow<'_, [u8]> {
    if format.channels() != 3 {
        return Cow::Borrowed(data);
    }
    let bpc = format.bytes_per_component() as usize;
    let texel = 3 * bpc;
    let alpha: &[u8] = match format {
        TextureFormat::Rgb8 => &[255],
        TextureFormat::Rgb16F => &[0x00, 0x3C], // f16 1.0
        TextureFormat::Rgb32F => &[0x00, 0x00, 0x80, 0x3F], // f32 1.0
        _ => unreachable!(),
    };
    let mut out = Vec::with_capacity(data.len() / 3 * 4);
    for chunk in data.chunks_exact(texel) {
        out.extend_from_slice(chunk);
        out.extend_from_slice(alpha);
    }
    Cow::Owned(out)
}

impl Context for WgpuContext {
    type Buffer = wgpu::Buffer;
    type Texture = wgpu::Texture;
    type Renderbuffer = wgpu::Texture;
    type Framebuffer = wgpu::TextureView;
    type Shader = wgpu::ShaderModule;
    type Program = wgpu::RenderPipeline;
    type VertexArray = ();
    type UniformLocation = ();

    fn program_cache(&self) -> &RwLock<HashMap<Vec<u8>, Program<Self>>> {
        &self.programs
    }

    fn vao(&self) -> Self::VertexArray {}

    fn is_embedded(&self) -> bool {
        todo!()
    }

    fn create_buffer(&self, target: BufferTarget, size_bytes: u32, _dynamic: bool) -> Self::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            // wgpu disallows zero-sized buffers, so allocate at least one alignment unit.
            size: (size_bytes as u64).max(wgpu::COPY_BUFFER_ALIGNMENT),
            usage: buffer_usage(target),
            mapped_at_creation: false,
        })
    }

    fn delete_buffer(&self, _buffer: &Self::Buffer) {
        // No-op: wgpu resources are freed via RAII when the handle is dropped.
    }

    fn write_buffer(&self, buffer: &Self::Buffer, offset_bytes: u32, data: &[u8]) {
        if !data.is_empty() {
            self.queue.write_buffer(buffer, offset_bytes as u64, data);
        }
    }

    unsafe fn bind_buffer(&self, _target: u32, _buffer: Option<&Self::Buffer>) {
        todo!()
    }

    unsafe fn bind_buffer_base(&self, _target: u32, _index: u32, _buffer: Option<&Self::Buffer>) {
        todo!()
    }

    fn create_texture(&self) -> Self::Texture {
        todo!()
    }

    fn delete_texture(&self, _texture: &Self::Texture) {
        // No-op: wgpu resources are freed via RAII when the handle is dropped.
    }

    fn create_texture_2d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
        _min_filter: Interpolation,
        _mag_filter: Interpolation,
        _mipmap: Option<Mipmap>,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
    ) -> Self::Texture {
        // Sampling parameters belong to a wgpu Sampler used at draw time; they are handled by the
        // (not yet implemented) draw path, so they are ignored here.
        create_wgpu_texture(
            &self.device,
            format,
            width,
            height,
            1,
            mip_levels,
            wgpu::TextureDimension::D2,
        )
    }

    fn write_texture_2d(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        data: &[u8],
    ) {
        write_wgpu_texture_region(
            &self.queue,
            texture,
            format,
            wgpu::Origin3d::ZERO,
            width,
            height,
            1,
            data,
        );
    }

    fn generate_mipmaps_2d(&self, _texture: &Self::Texture, _mip_levels: u32) {
        // wgpu has no built-in mip map generation; it requires a render/blit pass which is part of
        // the (not yet implemented) draw path.
    }

    fn create_texture_2d_array(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
        _min_filter: Interpolation,
        _mag_filter: Interpolation,
        _mipmap: Option<Mipmap>,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
    ) -> Self::Texture {
        create_wgpu_texture(
            &self.device,
            format,
            width,
            height,
            depth,
            mip_levels,
            wgpu::TextureDimension::D2,
        )
    }

    fn write_texture_2d_array(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        layer: u32,
        width: u32,
        height: u32,
        data: &[u8],
    ) {
        write_wgpu_texture_region(
            &self.queue,
            texture,
            format,
            wgpu::Origin3d {
                x: 0,
                y: 0,
                z: layer,
            },
            width,
            height,
            1,
            data,
        );
    }

    fn generate_mipmaps_2d_array(&self, _texture: &Self::Texture, _mip_levels: u32) {
        // See generate_mipmaps_2d.
    }

    fn create_texture_3d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
        _min_filter: Interpolation,
        _mag_filter: Interpolation,
        _mipmap: Option<Mipmap>,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
        _wrap_r: Wrapping,
    ) -> Self::Texture {
        create_wgpu_texture(
            &self.device,
            format,
            width,
            height,
            depth,
            mip_levels,
            wgpu::TextureDimension::D3,
        )
    }

    fn write_texture_3d(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        data: &[u8],
    ) {
        write_wgpu_texture_region(
            &self.queue,
            texture,
            format,
            wgpu::Origin3d::ZERO,
            width,
            height,
            depth,
            data,
        );
    }

    fn generate_mipmaps_3d(&self, _texture: &Self::Texture, _mip_levels: u32) {
        // See generate_mipmaps_2d.
    }

    fn create_texture_cube_map(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
        _min_filter: Interpolation,
        _mag_filter: Interpolation,
        _mipmap: Option<Mipmap>,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
        _wrap_r: Wrapping,
    ) -> Self::Texture {
        // A cube map is a 2D texture with 6 array layers; it is viewed as a cube at draw time.
        create_wgpu_texture(
            &self.device,
            format,
            width,
            height,
            6,
            mip_levels,
            wgpu::TextureDimension::D2,
        )
    }

    fn write_texture_cube_map(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        side: u32,
        width: u32,
        height: u32,
        data: &[u8],
    ) {
        write_wgpu_texture_region(
            &self.queue,
            texture,
            format,
            wgpu::Origin3d {
                x: 0,
                y: 0,
                z: side,
            },
            width,
            height,
            1,
            data,
        );
    }

    fn generate_mipmaps_cube_map(&self, _texture: &Self::Texture, _mip_levels: u32) {
        // See generate_mipmaps_2d.
    }

    fn create_depth_texture_2d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
    ) -> Self::Texture {
        create_wgpu_texture(
            &self.device,
            format,
            width,
            height,
            1,
            1,
            wgpu::TextureDimension::D2,
        )
    }

    fn create_depth_texture_2d_array(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
    ) -> Self::Texture {
        create_wgpu_texture(
            &self.device,
            format,
            width,
            height,
            depth,
            1,
            wgpu::TextureDimension::D2,
        )
    }

    fn create_depth_texture_cube_map(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
        _wrap_r: Wrapping,
    ) -> Self::Texture {
        create_wgpu_texture(
            &self.device,
            format,
            width,
            height,
            6,
            1,
            wgpu::TextureDimension::D2,
        )
    }

    fn create_renderbuffer_multisample(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        samples: u32,
    ) -> Self::Renderbuffer {
        let usage = if format.is_depth() {
            wgpu::TextureUsages::RENDER_ATTACHMENT
        } else {
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING
        };
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format: texture_format_to_wgpu(format),
            usage,
            view_formats: &[],
        })
    }

    unsafe fn bind_texture(&self, _target: u32, _texture: Option<&Self::Texture>) {
        todo!()
    }

    unsafe fn active_texture(&self, _unit: u32) {
        todo!()
    }

    fn set_parameters(
        &self,
        _target: u32,
        _min_filter: Interpolation,
        _mag_filter: Interpolation,
        _mipmap: Option<Mipmap>,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
        _wrap_r: Option<Wrapping>,
    ) {
        todo!()
    }

    unsafe fn tex_storage_2d(
        &self,
        _target: u32,
        _levels: i32,
        _internal_format: u32,
        _width: i32,
        _height: i32,
    ) {
        todo!()
    }

    unsafe fn tex_storage_3d(
        &self,
        _target: u32,
        _levels: i32,
        _internal_format: u32,
        _width: i32,
        _height: i32,
        _depth: i32,
    ) {
        todo!()
    }

    unsafe fn tex_sub_image_2d(
        &self,
        _target: u32,
        _level: i32,
        _x_offset: i32,
        _y_offset: i32,
        _width: i32,
        _height: i32,
        _format: u32,
        _ty: u32,
        _pixels: &[u8],
    ) {
        todo!()
    }

    unsafe fn tex_sub_image_3d(
        &self,
        _target: u32,
        _level: i32,
        _x_offset: i32,
        _y_offset: i32,
        _z_offset: i32,
        _width: i32,
        _height: i32,
        _depth: i32,
        _format: u32,
        _ty: u32,
        _pixels: &[u8],
    ) {
        todo!()
    }

    unsafe fn generate_mipmap(&self, _target: u32) {
        todo!()
    }

    unsafe fn create_renderbuffer(&self) -> Result<Self::Renderbuffer, String> {
        todo!()
    }

    fn delete_renderbuffer(&self, _renderbuffer: &Self::Renderbuffer) {
        // No-op: wgpu resources are freed via RAII when the handle is dropped.
    }

    unsafe fn bind_renderbuffer(&self, _target: u32, _renderbuffer: Option<&Self::Renderbuffer>) {
        todo!()
    }

    unsafe fn renderbuffer_storage_multisample(
        &self,
        _target: u32,
        _samples: i32,
        _internal_format: u32,
        _width: i32,
        _height: i32,
    ) {
        todo!()
    }

    unsafe fn create_framebuffer(&self) -> Result<Self::Framebuffer, String> {
        todo!()
    }

    fn delete_framebuffer(&self, _framebuffer: &Self::Framebuffer) {
        // No-op: wgpu resources are freed via RAII when the handle is dropped.
    }

    unsafe fn bind_framebuffer(&self, _target: u32, _framebuffer: Option<&Self::Framebuffer>) {
        todo!()
    }

    unsafe fn draw_buffers(&self, _buffers: &[u32]) {
        todo!()
    }

    unsafe fn framebuffer_texture_2d(
        &self,
        _target: u32,
        _attachment: u32,
        _texture_target: u32,
        _texture: Option<&Self::Texture>,
        _level: i32,
    ) {
        todo!()
    }

    unsafe fn framebuffer_texture_layer(
        &self,
        _target: u32,
        _attachment: u32,
        _texture: Option<&Self::Texture>,
        _level: i32,
        _layer: i32,
    ) {
        todo!()
    }

    unsafe fn framebuffer_renderbuffer(
        &self,
        _target: u32,
        _attachment: u32,
        _renderbuffer_target: u32,
        _renderbuffer: Option<&Self::Renderbuffer>,
    ) {
        todo!()
    }

    unsafe fn read_pixels(
        &self,
        _x: i32,
        _y: i32,
        _width: i32,
        _height: i32,
        _format: u32,
        _gltype: u32,
        _pixels: &mut [u8],
    ) {
        todo!()
    }

    unsafe fn blit_framebuffer(
        &self,
        _src_x0: i32,
        _src_y0: i32,
        _src_x1: i32,
        _src_y1: i32,
        _dst_x0: i32,
        _dst_y0: i32,
        _dst_x1: i32,
        _dst_y1: i32,
        _mask: u32,
        _filter: u32,
    ) {
        todo!()
    }

    unsafe fn create_shader(&self, _shader_type: u32) -> Result<Self::Shader, String> {
        todo!()
    }

    fn delete_shader(&self, _shader: &Self::Shader) {
        // No-op: wgpu resources are freed via RAII when the handle is dropped.
    }

    unsafe fn shader_source(&self, _shader: &Self::Shader, _source: &str) {
        todo!()
    }

    unsafe fn compile_shader(&self, _shader: &Self::Shader) {
        todo!()
    }

    unsafe fn get_shader_info_log(&self, _shader: &Self::Shader) -> String {
        todo!()
    }

    unsafe fn create_program(&self) -> Result<Self::Program, String> {
        todo!()
    }

    fn delete_program(&self, _program: &Self::Program) {
        // No-op: wgpu resources are freed via RAII when the handle is dropped.
    }

    unsafe fn attach_shader(&self, _program: &Self::Program, _shader: &Self::Shader) {
        todo!()
    }

    unsafe fn detach_shader(&self, _program: &Self::Program, _shader: &Self::Shader) {
        todo!()
    }

    unsafe fn link_program(&self, _program: &Self::Program) {
        todo!()
    }

    unsafe fn get_program_link_status(&self, _program: &Self::Program) -> bool {
        todo!()
    }

    unsafe fn get_program_info_log(&self, _program: &Self::Program) -> String {
        todo!()
    }

    unsafe fn use_program(&self, _program: Option<&Self::Program>) {
        todo!()
    }

    unsafe fn get_active_attributes(&self, _program: &Self::Program) -> u32 {
        todo!()
    }

    unsafe fn get_active_attribute_name(
        &self,
        _program: &Self::Program,
        _index: u32,
    ) -> Option<String> {
        todo!()
    }

    unsafe fn get_active_uniforms(&self, _program: &Self::Program) -> u32 {
        todo!()
    }

    unsafe fn get_active_uniform_name(
        &self,
        _program: &Self::Program,
        _index: u32,
    ) -> Option<String> {
        todo!()
    }

    unsafe fn get_attrib_location(&self, _program: &Self::Program, _name: &str) -> Option<u32> {
        todo!()
    }

    unsafe fn get_uniform_location(
        &self,
        _program: &Self::Program,
        _name: &str,
    ) -> Option<Self::UniformLocation> {
        todo!()
    }

    unsafe fn get_uniform_block_index(&self, _program: &Self::Program, _name: &str) -> Option<u32> {
        todo!()
    }

    unsafe fn uniform_block_binding(&self, _program: &Self::Program, _index: u32, _binding: u32) {
        todo!()
    }

    unsafe fn bind_vertex_array(&self, _vertex_array: Option<&Self::VertexArray>) {
        todo!()
    }

    unsafe fn enable_vertex_attrib_array(&self, _index: u32) {
        todo!()
    }

    unsafe fn disable_vertex_attrib_array(&self, _index: u32) {
        todo!()
    }

    unsafe fn vertex_attrib_pointer_i32(
        &self,
        _index: u32,
        _size: i32,
        _data_type: u32,
        _stride: i32,
        _offset: i32,
    ) {
        todo!()
    }

    unsafe fn vertex_attrib_pointer_f32(
        &self,
        _index: u32,
        _size: i32,
        _data_type: u32,
        _normalized: bool,
        _stride: i32,
        _offset: i32,
    ) {
        todo!()
    }

    unsafe fn vertex_attrib_divisor(&self, _index: u32, _divisor: u32) {
        todo!()
    }

    unsafe fn draw_arrays(&self, _mode: u32, _first: i32, _count: i32) {
        todo!()
    }

    unsafe fn draw_arrays_instanced(
        &self,
        _mode: u32,
        _first: i32,
        _count: i32,
        _instance_count: i32,
    ) {
        todo!()
    }

    unsafe fn draw_elements(&self, _mode: u32, _count: i32, _element_type: u32, _offset: i32) {
        todo!()
    }

    unsafe fn draw_elements_instanced(
        &self,
        _mode: u32,
        _count: i32,
        _element_type: u32,
        _offset: i32,
        _instance_count: i32,
    ) {
        todo!()
    }

    unsafe fn uniform_1_u32_slice(&self, _location: Option<&Self::UniformLocation>, _v: &[u32]) {
        todo!()
    }
    unsafe fn uniform_2_u32_slice(&self, _location: Option<&Self::UniformLocation>, _v: &[u32]) {
        todo!()
    }
    unsafe fn uniform_3_u32_slice(&self, _location: Option<&Self::UniformLocation>, _v: &[u32]) {
        todo!()
    }
    unsafe fn uniform_4_u32_slice(&self, _location: Option<&Self::UniformLocation>, _v: &[u32]) {
        todo!()
    }

    unsafe fn uniform_1_i32_slice(&self, _location: Option<&Self::UniformLocation>, _v: &[i32]) {
        todo!()
    }
    unsafe fn uniform_2_i32_slice(&self, _location: Option<&Self::UniformLocation>, _v: &[i32]) {
        todo!()
    }
    unsafe fn uniform_3_i32_slice(&self, _location: Option<&Self::UniformLocation>, _v: &[i32]) {
        todo!()
    }
    unsafe fn uniform_4_i32_slice(&self, _location: Option<&Self::UniformLocation>, _v: &[i32]) {
        todo!()
    }

    unsafe fn uniform_1_f32_slice(&self, _location: Option<&Self::UniformLocation>, _v: &[f32]) {
        todo!()
    }
    unsafe fn uniform_2_f32_slice(&self, _location: Option<&Self::UniformLocation>, _v: &[f32]) {
        todo!()
    }
    unsafe fn uniform_3_f32_slice(&self, _location: Option<&Self::UniformLocation>, _v: &[f32]) {
        todo!()
    }
    unsafe fn uniform_4_f32_slice(&self, _location: Option<&Self::UniformLocation>, _v: &[f32]) {
        todo!()
    }

    unsafe fn uniform_matrix_2_f32_slice(
        &self,
        _location: Option<&Self::UniformLocation>,
        _transpose: bool,
        _v: &[f32],
    ) {
        todo!()
    }
    unsafe fn uniform_matrix_3_f32_slice(
        &self,
        _location: Option<&Self::UniformLocation>,
        _transpose: bool,
        _v: &[f32],
    ) {
        todo!()
    }
    unsafe fn uniform_matrix_4_f32_slice(
        &self,
        _location: Option<&Self::UniformLocation>,
        _transpose: bool,
        _v: &[f32],
    ) {
        todo!()
    }

    fn set_scissor(&self, _scissor_box: ScissorBox) {
        todo!()
    }

    fn set_viewport(&self, _viewport: Viewport) {
        todo!()
    }

    fn set_write_mask(&self, _write_mask: WriteMask) {
        todo!()
    }

    fn set_render_states(&self, _render_states: RenderStates) {
        todo!()
    }

    unsafe fn clear_color(&self, _red: f32, _green: f32, _blue: f32, _alpha: f32) {
        todo!()
    }

    unsafe fn clear_depth_f32(&self, _depth: f32) {
        todo!()
    }

    unsafe fn clear(&self, _mask: u32) {
        todo!()
    }

    unsafe fn get_parameter_i32(&self, _parameter: u32) -> i32 {
        todo!()
    }

    fn error_check(&self) -> Result<(), CoreError> {
        todo!()
    }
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
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self {
            device: Arc::new(device),
            queue: Arc::new(queue),
            pass: Arc::new(RwLock::new(None)),
            programs: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn start_render_pass(&self, surface_texture: wgpu::TextureView) {
        // Renders a GREEN screen
        let mut encoder = self.device.create_command_encoder(&Default::default());

        // Create the renderpass which will clear the screen.
        let render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &surface_texture,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::GREEN),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let render_pass = render_pass.forget_lifetime();

        (*self.pass.write().unwrap()) = Some(Pass {
            encoder,
            render_pass,
        });
    }

    pub fn end_render_pass(&self) {
        if let Some(Pass {
            encoder,
            render_pass,
        }) = self.pass.write().unwrap().take()
        {
            // End the renderpass.
            drop(render_pass);

            // Submit the command in the queue to execute
            self.queue.submit([encoder.finish()]);
        }
    }
}
