use crate::core::texture::*;

///
/// A 2D texture, basically an image that is transferred to the GPU.
///
pub struct Texture2D {
    context: Context,
    id: crate::context::Texture,
    width: u32,
    height: u32,
    number_of_mip_maps: u32,
    data_byte_size: usize,
}

impl Texture2D {
    ///
    /// Construcs a new texture with the given data.
    ///
    /// **Note:** Mip maps will not be generated for RGB16F and RGB32F format, even if `mip_map_filter` is specified.
    ///
    pub fn new(context: &Context, cpu_texture: &CpuTexture) -> Self {
        match cpu_texture.data {
            TextureData::RU8(ref data) => Self::new_with_data(context, cpu_texture, data),
            TextureData::RgU8(ref data) => Self::new_with_data(context, cpu_texture, data),
            TextureData::RgbU8(ref data) => Self::new_with_data(context, cpu_texture, data),
            TextureData::RgbaU8(ref data) => Self::new_with_data(context, cpu_texture, data),
            TextureData::RF16(ref data) => Self::new_with_data(context, cpu_texture, data),
            TextureData::RgF16(ref data) => Self::new_with_data(context, cpu_texture, data),
            TextureData::RgbF16(ref data) => Self::new_with_data(context, cpu_texture, data),
            TextureData::RgbaF16(ref data) => Self::new_with_data(context, cpu_texture, data),
            TextureData::RF32(ref data) => Self::new_with_data(context, cpu_texture, data),
            TextureData::RgF32(ref data) => Self::new_with_data(context, cpu_texture, data),
            TextureData::RgbF32(ref data) => Self::new_with_data(context, cpu_texture, data),
            TextureData::RgbaF32(ref data) => Self::new_with_data(context, cpu_texture, data),
        }
    }

    fn new_with_data<T: TextureDataType>(
        context: &Context,
        cpu_texture: &CpuTexture,
        data: &[T],
    ) -> Self {
        let texture = Self::new_empty::<T>(
            context,
            cpu_texture.width,
            cpu_texture.height,
            cpu_texture.min_filter,
            cpu_texture.mag_filter,
            cpu_texture.mipmap,
            cpu_texture.wrap_s,
            cpu_texture.wrap_t,
        );
        texture.fill(data);
        texture
    }

    ///
    /// Constructs a new empty 2D texture with the given parameters.
    /// The format is determined by the generic [TextureDataType] parameter
    /// (for example, if [u8; 4] is specified, the format is RGBA and the data type is byte).
    ///
    /// **Note:** Mip maps will not be generated for RGB16F and RGB32F format, even if `mip_map_filter` is specified.
    ///
    pub fn new_empty<T: TextureDataType>(
        context: &Context,
        width: u32,
        height: u32,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> Self {
        unsafe {
            Self::new_unchecked::<T>(
                context,
                width,
                height,
                min_filter,
                mag_filter,
                mipmap,
                wrap_s,
                wrap_t,
                |_| {},
            )
        }
    }

    ///
    /// Fills this texture with the given data and generate mip maps if specified at construction.
    ///
    /// # Panic
    /// Will panic if the length of the data does not correspond to the width, height and format specified at construction.
    /// It is therefore necessary to create a new texture if the texture size or format has changed.
    ///
    pub fn fill<T: TextureDataType>(&self, data: &[T]) {
        self.fill_partially(ScissorBox::new_at_origo(self.width, self.height), data);
    }

    ///
    /// Fills the part of this texture inside the given scissor box with the given data and generate mip maps if specified at construction.
    /// Reading the same part with [ColorTarget::read_partially] returns the same data.
    ///
    /// # Panic
    /// Will panic if the scissor box is not inside the texture or if the length of the data does not correspond to
    /// the size of the scissor box and the format specified at construction.
    ///
    pub fn fill_partially<T: TextureDataType>(&self, scissor_box: ScissorBox, data: &[T]) {
        let ScissorBox {
            x,
            y,
            width,
            height,
        } = scissor_box;
        if x < 0 || y < 0 || x as u32 + width > self.width || y as u32 + height > self.height {
            panic!(
                "{scissor_box:?} is not inside the texture of size {}x{}",
                self.width, self.height
            );
        }
        check_data_length::<T>(width, height, 1, self.data_byte_size, data.len());
        let mut data = data.to_owned();
        flip_y(&mut data, width as usize, height as usize);
        self.context.write_texture(
            TextureTarget::Texture2D,
            &self.id,
            T::texture_format(),
            TextureRegion {
                x: x as u32,
                y: y as u32,
                z: 0,
                width,
                height,
                depth: 1,
            },
            to_byte_slice(&data),
        );
        self.generate_mip_maps();
    }

    ///
    /// Returns a [ColorTarget] which can be used to clear, write to and read from the given mip level of this texture.
    /// Combine this together with a [DepthTarget] with [RenderTarget::new] to be able to write to both a depth and color target at the same time.
    /// If `None` is specified as the mip level, the 0 level mip level is used and mip maps are generated after a write operation if a mip map filter is specified.
    /// Otherwise, the given mip level is used and no mip maps are generated.
    ///
    /// **Note:** [DepthTest] is disabled if not also writing to a depth texture.
    ///
    pub fn as_color_target(&self, mip_level: Option<u32>) -> ColorTarget<'_> {
        ColorTarget::new_texture2d(&self.context, self, mip_level)
    }

    /// The width of this texture.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The height of this texture.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The number of mip maps of this texture.
    pub fn number_of_mip_maps(&self) -> u32 {
        self.number_of_mip_maps
    }

    pub(crate) fn generate_mip_maps(&self) {
        if self.number_of_mip_maps > 1 {
            self.context
                .generate_mipmap(TextureTarget::Texture2D, &self.id);
        }
    }

    pub(in crate::core) fn as_color_attachment(&self, mip_level: u32) -> FramebufferAttachment<'_> {
        FramebufferAttachment::Texture {
            target: TextureTarget::Texture2D,
            texture: &self.id,
            level: mip_level,
            layer: 0,
        }
    }
    pub(in crate::core) fn use_as_uniform(
        &self,
        location: &crate::context::UniformLocation,
        unit: u32,
    ) {
        self.context
            .use_texture(location, unit, TextureTarget::Texture2D, &self.id);
    }

    ///
    /// Creates a new texture with immutable storage using the format defined by the generic
    /// [TextureDataType] parameter, leaving it to the caller to transfer the pixel data to the GPU
    /// inside the callback, for example using [Self::fill].
    /// The storage is allocated and the sampling parameters are set before the callback is invoked,
    /// and mip maps are generated afterwards.
    ///
    /// # Safety
    ///
    /// This function is unsafe and should only be used in special cases, for example when the pixel
    /// data comes from an uncommon source. It is up to the caller to fully initialize the texture
    /// data in the callback; the size and format of the transferred data is not checked.
    ///
    pub unsafe fn new_unchecked<T: TextureDataType>(
        context: &Context,
        width: u32,
        height: u32,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        callback: impl FnOnce(&Self),
    ) -> Self {
        let number_of_mip_maps = calculate_number_of_mip_maps::<T>(mipmap, width, height, None);
        let id = context.create_texture(TextureDescription {
            target: TextureTarget::Texture2D,
            format: T::texture_format(),
            width,
            height,
            depth: 1,
            mip_levels: number_of_mip_maps,
        });
        let texture = Self {
            context: context.clone(),
            id,
            width,
            height,
            number_of_mip_maps,
            data_byte_size: std::mem::size_of::<T>(),
        };
        context.set_parameters(
            TextureTarget::Texture2D,
            &texture.id,
            min_filter,
            mag_filter,
            if number_of_mip_maps == 1 {
                None
            } else {
                mipmap
            },
            wrap_s,
            wrap_t,
            None,
        );
        callback(&texture);
        texture.generate_mip_maps();
        texture
    }
}

impl Drop for Texture2D {
    fn drop(&mut self) {
        self.context.delete_texture(&self.id);
    }
}
