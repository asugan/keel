//! Copying textures back to the CPU. Natively this can block until the GPU
//! is done; browsers do not allow that, so there the copy is polled.

use std::sync::{Arc, Mutex, PoisonError};

use crate::{Gpu, Image, RenderError};

/// A pending texture-to-buffer copy, recorded but not yet read.
pub(crate) struct Readback {
    buffer: wgpu::Buffer,
    padded_row: u32,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
}

impl Readback {
    /// Records a copy of mip 0 of `texture` into a new mappable buffer.
    /// Only 8-bit RGBA and BGRA formats are supported.
    pub(crate) fn record(
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
    ) -> Result<Self, RenderError> {
        let format = texture.format();
        if channel_order(format).is_none() {
            return Err(RenderError::Readback(format!(
                "cannot read back {format:?}; only 8-bit RGBA/BGRA formats are supported"
            )));
        }
        let (width, height) = (texture.width(), texture.height());
        let padded_row = padded_bytes_per_row(width);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keel readback buffer"),
            size: u64::from(padded_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        Ok(Self {
            buffer,
            padded_row,
            width,
            height,
            format,
        })
    }

    /// Starts mapping the buffer. Submit the copy first.
    pub(crate) fn start(self) -> PendingImage {
        let state: MapState = Arc::new(Mutex::new(None));
        let done = state.clone();
        self.buffer
            .map_async(wgpu::MapMode::Read, .., move |result| {
                *done.lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
            });
        PendingImage {
            readback: self,
            state,
        }
    }

    /// Waits for the copy (submit it first) and returns RGBA8 pixels.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn finish(self, gpu: &Gpu) -> Result<Image, RenderError> {
        self.start().wait(gpu)
    }
}

type MapState = Arc<Mutex<Option<Result<(), wgpu::BufferAsyncError>>>>;

/// Pixels on their way back from the GPU, e.g. a captured window frame.
///
/// Natively, [`PendingImage::wait`] blocks until they arrive. Browsers do not
/// allow blocking: check [`PendingImage::is_ready`] once per frame (the
/// browser completes the copy on its own) and then call
/// [`PendingImage::into_image`].
pub struct PendingImage {
    readback: Readback,
    state: MapState,
}

impl std::fmt::Debug for PendingImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingImage")
            .field("width", &self.readback.width)
            .field("height", &self.readback.height)
            .field("ready", &self.done())
            .finish()
    }
}

impl PendingImage {
    fn done(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Whether the pixels have arrived (or the copy failed). Never blocks.
    pub fn is_ready(&self, gpu: &Gpu) -> bool {
        if !self.done() {
            // An empty submit flushes the GL backend: WebGL2 never signals
            // the fence of an idle context, so without it the copy never
            // completes once the run stops drawing. Polling runs map
            // callbacks natively; WebGPU runs them between tasks.
            gpu.queue().submit([]);
            let _ = gpu.device().poll(wgpu::PollType::Poll);
        }
        self.done()
    }

    /// Blocks until the pixels arrive and returns them.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn wait(self, gpu: &Gpu) -> Result<Image, RenderError> {
        // When another thread polls the same device, it may run our map
        // callback after our wait has already returned; keep waiting until
        // the callback has run.
        while !self.done() {
            gpu.device()
                .poll(wgpu::PollType::wait_indefinitely())
                .map_err(|err| RenderError::Readback(err.to_string()))?;
            if !self.done() {
                std::thread::yield_now();
            }
        }
        self.into_image()
    }

    /// Returns the RGBA8 pixels. Fails if [`PendingImage::is_ready`] has not
    /// returned `true` yet.
    pub fn into_image(self) -> Result<Image, RenderError> {
        let result = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .ok_or_else(|| RenderError::Readback("the image is not ready yet".into()))?;
        result.map_err(|err| RenderError::Readback(err.to_string()))?;

        let Readback {
            buffer,
            padded_row,
            width,
            height,
            format,
        } = self.readback;
        let row = width as usize * 4;
        let mut pixels = Vec::with_capacity(row * height as usize);
        {
            let mapped = buffer
                .get_mapped_range(..)
                .map_err(|err| RenderError::Readback(err.to_string()))?;
            for chunk in mapped.chunks_exact(padded_row as usize) {
                pixels.extend_from_slice(&chunk[..row]);
            }
        }
        buffer.unmap();

        if channel_order(format) == Some(ChannelOrder::Bgra) {
            for px in pixels.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
        }
        Ok(Image::from_rgba8(width, height, pixels))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChannelOrder {
    Rgba,
    Bgra,
}

fn channel_order(format: wgpu::TextureFormat) -> Option<ChannelOrder> {
    use wgpu::TextureFormat as F;
    match format {
        F::Rgba8Unorm | F::Rgba8UnormSrgb => Some(ChannelOrder::Rgba),
        F::Bgra8Unorm | F::Bgra8UnormSrgb => Some(ChannelOrder::Bgra),
        _ => None,
    }
}

/// Texture-to-buffer copies need rows aligned to 256 bytes.
fn padded_bytes_per_row(width: u32) -> u32 {
    let unpadded = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    unpadded.div_ceil(align) * align
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_padded_to_256_bytes() {
        assert_eq!(padded_bytes_per_row(1), 256);
        assert_eq!(padded_bytes_per_row(64), 256);
        assert_eq!(padded_bytes_per_row(65), 512);
        assert_eq!(padded_bytes_per_row(256), 1024);
    }

    #[test]
    fn only_8bit_rgba_and_bgra_are_readable() {
        use wgpu::TextureFormat as F;
        assert_eq!(channel_order(F::Rgba8UnormSrgb), Some(ChannelOrder::Rgba));
        assert_eq!(channel_order(F::Bgra8UnormSrgb), Some(ChannelOrder::Bgra));
        assert_eq!(channel_order(F::Rgba16Float), None);
    }
}
