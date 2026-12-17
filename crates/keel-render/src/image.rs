use std::io::Cursor;
use std::path::Path;

use crate::RenderError;

/// An RGBA image with 8-bit sRGB channels, rows top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Image {
    /// Wraps raw RGBA8 pixels. `pixels.len()` must be `width * height * 4`.
    pub fn from_rgba8(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        assert_eq!(
            pixels.len(),
            width as usize * height as usize * 4,
            "pixel buffer does not match {width}x{height} RGBA8"
        );
        Self {
            width,
            height,
            pixels,
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// All pixels as RGBA8, row by row from the top.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// The RGBA8 value at `(x, y)`, with `(0, 0)` at the top left.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        assert!(
            x < self.width && y < self.height,
            "pixel ({x}, {y}) is outside {}x{}",
            self.width,
            self.height
        );
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ]
    }

    /// Encodes the image as an sRGB PNG.
    pub fn encode_png(&self) -> Result<Vec<u8>, RenderError> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let mut writer = encoder.write_header().map_err(png_error)?;
        writer.write_image_data(&self.pixels).map_err(png_error)?;
        writer.finish().map_err(png_error)?;
        Ok(out)
    }

    /// Decodes an 8-bit RGBA PNG, e.g. one written by [`Image::encode_png`].
    pub fn decode_png(bytes: &[u8]) -> Result<Self, RenderError> {
        let decoder = png::Decoder::new(Cursor::new(bytes));
        let mut reader = decoder.read_info().map_err(png_error)?;
        let size = reader
            .output_buffer_size()
            .ok_or_else(|| RenderError::Png("image too large".into()))?;
        let mut buf = vec![0; size];
        let info = reader.next_frame(&mut buf).map_err(png_error)?;
        if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
            return Err(RenderError::Png(format!(
                "expected 8-bit RGBA, got {:?} {:?}",
                info.bit_depth, info.color_type
            )));
        }
        buf.truncate(info.buffer_size());
        Ok(Self::from_rgba8(info.width, info.height, buf))
    }

    /// Writes the image as a PNG file, creating parent directories.
    pub fn save_png(&self, path: impl AsRef<Path>) -> Result<(), RenderError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, self.encode_png()?)?;
        Ok(())
    }
}

fn png_error(err: impl std::fmt::Display) -> RenderError {
    RenderError::Png(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_round_trip() {
        let pixels: Vec<u8> = (0..3 * 2 * 4).map(|i| (i * 10) as u8).collect();
        let image = Image::from_rgba8(3, 2, pixels);
        let decoded = Image::decode_png(&image.encode_png().unwrap()).unwrap();
        assert_eq!(decoded, image);
    }

    #[test]
    fn pixel_reads_row_major_from_top_left() {
        let mut pixels = vec![0; 2 * 2 * 4];
        pixels[(2 + 1) * 4] = 7; // (1, 1)
        let image = Image::from_rgba8(2, 2, pixels);
        assert_eq!(image.pixel(1, 1), [7, 0, 0, 0]);
        assert_eq!(image.pixel(0, 1), [0, 0, 0, 0]);
    }
}
