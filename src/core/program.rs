use crate::core::*;
use std::collections::HashMap;
use std::sync::RwLock;

///
/// A shader program consisting of a programmable vertex shader followed by a programmable fragment shader.
/// Functionality includes transferring per vertex data to the vertex shader (see the use_attribute functionality)
/// and transferring uniform data to both shader stages (see the use_uniform and use_texture functionality)
/// and execute the shader program (see the draw functionality).
///
pub struct Program<C: Context> {
    context: C,
    id: C::Program,
    attributes: HashMap<String, u32>,
    textures: RwLock<HashMap<String, u32>>,
    uniforms: HashMap<String, C::UniformLocation>,
    uniform_blocks: RwLock<HashMap<String, (u32, u32)>>,
}

impl<C: Context> Program<C> {
    ///
    /// Creates a new shader program from the given vertex and fragment glsl shader source.
    ///
    pub fn from_source(
        context: &C,
        vertex_shader_source: &str,
        fragment_shader_source: &str,
    ) -> Result<Self, CoreError> {
        let CompiledProgram {
            program,
            attributes,
            uniforms,
        } = context.create_program(vertex_shader_source, fragment_shader_source)?;

        Ok(Program {
            context: context.clone(),
            id: program,
            attributes,
            uniforms,
            uniform_blocks: RwLock::new(HashMap::new()),
            textures: RwLock::new(HashMap::new()),
        })
    }

    ///
    /// Send the given uniform data to this shader program and associate it with the given named variable.
    /// The glsl shader variable must be of type `uniform int` if the data is an integer, `uniform vec2` if it is of type [Vec2] etc.
    /// The uniform variable is uniformly available across all processing of vertices and fragments.
    ///
    /// # Panic
    /// Will panic if the uniform is not defined or not used in the shader code.
    /// In the latter case the variable is removed by the shader compiler.
    ///
    pub fn use_uniform<T: UniformDataType>(&self, name: &str, data: T) {
        let location = self.get_uniform_location(name);
        T::send_uniform(&self.context, location, &[data]);
        self.unuse_program();
    }

    ///
    /// Calls [Self::use_uniform] if [Self::requires_uniform] returns true.
    ///
    pub fn use_uniform_if_required<T: UniformDataType>(&self, name: &str, data: T) {
        if self.requires_uniform(name) {
            self.use_uniform(name, data);
        }
    }

    ///
    /// Send the given array of uniform data to this shader program and associate it with the given named variable.
    /// The glsl shader variable must be of same type and length as the data, so if the data is an array of three [Vec2], the variable must be `uniform vec2[3]`.
    /// The uniform variable is uniformly available across all processing of vertices and fragments.
    ///
    /// # Panic
    /// Will panic if the uniform is not defined in the shader code or not used.
    /// In the latter case the variable is removed by the shader compiler.
    ///
    pub fn use_uniform_array<T: UniformDataType>(&self, name: &str, data: &[T]) {
        let location = self.get_uniform_location(name);
        T::send_uniform(&self.context, location, data);
        self.unuse_program();
    }

    fn get_uniform_location(&self, name: &str) -> &C::UniformLocation {
        self.use_program();
        self.uniforms.get(name).unwrap_or_else(|| {
            panic!(
                "the uniform {} is sent to the shader but not defined or never used",
                name
            )
        })
    }

    ///
    /// Use the given [Texture2D] in this shader program and associate it with the given named variable.
    /// The glsl shader variable must be of type `uniform sampler2D` and can only be accessed in the fragment shader.
    ///
    /// # Panic
    /// Will panic if the texture is not defined in the shader code or not used.
    /// In the latter case the variable is removed by the shader compiler.
    ///
    pub fn use_texture(&self, name: &str, texture: &Texture2D<C>) {
        let unit = self.assign_texture_unit(name);
        let location = self.get_uniform_location(name);
        texture.use_as_uniform(location, unit);
        self.unuse_program();
    }

    ///
    /// Use the given [DepthTexture2D] in this shader program and associate it with the given named variable.
    /// The glsl shader variable must be of type `uniform sampler2D` and can only be accessed in the fragment shader.
    ///
    /// # Panic
    /// Will panic if the texture is not defined in the shader code or not used.
    /// In the latter case the variable is removed by the shader compiler.
    ///
    pub fn use_depth_texture(&self, name: &str, texture: &DepthTexture2D<C>) {
        let unit = self.assign_texture_unit(name);
        let location = self.get_uniform_location(name);
        texture.use_as_uniform(location, unit);
        self.unuse_program();
    }

    ///
    /// Use the given texture array in this shader program and associate it with the given named variable.
    /// The glsl shader variable must be of type `uniform sampler2DArray` and can only be accessed in the fragment shader.
    ///
    /// # Panic
    /// Will panic if the texture is not defined in the shader code or not used.
    /// In the latter case the variable is removed by the shader compiler.
    ///
    pub fn use_texture_array(&self, name: &str, texture: &Texture2DArray<C>) {
        let unit = self.assign_texture_unit(name);
        let location = self.get_uniform_location(name);
        texture.use_as_uniform(location, unit);
        self.unuse_program();
    }

    ///
    /// Use the given texture array in this shader program and associate it with the given named variable.
    /// The glsl shader variable must be of type `uniform sampler2DArray` and can only be accessed in the fragment shader.
    ///
    /// # Panic
    /// Will panic if the texture is not defined in the shader code or not used.
    /// In the latter case the variable is removed by the shader compiler.
    ///
    pub fn use_depth_texture_array(&self, name: &str, texture: &DepthTexture2DArray<C>) {
        let unit = self.assign_texture_unit(name);
        let location = self.get_uniform_location(name);
        texture.use_as_uniform(location, unit);
        self.unuse_program();
    }

    ///
    /// Use the given texture cube map in this shader program and associate it with the given named variable.
    /// The glsl shader variable must be of type `uniform samplerCube` and can only be accessed in the fragment shader.
    ///
    /// # Panic
    /// Will panic if the texture is not defined in the shader code or not used.
    /// In the latter case the variable is removed by the shader compiler.
    ///
    pub fn use_texture_cube(&self, name: &str, texture: &TextureCubeMap<C>) {
        let unit = self.assign_texture_unit(name);
        let location = self.get_uniform_location(name);
        texture.use_as_uniform(location, unit);
        self.unuse_program();
    }

    ///
    /// Use the given texture cube map in this shader program and associate it with the given named variable.
    /// The glsl shader variable must be of type `uniform samplerCube` and can only be accessed in the fragment shader.
    ///
    /// # Panic
    /// Will panic if the texture is not defined in the shader code or not used.
    /// In the latter case the variable is removed by the shader compiler.
    ///
    pub fn use_depth_texture_cube(&self, name: &str, texture: &DepthTextureCubeMap<C>) {
        let unit = self.assign_texture_unit(name);
        let location = self.get_uniform_location(name);
        texture.use_as_uniform(location, unit);
        self.unuse_program();
    }

    ///
    /// Use the given 3D texture in this shader program and associate it with the given named variable.
    /// The glsl shader variable must be of type `uniform sampler3D` and can only be accessed in the fragment shader.
    ///
    /// # Panic
    /// Will panic if the texture is not defined in the shader code or not used.
    /// In the latter case the variable is removed by the shader compiler.
    ///
    pub fn use_texture_3d(&self, name: &str, texture: &Texture3D<C>) {
        let unit = self.assign_texture_unit(name);
        let location = self.get_uniform_location(name);
        texture.use_as_uniform(location, unit);
        self.unuse_program();
    }

    ///
    /// Use this function if you want to use a texture which was created using low-level context calls and not using the functionality in the [texture] module.
    /// This function is only needed in special cases for example if you have a special source of texture data.
    ///
    #[deprecated = "Instead, create normal textures, eg. Texture2D, using the new_unchecked() methods, eg. Texture2D::new_unchecked()"]
    pub fn use_raw_texture(&self, name: &str, target: u32, id: C::Texture) {
        let unit = self.assign_texture_unit(name);
        let location = self.get_uniform_location(name);
        unsafe {
            self.context.use_texture(location, unit, target, &id);
        }
        self.unuse_program();
    }

    /// Assigns (or looks up) the texture unit index used for the sampler with the given name. Each
    /// distinct sampler name gets its own stable unit for the lifetime of this program.
    fn assign_texture_unit(&self, name: &str) -> u32 {
        if !self.textures.read().unwrap().contains_key(name) {
            let mut map = self.textures.write().unwrap();
            let index = map.len() as u32;
            map.insert(name.to_owned(), index);
        };
        *self.textures.read().unwrap().get(name).unwrap()
    }

    ///
    /// Use the given [UniformBuffer] in this shader program and associate it with the given named variable.
    ///
    pub fn use_uniform_block(&self, name: &str, buffer: &UniformBuffer<C>) {
        if !self.uniform_blocks.read().unwrap().contains_key(name) {
            let mut map = self.uniform_blocks.write().unwrap();
            let location = unsafe {
                self.context
                    .get_uniform_block_index(&self.id, name)
                    .unwrap_or_else(|| panic!("the uniform block {} is sent to the shader but not defined or never used",
                        name))
            };
            let index = map.len() as u32;
            map.insert(name.to_owned(), (location, index));
        };
        let (location, index) = *self.uniform_blocks.read().unwrap().get(name).unwrap();
        unsafe {
            self.context.uniform_block_binding(&self.id, location, index);
            buffer.bind(index);
            self.context
                .bind_buffer(crate::context::UNIFORM_BUFFER, None);
        }
    }

    ///
    /// Uses the given [VertexBuffer] data in this shader program and associates it with the given named variable.
    /// Each value in the buffer is used when rendering one vertex using the [Program::draw_arrays] or [Program::draw_elements] methods.
    /// Therefore the buffer must contain the same number of values as the number of vertices specified in those draw calls.
    ///
    /// # Panic
    /// Will panic if the attribute is not defined in the shader code or not used.
    /// In the latter case the variable is removed by the shader compiler.
    ///
    pub fn use_vertex_attribute<T: BufferDataType>(&self, name: &str, buffer: &VertexBuffer<T, C>) {
        if buffer.count() > 0 {
            buffer.bind();
            let loc = self.location(name);
            unsafe {
                self.context.bind_vertex_array(Some(&self.context.vao()));
                self.context.enable_vertex_attrib_array(loc);
                if !T::normalized()
                    && (T::data_type() == crate::context::UNSIGNED_BYTE
                        || T::data_type() == crate::context::BYTE
                        || T::data_type() == crate::context::UNSIGNED_SHORT
                        || T::data_type() == crate::context::SHORT
                        || T::data_type() == crate::context::UNSIGNED_INT
                        || T::data_type() == crate::context::INT)
                {
                    self.context.vertex_attrib_pointer_i32(
                        loc,
                        T::size() as i32,
                        T::data_type(),
                        0,
                        0,
                    );
                } else {
                    self.context.vertex_attrib_pointer_f32(
                        loc,
                        T::size() as i32,
                        T::data_type(),
                        T::normalized(),
                        0,
                        0,
                    );
                }
                self.context.vertex_attrib_divisor(loc, 0);
                self.context.bind_buffer(crate::context::ARRAY_BUFFER, None);
            }
            self.unuse_program();
        }
    }

    ///
    /// Uses the given [InstanceBuffer] data in this shader program and associates it with the given named variable.
    /// Each value in the buffer is used when rendering one instance using the [Program::draw_arrays_instanced] or [Program::draw_elements_instanced] methods.
    /// Therefore the buffer must contain the same number of values as the number of instances specified in those draw calls.
    ///
    /// # Panic
    /// Will panic if the attribute is not defined in the shader code or not used.
    /// In the latter case the variable is removed by the shader compiler.
    ///
    pub fn use_instance_attribute<T: BufferDataType>(
        &self,
        name: &str,
        buffer: &InstanceBuffer<T, C>,
    ) {
        if buffer.count() > 0 {
            buffer.bind();
            let loc = self.location(name);
            unsafe {
                self.context.bind_vertex_array(Some(&self.context.vao()));
                self.context.enable_vertex_attrib_array(loc);
                if !T::normalized()
                    && (T::data_type() == crate::context::UNSIGNED_BYTE
                        || T::data_type() == crate::context::BYTE
                        || T::data_type() == crate::context::UNSIGNED_SHORT
                        || T::data_type() == crate::context::SHORT
                        || T::data_type() == crate::context::UNSIGNED_INT
                        || T::data_type() == crate::context::INT)
                {
                    self.context.vertex_attrib_pointer_i32(
                        loc,
                        T::size() as i32,
                        T::data_type(),
                        0,
                        0,
                    );
                } else {
                    self.context.vertex_attrib_pointer_f32(
                        loc,
                        T::size() as i32,
                        T::data_type(),
                        T::normalized(),
                        0,
                        0,
                    );
                }
                self.context.vertex_attrib_divisor(loc, 1);
                self.context.bind_buffer(crate::context::ARRAY_BUFFER, None);
            }
            self.unuse_program();
        }
    }

    ///
    /// Draws triangles with the given render states and viewport using this shader program.
    /// The number of vertices to draw is defined by the `count` parameter.
    /// Requires that all attributes and uniforms have been defined using the use_attribute and use_uniform methods.
    /// Assumes that the data for the three vertices in a triangle is defined contiguous in each vertex buffer.
    /// If you want to use an [ElementBuffer], see [Program::draw_elements].
    ///
    pub fn draw_arrays(&self, render_states: RenderStates, viewport: Viewport, count: u32) {
        self.draw_with(render_states, viewport, move || unsafe {
            self.context
                .draw_arrays(crate::context::TRIANGLES, 0, count as i32);
        })
    }

    ///
    /// Same as [Program::draw_arrays] except it renders 'instance_count' instances of the same set of triangles.
    /// Use the [Program::use_instance_attribute], method to send unique data for each instance to the shader.
    ///
    pub fn draw_arrays_instanced(
        &self,
        render_states: RenderStates,
        viewport: Viewport,
        count: u32,
        instance_count: u32,
    ) {
        self.draw_with(render_states, viewport, move || unsafe {
            self.context.draw_arrays_instanced(
                crate::context::TRIANGLES,
                0,
                count as i32,
                instance_count as i32,
            );
            self.context
                .bind_buffer(crate::context::ELEMENT_ARRAY_BUFFER, None);
        })
    }

    ///
    /// Draws the triangles defined by the given [ElementBuffer] with the given render states and viewport using this shader program.
    /// Requires that all attributes and uniforms have been defined using the use_attribute and use_uniform methods.
    /// If you do not want to use an [ElementBuffer], see [Program::draw_arrays]. If you only want to draw a subset of the triangles in the given [ElementBuffer], see [Program::draw_subset_of_elements].
    ///
    pub fn draw_elements<T: ElementBufferDataType>(
        &self,
        render_states: RenderStates,
        viewport: Viewport,
        element_buffer: &ElementBuffer<T, C>,
    ) {
        self.draw_subset_of_elements(
            render_states,
            viewport,
            element_buffer,
            0,
            element_buffer.count(),
        )
    }

    ///
    /// Draws a subset of the triangles defined by the given [ElementBuffer] with the given render states and viewport using this shader program.
    /// The number of vertices to draw is defined by the `count` parameter.
    /// Requires that all attributes and uniforms have been defined using the use_attribute and use_uniform methods.
    /// If you do not want to use an [ElementBuffer], see [Program::draw_arrays].
    ///
    pub fn draw_subset_of_elements<T: ElementBufferDataType>(
        &self,
        render_states: RenderStates,
        viewport: Viewport,
        element_buffer: &ElementBuffer<T, C>,
        first: u32,
        count: u32,
    ) {
        self.draw_elements_with(render_states, viewport, element_buffer, move || unsafe {
            self.context.draw_elements(
                crate::context::TRIANGLES,
                count as i32,
                T::data_type(),
                first as i32,
            );
        })
    }

    ///
    /// Same as [Program::draw_elements] except it renders 'instance_count' instances of the same set of triangles.
    /// Use the [Program::use_instance_attribute] method to send unique data for each instance to the shader.
    ///
    pub fn draw_elements_instanced<T: ElementBufferDataType>(
        &self,
        render_states: RenderStates,
        viewport: Viewport,
        element_buffer: &ElementBuffer<T, C>,
        instance_count: u32,
    ) {
        self.draw_subset_of_elements_instanced(
            render_states,
            viewport,
            element_buffer,
            0,
            element_buffer.count(),
            instance_count,
        )
    }

    ///
    /// Same as [Program::draw_subset_of_elements] except it renders 'instance_count' instances of the same set of triangles.
    /// Use the [Program::use_instance_attribute] method to send unique data for each instance to the shader.
    ///
    pub fn draw_subset_of_elements_instanced<T: ElementBufferDataType>(
        &self,
        render_states: RenderStates,
        viewport: Viewport,
        element_buffer: &ElementBuffer<T, C>,
        first: u32,
        count: u32,
        instance_count: u32,
    ) {
        self.draw_elements_with(render_states, viewport, element_buffer, move || unsafe {
            self.context.draw_elements_instanced(
                crate::context::TRIANGLES,
                count as i32,
                T::data_type(),
                first as i32,
                instance_count as i32,
            );
        })
    }

    ///
    /// Calls drawing callback `draw` after setting up rendering to use this shader program, cleaning up before return.
    /// Requires that all attributes and uniforms have been defined using the [use_attribute] and [use_uniform] methods.
    ///
    pub fn draw_with(&self, render_states: RenderStates, viewport: Viewport, draw: impl FnOnce()) {
        self.context.set_viewport(viewport);
        self.context.set_render_states(render_states);
        self.use_program();

        draw();

        unsafe {
            for location in self.attributes.values() {
                self.context.disable_vertex_attrib_array(*location);
            }
            self.context.bind_vertex_array(None);
        }

        self.unuse_program();

        #[cfg(debug_assertions)]
        self.context
            .error_check()
            .expect("Unexpected rendering error occured")
    }

    ///
    /// Calls drawing callback `draw` after setting up rendering to use this shader program and element buffer `elements`, cleaning up before return.
    /// Requires that all attributes and uniforms have been defined using the [use_attribute] and [use_uniform] methods.
    ///
    pub fn draw_elements_with<T: ElementBufferDataType>(
        &self,
        render_states: RenderStates,
        viewport: Viewport,
        element_buffer: &ElementBuffer<T, C>,
        draw: impl FnOnce(),
    ) {
        self.draw_with(render_states, viewport, move || {
            element_buffer.bind();
            draw();
            unsafe {
                self.context
                    .bind_buffer(crate::context::ELEMENT_ARRAY_BUFFER, None);
            }
        })
    }

    ///
    /// Returns true if this program uses the uniform with the given name.
    ///
    pub fn requires_uniform(&self, name: &str) -> bool {
        self.uniforms.contains_key(name)
    }

    ///
    /// Returns true if this program uses the attribute with the given name.
    ///
    pub fn requires_attribute(&self, name: &str) -> bool {
        self.attributes.contains_key(name)
    }

    fn location(&self, name: &str) -> u32 {
        self.use_program();
        *self.attributes.get(name).unwrap_or_else(|| {
            panic!(
                "the attribute {} is sent to the shader but not defined or never used",
                name
            )
        })
    }

    fn use_program(&self) {
        unsafe {
            self.context.use_program(Some(&self.id));
        }
    }

    fn unuse_program(&self) {
        unsafe {
            self.context.use_program(None);
        }
    }
}

impl<C: Context> Drop for Program<C> {
    fn drop(&mut self) {
        self.context.delete_program(&self.id);
    }
}
