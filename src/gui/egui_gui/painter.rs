use crate::core::*;
use egui::epaint::{ClippedPrimitive, ImageData, ImageDelta, Primitive};
use egui::{TextureFilter, TextureId, TextureWrapMode, TexturesDelta};
use std::collections::HashMap;

pub(super) struct Painter {
    context: Context,
    program: Program,
    textures: HashMap<TextureId, Texture2D>,
}

impl Painter {
    pub fn new(context: &Context) -> Self {
        Self {
            context: context.clone(),
            program: Program::from_source(
                context,
                include_str!("shaders/gui.vert"),
                include_str!("shaders/gui.frag"),
            )
            .expect("the GUI shader must compile"),
            textures: HashMap::new(),
        }
    }

    pub fn paint(
        &mut self,
        width: u32,
        height: u32,
        pixels_per_point: f32,
        primitives: &[ClippedPrimitive],
        textures: &TexturesDelta,
    ) {
        for (id, delta) in &textures.set {
            self.update_texture(*id, delta);
        }
        self.draw(width, height, pixels_per_point, primitives);
        for id in &textures.free {
            self.textures.remove(id);
        }
    }

    fn update_texture(&mut self, id: TextureId, delta: &ImageDelta) {
        let ImageData::Color(image) = &delta.image;
        let [width, height] = image.size.map(|size| size as u32);
        let data = image.pixels.iter().map(|c| c.to_array());
        let data = data.collect::<Vec<_>>();
        if let Some([x, y]) = delta.pos {
            let texture = &self.textures[&id];
            let scissor_box = ScissorBox {
                x: x as i32,
                y: (texture.height() - y as u32 - height) as i32,
                width,
                height,
            };
            texture.fill_partially(scissor_box, &data);
        } else {
            let options = &delta.options;
            let wrapping = match options.wrap_mode {
                TextureWrapMode::ClampToEdge => Wrapping::ClampToEdge,
                TextureWrapMode::Repeat => Wrapping::Repeat,
                TextureWrapMode::MirroredRepeat => Wrapping::MirroredRepeat,
            };
            let texture = Texture2D::new_empty::<[u8; 4]>(
                &self.context,
                width,
                height,
                interpolation(options.minification),
                interpolation(options.magnification),
                options.mipmap_mode.map(|filter| Mipmap {
                    filter: interpolation(filter),
                    ..Default::default()
                }),
                wrapping,
                wrapping,
            );
            texture.fill(&data);
            self.textures.insert(id, texture);
        }
    }

    fn draw(
        &self,
        width: u32,
        height: u32,
        pixels_per_point: f32,
        primitives: &[ClippedPrimitive],
    ) {
        // All meshes are put into the same buffers to avoid transferring data to the GPU between the draw calls
        let mut positions = Vec::new();
        let mut uvs = Vec::new();
        let mut colors = Vec::new();
        let mut indices = Vec::new();
        for primitive in primitives {
            let Primitive::Mesh(mesh) = &primitive.primitive else {
                panic!("paint callbacks are not supported in the GUI");
            };
            let first_vertex = positions.len() as u32;
            indices.extend(mesh.indices.iter().map(|i| first_vertex + i));
            for vertex in &mesh.vertices {
                positions.push(vec2(vertex.pos.x, vertex.pos.y));
                uvs.push(vec2(vertex.uv.x, vertex.uv.y));
                colors.push(vertex.color.to_array());
            }
        }
        if indices.is_empty() {
            return;
        }
        let positions = VertexBuffer::new_with_data(&self.context, &positions);
        let uvs = VertexBuffer::new_with_data(&self.context, &uvs);
        let colors = VertexBuffer::new_with_data(&self.context, &colors);
        let indices = ElementBuffer::new_with_data(&self.context, &indices);

        let render_states = RenderStates {
            write_mask: WriteMask::COLOR,
            depth_test: DepthTest::Always,
            // The colors are multiplied with alpha
            blend: Blend::Enabled {
                source_rgb_multiplier: BlendMultiplierType::One,
                source_alpha_multiplier: BlendMultiplierType::OneMinusDstAlpha,
                destination_rgb_multiplier: BlendMultiplierType::OneMinusSrcAlpha,
                destination_alpha_multiplier: BlendMultiplierType::One,
                rgb_equation: BlendEquationType::Add,
                alpha_equation: BlendEquationType::Add,
            },
            cull: Cull::None,
        };
        let viewport = Viewport::new_at_origo(width, height);
        let screen_size = vec2(width as f32, height as f32) / pixels_per_point;
        let mut first = 0;
        for ClippedPrimitive {
            clip_rect,
            primitive,
        } in primitives
        {
            let Primitive::Mesh(mesh) = primitive else {
                unreachable!()
            };
            let count = mesh.indices.len() as u32;
            let to_pixels = |points: f32| (points * pixels_per_point).round() as i32;
            let min_x = to_pixels(clip_rect.min.x).clamp(0, width as i32);
            let min_y = to_pixels(clip_rect.min.y).clamp(0, height as i32);
            let max_x = to_pixels(clip_rect.max.x).clamp(min_x, width as i32);
            let max_y = to_pixels(clip_rect.max.y).clamp(min_y, height as i32);
            if count > 0 && min_x < max_x && min_y < max_y {
                self.context.set_scissor(ScissorBox {
                    x: min_x,
                    y: height as i32 - max_y,
                    width: (max_x - min_x) as u32,
                    height: (max_y - min_y) as u32,
                });
                self.program.use_uniform("screenSize", screen_size);
                self.program
                    .use_texture("image", &self.textures[&mesh.texture_id]);
                self.program.use_vertex_attribute("position", &positions);
                self.program.use_vertex_attribute("uv", &uvs);
                self.program.use_vertex_attribute("color", &colors);
                self.program.draw_subset_of_elements(
                    render_states,
                    viewport,
                    &indices,
                    first,
                    count,
                );
            }
            first += count;
        }
        self.context.set_scissor(viewport.into());
    }
}

fn interpolation(filter: TextureFilter) -> Interpolation {
    match filter {
        TextureFilter::Nearest => Interpolation::Nearest,
        TextureFilter::Linear => Interpolation::Linear,
    }
}
