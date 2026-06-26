use std::sync::Arc;
use wgpu::*;

#[derive(Clone)]
pub struct WgpuContext {
    pub device: Arc<Device>,
    pub queue: Arc<Queue>,
}

impl std::fmt::Debug for WgpuContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Context");
        d.finish()
    }
}
