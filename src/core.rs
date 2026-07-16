//!
//! Mid-level modular abstractions of common graphics concepts such as buffer, texture, program, render target and so on.
//! Can be combined with low-level calls in the [context](crate::context) module as well as high-level functionality in the [renderer](crate::renderer) module.
//!
#![allow(unsafe_code)]

#[cfg(feature = "gl")]
pub mod glow;

#[cfg(feature = "wgpu")]
pub mod wgpu;

// Re-export the graphics context abstraction (the [Context](crate::context::Context) trait and its
// backend-neutral helper types such as [ComponentType](crate::context::ComponentType),
// [TextureFormat](crate::context::TextureFormat) and [BufferTarget](crate::context::BufferTarget))
// so the core types can refer to them directly. This does not re-export the `glow`/`wgpu` extern
// crates.
pub use crate::context::*;

pub mod buffer;
pub use buffer::*;

pub mod texture;
pub use texture::*;

pub mod render_target;
pub use render_target::*;

mod uniform;
#[doc(inline)]
pub use uniform::*;

mod program;
#[doc(inline)]
pub use program::*;

pub mod prelude {

    //!
    //! Basic types used throughout this crate, mostly basic math.
    //!
    pub use three_d_asset::prelude::*;
}
pub use prelude::*;
pub use three_d_asset::Viewport;

/// A result for this crate.
use thiserror::Error;

///
/// Error in the [core](crate::core) module.
///
#[derive(Debug, Error)]
#[allow(missing_docs)]
pub enum CoreError {
    #[error("failed creating context with error: {0}")]
    ContextCreation(String),
    #[error("failed rendering with error: {0}")]
    ContextError(String),
    #[error("failed compiling {0} shader\n\nsource:\n{1}\n\nlog:\n{2}")]
    ShaderCompilation(String, String, String),
    #[error("failed to link shader program: {0}")]
    ShaderLink(String),
    #[error(
        "failed to compile a shader program, probably due to performance or memory constraints"
    )]
    ShaderCompilerError,
}

pub(crate) fn full_screen_draw<C: Context>(
    program: &Program<C>,
    render_states: RenderStates,
    viewport: Viewport,
) {
    program.draw_arrays(render_states, viewport, 3);
}

pub(crate) fn full_screen_vertex_shader_source() -> &'static str {
    "
        out vec2 uvs;
        out vec4 col;
        void main()
        {
            vec3 vertices[3] = vec3[3](
                vec3(-3.0, -1.0, 0.0),
                vec3(3.0, -1.0, 0.0),
                vec3(0.0, 2.0, 0.0)
            );

            vec3 position = vertices[gl_VertexID];

            uvs = 0.5 * position.xy + 0.5;
            col = vec4(1.0);
            gl_Position = vec4(position, 1.0);
        }
    "
}

mod data_type;
use data_type::DataType;
fn to_byte_slice<T: DataType>(data: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(data.as_ptr() as *const _, std::mem::size_of_val(data)) }
}

fn from_byte_slice<T: DataType>(data: &[u8]) -> &[T] {
    unsafe {
        let (_prefix, values, _suffix) = data.align_to::<T>();
        values
    }
}

fn format_from_data_type<T: DataType>() -> PixelFormat {
    match T::size() {
        1 => PixelFormat::R,
        2 => PixelFormat::Rg,
        3 => PixelFormat::Rgb,
        4 => PixelFormat::Rgba,
        _ => unreachable!(),
    }
}

fn flip_y<T: TextureDataType>(pixels: &mut [T], width: usize, height: usize) {
    for row in 0..height / 2 {
        for col in 0..width {
            let index0 = width * row + col;
            let index1 = width * (height - row - 1) + col;
            pixels.swap(index0, index1);
        }
    }
}
