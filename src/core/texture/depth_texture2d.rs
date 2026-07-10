use crate::core::texture::*;

///
/// A 2D depth texture that can be rendered into and read from. See also [RenderTarget] and [DepthTarget].
///
pub struct DepthTexture2D<C: Context> {
    context: C,
    id: C::Texture,
    width: u32,
    height: u32,
}

impl<C: Context> DepthTexture2D<C> {
    ///
    /// Constructs a new 2D depth texture.
    ///
    pub fn new<T: DepthTextureDataType>(
        context: &C,
        width: u32,
        height: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> Self {
        let id =
            context.create_depth_texture_2d(T::depth_texture_format(), width, height, wrap_s, wrap_t);
        Self {
            context: context.clone(),
            id,
            width,
            height,
        }
    }

    ///
    /// Returns a [DepthTarget] which can be used to clear, write to and read from this texture.
    /// Combine this together with a [ColorTarget] with [RenderTarget::new] to be able to write to both a depth and color target at the same time.
    ///
    pub fn as_depth_target(&self) -> DepthTarget<'_, C> {
        DepthTarget::new_texture2d(&self.context, self)
    }

    /// The width of this texture.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The height of this texture.
    pub fn height(&self) -> u32 {
        self.height
    }

    pub(in crate::core) fn bind_as_depth_target(&self) {
        unsafe {
            self.context.framebuffer_texture_2d(
                crate::context::FRAMEBUFFER,
                crate::context::DEPTH_ATTACHMENT,
                crate::context::TEXTURE_2D,
                Some(&self.id),
                0,
            );
        }
    }

    pub(in crate::core) fn use_as_uniform(&self, location: &C::UniformLocation, unit: u32) {
        unsafe {
            self.context
                .use_texture(location, unit, crate::context::TEXTURE_2D, &self.id);
        }
    }
}

impl<C: Context> Drop for DepthTexture2D<C> {
    fn drop(&mut self) {
        self.context.delete_texture(&self.id);
    }
}
