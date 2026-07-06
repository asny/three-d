use super::{SurfaceSettings, WindowError};
use crate::{Context, WgpuContext};
use std::sync::Arc;
use wgpu::*;
use winit::dpi::PhysicalSize;
use winit::window::Window;

///
/// A windowed graphics context, ie. a graphics context that is associated with a window.
///
pub struct WgpuSurface {
    context: WgpuContext,
    instance: Instance,
    adapter: Adapter,
    surface: Surface<'static>,
    surface_texture: Option<SurfaceTexture>,
    render_pass: Option<(CommandEncoder, RenderPass<'static>)>,
}

impl WgpuSurface {
    /// Creates a new windowed context from a [winit](https://crates.io/crates/winit) window.
    #[allow(unsafe_code)]
    pub fn from_winit_window(
        window: Arc<Window>,
        event_loop: &winit::event_loop::EventLoop<()>,
        settings: SurfaceSettings,
    ) -> Result<Self, WindowError> {
        let display_handle = event_loop.owned_display_handle();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(
            Box::new(display_handle),
        ));

        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .unwrap();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();

        let surface = instance.create_surface(window.clone()).unwrap();

        let context = WgpuContext {
            device: Arc::new(device),
            queue: Arc::new(queue),
        };

        let windowed_context = Self {
            context,
            surface,
            instance,
            adapter,
            surface_texture: None,
            render_pass: None,
        };

        windowed_context.resize(window.inner_size());

        Ok(windowed_context)
    }

    /// Resizes the context
    pub fn resize(&self, physical_size: PhysicalSize<u32>) {
        let width = physical_size.width.max(1);
        let height = physical_size.height.max(1);
        let surface_format = self.surface_format();
        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            // Request compatibility with the sRGB-format texture view we‘re going to create later.
            view_formats: vec![surface_format.add_srgb_suffix()],
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            width,
            height,
            desired_maximum_frame_latency: 2,
            present_mode: wgpu::PresentMode::AutoVsync,
        };
        self.surface
            .configure(&self.context.device, &surface_config);
    }

    pub fn start_render_pass(&mut self) {
        // Renders a GREEN screen
        let mut encoder = self
            .context
            .device
            .create_command_encoder(&Default::default());

        // TODO: If surface texture is None, recreate the surface
        let surface_texture = self.surface_texture().unwrap();

        // Create the renderpass which will clear the screen.
        let render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &surface_texture,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::GREEN),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let render_pass = render_pass.forget_lifetime();

        self.render_pass = Some((encoder, render_pass))
    }

    pub fn end_render_pass(&mut self) {
        if let Some((encoder, render_pass)) = self.render_pass.take() {
            // End the renderpass.
            drop(render_pass);

            // Submit the command in the queue to execute
            self.context.queue.submit([encoder.finish()]);
        }
    }

    fn surface_texture(&mut self) -> Option<TextureView> {
        self.surface_texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) => Some(texture),
            wgpu::CurrentSurfaceTexture::Occluded | wgpu::CurrentSurfaceTexture::Timeout => None,
            wgpu::CurrentSurfaceTexture::Suboptimal(_) | wgpu::CurrentSurfaceTexture::Outdated => {
                None
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                unreachable!("No error scope registered, so validation errors will panic")
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                // surface = self.instance.create_surface(winit_window.clone()).unwrap();
                // self.resize(frame_input.window_width, frame_input.window_height);
                None
            }
        };

        self.surface_texture.as_ref().map(|s| {
            s.texture.create_view(&wgpu::TextureViewDescriptor {
                // Without add_srgb_suffix() the image we will be working with
                // might not be "gamma correct".
                format: Some(self.surface_format().add_srgb_suffix()),
                ..Default::default()
            })
        })
    }

    /// Present the current surface texture - should always be called after rendering.
    pub fn swap_buffers(&mut self) -> Result<(), WindowError> {
        if let Some(surface_texture) = self.surface_texture.take() {
            surface_texture.present();
        }
        Ok(())
    }

    fn surface_format(&self) -> TextureFormat {
        self.surface.get_capabilities(&self.adapter).formats[0]
    }

    pub fn context(&self) -> Context {
        Context::Wgpu(self.context.clone())
    }
}
