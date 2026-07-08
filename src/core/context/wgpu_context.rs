use super::Context;
use std::sync::{Arc, RwLock};
use wgpu::*;

pub struct Pass {
    encoder: CommandEncoder,
    render_pass: RenderPass<'static>,
}

#[derive(Clone)]
pub struct WgpuContext {
    pub device: Arc<Device>,
    pub queue: Arc<Queue>,
    pass: Arc<RwLock<Option<Pass>>>,
}

impl Context for WgpuContext {
    type Buffer = wgpu::Buffer;

    fn delete_buffer(&self, buffer: &Self::Buffer) {
        unsafe { todo!() }
    }
}

impl std::fmt::Debug for WgpuContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WgpuContext")
            .field("device", &self.device)
            .field("queue", &self.queue)
            .finish()
    }
}

impl WgpuContext {
    pub fn new(device: Device, queue: Queue) -> Self {
        Self {
            device: Arc::new(device),
            queue: Arc::new(queue),
            pass: Arc::new(RwLock::new(None)),
        }
    }

    pub fn start_render_pass(&self, surface_texture: TextureView) {
        // Renders a GREEN screen
        let mut encoder = self.device.create_command_encoder(&Default::default());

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

        (*self.pass.write().unwrap()) = Some(Pass {
            encoder,
            render_pass,
        });
    }

    pub fn end_render_pass(&self) {
        if let Some(Pass {
            encoder,
            render_pass,
        }) = self.pass.write().unwrap().take()
        {
            // End the renderpass.
            drop(render_pass);

            // Submit the command in the queue to execute
            self.queue.submit([encoder.finish()]);
        }
    }
}
