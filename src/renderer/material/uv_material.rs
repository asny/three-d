use crate::core::*;
use crate::renderer::*;

///
/// Render the object with colors that reflect its uv coordinates which primarily is used for debug purposes.
/// The u coordinate maps to the red channel and the v coordinate to the green channel.
///
#[derive(Default, Clone)]
pub struct UVMaterial {
    /// Render states.
    pub render_states: RenderStates,
}

impl<C: Context> FromCpuMaterial<C> for UVMaterial {
    fn from_cpu_material(_context: &C, _cpu_material: &CpuMaterial) -> Self {
        Self::default()
    }
}

impl<C: Context> Material<C> for UVMaterial {
    fn id(&self) -> EffectMaterialId {
        EffectMaterialId::UVMaterial
    }

    fn fragment_shader_source(&self, _lights: &[&dyn Light<C>]) -> String {
        include_str!("shaders/uv_material.frag").to_string()
    }

    fn use_uniforms(&self, _program: &Program<C>, _viewer: &dyn Viewer, _lights: &[&dyn Light<C>]) {
    }

    fn render_states(&self) -> RenderStates {
        self.render_states
    }

    fn material_type(&self) -> MaterialType {
        MaterialType::Opaque
    }
}
