use crate::core::texture::*;

pub struct Texture2DMultisample<C: Context> {
    context: C,
    id: C::Renderbuffer,
    width: u32,
    height: u32,
    number_of_samples: u32,
}

impl<C: Context> Texture2DMultisample<C> {
    pub fn new<T: TextureDataType>(
        context: &C,
        width: u32,
        height: u32,
        number_of_samples: u32,
    ) -> Self {
        let id = context.create_renderbuffer_multisample(
            T::texture_format(),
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

    /// The number of samples for each fragment.
    pub fn number_of_samples(&self) -> u32 {
        self.number_of_samples
    }

    pub(in crate::core) fn bind_as_color_target(&self, channel: u32) {
        unsafe {
            self.context.framebuffer_renderbuffer(
                crate::context::FRAMEBUFFER,
                crate::context::COLOR_ATTACHMENT0 + channel,
                crate::context::RENDERBUFFER,
                Some(&self.id),
            );
        }
    }
}

impl<C: Context> Drop for Texture2DMultisample<C> {
    fn drop(&mut self) {
        self.context.delete_renderbuffer(&self.id);
    }
}
