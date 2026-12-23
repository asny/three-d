use crate::core::*;

pub enum UniformType {
    Value,
    Vec2,
    Vec3,
    Vec4,
    Mat2,
    Mat3,
    Mat4,
}

pub trait PrimitiveDataType: DataType + Copy + Default {
    fn send_uniform_with_type(
        context: &Context,
        location: &crate::context::UniformLocation,
        data: &[Self],
        type_: UniformType,
    );
    ///
    /// The backend-neutral [TextureFormat] for this primitive type with the given number of
    /// channels (1-4). Only implemented for the primitive types that can back a texture
    /// (`u8`, `f16`, `f32`); the integer types are unreachable here.
    ///
    fn texture_format_with_channels(channels: u32) -> TextureFormat;
}

impl PrimitiveDataType for u8 {
    fn texture_format_with_channels(channels: u32) -> TextureFormat {
        match channels {
            1 => TextureFormat::R8,
            2 => TextureFormat::Rg8,
            3 => TextureFormat::Rgb8,
            4 => TextureFormat::Rgba8,
            _ => unreachable!(),
        }
    }

    fn send_uniform_with_type(
        context: &Context,
        location: &crate::context::UniformLocation,
        data: &[Self],
        type_: UniformType,
    ) {
        let data = data.iter().map(|v| *v as u32).collect::<Vec<_>>();
        u32::send_uniform_with_type(context, location, &data, type_)
    }
}
impl PrimitiveDataType for u16 {
    fn texture_format_with_channels(_channels: u32) -> TextureFormat {
        unreachable!("u16 is not a valid texture format")
    }

    fn send_uniform_with_type(
        context: &Context,
        location: &crate::context::UniformLocation,
        data: &[Self],
        type_: UniformType,
    ) {
        let data = data.iter().map(|v| *v as u32).collect::<Vec<_>>();
        u32::send_uniform_with_type(context, location, &data, type_)
    }
}
impl PrimitiveDataType for u32 {
    fn texture_format_with_channels(_channels: u32) -> TextureFormat {
        unreachable!("u32 is not a valid texture format")
    }

    fn send_uniform_with_type(
        context: &Context,
        location: &crate::context::UniformLocation,
        data: &[Self],
        type_: UniformType,
    ) {
        unsafe {
            match type_ {
                UniformType::Value => context.uniform_1_u32_slice(Some(location), data),
                UniformType::Vec2 => context.uniform_2_u32_slice(Some(location), data),
                UniformType::Vec3 => context.uniform_3_u32_slice(Some(location), data),
                UniformType::Vec4 => context.uniform_4_u32_slice(Some(location), data),
                _ => unimplemented!(),
            }
        }
    }
}
impl PrimitiveDataType for i8 {
    fn texture_format_with_channels(_channels: u32) -> TextureFormat {
        unreachable!("i8 is not a valid texture format")
    }

    fn send_uniform_with_type(
        context: &Context,
        location: &crate::context::UniformLocation,
        data: &[Self],
        type_: UniformType,
    ) {
        let data = data.iter().map(|v| *v as i32).collect::<Vec<_>>();
        i32::send_uniform_with_type(context, location, &data, type_)
    }
}
impl PrimitiveDataType for i16 {
    fn texture_format_with_channels(_channels: u32) -> TextureFormat {
        unreachable!("i16 is not a valid texture format")
    }

    fn send_uniform_with_type(
        context: &Context,
        location: &crate::context::UniformLocation,
        data: &[Self],
        type_: UniformType,
    ) {
        let data = data.iter().map(|v| *v as i32).collect::<Vec<_>>();
        i32::send_uniform_with_type(context, location, &data, type_)
    }
}
impl PrimitiveDataType for i32 {
    fn texture_format_with_channels(_channels: u32) -> TextureFormat {
        unreachable!("i32 is not a valid texture format")
    }

    fn send_uniform_with_type(
        context: &Context,
        location: &crate::context::UniformLocation,
        data: &[Self],
        type_: UniformType,
    ) {
        unsafe {
            match type_ {
                UniformType::Value => context.uniform_1_i32_slice(Some(location), data),
                UniformType::Vec2 => context.uniform_2_i32_slice(Some(location), data),
                UniformType::Vec3 => context.uniform_3_i32_slice(Some(location), data),
                UniformType::Vec4 => context.uniform_4_i32_slice(Some(location), data),
                _ => unimplemented!(),
            }
        }
    }
}
impl PrimitiveDataType for f16 {
    fn texture_format_with_channels(channels: u32) -> TextureFormat {
        match channels {
            1 => TextureFormat::R16F,
            2 => TextureFormat::Rg16F,
            3 => TextureFormat::Rgb16F,
            4 => TextureFormat::Rgba16F,
            _ => unreachable!(),
        }
    }

    fn send_uniform_with_type(
        context: &Context,
        location: &crate::context::UniformLocation,
        data: &[Self],
        type_: UniformType,
    ) {
        let data = data.iter().map(|v| v.to_f32()).collect::<Vec<_>>();
        f32::send_uniform_with_type(context, location, &data, type_)
    }
}
impl PrimitiveDataType for f32 {
    fn texture_format_with_channels(channels: u32) -> TextureFormat {
        match channels {
            1 => TextureFormat::R32F,
            2 => TextureFormat::Rg32F,
            3 => TextureFormat::Rgb32F,
            4 => TextureFormat::Rgba32F,
            _ => unreachable!(),
        }
    }

    fn send_uniform_with_type(
        context: &Context,
        location: &crate::context::UniformLocation,
        data: &[Self],
        type_: UniformType,
    ) {
        unsafe {
            match type_ {
                UniformType::Value => context.uniform_1_f32_slice(Some(location), data),
                UniformType::Vec2 => context.uniform_2_f32_slice(Some(location), data),
                UniformType::Vec3 => context.uniform_3_f32_slice(Some(location), data),
                UniformType::Vec4 => context.uniform_4_f32_slice(Some(location), data),
                UniformType::Mat2 => {
                    context.uniform_matrix_2_f32_slice(Some(location), false, data)
                }
                UniformType::Mat3 => {
                    context.uniform_matrix_3_f32_slice(Some(location), false, data)
                }
                UniformType::Mat4 => {
                    context.uniform_matrix_4_f32_slice(Some(location), false, data)
                }
            }
        }
    }
}

pub trait DataType: std::fmt::Debug + Clone {
    fn data_type() -> ComponentType;
    fn size() -> u32;
    fn normalized() -> bool {
        false
    }
    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]);
}

impl<T: DataType> DataType for &T {
    fn data_type() -> ComponentType {
        T::data_type()
    }
    fn size() -> u32 {
        T::size()
    }
    fn normalized() -> bool {
        T::normalized()
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        T::send_uniform(
            context,
            location,
            &data.iter().map(|v| (*v).clone()).collect::<Vec<_>>(),
        )
    }
}

impl DataType for u8 {
    fn data_type() -> ComponentType {
        ComponentType::U8
    }

    fn size() -> u32 {
        1
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        Self::send_uniform_with_type(context, location, data, UniformType::Value)
    }
}

impl DataType for u16 {
    fn data_type() -> ComponentType {
        ComponentType::U16
    }

    fn size() -> u32 {
        1
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        Self::send_uniform_with_type(context, location, data, UniformType::Value)
    }
}

impl DataType for u32 {
    fn data_type() -> ComponentType {
        ComponentType::U32
    }

    fn size() -> u32 {
        1
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        Self::send_uniform_with_type(context, location, data, UniformType::Value)
    }
}

impl DataType for i8 {
    fn data_type() -> ComponentType {
        ComponentType::I8
    }

    fn size() -> u32 {
        1
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        Self::send_uniform_with_type(context, location, data, UniformType::Value)
    }
}

impl DataType for i16 {
    fn data_type() -> ComponentType {
        ComponentType::I16
    }

    fn size() -> u32 {
        1
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        Self::send_uniform_with_type(context, location, data, UniformType::Value)
    }
}

impl DataType for i32 {
    fn data_type() -> ComponentType {
        ComponentType::I32
    }

    fn size() -> u32 {
        1
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        Self::send_uniform_with_type(context, location, data, UniformType::Value)
    }
}

impl DataType for f16 {
    fn data_type() -> ComponentType {
        ComponentType::F16
    }

    fn size() -> u32 {
        1
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        Self::send_uniform_with_type(context, location, data, UniformType::Value)
    }
}

impl DataType for f32 {
    fn data_type() -> ComponentType {
        ComponentType::F32
    }

    fn size() -> u32 {
        1
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        Self::send_uniform_with_type(context, location, data, UniformType::Value)
    }
}

impl<T: PrimitiveDataType> DataType for Vector2<T> {
    fn data_type() -> ComponentType {
        T::data_type()
    }

    fn size() -> u32 {
        2
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        let data = data.iter().flat_map(|v| [v.x, v.y]).collect::<Vec<_>>();
        T::send_uniform_with_type(context, location, &data, UniformType::Vec2)
    }
}

impl<T: PrimitiveDataType> DataType for [T; 2] {
    fn data_type() -> ComponentType {
        T::data_type()
    }

    fn size() -> u32 {
        2
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        let data = data.iter().flatten().copied().collect::<Vec<_>>();
        T::send_uniform_with_type(context, location, &data, UniformType::Vec2)
    }
}

impl<T: PrimitiveDataType> DataType for Vector3<T> {
    fn data_type() -> ComponentType {
        T::data_type()
    }

    fn size() -> u32 {
        3
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        let data = data
            .iter()
            .flat_map(|v| [v.x, v.y, v.z])
            .collect::<Vec<_>>();
        T::send_uniform_with_type(context, location, &data, UniformType::Vec3)
    }
}

impl<T: PrimitiveDataType> DataType for [T; 3] {
    fn data_type() -> ComponentType {
        T::data_type()
    }

    fn size() -> u32 {
        3
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        let data = data.iter().flatten().copied().collect::<Vec<_>>();
        T::send_uniform_with_type(context, location, &data, UniformType::Vec3)
    }
}

impl<T: PrimitiveDataType> DataType for Vector4<T> {
    fn data_type() -> ComponentType {
        T::data_type()
    }

    fn size() -> u32 {
        4
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        let data = data
            .iter()
            .flat_map(|v| [v.x, v.y, v.z, v.w])
            .collect::<Vec<_>>();
        T::send_uniform_with_type(context, location, &data, UniformType::Vec4)
    }
}

impl<T: PrimitiveDataType> DataType for [T; 4] {
    fn data_type() -> ComponentType {
        T::data_type()
    }

    fn size() -> u32 {
        4
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        let data = data.iter().flatten().copied().collect::<Vec<_>>();
        T::send_uniform_with_type(context, location, &data, UniformType::Vec4)
    }
}

impl<T: PrimitiveDataType> DataType for Quaternion<T> {
    fn data_type() -> ComponentType {
        T::data_type()
    }

    fn size() -> u32 {
        4
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        let data = data
            .iter()
            .flat_map(|v| [v.v.x, v.v.y, v.v.z, v.s])
            .collect::<Vec<_>>();
        T::send_uniform_with_type(context, location, &data, UniformType::Vec4)
    }
}

impl<T: PrimitiveDataType> DataType for Matrix2<T> {
    fn data_type() -> ComponentType {
        T::data_type()
    }

    fn size() -> u32 {
        4
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        let data = data
            .iter()
            .flat_map(|v| [v.x.x, v.x.y, v.y.x, v.y.y])
            .collect::<Vec<_>>();
        T::send_uniform_with_type(context, location, &data, UniformType::Mat2)
    }
}

impl<T: PrimitiveDataType> DataType for Matrix3<T> {
    fn data_type() -> ComponentType {
        T::data_type()
    }

    fn size() -> u32 {
        9
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        let data = data
            .iter()
            .flat_map(|v| {
                [
                    v.x.x, v.x.y, v.x.z, v.y.x, v.y.y, v.y.z, v.z.x, v.z.y, v.z.z,
                ]
            })
            .collect::<Vec<_>>();
        T::send_uniform_with_type(context, location, &data, UniformType::Mat3)
    }
}

impl<T: PrimitiveDataType> DataType for Matrix4<T> {
    fn data_type() -> ComponentType {
        T::data_type()
    }

    fn size() -> u32 {
        16
    }

    fn send_uniform(context: &Context, location: &crate::context::UniformLocation, data: &[Self]) {
        let data = data
            .iter()
            .flat_map(|v| {
                [
                    v.x.x, v.x.y, v.x.z, v.x.w, v.y.x, v.y.y, v.y.z, v.y.w, v.z.x, v.z.y, v.z.z,
                    v.z.w, v.w.x, v.w.y, v.w.z, v.w.w,
                ]
            })
            .collect::<Vec<_>>();
        T::send_uniform_with_type(context, location, &data, UniformType::Mat4)
    }
}

pub trait DepthDataType {}

impl DepthDataType for f16 {}
impl DepthDataType for f24 {}
impl DepthDataType for f32 {}
