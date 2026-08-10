use crate::renderer::*;

///
/// A combination of a [Geometry] and a [Material] which implements [Object].
/// Use this to combine any [geometry] and [material] into an object that can be used in a render function for example [RenderTarget::render].
/// The only requirement is that the geometry provides all the per vertex information (normals, uv coordinates, etc.) that the material requires.
///
pub struct Gm<G, M> {
    /// The geometry
    pub geometry: G,
    /// The material applied to the geometry
    pub material: M,
}

impl<G, M> Gm<G, M> {
    ///
    /// Creates a new [Gm] from a geometry and material.
    ///
    pub fn new(geometry: G, material: M) -> Self {
        Self { geometry, material }
    }
}

impl<'a, G, M> IntoIterator for &'a Gm<G, M>
where
    G: ContextType,
    Gm<G, M>: Object<G::Ctx>,
{
    type Item = &'a dyn Object<G::Ctx>;
    type IntoIter = std::iter::Once<&'a dyn Object<G::Ctx>>;

    fn into_iter(self) -> Self::IntoIter {
        std::iter::once(self as &dyn Object<G::Ctx>)
    }
}

impl<G: Clone, M: Clone> Clone for Gm<G, M> {
    fn clone(&self) -> Self {
        Self {
            geometry: self.geometry.clone(),
            material: self.material.clone(),
        }
    }
}

use std::ops::Deref;
impl<G, M> std::ops::Deref for Gm<G, M> {
    type Target = G;
    fn deref(&self) -> &Self::Target {
        &self.geometry
    }
}

impl<G, M> std::ops::DerefMut for Gm<G, M> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.geometry
    }
}

impl<C: Context, G: Geometry<C>, M: Material<C>> Geometry<C> for Gm<G, M> {
    impl_geometry_body!(deref);

    fn animate(&mut self, time: f32) {
        self.geometry.animate(time)
    }
}

impl<C: Context, G: Geometry<C>, M: Material<C>> Object<C> for Gm<G, M> {
    fn render(&self, viewer: &dyn Viewer, lights: &[&dyn Light<C>]) {
        self.render_with_material(&self.material, viewer, lights)
    }

    fn material_type(&self) -> MaterialType {
        self.material.material_type()
    }
}

impl<G: ContextType, M> ContextType for Gm<G, M> {
    type Ctx = G::Ctx;
}

macro_rules! impl_context_type {
    ($($ty:ident),* $(,)?) => {
        $(
            impl<C: Context> ContextType for $ty<C> {
                type Ctx = C;
            }
        )*
    };
}

impl_context_type!(
    Mesh,
    InstancedMesh,
    Sprites,
    ParticleSystem,
    BoundingBox,
    Line,
    Rectangle,
    Circle,
    Skybox,
    Imposters,
    Wireframe,
    Axes,
);

impl<C: Context, M: Material<C>> ContextType for ModelPart<C, M> {
    type Ctx = C;
}

impl<C: Context, M: Material<C>> ContextType for InstancedModelPart<C, M> {
    type Ctx = C;
}

impl<C: Context, M: Material<C>> ContextType for VoxelGrid<C, M> {
    type Ctx = C;
}
