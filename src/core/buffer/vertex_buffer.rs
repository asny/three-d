use std::marker::PhantomData;

use crate::core::*;

///
/// A buffer containing per vertex data, for example positions, normals, uv coordinates or colors.
/// To send this data to a shader, use the [Program::use_vertex_attribute] method.
///
pub struct VertexBuffer<T: BufferDataType> {
    context: Context,
    id: crate::context::Buffer,
    attribute_count: u32,
    _d: PhantomData<T>,
}

impl<T: BufferDataType> VertexBuffer<T> {
    ///
    /// Creates a new empty vertex buffer.
    ///
    pub fn new(context: &Context) -> Self {
        Self {
            context: context.clone(),
            id: context.create_buffer(BufferTarget::Vertex, 0, false),
            attribute_count: 0,
            _d: PhantomData,
        }
    }

    ///
    /// Creates a new vertex buffer and fills it with the given data. The data should be in the same format as specified in the shader.
    /// As an example, if specified as `vec3` in the shader it needs to be specified as an array of `Vector3<T>` where `T` is a primitive type that implements [BufferDataType], for example can be f16 or f32.
    ///
    pub fn new_with_data(context: &Context, data: &[T]) -> Self {
        let mut buffer = Self::new(context);
        if !data.is_empty() {
            buffer.fill(data);
        }
        buffer
    }

    ///
    /// Fills the vertex buffer with the given data. The data should be in the same format as specified in the shader.
    /// As an example, if specified as `vec3` in the shader it needs to be specified as an array of `Vector3<T>` where `T` is a primitive type that implements [BufferDataType], for example can be f16 or f32.
    /// This function will resize the buffer to have the same size as the data, if that is not desired, use [fill_subset](Self::fill_subset) instead.
    ///
    pub fn fill(&mut self, data: &[T]) {
        let bytes = to_byte_slice(data);
        let dynamic = self.attribute_count > 0;
        self.context.delete_buffer(&self.id);
        self.id = self
            .context
            .create_buffer(BufferTarget::Vertex, bytes.len() as u32, dynamic);
        self.context
            .write_buffer(BufferTarget::Vertex, &self.id, 0, bytes);
        self.attribute_count = data.len() as u32;
    }

    ///
    /// Fills the vertex buffer with the given data starting at the given offset, which is the number of values to skip.
    /// This will increase the size of the buffer if there's not enough room. Otherwise, the size will remain unchanged.
    ///
    pub fn fill_subset(&mut self, offset: u32, data: &[T]) {
        let offset_bytes = offset * std::mem::size_of::<T>() as u32;
        self.context.write_buffer(
            BufferTarget::Vertex,
            &self.id,
            offset_bytes,
            to_byte_slice(data),
        );
        self.attribute_count = (offset + data.len() as u32).max(self.attribute_count);
    }

    ///
    /// The number of values in the buffer.
    ///
    pub fn count(&self) -> u32 {
        self.attribute_count * T::size()
    }

    ///
    /// The number of vertex attributes in the buffer.
    ///
    pub fn vertex_count(&self) -> u32 {
        self.attribute_count
    }

    pub(in crate::core) fn use_at_location(&self, location: u32) {
        unsafe {
            self.context.use_vertex_buffer(
                location,
                &self.id,
                T::data_type(),
                T::size(),
                T::normalized(),
            );
        }
    }
}

impl<T: BufferDataType> Drop for VertexBuffer<T> {
    fn drop(&mut self) {
        self.context.delete_buffer(&self.id);
    }
}
