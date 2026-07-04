use glow::*;
use std::sync::Arc;

#[doc(hidden)]
pub use glow::HasContext;

#[derive(Clone)]
pub struct GlowContext {
    context: Arc<crate::context::Context>,
    pub vao: crate::context::VertexArray,
}

impl GlowContext {
    pub fn new(context: crate::context::Context) -> Result<Self, String> {
        let vao = unsafe {
            if !context.version().is_embedded {
                // Enable seamless cube map textures - not available on OpenGL ES and WebGL
                context.enable(crate::context::TEXTURE_CUBE_MAP_SEAMLESS);
            }
            context.pixel_store_i32(crate::context::UNPACK_ALIGNMENT, 1);
            context.pixel_store_i32(crate::context::PACK_ALIGNMENT, 1);
            // Create one Vertex Array Object which is then reused all the time.
            context.create_vertex_array()?
        };
        Ok(Self {
            vao,
            context: Arc::new(context),
        })
    }
}

impl std::ops::Deref for GlowContext {
    type Target = Arc<crate::context::Context>;
    fn deref(&self) -> &Self::Target {
        &self.context
    }
}
