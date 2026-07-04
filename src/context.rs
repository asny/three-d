//!
//! Low-level graphics abstraction layer which maps one-to-one with the OpenGL graphics API on native
//! and WebGL2 graphics API on web. This is just a re-export of the [glow](https://crates.io/crates/glow) crate.
//! Use this if you want to have complete control of a feature but be aware that there are no safety checks.
//!
#![allow(unsafe_code)]

#[cfg(feature = "wgpu")]
mod wgpu_context;
#[cfg(feature = "wgpu")]
pub use wgpu_context::*;

pub use glow::*;

use std::sync::Arc;
#[derive(Clone)]
pub struct GlContext {
    context: Arc<Context>,
    pub vao: crate::context::VertexArray,
}

impl GlContext {
    pub fn new(context: Context) -> Result<Self, String> {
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

impl std::ops::Deref for GlContext {
    type Target = Arc<crate::context::Context>;
    fn deref(&self) -> &Self::Target {
        &self.context
    }
}
