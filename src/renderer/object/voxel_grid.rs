use super::*;

pub use three_d_asset::VoxelGrid as CpuVoxelGrid;

///
/// A voxel grid inside a cube with a [material] type specified by the generic parameter.
///
pub struct VoxelGrid<C: Context, M: Material<C>>(Gm<Mesh<C>, M>);

impl<C: Context, M: Material<C> + FromCpuVoxelGrid<C>> VoxelGrid<C, M> {
    ///
    /// Constructs a [VoxelGrid] from a [CpuVoxelGrid], ie. constructs a [Gm] with a cube [Mesh] as geometry and
    /// a [material] type specified by the generic parameter which implement [FromCpuVoxelGrid].
    ///
    pub fn new(context: &C, cpu_voxel_grid: &CpuVoxelGrid) -> Self {
        let mut cube = CpuMesh::cube();
        cube.transform(Mat4::from_nonuniform_scale(
            0.5 * cpu_voxel_grid.size.x,
            0.5 * cpu_voxel_grid.size.y,
            0.5 * cpu_voxel_grid.size.z,
        ))
        .expect("Invalid size for VoxelGrid");
        let gm = Gm::new(
            Mesh::new(context, &cube),
            M::from_cpu_voxel_grid(context, cpu_voxel_grid),
        );
        Self(gm)
    }
}

impl<'a, C: Context, M: Material<C>> IntoIterator for &'a VoxelGrid<C, M> {
    type Item = &'a dyn Object<C>;
    type IntoIter = std::iter::Once<&'a dyn Object<C>>;

    fn into_iter(self) -> Self::IntoIter {
        std::iter::once(self as &dyn Object<C>)
    }
}

use std::ops::Deref;
impl<C: Context, M: Material<C>> Deref for VoxelGrid<C, M> {
    type Target = Gm<Mesh<C>, M>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<C: Context, M: Material<C>> std::ops::DerefMut for VoxelGrid<C, M> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl<C: Context, M: Material<C>> Geometry<C> for VoxelGrid<C, M> {
    impl_geometry_body!(deref);

    fn animate(&mut self, time: f32) {
        self.0.animate(time)
    }
}

impl<C: Context, M: Material<C>> Object<C> for VoxelGrid<C, M> {
    impl_object_body!(deref);
}
