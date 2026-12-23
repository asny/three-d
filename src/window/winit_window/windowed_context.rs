use super::{Backend, SurfaceSettings, WindowError};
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
    Wgpu(Box<WgpuSurface>),
}

impl WindowedContext {
    ///
    /// Creates a new windowed context from a [winit](https://crates.io/crates/winit) window
    /// using the graphics backend specified in the settings.
    ///
    /// On web, this returns an error if the backend requires asynchronous setup, use [WindowedContext::from_winit_window_async] instead.
    ///
    #[cfg_attr(
        all(target_arch = "wasm32", not(feature = "glow")),
        allow(unused_variables)
    )]
    pub fn from_winit_window(
        window: &Arc<Window>,
        settings: SurfaceSettings,
    ) -> Result<Self, WindowError> {
        match settings.backend {
            #[cfg(feature = "glow")]
            Backend::Glow => Self::new_glow(window, settings),
            #[cfg(all(feature = "wgpu", not(target_arch = "wasm32")))]
            _ => pollster::block_on(Self::from_winit_window_async(window, settings)),
            #[cfg(all(feature = "wgpu", target_arch = "wasm32"))]
            _ => Err(WindowError::AsyncSetupRequired),
        }
    }

    ///
    /// Same as [WindowedContext::from_winit_window] except that it supports all backends on web.
    ///
    pub async fn from_winit_window_async(
        window: &Arc<Window>,
        settings: SurfaceSettings,
    ) -> Result<Self, WindowError> {
        match settings.backend {
            #[cfg(feature = "glow")]
            Backend::Glow => Self::new_glow(window, settings),
            #[cfg(feature = "wgpu")]
            Backend::Wgpu => Self::new_wgpu(window, settings).await,
            #[cfg(all(feature = "glow", feature = "wgpu"))]
            Backend::Auto => match Self::new_wgpu(window, settings).await {
                Ok(context) => Ok(context),
                Err(_) => Self::new_glow(window, settings),
            },
        }
    }

    #[cfg(feature = "glow")]
    fn new_glow(window: &Window, settings: SurfaceSettings) -> Result<Self, WindowError> {
        #[cfg(not(target_arch = "wasm32"))]
        check_multisamples(settings)?;
        Ok(Self {
            surface: Surface::Glow(GlowSurface::from_winit_window(window, settings)?),
        })
    }

    #[cfg(feature = "wgpu")]
    async fn new_wgpu(
        window: &Arc<Window>,
        settings: SurfaceSettings,
    ) -> Result<Self, WindowError> {
        #[cfg(not(target_arch = "wasm32"))]
        check_multisamples(settings)?;
        Ok(Self {
            surface: Surface::Wgpu(Box::new(
                WgpuSurface::from_winit_window(window, settings).await?,
            )),
        })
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
            Surface::Wgpu(surface) => surface.present(),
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

#[cfg(not(target_arch = "wasm32"))]
fn check_multisamples(settings: SurfaceSettings) -> Result<(), WindowError> {
    if settings.multisamples > 0 && !settings.multisamples.is_power_of_two() {
        Err(WindowError::InvalidNumberOfMSAASamples)?;
    }
    Ok(())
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
