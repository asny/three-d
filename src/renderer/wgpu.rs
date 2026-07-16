//!
//! The [renderer](crate::renderer) types specialized to the [WgpuContext](crate::core::WgpuContext)
//! backend.
//!
//! Every type in [renderer](crate::renderer) that is generic over the graphics
//! [Context](crate::core::Context) is re-exported here as an alias fixed to
//! [WgpuContext](crate::core::WgpuContext), keeping the same name. This lets you refer to, for
//! example, [`Mesh`] instead of `Mesh<WgpuContext>`. All types that do not depend on a specific
//! context are re-exported unchanged, and the matching [core::wgpu](crate::core::wgpu) module is
//! re-exported as well.
//!
//! Note that the traits which are generic over the context ([Geometry], [Material], [Effect],
//! [Object] and [Light]) cannot be aliased on stable Rust and are therefore re-exported unchanged.
//!
#![allow(missing_docs)]

// Re-export the matching core module (all core types specialized to WgpuContext plus the
// context-independent core types).
pub use crate::core::wgpu::*;

// Re-export the context-independent renderer types. These submodule globs do not re-export the core
// module, so they do not conflict with the `core::wgpu` re-export above. The context-generic types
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

pub type AmbientLight = super::AmbientLight<crate::core::WgpuContext>;
pub type DirectionalLight = super::DirectionalLight<crate::core::WgpuContext>;
pub type SpotLight = super::SpotLight<crate::core::WgpuContext>;
pub type Environment = super::Environment<crate::core::WgpuContext>;

// ------------------------------------------------------------------
// Materials
// ------------------------------------------------------------------

pub type ColorMaterial = super::ColorMaterial<crate::core::WgpuContext>;
pub type ORMMaterial = super::ORMMaterial<crate::core::WgpuContext>;
pub type PhysicalMaterial = super::PhysicalMaterial<crate::core::WgpuContext>;
pub type DeferredPhysicalMaterial = super::DeferredPhysicalMaterial<crate::core::WgpuContext>;
pub type NormalMaterial = super::NormalMaterial<crate::core::WgpuContext>;
pub type IsosurfaceMaterial = super::IsosurfaceMaterial<crate::core::WgpuContext>;
pub type SkyboxMaterial = super::SkyboxMaterial<crate::core::WgpuContext>;
pub type Texture2DRef = super::Texture2DRef<crate::core::WgpuContext>;

// ------------------------------------------------------------------
// Geometries
// ------------------------------------------------------------------

pub type Mesh = super::Mesh<crate::core::WgpuContext>;
pub type InstancedMesh = super::InstancedMesh<crate::core::WgpuContext>;
pub type Line = super::Line<crate::core::WgpuContext>;
pub type Rectangle = super::Rectangle<crate::core::WgpuContext>;
pub type Circle = super::Circle<crate::core::WgpuContext>;
pub type BoundingBox = super::BoundingBox<crate::core::WgpuContext>;
pub type Sprites = super::Sprites<crate::core::WgpuContext>;
pub type ParticleSystem = super::ParticleSystem<crate::core::WgpuContext>;
pub type TriangleBuffer = super::TriangleBuffer<crate::core::WgpuContext>;

// ------------------------------------------------------------------
// Objects
// ------------------------------------------------------------------

pub type Axes = super::Axes<crate::core::WgpuContext>;
pub type Skybox = super::Skybox<crate::core::WgpuContext>;
pub type Imposters = super::Imposters<crate::core::WgpuContext>;
pub type Wireframe = super::Wireframe<crate::core::WgpuContext>;
pub type Model<M> = super::Model<crate::core::WgpuContext, M>;
pub type ModelPart<M> = super::ModelPart<crate::core::WgpuContext, M>;
pub type InstancedModel<M> = super::InstancedModel<crate::core::WgpuContext, M>;
pub type InstancedModelPart<M> = super::InstancedModelPart<crate::core::WgpuContext, M>;
pub type Terrain<M> = super::Terrain<crate::core::WgpuContext, M>;
pub type VoxelGrid<M> = super::VoxelGrid<crate::core::WgpuContext, M>;
pub type Water<M> = super::Water<crate::core::WgpuContext, M>;

// ------------------------------------------------------------------
// Effects
// ------------------------------------------------------------------

pub type WaterEffect = super::WaterEffect<crate::core::WgpuContext>;
pub type Background = super::Background<crate::core::WgpuContext>;
