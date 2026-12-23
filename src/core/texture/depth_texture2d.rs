use crate::core::texture::*;

///
/// A 2D depth texture that can be rendered into and read from. See also [RenderTarget] and [DepthTarget].
///
pub struct DepthTexture2D {
    context: Context,
    id: crate::context::Texture,
    width: u32,
    height: u32,
}

impl DepthTexture2D {
    ///
    /// Constructs a new 2D depth texture.
    ///
    pub fn new<T: DepthTextureDataType>(
        context: &Context,
        width: u32,
        height: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> Self {
        let id = context.create_texture(TextureDescription {
            target: TextureTarget::Texture2D,
            format: T::depth_texture_format(),
            width,
            height,
            depth: 1,
            mip_levels: 1,
        });
        context.set_parameters(
            TextureTarget::Texture2D,
            &id,
            Interpolation::Nearest,
            Interpolation::Nearest,
            None,
            wrap_s,
            wrap_t,
            None,
        );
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
    pub fn as_depth_target(&self) -> DepthTarget<'_> {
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

    pub(in crate::core) fn as_depth_attachment(&self) -> FramebufferAttachment<'_> {
        FramebufferAttachment::Texture {
            target: TextureTarget::Texture2D,
            texture: &self.id,
            level: 0,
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
}

impl Drop for DepthTexture2D {
    fn drop(&mut self) {
        self.context.delete_texture(&self.id);
    }
}
