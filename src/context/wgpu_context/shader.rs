use super::*;
use std::borrow::Cow;
use wgpu::naga;

/// The binding of the uniform block that contains all uniforms which are not part of a user-defined block.
pub(super) const GLOBALS_BINDING: u32 = 0;

const HEADER: &str = "#version 460
#define gl_VertexID int(gl_VertexIndex)
#define gl_InstanceID int(gl_InstanceIndex)
";

// The clip space of OpenGL has a depth range of [-1, 1] while it is [0, 1] here. Also, flipping y means
// that the first row of a texture is the bottom row both when it is uploaded and when it is rendered to,
// just as in OpenGL.
const VERTEX_MAIN: &str = "
void main() {
    three_d_main();
    gl_Position.y = -gl_Position.y;
    gl_Position.z = 0.5 * (gl_Position.z + gl_Position.w);
}
";

const FRAGMENT_MAIN: &str = "
void main() {
    three_d_main();
}
";

// Not supported by all of the naga backends.
const INVERSE: &str = "
mat2 three_d_inverse(mat2 m) {
    return mat2(m[1][1], -m[0][1], -m[1][0], m[0][0]) / (m[0][0] * m[1][1] - m[1][0] * m[0][1]);
}
mat3 three_d_inverse(mat3 m) {
    vec3 a = cross(m[1], m[2]);
    vec3 b = cross(m[2], m[0]);
    vec3 c = cross(m[0], m[1]);
    return transpose(mat3(a, b, c)) / dot(m[0], a);
}
mat4 three_d_inverse(mat4 m) {
    vec3 a = m[0].xyz;
    vec3 b = m[1].xyz;
    vec3 c = m[2].xyz;
    vec3 d = m[3].xyz;
    float x = m[0].w;
    float y = m[1].w;
    float z = m[2].w;
    float w = m[3].w;
    vec3 s = cross(a, b);
    vec3 t = cross(c, d);
    vec3 u = a * y - b * x;
    vec3 v = c * w - d * z;
    float inv_det = 1.0 / (dot(s, v) + dot(t, u));
    s *= inv_det;
    t *= inv_det;
    u *= inv_det;
    v *= inv_det;
    vec3 r0 = cross(b, v) + t * y;
    vec3 r1 = cross(v, a) - t * x;
    vec3 r2 = cross(d, u) + s * w;
    vec3 r3 = cross(u, c) - s * z;
    return mat4(
        vec4(r0.x, r1.x, r2.x, r3.x),
        vec4(r0.y, r1.y, r2.y, r3.y),
        vec4(r0.z, r1.z, r2.z, r3.z),
        vec4(-dot(b, t), dot(a, t), -dot(d, s), dot(c, s)));
}
";

/// The builtin functions that take a sampler as the first argument.
const TEXTURE_FUNCTIONS: &[&str] = &[
    "texture",
    "textureLod",
    "textureGrad",
    "textureOffset",
    "textureLodOffset",
    "textureGradOffset",
    "textureProj",
    "textureProjLod",
    "textureProjGrad",
    "textureSize",
    "texelFetch",
    "texelFetchOffset",
];

pub(super) struct Shader {
    pub vertex: wgpu::ShaderSource<'static>,
    pub fragment: wgpu::ShaderSource<'static>,
    pub attributes: HashMap<String, u32>,
    pub uniforms: HashMap<String, WgpuUniformLocation>,
    pub uniform_blocks: HashMap<String, u32>,
    /// The size in bytes of the uniform block at [GLOBALS_BINDING].
    pub globals_size: u32,
    /// The binding, which is also the first of the two bindings of a texture and its sampler, and the dimension of each used texture.
    pub textures: Vec<(u32, wgpu::TextureViewDimension)>,
    pub output_locations: HashSet<u32>,
}

///
/// Compiles GLSL ES 3.0/GLSL 3.3 shaders with the naga GLSL front end which only supports Vulkan style GLSL. Therefore:
/// - All uniforms, except textures, are moved into one uniform block shared between the two stages.
/// - Combined textures and samplers are separated.
/// - Explicit bindings and locations are added.
///
pub(super) fn compile(vertex_source: &str, fragment_source: &str) -> Result<Shader, CoreError> {
    let error = |stage: &str, source: &str, log: String| {
        CoreError::ShaderCompilation(stage.to_string(), source.to_string(), log)
    };
    let mut translator = Translator {
        next_binding: GLOBALS_BINDING + 1,
        ..Default::default()
    };
    let vertex = translator
        .translate(vertex_source, naga::ShaderStage::Vertex)
        .map_err(|log| error("vertex", vertex_source, log))?;
    let fragment = translator
        .translate(fragment_source, naga::ShaderStage::Fragment)
        .map_err(|log| error("fragment", fragment_source, log))?;

    let vertex_source = translator.finish(&vertex, VERTEX_MAIN);
    let (vertex_module, vertex_info) = parse(&vertex_source, naga::ShaderStage::Vertex)
        .map_err(|log| error("vertex", &vertex_source, log))?;
    let fragment_source = translator.finish(&fragment, FRAGMENT_MAIN);
    let (fragment_module, fragment_info) = parse(&fragment_source, naga::ShaderStage::Fragment)
        .map_err(|log| error("fragment", &fragment_source, log))?;

    let mut uniforms = HashMap::new();
    let mut globals_size = 0;
    if let Some((_, variable)) = global_variable(&vertex_module, GLOBALS_BINDING) {
        let naga::TypeInner::Struct { members, span } = &vertex_module.types[variable.ty].inner
        else {
            unreachable!()
        };
        globals_size = *span;
        for (global, member) in translator.globals.iter().zip(members) {
            uniforms.insert(
                global.name.clone(),
                WgpuUniformLocation::Value {
                    offset: member.offset,
                    size: vertex_module.types[member.ty]
                        .inner
                        .size(vertex_module.to_ctx()),
                },
            );
        }
    }

    let mut textures = Vec::new();
    for texture in translator.textures {
        let used = [
            (&vertex_module, &vertex_info),
            (&fragment_module, &fragment_info),
        ]
        .into_iter()
        .any(|(module, info)| {
            global_variable(module, texture.binding)
                .is_some_and(|(handle, _)| !info.get_entry_point(0)[handle].is_empty())
        });
        if used {
            let dimension = match texture.ty.as_str() {
                "sampler2DArray" => wgpu::TextureViewDimension::D2Array,
                "sampler3D" => wgpu::TextureViewDimension::D3,
                "samplerCube" => wgpu::TextureViewDimension::Cube,
                _ => wgpu::TextureViewDimension::D2,
            };
            textures.push((texture.binding, dimension));
            uniforms.insert(
                texture.name,
                WgpuUniformLocation::Texture {
                    binding: texture.binding,
                },
            );
        }
    }

    Ok(Shader {
        vertex: shader_source(vertex_module, &vertex_info),
        fragment: shader_source(fragment_module, &fragment_info),
        attributes: vertex.inputs,
        uniforms,
        uniform_blocks: translator.uniform_blocks,
        globals_size,
        textures,
        output_locations: fragment.outputs.into_values().collect(),
    })
}

fn shader_source(
    module: naga::Module,
    info: &naga::valid::ModuleInfo,
) -> wgpu::ShaderSource<'static> {
    if cfg!(target_arch = "wasm32") {
        // Browsers only allow sampling a texture in non-uniform control flow, as is possible in OpenGL, if this check is turned off
        let flags = naga::back::wgsl::WriterFlags::empty();
        let source = naga::back::wgsl::write_string(&module, info, flags).unwrap();
        wgpu::ShaderSource::Wgsl(
            format!("diagnostic(off, derivative_uniformity);\n{source}").into(),
        )
    } else {
        wgpu::ShaderSource::Naga(Cow::Owned(module))
    }
}

fn global_variable(
    module: &naga::Module,
    binding: u32,
) -> Option<(naga::Handle<naga::GlobalVariable>, &naga::GlobalVariable)> {
    module.global_variables.iter().find(|(_, variable)| {
        variable
            .binding
            .is_some_and(|resource| resource.binding == binding)
    })
}

fn parse(
    source: &str,
    stage: naga::ShaderStage,
) -> Result<(naga::Module, naga::valid::ModuleInfo), String> {
    let module = naga::front::glsl::Frontend::default()
        .parse(&naga::front::glsl::Options::from(stage), source)
        .map_err(|e| e.emit_to_string(source))?;
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::default(),
    )
    .validate(&module)
    .map_err(|e| e.emit_to_string(source))?;
    Ok((module, info))
}

struct Global {
    name: String,
    ty: String,
    array: String,
}

impl Global {
    /// Returns the type to use in the uniform block and how to convert it, if this type cannot be part of a uniform block.
    fn storage(&self) -> Option<(&'static str, String)> {
        let name = format!("{}_value", self.name);
        match self.ty.as_str() {
            "bool" => Some(("int", format!("({name} != 0)"))),
            "mat2" => Some(("vec4", format!("mat2({name}.xy, {name}.zw)"))),
            _ => None,
        }
    }

    /// Returns the element type to use in the uniform block and which components of it to use,
    /// if this is an array where the size of the elements is not a multiple of 16 bytes.
    fn array_storage(&self) -> Option<(&'static str, &'static str)> {
        if self.array.is_empty() {
            return None;
        }
        match self.ty.as_str() {
            "float" => Some(("vec4", ".x")),
            "vec2" => Some(("vec4", ".xy")),
            "int" => Some(("ivec4", ".x")),
            "ivec2" => Some(("ivec4", ".xy")),
            "uint" => Some(("uvec4", ".x")),
            "uvec2" => Some(("uvec4", ".xy")),
            _ => None,
        }
    }
}

/// A variable that cannot be used in the same way as in the original source.
#[derive(Clone)]
enum Variable {
    /// A sampler with the given type.
    Sampler(String),
    /// An array where only the given components of each element are used.
    PaddedArray(&'static str),
}

/// The variables in scope that have to be replaced.
type Variables = HashMap<String, Variable>;

struct Texture {
    name: String,
    ty: String,
    binding: u32,
}

/// The translated source code of one of the shader stages.
#[derive(Default)]
struct Stage {
    source: String,
    globals: HashSet<String>,
    inputs: HashMap<String, u32>,
    outputs: HashMap<String, u32>,
}

/// The resources shared between the shader stages.
#[derive(Default)]
struct Translator {
    globals: Vec<Global>,
    textures: Vec<Texture>,
    uniform_blocks: HashMap<String, u32>,
    next_binding: u32,
    varyings: HashMap<String, u32>,
}

impl Translator {
    fn translate(&mut self, source: &str, stage: naga::ShaderStage) -> Result<Stage, String> {
        let source = preprocess(source)?;
        let tokens = tokenize(&source);
        let mut output = Stage::default();
        let mut variables = Variables::new();
        let mut i = 0;
        while i < tokens.len() {
            if tokens[i].starts_with('#') {
                write_expression(&mut output.source, &tokens[i][..], &variables);
                i += 1;
                continue;
            }
            let start = i;
            while i < tokens.len() && !matches!(tokens[i], ";" | "{") && !tokens[i].starts_with('#')
            {
                i += 1;
            }
            let statement = &tokens[start..i];
            let words = statement
                .iter()
                .copied()
                .filter(|t| !t.trim().is_empty())
                .collect::<Vec<_>>();
            if i == tokens.len() || tokens[i].starts_with('#') {
                write_tokens(&mut output.source, statement, &variables);
            } else if tokens[i] == ";" {
                i += 1;
                if words.first() == Some(&"precision") {
                    continue;
                }
                if let Some(declaration) = Declaration::parse(&words) {
                    self.translate_declaration(declaration, stage, &mut output, &mut variables);
                } else {
                    write_tokens(&mut output.source, statement, &variables);
                    output.source.push(';');
                }
            } else {
                let body = i;
                let mut depth = 0;
                while i < tokens.len() {
                    match tokens[i] {
                        "{" => depth += 1,
                        "}" => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                    if depth == 0 {
                        break;
                    }
                }
                if words.contains(&"uniform") {
                    let name = words[words.len() - 1].to_string();
                    let binding = *self.uniform_blocks.entry(name.clone()).or_insert_with(|| {
                        self.next_binding += 1;
                        self.next_binding - 1
                    });
                    output.source.push_str(&format!(
                        "\nlayout(std140, set = 0, binding = {binding}) uniform {name} "
                    ));
                    write_tokens(&mut output.source, &tokens[body..i], &variables);
                } else {
                    let mut variables = variables.clone();
                    for parameter in words.windows(2) {
                        if parameter[0].starts_with("sampler") {
                            variables.insert(
                                parameter[1].to_string(),
                                Variable::Sampler(parameter[0].to_string()),
                            );
                        }
                    }
                    write_tokens(&mut output.source, &tokens[start..i], &variables);
                }
            }
        }
        Ok(output)
    }

    fn translate_declaration(
        &mut self,
        declaration: Declaration<'_>,
        stage: naga::ShaderStage,
        output: &mut Stage,
        variables: &mut Variables,
    ) {
        let Declaration {
            storage,
            location,
            qualifiers,
            ty,
            names,
        } = declaration;
        for (name, array) in names {
            match storage {
                Storage::Uniform if ty.starts_with("sampler") => {
                    let binding =
                        if let Some(texture) = self.textures.iter().find(|t| t.name == name) {
                            texture.binding
                        } else {
                            self.next_binding += 2;
                            self.textures.push(Texture {
                                name: name.clone(),
                                ty: ty.to_string(),
                                binding: self.next_binding - 2,
                            });
                            self.next_binding - 2
                        };
                    variables.insert(name.clone(), Variable::Sampler(ty.to_string()));
                    let texture_type = texture_type(ty);
                    output.source.push_str(&format!(
                        "\nlayout(set = 0, binding = {binding}) uniform {texture_type} {name}_texture;\n\
                        layout(set = 0, binding = {}) uniform sampler {name}_sampler;\n",
                        binding + 1
                    ));
                }
                Storage::Uniform => {
                    let global = Global {
                        name: name.clone(),
                        ty: ty.to_string(),
                        array,
                    };
                    if let Some((_, components)) = global.array_storage() {
                        variables.insert(name.clone(), Variable::PaddedArray(components));
                    }
                    if !self.globals.iter().any(|g| g.name == name) {
                        self.globals.push(global);
                    }
                    output.globals.insert(name);
                }
                Storage::In | Storage::Out => {
                    let is_input = storage == Storage::In;
                    let locations = match (stage, is_input) {
                        (naga::ShaderStage::Vertex, true) => &mut output.inputs,
                        (naga::ShaderStage::Fragment, false) => &mut output.outputs,
                        _ => &mut self.varyings,
                    };
                    let next_location = locations.values().map(|l| l + 1).max().unwrap_or(0);
                    let location = *locations
                        .entry(name.clone())
                        .or_insert(location.unwrap_or(next_location));
                    let direction = if is_input { "in" } else { "out" };
                    output.source.push_str(&format!(
                        "\nlayout(location = {location}) {qualifiers}{direction} {ty} {name}{array};\n"
                    ));
                }
            }
        }
    }

    /// Adds the shared uniform block and everything else needed to compile the given stage.
    fn finish(&self, stage: &Stage, main: &str) -> String {
        let mut source = HEADER.to_string();
        if !self.globals.is_empty() {
            source.push_str(&format!(
                "layout(std140, set = 0, binding = {GLOBALS_BINDING}) uniform ThreeDGlobals {{\n"
            ));
            let mut defines = String::new();
            for global in &self.globals {
                let Global { name, ty, array } = global;
                // Avoid name clashes with uniforms that are only declared in the other stage
                let prefix = if stage.globals.contains(name) {
                    ""
                } else {
                    "three_d_unused_"
                };
                if let Some((ty, define)) = global.storage() {
                    source.push_str(&format!("    {ty} {prefix}{name}_value;\n"));
                    if prefix.is_empty() {
                        defines.push_str(&format!("#define {name} {define}\n"));
                    }
                } else if let Some((ty, _)) = global.array_storage() {
                    source.push_str(&format!("    {ty} {prefix}{name}{array};\n"));
                } else {
                    source.push_str(&format!("    {ty} {prefix}{name}{array};\n"));
                }
            }
            source.push_str("};\n");
            source.push_str(&defines);
        }
        if stage.source.contains("three_d_inverse") {
            source.push_str(INVERSE);
        }
        source.push_str(&stage.source);
        source.push_str(main);
        source
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Storage {
    Uniform,
    In,
    Out,
}

/// A global `uniform`, `in` or `out` declaration of one or more variables.
struct Declaration<'a> {
    storage: Storage,
    location: Option<u32>,
    qualifiers: String,
    ty: &'a str,
    /// The name and array suffix of each variable.
    names: Vec<(String, String)>,
}

impl<'a> Declaration<'a> {
    fn parse(words: &[&'a str]) -> Option<Self> {
        let mut words = words;
        let mut location = None;
        if words.first() == Some(&"layout") {
            let end = words.iter().position(|w| *w == ")")?;
            let layout = &words[2..end];
            if let Some(i) = layout.iter().position(|w| *w == "location") {
                location = layout.get(i + 2)?.parse().ok();
            }
            words = &words[end + 1..];
        }
        let i = words
            .iter()
            .position(|w| matches!(*w, "uniform" | "in" | "out"))?;
        let storage = match words[i] {
            "uniform" => Storage::Uniform,
            "in" => Storage::In,
            _ => Storage::Out,
        };
        if words[..i].contains(&"(") {
            // A function declaration
            return None;
        }
        let qualifiers = words[..i].iter().map(|w| format!("{w} ")).collect();
        let ty = words.get(i + 1)?;
        let mut rest = &words[i + 2..];
        let mut type_array = String::new();
        if rest.first() == Some(&"[") {
            let end = rest.iter().position(|w| *w == "]")?;
            type_array = rest[..=end].concat();
            rest = &rest[end + 1..];
        }
        let names = rest
            .split(|w| *w == ",")
            .map(|variable| {
                let end = variable
                    .iter()
                    .position(|w| *w == "=")
                    .unwrap_or(variable.len());
                let name = variable.first()?.to_string();
                Some((name, type_array.clone() + &variable[1..end].concat()))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            storage,
            location,
            qualifiers,
            ty,
            names,
        })
    }
}

fn texture_type(sampler_type: &str) -> String {
    sampler_type.replacen("sampler", "texture", 1)
}

fn write_expression(output: &mut String, source: &str, variables: &Variables) {
    write_tokens(output, &split(source), variables);
}

/// Writes the tokens while replacing the given variables.
fn write_tokens(output: &mut String, tokens: &[&str], variables: &Variables) {
    // The name of the function for each parenthesis that is not closed yet
    let mut calls = Vec::new();
    // What to write after each bracket that is not closed yet
    let mut brackets = Vec::new();
    let mut previous = "";
    for token in tokens {
        let token = *token;
        match (token, variables.get(token)) {
            (_, Some(Variable::Sampler(ty))) => {
                if previous == ty {
                    output.push_str(&format!("{token}_texture, sampler {token}_sampler"));
                } else if calls.last().is_some_and(|f| TEXTURE_FUNCTIONS.contains(f)) {
                    output.push_str(&format!("{ty}({token}_texture, {token}_sampler)"));
                } else {
                    output.push_str(&format!("{token}_texture, {token}_sampler"));
                }
            }
            ("main", _) => output.push_str("three_d_main"),
            ("inverse", _) => output.push_str("three_d_inverse"),
            _ if token.starts_with("sampler") => output.push_str(&texture_type(token)),
            _ => output.push_str(token),
        }
        match token {
            "(" => calls.push(previous),
            ")" => {
                calls.pop();
            }
            "[" => brackets.push(match variables.get(previous) {
                Some(Variable::PaddedArray(components)) => components,
                _ => "",
            }),
            "]" => output.push_str(brackets.pop().unwrap_or_default()),
            _ => {}
        }
        if !token.trim().is_empty() {
            previous = token;
        }
    }
}

/// Removes comments and precision qualifiers and evaluates the conditional directives, all other directives are kept.
fn preprocess(source: &str) -> Result<String, String> {
    let mut output = String::new();
    let mut defines = HashSet::new();
    // Whether or not the current branch is active and whether any of the branches so far has been active for each nested conditional
    let mut conditionals: Vec<(bool, bool)> = Vec::new();
    for line in remove_comments(source).replace("\\\n", " ").lines() {
        let active = conditionals.iter().all(|(active, _)| *active);
        let Some(directive) = line.trim().strip_prefix('#') else {
            if active {
                output.push_str(line);
                output.push('\n');
            }
            continue;
        };
        let directive = directive.trim();
        let (keyword, argument) = directive
            .split_once(|c: char| !c.is_alphanumeric())
            .unwrap_or((directive, ""));
        let argument = argument.trim();
        let name = argument
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .next()
            .unwrap_or_default();
        match keyword {
            "ifdef" => conditionals.push((defines.contains(name), defines.contains(name))),
            "ifndef" => conditionals.push((!defines.contains(name), !defines.contains(name))),
            "if" => {
                let condition = evaluate(argument, &defines)?;
                conditionals.push((condition, condition));
            }
            "elif" => {
                let condition = evaluate(argument, &defines)?;
                let last = conditionals.last_mut().ok_or("#elif without #if")?;
                *last = (condition && !last.1, condition || last.1);
            }
            "else" => {
                let last = conditionals.last_mut().ok_or("#else without #if")?;
                *last = (!last.1, true);
            }
            "endif" => {
                conditionals.pop().ok_or("#endif without #if")?;
            }
            "version" | "extension" => {}
            _ if active => {
                if keyword == "define" {
                    defines.insert(name.to_string());
                } else if keyword == "undef" {
                    defines.remove(name);
                }
                output.push_str(&format!("#{directive}\n"));
            }
            _ => {}
        }
    }
    Ok(output)
}

fn evaluate(condition: &str, defines: &HashSet<String>) -> Result<bool, String> {
    let (condition, negate) = match condition.strip_prefix('!') {
        Some(condition) => (condition.trim(), true),
        None => (condition, false),
    };
    let value = match condition {
        "0" => false,
        "1" => true,
        _ => {
            let name = condition
                .strip_prefix("defined")
                .map(|name| name.trim_matches(|c: char| c.is_whitespace() || "()".contains(c)))
                .filter(|name| name.chars().all(|c| c.is_alphanumeric() || c == '_'))
                .ok_or_else(|| {
                    format!("the condition `{condition}` is not supported by the wgpu backend")
                })?;
            defines.contains(name)
        }
    };
    Ok(value != negate)
}

fn remove_comments(source: &str) -> String {
    let mut output = String::new();
    let mut rest = source;
    while let Some(start) = rest.find("//").into_iter().chain(rest.find("/*")).min() {
        output.push_str(&rest[..start]);
        let comment = &rest[start..];
        let end = if comment.starts_with("//") {
            comment.find('\n')
        } else {
            output.push(' ');
            comment.find("*/").map(|end| end + 2)
        };
        rest = &comment[end.unwrap_or(comment.len())..];
    }
    output.push_str(rest);
    output
}

/// Splits the source code into tokens where each directive is one token.
fn tokenize(source: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    for line in source.split_inclusive('\n') {
        if line.starts_with('#') {
            tokens.push(line);
        } else {
            tokens.extend(split(line));
        }
    }
    tokens.retain(|t| !matches!(*t, "highp" | "mediump" | "lowp"));
    tokens
}

/// Splits the source code into words, numbers and single characters.
fn split(source: &str) -> Vec<&str> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut tokens = Vec::new();
    let mut rest = source;
    while let Some(first) = rest.chars().next() {
        let end = if first.is_ascii_digit() {
            rest.find(|c| !is_word(c) && c != '.').unwrap_or(rest.len())
        } else if is_word(first) {
            rest.find(|c| !is_word(c)).unwrap_or(rest.len())
        } else {
            first.len_utf8()
        };
        tokens.push(&rest[..end]);
        rest = &rest[end..];
    }
    tokens
}
