#![cfg_attr(docsrs, feature(doc_cfg))]
#![warn(clippy::all)]
#![allow(clippy::too_many_arguments)]
#![warn(missing_docs)]
#![warn(unsafe_code)]
//!
//! A 3D renderer which enables out-of-the-box build to both desktop and web with the same code.
//! See the [README](https://crates.io/crates/three-d) for more information and
//! the [examples](https://github.com/asny/three-d/tree/master/examples) for how to use it.
//!

#[cfg(not(any(feature = "glow", feature = "wgpu")))]
compile_error!("at least one of the features `glow` and `wgpu` must be enabled");

pub mod context;

pub mod core;

pub mod renderer;
pub use renderer::*;

pub mod window;
#[allow(unused_imports)]
pub use window::*;

mod gui;
#[allow(unused_imports)]
pub use gui::*;
