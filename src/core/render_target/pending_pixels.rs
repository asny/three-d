use crate::core::*;

///
/// Pixels that are being read from the GPU, for example using [RenderTarget::read_color].
///
/// Reading does not wait for the GPU, so the pixels usually arrive one or more frames later.
/// Keep this and call [PendingPixels::get] each frame until the pixels have arrived.
///
pub struct PendingPixels<T: TextureDataType> {
    context: Context,
    id: crate::context::PixelRead,
    width: u32,
    height: u32,
    _data_type: std::marker::PhantomData<T>,
}

impl<T: TextureDataType> PendingPixels<T> {
    /// Reads from the frame buffer that is currently bound.
    pub(super) fn new(context: &Context, scissor_box: ScissorBox, format: PixelFormat) -> Self {
        Self {
            context: context.clone(),
            id: unsafe { context.read_pixels(scissor_box, format, T::data_type()) },
            width: scissor_box.width,
            height: scissor_box.height,
            _data_type: std::marker::PhantomData,
        }
    }

    ///
    /// Returns the pixels, starting with the top row, if they have arrived from the GPU, otherwise `None`.
    ///
    /// **Web:**
    /// The pixels do not arrive before the control is given back to the browser, so do not call this in a loop.
    ///
    pub fn get(&self) -> Option<Vec<T>> {
        self.context
            .get_pixels(&self.id)
            .map(|bytes| self.to_pixels(&bytes))
    }

    ///
    /// Waits for the pixels to arrive from the GPU and returns them, starting with the top row. This can be slow, so use [PendingPixels::get] if the pixels are read while rendering.
    ///
    #[cfg(not(target_arch = "wasm32"))]
    pub fn wait(self) -> Vec<T> {
        self.to_pixels(&self.context.wait_for_pixels(&self.id))
    }

    fn to_pixels(&self, bytes: &[u8]) -> Vec<T> {
        let mut pixels = from_byte_slice(bytes).to_vec();
        flip_y(&mut pixels, self.width as usize, self.height as usize);
        pixels
    }
}

impl<T: TextureDataType> Drop for PendingPixels<T> {
    fn drop(&mut self) {
        self.context.delete_pixel_read(&self.id);
    }
}
