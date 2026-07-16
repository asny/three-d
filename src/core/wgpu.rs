//!
//! The [core](crate::core) types specialized to the [WgpuContext](super::WgpuContext) backend.
//!
//! Every type in [core](crate::core) that is generic over the graphics [Context](super::Context) is
//! re-exported here as an alias fixed to [WgpuContext](super::WgpuContext), keeping the same name.
//! This lets you refer to, for example, [`Program`] instead of `Program<WgpuContext>`. All types
//! that do not depend on a specific context are re-exported unchanged.
//!
#![allow(missing_docs)]

// Re-export everything from the core module that does not depend on a specific context. The
// context-generic types are shadowed by the aliases below.
pub use super::*;

// ------------------------------------------------------------------
// Programs
// ------------------------------------------------------------------

pub type Program = super::Program<super::WgpuContext>;
pub type CompiledProgram = super::CompiledProgram<super::WgpuContext>;

// ------------------------------------------------------------------
// Buffers
// ------------------------------------------------------------------

pub type VertexBuffer<T> = super::VertexBuffer<T, super::WgpuContext>;
pub type InstanceBuffer<T> = super::InstanceBuffer<T, super::WgpuContext>;
pub type ElementBuffer<T> = super::ElementBuffer<T, super::WgpuContext>;
pub type UniformBuffer = super::UniformBuffer<super::WgpuContext>;

// ------------------------------------------------------------------
// Textures
// ------------------------------------------------------------------

pub type Texture2D = super::Texture2D<super::WgpuContext>;
pub type Texture2DArray = super::Texture2DArray<super::WgpuContext>;
pub type Texture3D = super::Texture3D<super::WgpuContext>;
pub type TextureCubeMap = super::TextureCubeMap<super::WgpuContext>;
pub type Texture2DMultisample = super::Texture2DMultisample<super::WgpuContext>;
pub type DepthTexture2D = super::DepthTexture2D<super::WgpuContext>;
pub type DepthTexture2DArray = super::DepthTexture2DArray<super::WgpuContext>;
pub type DepthTextureCubeMap = super::DepthTextureCubeMap<super::WgpuContext>;
pub type DepthTexture2DMultisample = super::DepthTexture2DMultisample<super::WgpuContext>;
pub type ColorTexture<'a> = super::ColorTexture<'a, super::WgpuContext>;
pub type DepthTexture<'a> = super::DepthTexture<'a, super::WgpuContext>;

// ------------------------------------------------------------------
// Render targets
// ------------------------------------------------------------------

pub type RenderTarget<'a> = super::RenderTarget<'a, super::WgpuContext>;
pub type ColorTarget<'a> = super::ColorTarget<'a, super::WgpuContext>;
pub type DepthTarget<'a> = super::DepthTarget<'a, super::WgpuContext>;
pub type RenderTargetMultisample<C, D> = super::RenderTargetMultisample<super::WgpuContext, C, D>;
pub type ColorTargetMultisample<C> = super::ColorTargetMultisample<super::WgpuContext, C>;
pub type DepthTargetMultisample<D> = super::DepthTargetMultisample<super::WgpuContext, D>;

// ------------------------------------------------------------------
// Frame buffer attachments
// ------------------------------------------------------------------

pub type FramebufferAttachment<'a> = super::FramebufferAttachment<'a, super::WgpuContext>;
