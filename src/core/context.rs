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
pub trait Context: Clone + std::fmt::Debug {
    type Buffer: Clone;

    fn delete_buffer(&self, buffer: &Self::Buffer);
}
