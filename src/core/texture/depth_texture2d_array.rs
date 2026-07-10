use crate::core::texture::*;

///
/// An array of 2D depth textures that can be rendered into and read from. See also [RenderTarget] and [DepthTarget].
///
pub struct DepthTexture2DArray<C: Context> {
    context: C,
    id: C::Texture,
    width: u32,
    height: u32,
    depth: u32,
}

impl<C: Context> DepthTexture2DArray<C> {
    ///
    /// Creates a new array of depth textures.
    ///
    pub fn new<T: DepthTextureDataType>(
        context: &C,
        width: u32,
        height: u32,
        depth: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> Self {
        let id = context.create_depth_texture_2d_array(
            T::depth_texture_format(),
            width,
            height,
            depth,
            wrap_s,
            wrap_t,
        );
        Self {
            context: context.clone(),
            id,
            width,
            height,
            depth,
        }
    }

    ///
    /// Returns a [DepthTarget] which can be used to clear, write to and read from the given layer of this texture.
    /// Combine this together with a [ColorTarget] with [RenderTarget::new] to be able to write to both a depth and color target at the same time.
    ///
    pub fn as_depth_target(&self, layer: u32) -> DepthTarget<'_, C> {
        DepthTarget::new_texture_2d_array(&self.context, self, layer)
    }

    /// The width of this texture.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The height of this texture.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The number of layers.
    pub fn depth(&self) -> u32 {
        self.depth
    }

    pub(in crate::core) fn bind_as_depth_target(&self, layer: u32) {
        unsafe {
            self.context.framebuffer_texture_layer(
                crate::context::DRAW_FRAMEBUFFER,
                crate::context::DEPTH_ATTACHMENT,
                Some(&self.id),
                0,
                layer as i32,
            );
        }
    }

    pub(in crate::core) fn use_as_uniform(&self, location: &C::UniformLocation, unit: u32) {
        unsafe {
            self.context
                .use_texture(location, unit, crate::context::TEXTURE_2D_ARRAY, &self.id);
        }
    }
}

impl<C: Context> Drop for DepthTexture2DArray<C> {
    fn drop(&mut self) {
        self.context.delete_texture(&self.id);
    }
}
