use crate::Gpu;
#[cfg(not(target_arch = "wasm32"))]
use crate::{Color, Image, RenderError};

/// A texture to render into without a window, readable back as an [`Image`].
pub struct OffscreenTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
}

impl OffscreenTarget {
    /// sRGB RGBA8, the format every target supports and PNGs use.
    pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

    pub fn new(gpu: &Gpu, width: u32, height: u32) -> Self {
        assert!(width > 0 && height > 0, "target size must be non-zero");
        let texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("keel offscreen target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: Self::FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            texture,
            view,
            width,
            height,
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        Self::FORMAT
    }

    pub fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// Clears the target to `clear`, lets `draw` record commands into the
    /// render pass, then reads the result back.
    ///
    /// wgpu validation errors are returned as [`RenderError::Validation`]
    /// instead of panicking.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn render(
        &self,
        gpu: &Gpu,
        clear: Color,
        draw: impl FnOnce(&mut wgpu::RenderPass<'_>),
    ) -> Result<Image, RenderError> {
        let device = gpu.device();
        let oom_scope = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let validation_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keel offscreen frame"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keel offscreen pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear.into()),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            draw(&mut pass);
        }
        let readback = self.encode_readback(device, &mut encoder);
        gpu.queue().submit([encoder.finish()]);

        if let Some(err) = pollster::block_on(validation_scope.pop()) {
            return Err(err.into());
        }
        if let Some(err) = pollster::block_on(oom_scope.pop()) {
            return Err(err.into());
        }
        readback.finish(gpu, self.width, self.height)
    }

    /// Reads the current contents of the target back from the GPU.
    ///
    /// Native only for now: it blocks until the GPU is done, which the
    /// browser does not allow.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read(&self, gpu: &Gpu) -> Result<Image, RenderError> {
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("keel offscreen readback"),
            });
        let readback = self.encode_readback(gpu.device(), &mut encoder);
        gpu.queue().submit([encoder.finish()]);
        readback.finish(gpu, self.width, self.height)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn encode_readback(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Readback {
        let padded_row = padded_bytes_per_row(self.width);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keel readback buffer"),
            size: u64::from(padded_row) * u64::from(self.height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        Readback { buffer, padded_row }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct Readback {
    buffer: wgpu::Buffer,
    padded_row: u32,
}

#[cfg(not(target_arch = "wasm32"))]
impl Readback {
    fn finish(self, gpu: &Gpu, width: u32, height: u32) -> Result<Image, RenderError> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.buffer
            .map_async(wgpu::MapMode::Read, .., move |result| {
                // The receiver only goes away if this function already returned.
                let _ = tx.send(result);
            });
        gpu.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|err| RenderError::Readback(err.to_string()))?;
        rx.recv()
            .map_err(|_| RenderError::Readback("map callback never ran".into()))?
            .map_err(|err| RenderError::Readback(err.to_string()))?;

        let row = width as usize * 4;
        let mut pixels = Vec::with_capacity(row * height as usize);
        {
            let mapped = self
                .buffer
                .get_mapped_range(..)
                .map_err(|err| RenderError::Readback(err.to_string()))?;
            for chunk in mapped.chunks_exact(self.padded_row as usize) {
                pixels.extend_from_slice(&chunk[..row]);
            }
        }
        self.buffer.unmap();
        Ok(Image::from_rgba8(width, height, pixels))
    }
}

/// Texture-to-buffer copies need rows aligned to 256 bytes.
#[cfg(not(target_arch = "wasm32"))]
fn padded_bytes_per_row(width: u32) -> u32 {
    let unpadded = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    unpadded.div_ceil(align) * align
}

#[cfg(test)]
mod tests {
    use super::padded_bytes_per_row;

    #[test]
    fn rows_are_padded_to_256_bytes() {
        assert_eq!(padded_bytes_per_row(1), 256);
        assert_eq!(padded_bytes_per_row(64), 256);
        assert_eq!(padded_bytes_per_row(65), 512);
        assert_eq!(padded_bytes_per_row(256), 1024);
    }
}
