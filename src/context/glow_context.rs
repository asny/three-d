use super::*;
use std::collections::HashMap;
use std::sync::Arc;

#[doc(hidden)]
pub use glow::HasContext;

/// The OpenGL/WebGL backend.
#[derive(Clone)]
pub struct GlowContext {
    /// The low-level [glow] context.
    pub context: Arc<glow::Context>,
    vao: glow::VertexArray,
}

/// Pixels that are being copied to a buffer.
#[derive(Clone, Debug)]
pub struct GlowPixelRead {
    buffer: glow::Buffer,
    fence: glow::Fence,
    size_bytes: u32,
}

fn shader_compilation_error(typ: &str, log: String, source: &str) -> CoreError {
    let lines: Vec<String> = source
        .lines()
        .enumerate()
        .map(|(index, l)| format!("{:0>3}: {}", index + 1, l))
        .collect();
    CoreError::ShaderCompilation(typ.to_string(), lines.join("\n"), log)
}

fn texture_format_to_gl_internal(format: TextureFormat) -> u32 {
    match format {
        TextureFormat::R8 => glow::R8,
        TextureFormat::Rg8 => glow::RG8,
        TextureFormat::Rgb8 => glow::RGB8,
        TextureFormat::Rgba8 => glow::RGBA8,
        TextureFormat::R16F => glow::R16F,
        TextureFormat::Rg16F => glow::RG16F,
        TextureFormat::Rgb16F => glow::RGB16F,
        TextureFormat::Rgba16F => glow::RGBA16F,
        TextureFormat::R32F => glow::R32F,
        TextureFormat::Rg32F => glow::RG32F,
        TextureFormat::Rgb32F => glow::RGB32F,
        TextureFormat::Rgba32F => glow::RGBA32F,
        TextureFormat::Depth16 => glow::DEPTH_COMPONENT16,
        TextureFormat::Depth24 => glow::DEPTH_COMPONENT24,
        TextureFormat::Depth32F => glow::DEPTH_COMPONENT32F,
    }
}

fn texture_format_to_gl_format(format: TextureFormat) -> u32 {
    if format.is_depth() {
        return glow::DEPTH_COMPONENT;
    }
    match format.channels() {
        1 => glow::RED,
        2 => glow::RG,
        3 => glow::RGB,
        4 => glow::RGBA,
        _ => unreachable!(),
    }
}

/// Maps a backend-neutral [ComponentType] to the matching GL type enum.
fn component_type_to_gl(data_type: ComponentType) -> u32 {
    match data_type {
        ComponentType::U8 => glow::UNSIGNED_BYTE,
        ComponentType::I8 => glow::BYTE,
        ComponentType::U16 => glow::UNSIGNED_SHORT,
        ComponentType::I16 => glow::SHORT,
        ComponentType::U32 => glow::UNSIGNED_INT,
        ComponentType::I32 => glow::INT,
        ComponentType::F16 => glow::HALF_FLOAT,
        ComponentType::F32 => glow::FLOAT,
    }
}

/// Maps a backend-neutral [TextureTarget] to the matching GL texture target enum.
fn texture_target_to_gl(target: TextureTarget) -> u32 {
    match target {
        TextureTarget::Texture2D => glow::TEXTURE_2D,
        TextureTarget::Texture2DArray => glow::TEXTURE_2D_ARRAY,
        TextureTarget::Texture3D => glow::TEXTURE_3D,
        TextureTarget::TextureCubeMap => glow::TEXTURE_CUBE_MAP,
        TextureTarget::TextureCubeMapPositiveX => glow::TEXTURE_CUBE_MAP_POSITIVE_X,
        TextureTarget::TextureCubeMapNegativeX => glow::TEXTURE_CUBE_MAP_NEGATIVE_X,
        TextureTarget::TextureCubeMapPositiveY => glow::TEXTURE_CUBE_MAP_POSITIVE_Y,
        TextureTarget::TextureCubeMapNegativeY => glow::TEXTURE_CUBE_MAP_NEGATIVE_Y,
        TextureTarget::TextureCubeMapPositiveZ => glow::TEXTURE_CUBE_MAP_POSITIVE_Z,
        TextureTarget::TextureCubeMapNegativeZ => glow::TEXTURE_CUBE_MAP_NEGATIVE_Z,
    }
}

/// Maps a backend-neutral [Primitive] to the matching GL primitive mode.
fn primitive_to_gl(mode: Primitive) -> u32 {
    match mode {
        Primitive::Points => glow::POINTS,
        Primitive::Lines => glow::LINES,
        Primitive::LineStrip => glow::LINE_STRIP,
        Primitive::Triangles => glow::TRIANGLES,
        Primitive::TriangleStrip => glow::TRIANGLE_STRIP,
    }
}

/// Maps a backend-neutral [PixelFormat] to the matching GL pixel format enum.
fn pixel_format_to_gl(format: PixelFormat) -> u32 {
    match format {
        PixelFormat::R => glow::RED,
        PixelFormat::Rg => glow::RG,
        PixelFormat::Rgb => glow::RGB,
        PixelFormat::Rgba => glow::RGBA,
        PixelFormat::DepthComponent => glow::DEPTH_COMPONENT,
    }
}

/// Maps a backend-neutral [FramebufferTarget] to the matching GL framebuffer target.
// WebGL only allows using a buffer for indices if it has never been bound to another target
fn buffer_target_to_gl(target: BufferTarget) -> u32 {
    match target {
        BufferTarget::Vertex => glow::ARRAY_BUFFER,
        BufferTarget::Element(_) => glow::ELEMENT_ARRAY_BUFFER,
        BufferTarget::Uniform => glow::UNIFORM_BUFFER,
    }
}

fn framebuffer_target_to_gl(target: FramebufferTarget) -> u32 {
    match target {
        FramebufferTarget::Draw => glow::DRAW_FRAMEBUFFER,
        FramebufferTarget::Read => glow::READ_FRAMEBUFFER,
    }
}

/// Maps a backend-neutral [ClearMask] to the matching GL clear-buffer bitmask.
fn clear_mask_to_gl(mask: ClearMask) -> u32 {
    let mut bits = 0;
    if mask.color {
        bits |= glow::COLOR_BUFFER_BIT;
    }
    if mask.depth {
        bits |= glow::DEPTH_BUFFER_BIT;
    }
    bits
}

/// Whether a GL attribute data type is an integer type, which must be uploaded with the integer
/// attribute pointer (unless it is to be normalized into floating point).
fn is_integer_attribute(data_type: u32) -> bool {
    matches!(
        data_type,
        glow::UNSIGNED_BYTE
            | glow::BYTE
            | glow::UNSIGNED_SHORT
            | glow::SHORT
            | glow::UNSIGNED_INT
            | glow::INT
    )
}

fn texture_format_to_gl_type(format: TextureFormat) -> u32 {
    match format {
        TextureFormat::R8 | TextureFormat::Rg8 | TextureFormat::Rgb8 | TextureFormat::Rgba8 => {
            glow::UNSIGNED_BYTE
        }
        TextureFormat::R16F
        | TextureFormat::Rg16F
        | TextureFormat::Rgb16F
        | TextureFormat::Rgba16F => glow::HALF_FLOAT,
        _ => glow::FLOAT,
    }
}

impl GlowContext {
    pub(super) fn create_buffer(
        &self,
        target: BufferTarget,
        size_bytes: u32,
        dynamic: bool,
    ) -> glow::Buffer {
        let target = buffer_target_to_gl(target);
        unsafe {
            let buffer = self
                .context
                .create_buffer()
                .expect("Failed creating buffer");
            let usage = if dynamic {
                glow::DYNAMIC_DRAW
            } else {
                glow::STATIC_DRAW
            };
            self.context.bind_buffer(target, Some(buffer));
            self.context
                .buffer_data_size(target, size_bytes as i32, usage);
            self.context.bind_buffer(target, None);
            buffer
        }
    }

    pub(super) fn delete_buffer(&self, buffer: &glow::Buffer) {
        unsafe {
            self.context.delete_buffer(*buffer);
        }
    }

    pub(super) fn write_buffer(
        &self,
        target: BufferTarget,
        buffer: &glow::Buffer,
        offset_bytes: u32,
        data: &[u8],
    ) {
        let target = buffer_target_to_gl(target);
        unsafe {
            self.context.bind_buffer(target, Some(*buffer));
            self.context
                .buffer_sub_data_u8_slice(target, offset_bytes as i32, data);
            self.context.bind_buffer(target, None);
        }
    }

    pub(super) fn delete_texture(&self, texture: &glow::Texture) {
        unsafe {
            self.context.delete_texture(*texture);
        }
    }

    pub(super) fn create_texture_2d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
    ) -> glow::Texture {
        unsafe {
            let texture = self
                .context
                .create_texture()
                .expect("Failed creating texture");
            self.context.bind_texture(glow::TEXTURE_2D, Some(texture));
            self.context.tex_storage_2d(
                glow::TEXTURE_2D,
                mip_levels as i32,
                texture_format_to_gl_internal(format),
                width as i32,
                height as i32,
            );
            self.context.bind_texture(glow::TEXTURE_2D, None);
            texture
        }
    }

    pub(super) fn write_texture_2d(
        &self,
        texture: &glow::Texture,
        format: TextureFormat,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        mip_levels: u32,
        data: &[u8],
    ) {
        unsafe {
            self.context.bind_texture(glow::TEXTURE_2D, Some(*texture));
            self.context.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                x as i32,
                y as i32,
                width as i32,
                height as i32,
                texture_format_to_gl_format(format),
                texture_format_to_gl_type(format),
                glow::PixelUnpackData::Slice(Some(data)),
            );
            if mip_levels > 1 {
                self.context.generate_mipmap(glow::TEXTURE_2D);
            }
            self.context.bind_texture(glow::TEXTURE_2D, None);
        }
    }

    pub(super) fn create_texture_2d_array(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
    ) -> glow::Texture {
        unsafe {
            let texture = self
                .context
                .create_texture()
                .expect("Failed creating texture");
            self.context
                .bind_texture(glow::TEXTURE_2D_ARRAY, Some(texture));
            self.context.tex_storage_3d(
                glow::TEXTURE_2D_ARRAY,
                mip_levels as i32,
                texture_format_to_gl_internal(format),
                width as i32,
                height as i32,
                depth as i32,
            );
            self.context.bind_texture(glow::TEXTURE_2D_ARRAY, None);
            texture
        }
    }

    pub(super) fn write_texture_2d_array(
        &self,
        texture: &glow::Texture,
        format: TextureFormat,
        layer: u32,
        width: u32,
        height: u32,
        mip_levels: u32,
        data: &[u8],
    ) {
        unsafe {
            self.context
                .bind_texture(glow::TEXTURE_2D_ARRAY, Some(*texture));
            self.context.tex_sub_image_3d(
                glow::TEXTURE_2D_ARRAY,
                0,
                0,
                0,
                layer as i32,
                width as i32,
                height as i32,
                1,
                texture_format_to_gl_format(format),
                texture_format_to_gl_type(format),
                glow::PixelUnpackData::Slice(Some(data)),
            );
            if mip_levels > 1 {
                self.context.generate_mipmap(glow::TEXTURE_2D_ARRAY);
            }
            self.context.bind_texture(glow::TEXTURE_2D_ARRAY, None);
        }
    }

    pub(super) fn create_texture_3d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
    ) -> glow::Texture {
        unsafe {
            let texture = self
                .context
                .create_texture()
                .expect("Failed creating texture");
            self.context.bind_texture(glow::TEXTURE_3D, Some(texture));
            self.context.tex_storage_3d(
                glow::TEXTURE_3D,
                mip_levels as i32,
                texture_format_to_gl_internal(format),
                width as i32,
                height as i32,
                depth as i32,
            );
            self.context.bind_texture(glow::TEXTURE_3D, None);
            texture
        }
    }

    pub(super) fn write_texture_3d(
        &self,
        texture: &glow::Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
        data: &[u8],
    ) {
        unsafe {
            self.context.bind_texture(glow::TEXTURE_3D, Some(*texture));
            self.context.tex_sub_image_3d(
                glow::TEXTURE_3D,
                0,
                0,
                0,
                0,
                width as i32,
                height as i32,
                depth as i32,
                texture_format_to_gl_format(format),
                texture_format_to_gl_type(format),
                glow::PixelUnpackData::Slice(Some(data)),
            );
            if mip_levels > 1 {
                self.context.generate_mipmap(glow::TEXTURE_3D);
            }
            self.context.bind_texture(glow::TEXTURE_3D, None);
        }
    }

    pub(super) fn create_texture_cube_map(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
    ) -> glow::Texture {
        unsafe {
            let texture = self
                .context
                .create_texture()
                .expect("Failed creating texture");
            self.context
                .bind_texture(glow::TEXTURE_CUBE_MAP, Some(texture));
            self.context.tex_storage_2d(
                glow::TEXTURE_CUBE_MAP,
                mip_levels as i32,
                texture_format_to_gl_internal(format),
                width as i32,
                height as i32,
            );
            self.context.bind_texture(glow::TEXTURE_CUBE_MAP, None);
            texture
        }
    }

    pub(super) fn write_texture_cube_map(
        &self,
        texture: &glow::Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
        sides: [&[u8]; 6],
    ) {
        unsafe {
            self.context
                .bind_texture(glow::TEXTURE_CUBE_MAP, Some(*texture));
            for (side, data) in sides.iter().enumerate() {
                self.context.tex_sub_image_2d(
                    glow::TEXTURE_CUBE_MAP_POSITIVE_X + side as u32,
                    0,
                    0,
                    0,
                    width as i32,
                    height as i32,
                    texture_format_to_gl_format(format),
                    texture_format_to_gl_type(format),
                    glow::PixelUnpackData::Slice(Some(data)),
                );
            }
            if mip_levels > 1 {
                self.context.generate_mipmap(glow::TEXTURE_CUBE_MAP);
            }
            self.context.bind_texture(glow::TEXTURE_CUBE_MAP, None);
        }
    }

    pub(super) fn create_depth_texture_2d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> glow::Texture {
        unsafe {
            let texture = self
                .context
                .create_texture()
                .expect("Failed creating texture");
            self.set_parameters(
                TextureTarget::Texture2D,
                &texture,
                Interpolation::Nearest,
                Interpolation::Nearest,
                None,
                wrap_s,
                wrap_t,
                None,
            );
            self.context.tex_storage_2d(
                glow::TEXTURE_2D,
                1,
                texture_format_to_gl_internal(format),
                width as i32,
                height as i32,
            );
            self.context.bind_texture(glow::TEXTURE_2D, None);
            texture
        }
    }

    pub(super) fn create_depth_texture_2d_array(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> glow::Texture {
        unsafe {
            let texture = self
                .context
                .create_texture()
                .expect("Failed creating texture");
            self.set_parameters(
                TextureTarget::Texture2DArray,
                &texture,
                Interpolation::Nearest,
                Interpolation::Nearest,
                None,
                wrap_s,
                wrap_t,
                None,
            );
            self.context.tex_storage_3d(
                glow::TEXTURE_2D_ARRAY,
                1,
                texture_format_to_gl_internal(format),
                width as i32,
                height as i32,
                depth as i32,
            );
            self.context.bind_texture(glow::TEXTURE_2D_ARRAY, None);
            texture
        }
    }

    pub(super) fn create_depth_texture_cube_map(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        wrap_r: Wrapping,
    ) -> glow::Texture {
        unsafe {
            let texture = self
                .context
                .create_texture()
                .expect("Failed creating texture");
            self.set_parameters(
                TextureTarget::TextureCubeMap,
                &texture,
                Interpolation::Nearest,
                Interpolation::Nearest,
                None,
                wrap_s,
                wrap_t,
                Some(wrap_r),
            );
            self.context.tex_storage_2d(
                glow::TEXTURE_CUBE_MAP,
                1,
                texture_format_to_gl_internal(format),
                width as i32,
                height as i32,
            );
            self.context.bind_texture(glow::TEXTURE_CUBE_MAP, None);
            texture
        }
    }

    pub(super) fn create_renderbuffer_multisample(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        samples: u32,
    ) -> glow::Renderbuffer {
        unsafe {
            let renderbuffer = self
                .context
                .create_renderbuffer()
                .expect("Failed creating render buffer");
            self.context
                .bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
            self.context.renderbuffer_storage_multisample(
                glow::RENDERBUFFER,
                samples as i32,
                texture_format_to_gl_internal(format),
                width as i32,
                height as i32,
            );
            self.context.bind_renderbuffer(glow::RENDERBUFFER, None);
            renderbuffer
        }
    }

    pub(super) fn use_texture(
        &self,
        location: &glow::UniformLocation,
        unit: u32,
        target: TextureTarget,
        texture: &glow::Texture,
    ) {
        unsafe {
            let target = texture_target_to_gl(target);
            self.context.uniform_1_i32(Some(location), unit as i32);
            self.context.active_texture(glow::TEXTURE0 + unit);
            self.context.bind_texture(target, Some(*texture));
        }
    }

    pub(super) fn set_parameters(
        &self,
        target: TextureTarget,
        texture: &glow::Texture,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        wrap_r: Option<Wrapping>,
    ) {
        let target = texture_target_to_gl(target);
        unsafe {
            self.context.bind_texture(target, Some(*texture));
            match mipmap {
                None => self.context.tex_parameter_i32(
                    target,
                    glow::TEXTURE_MIN_FILTER,
                    interpolation_from(min_filter),
                ),
                Some(Mipmap {
                    filter: Interpolation::Nearest,
                    ..
                }) => {
                    if min_filter == Interpolation::Nearest {
                        self.context.tex_parameter_i32(
                            target,
                            glow::TEXTURE_MIN_FILTER,
                            glow::NEAREST_MIPMAP_NEAREST as i32,
                        );
                    } else {
                        self.context.tex_parameter_i32(
                            target,
                            glow::TEXTURE_MIN_FILTER,
                            glow::LINEAR_MIPMAP_NEAREST as i32,
                        )
                    }
                }
                Some(Mipmap {
                    filter: Interpolation::Linear,
                    ..
                }) => {
                    if min_filter == Interpolation::Nearest {
                        self.context.tex_parameter_i32(
                            target,
                            glow::TEXTURE_MIN_FILTER,
                            glow::NEAREST_MIPMAP_LINEAR as i32,
                        );
                    } else {
                        self.context.tex_parameter_i32(
                            target,
                            glow::TEXTURE_MIN_FILTER,
                            glow::LINEAR_MIPMAP_LINEAR as i32,
                        )
                    }
                }
                _ => panic!("Can only sample textures using 'NEAREST' or 'LINEAR' interpolation"),
            }
            if let Some(Mipmap { max_ratio, .. }) = mipmap {
                let extensions = self.context.supported_extensions();
                // Desktop
                if extensions.contains("GL_ARB_texture_filter_anisotropic") ||
                    extensions.contains("GL_EXT_texture_filter_anisotropic") ||
                    // Web
                    extensions.contains("EXT_texture_filter_anisotropic")
                {
                    let max_ratio = max_ratio.min(
                        self.context
                            .get_parameter_i32(glow::MAX_TEXTURE_MAX_ANISOTROPY_EXT)
                            as u32,
                    );
                    self.context.tex_parameter_i32(
                        target,
                        glow::TEXTURE_MAX_ANISOTROPY_EXT,
                        max_ratio as i32,
                    );
                }
            }
            self.context.tex_parameter_i32(
                target,
                glow::TEXTURE_MAG_FILTER,
                interpolation_from(mag_filter),
            );
            self.context
                .tex_parameter_i32(target, glow::TEXTURE_WRAP_S, wrapping_from(wrap_s));
            self.context
                .tex_parameter_i32(target, glow::TEXTURE_WRAP_T, wrapping_from(wrap_t));
            if let Some(r) = wrap_r {
                self.context
                    .tex_parameter_i32(target, glow::TEXTURE_WRAP_R, wrapping_from(r));
            }
        }
    }

    pub(super) fn generate_mipmap(&self, target: TextureTarget, texture: &glow::Texture) {
        unsafe {
            let target = texture_target_to_gl(target);
            self.context.bind_texture(target, Some(*texture));
            self.context.generate_mipmap(target);
        }
    }

    pub(super) fn delete_renderbuffer(&self, renderbuffer: &glow::Renderbuffer) {
        unsafe {
            self.context.delete_renderbuffer(*renderbuffer);
        }
    }

    pub(super) fn create_framebuffer(&self) -> Result<glow::Framebuffer, String> {
        unsafe { self.context.create_framebuffer() }
    }

    pub(super) fn delete_framebuffer(&self, framebuffer: &glow::Framebuffer) {
        unsafe {
            self.context.delete_framebuffer(*framebuffer);
        }
    }

    pub(super) fn use_framebuffer(
        &self,
        target: FramebufferTarget,
        framebuffer: Option<&glow::Framebuffer>,
        color_attachments: &[FramebufferAttachment<'_>],
        depth_attachment: Option<FramebufferAttachment<'_>>,
    ) {
        unsafe {
            let target = framebuffer_target_to_gl(target);
            self.context.bind_framebuffer(target, framebuffer.copied());
            for (channel, attachment) in color_attachments.iter().enumerate() {
                self.attach_image(target, glow::COLOR_ATTACHMENT0 + channel as u32, attachment);
            }
            if !color_attachments.is_empty() {
                let buffers: Vec<u32> = (0..color_attachments.len() as u32)
                    .map(|i| glow::COLOR_ATTACHMENT0 + i)
                    .collect();
                self.context.draw_buffers(&buffers);
            }
            if let Some(attachment) = &depth_attachment {
                self.attach_image(target, glow::DEPTH_ATTACHMENT, attachment);
            }
        }
    }

    pub(super) fn read_pixels(
        &self,
        area: ScissorBox,
        format: PixelFormat,
        data_type: ComponentType,
    ) -> GlowPixelRead {
        unsafe {
            let size_bytes =
                area.width * area.height * format.channels() * data_type.size_in_bytes();
            let buffer = self
                .context
                .create_buffer()
                .expect("Failed creating buffer");
            self.context
                .bind_buffer(glow::PIXEL_PACK_BUFFER, Some(buffer));
            self.context.buffer_data_size(
                glow::PIXEL_PACK_BUFFER,
                size_bytes as i32,
                glow::STREAM_READ,
            );
            self.context.read_pixels(
                area.x,
                area.y,
                area.width as i32,
                area.height as i32,
                pixel_format_to_gl(format),
                component_type_to_gl(data_type),
                glow::PixelPackData::BufferOffset(0),
            );
            self.context.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
            let fence = self
                .context
                .fence_sync(glow::SYNC_GPU_COMMANDS_COMPLETE, 0)
                .expect("Failed creating fence");
            GlowPixelRead {
                buffer,
                fence,
                size_bytes,
            }
        }
    }

    pub(super) fn get_pixels(&self, read: &GlowPixelRead) -> Option<Vec<u8>> {
        let status = unsafe {
            self.context
                .client_wait_sync(read.fence, glow::SYNC_FLUSH_COMMANDS_BIT, 0)
        };
        matches!(status, glow::ALREADY_SIGNALED | glow::CONDITION_SATISFIED)
            .then(|| self.wait_for_pixels(read))
    }

    pub(super) fn wait_for_pixels(&self, read: &GlowPixelRead) -> Vec<u8> {
        if read.size_bytes == 0 {
            return Vec::new();
        }
        unsafe {
            self.context
                .bind_buffer(glow::PIXEL_PACK_BUFFER, Some(read.buffer));
            #[cfg(target_arch = "wasm32")]
            let bytes = {
                let mut bytes = vec![0u8; read.size_bytes as usize];
                self.context
                    .get_buffer_sub_data(glow::PIXEL_PACK_BUFFER, 0, &mut bytes);
                bytes
            };
            #[cfg(not(target_arch = "wasm32"))]
            let bytes = {
                let data = self.context.map_buffer_range(
                    glow::PIXEL_PACK_BUFFER,
                    0,
                    read.size_bytes as i32,
                    glow::MAP_READ_BIT,
                );
                if data.is_null() {
                    panic!("Failed reading from the GPU");
                }
                let bytes = std::slice::from_raw_parts(data, read.size_bytes as usize).to_vec();
                self.context.unmap_buffer(glow::PIXEL_PACK_BUFFER);
                bytes
            };
            self.context.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
            bytes
        }
    }

    pub(super) fn delete_pixel_read(&self, read: &GlowPixelRead) {
        unsafe {
            self.context.delete_buffer(read.buffer);
            self.context.delete_sync(read.fence);
        }
    }

    pub(super) fn blit_framebuffer(
        &self,
        width: u32,
        height: u32,
        target_width: u32,
        target_height: u32,
        mask: ClearMask,
    ) {
        unsafe {
            self.context.blit_framebuffer(
                0,
                0,
                width as i32,
                height as i32,
                0,
                0,
                target_width as i32,
                target_height as i32,
                clear_mask_to_gl(mask),
                glow::NEAREST,
            );
        }
    }

    pub(super) fn create_program(
        &self,
        vertex_shader_source: &str,
        fragment_shader_source: &str,
    ) -> Result<CompiledProgram, CoreError> {
        unsafe {
            let vert_shader = self
                .context
                .create_shader(glow::VERTEX_SHADER)
                .expect("Failed creating vertex shader");
            let frag_shader = self
                .context
                .create_shader(glow::FRAGMENT_SHADER)
                .expect("Failed creating fragment shader");

            let header: &str = if self.context.version().is_embedded {
                "#version 300 es
                    #ifdef GL_FRAGMENT_PRECISION_HIGH
                        precision highp float;
                        precision highp int;
                        precision highp sampler2DArray;
                        precision highp sampler3D;
                    #else
                        precision mediump float;
                        precision mediump int;
                        precision mediump sampler2DArray;
                        precision mediump sampler3D;
                    #endif\n"
            } else {
                "#version 330 core\n"
            };
            let vertex_shader_source = format!("{}{}", header, vertex_shader_source);
            let fragment_shader_source = format!("{}{}", header, fragment_shader_source);

            self.context
                .shader_source(vert_shader, &vertex_shader_source);
            self.context
                .shader_source(frag_shader, &fragment_shader_source);
            self.context.compile_shader(vert_shader);
            self.context.compile_shader(frag_shader);

            let id = self
                .context
                .create_program()
                .expect("Failed creating program");
            self.context.attach_shader(id, vert_shader);
            self.context.attach_shader(id, frag_shader);
            self.context.link_program(id);

            if !self.context.get_program_link_status(id) {
                let log = self.context.get_shader_info_log(vert_shader);
                if !log.is_empty() {
                    return Err(shader_compilation_error(
                        "vertex",
                        log,
                        &vertex_shader_source,
                    ));
                }
                let log = self.context.get_shader_info_log(frag_shader);
                if !log.is_empty() {
                    return Err(shader_compilation_error(
                        "fragment",
                        log,
                        &fragment_shader_source,
                    ));
                }
                let log = self.context.get_program_info_log(id);
                if !log.is_empty() {
                    return Err(CoreError::ShaderLink(log));
                }
                return Err(CoreError::ShaderCompilerError);
            }

            self.context.detach_shader(id, vert_shader);
            self.context.detach_shader(id, frag_shader);
            self.context.delete_shader(vert_shader);
            self.context.delete_shader(frag_shader);

            let num_attribs = self.context.get_active_attributes(id);
            let mut attributes = HashMap::new();
            for i in 0..num_attribs {
                if let Some(name) = self
                    .context
                    .get_active_attribute(id, i)
                    .map(|a| a.name)
                    .filter(|name| !name.starts_with("gl_"))
                {
                    if let Some(location) = self.context.get_attrib_location(id, &name) {
                        attributes.insert(name, location);
                    }
                }
            }

            let num_uniforms = self.context.get_active_uniforms(id);
            let mut uniforms = HashMap::new();
            for i in 0..num_uniforms {
                if let Some(name) = self
                    .context
                    .get_active_uniform(id, i)
                    .map(|u| u.name)
                    .filter(|name| !name.starts_with("gl_"))
                {
                    if let Some(location) = self.context.get_uniform_location(id, &name) {
                        let name = name.split('[').next().unwrap().to_string();
                        uniforms.insert(name, UniformLocation::Glow(location));
                    }
                }
            }

            Ok(CompiledProgram {
                program: Program::Glow(id),
                attributes,
                uniforms,
            })
        }
    }

    pub(super) fn delete_program(&self, program: &glow::Program) {
        unsafe {
            self.context.delete_program(*program);
        }
    }

    pub(super) fn use_program(&self, program: Option<&glow::Program>) {
        unsafe {
            self.context.use_program(program.copied());
            if program.is_some() {
                // Re-bind our internal VAO before setting up vertex attributes or drawing. We use a
                // single VAO for the lifetime of the context, but another library sharing this GL
                // context (for example egui via egui_glow) may have bound a different vertex array,
                // so it must be made current again here.
                self.context.bind_vertex_array(Some(self.vao));
            }
        }
    }

    pub(super) fn use_uniform_block(
        &self,
        program: &glow::Program,
        name: &str,
        binding: u32,
        buffer: &glow::Buffer,
    ) {
        unsafe {
            let index = self
                .context
                .get_uniform_block_index(*program, name)
                .unwrap_or_else(|| {
                    panic!(
                    "the uniform block {name} is sent to the shader but not defined or never used"
                )
                });
            self.context.uniform_block_binding(*program, index, binding);
            self.context
                .bind_buffer_base(glow::UNIFORM_BUFFER, binding, Some(*buffer));
            // Only the indexed binding point set above is used by the shader; reset the generic
            // UNIFORM_BUFFER binding point that `bind_buffer_base` also touches.
            self.context.bind_buffer(glow::UNIFORM_BUFFER, None);
        }
    }

    pub(super) fn use_vertex_buffer(
        &self,
        location: u32,
        buffer: &glow::Buffer,
        data_type: ComponentType,
        size: u32,
        normalized: bool,
    ) {
        unsafe {
            self.use_attribute_buffer(
                location,
                buffer,
                component_type_to_gl(data_type),
                size,
                normalized,
                0,
            );
        }
    }

    pub(super) fn use_instance_buffer(
        &self,
        location: u32,
        buffer: &glow::Buffer,
        data_type: ComponentType,
        size: u32,
        normalized: bool,
    ) {
        unsafe {
            self.use_attribute_buffer(
                location,
                buffer,
                component_type_to_gl(data_type),
                size,
                normalized,
                1,
            );
        }
    }

    pub(super) fn clear_vertex_attributes(&self, locations: &[u32]) {
        unsafe {
            for &location in locations {
                self.context.disable_vertex_attrib_array(location);
            }
        }
    }

    pub(super) unsafe fn draw(&self, draw_call: DrawCall<'_>) {
        self.set_viewport(draw_call.viewport);
        self.set_render_states(draw_call.render_states);
        let mode = primitive_to_gl(draw_call.primitive);
        let first = draw_call.first as i32;
        let count = draw_call.count as i32;
        let instance_count = draw_call.instance_count.map(|count| count as i32);
        if let Some((buffer, data_type)) = draw_call.indices {
            self.use_index_buffer(Some(buffer));
            let offset_bytes = first * data_type.size_in_bytes() as i32;
            let data_type = component_type_to_gl(data_type);
            if let Some(instance_count) = instance_count {
                self.context.draw_elements_instanced(
                    mode,
                    count,
                    data_type,
                    offset_bytes,
                    instance_count,
                );
            } else {
                self.context
                    .draw_elements(mode, count, data_type, offset_bytes);
            }
            self.use_index_buffer(None);
        } else if let Some(instance_count) = instance_count {
            self.context
                .draw_arrays_instanced(mode, first, count, instance_count);
        } else {
            self.context.draw_arrays(mode, first, count);
        }
    }

    pub(crate) fn use_index_buffer(&self, buffer: Option<&Buffer>) {
        unsafe {
            self.context.bind_buffer(
                glow::ELEMENT_ARRAY_BUFFER,
                buffer.map(|buffer| *buffer.glow()),
            );
        }
    }

    pub(super) fn use_uniform(&self, location: &glow::UniformLocation, data: UniformData<'_>) {
        unsafe {
            let location = Some(location);
            match data {
                UniformData::UInt(v) => self.context.uniform_1_u32_slice(location, v),
                UniformData::UVec2(v) => self.context.uniform_2_u32_slice(location, v),
                UniformData::UVec3(v) => self.context.uniform_3_u32_slice(location, v),
                UniformData::UVec4(v) => self.context.uniform_4_u32_slice(location, v),
                UniformData::Int(v) => self.context.uniform_1_i32_slice(location, v),
                UniformData::IVec2(v) => self.context.uniform_2_i32_slice(location, v),
                UniformData::IVec3(v) => self.context.uniform_3_i32_slice(location, v),
                UniformData::IVec4(v) => self.context.uniform_4_i32_slice(location, v),
                UniformData::Float(v) => self.context.uniform_1_f32_slice(location, v),
                UniformData::Vec2(v) => self.context.uniform_2_f32_slice(location, v),
                UniformData::Vec3(v) => self.context.uniform_3_f32_slice(location, v),
                UniformData::Vec4(v) => self.context.uniform_4_f32_slice(location, v),
                UniformData::Mat2(v) => self.context.uniform_matrix_2_f32_slice(location, false, v),
                UniformData::Mat3(v) => self.context.uniform_matrix_3_f32_slice(location, false, v),
                UniformData::Mat4(v) => self.context.uniform_matrix_4_f32_slice(location, false, v),
            }
        }
    }

    pub(super) fn set_scissor(&self, scissor_box: ScissorBox) {
        unsafe {
            if scissor_box.width > 0 && scissor_box.height > 0 {
                self.context.enable(glow::SCISSOR_TEST);
                self.context.scissor(
                    scissor_box.x,
                    scissor_box.y,
                    scissor_box.width as i32,
                    scissor_box.height as i32,
                );
            } else {
                self.context.disable(glow::SCISSOR_TEST);
            }
        }
    }

    pub(crate) fn set_viewport(&self, viewport: Viewport) {
        unsafe {
            self.context.viewport(
                viewport.x,
                viewport.y,
                viewport.width as i32,
                viewport.height as i32,
            );
        }
    }

    fn set_write_mask(&self, write_mask: WriteMask) {
        unsafe {
            self.context.color_mask(
                write_mask.red,
                write_mask.green,
                write_mask.blue,
                write_mask.alpha,
            );
            self.context.depth_mask(write_mask.depth);
        }
    }

    pub(crate) fn set_render_states(&self, render_states: RenderStates) {
        self.set_cull(render_states.cull);
        self.set_write_mask(render_states.write_mask);
        if !render_states.write_mask.depth && render_states.depth_test == DepthTest::Always {
            unsafe { self.context.disable(glow::DEPTH_TEST) }
        } else {
            self.set_depth_test(render_states.depth_test);
        }
        self.set_blend(render_states.blend);
    }

    pub(super) fn clear(&self, clear_state: ClearState) {
        unsafe {
            let ClearState {
                red,
                green,
                blue,
                alpha,
                depth,
            } = clear_state;
            self.set_write_mask(WriteMask {
                red: red.is_some(),
                green: green.is_some(),
                blue: blue.is_some(),
                alpha: alpha.is_some(),
                depth: depth.is_some(),
            });
            let clear_color = red.is_some() || green.is_some() || blue.is_some() || alpha.is_some();
            if clear_color {
                self.context.clear_color(
                    red.unwrap_or(0.0),
                    green.unwrap_or(0.0),
                    blue.unwrap_or(0.0),
                    alpha.unwrap_or(1.0),
                );
            }
            if let Some(depth) = depth {
                self.context.clear_depth_f32(depth);
            }
            self.context.clear(clear_mask_to_gl(ClearMask {
                color: clear_color,
                depth: depth.is_some(),
            }));
        }
    }

    pub(super) fn max_samples(&self) -> u32 {
        unsafe { self.context.get_parameter_i32(glow::MAX_SAMPLES) as u32 }
    }

    pub(super) fn error_check(&self) -> Result<(), CoreError> {
        self.framebuffer_check()?;
        unsafe {
            let e = self.context.get_error();
            if e != glow::NO_ERROR {
                Err(CoreError::ContextError(
                    match e {
                        glow::INVALID_ENUM => "Invalid enum",
                        glow::INVALID_VALUE => "Invalid value",
                        glow::INVALID_OPERATION => "Invalid operation",
                        glow::INVALID_FRAMEBUFFER_OPERATION => "Invalid framebuffer operation",
                        glow::OUT_OF_MEMORY => "Out of memory",
                        glow::STACK_OVERFLOW => "Stack overflow",
                        glow::STACK_UNDERFLOW => "Stack underflow",
                        _ => "Unknown",
                    }
                    .to_string(),
                ))?;
            }
        }
        Ok(())
    }
}

impl std::fmt::Debug for GlowContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlowContext")
            .field("context", &self.context)
            .field("vao", &self.vao)
            .finish()
    }
}

impl GlowContext {
    /// Creates a new backend from a [glow] context.
    pub fn new(context: Arc<glow::Context>) -> Result<Self, String> {
        let vao = unsafe {
            if !context.version().is_embedded {
                // Enable seamless cube map textures - not available on OpenGL ES and WebGL
                context.enable(glow::TEXTURE_CUBE_MAP_SEAMLESS);
            }
            context.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            context.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            // Create one Vertex Array Object which is then bound once and reused all the time; the
            // VAO is an internal implementation detail and never exposed outside this context.
            let vao = context.create_vertex_array()?;
            context.bind_vertex_array(Some(vao));
            vao
        };
        Ok(Self { vao, context })
    }

    /// Attaches a single color/depth image to the frame buffer currently bound to `target`.
    unsafe fn attach_image(&self, target: u32, attachment: u32, image: &FramebufferAttachment<'_>) {
        match *image {
            FramebufferAttachment::Texture {
                texture_target,
                texture,
                level,
            } => {
                self.context.framebuffer_texture_2d(
                    target,
                    attachment,
                    texture_target_to_gl(texture_target),
                    Some(*texture.glow()),
                    level as i32,
                );
            }
            FramebufferAttachment::TextureLayer {
                texture,
                level,
                layer,
            } => {
                self.context.framebuffer_texture_layer(
                    target,
                    attachment,
                    Some(*texture.glow()),
                    level as i32,
                    layer as i32,
                );
            }
            FramebufferAttachment::Renderbuffer { renderbuffer } => {
                self.context.framebuffer_renderbuffer(
                    target,
                    attachment,
                    glow::RENDERBUFFER,
                    Some(*renderbuffer.glow()),
                );
            }
        }
    }

    /// Binds `buffer` as the array buffer and points the vertex attribute at `location` into it,
    /// choosing the integer or floating-point attribute pointer based on `data_type`/`normalized`.
    /// A `divisor` of 0 makes it per-vertex, 1 per-instance.
    unsafe fn use_attribute_buffer(
        &self,
        location: u32,
        buffer: &glow::Buffer,
        data_type: u32,
        size: u32,
        normalized: bool,
        divisor: u32,
    ) {
        self.context.bind_buffer(glow::ARRAY_BUFFER, Some(*buffer));
        self.context.enable_vertex_attrib_array(location);
        if !normalized && is_integer_attribute(data_type) {
            self.context
                .vertex_attrib_pointer_i32(location, size as i32, data_type, 0, 0);
        } else {
            self.context.vertex_attrib_pointer_f32(
                location,
                size as i32,
                data_type,
                normalized,
                0,
                0,
            );
        }
        self.context.vertex_attrib_divisor(location, divisor);
        self.context.bind_buffer(glow::ARRAY_BUFFER, None);
    }

    ///
    /// Set the face culling for this context (see [Cull]).
    ///
    fn set_cull(&self, cull: Cull) {
        unsafe {
            match cull {
                Cull::None => {
                    self.context.disable(glow::CULL_FACE);
                }
                Cull::Back => {
                    self.context.enable(glow::CULL_FACE);
                    self.context.cull_face(glow::BACK);
                }
                Cull::Front => {
                    self.context.enable(glow::CULL_FACE);
                    self.context.cull_face(glow::FRONT);
                }
                Cull::FrontAndBack => {
                    self.context.enable(glow::CULL_FACE);
                    self.context.cull_face(glow::FRONT_AND_BACK);
                }
            }
        }
    }

    ///
    /// Set the depth test for this context (see [DepthTest]).
    ///
    fn set_depth_test(&self, depth_test: DepthTest) {
        unsafe {
            self.context.enable(glow::DEPTH_TEST);
            match depth_test {
                DepthTest::Never => {
                    self.context.depth_func(glow::NEVER);
                }
                DepthTest::Less => {
                    self.context.depth_func(glow::LESS);
                }
                DepthTest::Equal => {
                    self.context.depth_func(glow::EQUAL);
                }
                DepthTest::LessOrEqual => {
                    self.context.depth_func(glow::LEQUAL);
                }
                DepthTest::Greater => {
                    self.context.depth_func(glow::GREATER);
                }
                DepthTest::NotEqual => {
                    self.context.depth_func(glow::NOTEQUAL);
                }
                DepthTest::GreaterOrEqual => {
                    self.context.depth_func(glow::GEQUAL);
                }
                DepthTest::Always => {
                    self.context.depth_func(glow::ALWAYS);
                }
            }
        }
    }

    ///
    /// Set the blend state for this context (see [Blend]).
    ///
    fn set_blend(&self, blend: Blend) {
        unsafe {
            if let Blend::Enabled {
                source_rgb_multiplier,
                source_alpha_multiplier,
                destination_rgb_multiplier,
                destination_alpha_multiplier,
                rgb_equation,
                alpha_equation,
            } = blend
            {
                self.context.enable(glow::BLEND);
                self.context.blend_func_separate(
                    Self::blend_const_from_multiplier(source_rgb_multiplier),
                    Self::blend_const_from_multiplier(destination_rgb_multiplier),
                    Self::blend_const_from_multiplier(source_alpha_multiplier),
                    Self::blend_const_from_multiplier(destination_alpha_multiplier),
                );
                self.context.blend_equation_separate(
                    Self::blend_const_from_equation(rgb_equation),
                    Self::blend_const_from_equation(alpha_equation),
                );
            } else {
                self.context.disable(glow::BLEND);
            }
        }
    }

    fn blend_const_from_multiplier(multiplier: BlendMultiplierType) -> u32 {
        match multiplier {
            BlendMultiplierType::Zero => glow::ZERO,
            BlendMultiplierType::One => glow::ONE,
            BlendMultiplierType::SrcColor => glow::SRC_COLOR,
            BlendMultiplierType::OneMinusSrcColor => glow::ONE_MINUS_SRC_COLOR,
            BlendMultiplierType::DstColor => glow::DST_COLOR,
            BlendMultiplierType::OneMinusDstColor => glow::ONE_MINUS_DST_COLOR,
            BlendMultiplierType::SrcAlpha => glow::SRC_ALPHA,
            BlendMultiplierType::OneMinusSrcAlpha => glow::ONE_MINUS_SRC_ALPHA,
            BlendMultiplierType::DstAlpha => glow::DST_ALPHA,
            BlendMultiplierType::OneMinusDstAlpha => glow::ONE_MINUS_DST_ALPHA,
            BlendMultiplierType::SrcAlphaSaturate => glow::SRC_ALPHA_SATURATE,
        }
    }
    fn blend_const_from_equation(equation: BlendEquationType) -> u32 {
        match equation {
            BlendEquationType::Add => glow::FUNC_ADD,
            BlendEquationType::Subtract => glow::FUNC_SUBTRACT,
            BlendEquationType::ReverseSubtract => glow::FUNC_REVERSE_SUBTRACT,
            BlendEquationType::Min => glow::MIN,
            BlendEquationType::Max => glow::MAX,
        }
    }

    fn framebuffer_check(&self) -> Result<(), CoreError> {
        unsafe {
            match self.context.check_framebuffer_status(glow::FRAMEBUFFER) {
                glow::FRAMEBUFFER_COMPLETE => Ok(()),
                glow::FRAMEBUFFER_INCOMPLETE_ATTACHMENT => Err(CoreError::ContextError(
                    "FRAMEBUFFER_INCOMPLETE_ATTACHMENT".to_string(),
                )),
                glow::FRAMEBUFFER_INCOMPLETE_DRAW_BUFFER => Err(CoreError::ContextError(
                    "FRAMEBUFFER_INCOMPLETE_DRAW_BUFFER".to_string(),
                )),
                glow::FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT => Err(CoreError::ContextError(
                    "FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT".to_string(),
                )),
                glow::FRAMEBUFFER_UNSUPPORTED => Err(CoreError::ContextError(
                    "FRAMEBUFFER_UNSUPPORTED".to_string(),
                )),
                glow::FRAMEBUFFER_UNDEFINED => {
                    Err(CoreError::ContextError("FRAMEBUFFER_UNDEFINED".to_string()))
                }
                glow::FRAMEBUFFER_INCOMPLETE_READ_BUFFER => Err(CoreError::ContextError(
                    "FRAMEBUFFER_INCOMPLETE_READ_BUFFER".to_string(),
                )),
                glow::FRAMEBUFFER_INCOMPLETE_MULTISAMPLE => Err(CoreError::ContextError(
                    "FRAMEBUFFER_INCOMPLETE_MULTISAMPLE".to_string(),
                )),
                glow::FRAMEBUFFER_INCOMPLETE_LAYER_TARGETS => Err(CoreError::ContextError(
                    "FRAMEBUFFER_INCOMPLETE_LAYER_TARGETS".to_string(),
                )),
                _ => Err(CoreError::ContextError(
                    "Unknown framebuffer error".to_string(),
                )),
            }?;
        }
        Ok(())
    }
}

impl std::ops::Deref for GlowContext {
    type Target = Arc<glow::Context>;
    fn deref(&self) -> &Self::Target {
        &self.context
    }
}

fn wrapping_from(wrapping: Wrapping) -> i32 {
    (match wrapping {
        Wrapping::Repeat => glow::REPEAT,
        Wrapping::MirroredRepeat => glow::MIRRORED_REPEAT,
        Wrapping::ClampToEdge => glow::CLAMP_TO_EDGE,
    }) as i32
}

fn interpolation_from(interpolation: Interpolation) -> i32 {
    (match interpolation {
        Interpolation::Nearest => glow::NEAREST,
        Interpolation::Linear => glow::LINEAR,
        _ => panic!("Can only sample textures using 'NEAREST' or 'LINEAR' interpolation"),
    }) as i32
}
