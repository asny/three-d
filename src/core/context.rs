use super::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::RwLock;

///
/// Contains the graphics context as well as other "global" variables.
/// Implements Deref with the low-level [context](crate::context::Context) as target, so you can call low-level functionality
/// directly on this struct.
///
#[derive(Clone)]
pub struct Context {
    context: crate::context::Context,
    /// A cache of programs to avoid recompiling a [Program] every frame.
    pub programs: Arc<RwLock<HashMap<Vec<u8>, Program>>>,
}

impl Context {
    ///
    /// Creates a new mid-level context, used in this [core](crate::core) module, from a low-level OpenGL/WebGL context from the [glow](https://crates.io/crates/glow) crate.
    /// This should only be called directly if you are creating a low-level context yourself (ie. not using the features in the [window](crate::window) module).
    ///
    #[cfg(feature = "glow")]
    pub fn from_gl_context(context: Arc<glow::Context>) -> Result<Self, CoreError> {
        let context =
            crate::context::GlowContext::new(context).map_err(CoreError::ContextCreation)?;
        Ok(Self::new(crate::context::Context::Glow(context)))
    }

    ///
    /// Creates a new mid-level context, used in this [core](crate::core) module, from a [WgpuContext](crate::context::WgpuContext).
    /// This should only be called directly if you are creating a low-level context yourself (ie. not using the features in the [window](crate::window) module).
    ///
    #[cfg(feature = "wgpu")]
    pub fn from_wgpu_context(context: crate::context::WgpuContext) -> Self {
        Self::new(crate::context::Context::Wgpu(context))
    }

    fn new(context: crate::context::Context) -> Self {
        Self {
            context,
            programs: Arc::new(RwLock::new(HashMap::new())),
        }
    }
}

impl std::fmt::Debug for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Context");
        d.field("programs", &self.programs.read().unwrap().len());
        d.finish()
    }
}

impl std::ops::Deref for Context {
    type Target = crate::context::Context;
    fn deref(&self) -> &Self::Target {
        &self.context
    }
}
