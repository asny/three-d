use crate::renderer::*;
pub use three_d_asset::Model as CpuModel;

///
/// Part of a [Model] consisting of a [Mesh], some type of [material] and a set of possible animations.
/// Can be converted to a [Gm] using [Into] if the animations are not needed.
///
pub struct ModelPart<C: Context, M: Material<C>> {
    gm: Gm<Mesh<C>, M>,
    animations: Vec<KeyFrameAnimation>,
}

impl<C: Context, M: Material<C>> ModelPart<C, M> {
    ///
    /// Returns a list of unique names for the animations for this model part. Use these names as input to [Self::choose_animation].
    ///
    pub fn animations(&self) -> Vec<Option<String>> {
        self.animations
            .iter()
            .map(|animation| animation.name.clone())
            .collect()
    }

    ///
    /// Specifies the animation to use when [Geometry::animate] is called. Use the [Self::animations] method to get a list of possible animations.
    ///
    pub fn choose_animation(&mut self, animation_name: Option<&str>) {
        if let Some(animation) = self
            .animations
            .iter()
            .find(|a| animation_name == a.name.as_deref())
            .cloned()
        {
            self.set_animation(move |time| animation.transformation(time));
        }
    }
}

use std::ops::Deref;
impl<C: Context, M: Material<C>> Deref for ModelPart<C, M> {
    type Target = Gm<Mesh<C>, M>;
    fn deref(&self) -> &Self::Target {
        &self.gm
    }
}

impl<C: Context, M: Material<C>> std::ops::DerefMut for ModelPart<C, M> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.gm
    }
}

impl<C: Context, M: Material<C>> From<ModelPart<C, M>> for Gm<Mesh<C>, M> {
    fn from(value: ModelPart<C, M>) -> Self {
        value.gm
    }
}

impl<C: Context, M: Material<C>> Geometry<C> for ModelPart<C, M> {
    impl_geometry_body!(deref);

    fn animate(&mut self, time: f32) {
        self.gm.animate(time)
    }
}

impl<C: Context, M: Material<C>> Object<C> for ModelPart<C, M> {
    impl_object_body!(deref);
}

impl<'a, C: Context, M: Material<C>> IntoIterator for &'a ModelPart<C, M> {
    type Item = &'a dyn Object<C>;
    type IntoIter = std::iter::Once<&'a dyn Object<C>>;

    fn into_iter(self) -> Self::IntoIter {
        std::iter::once(&self.gm as &dyn Object<C>)
    }
}

///
/// A 3D model consisting of a set of [ModelPart]s.
///
pub struct Model<C: Context, M: Material<C>>(Vec<ModelPart<C, M>>);

impl<'a, C: Context, M: Material<C>> IntoIterator for &'a Model<C, M> {
    type Item = &'a dyn Object<C>;
    type IntoIter = std::vec::IntoIter<&'a dyn Object<C>>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
            .map(|m| m as &dyn Object<C>)
            .collect::<Vec<_>>()
            .into_iter()
    }
}

impl<C: Context, M: Material<C> + FromCpuMaterial<C> + Clone + Default> Model<C, M> {
    ///
    /// Constructs a [Model] from a [CpuModel], ie. constructs a list of [Gm]s with a [Mesh] as geometry (constructed from the [CpuMesh]es in the [CpuModel]) and
    /// a [material] type specified by the generic parameter which implement [FromCpuMaterial] (constructed from the [CpuMaterial]s in the [CpuModel]).
    ///
    pub fn new(context: &C, cpu_model: &CpuModel) -> Result<Self, RendererError> {
        let materials = cpu_model
            .materials
            .iter()
            .map(|m| M::from_cpu_material(context, m))
            .collect::<Vec<_>>();
        let mut gms = Vec::new();
        for primitive in cpu_model.geometries.iter() {
            if let CpuGeometry::Triangles(geometry) = &primitive.geometry {
                let material = if let Some(material_index) = primitive.material_index {
                    materials
                        .get(material_index)
                        .ok_or_else(|| {
                            RendererError::MissingMaterial(
                                material_index.to_string(),
                                primitive.name.clone(),
                            )
                        })?
                        .clone()
                } else {
                    M::default()
                };
                let mut gm = Gm {
                    geometry: Mesh::new(context, geometry),
                    material,
                };
                gm.set_transformation(primitive.transformation);
                gms.push(ModelPart {
                    gm,
                    animations: primitive.animations.clone(),
                });
            }
        }
        let mut model = Self(gms);
        if let Some(animation_name) = model.animations().first().cloned() {
            model.choose_animation(animation_name.as_deref());
        }
        Ok(model)
    }

    ///
    /// Returns a list of unique names for the animations in this model. Use these names as input to [Self::choose_animation].
    ///
    pub fn animations(&self) -> Vec<Option<String>> {
        let mut set = std::collections::HashSet::new();
        for model_part in self.0.iter() {
            set.extend(model_part.animations());
        }
        set.into_iter().collect()
    }

    ///
    /// Specifies the animation to use when [Geometry::animate] is called. Use the [Self::animations] method to get a list of possible animations.
    ///
    pub fn choose_animation(&mut self, animation_name: Option<&str>) {
        for part in self.0.iter_mut() {
            part.choose_animation(animation_name);
        }
    }

    ///
    /// For updating the animation. The time parameter should be some continious time, for example the time since start.
    ///
    pub fn animate(&mut self, time: f32) {
        self.iter_mut().for_each(|m| m.animate(time));
    }
}

impl<C: Context, M: Material<C>> std::ops::Deref for Model<C, M> {
    type Target = Vec<ModelPart<C, M>>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<C: Context, M: Material<C>> std::ops::DerefMut for Model<C, M> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
