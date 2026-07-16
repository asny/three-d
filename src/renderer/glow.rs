//!
//! The [renderer](crate::renderer) types specialized to the [GlowContext](crate::core::GlowContext)
//! (OpenGL/WebGL) backend.
//!
//! Every type in [renderer](crate::renderer) that is generic over the graphics
//! [Context](crate::core::Context) is re-exported here as an alias fixed to
//! [GlowContext](crate::core::GlowContext), keeping the same name. This lets you refer to, for
//! example, [`Mesh`] instead of `Mesh<GlowContext>`. All types that do not depend on a specific
//! context are re-exported unchanged, and the matching [core::glow](crate::core::glow) module is
//! re-exported as well.
//!
//! Note that the traits which are generic over the context ([Geometry], [Material], [Effect],
//! [Object] and [Light]) cannot be aliased on stable Rust and are therefore re-exported unchanged.
//!
#![allow(missing_docs)]

// Re-export the matching core module (all core types specialized to GlowContext plus the
// context-independent core types).
pub use crate::core::glow::*;

// Re-export the context-independent renderer types. These submodule globs do not re-export the core
// module, so they do not conflict with the `core::glow` re-export above. The context-generic types
// they bring in are shadowed by the aliases further down.
pub use super::control::*;
pub use super::effect::*;
pub use super::geometry::*;
pub use super::light::*;
pub use super::material::*;
pub use super::object::*;
pub use super::shader_ids::*;
#[cfg(feature = "text")]
pub use super::text::*;
pub use super::viewer::*;

// Free functions and context-independent types defined directly in the renderer module.
pub use super::{
    apply_screen_effect, apply_screen_material, cmp_render_order, pick, ray_intersect,
    render_with_effect, render_with_material, IntersectionResult, RendererError,
};

// ------------------------------------------------------------------
// Lights
// ------------------------------------------------------------------

pub type AmbientLight = super::AmbientLight<crate::core::GlowContext>;
pub type DirectionalLight = super::DirectionalLight<crate::core::GlowContext>;
pub type SpotLight = super::SpotLight<crate::core::GlowContext>;
pub type Environment = super::Environment<crate::core::GlowContext>;

// ------------------------------------------------------------------
// Materials
// ------------------------------------------------------------------

pub type ColorMaterial = super::ColorMaterial<crate::core::GlowContext>;
pub type ORMMaterial = super::ORMMaterial<crate::core::GlowContext>;
pub type PhysicalMaterial = super::PhysicalMaterial<crate::core::GlowContext>;
pub type DeferredPhysicalMaterial = super::DeferredPhysicalMaterial<crate::core::GlowContext>;
pub type NormalMaterial = super::NormalMaterial<crate::core::GlowContext>;
pub type IsosurfaceMaterial = super::IsosurfaceMaterial<crate::core::GlowContext>;
pub type SkyboxMaterial = super::SkyboxMaterial<crate::core::GlowContext>;
pub type Texture2DRef = super::Texture2DRef<crate::core::GlowContext>;

// ------------------------------------------------------------------
// Geometries
// ------------------------------------------------------------------

pub type Mesh = super::Mesh<crate::core::GlowContext>;
pub type InstancedMesh = super::InstancedMesh<crate::core::GlowContext>;
pub type Line = super::Line<crate::core::GlowContext>;
pub type Rectangle = super::Rectangle<crate::core::GlowContext>;
pub type Circle = super::Circle<crate::core::GlowContext>;
pub type BoundingBox = super::BoundingBox<crate::core::GlowContext>;
pub type Sprites = super::Sprites<crate::core::GlowContext>;
pub type ParticleSystem = super::ParticleSystem<crate::core::GlowContext>;
pub type TriangleBuffer = super::TriangleBuffer<crate::core::GlowContext>;

// ------------------------------------------------------------------
// Objects
// ------------------------------------------------------------------

pub type Axes = super::Axes<crate::core::GlowContext>;
pub type Skybox = super::Skybox<crate::core::GlowContext>;
pub type Imposters = super::Imposters<crate::core::GlowContext>;
pub type Wireframe = super::Wireframe<crate::core::GlowContext>;
pub type Model<M> = super::Model<crate::core::GlowContext, M>;
pub type ModelPart<M> = super::ModelPart<crate::core::GlowContext, M>;
pub type InstancedModel<M> = super::InstancedModel<crate::core::GlowContext, M>;
pub type InstancedModelPart<M> = super::InstancedModelPart<crate::core::GlowContext, M>;
pub type Terrain<M> = super::Terrain<crate::core::GlowContext, M>;
pub type VoxelGrid<M> = super::VoxelGrid<crate::core::GlowContext, M>;
pub type Water<M> = super::Water<crate::core::GlowContext, M>;

// ------------------------------------------------------------------
// Effects
// ------------------------------------------------------------------

pub type WaterEffect = super::WaterEffect<crate::core::GlowContext>;
pub type Background = super::Background<crate::core::GlowContext>;
