// Entry point for non-wasm
#[cfg(not(target_arch = "wasm32"))]
#[tokio::main]
async fn main() {
    run().await;
}

use three_d::*;

pub async fn run() {
    // Create a window (a canvas on web)
    let window = Window::new(WindowSettings {
        title: "Core Triangle!".to_string(),
        #[cfg(not(target_arch = "wasm32"))]
        max_size: Some((1280, 720)),
        ..Default::default()
    })
    .unwrap();

    let display = window.event_loop.owned_display_handle();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(
        Box::new(display),
    ));

    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions::default())
        .await
        .unwrap();
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor::default())
        .await
        .unwrap();

    let winit_window = window.window.clone();
    let mut surface = instance.create_surface(winit_window.clone()).unwrap();
    let cap = surface.get_capabilities(&adapter);
    let surface_format = cap.formats[0];

    // Configure surface for the first time
    let (width, height) = window.size();
    configure_surface(&surface, &device, surface_format, width, height);

    let mut camera = Camera::new_perspective(
        window.viewport(),
        vec3(0.0, 0.0, 2.0),
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 1.0, 0.0),
        degrees(45.0),
        0.1,
        10.0,
    );

    window.render_loop(move |frame_input| {
        camera.set_viewport(frame_input.viewport);

        // TODO: Configure surface on resize

        // Create texture view.
        // NOTE: We must handle Timeout because the surface may be unavailable
        // (e.g., when the window is occluded on macOS).
        let surface_texture = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) => Some(texture),
            wgpu::CurrentSurfaceTexture::Occluded | wgpu::CurrentSurfaceTexture::Timeout => None,
            wgpu::CurrentSurfaceTexture::Suboptimal(_) | wgpu::CurrentSurfaceTexture::Outdated => {
                configure_surface(
                    &surface,
                    &device,
                    surface_format,
                    frame_input.window_width,
                    frame_input.window_height,
                );
                None
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                unreachable!("No error scope registered, so validation errors will panic")
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                surface = instance.create_surface(winit_window.clone()).unwrap();
                configure_surface(
                    &surface,
                    &device,
                    surface_format,
                    frame_input.window_width,
                    frame_input.window_height,
                );
                None
            }
        };
        if let Some(surface_texture) = surface_texture {
            let texture_view = surface_texture
                .texture
                .create_view(&wgpu::TextureViewDescriptor {
                    // Without add_srgb_suffix() the image we will be working with
                    // might not be "gamma correct".
                    format: Some(surface_format.add_srgb_suffix()),
                    ..Default::default()
                });

            // Renders a GREEN screen
            let mut encoder = device.create_command_encoder(&Default::default());
            // Create the renderpass which will clear the screen.
            let renderpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &texture_view,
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

            // If you wanted to call any drawing commands, they would go here.

            // End the renderpass.
            drop(renderpass);

            // Submit the command in the queue to execute
            queue.submit([encoder.finish()]);
            winit_window.pre_present_notify();
            surface_texture.present();
        }

        FrameOutput::default()
    });
}

fn configure_surface(
    surface: &wgpu::Surface,
    device: &wgpu::Device,
    surface_format: wgpu::TextureFormat,
    width: u32,
    height: u32,
) {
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
    surface.configure(device, &surface_config);
}
