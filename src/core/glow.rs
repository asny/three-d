//!
//! The [core](crate::core) types specialized to the [GlowContext](super::GlowContext) (OpenGL/WebGL)
//! backend.
//!
//! Every type in [core](crate::core) that is generic over the graphics [Context](super::Context) is
//! re-exported here as an alias fixed to [GlowContext](super::GlowContext), keeping the same name.
//! This lets you refer to, for example, [`Program`] instead of `Program<GlowContext>`. All types
//! that do not depend on a specific context are re-exported unchanged.
//!
#![allow(missing_docs)]

// Re-export everything from the core module that does not depend on a specific context. The
// context-generic types are shadowed by the aliases below.
pub use super::*;

// ------------------------------------------------------------------
// Programs
// ------------------------------------------------------------------

pub type Program = super::Program<super::GlowContext>;
pub type CompiledProgram = super::CompiledProgram<super::GlowContext>;

// ------------------------------------------------------------------
// Buffers
// ------------------------------------------------------------------

pub type VertexBuffer<T> = super::VertexBuffer<T, super::GlowContext>;
pub type InstanceBuffer<T> = super::InstanceBuffer<T, super::GlowContext>;
pub type ElementBuffer<T> = super::ElementBuffer<T, super::GlowContext>;
pub type UniformBuffer = super::UniformBuffer<super::GlowContext>;

// ------------------------------------------------------------------
// Textures
// ------------------------------------------------------------------

pub type Texture2D = super::Texture2D<super::GlowContext>;
pub type Texture2DArray = super::Texture2DArray<super::GlowContext>;
pub type Texture3D = super::Texture3D<super::GlowContext>;
pub type TextureCubeMap = super::TextureCubeMap<super::GlowContext>;
pub type Texture2DMultisample = super::Texture2DMultisample<super::GlowContext>;
pub type DepthTexture2D = super::DepthTexture2D<super::GlowContext>;
pub type DepthTexture2DArray = super::DepthTexture2DArray<super::GlowContext>;
pub type DepthTextureCubeMap = super::DepthTextureCubeMap<super::GlowContext>;
pub type DepthTexture2DMultisample = super::DepthTexture2DMultisample<super::GlowContext>;
pub type ColorTexture<'a> = super::ColorTexture<'a, super::GlowContext>;
pub type DepthTexture<'a> = super::DepthTexture<'a, super::GlowContext>;

// ------------------------------------------------------------------
// Render targets
// ------------------------------------------------------------------

pub type RenderTarget<'a> = super::RenderTarget<'a, super::GlowContext>;
pub type ColorTarget<'a> = super::ColorTarget<'a, super::GlowContext>;
pub type DepthTarget<'a> = super::DepthTarget<'a, super::GlowContext>;
pub type RenderTargetMultisample<C, D> = super::RenderTargetMultisample<super::GlowContext, C, D>;
pub type ColorTargetMultisample<C> = super::ColorTargetMultisample<super::GlowContext, C>;
pub type DepthTargetMultisample<D> = super::DepthTargetMultisample<super::GlowContext, D>;

// ------------------------------------------------------------------
// Frame buffer attachments
// ------------------------------------------------------------------

pub type FramebufferAttachment<'a> = super::FramebufferAttachment<'a, super::GlowContext>;
