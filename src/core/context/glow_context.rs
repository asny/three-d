use super::*;
use std::sync::Arc;

#[doc(hidden)]
pub use glow::HasContext;

#[derive(Clone)]
pub struct GlowContext {
    context: Arc<glow::Context>,
    pub vao: glow::VertexArray,
    /// A cache of programs to avoid recompiling a [Program] every frame.
    pub programs: Arc<RwLock<HashMap<Vec<u8>, Program>>>,
}

impl Context for GlowContext {
    type Buffer = glow::Buffer;

    fn delete_buffer(&self, buffer: &Self::Buffer) {
        unsafe {
            self.context.delete_buffer(*buffer);
        }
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
            // Create one Vertex Array Object which is then reused all the time.
            context.create_vertex_array()?
        };
        Ok(Self {
            vao,
            context: Arc::new(context),
            programs: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    ///
    /// Set the scissor test for this context (see [ScissorBox]).
    ///
    pub fn set_scissor(&self, scissor_box: ScissorBox) {
        unsafe {
            if scissor_box.width > 0 && scissor_box.height > 0 {
                self.enable(glow::SCISSOR_TEST);
                self.scissor(
                    scissor_box.x,
                    scissor_box.y,
                    scissor_box.width as i32,
                    scissor_box.height as i32,
                );
            } else {
                self.disable(glow::SCISSOR_TEST);
            }
        }
    }

    ///
    /// Set the viewport for this context (See [Viewport]).
    ///
    pub fn set_viewport(&self, viewport: Viewport) {
        unsafe {
            self.viewport(
                viewport.x,
                viewport.y,
                viewport.width as i32,
                viewport.height as i32,
            );
        }
    }

    ///
    /// Set the face culling for this context (see [Cull]).
    ///
    pub fn set_cull(&self, cull: Cull) {
        unsafe {
            match cull {
                Cull::None => {
                    self.disable(glow::CULL_FACE);
                }
                Cull::Back => {
                    self.enable(glow::CULL_FACE);
                    self.cull_face(glow::BACK);
                }
                Cull::Front => {
                    self.enable(glow::CULL_FACE);
                    self.cull_face(glow::FRONT);
                }
                Cull::FrontAndBack => {
                    self.enable(glow::CULL_FACE);
                    self.cull_face(glow::FRONT_AND_BACK);
                }
            }
        }
    }

    ///
    /// Set the write mask for this context (see [WriteMask]).
    ///
    pub fn set_write_mask(&self, write_mask: WriteMask) {
        unsafe {
            self.color_mask(
                write_mask.red,
                write_mask.green,
                write_mask.blue,
                write_mask.alpha,
            );
            self.depth_mask(write_mask.depth);
        }
    }

    ///
    /// Set the depth test for this context (see [DepthTest]).
    ///
    pub fn set_depth_test(&self, depth_test: DepthTest) {
        unsafe {
            self.enable(glow::DEPTH_TEST);
            match depth_test {
                DepthTest::Never => {
                    self.depth_func(glow::NEVER);
                }
                DepthTest::Less => {
                    self.depth_func(glow::LESS);
                }
                DepthTest::Equal => {
                    self.depth_func(glow::EQUAL);
                }
                DepthTest::LessOrEqual => {
                    self.depth_func(glow::LEQUAL);
                }
                DepthTest::Greater => {
                    self.depth_func(glow::GREATER);
                }
                DepthTest::NotEqual => {
                    self.depth_func(glow::NOTEQUAL);
                }
                DepthTest::GreaterOrEqual => {
                    self.depth_func(glow::GEQUAL);
                }
                DepthTest::Always => {
                    self.depth_func(glow::ALWAYS);
                }
            }
        }
    }

    ///
    /// Set the blend state for this context (see [Blend]).
    ///
    pub fn set_blend(&self, blend: Blend) {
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
                self.enable(glow::BLEND);
                self.blend_func_separate(
                    Self::blend_const_from_multiplier(source_rgb_multiplier),
                    Self::blend_const_from_multiplier(destination_rgb_multiplier),
                    Self::blend_const_from_multiplier(source_alpha_multiplier),
                    Self::blend_const_from_multiplier(destination_alpha_multiplier),
                );
                self.blend_equation_separate(
                    Self::blend_const_from_equation(rgb_equation),
                    Self::blend_const_from_equation(alpha_equation),
                );
            } else {
                self.disable(glow::BLEND);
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

    ///
    /// Set the render states for this context (see [RenderStates]).
    ///
    pub fn set_render_states(&self, render_states: RenderStates) {
        self.set_cull(render_states.cull);
        self.set_write_mask(render_states.write_mask);
        if !render_states.write_mask.depth && render_states.depth_test == DepthTest::Always {
            unsafe { self.disable(glow::DEPTH_TEST) }
        } else {
            self.set_depth_test(render_states.depth_test);
        }
        self.set_blend(render_states.blend);
    }

    ///
    /// Returns an error if an GPU-side error has happened while rendering which can be used to check for errors while developing.
    /// Can also be used in production to handle unexpected rendering errors, but do not call it too often to avoid performance problems.
    ///
    pub fn error_check(&self) -> Result<(), CoreError> {
        self.framebuffer_check()?;
        unsafe {
            let e = self.get_error();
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

    fn framebuffer_check(&self) -> Result<(), CoreError> {
        unsafe {
            match self.check_framebuffer_status(glow::FRAMEBUFFER) {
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

    pub fn create_texture(&self) -> crate::context::Texture {
        unsafe {
            self.context
                .create_texture()
                .expect("Failed creating texture")
        }
    }

    pub fn set_parameters(
        &self,
        target: u32,
        min_filter: Interpolation,
        mag_filter: Interpolation,
        mipmap: Option<Mipmap>,
        wrap_s: Wrapping,
        wrap_t: Wrapping,
        wrap_r: Option<Wrapping>,
    ) {
        unsafe {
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
