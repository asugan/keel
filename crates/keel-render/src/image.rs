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

    /// Decodes a PNG of any colour type and bit depth (RGB, greyscale,
    /// palette, 16-bit, with or without alpha) into RGBA8. Values are kept
    /// as stored; the file's gamma or colour profile is not applied.
    pub fn decode_png(bytes: &[u8]) -> Result<Self, RenderError> {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(png_error)?;
        let size = reader
            .output_buffer_size()
            .ok_or_else(|| RenderError::Png("image too large".into()))?;
        let mut buf = vec![0; size];
        let info = reader.next_frame(&mut buf).map_err(png_error)?;
        buf.truncate(info.buffer_size());
        if info.bit_depth != png::BitDepth::Eight {
            return Err(RenderError::Png(format!(
                "unexpected {:?} output after normalising to 8 bits",
                info.bit_depth
            )));
        }
        let pixels = match info.color_type {
            png::ColorType::Rgba => buf,
            png::ColorType::Rgb => buf
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|&[r, g, b]| [r, g, b, 255])
                .collect(),
            png::ColorType::GrayscaleAlpha => buf
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|&[v, a]| [v, v, v, a])
                .collect(),
            png::ColorType::Grayscale => buf.iter().flat_map(|&v| [v, v, v, 255]).collect(),
            png::ColorType::Indexed => {
                return Err(RenderError::Png("palette was not expanded".into()));
            }
        };
        Ok(Self::from_rgba8(info.width, info.height, pixels))
    }

    /// Reads and decodes a PNG file. See [`Image::decode_png`].
    pub fn load_png(path: impl AsRef<Path>) -> Result<Self, RenderError> {
        Self::decode_png(&std::fs::read(path)?)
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

    fn encode(width: u32, height: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        if color == png::ColorType::Indexed {
            encoder.set_palette(vec![255, 0, 0, 0, 0, 255]);
            encoder.set_trns(vec![255, 0]);
        }
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(data).unwrap();
        writer.finish().unwrap();
        out
    }

    #[test]
    fn decodes_rgb_grey_and_palette_to_rgba() {
        let rgb =
            Image::decode_png(&encode(2, 1, png::ColorType::Rgb, &[1, 2, 3, 4, 5, 6])).unwrap();
        assert_eq!(rgb.pixels(), [1, 2, 3, 255, 4, 5, 6, 255]);

        let grey = Image::decode_png(&encode(2, 1, png::ColorType::Grayscale, &[7, 9])).unwrap();
        assert_eq!(grey.pixels(), [7, 7, 7, 255, 9, 9, 9, 255]);

        let grey_alpha =
            Image::decode_png(&encode(1, 1, png::ColorType::GrayscaleAlpha, &[50, 60])).unwrap();
        assert_eq!(grey_alpha.pixels(), [50, 50, 50, 60]);

        // Palette entry 1 is blue and fully transparent via tRNS.
        let indexed = Image::decode_png(&encode(2, 1, png::ColorType::Indexed, &[0, 1])).unwrap();
        assert_eq!(indexed.pixels(), [255, 0, 0, 255, 0, 0, 255, 0]);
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
