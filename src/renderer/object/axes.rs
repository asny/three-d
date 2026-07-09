use crate::renderer::*;

///
/// Three arrows indicating the three main axes; the x-axis (red), the y-axis (green) and the z-axis (blue).
/// Used for easily debugging where objects are placed in the 3D world.
///
pub struct Axes<C: Context> {
    model: Gm<InstancedMesh<C>, ColorMaterial<C>>,
}

impl<C: Context> Axes<C> {
    ///
    /// Creates a new axes object consisting of three arrows with the given radius and length.
    ///
    pub fn new(context: &C, radius: f32, length: f32) -> Self {
        let mut cpu_mesh = CpuMesh::arrow(0.9, 0.6, 16);
        cpu_mesh
            .transform(Mat4::from_nonuniform_scale(length, radius, radius))
            .unwrap();
        let model = Gm::new(
            InstancedMesh::new(
                context,
                &Instances {
                    transformations: vec![
                        Mat4::identity(),
                        Mat4::from_angle_z(degrees(90.0)),
                        Mat4::from_angle_y(degrees(-90.0)),
                    ],
                    texture_transformations: None,
                    colors: Some(vec![Srgba::RED, Srgba::GREEN, Srgba::BLUE]),
                },
                &cpu_mesh,
            ),
            ColorMaterial::default(),
        );
        Self { model }
    }
}

impl<'a, C: Context> IntoIterator for &'a Axes<C> {
    type Item = &'a dyn Object<C>;
    type IntoIter = std::iter::Once<&'a dyn Object<C>>;

    fn into_iter(self) -> Self::IntoIter {
        std::iter::once(self as &dyn Object<C>)
    }
}

use std::ops::Deref;
impl<C: Context> Deref for Axes<C> {
    type Target = Gm<InstancedMesh<C>, ColorMaterial<C>>;
    fn deref(&self) -> &Self::Target {
        &self.model
    }
}

impl<C: Context> std::ops::DerefMut for Axes<C> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.model
    }
}

impl<C: Context> Geometry<C> for Axes<C> {
    impl_geometry_body!(deref);

    fn animate(&mut self, time: f32) {
        self.model.animate(time)
    }
}

impl<C: Context> Object<C> for Axes<C> {
    impl_object_body!(deref);
}
