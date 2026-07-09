use crate::core::*;
use crate::renderer::*;

/// Renders a triangle mesh as a screen-space wireframe.
///
/// The wireframe is generated from per-vertex barycentric coordinates and drawn
/// on top of triangle faces in the fragment shader.
pub struct Wireframe<C: Context> {
    material: WireframeMaterial,
    positions: VertexBuffer<Vec3, C>,
    barycentric: VertexBuffer<Vec3, C>,
    context: C,
    aabb: AxisAlignedBoundingBox,
    transformation: Mat4,
}

impl<C: Context> Wireframe<C> {
    /// Creates a new wireframe object from vertex positions
    pub fn new(context: &C, positions: &[Vec3], wire_width: f32, wire_color: Srgba) -> Self {
        let barycentric = VertexBuffer::new_with_data(
            context,
            &(0..positions.len() / 3)
                .flat_map(|_| [vec3(1., 0., 0.), vec3(0., 1., 0.), vec3(0., 0., 1.)])
                .collect::<Vec<_>>(),
        );
        Self {
            material: material::WireframeMaterial {
                line_width: wire_width,
                line_color: wire_color,
            },
            positions: VertexBuffer::new_with_data(context, positions),
            barycentric,
            context: context.clone(),
            aabb: AxisAlignedBoundingBox::new_with_positions(positions),
            transformation: Mat4::identity(),
        }
    }

    /// Creates a new wireframe object from a CPU mesh.
    pub fn new_from_cpu_mesh(
        context: &C,
        cpu_mesh: &CpuMesh,
        wire_width: f32,
        wire_color: Srgba,
    ) -> Self {
        let positions = if let Some(indices) = cpu_mesh.indices.to_u32() {
            let source_positions = cpu_mesh.positions.to_f32();
            indices
                .into_iter()
                .map(|index| source_positions[index as usize])
                .collect()
        } else {
            cpu_mesh.positions.to_f32()
        };
        Self::new(context, &positions, wire_width, wire_color)
    }

    /// Creates a new wireframe object from a CPU model.
    pub fn new_from_cpu_model(
        context: &C,
        cpu_model: &CpuModel,
        wire_width: f32,
        wire_color: Srgba,
    ) -> Vec<Self> {
        cpu_model
            .geometries
            .iter()
            .filter_map(|g| match &g.geometry {
                three_d_asset::Geometry::Triangles(mesh) => {
                    let mut wireframe =
                        Wireframe::new_from_cpu_mesh(context, mesh, wire_width, wire_color);
                    wireframe.set_transformation(g.transformation);
                    Some(wireframe)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    }

    /// Sets the model transformation applied when rendering.
    pub fn set_transformation(&mut self, transformation: Mat4) {
        self.transformation = transformation
    }

    /// Sets the wire thickness.
    pub fn set_wire_width(&mut self, width: f32) {
        self.material.line_width = width;
    }

    /// Sets the wire color.
    pub fn set_wire_color(&mut self, color: Srgba) {
        self.material.line_color = color;
    }
}

impl<'a, C: Context> IntoIterator for &'a Wireframe<C> {
    type Item = &'a dyn Object<C>;
    type IntoIter = std::iter::Once<&'a dyn Object<C>>;

    fn into_iter(self) -> Self::IntoIter {
        std::iter::once(self as &dyn Object<C>)
    }
}

impl<C: Context> Object<C> for Wireframe<C> {
    fn render(&self, viewer: &dyn Viewer, lights: &[&dyn Light<C>]) {
        if let Err(e) = render_with_material(&self.context, viewer, self, &self.material, lights) {
            panic!("{}", e.to_string());
        }
    }

    fn material_type(&self) -> MaterialType {
        Material::<C>::material_type(&self.material)
    }
}

impl<C: Context> Geometry<C> for Wireframe<C> {
    fn draw(&self, viewer: &dyn Viewer, program: &Program<C>, render_states: RenderStates) {
        program.use_uniform("viewProjection", viewer.projection() * viewer.view());
        program.use_uniform("modelMatrix", self.transformation);
        program.use_vertex_attribute("position", &self.positions);
        program.use_vertex_attribute("barycentric", &self.barycentric);
        program.draw_arrays(
            render_states,
            viewer.viewport(),
            self.positions.vertex_count(),
        )
    }

    fn vertex_shader_source(&self) -> String {
        include_str!("shaders/wireframe.vert").to_owned()
    }

    fn id(&self) -> GeometryId {
        GeometryId::Wireframe
    }

    fn render_with_material(
        &self,
        material: &dyn Material<C>,
        viewer: &dyn Viewer,
        lights: &[&dyn Light<C>],
    ) {
        if let Err(e) = render_with_material(&self.context, viewer, &self, material, lights) {
            panic!("{}", e.to_string());
        }
    }

    fn render_with_effect(
        &self,
        material: &dyn Effect<C>,
        viewer: &dyn Viewer,
        lights: &[&dyn Light<C>],
        color_texture: Option<ColorTexture<C>>,
        depth_texture: Option<DepthTexture<C>>,
    ) {
        if let Err(e) = render_with_effect(
            &self.context,
            viewer,
            self,
            material,
            lights,
            color_texture,
            depth_texture,
        ) {
            panic!("{}", e.to_string());
        }
    }

    fn aabb(&self) -> AxisAlignedBoundingBox {
        self.aabb.transformed(self.transformation)
    }
}
