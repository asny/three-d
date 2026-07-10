use super::*;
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
