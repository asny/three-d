//!
//! Low-level graphics abstraction layer. The [Context] forwards each call to the graphics backend it was created with,
//! either OpenGL/WebGL through [glow](https://crates.io/crates/glow) or [wgpu](https://crates.io/crates/wgpu).
//! Use this if you want to have complete control of a feature but be aware that there are no safety checks.
//!
#![allow(unsafe_code)]

use crate::core::render_states::*;
use crate::core::{CoreError, ScissorBox};
use three_d_asset::{Interpolation, Mipmap, Viewport, Wrapping};

use std::collections::HashMap;

#[cfg(feature = "glow")]
pub use glow;
#[cfg(feature = "glow")]
mod glow_context;
#[cfg(feature = "glow")]
pub use glow_context::*;

#[cfg(feature = "wgpu")]
pub use wgpu;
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
/// The result of compiling and linking a shader program: the program handle
/// together with the reflected vertex attribute and uniform locations.
///
pub struct CompiledProgram {
    /// The program handle.
    pub program: Program,
    /// Map from active vertex attribute name to its location.
    pub attributes: HashMap<String, u32>,
    /// Map from active uniform name to its backend-specific location.
    pub uniforms: HashMap<String, UniformLocation>,
}

///
/// A single image (texture image, texture layer or render buffer) attached to a frame buffer by
/// [Context::use_framebuffer].
///
pub enum FramebufferAttachment<'a> {
    /// A 2D texture image, or a specific cube map face selected by `texture_target`, at `level`.
    Texture {
        /// The texture target selecting the image ([TextureTarget::Texture2D] or a cube map face).
        texture_target: TextureTarget,
        /// The texture whose image is attached.
        texture: &'a Texture,
        /// The mip level of the texture to attach.
        level: u32,
    },
    /// A single `layer` of a layered (array or 3D) texture at `level`.
    TextureLayer {
        /// The layered texture whose layer is attached.
        texture: &'a Texture,
        /// The mip level of the texture to attach.
        level: u32,
        /// The layer of the texture to attach.
        layer: u32,
    },
    /// A (multisample) render buffer.
    Renderbuffer {
        /// The render buffer to attach.
        renderbuffer: &'a Renderbuffer,
    },
}

macro_rules! handle {
    ($(#[$doc:meta])* $name:ident, $glow:ty, $wgpu:ty) => {
        $(#[$doc])*
        #[allow(missing_docs)]
        #[derive(Clone, Debug)]
        pub enum $name {
            #[cfg(feature = "glow")]
            Glow($glow),
            #[cfg(feature = "wgpu")]
            Wgpu($wgpu),
        }

        impl $name {
            #[cfg(feature = "glow")]
            fn glow(&self) -> &$glow {
                match self {
                    Self::Glow(handle) => handle,
                    #[cfg(feature = "wgpu")]
                    Self::Wgpu(_) => panic!(concat!(
                        "a ",
                        stringify!($name),
                        " created with the wgpu backend is used with the glow backend"
                    )),
                }
            }

            #[cfg(feature = "wgpu")]
            fn wgpu(&self) -> &$wgpu {
                match self {
                    Self::Wgpu(handle) => handle,
                    #[cfg(feature = "glow")]
                    Self::Glow(_) => panic!(concat!(
                        "a ",
                        stringify!($name),
                        " created with the glow backend is used with the wgpu backend"
                    )),
                }
            }
        }
    };
}

handle!(
    /// A buffer on the GPU.
    Buffer, glow::Buffer, wgpu::Buffer
);
handle!(
    /// A texture on the GPU.
    Texture, glow::Texture, wgpu::Texture
);
handle!(
    /// A render buffer on the GPU.
    Renderbuffer, glow::Renderbuffer, wgpu::Texture
);
handle!(
    /// A frame buffer.
    Framebuffer, glow::Framebuffer, WgpuFramebuffer
);
handle!(
    /// A compiled shader program.
    Program, glow::Program, WgpuProgram
);
handle!(
    /// The location of a uniform in a [Program].
    UniformLocation, glow::UniformLocation, WgpuUniformLocation
);

///
/// The graphics context. Contains the low-level graphics functionality this crate depends on, implemented by the backend it was created with.
/// Resources can only be used with the backend that created them, otherwise the call panics.
///
#[derive(Clone, Debug)]
pub enum Context {
    /// OpenGL/WebGL.
    #[cfg(feature = "glow")]
    Glow(GlowContext),
    /// WebGPU, Vulkan, Metal and DirectX.
    #[cfg(feature = "wgpu")]
    Wgpu(WgpuContext),
}

impl Context {
    /// Returns the glow specific context, or `None` if another backend is used.
    #[cfg(feature = "glow")]
    pub fn glow(&self) -> Option<&GlowContext> {
        match self {
            Self::Glow(context) => Some(context),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(_) => None,
        }
    }

    /// Returns the wgpu specific context, or `None` if another backend is used.
    #[cfg(feature = "wgpu")]
    pub fn wgpu(&self) -> Option<&WgpuContext> {
        match self {
            Self::Wgpu(context) => Some(context),
            #[cfg(feature = "glow")]
            Self::Glow(_) => None,
        }
    }

    // ------------------------------------------------------------------
    // Buffers
    // ------------------------------------------------------------------

    ///
    /// Creates a new buffer with room for `size_bytes` bytes, intended for the given `target` usage.
    /// `dynamic` hints that the contents are expected to be updated frequently. The `target` is
    /// needed by backends that must know the usage up front (e.g. wgpu); glow ignores it.
    ///
    pub fn create_buffer(&self, target: BufferTarget, size_bytes: u32, dynamic: bool) -> Buffer {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => Buffer::Glow(context.create_buffer(target, size_bytes, dynamic)),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => Buffer::Wgpu(context.create_buffer(target, size_bytes, dynamic)),
        }
    }

    /// Deletes the given buffer.
    pub fn delete_buffer(&self, buffer: &Buffer) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.delete_buffer(buffer.glow()),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.delete_buffer(buffer.wgpu()),
        }
    }

    ///
    /// Writes `data` into the given buffer starting at the given byte offset. The buffer must
    /// already be large enough to hold the data at that offset.
    ///
    pub fn write_buffer(&self, buffer: &Buffer, offset_bytes: u32, data: &[u8]) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.write_buffer(buffer.glow(), offset_bytes, data),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.write_buffer(buffer.wgpu(), offset_bytes, data),
        }
    }

    /// Binds the given buffer to the given target.
    // NOTE: part of the draw path, which is still GL-shaped and handled in a later milestone.
    pub unsafe fn bind_buffer(&self, target: BufferTarget, buffer: Option<&Buffer>) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.bind_buffer(target, buffer.map(|h| h.glow())),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.bind_buffer(target, buffer.map(|h| h.wgpu())),
        }
    }

    // ------------------------------------------------------------------
    // Textures and render buffers
    // ------------------------------------------------------------------

    /// Deletes the given texture.
    pub fn delete_texture(&self, texture: &Texture) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.delete_texture(texture.glow()),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.delete_texture(texture.wgpu()),
        }
    }

    ///
    /// Creates a 2D texture with immutable storage for the given format, size and number of mip
    /// levels. Sampling parameters are configured separately with [Context::set_parameters].
    ///
    pub fn create_texture_2d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
    ) -> Texture {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => {
                Texture::Glow(context.create_texture_2d(format, width, height, mip_levels))
            }
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => {
                Texture::Wgpu(context.create_texture_2d(format, width, height, mip_levels))
            }
        }
    }

    ///
    /// Writes the given level-0 pixel `data` into the given 2D texture and, if `mip_levels` is
    /// greater than one, regenerates its mip maps. The `data` must match the given `format` and
    /// size.
    ///
    pub fn write_texture_2d(
        &self,
        texture: &Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
        data: &[u8],
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => {
                context.write_texture_2d(texture.glow(), format, width, height, mip_levels, data)
            }
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => {
                context.write_texture_2d(texture.wgpu(), format, width, height, mip_levels, data)
            }
        }
    }

    ///
    /// Creates a 2D array texture with immutable storage. Sampling parameters are configured
    /// separately with [Context::set_parameters].
    ///
    pub fn create_texture_2d_array(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
    ) -> Texture {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => Texture::Glow(
                context.create_texture_2d_array(format, width, height, depth, mip_levels),
            ),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => Texture::Wgpu(
                context.create_texture_2d_array(format, width, height, depth, mip_levels),
            ),
        }
    }

    ///
    /// Writes level-0 pixel `data` into the given `layer` of a 2D array texture and, if
    /// `mip_levels` is greater than one, regenerates its mip maps.
    ///
    pub fn write_texture_2d_array(
        &self,
        texture: &Texture,
        format: TextureFormat,
        layer: u32,
        width: u32,
        height: u32,
        mip_levels: u32,
        data: &[u8],
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.write_texture_2d_array(
                texture.glow(),
                format,
                layer,
                width,
                height,
                mip_levels,
                data,
            ),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.write_texture_2d_array(
                texture.wgpu(),
                format,
                layer,
                width,
                height,
                mip_levels,
                data,
            ),
        }
    }

    ///
    /// Creates a 3D texture with immutable storage. Sampling parameters are configured separately
    /// with [Context::set_parameters].
    ///
    pub fn create_texture_3d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
    ) -> Texture {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => {
                Texture::Glow(context.create_texture_3d(format, width, height, depth, mip_levels))
            }
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => {
                Texture::Wgpu(context.create_texture_3d(format, width, height, depth, mip_levels))
            }
        }
    }

    ///
    /// Writes level-0 pixel `data` into the given 3D texture and, if `mip_levels` is greater than
    /// one, regenerates its mip maps.
    ///
    pub fn write_texture_3d(
        &self,
        texture: &Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
        data: &[u8],
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.write_texture_3d(
                texture.glow(),
                format,
                width,
                height,
                depth,
                mip_levels,
                data,
            ),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.write_texture_3d(
                texture.wgpu(),
                format,
                width,
                height,
                depth,
                mip_levels,
                data,
            ),
        }
    }

    ///
    /// Creates a cube map texture with immutable storage. Sampling parameters are configured
    /// separately with [Context::set_parameters].
    ///
    pub fn create_texture_cube_map(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
    ) -> Texture {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => {
                Texture::Glow(context.create_texture_cube_map(format, width, height, mip_levels))
            }
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => {
                Texture::Wgpu(context.create_texture_cube_map(format, width, height, mip_levels))
            }
        }
    }

    ///
    /// Writes level-0 pixel data into all 6 sides of a cube map texture and, if `mip_levels` is
    /// greater than one, regenerates its mip maps. The `sides` are given in the order right, left,
    /// top, bottom, front, back.
    ///
    pub fn write_texture_cube_map(
        &self,
        texture: &Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
        sides: [&[u8]; 6],
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.write_texture_cube_map(
                texture.glow(),
                format,
                width,
                height,
                mip_levels,
                sides,
            ),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.write_texture_cube_map(
                texture.wgpu(),
                format,
                width,
                height,
                mip_levels,
                sides,
            ),
        }
    }

    ///
    /// Creates a 2D depth texture with immutable storage (a single mip level, nearest filtering).
    ///
    pub fn create_depth_texture_2d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> Texture {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => Texture::Glow(
                context.create_depth_texture_2d(format, width, height, wrap_s, wrap_t),
            ),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => Texture::Wgpu(
                context.create_depth_texture_2d(format, width, height, wrap_s, wrap_t),
            ),
        }
    }

    /// Creates a 2D depth array texture with immutable storage (a single mip level).
    pub fn create_depth_texture_2d_array(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> Texture {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => Texture::Glow(
                context.create_depth_texture_2d_array(format, width, height, depth, wrap_s, wrap_t),
            ),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => Texture::Wgpu(
                context.create_depth_texture_2d_array(format, width, height, depth, wrap_s, wrap_t),
            ),
        }
    }

    /// Creates a cube map depth texture with immutable storage (a single mip level).
    pub fn create_depth_texture_cube_map(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        wrap_r: Wrapping,
    ) -> Texture {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => Texture::Glow(
                context
                    .create_depth_texture_cube_map(format, width, height, wrap_s, wrap_t, wrap_r),
            ),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => Texture::Wgpu(
                context
                    .create_depth_texture_cube_map(format, width, height, wrap_s, wrap_t, wrap_r),
            ),
        }
    }

    ///
    /// Creates a multisampled renderbuffer with storage for the given format, size and number of
    /// samples.
    ///
    pub fn create_renderbuffer_multisample(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        samples: u32,
    ) -> Renderbuffer {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => Renderbuffer::Glow(
                context.create_renderbuffer_multisample(format, width, height, samples),
            ),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => Renderbuffer::Wgpu(
                context.create_renderbuffer_multisample(format, width, height, samples),
            ),
        }
    }

    /// Makes `texture` available to the current program's sampler uniform at `location`, which is
    /// the `unit`-th texture used by that program. This combines what used to be the separate
    /// `active_texture`, `bind_texture` and sampler-index uniform calls; how the texture is actually
    /// made available to the shader (a bound texture unit for GL, a bind group entry for wgpu) is an
    /// internal detail of each backend.
    pub unsafe fn use_texture(
        &self,
        location: &UniformLocation,
        unit: u32,
        target: TextureTarget,
        texture: &Texture,
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => {
                context.use_texture(location.glow(), unit, target, texture.glow())
            }
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => {
                context.use_texture(location.wgpu(), unit, target, texture.wgpu())
            }
        }
    }

    /// Sets the sampling parameters for the given texture (binding it internally as needed).
    pub fn set_parameters(
        &self,
        target: TextureTarget,
        texture: &Texture,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        wrap_r: Option<Wrapping>,
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.set_parameters(
                target,
                texture.glow(),
                min_filter,
                mag_filter,
                mipmap,
                wrap_s,
                wrap_t,
                wrap_r,
            ),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.set_parameters(
                target,
                texture.wgpu(),
                min_filter,
                mag_filter,
                mipmap,
                wrap_s,
                wrap_t,
                wrap_r,
            ),
        }
    }

    /// Generates mip maps for the given texture (binding it internally as needed).
    pub unsafe fn generate_mipmap(&self, target: TextureTarget, texture: &Texture) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.generate_mipmap(target, texture.glow()),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.generate_mipmap(target, texture.wgpu()),
        }
    }

    /// Deletes the given render buffer.
    pub fn delete_renderbuffer(&self, renderbuffer: &Renderbuffer) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.delete_renderbuffer(renderbuffer.glow()),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.delete_renderbuffer(renderbuffer.wgpu()),
        }
    }

    // ------------------------------------------------------------------
    // Frame buffers
    // ------------------------------------------------------------------

    /// Creates a new frame buffer.
    pub unsafe fn create_framebuffer(&self) -> Result<Framebuffer, String> {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.create_framebuffer().map(Framebuffer::Glow),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.create_framebuffer().map(Framebuffer::Wgpu),
        }
    }

    /// Deletes the given frame buffer.
    pub fn delete_framebuffer(&self, framebuffer: &Framebuffer) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.delete_framebuffer(framebuffer.glow()),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.delete_framebuffer(framebuffer.wgpu()),
        }
    }

    /// Binds the given frame buffer (or the default frame buffer if `None`) to the given target and
    /// attaches the given color and depth images to it.
    ///
    /// The `color_attachments` are attached in order to `COLOR_ATTACHMENT0`, `COLOR_ATTACHMENT1`,
    /// etc. and become the frame buffer's draw buffers; `depth_attachment` is attached to the depth
    /// attachment point. Binding, draw-buffer selection and attachment are backend concerns kept
    /// internal to the implementation.
    pub unsafe fn use_framebuffer(
        &self,
        target: FramebufferTarget,
        framebuffer: Option<&Framebuffer>,
        color_attachments: &[FramebufferAttachment<'_>],
        depth_attachment: Option<FramebufferAttachment<'_>>,
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.use_framebuffer(
                target,
                framebuffer.map(|h| h.glow()),
                color_attachments,
                depth_attachment,
            ),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.use_framebuffer(
                target,
                framebuffer.map(|h| h.wgpu()),
                color_attachments,
                depth_attachment,
            ),
        }
    }

    /// Reads pixels from the currently bound frame buffer into the given byte slice.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn read_pixels(
        &self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        format: PixelFormat,
        data_type: ComponentType,
        pixels: &mut [u8],
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => {
                context.read_pixels(x, y, width, height, format, data_type, pixels)
            }
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => {
                context.read_pixels(x, y, width, height, format, data_type, pixels)
            }
        }
    }

    /// Blits from the read frame buffer to the draw frame buffer.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn blit_framebuffer(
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
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.blit_framebuffer(
                src_x0, src_y0, src_x1, src_y1, dst_x0, dst_y0, dst_x1, dst_y1, mask, filter,
            ),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.blit_framebuffer(
                src_x0, src_y0, src_x1, src_y1, dst_x0, dst_y0, dst_x1, dst_y1, mask, filter,
            ),
        }
    }

    // ------------------------------------------------------------------
    // Shaders and programs
    // ------------------------------------------------------------------

    ///
    /// Compiles and links a shader program from the given vertex and fragment shader GLSL source,
    /// returning the program handle together with its reflected vertex attribute and uniform
    /// locations. The backend is responsible for adding any required source header (e.g. the GLSL
    /// version directive).
    ///
    pub fn create_program(
        &self,
        vertex_shader_source: &str,
        fragment_shader_source: &str,
    ) -> Result<CompiledProgram, CoreError> {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => {
                context.create_program(vertex_shader_source, fragment_shader_source)
            }
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => {
                context.create_program(vertex_shader_source, fragment_shader_source)
            }
        }
    }

    /// Deletes the given shader program.
    pub fn delete_program(&self, program: &Program) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.delete_program(program.glow()),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.delete_program(program.wgpu()),
        }
    }

    /// Makes the given program (or none) the current program.
    pub unsafe fn use_program(&self, program: Option<&Program>) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.use_program(program.map(|h| h.glow())),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.use_program(program.map(|h| h.wgpu())),
        }
    }

    /// Returns the index of the uniform block with the given name.
    pub unsafe fn get_uniform_block_index(&self, program: &Program, name: &str) -> Option<u32> {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.get_uniform_block_index(program.glow(), name),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.get_uniform_block_index(program.wgpu(), name),
        }
    }

    /// Binds the given uniform block index to the given binding point.
    pub unsafe fn uniform_block_binding(&self, program: &Program, index: u32, binding: u32) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.uniform_block_binding(program.glow(), index, binding),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.uniform_block_binding(program.wgpu(), index, binding),
        }
    }

    // ------------------------------------------------------------------
    // Vertex attributes
    // ------------------------------------------------------------------

    /// Associates the given vertex buffer with the vertex shader attribute at `location`, so that
    /// each value is used once per vertex. `data_type`, `size` (number of components) and
    /// `normalized` describe the layout of one attribute value. The vertex array machinery this
    /// requires is an internal detail of each backend.
    pub unsafe fn use_vertex_buffer(
        &self,
        location: u32,
        buffer: &Buffer,
        data_type: ComponentType,
        size: u32,
        normalized: bool,
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => {
                context.use_vertex_buffer(location, buffer.glow(), data_type, size, normalized)
            }
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => {
                context.use_vertex_buffer(location, buffer.wgpu(), data_type, size, normalized)
            }
        }
    }

    /// Same as [Context::use_vertex_buffer] except each value is used once per instance.
    pub unsafe fn use_instance_buffer(
        &self,
        location: u32,
        buffer: &Buffer,
        data_type: ComponentType,
        size: u32,
        normalized: bool,
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => {
                context.use_instance_buffer(location, buffer.glow(), data_type, size, normalized)
            }
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => {
                context.use_instance_buffer(location, buffer.wgpu(), data_type, size, normalized)
            }
        }
    }

    /// Associates the given index (element) buffer so it is used as the source of indices by the
    /// following `draw_elements` call. The vertex array machinery this requires is an internal
    /// detail of each backend.
    pub unsafe fn use_index_buffer(&self, buffer: &Buffer) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.use_index_buffer(buffer.glow()),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.use_index_buffer(buffer.wgpu()),
        }
    }

    /// Associates the given uniform buffer with the uniform block binding point at `index`, so it
    /// is used by the shader's uniform block bound to the same index. How the binding point is
    /// represented is an internal detail of each backend.
    pub unsafe fn use_uniform_buffer(&self, index: u32, buffer: &Buffer) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.use_uniform_buffer(index, buffer.glow()),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.use_uniform_buffer(index, buffer.wgpu()),
        }
    }

    /// Tears down the vertex attributes at the given locations after a draw, undoing the state set
    /// up by [Context::use_vertex_buffer] and [Context::use_instance_buffer].
    pub unsafe fn clear_vertex_attributes(&self, locations: &[u32]) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.clear_vertex_attributes(locations),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.clear_vertex_attributes(locations),
        }
    }

    // ------------------------------------------------------------------
    // Drawing
    // ------------------------------------------------------------------

    /// Draws primitives from array data.
    pub unsafe fn draw_arrays(&self, mode: Primitive, first: i32, count: i32) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.draw_arrays(mode, first, count),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.draw_arrays(mode, first, count),
        }
    }

    /// Draws instanced primitives from array data.
    pub unsafe fn draw_arrays_instanced(
        &self,
        mode: Primitive,
        first: i32,
        count: i32,
        instance_count: i32,
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => {
                context.draw_arrays_instanced(mode, first, count, instance_count)
            }
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => {
                context.draw_arrays_instanced(mode, first, count, instance_count)
            }
        }
    }

    /// Draws primitives from element (index) data.
    pub unsafe fn draw_elements(
        &self,
        mode: Primitive,
        count: i32,
        element_type: ComponentType,
        offset: i32,
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.draw_elements(mode, count, element_type, offset),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.draw_elements(mode, count, element_type, offset),
        }
    }

    /// Draws instanced primitives from element (index) data.
    pub unsafe fn draw_elements_instanced(
        &self,
        mode: Primitive,
        count: i32,
        element_type: ComponentType,
        offset: i32,
        instance_count: i32,
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => {
                context.draw_elements_instanced(mode, count, element_type, offset, instance_count)
            }
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => {
                context.draw_elements_instanced(mode, count, element_type, offset, instance_count)
            }
        }
    }

    // ------------------------------------------------------------------
    // Uniforms
    // ------------------------------------------------------------------

    /// Sets a `u32` uniform (length 1).
    pub unsafe fn uniform_1_u32_slice(&self, location: Option<&UniformLocation>, v: &[u32]) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.uniform_1_u32_slice(location.map(|h| h.glow()), v),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.uniform_1_u32_slice(location.map(|h| h.wgpu()), v),
        }
    }
    /// Sets a `uvec2` uniform.
    pub unsafe fn uniform_2_u32_slice(&self, location: Option<&UniformLocation>, v: &[u32]) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.uniform_2_u32_slice(location.map(|h| h.glow()), v),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.uniform_2_u32_slice(location.map(|h| h.wgpu()), v),
        }
    }
    /// Sets a `uvec3` uniform.
    pub unsafe fn uniform_3_u32_slice(&self, location: Option<&UniformLocation>, v: &[u32]) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.uniform_3_u32_slice(location.map(|h| h.glow()), v),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.uniform_3_u32_slice(location.map(|h| h.wgpu()), v),
        }
    }
    /// Sets a `uvec4` uniform.
    pub unsafe fn uniform_4_u32_slice(&self, location: Option<&UniformLocation>, v: &[u32]) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.uniform_4_u32_slice(location.map(|h| h.glow()), v),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.uniform_4_u32_slice(location.map(|h| h.wgpu()), v),
        }
    }

    /// Sets an `i32` uniform (length 1).
    pub unsafe fn uniform_1_i32_slice(&self, location: Option<&UniformLocation>, v: &[i32]) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.uniform_1_i32_slice(location.map(|h| h.glow()), v),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.uniform_1_i32_slice(location.map(|h| h.wgpu()), v),
        }
    }
    /// Sets an `ivec2` uniform.
    pub unsafe fn uniform_2_i32_slice(&self, location: Option<&UniformLocation>, v: &[i32]) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.uniform_2_i32_slice(location.map(|h| h.glow()), v),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.uniform_2_i32_slice(location.map(|h| h.wgpu()), v),
        }
    }
    /// Sets an `ivec3` uniform.
    pub unsafe fn uniform_3_i32_slice(&self, location: Option<&UniformLocation>, v: &[i32]) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.uniform_3_i32_slice(location.map(|h| h.glow()), v),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.uniform_3_i32_slice(location.map(|h| h.wgpu()), v),
        }
    }
    /// Sets an `ivec4` uniform.
    pub unsafe fn uniform_4_i32_slice(&self, location: Option<&UniformLocation>, v: &[i32]) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.uniform_4_i32_slice(location.map(|h| h.glow()), v),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.uniform_4_i32_slice(location.map(|h| h.wgpu()), v),
        }
    }

    /// Sets an `f32` uniform (length 1).
    pub unsafe fn uniform_1_f32_slice(&self, location: Option<&UniformLocation>, v: &[f32]) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.uniform_1_f32_slice(location.map(|h| h.glow()), v),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.uniform_1_f32_slice(location.map(|h| h.wgpu()), v),
        }
    }
    /// Sets a `vec2` uniform.
    pub unsafe fn uniform_2_f32_slice(&self, location: Option<&UniformLocation>, v: &[f32]) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.uniform_2_f32_slice(location.map(|h| h.glow()), v),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.uniform_2_f32_slice(location.map(|h| h.wgpu()), v),
        }
    }
    /// Sets a `vec3` uniform.
    pub unsafe fn uniform_3_f32_slice(&self, location: Option<&UniformLocation>, v: &[f32]) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.uniform_3_f32_slice(location.map(|h| h.glow()), v),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.uniform_3_f32_slice(location.map(|h| h.wgpu()), v),
        }
    }
    /// Sets a `vec4` uniform.
    pub unsafe fn uniform_4_f32_slice(&self, location: Option<&UniformLocation>, v: &[f32]) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.uniform_4_f32_slice(location.map(|h| h.glow()), v),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.uniform_4_f32_slice(location.map(|h| h.wgpu()), v),
        }
    }

    /// Sets a `mat2` uniform.
    pub unsafe fn uniform_matrix_2_f32_slice(
        &self,
        location: Option<&UniformLocation>,
        transpose: bool,
        v: &[f32],
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => {
                context.uniform_matrix_2_f32_slice(location.map(|h| h.glow()), transpose, v)
            }
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => {
                context.uniform_matrix_2_f32_slice(location.map(|h| h.wgpu()), transpose, v)
            }
        }
    }
    /// Sets a `mat3` uniform.
    pub unsafe fn uniform_matrix_3_f32_slice(
        &self,
        location: Option<&UniformLocation>,
        transpose: bool,
        v: &[f32],
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => {
                context.uniform_matrix_3_f32_slice(location.map(|h| h.glow()), transpose, v)
            }
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => {
                context.uniform_matrix_3_f32_slice(location.map(|h| h.wgpu()), transpose, v)
            }
        }
    }
    /// Sets a `mat4` uniform.
    pub unsafe fn uniform_matrix_4_f32_slice(
        &self,
        location: Option<&UniformLocation>,
        transpose: bool,
        v: &[f32],
    ) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => {
                context.uniform_matrix_4_f32_slice(location.map(|h| h.glow()), transpose, v)
            }
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => {
                context.uniform_matrix_4_f32_slice(location.map(|h| h.wgpu()), transpose, v)
            }
        }
    }

    // ------------------------------------------------------------------
    // Render states, clearing and misc
    // ------------------------------------------------------------------

    /// Sets the scissor test (see [ScissorBox]).
    pub fn set_scissor(&self, scissor_box: ScissorBox) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.set_scissor(scissor_box),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.set_scissor(scissor_box),
        }
    }

    /// Sets the viewport (see [Viewport]).
    pub fn set_viewport(&self, viewport: Viewport) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.set_viewport(viewport),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.set_viewport(viewport),
        }
    }

    /// Sets the write mask (see [WriteMask]).
    pub fn set_write_mask(&self, write_mask: WriteMask) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.set_write_mask(write_mask),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.set_write_mask(write_mask),
        }
    }

    /// Sets the render states (see [RenderStates]).
    pub fn set_render_states(&self, render_states: RenderStates) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.set_render_states(render_states),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.set_render_states(render_states),
        }
    }

    /// Sets the clear color.
    pub unsafe fn clear_color(&self, red: f32, green: f32, blue: f32, alpha: f32) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.clear_color(red, green, blue, alpha),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.clear_color(red, green, blue, alpha),
        }
    }

    /// Sets the clear depth.
    pub unsafe fn clear_depth_f32(&self, depth: f32) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.clear_depth_f32(depth),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.clear_depth_f32(depth),
        }
    }

    /// Clears the buffers indicated by the given mask.
    pub unsafe fn clear(&self, mask: ClearMask) {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.clear(mask),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.clear(mask),
        }
    }

    /// Returns the maximum number of samples supported for multisample render targets.
    pub fn max_samples(&self) -> u32 {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.max_samples(),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.max_samples(),
        }
    }

    ///
    /// Returns an error if a GPU-side error has happened while rendering.
    ///
    pub fn error_check(&self) -> Result<(), CoreError> {
        match self {
            #[cfg(feature = "glow")]
            Self::Glow(context) => context.error_check(),
            #[cfg(feature = "wgpu")]
            Self::Wgpu(context) => context.error_check(),
        }
    }
}
