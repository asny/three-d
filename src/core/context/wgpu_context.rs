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
    array_buffer: Option<wgpu::Buffer>,
    element_buffer: Option<wgpu::Buffer>,
    attributes: Vec<RecordedAttribute>,
    /// CPU staging for each `_Globals` uniform block, keyed by block binding.
    globals: HashMap<u32, Vec<u8>>,
    /// The currently active texture unit (set by `active_texture`).
    active_unit: u32,
    /// Texture views bound per texture unit (set by `bind_texture`).
    textures: HashMap<u32, wgpu::TextureView>,
    /// Maps a texture unit to the sampler binding it should be bound to (set when a sampler uniform
    /// is assigned its unit via `use_uniform`).
    unit_to_sampler_binding: HashMap<u32, u32>,
    render_states: RenderStates,
    write_mask: WriteMask,
    viewport: Option<Viewport>,
    scissor: Option<ScissorBox>,
}

/// The per-frame render pass state for the screen target, driving the lazy (re)begin described in
/// the plan: `clear` sets `pending_clear`, the first draw begins the pass, and a trailing clear is
/// flushed in [WgpuContext::end_render_pass].
struct FrameState {
    view: wgpu::TextureView,
    format: wgpu::TextureFormat,
    encoder: wgpu::CommandEncoder,
    pass: Option<wgpu::RenderPass<'static>>,
    pending_clear: Option<wgpu::Color>,
    /// The clear color accumulated by `clear_color` before the `clear` call commits it.
    staged_clear_color: wgpu::Color,
}

/// A hashable key identifying a unique [wgpu::RenderPipeline] configuration.
#[derive(Clone, PartialEq, Eq, Hash)]
struct PipelineKey {
    program: usize,
    color_format: wgpu::TextureFormat,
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
                    vlines.push(inject_prefix(
                        line,
                        &format!("layout(binding = {binding})"),
                    ));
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
                    flines.push(inject_prefix(
                        line,
                        &format!("layout(binding = {binding})"),
                    ));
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
    type Framebuffer = wgpu::TextureView;
    type Shader = wgpu::ShaderModule;
    type Program = WgpuProgram;
    type VertexArray = ();
    type UniformLocation = WgpuUniformLocation;

    fn program_cache(&self) -> &RwLock<HashMap<Vec<u8>, Program<Self>>> {
        &self.programs
    }

    fn vao(&self) -> Self::VertexArray {}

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
        // Recorder: remember which buffer is bound so `vertex_attrib_pointer_*` and the draw path
        // can pick it up.
        let mut state = self.draw_state.write().unwrap();
        match target {
            crate::context::ARRAY_BUFFER => state.array_buffer = buffer.cloned(),
            crate::context::ELEMENT_ARRAY_BUFFER => state.element_buffer = buffer.cloned(),
            _ => {}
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

    unsafe fn bind_texture(&self, _target: u32, texture: Option<&Self::Texture>) {
        // Recorder: bind the texture's default view to the currently active texture unit.
        let mut state = self.draw_state.write().unwrap();
        let unit = state.active_unit;
        match texture {
            Some(texture) => {
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                state.textures.insert(unit, view);
            }
            None => {
                state.textures.remove(&unit);
            }
        }
    }

    unsafe fn active_texture(&self, unit: u32) {
        // Recorder: `unit` is TEXTURE0 + index; store the zero-based index.
        self.draw_state.write().unwrap().active_unit = unit - crate::context::TEXTURE0;
    }

    fn set_parameters(
        &self,
        _target: u32,
        _min_filter: Interpolation,
        _mag_filter: Interpolation,
        _mipmap: Option<Mipmap>,
        _wrap_s: Wrapping,
        _wrap_t: Wrapping,
        _wrap_r: Option<Wrapping>,
    ) {
        todo!()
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

    unsafe fn generate_mipmap(&self, _target: u32) {
        todo!()
    }

    unsafe fn create_renderbuffer(&self) -> Result<Self::Renderbuffer, String> {
        todo!()
    }

    fn delete_renderbuffer(&self, _renderbuffer: &Self::Renderbuffer) {
        // No-op: wgpu resources are freed via RAII when the handle is dropped.
    }

    unsafe fn bind_renderbuffer(&self, _target: u32, _renderbuffer: Option<&Self::Renderbuffer>) {
        todo!()
    }

    unsafe fn renderbuffer_storage_multisample(
        &self,
        _target: u32,
        _samples: i32,
        _internal_format: u32,
        _width: i32,
        _height: i32,
    ) {
        todo!()
    }

    unsafe fn create_framebuffer(&self) -> Result<Self::Framebuffer, String> {
        todo!()
    }

    fn delete_framebuffer(&self, _framebuffer: &Self::Framebuffer) {
        // No-op: wgpu resources are freed via RAII when the handle is dropped.
    }

    unsafe fn bind_framebuffer(&self, _target: u32, _framebuffer: Option<&Self::Framebuffer>) {
        todo!()
    }

    unsafe fn draw_buffers(&self, _buffers: &[u32]) {
        todo!()
    }

    unsafe fn framebuffer_texture_2d(
        &self,
        _target: u32,
        _attachment: u32,
        _texture_target: u32,
        _texture: Option<&Self::Texture>,
        _level: i32,
    ) {
        todo!()
    }

    unsafe fn framebuffer_texture_layer(
        &self,
        _target: u32,
        _attachment: u32,
        _texture: Option<&Self::Texture>,
        _level: i32,
        _layer: i32,
    ) {
        todo!()
    }

    unsafe fn framebuffer_renderbuffer(
        &self,
        _target: u32,
        _attachment: u32,
        _renderbuffer_target: u32,
        _renderbuffer: Option<&Self::Renderbuffer>,
    ) {
        todo!()
    }

    unsafe fn read_pixels(
        &self,
        _x: i32,
        _y: i32,
        _width: i32,
        _height: i32,
        _format: u32,
        _gltype: u32,
        _pixels: &mut [u8],
    ) {
        todo!()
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
        todo!()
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

    unsafe fn bind_vertex_array(&self, vertex_array: Option<&Self::VertexArray>) {
        // Recorder: three-d calls `bind_vertex_array(None)` after a draw to tear down attributes, so
        // that is where we clear the recorded attributes for the next draw.
        if vertex_array.is_none() {
            self.draw_state.write().unwrap().attributes.clear();
        }
    }

    unsafe fn enable_vertex_attrib_array(&self, _index: u32) {}

    unsafe fn disable_vertex_attrib_array(&self, _index: u32) {}

    unsafe fn vertex_attrib_pointer_i32(
        &self,
        index: u32,
        size: i32,
        data_type: u32,
        _stride: i32,
        _offset: i32,
    ) {
        self.record_attribute(index, size, data_type, false);
    }

    unsafe fn vertex_attrib_pointer_f32(
        &self,
        index: u32,
        size: i32,
        data_type: u32,
        normalized: bool,
        _stride: i32,
        _offset: i32,
    ) {
        self.record_attribute(index, size, data_type, normalized);
    }

    unsafe fn vertex_attrib_divisor(&self, index: u32, divisor: u32) {
        // Recorder: a non-zero divisor marks the attribute as per-instance.
        let mut state = self.draw_state.write().unwrap();
        if let Some(attr) = state.attributes.iter_mut().find(|a| a.location == index) {
            attr.step_mode = if divisor == 0 {
                wgpu::VertexStepMode::Vertex
            } else {
                wgpu::VertexStepMode::Instance
            };
        }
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
        if let Some(frame) = self.frame.write().unwrap().as_mut() {
            frame.staged_clear_color = wgpu::Color {
                r: red as f64,
                g: green as f64,
                b: blue as f64,
                a: alpha as f64,
            };
        }
    }

    unsafe fn clear_depth_f32(&self, _depth: f32) {
        // The screen target has no depth attachment in the walking skeleton, so depth clears are
        // ignored for now.
    }

    unsafe fn clear(&self, _mask: u32) {
        // Commit the staged clear color: end any active pass and mark the clear pending so the next
        // draw (or `end_render_pass`) begins a pass with `LoadOp::Clear`.
        let mut guard = self.frame.write().unwrap();
        if let Some(frame) = guard.as_mut() {
            frame.pass = None;
            frame.pending_clear = Some(frame.staged_clear_color);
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
    pub fn start_render_pass(&self, surface_texture: wgpu::TextureView, format: wgpu::TextureFormat) {
        let encoder = self.device.create_command_encoder(&Default::default());
        *self.frame.write().unwrap() = Some(FrameState {
            view: surface_texture,
            format,
            encoder,
            pass: None,
            pending_clear: None,
            staged_clear_color: wgpu::Color::BLACK,
        });
    }

    ///
    /// Finishes the current frame: flushes a trailing clear that had no following draw, ends any
    /// active render pass, and submits the recorded commands.
    ///
    pub fn end_render_pass(&self) {
        let Some(mut frame) = self.frame.write().unwrap().take() else {
            return;
        };
        // A clear that was never followed by a draw still needs a pass to take effect.
        if frame.pass.is_none() && frame.pending_clear.is_some() {
            self.ensure_pass(&mut frame);
        }
        frame.pass = None;
        self.queue.submit([frame.encoder.finish()]);
    }

    /// Begins a render pass on the frame's encoder if one is not already active, using the pending
    /// clear as the load op (or `Load` to preserve existing contents).
    fn ensure_pass(&self, frame: &mut FrameState) {
        if frame.pass.is_some() {
            return;
        }
        let load = match frame.pending_clear.take() {
            Some(color) => wgpu::LoadOp::Clear(color),
            None => wgpu::LoadOp::Load,
        };
        let pass = frame
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &frame.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        frame.pass = Some(pass);
    }

    /// Records a vertex attribute referencing the currently bound array buffer.
    fn record_attribute(&self, index: u32, size: i32, data_type: u32, normalized: bool) {
        let mut state = self.draw_state.write().unwrap();
        let Some(buffer) = state.array_buffer.clone() else {
            return;
        };
        let format = gl_to_vertex_format(size, data_type, normalized);
        if let Some(attr) = state.attributes.iter_mut().find(|a| a.location == index) {
            attr.buffer = buffer;
            attr.format = format;
            attr.step_mode = wgpu::VertexStepMode::Vertex;
        } else {
            state.attributes.push(RecordedAttribute {
                location: index,
                buffer,
                format,
                step_mode: wgpu::VertexStepMode::Vertex,
            });
        }
    }

    /// Writes uniform bytes into the appropriate `_Globals` staging buffer, or records a sampler's
    /// texture unit -> binding mapping.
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
            Some(WgpuUniformLocation::Sampler { binding }) => {
                if bytes.len() >= 4 {
                    let unit = u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                    state.unit_to_sampler_binding.insert(unit, *binding);
                }
            }
            None => {}
        }
    }

    /// Builds (or fetches from cache) the render pipeline matching the current recorder state.
    fn get_or_create_pipeline(
        &self,
        program: &WgpuProgram,
        state: &DrawState,
        color_format: wgpu::TextureFormat,
    ) -> Arc<wgpu::RenderPipeline> {
        let (cull_mode, cull_id) = cull_to_wgpu(state.render_states.cull);
        let (blend, blend_id) = blend_to_wgpu(state.render_states.blend);
        let color_writes = write_mask_to_wgpu(state.write_mask);
        let write_bits = (state.write_mask.red as u8)
            | ((state.write_mask.green as u8) << 1)
            | ((state.write_mask.blue as u8) << 2)
            | ((state.write_mask.alpha as u8) << 3);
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
            color_format,
            cull: cull_id,
            blend: blend_id,
            write_mask: write_bits,
            attributes: attr_key,
        };
        if let Some(pipeline) = self.pipelines.read().unwrap().get(&key) {
            return pipeline.clone();
        }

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
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &program.fragment,
                    entry_point: Some("main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: color_format,
                        blend,
                        write_mask: color_writes,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
        let pipeline = Arc::new(pipeline);
        self.pipelines.write().unwrap().insert(key, pipeline.clone());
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
        let color_format = frame.format;

        let pipeline = self.get_or_create_pipeline(&program, &state, color_format);
        let bind_group = self.build_bind_group(&pipeline, &program, &state);

        self.ensure_pass(frame);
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
        let instance = wgpu::Instance::new(
            wgpu::InstanceDescriptor::new_without_display_handle_from_env(),
        );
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
            context.bind_buffer(crate::context::ARRAY_BUFFER, Some(&vbo));
            context.enable_vertex_attrib_array(loc);
            context.vertex_attrib_pointer_f32(loc, 3, crate::context::FLOAT, false, 0, 0);
            context.vertex_attrib_divisor(loc, 0);
            context.bind_buffer(crate::context::ARRAY_BUFFER, None);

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
            context.uniform_4_f32_slice(
                compiled.uniforms.get("surfaceColor"),
                &[1.0, 0.5, 0.2, 1.0],
            );
            context.uniform_1_u32_slice(compiled.uniforms.get("ColorMappingType"), &[1]);

            context.set_viewport(Viewport::new_at_origo(16, 16));
            context.set_render_states(RenderStates::default());

            // Draw + teardown (mirrors Program::draw_with).
            context.draw_arrays(crate::context::TRIANGLES, 0, 3);
            context.disable_vertex_attrib_array(loc);
            context.bind_vertex_array(None);
            context.use_program(None);
        }
        context.end_render_pass();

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
