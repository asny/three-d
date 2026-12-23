#![allow(unsafe_code)]
use crate::core::{Context, CoreError, Viewport};
use std::sync::Arc;
use winit::event::{Event, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoop};
use winit::*;

mod settings;
pub use settings::*;

mod frame_io;
pub use frame_io::*;

mod frame_input_generator;
pub use frame_input_generator::*;

mod windowed_context;
pub use windowed_context::*;

use thiserror::Error;
///
/// Error associated with a window.
///
#[derive(Error, Debug)]
#[allow(missing_docs)]
pub enum WindowError {
    #[cfg(all(feature = "glow", not(target_arch = "wasm32")))]
    #[error("glutin error")]
    GlutinError(#[from] glutin::error::Error),
    #[error("winit error")]
    WinitError(#[from] winit::error::OsError),
    #[error("winit event loop error")]
    WinitEventLoopError(#[from] winit::error::EventLoopError),
    #[cfg(not(target_arch = "wasm32"))]
    #[error("window/display handle error")]
    HandleError(#[from] winit::raw_window_handle::HandleError),
    #[error("error in three-d")]
    ThreeDError(#[from] CoreError),
    #[error("the number of MSAA samples must be a power of two")]
    InvalidNumberOfMSAASamples,
    #[cfg(any(feature = "wgpu", not(target_arch = "wasm32")))]
    #[error("it's not possible to create a graphics context/surface with the given settings")]
    SurfaceCreationError,
    #[cfg(feature = "wgpu")]
    #[error("unable to create a wgpu surface")]
    WgpuSurfaceError(#[from] wgpu::CreateSurfaceError),
    #[cfg(feature = "wgpu")]
    #[error(
        "unable to find a wgpu adapter, maybe WebGPU, Vulkan, Metal or DirectX is not supported"
    )]
    WgpuAdapterError(#[from] wgpu::RequestAdapterError),
    #[cfg(feature = "wgpu")]
    #[error("unable to create a wgpu device")]
    WgpuDeviceError(#[from] wgpu::RequestDeviceError),
    #[cfg(all(feature = "wgpu", target_arch = "wasm32"))]
    #[error("the backend requires asynchronous setup on web, for example using Window::new_async")]
    AsyncSetupRequired,
    #[cfg(target_arch = "wasm32")]
    #[error("failed to find a canvas")]
    CanvasMissing,
    #[cfg(target_arch = "wasm32")]
    #[error("unable to convert canvas to html canvas: {0}")]
    CanvasConvertFailed(String),
    #[cfg(target_arch = "wasm32")]
    #[error("unable to get webgl2 context for the given canvas, maybe the browser doesn't support WebGL2{0}")]
    WebGL2NotSupported(String),
    #[cfg(target_arch = "wasm32")]
    #[error("unable to get EXT_color_buffer_float extension for the given canvas, maybe the browser doesn't support EXT_color_buffer_float: {0}")]
    ColorBufferFloatNotSupported(String),
    #[cfg(target_arch = "wasm32")]
    #[error("unable to get OES_texture_float extension for the given canvas, maybe the browser doesn't support OES_texture_float: {0}")]
    OESTextureFloatNotSupported(String),
}

///
/// Default window, context and event handling which uses [winit](https://crates.io/crates/winit).
///
/// To get full control over the creation of the [winit](https://crates.io/crates/winit) window, use [Window::from_winit_window].
/// To take control over everything, including the context creation and [winit](https://crates.io/crates/winit) event loop,
/// use [WindowedContext::from_winit_window] and [FrameInputGenerator].
///
pub struct Window {
    window: Arc<winit::window::Window>,
    event_loop: EventLoop<()>,
    gl: WindowedContext,
}

impl Window {
    ///
    /// Constructs a new Window with the given [settings].
    ///
    ///
    /// [settings]: WindowSettings
    pub fn new(window_settings: WindowSettings) -> Result<Self, WindowError> {
        Self::from_event_loop(window_settings, EventLoop::new()?)
    }

    ///
    /// Same as [Window::new] except that it supports all [backends](Backend) on web.
    ///
    pub async fn new_async(window_settings: WindowSettings) -> Result<Self, WindowError> {
        let event_loop = EventLoop::new()?;
        let surface_settings = window_settings.surface_settings;
        let winit_window = Self::create_winit_window(window_settings, &event_loop)?;
        Self::from_winit_window_async(winit_window, event_loop, surface_settings).await
    }

    /// Exactly the same as [`Window::new()`] except with the ability to supply
    /// an existing [`EventLoop`].
    pub fn from_event_loop(
        window_settings: WindowSettings,
        event_loop: EventLoop<()>,
    ) -> Result<Self, WindowError> {
        let surface_settings = window_settings.surface_settings;
        let winit_window = Self::create_winit_window(window_settings, &event_loop)?;
        Self::from_winit_window(winit_window, event_loop, surface_settings)
    }

    #[allow(deprecated)] // Uses the closure-based winit event loop for now
    fn create_winit_window(
        window_settings: WindowSettings,
        event_loop: &EventLoop<()>,
    ) -> Result<window::Window, WindowError> {
        #[cfg(not(target_arch = "wasm32"))]
        let window_attributes = {
            let window_attributes = window::Window::default_attributes()
                .with_title(&window_settings.title)
                .with_min_inner_size(dpi::LogicalSize::new(
                    window_settings.min_size.0,
                    window_settings.min_size.1,
                ))
                .with_decorations(!window_settings.borderless);

            match (window_settings.initial_size, window_settings.max_size) {
                (Some((width, height)), Some((max_width, max_height))) => window_attributes
                    .with_inner_size(dpi::LogicalSize::new(width as f64, height as f64))
                    .with_max_inner_size(dpi::LogicalSize::new(
                        max_width as f64,
                        max_height as f64,
                    )),
                (Some((width, height)), None) => window_attributes
                    .with_inner_size(dpi::LogicalSize::new(width as f64, height as f64)),
                (None, Some((width, height))) => window_attributes
                    .with_inner_size(dpi::LogicalSize::new(width as f64, height as f64))
                    .with_max_inner_size(dpi::LogicalSize::new(width as f64, height as f64)),
                (None, None) => window_attributes.with_maximized(true),
            }
        };
        #[cfg(target_arch = "wasm32")]
        let window_attributes = {
            use wasm_bindgen::JsCast;
            use winit::{dpi::LogicalSize, platform::web::WindowAttributesExtWebSys};

            let canvas = if let Some(canvas) = window_settings.canvas {
                canvas
            } else {
                web_sys::window()
                    .ok_or(WindowError::CanvasMissing)?
                    .document()
                    .ok_or(WindowError::CanvasMissing)?
                    .get_elements_by_tag_name("canvas")
                    .item(0)
                    .ok_or(WindowError::CanvasMissing)?
                    .dyn_into::<web_sys::HtmlCanvasElement>()
                    .map_err(|e| WindowError::CanvasConvertFailed(format!("{:?}", e)))?
            };

            let window_attributes = window::Window::default_attributes()
                .with_title(window_settings.title)
                .with_canvas(Some(canvas))
                .with_prevent_default(true);

            if let Some((width, height)) = window_settings.initial_size {
                window_attributes.with_inner_size(LogicalSize::new(width as f64, height as f64))
            } else {
                window_attributes
            }
        };

        let winit_window = event_loop.create_window(window_attributes)?;
        winit_window.focus_window();
        Ok(winit_window)
    }

    ///
    /// Creates a new window from a [winit](https://crates.io/crates/winit) window and event loop with the given surface settings, giving the user full
    /// control over the creation of the window.
    /// This method takes ownership of the winit window and event loop, if this is not desired, use a [WindowedContext] instead.
    ///
    pub fn from_winit_window(
        winit_window: window::Window,
        event_loop: EventLoop<()>,
        mut surface_settings: SurfaceSettings,
    ) -> Result<Self, WindowError> {
        let winit_window = Arc::new(winit_window);
        let mut gl = WindowedContext::from_winit_window(&winit_window, surface_settings);
        if gl.is_err() {
            surface_settings.multisamples = 0;
            gl = WindowedContext::from_winit_window(&winit_window, surface_settings);
        }

        Ok(Self {
            window: winit_window,
            event_loop,
            gl: gl?,
        })
    }

    ///
    /// Same as [Window::from_winit_window] except that it supports all [backends](Backend) on web.
    ///
    pub async fn from_winit_window_async(
        winit_window: window::Window,
        event_loop: EventLoop<()>,
        mut surface_settings: SurfaceSettings,
    ) -> Result<Self, WindowError> {
        let winit_window = Arc::new(winit_window);
        let mut gl =
            WindowedContext::from_winit_window_async(&winit_window, surface_settings).await;
        if gl.is_err() {
            surface_settings.multisamples = 0;
            gl = WindowedContext::from_winit_window_async(&winit_window, surface_settings).await;
        }

        Ok(Self {
            window: winit_window,
            event_loop,
            gl: gl?,
        })
    }

    ///
    /// Start the main render loop which calls the `callback` closure each frame.
    ///
    #[allow(deprecated)] // Uses the closure-based winit event loop for now
    pub fn render_loop<F: 'static + FnMut(FrameInput) -> FrameOutput>(self, mut callback: F) {
        let mut frame_input_generator = FrameInputGenerator::from_winit_window(&self.window);
        self.event_loop
            .run(move |event, event_loop| match event {
                Event::AboutToWait => {
                    self.window.request_redraw();
                }
                Event::WindowEvent { ref event, .. } => {
                    frame_input_generator.handle_winit_window_event(event);
                    match event {
                        WindowEvent::Resized(physical_size) => {
                            self.gl.resize(*physical_size);
                        }
                        WindowEvent::RedrawRequested => {
                            let frame_input = frame_input_generator.generate(&self.gl);
                            let frame_output = callback(frame_input);
                            if frame_output.exit {
                                event_loop.exit();
                            } else {
                                if frame_output.swap_buffers
                                    && option_env!("THREE_D_SCREENSHOT").is_none()
                                {
                                    self.window.pre_present_notify();
                                    self.gl.swap_buffers().unwrap();
                                }
                                if frame_output.wait_next_event {
                                    event_loop.set_control_flow(ControlFlow::Wait);
                                } else {
                                    event_loop.set_control_flow(ControlFlow::Poll);
                                    self.window.request_redraw();
                                }
                            }
                        }
                        WindowEvent::CloseRequested => event_loop.exit(),
                        _ => (),
                    }
                }
                _ => (),
            })
            .unwrap();
    }

    ///
    /// Return the current logical size of the window.
    ///
    pub fn size(&self) -> (u32, u32) {
        self.window
            .inner_size()
            .to_logical::<f64>(self.window.scale_factor())
            .into()
    }

    ///
    /// Returns the current viewport of the window in physical pixels (the size of the screen returned from [FrameInput::screen]).
    ///
    pub fn viewport(&self) -> Viewport {
        let (w, h): (u32, u32) = self.window.inner_size().into();
        Viewport::new_at_origo(w, h)
    }

    ///
    /// Returns the device pixel ratio for this window.
    ///
    pub fn device_pixel_ratio(&self) -> f32 {
        self.window.scale_factor() as f32
    }

    ///
    /// Returns the graphics context for this window.
    ///
    pub fn context(&self) -> Context {
        (*self.gl).clone()
    }

    ///
    /// Same as [Window::context].
    ///
    pub fn gl(&self) -> Context {
        self.context()
    }
}
