use super::{FrameInput, FrameOutput, SurfaceSettings, WindowError};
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
    surface: Surface<'static>,
    configuration: RefCell<SurfaceConfiguration>,
    surface_texture: RefCell<Option<SurfaceTexture>>,
}

impl WgpuSurface {
    pub fn from_winit_window(
        window: &Arc<Window>,
        settings: SurfaceSettings,
    ) -> Result<Self, WindowError> {
        let instance = Instance::new(InstanceDescriptor::new_with_display_handle(Box::new(
            window.clone(),
        )));

        let adapter =
            pollster::block_on(instance.request_adapter(&RequestAdapterOptions::default()))
                .unwrap();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&DeviceDescriptor::default())).unwrap();

        let surface = instance.create_surface(window.clone()).unwrap();
        let format = surface.get_capabilities(&adapter).formats[0];
        let size = window.inner_size();
        let configuration = SurfaceConfiguration {
            usage: TextureUsages::RENDER_ATTACHMENT,
            format,
            // Request compatibility with the sRGB-format texture view we‘re going to create later.
            view_formats: vec![format.add_srgb_suffix()],
            alpha_mode: CompositeAlphaMode::Auto,
            width: size.width.max(1),
            height: size.height.max(1),
            desired_maximum_frame_latency: 2,
            present_mode: present_mode(settings.vsync),
        };
        surface.configure(&device, &configuration);

        let wgpu_context = WgpuContext::new(device, queue);
        Ok(Self {
            context: Context::from_wgpu_context(wgpu_context.clone()),
            wgpu_context,
            surface,
            configuration: RefCell::new(configuration),
            surface_texture: RefCell::new(None),
        })
    }

    pub fn resize(&self, physical_size: PhysicalSize<u32>) {
        let mut configuration = self.configuration.borrow_mut();
        configuration.width = physical_size.width.max(1);
        configuration.height = physical_size.height.max(1);
        self.surface
            .configure(&self.wgpu_context.device, &configuration);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_vsync(&self, enabled: bool) {
        let mut configuration = self.configuration.borrow_mut();
        configuration.present_mode = present_mode(enabled);
        self.surface
            .configure(&self.wgpu_context.device, &configuration);
    }

    pub fn render_pass(
        &self,
        frame_input: FrameInput,
        callback: &mut impl FnMut(FrameInput) -> FrameOutput,
    ) -> FrameOutput {
        let surface_texture = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(texture) => texture,
            CurrentSurfaceTexture::Validation => {
                unreachable!("No error scope registered, so validation errors will panic")
            }
            // TODO: Recreate the surface if it is lost and configure it again if it is outdated
            CurrentSurfaceTexture::Occluded
            | CurrentSurfaceTexture::Timeout
            | CurrentSurfaceTexture::Suboptimal(_)
            | CurrentSurfaceTexture::Outdated
            | CurrentSurfaceTexture::Lost => return FrameOutput::default(),
        };

        // Without add_srgb_suffix() the image we will be working with might not be "gamma correct".
        let format = self.configuration.borrow().format.add_srgb_suffix();
        let view = surface_texture.texture.create_view(&TextureViewDescriptor {
            format: Some(format),
            ..Default::default()
        });
        *self.surface_texture.borrow_mut() = Some(surface_texture);

        self.wgpu_context.start_render_pass(view, format);
        let frame_output = callback(frame_input);
        self.wgpu_context.end_render_pass();
        frame_output
    }

    /// Present the current surface texture - should always be called after rendering.
    pub fn present(&self) {
        if let Some(surface_texture) = self.surface_texture.borrow_mut().take() {
            surface_texture.present();
        }
    }
}

fn present_mode(vsync: bool) -> PresentMode {
    if vsync {
        PresentMode::AutoVsync
    } else {
        PresentMode::AutoNoVsync
    }
}
