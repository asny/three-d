use crate::core::texture::*;

pub struct DepthTexture2DMultisample<C: Context> {
    context: C,
    id: C::Renderbuffer,
    width: u32,
    height: u32,
    number_of_samples: u32,
}

impl<C: Context> DepthTexture2DMultisample<C> {
    pub fn new<T: DepthTextureDataType>(
        context: &C,
        width: u32,
        height: u32,
        number_of_samples: u32,
    ) -> Self {
        // Filtering, mipmap levels and clamping do not apply to multisampled textures.
        let id = context.create_renderbuffer_multisample(
            T::depth_texture_format(),
            width,
            height,
            number_of_samples,
        );
        Self {
            context: context.clone(),
            id,
            width,
            height,
            number_of_samples,
        }
    }

    /// The width of this texture.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The height of this texture.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The number of samples per fragment.
    pub fn number_of_samples(&self) -> u32 {
        self.number_of_samples
    }

    pub(in crate::core) fn bind_as_depth_target(&self) {
        unsafe {
            self.context.framebuffer_renderbuffer(
                crate::context::FRAMEBUFFER,
                crate::context::DEPTH_ATTACHMENT,
                crate::context::RENDERBUFFER,
                Some(&self.id),
            );
        }
    }
}

impl<C: Context> Drop for DepthTexture2DMultisample<C> {
    fn drop(&mut self) {
        self.context.delete_renderbuffer(&self.id);
    }
}
