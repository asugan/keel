//! `keel image compare`: two PNGs, pixel by pixel, with a per-channel
//! tolerance and an optional region.

use std::io::Cursor;
use std::path::Path;

use keel_core::{Code, Diagnostic};
use serde_json::{Value, json};

use crate::args::{ImageCompareArgs, Region};
use crate::{Coded, Output};

/// What `--diff` draws for a pixel outside the tolerance.
pub const MAGENTA: [u8; 4] = [255, 0, 255, 255];

/// An RGBA8 image, rows top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Rgba {
    /// The RGBA8 value at `(x, y)`, with `(0, 0)` at the top left.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        self.pixels[i..i + 4].try_into().expect("4 channels")
    }

    /// Decodes a PNG of any colour type and bit depth into RGBA8, as
    /// `keel_render::Image::decode_png` does. Values are kept as stored; the
    /// file's gamma or colour profile is not applied.
    pub fn decode_png(bytes: &[u8]) -> Result<Self, String> {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(|err| err.to_string())?;
        let size = reader
            .output_buffer_size()
            .ok_or_else(|| "image too large".to_string())?;
        let mut buf = vec![0; size];
        let info = reader.next_frame(&mut buf).map_err(|err| err.to_string())?;
        buf.truncate(info.buffer_size());
        if info.bit_depth != png::BitDepth::Eight {
            return Err(format!(
                "unexpected {:?} output after normalising to 8 bits",
                info.bit_depth
            ));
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
            png::ColorType::Indexed => return Err("palette was not expanded".into()),
        };
        Ok(Self {
            width: info.width,
            height: info.height,
            pixels,
        })
    }

    /// Encodes the image as an sRGB RGBA8 PNG.
    pub fn encode_png(&self) -> Result<Vec<u8>, png::EncodingError> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&self.pixels)?;
        writer.finish()?;
        Ok(out)
    }
}

/// The first pixel outside the tolerance, scanning rows top to bottom and
/// each row left to right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Difference {
    pub x: u32,
    pub y: u32,
    pub actual: [u8; 4],
    pub expected: [u8; 4],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    /// Pixels compared: the region's area.
    pub compared: u64,
    /// Pixels with a channel that differs by more than the tolerance.
    pub differing: u64,
    /// The largest difference on any channel of any compared pixel, within
    /// the tolerance or not.
    pub max_diff: u8,
    pub first: Option<Difference>,
    /// The smallest rectangle holding every differing pixel.
    pub bounds: Option<Region>,
}

/// The largest per-channel difference between two pixels.
fn channel_diff(a: [u8; 4], b: [u8; 4]) -> u8 {
    (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0)
}

/// Checks that the images have the same size and that `region` is a
/// non-empty rectangle inside them, and returns the region to compare (the
/// whole image without one). `names` are the files, for messages.
pub fn check(
    actual: &Rgba,
    expected: &Rgba,
    region: Option<Region>,
    names: (&str, &str),
) -> Result<Region, Diagnostic> {
    let bad = |message: String| Diagnostic::new(Code::BAD_IMAGE, message);
    if (actual.width, actual.height) != (expected.width, expected.height) {
        return Err(bad(format!(
            "{} is {}x{} but {} is {}x{}; compare captures of the same --size",
            names.0, actual.width, actual.height, names.1, expected.width, expected.height
        )));
    }
    let Some(region) = region else {
        return Ok(Region {
            x: 0,
            y: 0,
            w: actual.width,
            h: actual.height,
        });
    };
    if region.w == 0 || region.h == 0 {
        return Err(bad(format!(
            "--region {region} is empty; W and H must be at least 1"
        )));
    }
    let right = u64::from(region.x) + u64::from(region.w);
    let bottom = u64::from(region.y) + u64::from(region.h);
    if right > u64::from(actual.width) || bottom > u64::from(actual.height) {
        return Err(bad(format!(
            "--region {region} reaches outside {} ({}x{}): it ends at x {right}, y {bottom}",
            names.0, actual.width, actual.height
        )));
    }
    Ok(region)
}

/// Compares `region` (checked with [`check`]) of two images of the same size.
pub fn compare(actual: &Rgba, expected: &Rgba, region: Region, tolerance: u8) -> Comparison {
    let mut result = Comparison {
        compared: u64::from(region.w) * u64::from(region.h),
        differing: 0,
        max_diff: 0,
        first: None,
        bounds: None,
    };
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (u32::MAX, u32::MAX, 0, 0);
    for y in region.y..region.y + region.h {
        for x in region.x..region.x + region.w {
            let (a, e) = (actual.pixel(x, y), expected.pixel(x, y));
            let diff = channel_diff(a, e);
            result.max_diff = result.max_diff.max(diff);
            if diff <= tolerance {
                continue;
            }
            result.differing += 1;
            result.first.get_or_insert(Difference {
                x,
                y,
                actual: a,
                expected: e,
            });
            (min_x, min_y) = (min_x.min(x), min_y.min(y));
            (max_x, max_y) = (max_x.max(x), max_y.max(y));
        }
    }
    if result.differing > 0 {
        result.bounds = Some(Region {
            x: min_x,
            y: min_y,
            w: max_x - min_x + 1,
            h: max_y - min_y + 1,
        });
    }
    result
}

/// An image of the same size: magenta where a pixel in `region` differs by
/// more than `tolerance`, a pale grey of `expected` where it matches, and a
/// darkened grey outside `region`.
pub fn diff_image(actual: &Rgba, expected: &Rgba, region: Region, tolerance: u8) -> Rgba {
    let inside = |x: u32, y: u32| {
        (region.x..region.x + region.w).contains(&x) && (region.y..region.y + region.h).contains(&y)
    };
    let mut pixels = Vec::with_capacity(expected.pixels.len());
    for y in 0..expected.height {
        for x in 0..expected.width {
            let e = expected.pixel(x, y);
            // Luma, faded towards transparent black by alpha.
            let luma = (u32::from(e[0]) * 299 + u32::from(e[1]) * 587 + u32::from(e[2]) * 114)
                / 1000
                * u32::from(e[3])
                / 255;
            let pale = (128 + luma / 2) as u8;
            let pixel = if !inside(x, y) {
                let dark = pale / 3;
                [dark, dark, dark, 255]
            } else if channel_diff(actual.pixel(x, y), e) > tolerance {
                MAGENTA
            } else {
                [pale, pale, pale, 255]
            };
            pixels.extend(pixel);
        }
    }
    Rgba {
        width: expected.width,
        height: expected.height,
        pixels,
    }
}

fn region_json(region: Region) -> Value {
    json!({"x": region.x, "y": region.y, "w": region.w, "h": region.h})
}

fn load(path: &Path) -> Result<Rgba, Diagnostic> {
    let shown = path.display();
    let bytes = std::fs::read(path)
        .map_err(|err| format!("could not read {shown}: {err}"))
        .code(Code::READ_FAILED)?;
    Rgba::decode_png(&bytes)
        .map_err(|err| format!("{shown}: not a PNG that decodes: {err}"))
        .code(Code::BAD_IMAGE)
}

fn write_png(path: &Path, image: &Rgba) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let bytes = image.encode_png().map_err(|err| err.to_string())?;
    std::fs::write(path, bytes).map_err(|err| err.to_string())
}

/// `keel image compare`. The report always has every field, `null` where a
/// failure came first.
pub fn command(args: &ImageCompareArgs) -> Result<Output, Diagnostic> {
    let mut json = json!({
        "actual": args.actual.display().to_string(),
        "expected": args.expected.display().to_string(),
        "width": null,
        "height": null,
        "region": args.region.map(region_json),
        "tolerance": args.tolerance,
        "compared": null,
        "differing": null,
        "max_diff": null,
        "first_difference": null,
        "bounds": null,
        "diff": null,
    });
    let error = run(args, &mut json).err();
    Ok(Output { json, error })
}

fn run(args: &ImageCompareArgs, json: &mut Value) -> Result<(), Diagnostic> {
    let names = (
        args.actual.display().to_string(),
        args.expected.display().to_string(),
    );
    let actual = load(&args.actual)?;
    let expected = load(&args.expected)?;
    let region = check(&actual, &expected, args.region, (&names.0, &names.1))?;
    let result = compare(&actual, &expected, region, args.tolerance);

    json["width"] = actual.width.into();
    json["height"] = actual.height.into();
    json["region"] = region_json(region);
    json["compared"] = result.compared.into();
    json["differing"] = result.differing.into();
    json["max_diff"] = result.max_diff.into();
    if let Some(first) = result.first {
        json["first_difference"] = json!({
            "x": first.x,
            "y": first.y,
            "actual": first.actual,
            "expected": first.expected,
        });
    }
    json["bounds"] = result.bounds.map(region_json).into();

    // Review is evidence, not a change to the region's pass/fail contract.
    let mut write_errors = Vec::new();
    if let Some(path) = &args.review {
        let full = Region {
            x: 0,
            y: 0,
            w: actual.width,
            h: actual.height,
        };
        let outside = if region == full {
            0
        } else {
            compare(&actual, &expected, full, args.tolerance).differing - result.differing
        };
        let area = if outside == 0 { region } else { full };
        let crop;
        let image = if area == full {
            &actual
        } else {
            let mut pixels = Vec::new();
            for y in area.y..area.y + area.h {
                let start = (y as usize * actual.width as usize + area.x as usize) * 4;
                pixels.extend_from_slice(&actual.pixels[start..start + area.w as usize * 4]);
            }
            crop = Rgba {
                width: area.w,
                height: area.h,
                pixels,
            };
            &crop
        };
        json["outside_differing"] = outside.into();
        match write_png(path, image) {
            Ok(()) => json["review"] = json!({"path": path, "region": region_json(area)}),
            Err(err) => write_errors.push(format!(
                "--review: could not write {}: {err}",
                path.display()
            )),
        }
    }
    if let Some(path) = &args.diff {
        match write_png(
            path,
            &diff_image(&actual, &expected, region, args.tolerance),
        ) {
            Ok(()) => json["diff"] = path.display().to_string().into(),
            Err(err) => write_errors.push(format!("could not write {}: {err}", path.display())),
        }
    }

    let write_error = (!write_errors.is_empty()).then(|| write_errors.join("; "));
    match (result.first, write_error) {
        (None, None) => Ok(()),
        (None, Some(err)) => Err(Diagnostic::new(Code::WRITE_FAILED, err)),
        (Some(first), write_error) => {
            let (count, verb) = match result.differing {
                1 => ("1 pixel".to_string(), "differs"),
                n => (format!("{n} pixels"), "differ"),
            };
            let also = write_error.map_or_else(String::new, |err| format!(" ({err})"));
            Err(Diagnostic::new(
                Code::IMAGE_MISMATCH,
                format!(
                    "{}: {count} {verb} from {} in {region} by up to {} (tolerance {}); \
                     first at ({}, {}): {} vs {}{also}",
                    names.0,
                    names.1,
                    result.max_diff,
                    args.tolerance,
                    first.x,
                    first.y,
                    channels(first.actual),
                    channels(first.expected),
                ),
            ))
        }
    }
}

/// `[255,137,61,255]`.
fn channels(pixel: [u8; 4]) -> String {
    format!("[{},{},{},{}]", pixel[0], pixel[1], pixel[2], pixel[3])
}

#[cfg(test)]
mod tests {
    use super::*;

    const BG: [u8; 4] = [34, 35, 55, 255];

    /// A `w`×`h` image of `BG` with `pixels` set.
    fn image(w: u32, h: u32, pixels: &[(u32, u32, [u8; 4])]) -> Rgba {
        let mut image = Rgba {
            width: w,
            height: h,
            pixels: BG.repeat((w * h) as usize),
        };
        for &(x, y, p) in pixels {
            let i = ((y * w + x) * 4) as usize;
            image.pixels[i..i + 4].copy_from_slice(&p);
        }
        image
    }

    fn whole(image: &Rgba) -> Region {
        check(image, image, None, ("a.png", "b.png")).unwrap()
    }

    #[test]
    fn identical_images_match() {
        let a = image(8, 6, &[(3, 2, [255, 0, 0, 255])]);
        let result = compare(&a, &a.clone(), whole(&a), 0);
        assert_eq!(
            result,
            Comparison {
                compared: 48,
                differing: 0,
                max_diff: 0,
                first: None,
                bounds: None,
            }
        );
    }

    #[test]
    fn differences_within_the_tolerance_match() {
        let a = image(
            8,
            6,
            &[(1, 1, [35, 34, 56, 255]), (7, 5, [33, 36, 54, 254])],
        );
        let b = image(8, 6, &[]);
        let result = compare(&a, &b, whole(&a), 1);
        assert_eq!((result.differing, result.max_diff), (0, 1));
        assert_eq!(result.first, None);
        // Not with tolerance 0.
        assert_eq!(compare(&a, &b, whole(&a), 0).differing, 2);
    }

    #[test]
    fn differences_beyond_the_tolerance_are_counted_and_located() {
        let orange = [255, 137, 61, 255];
        let a = image(
            10,
            8,
            &[(6, 2, orange), (2, 3, orange), (4, 6, [36, 35, 55, 255])],
        );
        let b = image(10, 8, &[(9, 0, [34, 35, 56, 255])]);
        let result = compare(&a, &b, whole(&a), 1);
        assert_eq!(result.compared, 80);
        assert_eq!(result.differing, 3);
        assert_eq!(result.max_diff, 255 - 34);
        // Row by row: (6, 2) comes before (2, 3).
        assert_eq!(
            result.first,
            Some(Difference {
                x: 6,
                y: 2,
                actual: orange,
                expected: BG,
            })
        );
        assert_eq!(
            result.bounds,
            Some(Region {
                x: 2,
                y: 2,
                w: 5,
                h: 5
            })
        );
    }

    #[test]
    fn a_region_ignores_differences_outside_it() {
        let a = image(10, 8, &[(0, 0, [255; 4]), (9, 7, [0, 0, 0, 255])]);
        let b = image(10, 8, &[]);
        assert_eq!(compare(&a, &b, whole(&a), 1).differing, 2);
        let region = Region {
            x: 1,
            y: 1,
            w: 8,
            h: 6,
        };
        let region = check(&a, &b, Some(region), ("a.png", "b.png")).unwrap();
        let result = compare(&a, &b, region, 1);
        assert_eq!((result.compared, result.differing), (48, 0));
        // The corners are just outside; one more pixel takes one in.
        let region = Region {
            w: 9,
            h: 7,
            ..region
        };
        let result = compare(&a, &b, region, 1);
        assert_eq!(result.differing, 1);
        assert_eq!(result.first.unwrap().actual, [0, 0, 0, 255]);
    }

    #[test]
    fn alpha_differences_count() {
        let a = image(4, 4, &[(2, 1, [34, 35, 55, 200])]);
        let b = image(4, 4, &[]);
        let result = compare(&a, &b, whole(&a), 1);
        assert_eq!((result.differing, result.max_diff), (1, 55));
        assert_eq!(result.first.unwrap().actual[3], 200);
    }

    #[test]
    fn sizes_must_match() {
        let err = check(
            &image(8, 6, &[]),
            &image(8, 5, &[]),
            None,
            ("a.png", "b.png"),
        )
        .unwrap_err();
        assert_eq!(err.code, Code::BAD_IMAGE);
        assert!(
            err.message.starts_with("a.png is 8x6 but b.png is 8x5"),
            "{err}"
        );
    }

    #[test]
    fn regions_must_be_inside_and_not_empty() {
        let a = image(8, 6, &[]);
        let check = |x, y, w, h| check(&a, &a, Some(Region { x, y, w, h }), ("a.png", "b.png"));
        assert!(check(0, 0, 8, 6).is_ok());
        assert!(check(7, 5, 1, 1).is_ok());
        let err = check(4, 2, 5, 2).unwrap_err();
        assert_eq!(err.code, Code::BAD_IMAGE);
        assert_eq!(
            err.message,
            "--region 4,2,5,2 reaches outside a.png (8x6): it ends at x 9, y 4"
        );
        assert_eq!(check(0, 6, 1, 1).unwrap_err().code, Code::BAD_IMAGE);
        assert_eq!(check(u32::MAX, 0, 2, 1).unwrap_err().code, Code::BAD_IMAGE);
        let err = check(1, 1, 0, 3).unwrap_err();
        assert_eq!(err.code, Code::BAD_IMAGE);
        assert!(err.message.contains("--region 1,1,0,3 is empty"), "{err}");
    }

    #[test]
    fn the_diff_marks_differences_and_darkens_outside_the_region() {
        let a = image(6, 4, &[(2, 1, [255; 4]), (5, 3, [255; 4])]);
        let b = image(6, 4, &[(0, 0, [255; 4])]);
        let region = Region {
            x: 0,
            y: 0,
            w: 4,
            h: 4,
        };
        let diff = diff_image(&a, &b, region, 1);
        assert_eq!((diff.width, diff.height), (6, 4));
        assert_eq!(diff.pixel(2, 1), MAGENTA);
        assert_eq!(diff.pixel(0, 0), MAGENTA);
        // Outside the region: not compared, darkened.
        let [v, ..] = diff.pixel(5, 3);
        assert_eq!(diff.pixel(5, 3), [v, v, v, 255]);
        let [pale, ..] = diff.pixel(1, 1);
        assert_eq!(diff.pixel(1, 1), [pale, pale, pale, 255]);
        assert!(pale >= 128 && v < pale / 2, "{pale} {v}");
    }

    #[test]
    fn decodes_any_colour_type_and_depth() {
        let encode = |color, depth, data: &[u8]| {
            let mut out = Vec::new();
            let mut encoder = png::Encoder::new(&mut out, 2, 1);
            encoder.set_color(color);
            encoder.set_depth(depth);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(data).unwrap();
            writer.finish().unwrap();
            out
        };
        use png::{BitDepth, ColorType};
        let rgb = Rgba::decode_png(&encode(
            ColorType::Rgb,
            BitDepth::Eight,
            &[1, 2, 3, 4, 5, 6],
        ))
        .unwrap();
        assert_eq!(rgb.pixels, [1, 2, 3, 255, 4, 5, 6, 255]);
        let grey16 = Rgba::decode_png(&encode(
            ColorType::GrayscaleAlpha,
            BitDepth::Sixteen,
            &[7, 0, 255, 255, 9, 0, 0, 0],
        ))
        .unwrap();
        assert_eq!(grey16.pixels, [7, 7, 7, 255, 9, 9, 9, 0]);
        let rgba = image(3, 2, &[(1, 1, [1, 2, 3, 4])]);
        assert_eq!(Rgba::decode_png(&rgba.encode_png().unwrap()).unwrap(), rgba);
        assert!(Rgba::decode_png(b"not a png").is_err());
    }
}
