use super::*;
use std::collections::HashMap;
use std::sync::RwLock;

#[cfg(feature = "gl")]
mod glow_context;
#[cfg(feature = "gl")]
pub use glow_context::*;

#[cfg(feature = "wgpu")]
mod wgpu_context;
#[cfg(feature = "wgpu")]
pub use wgpu_context::*;

///
/// The intended usage of a GPU buffer. Used by the mid-level buffer operations on [Context] to let
/// each backend pick the appropriate binding target (glow) or usage flags (wgpu).
///
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferTarget {
    /// Per-vertex or per-instance attribute data.
    Vertex,
    /// Element (index) data.
    Element,
    /// Uniform block data.
    Uniform,
}

///
/// A backend-neutral description of the pixel format of a texture. Each backend maps this to its
/// own representation (GL internal/format/type enums or a [wgpu::TextureFormat]).
///
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureFormat {
    R8,
    Rg8,
    Rgb8,
    Rgba8,
    R16F,
    Rg16F,
    Rgb16F,
    Rgba16F,
    R32F,
    Rg32F,
    Rgb32F,
    Rgba32F,
    Depth16,
    Depth24,
    Depth32F,
}

impl TextureFormat {
    /// The number of channels (1-4). Depth formats report 1.
    pub fn channels(&self) -> u32 {
        match self {
            Self::R8 | Self::R16F | Self::R32F => 1,
            Self::Rg8 | Self::Rg16F | Self::Rg32F => 2,
            Self::Rgb8 | Self::Rgb16F | Self::Rgb32F => 3,
            Self::Rgba8 | Self::Rgba16F | Self::Rgba32F => 4,
            Self::Depth16 | Self::Depth24 | Self::Depth32F => 1,
        }
    }

    /// The size in bytes of a single channel component.
    pub fn bytes_per_component(&self) -> u32 {
        match self {
            Self::R8 | Self::Rg8 | Self::Rgb8 | Self::Rgba8 => 1,
            Self::R16F | Self::Rg16F | Self::Rgb16F | Self::Rgba16F | Self::Depth16 => 2,
            Self::R32F | Self::Rg32F | Self::Rgb32F | Self::Rgba32F | Self::Depth24
            | Self::Depth32F => 4,
        }
    }

    /// Whether this is a depth format.
    pub fn is_depth(&self) -> bool {
        matches!(self, Self::Depth16 | Self::Depth24 | Self::Depth32F)
    }
}

///
/// The graphics context abstraction which enables the [core](crate::core) module (and everything
/// built on top of it) to be generic over the underlying graphics backend, for example the
/// OpenGL/WebGL based [GlowContext] or the [WgpuContext].
///
/// Contains the low-level graphics functionality as well as other "global" variables such as the
/// cache of compiled [Program]s.
///
/// The trait mirrors the parts of the low-level graphics API that this crate depends on. The glow
/// specific implementation lives in [GlowContext].
///
pub trait Context: Clone + std::fmt::Debug {
    /// The backend specific buffer handle type.
    type Buffer: Clone + std::fmt::Debug;
    /// The backend specific texture handle type.
    type Texture: Clone + std::fmt::Debug;
    /// The backend specific render buffer handle type.
    type Renderbuffer: Clone + std::fmt::Debug;
    /// The backend specific frame buffer handle type.
    type Framebuffer: Clone + std::fmt::Debug;
    /// The backend specific shader handle type.
    type Shader: Clone + std::fmt::Debug;
    /// The backend specific shader program handle type.
    type Program: Clone + std::fmt::Debug;
    /// The backend specific vertex array object handle type.
    type VertexArray: Clone + std::fmt::Debug;
    /// The backend specific uniform location handle type.
    type UniformLocation: Clone + std::fmt::Debug;

    ///
    /// Returns the cache of compiled [Program]s used to avoid recompiling a program every frame.
    ///
    fn program_cache(&self) -> &RwLock<HashMap<Vec<u8>, Program<Self>>>
    where
        Self: Sized;

    ///
    /// Returns the vertex array object which is reused for all rendering.
    ///
    fn vao(&self) -> Self::VertexArray;

    ///
    /// Whether the underlying context is an embedded (OpenGL ES/WebGL) context.
    ///
    fn is_embedded(&self) -> bool;

    // ------------------------------------------------------------------
    // Buffers
    // ------------------------------------------------------------------

    ///
    /// Creates a new buffer with room for `size_bytes` bytes, intended for the given `target` usage.
    /// `dynamic` hints that the contents are expected to be updated frequently. The `target` is
    /// needed by backends that must know the usage up front (e.g. wgpu); glow ignores it.
    ///
    fn create_buffer(&self, target: BufferTarget, size_bytes: u32, dynamic: bool) -> Self::Buffer;

    /// Deletes the given buffer.
    fn delete_buffer(&self, buffer: &Self::Buffer);

    ///
    /// Writes `data` into the given buffer starting at the given byte offset. The buffer must
    /// already be large enough to hold the data at that offset.
    ///
    fn write_buffer(&self, buffer: &Self::Buffer, offset_bytes: u32, data: &[u8]);

    /// Binds the given buffer to the given target.
    // NOTE: part of the draw path, which is still GL-shaped and handled in a later milestone.
    unsafe fn bind_buffer(&self, target: u32, buffer: Option<&Self::Buffer>);

    /// Binds the given buffer to the given indexed target.
    // NOTE: part of the draw path, which is still GL-shaped and handled in a later milestone.
    unsafe fn bind_buffer_base(&self, target: u32, index: u32, buffer: Option<&Self::Buffer>);

    // ------------------------------------------------------------------
    // Textures and render buffers
    // ------------------------------------------------------------------

    /// Creates a new texture.
    fn create_texture(&self) -> Self::Texture;

    /// Deletes the given texture.
    fn delete_texture(&self, texture: &Self::Texture);

    ///
    /// Creates a 2D texture with immutable storage for the given format, size and number of mip
    /// levels, and configures its sampling parameters.
    ///
    #[allow(clippy::too_many_arguments)]
    fn create_texture_2d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> Self::Texture;

    ///
    /// Writes the given level-0 pixel `data` into the given 2D texture. The `data` must match the
    /// given `format` and size.
    ///
    fn write_texture_2d(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        data: &[u8],
    );

    /// Generates mip maps for the given 2D texture if it has more than one mip level.
    fn generate_mipmaps_2d(&self, texture: &Self::Texture, mip_levels: u32);

    ///
    /// Creates a 2D array texture with immutable storage and configures its sampling parameters.
    ///
    #[allow(clippy::too_many_arguments)]
    fn create_texture_2d_array(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> Self::Texture;

    /// Writes level-0 pixel `data` into the given `layer` of a 2D array texture.
    fn write_texture_2d_array(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        layer: u32,
        width: u32,
        height: u32,
        data: &[u8],
    );

    /// Generates mip maps for the given 2D array texture if it has more than one mip level.
    fn generate_mipmaps_2d_array(&self, texture: &Self::Texture, mip_levels: u32);

    ///
    /// Creates a 3D texture with immutable storage and configures its sampling parameters.
    ///
    #[allow(clippy::too_many_arguments)]
    fn create_texture_3d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        wrap_r: Wrapping,
    ) -> Self::Texture;

    /// Writes level-0 pixel `data` into the given 3D texture.
    fn write_texture_3d(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        data: &[u8],
    );

    /// Generates mip maps for the given 3D texture if it has more than one mip level.
    fn generate_mipmaps_3d(&self, texture: &Self::Texture, mip_levels: u32);

    ///
    /// Creates a cube map texture with immutable storage and configures its sampling parameters.
    ///
    #[allow(clippy::too_many_arguments)]
    fn create_texture_cube_map(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        wrap_r: Wrapping,
    ) -> Self::Texture;

    ///
    /// Writes level-0 pixel `data` into the given `side` (0-5, in the order right, left, top,
    /// bottom, front, back) of a cube map texture.
    ///
    fn write_texture_cube_map(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        side: u32,
        width: u32,
        height: u32,
        data: &[u8],
    );

    /// Generates mip maps for the given cube map texture if it has more than one mip level.
    fn generate_mipmaps_cube_map(&self, texture: &Self::Texture, mip_levels: u32);

    ///
    /// Creates a 2D depth texture with immutable storage (a single mip level, nearest filtering).
    ///
    fn create_depth_texture_2d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> Self::Texture;

    /// Creates a 2D depth array texture with immutable storage (a single mip level).
    fn create_depth_texture_2d_array(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> Self::Texture;

    /// Creates a cube map depth texture with immutable storage (a single mip level).
    fn create_depth_texture_cube_map(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        wrap_r: Wrapping,
    ) -> Self::Texture;

    ///
    /// Creates a multisampled renderbuffer with storage for the given format, size and number of
    /// samples.
    ///
    fn create_renderbuffer_multisample(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        samples: u32,
    ) -> Self::Renderbuffer;

    /// Binds the given texture to the given target.
    unsafe fn bind_texture(&self, target: u32, texture: Option<&Self::Texture>);

    /// Activates the given texture unit.
    unsafe fn active_texture(&self, unit: u32);

    /// Sets the sampling parameters for the texture bound to the given target.
    fn set_parameters(
        &self,
        target: u32,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        wrap_r: Option<Wrapping>,
    );

    /// Allocates immutable storage for a 2D texture.
    unsafe fn tex_storage_2d(
        &self,
        target: u32,
        levels: i32,
        internal_format: u32,
        width: i32,
        height: i32,
    );

    /// Allocates immutable storage for a 3D texture.
    unsafe fn tex_storage_3d(
        &self,
        target: u32,
        levels: i32,
        internal_format: u32,
        width: i32,
        height: i32,
        depth: i32,
    );

    /// Uploads pixels to a subset of a 2D texture.
    #[allow(clippy::too_many_arguments)]
    unsafe fn tex_sub_image_2d(
        &self,
        target: u32,
        level: i32,
        x_offset: i32,
        y_offset: i32,
        width: i32,
        height: i32,
        format: u32,
        ty: u32,
        pixels: &[u8],
    );

    /// Uploads pixels to a subset of a 3D texture.
    #[allow(clippy::too_many_arguments)]
    unsafe fn tex_sub_image_3d(
        &self,
        target: u32,
        level: i32,
        x_offset: i32,
        y_offset: i32,
        z_offset: i32,
        width: i32,
        height: i32,
        depth: i32,
        format: u32,
        ty: u32,
        pixels: &[u8],
    );

    /// Generates mip maps for the texture bound to the given target.
    unsafe fn generate_mipmap(&self, target: u32);

    /// Creates a new render buffer.
    unsafe fn create_renderbuffer(&self) -> Result<Self::Renderbuffer, String>;

    /// Deletes the given render buffer.
    fn delete_renderbuffer(&self, renderbuffer: &Self::Renderbuffer);

    /// Binds the given render buffer to the given target.
    unsafe fn bind_renderbuffer(&self, target: u32, renderbuffer: Option<&Self::Renderbuffer>);

    /// Allocates multisampled storage for the render buffer bound to the given target.
    unsafe fn renderbuffer_storage_multisample(
        &self,
        target: u32,
        samples: i32,
        internal_format: u32,
        width: i32,
        height: i32,
    );

    // ------------------------------------------------------------------
    // Frame buffers
    // ------------------------------------------------------------------

    /// Creates a new frame buffer.
    unsafe fn create_framebuffer(&self) -> Result<Self::Framebuffer, String>;

    /// Deletes the given frame buffer.
    fn delete_framebuffer(&self, framebuffer: &Self::Framebuffer);

    /// Binds the given frame buffer to the given target.
    unsafe fn bind_framebuffer(&self, target: u32, framebuffer: Option<&Self::Framebuffer>);

    /// Sets the list of draw buffers.
    unsafe fn draw_buffers(&self, buffers: &[u32]);

    /// Attaches the given texture to the currently bound frame buffer.
    unsafe fn framebuffer_texture_2d(
        &self,
        target: u32,
        attachment: u32,
        texture_target: u32,
        texture: Option<&Self::Texture>,
        level: i32,
    );

    /// Attaches the given texture layer to the currently bound frame buffer.
    unsafe fn framebuffer_texture_layer(
        &self,
        target: u32,
        attachment: u32,
        texture: Option<&Self::Texture>,
        level: i32,
        layer: i32,
    );

    /// Attaches the given render buffer to the currently bound frame buffer.
    unsafe fn framebuffer_renderbuffer(
        &self,
        target: u32,
        attachment: u32,
        renderbuffer_target: u32,
        renderbuffer: Option<&Self::Renderbuffer>,
    );

    /// Reads pixels from the currently bound frame buffer into the given byte slice.
    #[allow(clippy::too_many_arguments)]
    unsafe fn read_pixels(
        &self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        format: u32,
        gltype: u32,
        pixels: &mut [u8],
    );

    /// Blits from the read frame buffer to the draw frame buffer.
    #[allow(clippy::too_many_arguments)]
    unsafe fn blit_framebuffer(
        &self,
        src_x0: i32,
        src_y0: i32,
        src_x1: i32,
        src_y1: i32,
        dst_x0: i32,
        dst_y0: i32,
        dst_x1: i32,
        dst_y1: i32,
        mask: u32,
        filter: u32,
    );

    // ------------------------------------------------------------------
    // Shaders and programs
    // ------------------------------------------------------------------

    /// Creates a new shader of the given type.
    unsafe fn create_shader(&self, shader_type: u32) -> Result<Self::Shader, String>;

    /// Deletes the given shader.
    fn delete_shader(&self, shader: &Self::Shader);

    /// Sets the source of the given shader.
    unsafe fn shader_source(&self, shader: &Self::Shader, source: &str);

    /// Compiles the given shader.
    unsafe fn compile_shader(&self, shader: &Self::Shader);

    /// Returns the info log for the given shader.
    unsafe fn get_shader_info_log(&self, shader: &Self::Shader) -> String;

    /// Creates a new shader program.
    unsafe fn create_program(&self) -> Result<Self::Program, String>;

    /// Deletes the given shader program.
    fn delete_program(&self, program: &Self::Program);

    /// Attaches the given shader to the given program.
    unsafe fn attach_shader(&self, program: &Self::Program, shader: &Self::Shader);

    /// Detaches the given shader from the given program.
    unsafe fn detach_shader(&self, program: &Self::Program, shader: &Self::Shader);

    /// Links the given program.
    unsafe fn link_program(&self, program: &Self::Program);

    /// Returns whether the given program was linked successfully.
    unsafe fn get_program_link_status(&self, program: &Self::Program) -> bool;

    /// Returns the info log for the given program.
    unsafe fn get_program_info_log(&self, program: &Self::Program) -> String;

    /// Makes the given program (or none) the current program.
    unsafe fn use_program(&self, program: Option<&Self::Program>);

    /// Returns the number of active attributes for the given program.
    unsafe fn get_active_attributes(&self, program: &Self::Program) -> u32;

    /// Returns the name of the active attribute at the given index.
    unsafe fn get_active_attribute_name(
        &self,
        program: &Self::Program,
        index: u32,
    ) -> Option<String>;

    /// Returns the number of active uniforms for the given program.
    unsafe fn get_active_uniforms(&self, program: &Self::Program) -> u32;

    /// Returns the name of the active uniform at the given index.
    unsafe fn get_active_uniform_name(
        &self,
        program: &Self::Program,
        index: u32,
    ) -> Option<String>;

    /// Returns the location of the attribute with the given name.
    unsafe fn get_attrib_location(&self, program: &Self::Program, name: &str) -> Option<u32>;

    /// Returns the location of the uniform with the given name.
    unsafe fn get_uniform_location(
        &self,
        program: &Self::Program,
        name: &str,
    ) -> Option<Self::UniformLocation>;

    /// Returns the index of the uniform block with the given name.
    unsafe fn get_uniform_block_index(&self, program: &Self::Program, name: &str) -> Option<u32>;

    /// Binds the given uniform block index to the given binding point.
    unsafe fn uniform_block_binding(&self, program: &Self::Program, index: u32, binding: u32);

    // ------------------------------------------------------------------
    // Vertex attributes
    // ------------------------------------------------------------------

    /// Binds the given vertex array object (or none).
    unsafe fn bind_vertex_array(&self, vertex_array: Option<&Self::VertexArray>);

    /// Enables the vertex attribute array at the given index.
    unsafe fn enable_vertex_attrib_array(&self, index: u32);

    /// Disables the vertex attribute array at the given index.
    unsafe fn disable_vertex_attrib_array(&self, index: u32);

    /// Defines an integer vertex attribute.
    unsafe fn vertex_attrib_pointer_i32(
        &self,
        index: u32,
        size: i32,
        data_type: u32,
        stride: i32,
        offset: i32,
    );

    /// Defines a floating point vertex attribute.
    unsafe fn vertex_attrib_pointer_f32(
        &self,
        index: u32,
        size: i32,
        data_type: u32,
        normalized: bool,
        stride: i32,
        offset: i32,
    );

    /// Sets the instancing divisor for the vertex attribute at the given index.
    unsafe fn vertex_attrib_divisor(&self, index: u32, divisor: u32);

    // ------------------------------------------------------------------
    // Drawing
    // ------------------------------------------------------------------

    /// Draws primitives from array data.
    unsafe fn draw_arrays(&self, mode: u32, first: i32, count: i32);

    /// Draws instanced primitives from array data.
    unsafe fn draw_arrays_instanced(&self, mode: u32, first: i32, count: i32, instance_count: i32);

    /// Draws primitives from element (index) data.
    unsafe fn draw_elements(&self, mode: u32, count: i32, element_type: u32, offset: i32);

    /// Draws instanced primitives from element (index) data.
    unsafe fn draw_elements_instanced(
        &self,
        mode: u32,
        count: i32,
        element_type: u32,
        offset: i32,
        instance_count: i32,
    );

    // ------------------------------------------------------------------
    // Uniforms
    // ------------------------------------------------------------------

    /// Sets a `u32` uniform (length 1).
    unsafe fn uniform_1_u32_slice(&self, location: Option<&Self::UniformLocation>, v: &[u32]);
    /// Sets a `uvec2` uniform.
    unsafe fn uniform_2_u32_slice(&self, location: Option<&Self::UniformLocation>, v: &[u32]);
    /// Sets a `uvec3` uniform.
    unsafe fn uniform_3_u32_slice(&self, location: Option<&Self::UniformLocation>, v: &[u32]);
    /// Sets a `uvec4` uniform.
    unsafe fn uniform_4_u32_slice(&self, location: Option<&Self::UniformLocation>, v: &[u32]);

    /// Sets an `i32` uniform (length 1).
    unsafe fn uniform_1_i32_slice(&self, location: Option<&Self::UniformLocation>, v: &[i32]);
    /// Sets an `ivec2` uniform.
    unsafe fn uniform_2_i32_slice(&self, location: Option<&Self::UniformLocation>, v: &[i32]);
    /// Sets an `ivec3` uniform.
    unsafe fn uniform_3_i32_slice(&self, location: Option<&Self::UniformLocation>, v: &[i32]);
    /// Sets an `ivec4` uniform.
    unsafe fn uniform_4_i32_slice(&self, location: Option<&Self::UniformLocation>, v: &[i32]);

    /// Sets an `f32` uniform (length 1).
    unsafe fn uniform_1_f32_slice(&self, location: Option<&Self::UniformLocation>, v: &[f32]);
    /// Sets a `vec2` uniform.
    unsafe fn uniform_2_f32_slice(&self, location: Option<&Self::UniformLocation>, v: &[f32]);
    /// Sets a `vec3` uniform.
    unsafe fn uniform_3_f32_slice(&self, location: Option<&Self::UniformLocation>, v: &[f32]);
    /// Sets a `vec4` uniform.
    unsafe fn uniform_4_f32_slice(&self, location: Option<&Self::UniformLocation>, v: &[f32]);

    /// Sets a `mat2` uniform.
    unsafe fn uniform_matrix_2_f32_slice(
        &self,
        location: Option<&Self::UniformLocation>,
        transpose: bool,
        v: &[f32],
    );
    /// Sets a `mat3` uniform.
    unsafe fn uniform_matrix_3_f32_slice(
        &self,
        location: Option<&Self::UniformLocation>,
        transpose: bool,
        v: &[f32],
    );
    /// Sets a `mat4` uniform.
    unsafe fn uniform_matrix_4_f32_slice(
        &self,
        location: Option<&Self::UniformLocation>,
        transpose: bool,
        v: &[f32],
    );

    // ------------------------------------------------------------------
    // Render states, clearing and misc
    // ------------------------------------------------------------------

    /// Sets the scissor test (see [ScissorBox]).
    fn set_scissor(&self, scissor_box: ScissorBox);

    /// Sets the viewport (see [Viewport]).
    fn set_viewport(&self, viewport: Viewport);

    /// Sets the write mask (see [WriteMask]).
    fn set_write_mask(&self, write_mask: WriteMask);

    /// Sets the render states (see [RenderStates]).
    fn set_render_states(&self, render_states: RenderStates);

    /// Sets the clear color.
    unsafe fn clear_color(&self, red: f32, green: f32, blue: f32, alpha: f32);

    /// Sets the clear depth.
    unsafe fn clear_depth_f32(&self, depth: f32);

    /// Clears the buffers indicated by the given mask.
    unsafe fn clear(&self, mask: u32);

    /// Returns the value of the given integer parameter.
    unsafe fn get_parameter_i32(&self, parameter: u32) -> i32;

    ///
    /// Returns an error if a GPU-side error has happened while rendering.
    ///
    fn error_check(&self) -> Result<(), CoreError>;
}
