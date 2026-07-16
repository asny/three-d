use super::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::RwLock;

#[doc(hidden)]
pub use glow::HasContext;

#[derive(Clone)]
pub struct GlowContext {
    context: Arc<glow::Context>,
    vao: glow::VertexArray,
    /// A cache of programs to avoid recompiling a [Program] every frame.
    programs: Arc<RwLock<HashMap<Vec<u8>, Program<GlowContext>>>>,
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
        TextureFormat::R8 => crate::context::R8,
        TextureFormat::Rg8 => crate::context::RG8,
        TextureFormat::Rgb8 => crate::context::RGB8,
        TextureFormat::Rgba8 => crate::context::RGBA8,
        TextureFormat::R16F => crate::context::R16F,
        TextureFormat::Rg16F => crate::context::RG16F,
        TextureFormat::Rgb16F => crate::context::RGB16F,
        TextureFormat::Rgba16F => crate::context::RGBA16F,
        TextureFormat::R32F => crate::context::R32F,
        TextureFormat::Rg32F => crate::context::RG32F,
        TextureFormat::Rgb32F => crate::context::RGB32F,
        TextureFormat::Rgba32F => crate::context::RGBA32F,
        TextureFormat::Depth16 => crate::context::DEPTH_COMPONENT16,
        TextureFormat::Depth24 => crate::context::DEPTH_COMPONENT24,
        TextureFormat::Depth32F => crate::context::DEPTH_COMPONENT32F,
    }
}

fn texture_format_to_gl_format(format: TextureFormat) -> u32 {
    if format.is_depth() {
        return crate::context::DEPTH_COMPONENT;
    }
    match format.channels() {
        1 => crate::context::RED,
        2 => crate::context::RG,
        3 => crate::context::RGB,
        4 => crate::context::RGBA,
        _ => unreachable!(),
    }
}

/// Whether a GL attribute data type is an integer type, which must be uploaded with the integer
/// attribute pointer (unless it is to be normalized into floating point).
fn is_integer_attribute(data_type: u32) -> bool {
    matches!(
        data_type,
        crate::context::UNSIGNED_BYTE
            | crate::context::BYTE
            | crate::context::UNSIGNED_SHORT
            | crate::context::SHORT
            | crate::context::UNSIGNED_INT
            | crate::context::INT
    )
}

fn texture_format_to_gl_type(format: TextureFormat) -> u32 {
    match format {
        TextureFormat::R8 | TextureFormat::Rg8 | TextureFormat::Rgb8 | TextureFormat::Rgba8 => {
            crate::context::UNSIGNED_BYTE
        }
        TextureFormat::R16F
        | TextureFormat::Rg16F
        | TextureFormat::Rgb16F
        | TextureFormat::Rgba16F => crate::context::HALF_FLOAT,
        _ => crate::context::FLOAT,
    }
}

impl Context for GlowContext {
    type Buffer = glow::Buffer;
    type Texture = glow::Texture;
    type Renderbuffer = glow::Renderbuffer;
    type Framebuffer = glow::Framebuffer;
    type Shader = glow::Shader;
    type Program = glow::Program;
    type UniformLocation = glow::UniformLocation;

    fn program_cache(&self) -> &RwLock<HashMap<Vec<u8>, Program<Self>>> {
        &self.programs
    }

    fn is_embedded(&self) -> bool {
        self.context.version().is_embedded
    }

    fn create_buffer(&self, _target: BufferTarget, size_bytes: u32, dynamic: bool) -> Self::Buffer {
        // GL buffer objects are untyped, so the target is irrelevant here; a scratch binding to
        // ARRAY_BUFFER is enough to allocate the storage.
        unsafe {
            let buffer = self
                .context
                .create_buffer()
                .expect("Failed creating buffer");
            let usage = if dynamic {
                crate::context::DYNAMIC_DRAW
            } else {
                crate::context::STATIC_DRAW
            };
            self.context
                .bind_buffer(crate::context::ARRAY_BUFFER, Some(buffer));
            self.context
                .buffer_data_size(crate::context::ARRAY_BUFFER, size_bytes as i32, usage);
            self.context.bind_buffer(crate::context::ARRAY_BUFFER, None);
            buffer
        }
    }

    fn delete_buffer(&self, buffer: &Self::Buffer) {
        unsafe {
            self.context.delete_buffer(*buffer);
        }
    }

    fn write_buffer(&self, buffer: &Self::Buffer, offset_bytes: u32, data: &[u8]) {
        unsafe {
            self.context
                .bind_buffer(crate::context::ARRAY_BUFFER, Some(*buffer));
            self.context.buffer_sub_data_u8_slice(
                crate::context::ARRAY_BUFFER,
                offset_bytes as i32,
                data,
            );
            self.context.bind_buffer(crate::context::ARRAY_BUFFER, None);
        }
    }

    unsafe fn bind_buffer(&self, target: u32, buffer: Option<&Self::Buffer>) {
        self.context.bind_buffer(target, buffer.copied());
    }

    unsafe fn bind_buffer_base(&self, target: u32, index: u32, buffer: Option<&Self::Buffer>) {
        self.context
            .bind_buffer_base(target, index, buffer.copied());
    }

    fn create_texture(&self) -> Self::Texture {
        unsafe {
            self.context
                .create_texture()
                .expect("Failed creating texture")
        }
    }

    fn delete_texture(&self, texture: &Self::Texture) {
        unsafe {
            self.context.delete_texture(*texture);
        }
    }

    fn create_texture_2d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> Self::Texture {
        unsafe {
            let texture = self
                .context
                .create_texture()
                .expect("Failed creating texture");
            self.set_parameters(
                crate::context::TEXTURE_2D,
                &texture,
                min_filter,
                mag_filter,
                if mip_levels == 1 { None } else { mipmap },
                wrap_s,
                wrap_t,
                None,
            );
            self.context.tex_storage_2d(
                crate::context::TEXTURE_2D,
                mip_levels as i32,
                texture_format_to_gl_internal(format),
                width as i32,
                height as i32,
            );
            self.context.bind_texture(crate::context::TEXTURE_2D, None);
            texture
        }
    }

    fn write_texture_2d(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
        data: &[u8],
    ) {
        unsafe {
            self.context
                .bind_texture(crate::context::TEXTURE_2D, Some(*texture));
            self.context.tex_sub_image_2d(
                crate::context::TEXTURE_2D,
                0,
                0,
                0,
                width as i32,
                height as i32,
                texture_format_to_gl_format(format),
                texture_format_to_gl_type(format),
                glow::PixelUnpackData::Slice(Some(data)),
            );
            if mip_levels > 1 {
                self.context.generate_mipmap(crate::context::TEXTURE_2D);
            }
            self.context.bind_texture(crate::context::TEXTURE_2D, None);
        }
    }

    fn create_texture_2d_array(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> Self::Texture {
        unsafe {
            let texture = self
                .context
                .create_texture()
                .expect("Failed creating texture");
            self.set_parameters(
                crate::context::TEXTURE_2D_ARRAY,
                &texture,
                min_filter,
                mag_filter,
                if mip_levels == 1 { None } else { mipmap },
                wrap_s,
                wrap_t,
                None,
            );
            self.context.tex_storage_3d(
                crate::context::TEXTURE_2D_ARRAY,
                mip_levels as i32,
                texture_format_to_gl_internal(format),
                width as i32,
                height as i32,
                depth as i32,
            );
            self.context
                .bind_texture(crate::context::TEXTURE_2D_ARRAY, None);
            texture
        }
    }

    fn write_texture_2d_array(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        layer: u32,
        width: u32,
        height: u32,
        mip_levels: u32,
        data: &[u8],
    ) {
        unsafe {
            self.context
                .bind_texture(crate::context::TEXTURE_2D_ARRAY, Some(*texture));
            self.context.tex_sub_image_3d(
                crate::context::TEXTURE_2D_ARRAY,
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
                self.context
                    .generate_mipmap(crate::context::TEXTURE_2D_ARRAY);
            }
            self.context
                .bind_texture(crate::context::TEXTURE_2D_ARRAY, None);
        }
    }

    fn create_texture_3d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        wrap_r: Wrapping,
    ) -> Self::Texture {
        unsafe {
            let texture = self
                .context
                .create_texture()
                .expect("Failed creating texture");
            self.set_parameters(
                crate::context::TEXTURE_3D,
                &texture,
                min_filter,
                mag_filter,
                if mip_levels == 1 { None } else { mipmap },
                wrap_s,
                wrap_t,
                Some(wrap_r),
            );
            self.context.tex_storage_3d(
                crate::context::TEXTURE_3D,
                mip_levels as i32,
                texture_format_to_gl_internal(format),
                width as i32,
                height as i32,
                depth as i32,
            );
            self.context.bind_texture(crate::context::TEXTURE_3D, None);
            texture
        }
    }

    fn write_texture_3d(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
        data: &[u8],
    ) {
        unsafe {
            self.context
                .bind_texture(crate::context::TEXTURE_3D, Some(*texture));
            self.context.tex_sub_image_3d(
                crate::context::TEXTURE_3D,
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
                self.context.generate_mipmap(crate::context::TEXTURE_3D);
            }
            self.context.bind_texture(crate::context::TEXTURE_3D, None);
        }
    }

    fn create_texture_cube_map(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        wrap_r: Wrapping,
    ) -> Self::Texture {
        unsafe {
            let texture = self
                .context
                .create_texture()
                .expect("Failed creating texture");
            self.set_parameters(
                crate::context::TEXTURE_CUBE_MAP,
                &texture,
                min_filter,
                mag_filter,
                if mip_levels == 1 { None } else { mipmap },
                wrap_s,
                wrap_t,
                Some(wrap_r),
            );
            self.context.tex_storage_2d(
                crate::context::TEXTURE_CUBE_MAP,
                mip_levels as i32,
                texture_format_to_gl_internal(format),
                width as i32,
                height as i32,
            );
            self.context
                .bind_texture(crate::context::TEXTURE_CUBE_MAP, None);
            texture
        }
    }

    fn write_texture_cube_map(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
        sides: [&[u8]; 6],
    ) {
        unsafe {
            self.context
                .bind_texture(crate::context::TEXTURE_CUBE_MAP, Some(*texture));
            for (side, data) in sides.iter().enumerate() {
                self.context.tex_sub_image_2d(
                    crate::context::TEXTURE_CUBE_MAP_POSITIVE_X + side as u32,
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
                self.context
                    .generate_mipmap(crate::context::TEXTURE_CUBE_MAP);
            }
            self.context
                .bind_texture(crate::context::TEXTURE_CUBE_MAP, None);
        }
    }

    fn create_depth_texture_2d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> Self::Texture {
        unsafe {
            let texture = self
                .context
                .create_texture()
                .expect("Failed creating texture");
            self.set_parameters(
                crate::context::TEXTURE_2D,
                &texture,
                Interpolation::Nearest,
                Interpolation::Nearest,
                None,
                wrap_s,
                wrap_t,
                None,
            );
            self.context.tex_storage_2d(
                crate::context::TEXTURE_2D,
                1,
                texture_format_to_gl_internal(format),
                width as i32,
                height as i32,
            );
            self.context.bind_texture(crate::context::TEXTURE_2D, None);
            texture
        }
    }

    fn create_depth_texture_2d_array(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
    ) -> Self::Texture {
        unsafe {
            let texture = self
                .context
                .create_texture()
                .expect("Failed creating texture");
            self.set_parameters(
                crate::context::TEXTURE_2D_ARRAY,
                &texture,
                Interpolation::Nearest,
                Interpolation::Nearest,
                None,
                wrap_s,
                wrap_t,
                None,
            );
            self.context.tex_storage_3d(
                crate::context::TEXTURE_2D_ARRAY,
                1,
                texture_format_to_gl_internal(format),
                width as i32,
                height as i32,
                depth as i32,
            );
            self.context
                .bind_texture(crate::context::TEXTURE_2D_ARRAY, None);
            texture
        }
    }

    fn create_depth_texture_cube_map(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        wrap_r: Wrapping,
    ) -> Self::Texture {
        unsafe {
            let texture = self
                .context
                .create_texture()
                .expect("Failed creating texture");
            self.set_parameters(
                crate::context::TEXTURE_CUBE_MAP,
                &texture,
                Interpolation::Nearest,
                Interpolation::Nearest,
                None,
                wrap_s,
                wrap_t,
                Some(wrap_r),
            );
            self.context.tex_storage_2d(
                crate::context::TEXTURE_CUBE_MAP,
                1,
                texture_format_to_gl_internal(format),
                width as i32,
                height as i32,
            );
            self.context
                .bind_texture(crate::context::TEXTURE_CUBE_MAP, None);
            texture
        }
    }

    fn create_renderbuffer_multisample(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        samples: u32,
    ) -> Self::Renderbuffer {
        unsafe {
            let renderbuffer = self
                .context
                .create_renderbuffer()
                .expect("Failed creating render buffer");
            self.context
                .bind_renderbuffer(crate::context::RENDERBUFFER, Some(renderbuffer));
            self.context.renderbuffer_storage_multisample(
                crate::context::RENDERBUFFER,
                samples as i32,
                texture_format_to_gl_internal(format),
                width as i32,
                height as i32,
            );
            self.context
                .bind_renderbuffer(crate::context::RENDERBUFFER, None);
            renderbuffer
        }
    }

    unsafe fn use_texture(
        &self,
        location: &Self::UniformLocation,
        unit: u32,
        target: u32,
        texture: &Self::Texture,
    ) {
        self.context.uniform_1_i32(Some(location), unit as i32);
        self.context.active_texture(crate::context::TEXTURE0 + unit);
        self.context.bind_texture(target, Some(*texture));
    }

    fn set_parameters(
        &self,
        target: u32,
        texture: &Self::Texture,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        wrap_r: Option<Wrapping>,
    ) {
        unsafe {
            self.context.bind_texture(target, Some(*texture));
            match mipmap {
                None => self.context.tex_parameter_i32(
                    target,
                    crate::context::TEXTURE_MIN_FILTER,
                    interpolation_from(min_filter),
                ),
                Some(Mipmap {
                    filter: Interpolation::Nearest,
                    ..
                }) => {
                    if min_filter == Interpolation::Nearest {
                        self.context.tex_parameter_i32(
                            target,
                            crate::context::TEXTURE_MIN_FILTER,
                            crate::context::NEAREST_MIPMAP_NEAREST as i32,
                        );
                    } else {
                        self.context.tex_parameter_i32(
                            target,
                            crate::context::TEXTURE_MIN_FILTER,
                            crate::context::LINEAR_MIPMAP_NEAREST as i32,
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
                            crate::context::TEXTURE_MIN_FILTER,
                            crate::context::NEAREST_MIPMAP_LINEAR as i32,
                        );
                    } else {
                        self.context.tex_parameter_i32(
                            target,
                            crate::context::TEXTURE_MIN_FILTER,
                            crate::context::LINEAR_MIPMAP_LINEAR as i32,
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
                            .get_parameter_i32(crate::context::MAX_TEXTURE_MAX_ANISOTROPY_EXT)
                            as u32,
                    );
                    self.context.tex_parameter_i32(
                        target,
                        crate::context::TEXTURE_MAX_ANISOTROPY_EXT,
                        max_ratio as i32,
                    );
                }
            }
            self.context.tex_parameter_i32(
                target,
                crate::context::TEXTURE_MAG_FILTER,
                interpolation_from(mag_filter),
            );
            self.context.tex_parameter_i32(
                target,
                crate::context::TEXTURE_WRAP_S,
                wrapping_from(wrap_s),
            );
            self.context.tex_parameter_i32(
                target,
                crate::context::TEXTURE_WRAP_T,
                wrapping_from(wrap_t),
            );
            if let Some(r) = wrap_r {
                self.context.tex_parameter_i32(
                    target,
                    crate::context::TEXTURE_WRAP_R,
                    wrapping_from(r),
                );
            }
        }
    }

    unsafe fn tex_storage_2d(
        &self,
        target: u32,
        levels: i32,
        internal_format: u32,
        width: i32,
        height: i32,
    ) {
        self.context
            .tex_storage_2d(target, levels, internal_format, width, height);
    }

    unsafe fn tex_storage_3d(
        &self,
        target: u32,
        levels: i32,
        internal_format: u32,
        width: i32,
        height: i32,
        depth: i32,
    ) {
        self.context
            .tex_storage_3d(target, levels, internal_format, width, height, depth);
    }

    unsafe fn tex_sub_image_2d(
        &self,
        target: u32,
        level: i32,
        x_offset: i32,
        y_offset: i32,
        width: i32,
        height: i32,
        format: u32,
        ty: u32,
        pixels: &[u8],
    ) {
        self.context.tex_sub_image_2d(
            target,
            level,
            x_offset,
            y_offset,
            width,
            height,
            format,
            ty,
            glow::PixelUnpackData::Slice(Some(pixels)),
        );
    }

    unsafe fn tex_sub_image_3d(
        &self,
        target: u32,
        level: i32,
        x_offset: i32,
        y_offset: i32,
        z_offset: i32,
        width: i32,
        height: i32,
        depth: i32,
        format: u32,
        ty: u32,
        pixels: &[u8],
    ) {
        self.context.tex_sub_image_3d(
            target,
            level,
            x_offset,
            y_offset,
            z_offset,
            width,
            height,
            depth,
            format,
            ty,
            glow::PixelUnpackData::Slice(Some(pixels)),
        );
    }

    unsafe fn generate_mipmap(&self, target: u32, texture: &Self::Texture) {
        self.context.bind_texture(target, Some(*texture));
        self.context.generate_mipmap(target);
    }

    unsafe fn create_renderbuffer(&self) -> Result<Self::Renderbuffer, String> {
        self.context.create_renderbuffer()
    }

    fn delete_renderbuffer(&self, renderbuffer: &Self::Renderbuffer) {
        unsafe {
            self.context.delete_renderbuffer(*renderbuffer);
        }
    }

    unsafe fn bind_renderbuffer(&self, target: u32, renderbuffer: Option<&Self::Renderbuffer>) {
        self.context
            .bind_renderbuffer(target, renderbuffer.copied());
    }

    unsafe fn renderbuffer_storage_multisample(
        &self,
        target: u32,
        samples: i32,
        internal_format: u32,
        width: i32,
        height: i32,
    ) {
        self.context.renderbuffer_storage_multisample(
            target,
            samples,
            internal_format,
            width,
            height,
        );
    }

    unsafe fn create_framebuffer(&self) -> Result<Self::Framebuffer, String> {
        self.context.create_framebuffer()
    }

    fn delete_framebuffer(&self, framebuffer: &Self::Framebuffer) {
        unsafe {
            self.context.delete_framebuffer(*framebuffer);
        }
    }

    unsafe fn use_framebuffer(
        &self,
        target: u32,
        framebuffer: Option<&Self::Framebuffer>,
        color_attachments: &[FramebufferAttachment<'_, Self>],
        depth_attachment: Option<FramebufferAttachment<'_, Self>>,
    ) {
        self.context.bind_framebuffer(target, framebuffer.copied());
        for (channel, attachment) in color_attachments.iter().enumerate() {
            self.attach_image(
                target,
                crate::context::COLOR_ATTACHMENT0 + channel as u32,
                attachment,
            );
        }
        if !color_attachments.is_empty() {
            let buffers: Vec<u32> = (0..color_attachments.len() as u32)
                .map(|i| crate::context::COLOR_ATTACHMENT0 + i)
                .collect();
            self.context.draw_buffers(&buffers);
        }
        if let Some(attachment) = &depth_attachment {
            self.attach_image(target, crate::context::DEPTH_ATTACHMENT, attachment);
        }
    }

    unsafe fn read_pixels(
        &self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        format: u32,
        gltype: u32,
        pixels: &mut [u8],
    ) {
        self.context.read_pixels(
            x,
            y,
            width,
            height,
            format,
            gltype,
            glow::PixelPackData::Slice(Some(pixels)),
        );
    }

    unsafe fn blit_framebuffer(
        &self,
        src_x0: i32,
        src_y0: i32,
        src_x1: i32,
        src_y1: i32,
        dst_x0: i32,
        dst_y0: i32,
        dst_x1: i32,
        dst_y1: i32,
        mask: u32,
        filter: u32,
    ) {
        self.context.blit_framebuffer(
            src_x0, src_y0, src_x1, src_y1, dst_x0, dst_y0, dst_x1, dst_y1, mask, filter,
        );
    }

    fn create_program(
        &self,
        vertex_shader_source: &str,
        fragment_shader_source: &str,
    ) -> Result<CompiledProgram<Self>, CoreError> {
        unsafe {
            let vert_shader = self
                .context
                .create_shader(crate::context::VERTEX_SHADER)
                .expect("Failed creating vertex shader");
            let frag_shader = self
                .context
                .create_shader(crate::context::FRAGMENT_SHADER)
                .expect("Failed creating fragment shader");

            let header: &str = if self.is_embedded() {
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
                        uniforms.insert(name, location);
                    }
                }
            }

            Ok(CompiledProgram {
                program: id,
                attributes,
                uniforms,
            })
        }
    }

    fn delete_program(&self, program: &Self::Program) {
        unsafe {
            self.context.delete_program(*program);
        }
    }

    unsafe fn use_program(&self, program: Option<&Self::Program>) {
        self.context.use_program(program.copied());
    }

    unsafe fn get_uniform_block_index(&self, program: &Self::Program, name: &str) -> Option<u32> {
        self.context.get_uniform_block_index(*program, name)
    }

    unsafe fn uniform_block_binding(&self, program: &Self::Program, index: u32, binding: u32) {
        self.context.uniform_block_binding(*program, index, binding);
    }

    unsafe fn use_vertex_buffer(
        &self,
        location: u32,
        buffer: &Self::Buffer,
        data_type: u32,
        size: u32,
        normalized: bool,
    ) {
        self.use_attribute_buffer(location, buffer, data_type, size, normalized, 0);
    }

    unsafe fn use_instance_buffer(
        &self,
        location: u32,
        buffer: &Self::Buffer,
        data_type: u32,
        size: u32,
        normalized: bool,
    ) {
        self.use_attribute_buffer(location, buffer, data_type, size, normalized, 1);
    }

    unsafe fn clear_vertex_attributes(&self, locations: &[u32]) {
        for &location in locations {
            self.context.disable_vertex_attrib_array(location);
        }
    }

    unsafe fn draw_arrays(&self, mode: u32, first: i32, count: i32) {
        self.context.draw_arrays(mode, first, count);
    }

    unsafe fn draw_arrays_instanced(&self, mode: u32, first: i32, count: i32, instance_count: i32) {
        self.context
            .draw_arrays_instanced(mode, first, count, instance_count);
    }

    unsafe fn draw_elements(&self, mode: u32, count: i32, element_type: u32, offset: i32) {
        self.context
            .draw_elements(mode, count, element_type, offset);
    }

    unsafe fn draw_elements_instanced(
        &self,
        mode: u32,
        count: i32,
        element_type: u32,
        offset: i32,
        instance_count: i32,
    ) {
        self.context
            .draw_elements_instanced(mode, count, element_type, offset, instance_count);
    }

    unsafe fn uniform_1_u32_slice(&self, location: Option<&Self::UniformLocation>, v: &[u32]) {
        self.context.uniform_1_u32_slice(location, v);
    }
    unsafe fn uniform_2_u32_slice(&self, location: Option<&Self::UniformLocation>, v: &[u32]) {
        self.context.uniform_2_u32_slice(location, v);
    }
    unsafe fn uniform_3_u32_slice(&self, location: Option<&Self::UniformLocation>, v: &[u32]) {
        self.context.uniform_3_u32_slice(location, v);
    }
    unsafe fn uniform_4_u32_slice(&self, location: Option<&Self::UniformLocation>, v: &[u32]) {
        self.context.uniform_4_u32_slice(location, v);
    }

    unsafe fn uniform_1_i32_slice(&self, location: Option<&Self::UniformLocation>, v: &[i32]) {
        self.context.uniform_1_i32_slice(location, v);
    }
    unsafe fn uniform_2_i32_slice(&self, location: Option<&Self::UniformLocation>, v: &[i32]) {
        self.context.uniform_2_i32_slice(location, v);
    }
    unsafe fn uniform_3_i32_slice(&self, location: Option<&Self::UniformLocation>, v: &[i32]) {
        self.context.uniform_3_i32_slice(location, v);
    }
    unsafe fn uniform_4_i32_slice(&self, location: Option<&Self::UniformLocation>, v: &[i32]) {
        self.context.uniform_4_i32_slice(location, v);
    }

    unsafe fn uniform_1_f32_slice(&self, location: Option<&Self::UniformLocation>, v: &[f32]) {
        self.context.uniform_1_f32_slice(location, v);
    }
    unsafe fn uniform_2_f32_slice(&self, location: Option<&Self::UniformLocation>, v: &[f32]) {
        self.context.uniform_2_f32_slice(location, v);
    }
    unsafe fn uniform_3_f32_slice(&self, location: Option<&Self::UniformLocation>, v: &[f32]) {
        self.context.uniform_3_f32_slice(location, v);
    }
    unsafe fn uniform_4_f32_slice(&self, location: Option<&Self::UniformLocation>, v: &[f32]) {
        self.context.uniform_4_f32_slice(location, v);
    }

    unsafe fn uniform_matrix_2_f32_slice(
        &self,
        location: Option<&Self::UniformLocation>,
        transpose: bool,
        v: &[f32],
    ) {
        self.context
            .uniform_matrix_2_f32_slice(location, transpose, v);
    }
    unsafe fn uniform_matrix_3_f32_slice(
        &self,
        location: Option<&Self::UniformLocation>,
        transpose: bool,
        v: &[f32],
    ) {
        self.context
            .uniform_matrix_3_f32_slice(location, transpose, v);
    }
    unsafe fn uniform_matrix_4_f32_slice(
        &self,
        location: Option<&Self::UniformLocation>,
        transpose: bool,
        v: &[f32],
    ) {
        self.context
            .uniform_matrix_4_f32_slice(location, transpose, v);
    }

    fn set_scissor(&self, scissor_box: ScissorBox) {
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

    fn set_viewport(&self, viewport: Viewport) {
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

    fn set_render_states(&self, render_states: RenderStates) {
        self.set_cull(render_states.cull);
        self.set_write_mask(render_states.write_mask);
        if !render_states.write_mask.depth && render_states.depth_test == DepthTest::Always {
            unsafe { self.context.disable(glow::DEPTH_TEST) }
        } else {
            self.set_depth_test(render_states.depth_test);
        }
        self.set_blend(render_states.blend);
    }

    unsafe fn clear_color(&self, red: f32, green: f32, blue: f32, alpha: f32) {
        self.context.clear_color(red, green, blue, alpha);
    }

    unsafe fn clear_depth_f32(&self, depth: f32) {
        self.context.clear_depth_f32(depth);
    }

    unsafe fn clear(&self, mask: u32) {
        self.context.clear(mask);
    }

    unsafe fn get_parameter_i32(&self, parameter: u32) -> i32 {
        self.context.get_parameter_i32(parameter)
    }

    fn error_check(&self) -> Result<(), CoreError> {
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
            .field("programs", &self.programs.read().unwrap().len())
            .finish()
    }
}

impl GlowContext {
    pub fn new(context: glow::Context) -> Result<Self, String> {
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
        Ok(Self {
            vao,
            context: Arc::new(context),
            programs: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    /// Attaches a single color/depth image to the frame buffer currently bound to `target`.
    unsafe fn attach_image(
        &self,
        target: u32,
        attachment: u32,
        image: &FramebufferAttachment<'_, Self>,
    ) {
        match *image {
            FramebufferAttachment::Texture {
                texture_target,
                texture,
                level,
            } => {
                self.context.framebuffer_texture_2d(
                    target,
                    attachment,
                    texture_target,
                    Some(*texture),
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
                    Some(*texture),
                    level as i32,
                    layer as i32,
                );
            }
            FramebufferAttachment::Renderbuffer { renderbuffer } => {
                self.context.framebuffer_renderbuffer(
                    target,
                    attachment,
                    crate::context::RENDERBUFFER,
                    Some(*renderbuffer),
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
        self.context
            .bind_buffer(crate::context::ARRAY_BUFFER, Some(*buffer));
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
        self.context.bind_buffer(crate::context::ARRAY_BUFFER, None);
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
        Wrapping::Repeat => crate::context::REPEAT,
        Wrapping::MirroredRepeat => crate::context::MIRRORED_REPEAT,
        Wrapping::ClampToEdge => crate::context::CLAMP_TO_EDGE,
    }) as i32
}

fn interpolation_from(interpolation: Interpolation) -> i32 {
    (match interpolation {
        Interpolation::Nearest => crate::context::NEAREST,
        Interpolation::Linear => crate::context::LINEAR,
        _ => panic!("Can only sample textures using 'NEAREST' or 'LINEAR' interpolation"),
    }) as i32
}
