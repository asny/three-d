use super::{FrameInput, FrameOutput, SurfaceSettings, WindowError};
use crate::core::Context;
use std::sync::Arc;
use winit::event_loop::EventLoop;
use winit::window;

#[cfg(feature = "glow")]
mod glow_surface;
#[cfg(feature = "glow")]
pub use glow_surface::*;

#[cfg(feature = "wgpu")]
mod wgpu_surface;
#[cfg(feature = "wgpu")]
pub use wgpu_surface::*;

pub trait Surface {
    type C: Context;

    /// Creates a new surface from a [winit] window.
    fn from_winit_window(
        winit_window: &Arc<window::Window>,
        event_loop: &EventLoop<()>,
        surface_settings: SurfaceSettings,
    ) -> Result<Self, WindowError>
    where
        Self: Sized;

    fn resize(&mut self, physical_size: winit::dpi::PhysicalSize<u32>);

    fn render_pass<F: 'static + FnMut(FrameInput<Self::C>) -> FrameOutput>(
        &mut self,
        frame_input: FrameInput<Self::C>,
        callback: &mut F,
    ) -> FrameOutput;

    fn swap_buffers(&mut self) -> Result<(), WindowError>;

    fn context(&self) -> Self::C;
}
