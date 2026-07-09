use crate::renderer::*;

///
/// A bounding box geometry used for visualising an [AxisAlignedBoundingBox].
///
pub struct BoundingBox<C: Context> {
    mesh: InstancedMesh<C>,
}

impl<C: Context> BoundingBox<C> {
    ///
    /// Creates a bounding box geometry from an axis aligned bounding box.
    ///
    pub fn new(context: &C, aabb: AxisAlignedBoundingBox) -> Self {
        let size = aabb.size();
        let thickness = 0.02 * size.x.max(size.y).max(size.z);

        Self::new_with_thickness(context, aabb, thickness)
    }

    ///
    /// Creates a bounding box object from an axis aligned bounding box with a specified line
    /// thickness.
    ///
    pub fn new_with_thickness(
        context: &C,
        aabb: AxisAlignedBoundingBox,
        thickness: f32,
    ) -> Self {
        let max = aabb.max();
        let min = aabb.min();
        let size = aabb.size();
        let translations = [
            min,
            vec3(min.x, max.y, max.z),
            vec3(min.x, min.y, max.z),
            vec3(min.x, max.y, min.z),
            min,
            vec3(max.x, min.y, max.z),
            vec3(min.x, min.y, max.z),
            vec3(max.x, min.y, min.z),
            min,
            vec3(max.x, max.y, min.z),
            vec3(min.x, max.y, min.z),
            vec3(max.x, min.y, min.z),
        ];

        let mesh = InstancedMesh::new(
            context,
            &Instances {
                transformations: (0..12)
                    .map(|i| {
                        Mat4::from_translation(translations[i])
                            * match i {
                                0..=3 => Mat4::from_nonuniform_scale(size.x, thickness, thickness),
                                4..=7 => {
                                    Mat4::from_angle_z(degrees(90.0))
                                        * Mat4::from_nonuniform_scale(size.y, thickness, thickness)
                                }
                                8..=11 => {
                                    Mat4::from_angle_y(degrees(-90.0))
                                        * Mat4::from_nonuniform_scale(size.z, thickness, thickness)
                                }
                                _ => unreachable!(),
                            }
                    })
                    .collect(),
                ..Default::default()
            },
            &CpuMesh::cylinder(16),
        );
        Self { mesh }
    }
}

impl<'a, C: Context> IntoIterator for &'a BoundingBox<C> {
    type Item = &'a dyn Geometry<C>;
    type IntoIter = std::iter::Once<&'a dyn Geometry<C>>;

    fn into_iter(self) -> Self::IntoIter {
        std::iter::once(self)
    }
}

use std::ops::Deref;
impl<C: Context> Deref for BoundingBox<C> {
    type Target = InstancedMesh<C>;
    fn deref(&self) -> &Self::Target {
        &self.mesh
    }
}

impl<C: Context> std::ops::DerefMut for BoundingBox<C> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.mesh
    }
}

impl<C: Context> Geometry<C> for BoundingBox<C> {
    impl_geometry_body!(deref);

    fn animate(&mut self, time: f32) {
        self.mesh.animate(time)
    }
}
