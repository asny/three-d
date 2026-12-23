use crate::context::WgpuContext;
use egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub(super) struct WgpuPainter {
    context: WgpuContext,
    renderer: Renderer,
}

impl WgpuPainter {
    pub fn new(context: &WgpuContext) -> Self {
        Self {
            context: context.clone(),
            renderer: Renderer::new(&context.device, FORMAT, RendererOptions::default()),
        }
    }

    pub fn paint(
        &mut self,
        width: u32,
        height: u32,
        pixels_per_point: f32,
        meshes: &[egui::ClippedPrimitive],
        textures: &egui::TexturesDelta,
    ) {
        let WgpuContext { device, queue, .. } = &self.context;
        for (id, texture) in &textures.set {
            self.renderer.update_texture(device, queue, *id, texture);
        }
        let screen = ScreenDescriptor {
            size_in_pixels: [width, height],
            pixels_per_point,
        };
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut commands =
            self.renderer
                .update_buffers(device, queue, &mut encoder, meshes, &screen);

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &texture.create_view(&Default::default()),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            })
            .forget_lifetime();
        self.renderer.render(&mut pass, meshes, &screen);
        drop(pass);
        commands.push(encoder.finish());
        queue.submit(commands);

        self.context.draw_overlay(&texture);
        for id in &textures.free {
            self.renderer.free_texture(id);
        }
    }
}
