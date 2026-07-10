//!
//! Different types of textures used by the GPU to read from and write to.
//!
mod texture2d;
#[doc(inline)]
pub use texture2d::*;

mod texture_cube_map;
#[doc(inline)]
pub use texture_cube_map::*;

mod depth_texture2d;
#[doc(inline)]
pub use depth_texture2d::*;

mod texture2d_array;
#[doc(inline)]
pub use texture2d_array::*;

mod texture2d_multisample;
#[doc(inline)]
pub(in crate::core) use texture2d_multisample::*;

mod texture3d;
#[doc(inline)]
pub use texture3d::*;

mod depth_texture2d_array;
#[doc(inline)]
pub use depth_texture2d_array::*;

mod depth_texture_cube_map;
#[doc(inline)]
pub use depth_texture_cube_map::*;

mod depth_texture2d_multisample;
#[doc(inline)]
pub(in crate::core) use depth_texture2d_multisample::*;

use data_type::*;
pub use three_d_asset::texture::{
    Interpolation, Mipmap, Texture2D as CpuTexture, Texture3D as CpuTexture3D, TextureData,
    Wrapping,
};

/// The basic data type used for each channel of each pixel in a texture.
pub trait TextureDataType: DataType {
    /// The backend-neutral [TextureFormat] corresponding to this data type.
    fn texture_format() -> TextureFormat;
}
impl TextureDataType for u8 {
    fn texture_format() -> TextureFormat {
        Self::texture_format_with_channels(Self::size())
    }
}
impl TextureDataType for f16 {
    fn texture_format() -> TextureFormat {
        Self::texture_format_with_channels(Self::size())
    }
}
impl TextureDataType for f32 {
    fn texture_format() -> TextureFormat {
        Self::texture_format_with_channels(Self::size())
    }
}

impl<T: TextureDataType + PrimitiveDataType> TextureDataType for Vector2<T> {
    fn texture_format() -> TextureFormat {
        T::texture_format_with_channels(Self::size())
    }
}
impl<T: TextureDataType + PrimitiveDataType> TextureDataType for Vector3<T> {
    fn texture_format() -> TextureFormat {
        T::texture_format_with_channels(Self::size())
    }
}
impl<T: TextureDataType + PrimitiveDataType> TextureDataType for Vector4<T> {
    fn texture_format() -> TextureFormat {
        T::texture_format_with_channels(Self::size())
    }
}
impl<T: TextureDataType + PrimitiveDataType> TextureDataType for [T; 2] {
    fn texture_format() -> TextureFormat {
        T::texture_format_with_channels(Self::size())
    }
}
impl<T: TextureDataType + PrimitiveDataType> TextureDataType for [T; 3] {
    fn texture_format() -> TextureFormat {
        T::texture_format_with_channels(Self::size())
    }
}
impl<T: TextureDataType + PrimitiveDataType> TextureDataType for [T; 4] {
    fn texture_format() -> TextureFormat {
        T::texture_format_with_channels(Self::size())
    }
}

impl TextureDataType for Quat {
    fn texture_format() -> TextureFormat {
        f32::texture_format_with_channels(Self::size())
    }
}

/// The basic data type used for each pixel in a depth texture.
pub trait DepthTextureDataType: DepthDataType {
    /// The backend-neutral [TextureFormat] corresponding to this depth data type.
    fn depth_texture_format() -> TextureFormat;
}

/// 24 bit float which can be used as [DepthTextureDataType].
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Default, Debug)]
pub struct f24 {}

impl DepthTextureDataType for f16 {
    fn depth_texture_format() -> TextureFormat {
        TextureFormat::Depth16
    }
}
impl DepthTextureDataType for f24 {
    fn depth_texture_format() -> TextureFormat {
        TextureFormat::Depth24
    }
}
impl DepthTextureDataType for f32 {
    fn depth_texture_format() -> TextureFormat {
        TextureFormat::Depth32F
    }
}

///
/// A reference to some type of texture containing colors.
///
#[allow(missing_docs)]
pub enum ColorTexture<'a, C: Context> {
    /// A single 2D texture.
    Single(&'a Texture2D<C>),
    /// An array of 2D textures and a set of indices into the array.
    Array {
        texture: &'a Texture2DArray<C>,
        layers: &'a [u32],
    },
    /// A cube map texture and a set of [CubeMapSide]s indicating the sides to use.
    CubeMap {
        texture: &'a TextureCubeMap<C>,
        sides: &'a [CubeMapSide],
    },
}

impl<C: Context> Clone for ColorTexture<'_, C> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<C: Context> Copy for ColorTexture<'_, C> {}

impl<C: Context> ColorTexture<'_, C> {
    ///
    /// Returns the width of the color texture in texels.
    ///
    pub fn width(&self) -> u32 {
        match self {
            ColorTexture::Single(texture) => texture.width(),
            ColorTexture::Array { texture, .. } => texture.width(),
            ColorTexture::CubeMap { texture, .. } => texture.width(),
        }
    }

    ///
    /// Returns the height of the color texture in texels.
    ///
    pub fn height(&self) -> u32 {
        match self {
            ColorTexture::Single(texture) => texture.height(),
            ColorTexture::Array { texture, .. } => texture.height(),
            ColorTexture::CubeMap { texture, .. } => texture.height(),
        }
    }

    ///
    /// Returns the fragment shader source for using this texture in a shader.
    ///
    pub fn fragment_shader_source(&self) -> String {
        match self {
            Self::Single(_) => "
                uniform sampler2D colorMap;
                vec4 sample_color(vec2 uv)
                {
                    return texture(colorMap, uv);
                }"
            .to_owned(),
            Self::Array { .. } => "
                uniform sampler2DArray colorMap;
                uniform int colorLayers[4];
                vec4 sample_color(vec2 uv)
                {
                    return texture(colorMap, vec3(uv, colorLayers[0]));
                }
                vec4 sample_layer(vec2 uv, int index)
                {
                    return texture(colorMap, vec3(uv, colorLayers[index]));
                }"
            .to_owned(),
            Self::CubeMap { .. } => todo!(),
        }
    }

    ///
    /// Returns a unique ID for each variation of the shader source returned from [ColorTexture::fragment_shader_source].
    ///
    pub fn id(&self) -> u16 {
        match self {
            Self::Single { .. } => 1u16 << 3,
            Self::Array { .. } => 10u16 << 3,
            Self::CubeMap { .. } => {
                todo!()
            }
        }
    }

    ///
    /// Sends the uniform data needed for this texture to the fragment shader.
    ///
    pub fn use_uniforms(&self, program: &Program<C>) {
        match self {
            Self::Single(texture) => program.use_texture("colorMap", texture),
            Self::Array { texture, layers } => {
                let mut la: [i32; 4] = [0; 4];
                layers
                    .iter()
                    .enumerate()
                    .for_each(|(i, l)| la[i] = *l as i32);
                program.use_uniform_array("colorLayers", &la);
                program.use_texture_array("colorMap", texture);
            }
            Self::CubeMap { .. } => todo!(),
        }
    }
}

///
/// A reference to some type of texture containing depths.
///
#[allow(missing_docs)]
pub enum DepthTexture<'a, C: Context> {
    /// A single 2D texture.
    Single(&'a DepthTexture2D<C>),
    /// An array of 2D textures and an index into the array.
    Array {
        texture: &'a DepthTexture2DArray<C>,
        layer: u32,
    },
    /// A cube map texture and a [CubeMapSide] indicating the side to use.
    CubeMap {
        texture: &'a DepthTextureCubeMap<C>,
        side: CubeMapSide,
    },
}

impl<C: Context> Clone for DepthTexture<'_, C> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<C: Context> Copy for DepthTexture<'_, C> {}

impl<C: Context> DepthTexture<'_, C> {
    ///
    /// Returns the width of the depth texture in texels.
    ///
    pub fn width(&self) -> u32 {
        match self {
            DepthTexture::Single(texture) => texture.width(),
            DepthTexture::Array { texture, .. } => texture.width(),
            DepthTexture::CubeMap { texture, .. } => texture.width(),
        }
    }

    ///
    /// Returns the height of the depth texture in texels.
    ///
    pub fn height(&self) -> u32 {
        match self {
            DepthTexture::Single(texture) => texture.height(),
            DepthTexture::Array { texture, .. } => texture.height(),
            DepthTexture::CubeMap { texture, .. } => texture.height(),
        }
    }
    ///
    /// Returns the fragment shader source for using this texture in a shader.
    ///
    pub fn fragment_shader_source(&self) -> String {
        match self {
            Self::Single { .. } => "
                uniform sampler2D depthMap;
                float sample_depth(vec2 uv)
                {
                    return texture(depthMap, uv).x;
                }"
            .to_owned(),
            Self::Array { .. } => "
                uniform sampler2DArray depthMap;
                uniform int depthLayer;
                float sample_depth(vec2 uv)
                {
                    return texture(depthMap, vec3(uv, depthLayer)).x;
                }"
            .to_owned(),
            Self::CubeMap { .. } => {
                todo!()
            }
        }
    }

    ///
    /// Returns a unique ID for each variation of the shader source returned from [DepthTexture::fragment_shader_source].
    ///
    pub fn id(&self) -> u16 {
        match self {
            Self::Single { .. } => 1u16,
            Self::Array { .. } => 10u16,
            Self::CubeMap { .. } => {
                todo!()
            }
        }
    }

    ///
    /// Sends the uniform data needed for this texture to the fragment shader.
    ///
    pub fn use_uniforms(&self, program: &Program<C>) {
        match self {
            Self::Single(texture) => program.use_depth_texture("depthMap", texture),
            Self::Array { texture, layer } => {
                program.use_uniform("depthLayer", layer);
                program.use_depth_texture_array("depthMap", texture);
            }
            Self::CubeMap { .. } => todo!(),
        }
    }
}

use crate::core::*;

// COMMON TEXTURE FUNCTIONS

fn calculate_number_of_mip_maps<T: TextureDataType>(
    mipmap: Option<Mipmap>,
    width: u32,
    height: u32,
    depth: Option<u32>,
) -> u32 {
    // Cannot generate mip maps for RGB16F or RGB32F textures on web (https://registry.khronos.org/webgl/extensions/EXT_color_buffer_float/)
    if (T::data_type() == crate::context::FLOAT || T::data_type() == crate::context::HALF_FLOAT)
        && T::size() == 3
    {
        return 1;
    }

    if let Some(Mipmap { max_levels, .. }) = mipmap {
        let max_size = width.max(height).max(depth.unwrap_or(0));
        if max_size < 2 {
            1
        } else {
            let power_of_two = max_size.next_power_of_two();
            ((power_of_two as f64).log2() as u32).min(max_levels.max(1))
        }
    } else {
        1
    }
}

fn check_data_length<T: TextureDataType>(
    width: u32,
    height: u32,
    depth: u32,
    data_byte_size: usize,
    data_len: usize,
) {
    let expected_bytes = width as usize * height as usize * depth as usize * data_byte_size;
    let actual_bytes = data_len * std::mem::size_of::<T>();
    if expected_bytes != actual_bytes {
        panic!(
            "invalid size of texture data (expected {} bytes but got {} bytes)",
            expected_bytes, actual_bytes
        )
    }
}

fn ru8_data(t: &CpuTexture) -> &[u8] {
    if let TextureData::RU8(data) = &t.data {
        data
    } else {
        panic!("all of the images used for cube map sides must have the same texture data type")
    }
}

fn rgu8_data(t: &CpuTexture) -> &[[u8; 2]] {
    if let TextureData::RgU8(data) = &t.data {
        data
    } else {
        panic!("all of the images used for cube map sides must have the same texture data type")
    }
}

fn rgbu8_data(t: &CpuTexture) -> &[[u8; 3]] {
    if let TextureData::RgbU8(data) = &t.data {
        data
    } else {
        panic!("all of the images used for cube map sides must have the same texture data type")
    }
}

fn rgbau8_data(t: &CpuTexture) -> &[[u8; 4]] {
    if let TextureData::RgbaU8(data) = &t.data {
        data
    } else {
        panic!("all of the images used for cube map sides must have the same texture data type")
    }
}

fn rf16_data(t: &CpuTexture) -> &[f16] {
    if let TextureData::RF16(data) = &t.data {
        data
    } else {
        panic!("all of the images used for cube map sides must have the same texture data type")
    }
}

fn rgf16_data(t: &CpuTexture) -> &[[f16; 2]] {
    if let TextureData::RgF16(data) = &t.data {
        data
    } else {
        panic!("all of the images used for cube map sides must have the same texture data type")
    }
}

fn rgbf16_data(t: &CpuTexture) -> &[[f16; 3]] {
    if let TextureData::RgbF16(data) = &t.data {
        data
    } else {
        panic!("all of the images used for cube map sides must have the same texture data type")
    }
}

fn rgbaf16_data(t: &CpuTexture) -> &[[f16; 4]] {
    if let TextureData::RgbaF16(data) = &t.data {
        data
    } else {
        panic!("all of the images used for cube map sides must have the same texture data type")
    }
}

fn rf32_data(t: &CpuTexture) -> &[f32] {
    if let TextureData::RF32(data) = &t.data {
        data
    } else {
        panic!("all of the images used for cube map sides must have the same texture data type")
    }
}

fn rgf32_data(t: &CpuTexture) -> &[[f32; 2]] {
    if let TextureData::RgF32(data) = &t.data {
        data
    } else {
        panic!("all of the images used for cube map sides must have the same texture data type")
    }
}

fn rgbf32_data(t: &CpuTexture) -> &[[f32; 3]] {
    if let TextureData::RgbF32(data) = &t.data {
        data
    } else {
        panic!("all of the images used for cube map sides must have the same texture data type")
    }
}

fn rgbaf32_data(t: &CpuTexture) -> &[[f32; 4]] {
    if let TextureData::RgbaF32(data) = &t.data {
        data
    } else {
        panic!("all of the images used for cube map sides must have the same texture data type")
    }
}
