use super::*;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

// The synthesized uniform block bindings and where samplers start. naga rejects loose GLSL
// uniforms and unlocated in/out declarations, so [preprocess_glsl] rewrites the shaders: loose
// numeric uniforms are packed into a per-stage `_Globals` std140 uniform block and samplers are
// given explicit bindings. Everything lives in bind group 0.
const VERTEX_GLOBALS_BINDING: u32 = 0;
const FRAGMENT_GLOBALS_BINDING: u32 = 1;
const FIRST_SAMPLER_BINDING: u32 = 2;

// naga's GLSL frontend only accepts Vulkan-style GLSL (it rejects `#version 330 core`), where the
// vertex builtins are `gl_VertexIndex`/`gl_InstanceIndex` rather than three-d's `gl_VertexID`/
// `gl_InstanceID`, so alias them via `#define`.
// The `*Index` builtins are unsigned in Vulkan GLSL whereas three-d's `*ID` builtins are `int`, so
// the aliases cast to `int` to preserve the original types.
const WGPU_GLSL_HEADER: &str = "#version 460\n\
    #define gl_VertexID int(gl_VertexIndex)\n\
    #define gl_InstanceID int(gl_InstanceIndex)\n";

///
/// The location of a uniform in a compiled [WgpuProgram]. Loose GLSL uniforms are packed into a
/// per-stage std140 uniform block, so a numeric uniform is addressed by its block binding plus a
/// byte offset; sampler uniforms are addressed by their own binding.
///
#[derive(Clone, Debug)]
pub enum WgpuUniformLocation {
    /// A numeric uniform packed into a `_Globals` uniform block at the given binding and byte offset.
    Block {
        /// The binding of the `_Globals` uniform block this uniform belongs to.
        binding: u32,
        /// The byte offset of this uniform within the block.
        offset: u32,
    },
    /// A sampler/texture uniform bound at the given binding.
    Sampler {
        /// The binding this sampler is bound to.
        binding: u32,
    },
}

/// A std140 uniform block synthesized from the loose numeric uniforms of a single shader stage.
#[derive(Clone, Debug)]
struct GlobalsBlock {
    binding: u32,
    /// Total size of the block in bytes (padded to a multiple of 16).
    size: u32,
}

///
/// A compiled wgpu shader program: the compiled shader modules plus the reflection data produced by
/// [preprocess_glsl]. A [wgpu::RenderPipeline] can only be built once the vertex layout and render
/// target formats are known, so the pipeline itself is created (and cached) by the draw path.
///
#[derive(Clone, Debug)]
pub struct WgpuProgram {
    /// The compiled vertex shader module.
    pub vertex: Arc<wgpu::ShaderModule>,
    /// The compiled fragment shader module.
    pub fragment: Arc<wgpu::ShaderModule>,
    /// The synthesized `_Globals` uniform blocks (at most one per stage).
    blocks: Vec<GlobalsBlock>,
}

impl WgpuProgram {
    /// A stable identity for this program, used as part of the pipeline cache key.
    fn id(&self) -> usize {
        Arc::as_ptr(&self.vertex) as usize
    }
}

fn compile_glsl(
    device: &wgpu::Device,
    source: &str,
    stage: wgpu::naga::ShaderStage,
) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Glsl {
            shader: Cow::Owned(source.to_owned()),
            stage,
            defines: Default::default(),
        },
    })
}

/// A vertex attribute recorded by the draw-path recorder, materialized into a vertex buffer + layout
/// at draw time. Each three-d attribute is bound as its own wgpu vertex buffer.
#[derive(Clone)]
struct RecordedAttribute {
    location: u32,
    buffer: wgpu::Buffer,
    format: wgpu::VertexFormat,
    step_mode: wgpu::VertexStepMode,
}

/// The mutable, GL-immediate-mode state accumulated by the recorder between draw calls.
#[derive(Default)]
struct DrawState {
    program: Option<WgpuProgram>,
    element_buffer: Option<wgpu::Buffer>,
    attributes: Vec<RecordedAttribute>,
    /// CPU staging for each `_Globals` uniform block, keyed by block binding.
    globals: HashMap<u32, Vec<u8>>,
    /// Texture views bound per sampler binding (set by `use_texture`).
    textures: HashMap<u32, wgpu::TextureView>,
    render_states: RenderStates,
    write_mask: WriteMask,
    viewport: Option<Viewport>,
    scissor: Option<ScissorBox>,
    /// The framebuffer bound as `DRAW_FRAMEBUFFER` (`None` = the screen).
    draw_framebuffer: Option<WgpuFramebuffer>,
    /// The framebuffer bound as `READ_FRAMEBUFFER` (`None` = the screen), used by `read_pixels`.
    read_framebuffer: Option<WgpuFramebuffer>,
}

/// A single texture attachment of a wgpu "framebuffer": the backing texture (kept for readback and
/// copies), a view to render into, and its format.
#[derive(Clone, Debug)]
pub struct Attachment {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    format: wgpu::TextureFormat,
}

/// The attachments of an offscreen framebuffer, populated by `framebuffer_texture_2d`/
/// `framebuffer_texture_layer` after the framebuffer has been bound. Shared via `Arc` so the handle
/// stored in a three-d `RenderTarget` and the recorder's "currently bound framebuffer" refer to the
/// same mutable set.
#[derive(Clone, Debug, Default)]
pub struct FramebufferAttachments {
    /// Color attachments keyed by attachment slot (`COLOR_ATTACHMENT0 + i`).
    color: Vec<Option<Attachment>>,
    depth: Option<Attachment>,
    width: u32,
    height: u32,
}

/// The backend handle for a framebuffer: a shared, mutable attachment set.
pub type WgpuFramebuffer = Arc<RwLock<FramebufferAttachments>>;

/// Identifies which render target the active render pass renders to, so a target switch can be
/// detected and the pass restarted.
#[derive(Clone, Copy, PartialEq)]
enum TargetId {
    Screen,
    Framebuffer(usize),
}

/// The per-frame render pass state. A frame owns a single command encoder; within it, contiguous
/// runs of draws/clears to the same render target become one wgpu render pass. `clear` stages load
/// ops, the first following draw begins the pass (see [WgpuContext::ensure_pass]), and switching
/// targets or ending the frame finishes the pass.
struct FrameState {
    /// The screen surface view + format, or `None` for a frame created solely to host offscreen
    /// passes (no screen involved).
    screen: Option<(wgpu::TextureView, wgpu::TextureFormat)>,
    encoder: wgpu::CommandEncoder,
    pass: Option<wgpu::RenderPass<'static>>,
    /// The target the active `pass` renders to.
    current_target: Option<TargetId>,
    /// Attachment views the active pass borrows; kept alive here for the (forgotten) pass lifetime.
    pass_color_views: Vec<wgpu::TextureView>,
    pass_depth_view: Option<wgpu::TextureView>,
    pending_clear_color: Option<wgpu::Color>,
    pending_clear_depth: Option<f32>,
    /// Clear values accumulated by `clear_color`/`clear_depth_f32` before `clear` commits them.
    staged_clear_color: wgpu::Color,
    staged_clear_depth: f32,
}

/// The attachments resolved for the currently bound render target: what a pass should render into.
struct ResolvedTarget {
    id: TargetId,
    color: Vec<wgpu::TextureView>,
    color_formats: Vec<wgpu::TextureFormat>,
    depth: Option<wgpu::TextureView>,
    depth_format: Option<wgpu::TextureFormat>,
}

/// A hashable key identifying a unique [wgpu::RenderPipeline] configuration.
#[derive(Clone, PartialEq, Eq, Hash)]
struct PipelineKey {
    program: usize,
    color_formats: Vec<wgpu::TextureFormat>,
    depth_format: Option<wgpu::TextureFormat>,
    depth_compare: u8,
    depth_write: bool,
    cull: u8,
    blend: u8,
    write_mask: u8,
    attributes: Vec<(u32, u32, u8)>,
}

#[derive(Clone)]
pub struct WgpuContext {
    pub device: Arc<wgpu::Device>,
    pub queue: Arc<wgpu::Queue>,
    frame: Arc<RwLock<Option<FrameState>>>,
    draw_state: Arc<RwLock<DrawState>>,
    pipelines: Arc<RwLock<HashMap<PipelineKey, Arc<wgpu::RenderPipeline>>>>,
    /// A cache of programs to avoid recompiling a [Program] every frame.
    programs: Arc<RwLock<HashMap<Vec<u8>, Program<WgpuContext>>>>,
}

fn buffer_usage(target: BufferTarget) -> wgpu::BufferUsages {
    let base = wgpu::BufferUsages::COPY_DST;
    match target {
        BufferTarget::Vertex => base | wgpu::BufferUsages::VERTEX,
        BufferTarget::Element => base | wgpu::BufferUsages::INDEX,
        BufferTarget::Uniform => base | wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_SRC,
    }
}

fn texture_format_to_wgpu(format: TextureFormat) -> wgpu::TextureFormat {
    // wgpu has no 3-channel color formats, so RGB formats are backed by their RGBA counterpart
    // (the data is expanded when written).
    match format {
        TextureFormat::R8 => wgpu::TextureFormat::R8Unorm,
        TextureFormat::Rg8 => wgpu::TextureFormat::Rg8Unorm,
        TextureFormat::Rgb8 | TextureFormat::Rgba8 => wgpu::TextureFormat::Rgba8Unorm,
        TextureFormat::R16F => wgpu::TextureFormat::R16Float,
        TextureFormat::Rg16F => wgpu::TextureFormat::Rg16Float,
        TextureFormat::Rgb16F | TextureFormat::Rgba16F => wgpu::TextureFormat::Rgba16Float,
        TextureFormat::R32F => wgpu::TextureFormat::R32Float,
        TextureFormat::Rg32F => wgpu::TextureFormat::Rg32Float,
        TextureFormat::Rgb32F | TextureFormat::Rgba32F => wgpu::TextureFormat::Rgba32Float,
        TextureFormat::Depth16 => wgpu::TextureFormat::Depth16Unorm,
        TextureFormat::Depth24 => wgpu::TextureFormat::Depth24Plus,
        TextureFormat::Depth32F => wgpu::TextureFormat::Depth32Float,
    }
}

fn create_wgpu_texture(
    device: &wgpu::Device,
    format: TextureFormat,
    width: u32,
    height: u32,
    layers: u32,
    mip_levels: u32,
    dimension: wgpu::TextureDimension,
) -> wgpu::Texture {
    let usage = if format.is_depth() {
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT
    } else {
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::RENDER_ATTACHMENT
    };
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: layers.max(1),
        },
        mip_level_count: mip_levels.max(1),
        sample_count: 1,
        dimension,
        format: texture_format_to_wgpu(format),
        usage,
        view_formats: &[],
    })
}

#[allow(clippy::too_many_arguments)]
fn write_wgpu_texture_region(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    format: TextureFormat,
    origin: wgpu::Origin3d,
    width: u32,
    height: u32,
    depth: u32,
    data: &[u8],
) {
    if data.is_empty() {
        return;
    }
    let data = expand_rgb_to_rgba(format, data);
    let channels = if format.channels() == 3 {
        4
    } else {
        format.channels()
    };
    let bytes_per_row = width * channels * format.bytes_per_component();
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin,
            aspect: wgpu::TextureAspect::All,
        },
        &data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(bytes_per_row),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: depth,
        },
    );
}

/// wgpu has no 3-channel formats, so pixel data for RGB formats is expanded to RGBA by appending
/// an opaque alpha component to each texel.
fn expand_rgb_to_rgba(format: TextureFormat, data: &[u8]) -> Cow<'_, [u8]> {
    if format.channels() != 3 {
        return Cow::Borrowed(data);
    }
    let bpc = format.bytes_per_component() as usize;
    let texel = 3 * bpc;
    let alpha: &[u8] = match format {
        TextureFormat::Rgb8 => &[255],
        TextureFormat::Rgb16F => &[0x00, 0x3C], // f16 1.0
        TextureFormat::Rgb32F => &[0x00, 0x00, 0x80, 0x3F], // f32 1.0
        _ => unreachable!(),
    };
    let mut out = Vec::with_capacity(data.len() / 3 * 4);
    for chunk in data.chunks_exact(texel) {
        out.extend_from_slice(chunk);
        out.extend_from_slice(alpha);
    }
    Cow::Owned(out)
}

/// The kind of a simple single-variable GLSL declaration recognized by [parse_decl].
enum DeclKind {
    In,
    Out,
    Uniform,
}

/// A parsed simple GLSL declaration of the form `[qualifiers] <in|out|uniform> <type> <name>;`.
struct Decl {
    kind: DeclKind,
    ty: String,
    name: String,
}

const GLSL_QUALIFIERS: &[&str] = &[
    "flat",
    "smooth",
    "noperspective",
    "centroid",
    "sample",
    "invariant",
    "precise",
    "highp",
    "mediump",
    "lowp",
];

/// Parses a single-variable `in`/`out`/`uniform` declaration, or `None` for anything else (including
/// lines that already carry a `layout(...)` qualifier, which are left untouched).
fn parse_decl(line: &str) -> Option<Decl> {
    let trimmed = line.trim();
    if !trimmed.ends_with(';') || trimmed.starts_with("//") || trimmed.starts_with("layout") {
        return None;
    }
    let body = trimmed.trim_end_matches(';').trim();
    let toks: Vec<&str> = body.split_whitespace().collect();
    let mut i = 0;
    while i < toks.len() && GLSL_QUALIFIERS.contains(&toks[i]) {
        i += 1;
    }
    if toks.len() - i != 3 {
        return None;
    }
    let kind = match toks[i] {
        "in" => DeclKind::In,
        "out" => DeclKind::Out,
        "uniform" => DeclKind::Uniform,
        _ => return None,
    };
    // Strip any array suffix (e.g. `lights[4]`) from the variable name.
    let name = toks[i + 2]
        .split(['[', ']'])
        .next()
        .unwrap_or(toks[i + 2])
        .to_string();
    Some(Decl {
        kind,
        ty: toks[i + 1].to_string(),
        name,
    })
}

fn is_sampler_type(ty: &str) -> bool {
    ty.contains("sampler")
}

/// The std140 (alignment, size) of a numeric GLSL type, or `None` for unsupported/opaque types.
fn std140_align_size(ty: &str) -> Option<(u32, u32)> {
    Some(match ty {
        "float" | "int" | "uint" | "bool" => (4, 4),
        "vec2" | "ivec2" | "uvec2" | "bvec2" => (8, 8),
        "vec3" | "ivec3" | "uvec3" | "bvec3" => (16, 12),
        "vec4" | "ivec4" | "uvec4" | "bvec4" => (16, 16),
        "mat2" => (16, 32),
        "mat3" => (16, 48),
        "mat4" => (16, 64),
        _ => return None,
    })
}

fn round_up(value: u32, align: u32) -> u32 {
    value.div_ceil(align) * align
}

/// Prepends a `layout(...)` qualifier to a declaration line, preserving its indentation.
fn inject_prefix(line: &str, prefix: &str) -> String {
    let trimmed = line.trim_start();
    let indent = &line[..line.len() - trimmed.len()];
    format!("{indent}{prefix} {trimmed}")
}

/// Accumulates the members of a synthesized `_Globals` uniform block and their std140 offsets.
struct BlockBuilder {
    binding: u32,
    vertex: bool,
    cursor: u32,
    members: Vec<(String, String)>,
}

impl BlockBuilder {
    fn new(binding: u32, vertex: bool) -> Self {
        Self {
            binding,
            vertex,
            cursor: 0,
            members: Vec::new(),
        }
    }

    fn add(&mut self, ty: &str, name: &str, align: u32, size: u32) -> u32 {
        self.cursor = round_up(self.cursor, align);
        let offset = self.cursor;
        self.cursor += size;
        self.members.push((ty.to_string(), name.to_string()));
        offset
    }

    fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    fn size(&self) -> u32 {
        round_up(self.cursor, 16).max(16)
    }

    /// The GLSL declaration for this block (an anonymous block so members stay in global scope).
    fn glsl(&self) -> String {
        let suffix = if self.vertex { "vs" } else { "fs" };
        let mut s = format!(
            "layout(std140, set = 0, binding = {}) uniform _Globals_{} {{\n",
            self.binding, suffix
        );
        for (ty, name) in &self.members {
            s.push_str(&format!("    {ty} {name};\n"));
        }
        s.push_str("};\n");
        s
    }
}

/// The reflection produced by [preprocess_glsl].
struct Reflection {
    attributes: HashMap<String, u32>,
    uniforms: HashMap<String, WgpuUniformLocation>,
    blocks: Vec<GlobalsBlock>,
}

///
/// Rewrites three-d's GLSL so naga's GLSL frontend accepts it: assigns explicit `layout(location)`
/// to vertex inputs and inter-stage varyings, packs loose numeric uniforms into per-stage
/// `_Globals` std140 uniform blocks, and gives samplers explicit bindings. Returns the rewritten
/// vertex/fragment sources (without the `#version` header) plus reflection data.
///
fn preprocess_glsl(vertex_src: &str, fragment_src: &str) -> (String, String, Reflection) {
    let mut attributes = HashMap::new();
    let mut uniforms = HashMap::new();
    let mut blocks = Vec::new();

    // Inter-stage varyings share a name -> location map across both stages.
    let mut varying_loc: HashMap<String, u32> = HashMap::new();
    let mut next_varying = 0u32;
    let mut assign_varying = |name: &str, map: &mut HashMap<String, u32>| {
        *map.entry(name.to_string()).or_insert_with(|| {
            let l = next_varying;
            next_varying += 1;
            l
        })
    };
    for line in vertex_src.lines() {
        if let Some(d) = parse_decl(line) {
            if matches!(d.kind, DeclKind::Out) {
                assign_varying(&d.name, &mut varying_loc);
            }
        }
    }
    for line in fragment_src.lines() {
        if let Some(d) = parse_decl(line) {
            if matches!(d.kind, DeclKind::In) {
                assign_varying(&d.name, &mut varying_loc);
            }
        }
    }

    let mut next_sampler = FIRST_SAMPLER_BINDING;

    // --- Vertex stage ---
    let mut vertex_attrib_loc = 0u32;
    let mut vblock = BlockBuilder::new(VERTEX_GLOBALS_BINDING, true);
    let mut vlines = Vec::new();
    for line in vertex_src.lines() {
        match parse_decl(line) {
            Some(Decl {
                kind: DeclKind::In,
                name,
                ..
            }) => {
                let loc = vertex_attrib_loc;
                vertex_attrib_loc += 1;
                attributes.insert(name, loc);
                vlines.push(inject_prefix(line, &format!("layout(location = {loc})")));
            }
            Some(Decl {
                kind: DeclKind::Out,
                name,
                ..
            }) => {
                let loc = varying_loc[&name];
                vlines.push(inject_prefix(line, &format!("layout(location = {loc})")));
            }
            Some(Decl {
                kind: DeclKind::Uniform,
                ty,
                name,
            }) => {
                if is_sampler_type(&ty) {
                    let binding = next_sampler;
                    next_sampler += 1;
                    uniforms.insert(name, WgpuUniformLocation::Sampler { binding });
                    vlines.push(inject_prefix(line, &format!("layout(binding = {binding})")));
                } else if let Some((align, size)) = std140_align_size(&ty) {
                    let offset = vblock.add(&ty, &name, align, size);
                    uniforms.insert(
                        name,
                        WgpuUniformLocation::Block {
                            binding: VERTEX_GLOBALS_BINDING,
                            offset,
                        },
                    );
                } else {
                    vlines.push(line.to_string());
                }
            }
            None => vlines.push(line.to_string()),
        }
    }
    let vertex_out = if vblock.is_empty() {
        vlines.join("\n")
    } else {
        blocks.push(GlobalsBlock {
            binding: vblock.binding,
            size: vblock.size(),
        });
        format!("{}{}", vblock.glsl(), vlines.join("\n"))
    };

    // --- Fragment stage ---
    let mut fblock = BlockBuilder::new(FRAGMENT_GLOBALS_BINDING, false);
    let mut flines = Vec::new();
    for line in fragment_src.lines() {
        match parse_decl(line) {
            Some(Decl {
                kind: DeclKind::In,
                name,
                ..
            }) => {
                let loc = varying_loc[&name];
                flines.push(inject_prefix(line, &format!("layout(location = {loc})")));
            }
            Some(Decl {
                kind: DeclKind::Uniform,
                ty,
                name,
            }) => {
                if is_sampler_type(&ty) {
                    let binding = next_sampler;
                    next_sampler += 1;
                    uniforms.insert(name, WgpuUniformLocation::Sampler { binding });
                    flines.push(inject_prefix(line, &format!("layout(binding = {binding})")));
                } else if let Some((align, size)) = std140_align_size(&ty) {
                    let offset = fblock.add(&ty, &name, align, size);
                    uniforms.insert(
                        name,
                        WgpuUniformLocation::Block {
                            binding: FRAGMENT_GLOBALS_BINDING,
                            offset,
                        },
                    );
                } else {
                    flines.push(line.to_string());
                }
            }
            // Fragment `out` declarations already carry an explicit location in three-d's shaders.
            Some(_) | None => flines.push(line.to_string()),
        }
    }
    let fragment_out = if fblock.is_empty() {
        flines.join("\n")
    } else {
        blocks.push(GlobalsBlock {
            binding: fblock.binding,
            size: fblock.size(),
        });
        format!("{}{}", fblock.glsl(), flines.join("\n"))
    };

    (
        vertex_out,
        fragment_out,
        Reflection {
            attributes,
            uniforms,
            blocks,
        },
    )
}

/// Maps a GL attribute (component count + GL data type) to the matching [wgpu::VertexFormat].
fn gl_to_vertex_format(size: i32, data_type: u32, _normalized: bool) -> wgpu::VertexFormat {
    use wgpu::VertexFormat::*;
    match (data_type, size) {
        (crate::context::FLOAT, 1) => Float32,
        (crate::context::FLOAT, 2) => Float32x2,
        (crate::context::FLOAT, 3) => Float32x3,
        (crate::context::FLOAT, 4) => Float32x4,
        (crate::context::UNSIGNED_BYTE, 2) => Uint8x2,
        (crate::context::UNSIGNED_BYTE, 4) => Uint8x4,
        (crate::context::BYTE, 2) => Sint8x2,
        (crate::context::BYTE, 4) => Sint8x4,
        (crate::context::UNSIGNED_SHORT, 2) => Uint16x2,
        (crate::context::UNSIGNED_SHORT, 4) => Uint16x4,
        (crate::context::UNSIGNED_INT, 1) => Uint32,
        (crate::context::UNSIGNED_INT, 2) => Uint32x2,
        (crate::context::UNSIGNED_INT, 3) => Uint32x3,
        (crate::context::UNSIGNED_INT, 4) => Uint32x4,
        (crate::context::INT, 1) => Sint32,
        (crate::context::INT, 2) => Sint32x2,
        (crate::context::INT, 3) => Sint32x3,
        (crate::context::INT, 4) => Sint32x4,
        // Fall back to a float vector of the requested width.
        (_, 1) => Float32,
        (_, 2) => Float32x2,
        (_, 3) => Float32x3,
        _ => Float32x4,
    }
}

fn cull_to_wgpu(cull: Cull) -> (Option<wgpu::Face>, u8) {
    match cull {
        Cull::None => (None, 0),
        Cull::Back => (Some(wgpu::Face::Back), 1),
        Cull::Front => (Some(wgpu::Face::Front), 2),
        // wgpu cannot cull both faces via the pipeline; nothing is drawn in that case anyway.
        Cull::FrontAndBack => (Some(wgpu::Face::Back), 3),
    }
}

fn blend_factor_to_wgpu(m: BlendMultiplierType) -> wgpu::BlendFactor {
    use wgpu::BlendFactor as F;
    match m {
        BlendMultiplierType::Zero => F::Zero,
        BlendMultiplierType::One => F::One,
        BlendMultiplierType::SrcColor => F::Src,
        BlendMultiplierType::OneMinusSrcColor => F::OneMinusSrc,
        BlendMultiplierType::DstColor => F::Dst,
        BlendMultiplierType::OneMinusDstColor => F::OneMinusDst,
        BlendMultiplierType::SrcAlpha => F::SrcAlpha,
        BlendMultiplierType::OneMinusSrcAlpha => F::OneMinusSrcAlpha,
        BlendMultiplierType::DstAlpha => F::DstAlpha,
        BlendMultiplierType::OneMinusDstAlpha => F::OneMinusDstAlpha,
        BlendMultiplierType::SrcAlphaSaturate => F::SrcAlphaSaturated,
    }
}

fn blend_op_to_wgpu(e: BlendEquationType) -> wgpu::BlendOperation {
    match e {
        BlendEquationType::Add => wgpu::BlendOperation::Add,
        BlendEquationType::Subtract => wgpu::BlendOperation::Subtract,
        BlendEquationType::ReverseSubtract => wgpu::BlendOperation::ReverseSubtract,
        BlendEquationType::Max => wgpu::BlendOperation::Max,
        BlendEquationType::Min => wgpu::BlendOperation::Min,
    }
}

fn blend_to_wgpu(blend: Blend) -> (Option<wgpu::BlendState>, u8) {
    match blend {
        Blend::Disabled => (None, 0),
        Blend::Enabled {
            source_rgb_multiplier,
            source_alpha_multiplier,
            destination_rgb_multiplier,
            destination_alpha_multiplier,
            rgb_equation,
            alpha_equation,
        } => (
            Some(wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: blend_factor_to_wgpu(source_rgb_multiplier),
                    dst_factor: blend_factor_to_wgpu(destination_rgb_multiplier),
                    operation: blend_op_to_wgpu(rgb_equation),
                },
                alpha: wgpu::BlendComponent {
                    src_factor: blend_factor_to_wgpu(source_alpha_multiplier),
                    dst_factor: blend_factor_to_wgpu(destination_alpha_multiplier),
                    operation: blend_op_to_wgpu(alpha_equation),
                },
            }),
            1,
        ),
    }
}

fn write_mask_to_wgpu(mask: WriteMask) -> wgpu::ColorWrites {
    let mut w = wgpu::ColorWrites::empty();
    w.set(wgpu::ColorWrites::RED, mask.red);
    w.set(wgpu::ColorWrites::GREEN, mask.green);
    w.set(wgpu::ColorWrites::BLUE, mask.blue);
    w.set(wgpu::ColorWrites::ALPHA, mask.alpha);
    w
}

impl Context for WgpuContext {
    type Buffer = wgpu::Buffer;
    type Texture = wgpu::Texture;
    type Renderbuffer = wgpu::Texture;
    type Framebuffer = WgpuFramebuffer;
    type Shader = wgpu::ShaderModule;
    type Program = WgpuProgram;
    type UniformLocation = WgpuUniformLocation;

    fn program_cache(&self) -> &RwLock<HashMap<Vec<u8>, Program<Self>>> {
        &self.programs
    }

    fn is_embedded(&self) -> bool {
        false
    }

    fn create_buffer(&self, target: BufferTarget, size_bytes: u32, _dynamic: bool) -> Self::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            // wgpu disallows zero-sized buffers, so allocate at least one alignment unit.
            size: (size_bytes as u64).max(wgpu::COPY_BUFFER_ALIGNMENT),
            usage: buffer_usage(target),
            mapped_at_creation: false,
        })
    }

    fn delete_buffer(&self, _buffer: &Self::Buffer) {
        // No-op: wgpu resources are freed via RAII when the handle is dropped.
    }

    fn write_buffer(&self, buffer: &Self::Buffer, offset_bytes: u32, data: &[u8]) {
        if !data.is_empty() {
            self.queue.write_buffer(buffer, offset_bytes as u64, data);
        }
    }

    unsafe fn bind_buffer(&self, target: u32, buffer: Option<&Self::Buffer>) {
        // Recorder: remember the bound element buffer so the draw path can pick it up. Vertex
        // buffers are recorded directly by `use_vertex_buffer`/`use_instance_buffer`.
        if target == crate::context::ELEMENT_ARRAY_BUFFER {
            self.draw_state.write().unwrap().element_buffer = buffer.cloned();
        }
    }

    unsafe fn bind_buffer_base(&self, _target: u32, _index: u32, _buffer: Option<&Self::Buffer>) {
        // Uniform block (UBO) binding for `use_uniform_block`. Not needed by the walking-skeleton
        // materials (which use loose uniforms), so it is a no-op for now.
    }

    fn create_texture(&self) -> Self::Texture {
        todo!()
    }

    fn delete_texture(&self, _texture: &Self::Texture) {
        // No-op: wgpu resources are freed via RAII when the handle is dropped.
    }

    fn create_texture_2d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
        _min_filter: Interpolation,
        _mag_filter: Interpolation,
        _mipmap: Option<Mipmap>,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
    ) -> Self::Texture {
        // Sampling parameters belong to a wgpu Sampler used at draw time; they are handled by the
        // (not yet implemented) draw path, so they are ignored here.
        create_wgpu_texture(
            &self.device,
            format,
            width,
            height,
            1,
            mip_levels,
            wgpu::TextureDimension::D2,
        )
    }

    fn write_texture_2d(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        _mip_levels: u32,
        data: &[u8],
    ) {
        // wgpu has no built-in mip map generation (it requires a render/blit pass which is part of
        // the not yet implemented draw path), so `mip_levels` is ignored for now.
        write_wgpu_texture_region(
            &self.queue,
            texture,
            format,
            wgpu::Origin3d::ZERO,
            width,
            height,
            1,
            data,
        );
    }

    fn create_texture_2d_array(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
        _min_filter: Interpolation,
        _mag_filter: Interpolation,
        _mipmap: Option<Mipmap>,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
    ) -> Self::Texture {
        create_wgpu_texture(
            &self.device,
            format,
            width,
            height,
            depth,
            mip_levels,
            wgpu::TextureDimension::D2,
        )
    }

    fn write_texture_2d_array(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        layer: u32,
        width: u32,
        height: u32,
        _mip_levels: u32,
        data: &[u8],
    ) {
        write_wgpu_texture_region(
            &self.queue,
            texture,
            format,
            wgpu::Origin3d {
                x: 0,
                y: 0,
                z: layer,
            },
            width,
            height,
            1,
            data,
        );
    }

    fn create_texture_3d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        mip_levels: u32,
        _min_filter: Interpolation,
        _mag_filter: Interpolation,
        _mipmap: Option<Mipmap>,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
        _wrap_r: Wrapping,
    ) -> Self::Texture {
        create_wgpu_texture(
            &self.device,
            format,
            width,
            height,
            depth,
            mip_levels,
            wgpu::TextureDimension::D3,
        )
    }

    fn write_texture_3d(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        _mip_levels: u32,
        data: &[u8],
    ) {
        write_wgpu_texture_region(
            &self.queue,
            texture,
            format,
            wgpu::Origin3d::ZERO,
            width,
            height,
            depth,
            data,
        );
    }

    fn create_texture_cube_map(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        mip_levels: u32,
        _min_filter: Interpolation,
        _mag_filter: Interpolation,
        _mipmap: Option<Mipmap>,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
        _wrap_r: Wrapping,
    ) -> Self::Texture {
        // A cube map is a 2D texture with 6 array layers; it is viewed as a cube at draw time.
        create_wgpu_texture(
            &self.device,
            format,
            width,
            height,
            6,
            mip_levels,
            wgpu::TextureDimension::D2,
        )
    }

    fn write_texture_cube_map(
        &self,
        texture: &Self::Texture,
        format: TextureFormat,
        width: u32,
        height: u32,
        _mip_levels: u32,
        sides: [&[u8]; 6],
    ) {
        for (side, data) in sides.iter().enumerate() {
            write_wgpu_texture_region(
                &self.queue,
                texture,
                format,
                wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: side as u32,
                },
                width,
                height,
                1,
                data,
            );
        }
    }

    fn create_depth_texture_2d(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
    ) -> Self::Texture {
        create_wgpu_texture(
            &self.device,
            format,
            width,
            height,
            1,
            1,
            wgpu::TextureDimension::D2,
        )
    }

    fn create_depth_texture_2d_array(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        depth: u32,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
    ) -> Self::Texture {
        create_wgpu_texture(
            &self.device,
            format,
            width,
            height,
            depth,
            1,
            wgpu::TextureDimension::D2,
        )
    }

    fn create_depth_texture_cube_map(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
        _wrap_r: Wrapping,
    ) -> Self::Texture {
        create_wgpu_texture(
            &self.device,
            format,
            width,
            height,
            6,
            1,
            wgpu::TextureDimension::D2,
        )
    }

    fn create_renderbuffer_multisample(
        &self,
        format: TextureFormat,
        width: u32,
        height: u32,
        samples: u32,
    ) -> Self::Renderbuffer {
        let usage = if format.is_depth() {
            wgpu::TextureUsages::RENDER_ATTACHMENT
        } else {
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING
        };
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format: texture_format_to_wgpu(format),
            usage,
            view_formats: &[],
        })
    }

    unsafe fn use_texture(
        &self,
        location: &Self::UniformLocation,
        _unit: u32,
        _target: u32,
        texture: &Self::Texture,
    ) {
        // Recorder: bind the texture's default view directly to the sampler's binding. The GL texture
        // unit is irrelevant for wgpu; the sampler binding comes from the reflected location.
        if let WgpuUniformLocation::Sampler { binding } = location {
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.draw_state
                .write()
                .unwrap()
                .textures
                .insert(*binding, view);
        }
    }

    fn set_parameters(
        &self,
        _target: u32,
        _texture: &Self::Texture,
        _min_filter: Interpolation,
        _mag_filter: Interpolation,
        _mipmap: Option<Mipmap>,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
        _wrap_r: Option<Wrapping>,
    ) {
        // Sampling parameters belong to a wgpu Sampler used at draw time; deferred with sampled
        // textures.
    }

    unsafe fn tex_storage_2d(
        &self,
        _target: u32,
        _levels: i32,
        _internal_format: u32,
        _width: i32,
        _height: i32,
    ) {
        todo!()
    }

    unsafe fn tex_storage_3d(
        &self,
        _target: u32,
        _levels: i32,
        _internal_format: u32,
        _width: i32,
        _height: i32,
        _depth: i32,
    ) {
        todo!()
    }

    unsafe fn tex_sub_image_2d(
        &self,
        _target: u32,
        _level: i32,
        _x_offset: i32,
        _y_offset: i32,
        _width: i32,
        _height: i32,
        _format: u32,
        _ty: u32,
        _pixels: &[u8],
    ) {
        todo!()
    }

    unsafe fn tex_sub_image_3d(
        &self,
        _target: u32,
        _level: i32,
        _x_offset: i32,
        _y_offset: i32,
        _z_offset: i32,
        _width: i32,
        _height: i32,
        _depth: i32,
        _format: u32,
        _ty: u32,
        _pixels: &[u8],
    ) {
        todo!()
    }

    unsafe fn generate_mipmap(&self, _target: u32, _texture: &Self::Texture) {
        // Deferred: wgpu mip generation is a follow-up alongside sampled textures.
    }

    unsafe fn create_renderbuffer(&self) -> Result<Self::Renderbuffer, String> {
        // Renderbuffers are only used for multisample (MSAA) targets, whose resolve-on-store and
        // two-step (create, then allocate storage) lifecycle does not map onto wgpu's immutable
        // textures. MSAA render targets are a deferred follow-up.
        Err("multisample render targets are not yet supported on the wgpu backend".to_string())
    }

    fn delete_renderbuffer(&self, _renderbuffer: &Self::Renderbuffer) {
        // No-op: wgpu resources are freed via RAII when the handle is dropped.
    }

    unsafe fn bind_renderbuffer(&self, _target: u32, _renderbuffer: Option<&Self::Renderbuffer>) {
        // Unreachable: `create_renderbuffer` fails, so no renderbuffer is ever bound.
    }

    unsafe fn renderbuffer_storage_multisample(
        &self,
        _target: u32,
        _samples: i32,
        _internal_format: u32,
        _width: i32,
        _height: i32,
    ) {
        // Unreachable: `create_renderbuffer` fails, so no renderbuffer storage is allocated.
    }

    unsafe fn create_framebuffer(&self) -> Result<Self::Framebuffer, String> {
        Ok(Arc::new(RwLock::new(FramebufferAttachments::default())))
    }

    fn delete_framebuffer(&self, _framebuffer: &Self::Framebuffer) {
        // No-op: wgpu resources are freed via RAII when the handle is dropped.
    }

    unsafe fn use_framebuffer(
        &self,
        target: u32,
        framebuffer: Option<&Self::Framebuffer>,
        color_attachments: &[FramebufferAttachment<'_, Self>],
        depth_attachment: Option<FramebufferAttachment<'_, Self>>,
    ) {
        // Populate the framebuffer's attachment set (the views a render pass renders into).
        if let Some(fb) = framebuffer {
            let mut color = Vec::with_capacity(color_attachments.len());
            let mut width = 0;
            let mut height = 0;
            for image in color_attachments {
                let (attachment, w, h) = self.build_attachment(image);
                width = width.max(w);
                height = height.max(h);
                color.push(Some(attachment));
            }
            let depth = depth_attachment.as_ref().map(|image| {
                let (attachment, w, h) = self.build_attachment(image);
                width = width.max(w);
                height = height.max(h);
                attachment
            });
            let mut att = fb.write().unwrap();
            att.color = color;
            att.depth = depth;
            att.width = width;
            att.height = height;
        }

        // Select it as the draw and/or read target. For the draw target a switch ends the current
        // pass so the next clear/draw begins a fresh pass for the new attachments.
        if target == crate::context::DRAW_FRAMEBUFFER || target == crate::context::FRAMEBUFFER {
            self.set_draw_framebuffer(framebuffer);
        }
        if target == crate::context::READ_FRAMEBUFFER || target == crate::context::FRAMEBUFFER {
            self.draw_state.write().unwrap().read_framebuffer = framebuffer.cloned();
        }
    }

    unsafe fn read_pixels(
        &self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        _format: u32,
        _gltype: u32,
        pixels: &mut [u8],
    ) {
        self.read_color_pixels(x, y, width, height, pixels);
    }

    unsafe fn blit_framebuffer(
        &self,
        _src_x0: i32,
        _src_y0: i32,
        _src_x1: i32,
        _src_y1: i32,
        _dst_x0: i32,
        _dst_y0: i32,
        _dst_x1: i32,
        _dst_y1: i32,
        _mask: u32,
        _filter: u32,
    ) {
        // Only used to resolve multisample targets, which are a deferred follow-up (see
        // `create_renderbuffer`).
    }

    fn create_program(
        &self,
        vertex_shader_source: &str,
        fragment_shader_source: &str,
    ) -> Result<CompiledProgram<Self>, CoreError> {
        // naga's GLSL frontend rejects three-d's loose uniforms and unlocated in/out declarations,
        // so rewrite the shaders (assigning locations, packing uniforms into std140 blocks, binding
        // samplers) before compiling. See [preprocess_glsl].
        let (vertex_src, fragment_src, reflection) =
            preprocess_glsl(vertex_shader_source, fragment_shader_source);
        let vertex = compile_glsl(
            &self.device,
            &format!("{WGPU_GLSL_HEADER}{vertex_src}"),
            wgpu::naga::ShaderStage::Vertex,
        );
        let fragment = compile_glsl(
            &self.device,
            &format!("{WGPU_GLSL_HEADER}{fragment_src}"),
            wgpu::naga::ShaderStage::Fragment,
        );
        Ok(CompiledProgram {
            program: WgpuProgram {
                vertex: Arc::new(vertex),
                fragment: Arc::new(fragment),
                blocks: reflection.blocks,
            },
            attributes: reflection.attributes,
            uniforms: reflection.uniforms,
        })
    }

    fn delete_program(&self, _program: &Self::Program) {
        // No-op: wgpu resources are freed via RAII when the handle is dropped.
    }

    unsafe fn use_program(&self, program: Option<&Self::Program>) {
        // Recorder: track the bound program. When it changes, (re)allocate the zeroed CPU staging
        // buffers for its `_Globals` uniform blocks. `use_program(None)` is ignored so uniform state
        // recorded between draws is preserved.
        let Some(program) = program else {
            return;
        };
        let mut state = self.draw_state.write().unwrap();
        let same = state
            .program
            .as_ref()
            .is_some_and(|p| p.id() == program.id());
        if !same {
            state.globals.clear();
            for block in &program.blocks {
                state
                    .globals
                    .insert(block.binding, vec![0u8; block.size as usize]);
            }
            state.program = Some(program.clone());
        }
    }

    unsafe fn get_uniform_block_index(&self, _program: &Self::Program, _name: &str) -> Option<u32> {
        // UBOs (`use_uniform_block`) are not used by the walking-skeleton materials.
        None
    }

    unsafe fn uniform_block_binding(&self, _program: &Self::Program, _index: u32, _binding: u32) {}

    unsafe fn use_vertex_buffer(
        &self,
        location: u32,
        buffer: &Self::Buffer,
        data_type: u32,
        size: u32,
        normalized: bool,
    ) {
        self.record_attribute(
            location,
            buffer,
            size as i32,
            data_type,
            normalized,
            wgpu::VertexStepMode::Vertex,
        );
    }

    unsafe fn use_instance_buffer(
        &self,
        location: u32,
        buffer: &Self::Buffer,
        data_type: u32,
        size: u32,
        normalized: bool,
    ) {
        self.record_attribute(
            location,
            buffer,
            size as i32,
            data_type,
            normalized,
            wgpu::VertexStepMode::Instance,
        );
    }

    unsafe fn clear_vertex_attributes(&self, _locations: &[u32]) {
        // Recorder: drop the recorded attributes so the next draw starts clean.
        self.draw_state.write().unwrap().attributes.clear();
    }

    unsafe fn draw_arrays(&self, _mode: u32, first: i32, count: i32) {
        self.issue_draw(first as u32, count as u32, 1, None);
    }

    unsafe fn draw_arrays_instanced(
        &self,
        _mode: u32,
        first: i32,
        count: i32,
        instance_count: i32,
    ) {
        self.issue_draw(first as u32, count as u32, instance_count as u32, None);
    }

    unsafe fn draw_elements(&self, _mode: u32, count: i32, element_type: u32, offset: i32) {
        self.issue_draw(
            offset as u32,
            count as u32,
            1,
            Some((element_type, offset as u32)),
        );
    }

    unsafe fn draw_elements_instanced(
        &self,
        _mode: u32,
        count: i32,
        element_type: u32,
        offset: i32,
        instance_count: i32,
    ) {
        self.issue_draw(
            offset as u32,
            count as u32,
            instance_count as u32,
            Some((element_type, offset as u32)),
        );
    }

    unsafe fn uniform_1_u32_slice(&self, location: Option<&Self::UniformLocation>, v: &[u32]) {
        self.set_uniform_bytes(location, slice_bytes(v));
    }
    unsafe fn uniform_2_u32_slice(&self, location: Option<&Self::UniformLocation>, v: &[u32]) {
        self.set_uniform_bytes(location, slice_bytes(v));
    }
    unsafe fn uniform_3_u32_slice(&self, location: Option<&Self::UniformLocation>, v: &[u32]) {
        self.set_uniform_bytes(location, slice_bytes(v));
    }
    unsafe fn uniform_4_u32_slice(&self, location: Option<&Self::UniformLocation>, v: &[u32]) {
        self.set_uniform_bytes(location, slice_bytes(v));
    }

    unsafe fn uniform_1_i32_slice(&self, location: Option<&Self::UniformLocation>, v: &[i32]) {
        self.set_uniform_bytes(location, slice_bytes(v));
    }
    unsafe fn uniform_2_i32_slice(&self, location: Option<&Self::UniformLocation>, v: &[i32]) {
        self.set_uniform_bytes(location, slice_bytes(v));
    }
    unsafe fn uniform_3_i32_slice(&self, location: Option<&Self::UniformLocation>, v: &[i32]) {
        self.set_uniform_bytes(location, slice_bytes(v));
    }
    unsafe fn uniform_4_i32_slice(&self, location: Option<&Self::UniformLocation>, v: &[i32]) {
        self.set_uniform_bytes(location, slice_bytes(v));
    }

    unsafe fn uniform_1_f32_slice(&self, location: Option<&Self::UniformLocation>, v: &[f32]) {
        self.set_uniform_bytes(location, slice_bytes(v));
    }
    unsafe fn uniform_2_f32_slice(&self, location: Option<&Self::UniformLocation>, v: &[f32]) {
        self.set_uniform_bytes(location, slice_bytes(v));
    }
    unsafe fn uniform_3_f32_slice(&self, location: Option<&Self::UniformLocation>, v: &[f32]) {
        self.set_uniform_bytes(location, slice_bytes(v));
    }
    unsafe fn uniform_4_f32_slice(&self, location: Option<&Self::UniformLocation>, v: &[f32]) {
        self.set_uniform_bytes(location, slice_bytes(v));
    }

    unsafe fn uniform_matrix_2_f32_slice(
        &self,
        location: Option<&Self::UniformLocation>,
        _transpose: bool,
        v: &[f32],
    ) {
        // three-d sends column-major matrices with `transpose == false`, matching std140/wgpu.
        self.set_uniform_bytes(location, slice_bytes(v));
    }
    unsafe fn uniform_matrix_3_f32_slice(
        &self,
        location: Option<&Self::UniformLocation>,
        _transpose: bool,
        v: &[f32],
    ) {
        self.set_uniform_bytes(location, slice_bytes(v));
    }
    unsafe fn uniform_matrix_4_f32_slice(
        &self,
        location: Option<&Self::UniformLocation>,
        _transpose: bool,
        v: &[f32],
    ) {
        self.set_uniform_bytes(location, slice_bytes(v));
    }

    fn set_scissor(&self, scissor_box: ScissorBox) {
        let mut state = self.draw_state.write().unwrap();
        state.scissor = if scissor_box.width == 0 && scissor_box.height == 0 {
            None
        } else {
            Some(scissor_box)
        };
    }

    fn set_viewport(&self, viewport: Viewport) {
        self.draw_state.write().unwrap().viewport = Some(viewport);
    }

    fn set_write_mask(&self, write_mask: WriteMask) {
        self.draw_state.write().unwrap().write_mask = write_mask;
    }

    fn set_render_states(&self, render_states: RenderStates) {
        let mut state = self.draw_state.write().unwrap();
        state.render_states = render_states;
        state.write_mask = render_states.write_mask;
    }

    unsafe fn clear_color(&self, red: f32, green: f32, blue: f32, alpha: f32) {
        self.ensure_frame();
        if let Some(frame) = self.frame.write().unwrap().as_mut() {
            frame.staged_clear_color = wgpu::Color {
                r: red as f64,
                g: green as f64,
                b: blue as f64,
                a: alpha as f64,
            };
        }
    }

    unsafe fn clear_depth_f32(&self, depth: f32) {
        self.ensure_frame();
        if let Some(frame) = self.frame.write().unwrap().as_mut() {
            frame.staged_clear_depth = depth;
        }
    }

    unsafe fn clear(&self, mask: u32) {
        // Commit the staged clear values: end any active pass and mark the requested channels as
        // pending so the next draw (or a target switch / `end_render_pass`) begins a pass with the
        // matching `LoadOp::Clear`.
        self.ensure_frame();
        let mut guard = self.frame.write().unwrap();
        if let Some(frame) = guard.as_mut() {
            frame.pass = None;
            frame.current_target = None;
            if mask & crate::context::COLOR_BUFFER_BIT != 0 {
                frame.pending_clear_color = Some(frame.staged_clear_color);
            }
            if mask & crate::context::DEPTH_BUFFER_BIT != 0 {
                frame.pending_clear_depth = Some(frame.staged_clear_depth);
            }
        }
    }

    unsafe fn get_parameter_i32(&self, _parameter: u32) -> i32 {
        // Only used for multisample sanity checks; report a permissive value.
        i32::MAX
    }

    fn error_check(&self) -> Result<(), CoreError> {
        Ok(())
    }
}

/// Reinterprets a slice of `Copy` values as raw bytes (used to stage uniform data).
fn slice_bytes<T: Copy>(v: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

/// A stable identity for a framebuffer handle (`None` = the default/screen framebuffer), used to
/// detect whether `bind_framebuffer` actually changes the bound target.
fn target_ptr(framebuffer: Option<&WgpuFramebuffer>) -> Option<usize> {
    framebuffer.map(|fb| Arc::as_ptr(fb) as usize)
}

/// Maps a GL depth comparison function to the wgpu equivalent.
fn depth_test_to_wgpu(depth_test: DepthTest) -> wgpu::CompareFunction {
    match depth_test {
        DepthTest::Never => wgpu::CompareFunction::Never,
        DepthTest::Less => wgpu::CompareFunction::Less,
        DepthTest::Equal => wgpu::CompareFunction::Equal,
        DepthTest::LessOrEqual => wgpu::CompareFunction::LessEqual,
        DepthTest::Greater => wgpu::CompareFunction::Greater,
        DepthTest::NotEqual => wgpu::CompareFunction::NotEqual,
        DepthTest::GreaterOrEqual => wgpu::CompareFunction::GreaterEqual,
        DepthTest::Always => wgpu::CompareFunction::Always,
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
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self {
            device: Arc::new(device),
            queue: Arc::new(queue),
            frame: Arc::new(RwLock::new(None)),
            draw_state: Arc::new(RwLock::new(DrawState::default())),
            pipelines: Arc::new(RwLock::new(HashMap::new())),
            programs: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    ///
    /// Begins recording a frame that renders into the given screen surface texture view. The render
    /// pass itself is created lazily on the first clear/draw (see [Self::ensure_pass]).
    ///
    pub fn start_render_pass(
        &self,
        surface_texture: wgpu::TextureView,
        format: wgpu::TextureFormat,
    ) {
        let encoder = self.device.create_command_encoder(&Default::default());
        *self.frame.write().unwrap() = Some(FrameState {
            screen: Some((surface_texture, format)),
            encoder,
            pass: None,
            current_target: None,
            pass_color_views: Vec::new(),
            pass_depth_view: None,
            pending_clear_color: None,
            pending_clear_depth: None,
            staged_clear_color: wgpu::Color::BLACK,
            staged_clear_depth: 1.0,
        });
    }

    ///
    /// Finishes the current frame: flushes a trailing clear that had no following draw, ends any
    /// active render pass, and submits the recorded commands.
    ///
    pub fn end_render_pass(&self) {
        // A clear that was never followed by a draw still needs a pass to take effect.
        self.flush_pending_clear();
        let Some(mut frame) = self.frame.write().unwrap().take() else {
            return;
        };
        frame.pass = None;
        self.queue.submit([frame.encoder.finish()]);
    }

    /// Creates a screenless frame (a bare command encoder) if none is active, so offscreen clears
    /// and draws issued outside of a `start_render_pass`/`end_render_pass` pair have somewhere to
    /// record.
    fn ensure_frame(&self) {
        let mut guard = self.frame.write().unwrap();
        if guard.is_none() {
            let encoder = self.device.create_command_encoder(&Default::default());
            *guard = Some(FrameState {
                screen: None,
                encoder,
                pass: None,
                current_target: None,
                pass_color_views: Vec::new(),
                pass_depth_view: None,
                pending_clear_color: None,
                pending_clear_depth: None,
                staged_clear_color: wgpu::Color::BLACK,
                staged_clear_depth: 1.0,
            });
        }
    }

    /// Resolves the attachments for the currently bound `DRAW_FRAMEBUFFER` (or the screen), or
    /// `None` if there is nothing to render into (e.g. the screen for a screenless frame).
    fn resolve_draw_target(state: &DrawState, frame: &FrameState) -> Option<ResolvedTarget> {
        if let Some(fb) = &state.draw_framebuffer {
            let att = fb.read().unwrap();
            let mut color = Vec::new();
            let mut color_formats = Vec::new();
            for slot in att.color.iter().flatten() {
                color.push(slot.view.clone());
                color_formats.push(slot.format);
            }
            let (depth, depth_format) = match &att.depth {
                Some(a) => (Some(a.view.clone()), Some(a.format)),
                None => (None, None),
            };
            Some(ResolvedTarget {
                id: TargetId::Framebuffer(Arc::as_ptr(fb) as usize),
                color,
                color_formats,
                depth,
                depth_format,
            })
        } else {
            let (view, format) = frame.screen.as_ref()?;
            Some(ResolvedTarget {
                id: TargetId::Screen,
                color: vec![view.clone()],
                color_formats: vec![*format],
                depth: None,
                depth_format: None,
            })
        }
    }

    /// If a clear is pending, begins (and immediately ends) a pass on the current draw target so
    /// the clear is recorded even without a following draw.
    fn flush_pending_clear(&self) {
        let target = {
            let state = self.draw_state.read().unwrap();
            let guard = self.frame.read().unwrap();
            let Some(frame) = guard.as_ref() else {
                return;
            };
            if frame.pending_clear_color.is_none() && frame.pending_clear_depth.is_none() {
                return;
            }
            Self::resolve_draw_target(&state, frame)
        };
        if let Some(target) = target {
            let mut guard = self.frame.write().unwrap();
            if let Some(frame) = guard.as_mut() {
                self.ensure_pass(frame, &target);
                frame.pass = None;
            }
        }
    }

    /// Begins a render pass for `target` if one is not already active for it (ending any pass that
    /// targets something else), using the pending clears as load ops (or `Load` otherwise).
    fn ensure_pass(&self, frame: &mut FrameState, target: &ResolvedTarget) {
        if frame.pass.is_some() && frame.current_target == Some(target.id) {
            return;
        }
        // A pass for a different target is active: end it before beginning the new one.
        frame.pass = None;

        let color_load = match frame.pending_clear_color.take() {
            Some(color) => wgpu::LoadOp::Clear(color),
            None => wgpu::LoadOp::Load,
        };
        let depth_load = match frame.pending_clear_depth.take() {
            Some(depth) => wgpu::LoadOp::Clear(depth),
            None => wgpu::LoadOp::Load,
        };

        // Keep the views alive for the (forgotten-lifetime) pass by moving them into the frame; the
        // pass records raw references into the `Vec`/`Option` heap slots, which stay put on move.
        let color_views = target.color.clone();
        let depth_view = target.depth.clone();
        let color_attachments: Vec<Option<wgpu::RenderPassColorAttachment>> = color_views
            .iter()
            .map(|view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: color_load,
                        store: wgpu::StoreOp::Store,
                    },
                })
            })
            .collect();
        let depth_stencil_attachment =
            depth_view
                .as_ref()
                .map(|view| wgpu::RenderPassDepthStencilAttachment {
                    view,
                    depth_ops: Some(wgpu::Operations {
                        load: depth_load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                });
        let pass = frame
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &color_attachments,
                depth_stencil_attachment,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        drop(color_attachments);
        frame.pass_color_views = color_views;
        frame.pass_depth_view = depth_view;
        frame.pass = Some(pass);
        frame.current_target = Some(target.id);
    }

    /// Selects `framebuffer` (or the screen if `None`) as the draw target, ending the current pass
    /// on a switch so the next clear/draw begins a fresh pass; a pending clear on the old target is
    /// applied first.
    fn set_draw_framebuffer(&self, framebuffer: Option<&WgpuFramebuffer>) {
        let changed = {
            let state = self.draw_state.read().unwrap();
            target_ptr(state.draw_framebuffer.as_ref()) != target_ptr(framebuffer)
        };
        if changed {
            self.flush_pending_clear();
            self.draw_state.write().unwrap().draw_framebuffer = framebuffer.cloned();
            if let Some(frame) = self.frame.write().unwrap().as_mut() {
                frame.pass = None;
                frame.current_target = None;
            }
        }
    }

    /// Builds a renderable [Attachment] (and its mip-adjusted size) from an attachment descriptor.
    fn build_attachment(&self, image: &FramebufferAttachment<'_, Self>) -> (Attachment, u32, u32) {
        match *image {
            FramebufferAttachment::Texture {
                texture_target,
                texture,
                level,
            } => {
                // For cube maps the GL face constant selects the array layer; a 2D texture uses 0.
                let cube_faces = crate::context::TEXTURE_CUBE_MAP_POSITIVE_X
                    ..=crate::context::TEXTURE_CUBE_MAP_NEGATIVE_Z;
                let layer = if cube_faces.contains(&texture_target) {
                    texture_target - crate::context::TEXTURE_CUBE_MAP_POSITIVE_X
                } else {
                    0
                };
                self.make_attachment(texture, level, layer)
            }
            FramebufferAttachment::TextureLayer {
                texture,
                level,
                layer,
            } => self.make_attachment(texture, level, layer),
            FramebufferAttachment::Renderbuffer { .. } => {
                unreachable!("wgpu multisample renderbuffers are unsupported")
            }
        }
    }

    /// Creates a single-mip, single-layer view of `texture` for use as a render pass attachment.
    fn make_attachment(
        &self,
        texture: &wgpu::Texture,
        level: u32,
        layer: u32,
    ) -> (Attachment, u32, u32) {
        let format = texture.format();
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2),
            base_mip_level: level,
            mip_level_count: Some(1),
            base_array_layer: layer,
            array_layer_count: Some(1),
            ..Default::default()
        });
        let width = (texture.width() >> level).max(1);
        let height = (texture.height() >> level).max(1);
        (
            Attachment {
                texture: texture.clone(),
                view,
                format,
            },
            width,
            height,
        )
    }

    /// Reads back a rectangle of the color attachment bound as `READ_FRAMEBUFFER` into `pixels`
    /// (tightly packed, top-left origin as GL `read_pixels` expects the caller to flip afterwards).
    fn read_color_pixels(&self, x: i32, y: i32, width: i32, height: i32, pixels: &mut [u8]) {
        if width <= 0 || height <= 0 || pixels.is_empty() {
            return;
        }
        let src = {
            let state = self.draw_state.read().unwrap();
            state
                .read_framebuffer
                .as_ref()
                .and_then(|fb| fb.read().unwrap().color.first().cloned().flatten())
        };
        let Some(src) = src else {
            panic!("wgpu read_pixels: only offscreen color targets are currently supported");
        };
        let width = width as u32;
        let height = height as u32;
        let src_bpp =
            src.format
                .block_copy_size(None)
                .expect("color attachment format has no block copy size") as usize;
        // wgpu requires each copied row to be padded to a 256-byte multiple.
        let unpadded = width as usize * src_bpp;
        let padded = unpadded.div_ceil(256) * 256;

        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (padded * height as usize) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        // Ensure prior draws are recorded, then copy the requested region and submit.
        self.flush_pending_clear();
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut guard = self.frame.write().unwrap();
            if let Some(frame) = guard.as_mut() {
                frame.pass = None;
                frame.current_target = None;
                std::mem::swap(&mut frame.encoder, &mut encoder);
            }
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &src.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: x.max(0) as u32,
                    y: y.max(0) as u32,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded as u32),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);

        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| {
            r.expect("failed to map read-back buffer");
        });
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        let mapped = slice.get_mapped_range();

        // De-pad rows and truncate/expand per pixel to match the caller's buffer stride.
        let dst_bpp = pixels.len() / (width as usize * height as usize);
        let copy_bpp = dst_bpp.min(src_bpp);
        for row in 0..height as usize {
            let src_row = &mapped[row * padded..row * padded + unpadded];
            for col in 0..width as usize {
                let s = &src_row[col * src_bpp..col * src_bpp + copy_bpp];
                let d = &mut pixels[(row * width as usize + col) * dst_bpp
                    ..(row * width as usize + col) * dst_bpp + copy_bpp];
                d.copy_from_slice(s);
            }
        }
        drop(mapped);
        buffer.unmap();
    }

    /// Records a vertex attribute referencing the currently bound array buffer.
    fn record_attribute(
        &self,
        location: u32,
        buffer: &wgpu::Buffer,
        size: i32,
        data_type: u32,
        normalized: bool,
        step_mode: wgpu::VertexStepMode,
    ) {
        let format = gl_to_vertex_format(size, data_type, normalized);
        let mut state = self.draw_state.write().unwrap();
        if let Some(attr) = state.attributes.iter_mut().find(|a| a.location == location) {
            attr.buffer = buffer.clone();
            attr.format = format;
            attr.step_mode = step_mode;
        } else {
            state.attributes.push(RecordedAttribute {
                location,
                buffer: buffer.clone(),
                format,
                step_mode,
            });
        }
    }

    /// Writes uniform bytes into the appropriate `_Globals` staging buffer. Samplers never reach
    /// here: they are bound via [Context::use_texture], not as loose integer uniforms.
    fn set_uniform_bytes(&self, location: Option<&WgpuUniformLocation>, bytes: &[u8]) {
        let mut state = self.draw_state.write().unwrap();
        match location {
            Some(WgpuUniformLocation::Block { binding, offset }) => {
                if let Some(buffer) = state.globals.get_mut(binding) {
                    let start = *offset as usize;
                    let end = (start + bytes.len()).min(buffer.len());
                    if start < end {
                        buffer[start..end].copy_from_slice(&bytes[..end - start]);
                    }
                }
            }
            Some(WgpuUniformLocation::Sampler { .. }) | None => {}
        }
    }

    /// Builds (or fetches from cache) the render pipeline matching the current recorder state and
    /// the resolved render target's color/depth formats.
    fn get_or_create_pipeline(
        &self,
        program: &WgpuProgram,
        state: &DrawState,
        color_formats: &[wgpu::TextureFormat],
        depth_format: Option<wgpu::TextureFormat>,
    ) -> Arc<wgpu::RenderPipeline> {
        let (cull_mode, cull_id) = cull_to_wgpu(state.render_states.cull);
        let (blend, blend_id) = blend_to_wgpu(state.render_states.blend);
        let color_writes = write_mask_to_wgpu(state.write_mask);
        let write_bits = (state.write_mask.red as u8)
            | ((state.write_mask.green as u8) << 1)
            | ((state.write_mask.blue as u8) << 2)
            | ((state.write_mask.alpha as u8) << 3);
        let depth_compare = depth_test_to_wgpu(state.render_states.depth_test);
        let attr_key: Vec<(u32, u32, u8)> = state
            .attributes
            .iter()
            .map(|a| {
                (
                    a.location,
                    a.format as u32,
                    matches!(a.step_mode, wgpu::VertexStepMode::Instance) as u8,
                )
            })
            .collect();
        let key = PipelineKey {
            program: program.id(),
            color_formats: color_formats.to_vec(),
            depth_format,
            depth_compare: depth_compare as u8,
            depth_write: state.write_mask.depth,
            cull: cull_id,
            blend: blend_id,
            write_mask: write_bits,
            attributes: attr_key,
        };
        if let Some(pipeline) = self.pipelines.read().unwrap().get(&key) {
            return pipeline.clone();
        }

        let depth_stencil = depth_format.map(|format| wgpu::DepthStencilState {
            format,
            depth_write_enabled: Some(state.write_mask.depth),
            depth_compare: Some(depth_compare),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        });
        let color_targets: Vec<Option<wgpu::ColorTargetState>> = color_formats
            .iter()
            .map(|format| {
                Some(wgpu::ColorTargetState {
                    format: *format,
                    blend,
                    write_mask: color_writes,
                })
            })
            .collect();

        // Each three-d attribute is its own vertex buffer, so build one layout per attribute.
        let attr_descs: Vec<[wgpu::VertexAttribute; 1]> = state
            .attributes
            .iter()
            .map(|a| {
                [wgpu::VertexAttribute {
                    format: a.format,
                    offset: 0,
                    shader_location: a.location,
                }]
            })
            .collect();
        let layouts: Vec<wgpu::VertexBufferLayout> = state
            .attributes
            .iter()
            .zip(&attr_descs)
            .map(|(a, desc)| wgpu::VertexBufferLayout {
                array_stride: a.format.size(),
                step_mode: a.step_mode,
                attributes: desc,
            })
            .collect();

        let pipeline = self
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: None,
                vertex: wgpu::VertexState {
                    module: &program.vertex,
                    entry_point: Some("main"),
                    compilation_options: Default::default(),
                    buffers: &layouts,
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &program.fragment,
                    entry_point: Some("main"),
                    compilation_options: Default::default(),
                    targets: &color_targets,
                }),
                multiview_mask: None,
                cache: None,
            });
        let pipeline = Arc::new(pipeline);
        self.pipelines
            .write()
            .unwrap()
            .insert(key, pipeline.clone());
        pipeline
    }

    /// Builds the bind group holding the `_Globals` uniform buffers for the current draw. Sampled
    /// textures are recorded but not yet wired into bind groups (a follow-up).
    fn build_bind_group(
        &self,
        pipeline: &wgpu::RenderPipeline,
        program: &WgpuProgram,
        state: &DrawState,
    ) -> Option<wgpu::BindGroup> {
        if program.blocks.is_empty() {
            return None;
        }
        // Upload each block's staging data to a uniform buffer.
        let buffers: Vec<(u32, wgpu::Buffer)> = program
            .blocks
            .iter()
            .map(|block| {
                let data = state
                    .globals
                    .get(&block.binding)
                    .cloned()
                    .unwrap_or_else(|| vec![0u8; block.size as usize]);
                let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size: data.len().max(16) as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.queue.write_buffer(&buffer, 0, &data);
                (block.binding, buffer)
            })
            .collect();
        let entries: Vec<wgpu::BindGroupEntry> = buffers
            .iter()
            .map(|(binding, buffer)| wgpu::BindGroupEntry {
                binding: *binding,
                resource: buffer.as_entire_binding(),
            })
            .collect();
        Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        }))
    }

    /// Materializes the recorded state into a pipeline + bind group and issues the draw on the
    /// active render pass. `indexed` is `Some((gl_element_type, first_index))` for indexed draws.
    fn issue_draw(&self, first: u32, count: u32, instances: u32, indexed: Option<(u32, u32)>) {
        let state = self.draw_state.read().unwrap();
        let Some(program) = state.program.clone() else {
            return;
        };
        if state.attributes.is_empty() || count == 0 {
            return;
        }

        let mut guard = self.frame.write().unwrap();
        let Some(frame) = guard.as_mut() else {
            return;
        };
        let Some(target) = Self::resolve_draw_target(&state, frame) else {
            return;
        };

        let pipeline = self.get_or_create_pipeline(
            &program,
            &state,
            &target.color_formats,
            target.depth_format,
        );
        let bind_group = self.build_bind_group(&pipeline, &program, &state);

        self.ensure_pass(frame, &target);
        let pass = frame.pass.as_mut().unwrap();
        pass.set_pipeline(&pipeline);
        if let Some(bind_group) = &bind_group {
            pass.set_bind_group(0, bind_group, &[]);
        }
        for (slot, attr) in state.attributes.iter().enumerate() {
            pass.set_vertex_buffer(slot as u32, attr.buffer.slice(..));
        }

        if let Some(vp) = state.viewport {
            pass.set_viewport(
                vp.x as f32,
                vp.y as f32,
                vp.width as f32,
                vp.height as f32,
                0.0,
                1.0,
            );
        }
        if let Some(scissor) = state.scissor {
            pass.set_scissor_rect(
                scissor.x.max(0) as u32,
                scissor.y.max(0) as u32,
                scissor.width,
                scissor.height,
            );
        }

        match indexed {
            Some((element_type, first_index)) => {
                let Some(index_buffer) = &state.element_buffer else {
                    return;
                };
                let index_format = if element_type == crate::context::UNSIGNED_INT {
                    wgpu::IndexFormat::Uint32
                } else {
                    wgpu::IndexFormat::Uint16
                };
                pass.set_index_buffer(index_buffer.slice(..), index_format);
                pass.draw_indexed(first_index..first_index + count, 0, 0..instances);
            }
            None => {
                pass.draw(first..first + count, 0..instances);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parses and validates a GLSL shader with naga (the same frontend `create_shader_module` uses),
    /// so we can verify the preprocessor output is accepted without needing a GPU.
    fn validate(source: &str, stage: wgpu::naga::ShaderStage) {
        use wgpu::naga;
        let mut frontend = naga::front::glsl::Frontend::default();
        let module = frontend
            .parse(&naga::front::glsl::Options::from(stage), source)
            .unwrap_or_else(|e| panic!("naga failed to parse:\n{source}\n\nerror: {e:?}"));
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator
            .validate(&module)
            .unwrap_or_else(|e| panic!("naga failed to validate:\n{source}\n\nerror: {e:?}"));
    }

    const HEADER: &str = WGPU_GLSL_HEADER;

    // A representative untextured ColorMaterial: loose uniforms, unlocated in/out, cross-stage
    // varyings, and a fragment output that already has an explicit location.
    const VERT: &str = "\
uniform mat4 viewProjection;
uniform mat4 modelMatrix;
in vec3 position;
out vec3 pos;
out vec4 col;
flat out int instance_id;
void main() {
    vec4 worldPosition = modelMatrix * vec4(position, 1.0);
    gl_Position = viewProjection * worldPosition;
    pos = worldPosition.xyz / worldPosition.w;
    col = vec4(1.0);
    instance_id = gl_InstanceID;
}";

    // Mirrors the real untextured ColorMaterial: the sampler + mat3 live inside an inactive
    // `#ifdef USE_TEXTURE`, so naga's preprocessor drops them even though our preprocessor packs
    // `textureTransformation` into the `_Globals` block (as an unused member).
    const FRAG: &str = "\
uniform uint ColorMappingType;
vec3 color_mapping(vec3 color) { return color; }
uniform vec4 surfaceColor;
#ifdef USE_TEXTURE
uniform sampler2D tex;
uniform mat3 textureTransformation;
#endif
in vec4 col;
layout (location = 0) out vec4 outColor;
void main() {
    outColor = surfaceColor * col;
    outColor.rgb = color_mapping(outColor.rgb);
}";

    /// Drives the recorder end-to-end against an offscreen target on a real (headless) device,
    /// catching any wgpu validation error from pipeline/bind-group/draw. Skips if no adapter.
    #[test]
    fn headless_untextured_draw_has_no_validation_error() {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let Ok(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        else {
            eprintln!("skipping: no wgpu adapter available");
            return;
        };
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();

        let context = WgpuContext::new(device, queue);
        let error_scope = context
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);

        let compiled = context.create_program(VERT, FRAG).unwrap();
        let program = compiled.program;

        // Offscreen color target.
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let target = context.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());

        // A single triangle of positions.
        let positions: [f32; 9] = [-0.5, -0.5, 0.0, 0.5, -0.5, 0.0, 0.0, 0.5, 0.0];
        let vbo = context.create_buffer(BufferTarget::Vertex, 36, false);
        context.write_buffer(&vbo, 0, slice_bytes(&positions));

        context.start_render_pass(view, format);
        unsafe {
            // Clear.
            context.set_write_mask(WriteMask::COLOR_AND_DEPTH);
            context.clear_color(0.0, 0.0, 0.0, 1.0);
            context.clear(crate::context::COLOR_BUFFER_BIT);

            // Bind program + attribute exactly as Program::use_vertex_attribute does.
            context.use_program(Some(&program));
            let loc = compiled.attributes["position"];
            context.use_vertex_buffer(loc, &vbo, crate::context::FLOAT, 3, false);

            // Uniforms.
            let identity: [f32; 16] = [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ];
            context.uniform_matrix_4_f32_slice(
                compiled.uniforms.get("viewProjection"),
                false,
                &identity,
            );
            context.uniform_matrix_4_f32_slice(
                compiled.uniforms.get("modelMatrix"),
                false,
                &identity,
            );
            context
                .uniform_4_f32_slice(compiled.uniforms.get("surfaceColor"), &[1.0, 0.5, 0.2, 1.0]);
            context.uniform_1_u32_slice(compiled.uniforms.get("ColorMappingType"), &[1]);

            context.set_viewport(Viewport::new_at_origo(16, 16));
            context.set_render_states(RenderStates::default());

            // Draw + teardown (mirrors Program::draw_with).
            context.draw_arrays(crate::context::TRIANGLES, 0, 3);
            context.clear_vertex_attributes(&[loc]);
            context.use_program(None);
        }
        context.end_render_pass();

        let error = pollster::block_on(error_scope.pop());
        assert!(error.is_none(), "wgpu validation error: {error:?}");
    }

    /// Drives the recorder against an offscreen color + depth render target built through the GL
    /// framebuffer API (`create_framebuffer`/`bind_framebuffer`/`framebuffer_texture_2d`), then
    /// reads back a covered and an uncovered pixel to confirm the draw and clear landed.
    #[test]
    fn headless_offscreen_color_depth_target_reads_back() {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let Ok(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        else {
            eprintln!("skipping: no wgpu adapter available");
            return;
        };
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();

        let context = WgpuContext::new(device, queue);
        let error_scope = context
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);

        let compiled = context.create_program(VERT, FRAG).unwrap();
        let program = compiled.program;

        const SIZE: u32 = 16;
        let color = context.create_texture_2d(
            TextureFormat::Rgba8,
            SIZE,
            SIZE,
            1,
            Interpolation::Nearest,
            Interpolation::Nearest,
            None,
            Wrapping::ClampToEdge,
            Wrapping::ClampToEdge,
        );
        let depth = context.create_depth_texture_2d(
            TextureFormat::Depth32F,
            SIZE,
            SIZE,
            Wrapping::ClampToEdge,
            Wrapping::ClampToEdge,
        );

        let positions: [f32; 9] = [-0.5, -0.5, 0.0, 0.5, -0.5, 0.0, 0.0, 0.5, 0.0];
        let vbo = context.create_buffer(BufferTarget::Vertex, 36, false);
        context.write_buffer(&vbo, 0, slice_bytes(&positions));

        let fb = unsafe { context.create_framebuffer() }.unwrap();
        unsafe {
            // Attach the color + depth textures to the framebuffer, mirroring RenderTarget::bind.
            context.use_framebuffer(
                crate::context::DRAW_FRAMEBUFFER,
                Some(&fb),
                &[FramebufferAttachment::Texture {
                    texture_target: crate::context::TEXTURE_2D,
                    texture: &color,
                    level: 0,
                }],
                Some(FramebufferAttachment::Texture {
                    texture_target: crate::context::TEXTURE_2D,
                    texture: &depth,
                    level: 0,
                }),
            );

            // Clear color + depth.
            context.set_write_mask(WriteMask::COLOR_AND_DEPTH);
            context.clear_color(0.1, 0.2, 0.3, 1.0);
            context.clear_depth_f32(1.0);
            context.clear(crate::context::COLOR_BUFFER_BIT | crate::context::DEPTH_BUFFER_BIT);

            // Draw the triangle.
            context.use_program(Some(&program));
            let loc = compiled.attributes["position"];
            context.use_vertex_buffer(loc, &vbo, crate::context::FLOAT, 3, false);
            let identity: [f32; 16] = [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ];
            context.uniform_matrix_4_f32_slice(
                compiled.uniforms.get("viewProjection"),
                false,
                &identity,
            );
            context.uniform_matrix_4_f32_slice(
                compiled.uniforms.get("modelMatrix"),
                false,
                &identity,
            );
            context
                .uniform_4_f32_slice(compiled.uniforms.get("surfaceColor"), &[1.0, 0.5, 0.2, 1.0]);
            context.uniform_1_u32_slice(compiled.uniforms.get("ColorMappingType"), &[1]);
            context.set_viewport(Viewport::new_at_origo(SIZE, SIZE));
            context.set_render_states(RenderStates::default());
            context.draw_arrays(crate::context::TRIANGLES, 0, 3);
            context.clear_vertex_attributes(&[loc]);
            context.use_program(None);

            // Read the whole target back through the read-framebuffer path. As in RenderTarget::bind,
            // the same attachments are supplied when binding for reading.
            context.use_framebuffer(
                crate::context::READ_FRAMEBUFFER,
                Some(&fb),
                &[FramebufferAttachment::Texture {
                    texture_target: crate::context::TEXTURE_2D,
                    texture: &color,
                    level: 0,
                }],
                Some(FramebufferAttachment::Texture {
                    texture_target: crate::context::TEXTURE_2D,
                    texture: &depth,
                    level: 0,
                }),
            );
            let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
            context.read_pixels(
                0,
                0,
                SIZE as i32,
                SIZE as i32,
                crate::context::RGBA,
                crate::context::UNSIGNED_BYTE,
                &mut pixels,
            );

            let px = |x: u32, y: u32| {
                let i = ((y * SIZE + x) * 4) as usize;
                [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
            };
            // Center is covered by the triangle -> surfaceColor (roughly 255, 128, 51).
            let center = px(SIZE / 2, SIZE / 2);
            assert!(
                center[0] > 200 && center[1] > 90 && center[1] < 170 && center[2] < 110,
                "center pixel should be the triangle color, got {center:?}"
            );
            // A bottom corner is outside the triangle -> clear color (roughly 26, 51, 76).
            let corner = px(0, 0);
            assert!(
                corner[0] < 60 && corner[2] > 50 && corner[2] < 110,
                "corner pixel should be the clear color, got {corner:?}"
            );
        }

        let error = pollster::block_on(error_scope.pop());
        assert!(error.is_none(), "wgpu validation error: {error:?}");
    }

    #[test]
    fn preprocess_untextured_is_accepted_by_naga() {
        let (v, f, reflection) = preprocess_glsl(VERT, FRAG);
        validate(&format!("{HEADER}{v}"), wgpu::naga::ShaderStage::Vertex);
        validate(&format!("{HEADER}{f}"), wgpu::naga::ShaderStage::Fragment);

        // Vertex input `position` is the only attribute -> location 0.
        assert_eq!(reflection.attributes.get("position"), Some(&0));

        // Fragment `_Globals`: ColorMappingType (uint) at 0, surfaceColor (vec4) at 16.
        match reflection.uniforms.get("ColorMappingType") {
            Some(WgpuUniformLocation::Block {
                binding: FRAGMENT_GLOBALS_BINDING,
                offset: 0,
            }) => {}
            other => panic!("unexpected ColorMappingType location: {other:?}"),
        }
        match reflection.uniforms.get("surfaceColor") {
            Some(WgpuUniformLocation::Block {
                binding: FRAGMENT_GLOBALS_BINDING,
                offset: 16,
            }) => {}
            other => panic!("unexpected surfaceColor location: {other:?}"),
        }
        // Vertex `_Globals`: viewProjection (mat4) at 0, modelMatrix (mat4) at 64.
        match reflection.uniforms.get("modelMatrix") {
            Some(WgpuUniformLocation::Block {
                binding: VERTEX_GLOBALS_BINDING,
                offset: 64,
            }) => {}
            other => panic!("unexpected modelMatrix location: {other:?}"),
        }
    }

    // naga's GLSL frontend does not yet accept combined `sampler2D` uniform declarations
    // (`NotImplemented("variable qualifier")`). Wiring sampled textures through the wgpu backend
    // (splitting combined samplers into a texture + sampler and binding them) is a deferred
    // follow-up beyond the walking skeleton, so this test is ignored until then.
    #[ignore = "combined sampler2D uniforms unsupported by the naga GLSL path; sampled textures are a deferred follow-up"]
    #[test]
    fn preprocess_textured_is_accepted_by_naga() {
        // Add uv varying, a sampler, and a mat3 uniform (as the textured ColorMaterial does).
        let vert = format!("{VERT}\nout vec2 uvs;");
        let frag = "\
uniform uint ColorMappingType;
vec3 color_mapping(vec3 color) { return color; }
uniform vec4 surfaceColor;
uniform sampler2D tex;
uniform mat3 textureTransformation;
in vec4 col;
in vec2 uvs;
layout (location = 0) out vec4 outColor;
void main() {
    outColor = surfaceColor * col;
    outColor *= texture(tex, (textureTransformation * vec3(uvs, 1.0)).xy);
    outColor.rgb = color_mapping(outColor.rgb);
}";
        let (v, f, reflection) = preprocess_glsl(&vert, frag);
        validate(&format!("{HEADER}{v}"), wgpu::naga::ShaderStage::Vertex);
        validate(&format!("{HEADER}{f}"), wgpu::naga::ShaderStage::Fragment);

        assert!(matches!(
            reflection.uniforms.get("tex"),
            Some(WgpuUniformLocation::Sampler { .. })
        ));
    }
}
