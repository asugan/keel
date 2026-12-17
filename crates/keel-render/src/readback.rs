//! Copying textures back to the CPU. Native only for now: it blocks until the
//! GPU is done, which browsers do not allow.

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

    /// Waits for the copy (submit it first) and returns RGBA8 pixels.
    pub(crate) fn finish(self, gpu: &Gpu) -> Result<Image, RenderError> {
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

        let row = self.width as usize * 4;
        let mut pixels = Vec::with_capacity(row * self.height as usize);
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

        if channel_order(self.format) == Some(ChannelOrder::Bgra) {
            for px in pixels.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
        }
        Ok(Image::from_rgba8(self.width, self.height, pixels))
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
