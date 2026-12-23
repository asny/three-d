use super::{SurfaceSettings, WindowError};
use crate::context::WgpuContext;
use crate::core::Context;
use std::cell::RefCell;
use std::sync::Arc;
use wgpu::*;
use winit::dpi::PhysicalSize;
use winit::window::Window;

pub struct WgpuSurface {
    pub(super) context: Context,
    wgpu_context: WgpuContext,
    window: Arc<Window>,
    instance: Instance,
    surface: RefCell<Surface<'static>>,
    configuration: RefCell<SurfaceConfiguration>,
    multisamples: u8,
}

impl WgpuSurface {
    pub async fn from_winit_window(
        window: &Arc<Window>,
        settings: SurfaceSettings,
    ) -> Result<Self, WindowError> {
        let instance = Instance::new(InstanceDescriptor::new_with_display_handle(Box::new(
            window.clone(),
        )));
        #[cfg(not(target_arch = "wasm32"))]
        let (surface, adapter) = {
            let surface = instance.create_surface(window.clone())?;
            let options = RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            };
            let adapter = instance.request_adapter(&options).await?;
            (surface, adapter)
        };
        // Creating the surface makes it impossible to use the canvas for WebGL, so do that last
        #[cfg(target_arch = "wasm32")]
        let adapter = instance.request_adapter(&Default::default()).await?;
        let (device, queue) = adapter
            .request_device(&WgpuContext::device_descriptor(&adapter))
            .await?;
        #[cfg(target_arch = "wasm32")]
        let surface = instance.create_surface(window.clone())?;

        // The shaders output sRGB colors, so the surface must not convert the colors to sRGB again
        let format = surface
            .get_capabilities(&adapter)
            .formats
            .into_iter()
            .find(|format| {
                matches!(
                    format,
                    TextureFormat::Bgra8Unorm | TextureFormat::Rgba8Unorm
                )
            })
            .ok_or(WindowError::SurfaceCreationError)?;
        let size = window.inner_size();
        let configuration = SurfaceConfiguration {
            usage: TextureUsages::RENDER_ATTACHMENT,
            format,
            view_formats: Vec::new(),
            alpha_mode: CompositeAlphaMode::Auto,
            width: size.width.max(1),
            height: size.height.max(1),
            desired_maximum_frame_latency: 2,
            present_mode: present_mode(settings.vsync),
        };

        let wgpu_context = WgpuContext::new(device, queue);
        let surface = Self {
            context: Context::from_wgpu_context(wgpu_context.clone()),
            wgpu_context,
            window: window.clone(),
            instance,
            surface: RefCell::new(surface),
            configuration: RefCell::new(configuration),
            multisamples: settings.multisamples,
        };
        surface.configure();
        surface.resize_screen();
        Ok(surface)
    }

    pub fn resize(&self, physical_size: PhysicalSize<u32>) {
        let width = physical_size.width.max(1);
        let height = physical_size.height.max(1);
        {
            let mut configuration = self.configuration.borrow_mut();
            if (configuration.width, configuration.height) == (width, height) {
                return;
            }
            configuration.width = width;
            configuration.height = height;
        }
        self.configure();
        self.resize_screen();
    }

    fn resize_screen(&self) {
        let configuration = self.configuration.borrow();
        self.wgpu_context.resize_screen(
            configuration.width,
            configuration.height,
            self.multisamples as u32,
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_vsync(&self, enabled: bool) {
        self.configuration.borrow_mut().present_mode = present_mode(enabled);
        self.configure();
    }

    fn configure(&self) {
        self.surface
            .borrow()
            .configure(&self.wgpu_context.device, &self.configuration.borrow());
    }

    pub fn present(&self) -> Result<(), WindowError> {
        let current_texture = self.surface.borrow().get_current_texture();
        match current_texture {
            CurrentSurfaceTexture::Success(texture) => self.present_texture(texture),
            CurrentSurfaceTexture::Suboptimal(texture) => {
                self.present_texture(texture);
                self.configure();
            }
            CurrentSurfaceTexture::Outdated => self.configure(),
            CurrentSurfaceTexture::Lost => {
                let surface = self.instance.create_surface(self.window.clone())?;
                *self.surface.borrow_mut() = surface;
                self.configure();
            }
            CurrentSurfaceTexture::Occluded | CurrentSurfaceTexture::Timeout => {}
            CurrentSurfaceTexture::Validation => {
                panic!("the window surface is not valid")
            }
        }
        // If there is nothing to present to
        self.wgpu_context.submit();
        Ok(())
    }

    fn present_texture(&self, texture: SurfaceTexture) {
        let view = texture.texture.create_view(&Default::default());
        self.wgpu_context
            .present(&view, self.configuration.borrow().format);
        texture.present();
    }
}

fn present_mode(vsync: bool) -> PresentMode {
    if vsync {
        PresentMode::AutoVsync
    } else {
        PresentMode::AutoNoVsync
    }
}
