//!
//! Graphical User Interface support.
//!

#[cfg(any(feature = "egui-gui", feature = "egui-gui-wgpu"))]
#[cfg_attr(docsrs, doc(cfg(any(feature = "egui-gui", feature = "egui-gui-wgpu"))))]
mod egui_gui;
#[doc(inline)]
#[cfg(any(feature = "egui-gui", feature = "egui-gui-wgpu"))]
pub use egui_gui::*;
