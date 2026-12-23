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
    pub fn from_winit_window(
        window: &Arc<Window>,
        settings: SurfaceSettings,
    ) -> Result<Self, WindowError> {
        let instance = Instance::new(InstanceDescriptor::new_with_display_handle(Box::new(
            window.clone(),
        )));
        let surface = instance.create_surface(window.clone()).unwrap();
        let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .unwrap();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&WgpuContext::device_descriptor(&adapter)))
                .unwrap();

        // The shaders output sRGB colors, so the surface must not convert the colors to sRGB again
        let formats = surface.get_capabilities(&adapter).formats;
        let format = formats
            .iter()
            .find(|format| {
                matches!(
                    format,
                    TextureFormat::Bgra8Unorm | TextureFormat::Rgba8Unorm
                )
            })
            .unwrap();
        let size = window.inner_size();
        let configuration = SurfaceConfiguration {
            usage: TextureUsages::RENDER_ATTACHMENT,
            format: *format,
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
        surface.resize(size);
        Ok(surface)
    }

    pub fn resize(&self, physical_size: PhysicalSize<u32>) {
        let mut configuration = self.configuration.borrow_mut();
        configuration.width = physical_size.width.max(1);
        configuration.height = physical_size.height.max(1);
        self.surface
            .borrow()
            .configure(&self.wgpu_context.device, &configuration);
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

    pub fn present(&self) {
        let current_texture = self.surface.borrow().get_current_texture();
        match current_texture {
            CurrentSurfaceTexture::Success(texture) => self.present_texture(texture),
            CurrentSurfaceTexture::Suboptimal(texture) => {
                self.present_texture(texture);
                self.configure();
            }
            CurrentSurfaceTexture::Outdated => self.configure(),
            CurrentSurfaceTexture::Lost => {
                *self.surface.borrow_mut() =
                    self.instance.create_surface(self.window.clone()).unwrap();
                self.configure();
            }
            CurrentSurfaceTexture::Occluded | CurrentSurfaceTexture::Timeout => {}
            CurrentSurfaceTexture::Validation => {
                unreachable!("validation errors panic since there is no error scope")
            }
        }
        // If there is nothing to present to
        self.wgpu_context.submit();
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
