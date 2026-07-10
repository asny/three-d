//!
//! Different types of buffers used for sending data (primarily geometry data) to the GPU.
//!
mod element_buffer;
use std::marker::PhantomData;

#[doc(inline)]
pub use element_buffer::*;

mod vertex_buffer;
#[doc(inline)]
pub use vertex_buffer::*;

mod instance_buffer;
#[doc(inline)]
pub use instance_buffer::*;

mod uniform_buffer;
#[doc(inline)]
pub use uniform_buffer::*;

use crate::core::*;
use data_type::*;

/// The basic data type used for each element in a [VertexBuffer] or [InstanceBuffer].
pub trait BufferDataType: DataType {}
impl BufferDataType for u8 {}
impl BufferDataType for u16 {}
impl BufferDataType for u32 {}
impl BufferDataType for i8 {}
impl BufferDataType for i16 {}
impl BufferDataType for i32 {}
impl BufferDataType for f16 {}
impl BufferDataType for f32 {}

impl<T: BufferDataType + PrimitiveDataType> BufferDataType for Vector2<T> {}
impl<T: BufferDataType + PrimitiveDataType> BufferDataType for Vector3<T> {}
impl<T: BufferDataType + PrimitiveDataType> BufferDataType for Vector4<T> {}
impl<T: BufferDataType + PrimitiveDataType> BufferDataType for [T; 2] {}
impl<T: BufferDataType + PrimitiveDataType> BufferDataType for [T; 3] {}
impl<T: BufferDataType + PrimitiveDataType> BufferDataType for [T; 4] {}

impl BufferDataType for Quat {}

struct Buffer<T: BufferDataType, C: Context> {
    context: C,
    id: C::Buffer,
    attribute_count: u32,
    _d: PhantomData<T>,
}

impl<T: BufferDataType, C: Context> Buffer<T, C> {
    pub fn new(context: &C) -> Self {
        Self {
            context: context.clone(),
            id: context.create_buffer(BufferTarget::Vertex, 0, false),
            attribute_count: 0,
            _d: PhantomData,
        }
    }

    pub fn new_with_data(context: &C, data: &[T]) -> Self {
        let mut buffer = Self::new(context);
        if !data.is_empty() {
            buffer.fill(data);
        }
        buffer
    }

    pub fn fill(&mut self, data: &[T]) {
        let bytes = to_byte_slice(data);
        let dynamic = self.attribute_count > 0;
        self.context.delete_buffer(&self.id);
        self.id = self
            .context
            .create_buffer(BufferTarget::Vertex, bytes.len() as u32, dynamic);
        self.context.write_buffer(&self.id, 0, bytes);
        self.attribute_count = data.len() as u32;
    }

    pub fn fill_subset(&mut self, offset: u32, data: &[T]) {
        self.context
            .write_buffer(&self.id, offset, to_byte_slice(data));
        self.attribute_count = (offset + data.len() as u32).max(self.attribute_count);
    }

    pub fn attribute_count(&self) -> u32 {
        self.attribute_count
    }

    pub(in crate::core) fn use_vertex_attribute(&self, location: u32) {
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

    pub(in crate::core) fn use_instance_attribute(&self, location: u32) {
        unsafe {
            self.context.use_instance_buffer(
                location,
                &self.id,
                T::data_type(),
                T::size(),
                T::normalized(),
            );
        }
    }
}

impl<T: BufferDataType, C: Context> Drop for Buffer<T, C> {
    fn drop(&mut self) {
        self.context.delete_buffer(&self.id);
    }
}
