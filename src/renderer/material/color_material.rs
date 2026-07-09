use crate::core::*;
use crate::renderer::*;

///
/// A material that renders a [Geometry] in a color defined by multiplying a color with an optional texture and optional per vertex colors.
/// This material is not affected by lights.
///
#[derive(Clone)]
pub struct ColorMaterial<C: Context> {
    /// Base surface color.
    pub color: Srgba,
    /// An optional texture which is samples using uv coordinates (requires that the [Geometry] supports uv coordinates).
    /// The colors are assumed to be in linear sRGB (`RgbU8`), linear sRGB with an alpha channel (`RgbaU8`) or HDR color space.
    pub texture: Option<Texture2DRef<C>>,
    /// Render states.
    pub render_states: RenderStates,
    /// Whether this material should be treated as a transparent material (An object needs to be rendered differently
    /// depending on whether it is transparent or opaque). To ensure correct rendering the `blend` field of the
    /// `render_states` attribute also needs to be configured correctly. The easiest way to do this is by using [`Self::new_transparent`].
    pub is_transparent: bool,
}

impl<C: Context> Default for ColorMaterial<C> {
    fn default() -> Self {
        Self {
            color: Srgba::default(),
            texture: None,
            render_states: RenderStates::default(),
            is_transparent: false,
        }
    }
}

impl<C: Context> ColorMaterial<C> {
    ///
    /// Constructs a new color material from a [CpuMaterial].
    /// Tries to infer whether this material is transparent or opaque from the alpha value of the albedo color and the alpha values in the albedo texture.
    /// Since this is not always correct, it is preferred to use [ColorMaterial::new_opaque] or [ColorMaterial::new_transparent].
    ///
    pub fn new(context: &C, cpu_material: &CpuMaterial) -> Self {
        if super::is_transparent(cpu_material) {
            Self::new_transparent(context, cpu_material)
        } else {
            Self::new_opaque(context, cpu_material)
        }
    }

    /// Constructs a new opaque color material from a [CpuMaterial].
    pub fn new_opaque(context: &C, cpu_material: &CpuMaterial) -> Self {
        let texture =
            cpu_material
                .albedo_texture
                .as_ref()
                .map(|cpu_texture| match &cpu_texture.data {
                    TextureData::RgbU8(_) | TextureData::RgbaU8(_) => {
                        let mut cpu_texture = cpu_texture.clone();
                        cpu_texture.data.to_linear_srgb();
                        Texture2DRef::from_cpu_texture(context, &cpu_texture)
                    }
                    _ => Texture2DRef::from_cpu_texture(context, cpu_texture),
                });
        Self {
            color: cpu_material.albedo,
            texture,
            is_transparent: false,
            render_states: RenderStates::default(),
        }
    }

    /// Constructs a new transparent color material from a [CpuMaterial].
    pub fn new_transparent(context: &C, cpu_material: &CpuMaterial) -> Self {
        let texture =
            cpu_material
                .albedo_texture
                .as_ref()
                .map(|cpu_texture| match &cpu_texture.data {
                    TextureData::RgbU8(_) | TextureData::RgbaU8(_) => {
                        let mut cpu_texture = cpu_texture.clone();
                        cpu_texture.data.to_linear_srgb();
                        Texture2DRef::from_cpu_texture(context, &cpu_texture)
                    }
                    _ => Texture2DRef::from_cpu_texture(context, cpu_texture),
                });
        Self {
            color: cpu_material.albedo,
            texture,
            is_transparent: true,
            render_states: RenderStates {
                write_mask: WriteMask::COLOR,
                blend: Blend::TRANSPARENCY,
                ..Default::default()
            },
        }
    }

    /// Creates a color material from a [PhysicalMaterial].
    pub fn from_physical_material(physical_material: &PhysicalMaterial<C>) -> Self {
        Self {
            color: physical_material.albedo,
            texture: physical_material.albedo_texture.clone(),
            render_states: physical_material.render_states,
            is_transparent: physical_material.is_transparent,
        }
    }
}

impl<C: Context> FromCpuMaterial<C> for ColorMaterial<C> {
    fn from_cpu_material(context: &C, cpu_material: &CpuMaterial) -> Self {
        Self::new(context, cpu_material)
    }
}

impl<C: Context> Material<C> for ColorMaterial<C> {
    fn id(&self) -> EffectMaterialId {
        EffectMaterialId::ColorMaterial(self.texture.is_some())
    }

    fn fragment_shader_source(&self, _lights: &[&dyn Light<C>]) -> String {
        let mut shader = String::new();
        if self.texture.is_some() {
            shader.push_str("#define USE_TEXTURE\nin vec2 uvs;\n");
        }
        shader.push_str(include_str!("../../core/shared.frag"));
        shader.push_str(ColorMapping::fragment_shader_source());
        shader.push_str(include_str!("shaders/color_material.frag"));
        shader
    }

    fn use_uniforms(&self, program: &Program<C>, viewer: &dyn Viewer, _lights: &[&dyn Light<C>]) {
        viewer.color_mapping().use_uniforms(program);
        program.use_uniform("surfaceColor", self.color.to_linear_srgb());
        if let Some(ref tex) = self.texture {
            program.use_uniform("textureTransformation", tex.transformation);
            program.use_texture("tex", tex);
        }
    }
    fn render_states(&self) -> RenderStates {
        self.render_states
    }
    fn material_type(&self) -> MaterialType {
        if self.is_transparent {
            MaterialType::Transparent
        } else {
            MaterialType::Opaque
        }
    }
}
