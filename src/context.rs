//!
//! Low-level graphics abstraction layer which maps one-to-one with the OpenGL graphics API on native
//! and WebGL2 graphics API on web. This is just a re-export of the [glow](https://crates.io/crates/glow) crate.
//! Use this if you want to have complete control of a feature but be aware that there are no safety checks.
//!
#![allow(unsafe_code)]

// TODO: the program cache (and thus the dependency on [Program]/[CoreError]) should move into the
// [core](crate::core) module. Until then, `context` temporarily reaches back into `core` for just
// these two program-related types. This is the only place `context` depends on `core`; everything
// else it needs is either defined here or comes from `three_d_asset`.
use crate::core::{CoreError, Program};

// Texture sampler / viewport types the [Context] API is expressed in terms of come straight from
// `three_d_asset`. Re-exported so the backend implementations (and `core`) can use them too.
pub use three_d_asset::{Interpolation, Mipmap, Viewport, Wrapping};

use std::collections::HashMap;
use std::sync::RwLock;

// Low-level GPU state types. They live in the `context` module (the graphics abstraction layer) and
// are re-exported from `core` for convenience.
mod render_states;
pub use render_states::*;

mod scissor_box;
pub use scissor_box::*;

#[cfg(feature = "glow")]
mod glow_context;
#[cfg(feature = "glow")]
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
/// A backend-neutral description of the scalar type of the components of vertex attribute data,
/// element (index) data or pixel data. Each backend maps this to its own representation (a GL type
/// enum for glow, a [wgpu::VertexFormat]/[wgpu::IndexFormat] component for wgpu).
///
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComponentType {
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    F16,
    F32,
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
            Self::R32F
            | Self::Rg32F
            | Self::Rgb32F
            | Self::Rgba32F
            | Self::Depth24
            | Self::Depth32F => 4,
        }
    }

    /// Whether this is a depth format.
    pub fn is_depth(&self) -> bool {
        matches!(self, Self::Depth16 | Self::Depth24 | Self::Depth32F)
    }
}

///
/// The kind of primitive assembled from vertices when drawing. Each backend maps this to its own
/// representation (a GL primitive mode for glow, a [wgpu::PrimitiveTopology] for wgpu).
///
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primitive {
    Points,
    Lines,
    LineStrip,
    Triangles,
    TriangleStrip,
}

///
/// The channel layout of the pixel data read from or written to a frame buffer. Each backend maps
/// this to its own representation (a GL pixel format enum for glow).
///
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    R,
    Rg,
    Rgb,
    Rgba,
    DepthComponent,
}

///
/// A texture "target": either the type of a texture (used when binding, generating mip maps or
/// setting sampling parameters) or a specific cube map face (used when attaching a single face to a
/// frame buffer). Each backend maps this to its own representation (a GL texture target for glow).
///
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureTarget {
    Texture2D,
    Texture2DArray,
    Texture3D,
    TextureCubeMap,
    TextureCubeMapPositiveX,
    TextureCubeMapNegativeX,
    TextureCubeMapPositiveY,
    TextureCubeMapNegativeY,
    TextureCubeMapPositiveZ,
    TextureCubeMapNegativeZ,
}

///
/// Selects the read or draw frame buffer binding point. Each backend maps this to its own
/// representation (a GL framebuffer target for glow).
///
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FramebufferTarget {
    /// The frame buffer that draw and clear operations write to.
    Draw,
    /// The frame buffer that read and blit-source operations read from.
    Read,
}

///
/// Which buffers to clear (or blit). Combine with `|`, e.g. `ClearMask::COLOR | ClearMask::DEPTH`.
///
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClearMask {
    /// Whether the color buffer is included.
    pub color: bool,
    /// Whether the depth buffer is included.
    pub depth: bool,
}

impl ClearMask {
    /// Neither color nor depth.
    pub const NONE: Self = Self {
        color: false,
        depth: false,
    };
    /// The color buffer only.
    pub const COLOR: Self = Self {
        color: true,
        depth: false,
    };
    /// The depth buffer only.
    pub const DEPTH: Self = Self {
        color: false,
        depth: true,
    };
    /// Both the color and depth buffers.
    pub const COLOR_AND_DEPTH: Self = Self {
        color: true,
        depth: true,
    };
}

impl std::ops::BitOr for ClearMask {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self {
            color: self.color || rhs.color,
            depth: self.depth || rhs.depth,
        }
    }
}

impl std::ops::BitOrAssign for ClearMask {
    fn bitor_assign(&mut self, rhs: Self) {
        *self = *self | rhs;
    }
}

///
/// The result of compiling and linking a shader program: the backend-specific program handle
/// together with the reflected vertex attribute and uniform locations.
///
pub struct CompiledProgram<C: Context> {
    /// The backend-specific program handle.
    pub program: C::Program,
    /// Map from active vertex attribute name to its location.
    pub attributes: HashMap<String, u32>,
    /// Map from active uniform name to its backend-specific location.
    pub uniforms: HashMap<String, C::UniformLocation>,
}

///
/// A single image (texture image, texture layer or render buffer) attached to a frame buffer by
/// [Context::use_framebuffer].
///
pub enum FramebufferAttachment<'a, C: Context> {
    /// A 2D texture image, or a specific cube map face selected by `texture_target`, at `level`.
    Texture {
        /// The texture target selecting the image ([TextureTarget::Texture2D] or a cube map face).
        texture_target: TextureTarget,
        /// The texture whose image is attached.
        texture: &'a C::Texture,
        /// The mip level of the texture to attach.
        level: u32,
    },
    /// A single `layer` of a layered (array or 3D) texture at `level`.
    TextureLayer {
        /// The layered texture whose layer is attached.
        texture: &'a C::Texture,
        /// The mip level of the texture to attach.
        level: u32,
        /// The layer of the texture to attach.
        layer: u32,
    },
    /// A (multisample) render buffer.
    Renderbuffer {
        /// The render buffer to attach.
        renderbuffer: &'a C::Renderbuffer,
    },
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
    /// The backend specific uniform location handle type.
    type UniformLocation: Clone + std::fmt::Debug;

    ///
    /// Returns the cache of compiled [Program]s used to avoid recompiling a program every frame.
    ///
    fn program_cache(&self) -> &RwLock<HashMap<Vec<u8>, Program<Self>>>
    where
        Self: Sized;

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
    unsafe fn bind_buffer(&self, target: BufferTarget, buffer: Option<&Self::Buffer>);

    /// Binds the given buffer to the given indexed target.
    // NOTE: part of the draw path, which is still GL-shaped and handled in a later milestone.
    unsafe fn bind_buffer_base(
        &self,
        target: BufferTarget,
        index: u32,
        buffer: Option<&Self::Buffer>,
    );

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
    /// Writes the given level-0 pixel `data` into the given 2D texture and, if `mip_levels` is
    /// greater than one, regenerates its mip maps. The `data` must match the given `format` and
    /// size.
    ///
    fn write_texture_2d(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
        data: &[u8],
    );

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

    ///
    /// Writes level-0 pixel `data` into the given `layer` of a 2D array texture and, if
    /// `mip_levels` is greater than one, regenerates its mip maps.
    ///
    fn write_texture_2d_array(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        layer: u32,
        width: u32,
        height: u32,
        mip_levels: u32,
        data: &[u8],
    );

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

    ///
    /// Writes level-0 pixel `data` into the given 3D texture and, if `mip_levels` is greater than
    /// one, regenerates its mip maps.
    ///
    fn write_texture_3d(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
        data: &[u8],
    );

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
    /// Writes level-0 pixel data into all 6 sides of a cube map texture and, if `mip_levels` is
    /// greater than one, regenerates its mip maps. The `sides` are given in the order right, left,
    /// top, bottom, front, back.
    ///
    fn write_texture_cube_map(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
        sides: [&[u8]; 6],
    );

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

    /// Makes `texture` available to the current program's sampler uniform at `location`, which is
    /// the `unit`-th texture used by that program. This combines what used to be the separate
    /// `active_texture`, `bind_texture` and sampler-index uniform calls; how the texture is actually
    /// made available to the shader (a bound texture unit for GL, a bind group entry for wgpu) is an
    /// internal detail of each backend.
    unsafe fn use_texture(
        &self,
        location: &Self::UniformLocation,
        unit: u32,
        target: TextureTarget,
        texture: &Self::Texture,
    );

    /// Sets the sampling parameters for the given texture (binding it internally as needed).
    fn set_parameters(
        &self,
        target: TextureTarget,
        texture: &Self::Texture,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        wrap_r: Option<Wrapping>,
    );

    /// Generates mip maps for the given texture (binding it internally as needed).
    unsafe fn generate_mipmap(&self, target: TextureTarget, texture: &Self::Texture);

    /// Deletes the given render buffer.
    fn delete_renderbuffer(&self, renderbuffer: &Self::Renderbuffer);

    // ------------------------------------------------------------------
    // Frame buffers
    // ------------------------------------------------------------------

    /// Creates a new frame buffer.
    unsafe fn create_framebuffer(&self) -> Result<Self::Framebuffer, String>;

    /// Deletes the given frame buffer.
    fn delete_framebuffer(&self, framebuffer: &Self::Framebuffer);

    /// Binds the given frame buffer (or the default frame buffer if `None`) to the given target and
    /// attaches the given color and depth images to it.
    ///
    /// The `color_attachments` are attached in order to `COLOR_ATTACHMENT0`, `COLOR_ATTACHMENT1`,
    /// etc. and become the frame buffer's draw buffers; `depth_attachment` is attached to the depth
    /// attachment point. Binding, draw-buffer selection and attachment are backend concerns kept
    /// internal to the implementation.
    unsafe fn use_framebuffer(
        &self,
        target: FramebufferTarget,
        framebuffer: Option<&Self::Framebuffer>,
        color_attachments: &[FramebufferAttachment<'_, Self>],
        depth_attachment: Option<FramebufferAttachment<'_, Self>>,
    );

    /// Reads pixels from the currently bound frame buffer into the given byte slice.
    #[allow(clippy::too_many_arguments)]
    unsafe fn read_pixels(
        &self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        format: PixelFormat,
        data_type: ComponentType,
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
        mask: ClearMask,
        filter: Interpolation,
    );

    // ------------------------------------------------------------------
    // Shaders and programs
    // ------------------------------------------------------------------

    ///
    /// Compiles and links a shader program from the given vertex and fragment shader GLSL source,
    /// returning the program handle together with its reflected vertex attribute and uniform
    /// locations. The backend is responsible for adding any required source header (e.g. the GLSL
    /// version directive).
    ///
    fn create_program(
        &self,
        vertex_shader_source: &str,
        fragment_shader_source: &str,
    ) -> Result<CompiledProgram<Self>, CoreError>
    where
        Self: Sized;

    /// Deletes the given shader program.
    fn delete_program(&self, program: &Self::Program);

    /// Makes the given program (or none) the current program.
    unsafe fn use_program(&self, program: Option<&Self::Program>);

    /// Returns the index of the uniform block with the given name.
    unsafe fn get_uniform_block_index(&self, program: &Self::Program, name: &str) -> Option<u32>;

    /// Binds the given uniform block index to the given binding point.
    unsafe fn uniform_block_binding(&self, program: &Self::Program, index: u32, binding: u32);

    // ------------------------------------------------------------------
    // Vertex attributes
    // ------------------------------------------------------------------

    /// Associates the given vertex buffer with the vertex shader attribute at `location`, so that
    /// each value is used once per vertex. `data_type`, `size` (number of components) and
    /// `normalized` describe the layout of one attribute value. The vertex array machinery this
    /// requires is an internal detail of each backend.
    unsafe fn use_vertex_buffer(
        &self,
        location: u32,
        buffer: &Self::Buffer,
        data_type: ComponentType,
        size: u32,
        normalized: bool,
    );

    /// Same as [Context::use_vertex_buffer] except each value is used once per instance.
    unsafe fn use_instance_buffer(
        &self,
        location: u32,
        buffer: &Self::Buffer,
        data_type: ComponentType,
        size: u32,
        normalized: bool,
    );

    /// Tears down the vertex attributes at the given locations after a draw, undoing the state set
    /// up by [Context::use_vertex_buffer] and [Context::use_instance_buffer].
    unsafe fn clear_vertex_attributes(&self, locations: &[u32]);

    // ------------------------------------------------------------------
    // Drawing
    // ------------------------------------------------------------------

    /// Draws primitives from array data.
    unsafe fn draw_arrays(&self, mode: Primitive, first: i32, count: i32);

    /// Draws instanced primitives from array data.
    unsafe fn draw_arrays_instanced(
        &self,
        mode: Primitive,
        first: i32,
        count: i32,
        instance_count: i32,
    );

    /// Draws primitives from element (index) data.
    unsafe fn draw_elements(
        &self,
        mode: Primitive,
        count: i32,
        element_type: ComponentType,
        offset: i32,
    );

    /// Draws instanced primitives from element (index) data.
    unsafe fn draw_elements_instanced(
        &self,
        mode: Primitive,
        count: i32,
        element_type: ComponentType,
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
    unsafe fn clear(&self, mask: ClearMask);

    /// Returns the maximum number of samples supported for multisample render targets.
    fn max_samples(&self) -> u32;

    ///
    /// Returns an error if a GPU-side error has happened while rendering.
    ///
    fn error_check(&self) -> Result<(), CoreError>;
}
