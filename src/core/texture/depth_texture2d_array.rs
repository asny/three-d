use crate::core::texture::*;

///
/// An array of 2D depth textures that can be rendered into and read from. See also [RenderTarget] and [DepthTarget].
///
pub struct DepthTexture2DArray {
    context: Context,
    id: crate::context::Texture,
    width: u32,
    height: u32,
    depth: u32,
}

impl DepthTexture2DArray {
    ///
    /// Creates a new array of depth textures.
    ///
    pub fn new<T: DepthTextureDataType>(
        context: &Context,
        width: u32,
        height: u32,
        depth: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> Self {
        let id = context.create_texture(TextureDescription {
            target: TextureTarget::Texture2DArray,
            format: T::depth_texture_format(),
            width,
            height,
            depth,
            mip_levels: 1,
        });
        context.set_parameters(
            TextureTarget::Texture2DArray,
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
            depth,
        }
    }

    ///
    /// Returns a [DepthTarget] which can be used to clear, write to and read from the given layer of this texture.
    /// Combine this together with a [ColorTarget] with [RenderTarget::new] to be able to write to both a depth and color target at the same time.
    ///
    pub fn as_depth_target(&self, layer: u32) -> DepthTarget<'_> {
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

    pub(in crate::core) fn as_depth_attachment(&self, layer: u32) -> FramebufferAttachment<'_> {
        FramebufferAttachment::Texture {
            target: TextureTarget::Texture2DArray,
            texture: &self.id,
            level: 0,
            layer,
        }
    }

    pub(in crate::core) fn use_as_uniform(
        &self,
        location: &crate::context::UniformLocation,
        unit: u32,
    ) {
        self.context
            .use_texture(location, unit, TextureTarget::Texture2DArray, &self.id);
    }
}

impl Drop for DepthTexture2DArray {
    fn drop(&mut self) {
        self.context.delete_texture(&self.id);
    }
}
