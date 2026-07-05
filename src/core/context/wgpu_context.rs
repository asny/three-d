use std::sync::Arc;
use wgpu::*;

#[derive(Clone)]
pub struct WgpuContext {
    pub device: Arc<Device>,
    pub queue: Arc<Queue>,
}
