use super::{Backend, FrameInput, FrameOutput, SurfaceSettings, WindowError};
use crate::core::Context;
use std::sync::Arc;
use winit::window::Window;

#[cfg(feature = "glow")]
mod glow_surface;
#[cfg(feature = "glow")]
use glow_surface::*;

#[cfg(feature = "wgpu")]
mod wgpu_surface;
#[cfg(feature = "wgpu")]
use wgpu_surface::*;

///
/// A windowed graphics context, ie. a graphics context that is associated with a window.
///
pub struct WindowedContext {
    surface: Surface,
}

enum Surface {
    #[cfg(feature = "glow")]
    Glow(GlowSurface),
    #[cfg(feature = "wgpu")]
    Wgpu(WgpuSurface),
}

impl WindowedContext {
    ///
    /// Creates a new windowed context from a [winit](https://crates.io/crates/winit) window
    /// using the graphics backend specified in the settings.
    ///
    pub fn from_winit_window(
        window: &Arc<Window>,
        settings: SurfaceSettings,
    ) -> Result<Self, WindowError> {
        #[cfg(not(target_arch = "wasm32"))]
        if settings.multisamples > 0 && !settings.multisamples.is_power_of_two() {
            Err(WindowError::InvalidNumberOfMSAASamples)?;
        }
        let surface = match settings.backend {
            #[cfg(feature = "glow")]
            Backend::Glow => Surface::Glow(GlowSurface::from_winit_window(window, settings)?),
            #[cfg(feature = "wgpu")]
            Backend::Wgpu => Surface::Wgpu(WgpuSurface::from_winit_window(window, settings)?),
        };
        Ok(Self { surface })
    }

    ///
    /// Creates a new context from a canvas. This always uses the glow backend.
    ///
    #[cfg(all(feature = "glow", target_arch = "wasm32"))]
    pub fn from_canvas(
        canvas: web_sys::HtmlCanvasElement,
        settings: SurfaceSettings,
    ) -> Result<Self, WindowError> {
        Ok(Self {
            surface: Surface::Glow(GlowSurface::from_canvas(canvas, settings)?),
        })
    }

    /// Resizes the context
    pub fn resize(&self, physical_size: winit::dpi::PhysicalSize<u32>) {
        match &self.surface {
            #[cfg(feature = "glow")]
            Surface::Glow(surface) => surface.resize(physical_size),
            #[cfg(feature = "wgpu")]
            Surface::Wgpu(surface) => surface.resize(physical_size),
        }
    }

    ///
    /// Calls the `callback` which renders the frame. Everything rendered to the screen with the wgpu backend must be rendered inside the callback.
    ///
    pub fn render_pass(
        &self,
        frame_input: FrameInput,
        callback: &mut impl FnMut(FrameInput) -> FrameOutput,
    ) -> FrameOutput {
        match &self.surface {
            #[cfg(feature = "glow")]
            Surface::Glow(_) => callback(frame_input),
            #[cfg(feature = "wgpu")]
            Surface::Wgpu(surface) => surface.render_pass(frame_input, callback),
        }
    }

    /// Make this context current. Needed when using multiple windows (contexts) on native.
    pub fn make_current(&self) -> Result<(), WindowError> {
        match &self.surface {
            #[cfg(feature = "glow")]
            Surface::Glow(surface) => surface.make_current(),
            #[cfg(feature = "wgpu")]
            Surface::Wgpu(_) => Ok(()),
        }
    }

    /// Swap buffers - should always be called after rendering.
    pub fn swap_buffers(&self) -> Result<(), WindowError> {
        match &self.surface {
            #[cfg(feature = "glow")]
            Surface::Glow(surface) => surface.swap_buffers(),
            #[cfg(feature = "wgpu")]
            Surface::Wgpu(surface) => {
                surface.present();
                Ok(())
            }
        }
    }

    /// Enables or disabled vsync.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_vsync(&self, enabled: bool) -> Result<(), WindowError> {
        match &self.surface {
            #[cfg(feature = "glow")]
            Surface::Glow(surface) => surface.set_vsync(enabled),
            #[cfg(feature = "wgpu")]
            Surface::Wgpu(surface) => {
                surface.set_vsync(enabled);
                Ok(())
            }
        }
    }
}

impl std::ops::Deref for WindowedContext {
    type Target = Context;

    fn deref(&self) -> &Self::Target {
        match &self.surface {
            #[cfg(feature = "glow")]
            Surface::Glow(surface) => &surface.context,
            #[cfg(feature = "wgpu")]
            Surface::Wgpu(surface) => &surface.context,
        }
    }
}
