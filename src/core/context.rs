use super::*;
use std::collections::HashMap;
use std::sync::RwLock;

#[cfg(feature = "gl")]
mod glow_context;
#[cfg(feature = "gl")]
pub use glow_context::*;

#[cfg(feature = "wgpu")]
mod wgpu_context;
#[cfg(feature = "wgpu")]
pub use wgpu_context::*;

///
/// Contains the low-level OpenGL/WebGL graphics context as well as other "global" variables.
/// Implements Deref with the low-level graphics context as target, so you can call low-level functionality
/// directly on this struct. Use the [context](crate::context) module to get access to low-level constants and structs.
///
#[derive(Clone)]
pub enum Context {
    #[cfg(feature = "gl")]
    Glow(GlowContext),
    #[cfg(feature = "wgpu")]
    Wgpu(WgpuContext),
}

impl Context {
    ///
    /// Creates a new mid-level context, used in this [core](crate::core) module, from a low-level OpenGL/WebGL context from the [context](crate::context) module.
    /// This should only be called directly if you are creating a low-level context yourself (ie. not using the features in the [window](crate::window) module).
    /// Since the content in the [context](crate::context) module is just a re-export of [glow](https://crates.io/crates/glow),
    /// you can also call this method with a reference counter to a glow context created using glow and not the re-export in [context](crate::context).
    ///
    #[cfg(feature = "gl")]
    pub fn from_gl_context(context: crate::context::Context) -> Result<Self, CoreError> {
        Ok(Self::Glow(
            GlowContext::new(context).map_err(CoreError::ContextCreation)?,
        ))
    }

    #[cfg(feature = "wgpu")]
    pub fn from_wgpu_context(context: WgpuContext) -> Result<Self, CoreError> {
        Ok(Self::Wgpu(context))
    }

    #[cfg(feature = "gl")]
    pub fn glow(self) -> GlowContext {
        let Self::Glow(gl_context) = self else {
            unreachable!()
        };
        gl_context
    }

    #[cfg(feature = "wgpu")]
    pub fn wgpu(self) -> WgpuContext {
        let Self::Wgpu(wgpu_context) = self else {
            unreachable!()
        };
        wgpu_context
    }
}

impl std::fmt::Debug for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Context");
        d.finish()
    }
}

#[cfg(feature = "gl")]
impl std::ops::Deref for Context {
    type Target = GlowContext;
    fn deref(&self) -> &Self::Target {
        let Self::Glow(gl_context) = self else {
            unreachable!()
        };
        gl_context
    }
}
