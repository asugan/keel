//! End-to-end offscreen rendering on a real (or software) GPU.
//!
//! Needs a GPU adapter. Without one, run with the software Vulkan driver:
//! `WGPU_ADAPTER_NAME=llvmpipe cargo test`.

use std::sync::OnceLock;

use keel_render::debug::TrianglePipeline;
use keel_render::{Color, Gpu, Image, OffscreenTarget, RenderError};

fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| {
        let gpu = Gpu::new_blocking().unwrap_or_else(|err| panic!("{err}"));
        eprintln!("adapter: {:?}", gpu.adapter_summary());
        gpu
    })
}

fn render_triangle(size: u32) -> Image {
    let gpu = gpu();
    let target = OffscreenTarget::new(gpu, size, size);
    let triangle = TrianglePipeline::new(gpu, target.format());
    target
        .render(gpu, Color::BLACK, |pass| triangle.draw(pass))
        .unwrap()
}

/// The largest channel of a pixel: 0 = red, 1 = green, 2 = blue.
fn dominant(px: [u8; 4]) -> usize {
    (0..3).max_by_key(|&i| px[i]).unwrap()
}

#[test]
fn clear_fills_every_pixel() {
    let gpu = gpu();
    // Odd width checks that row padding is stripped correctly.
    let target = OffscreenTarget::new(gpu, 37, 5);
    let clear = Color::from_srgb8(10, 20, 30, 255);
    let image = target.render(gpu, clear, |_| {}).unwrap();

    assert_eq!((image.width(), image.height()), (37, 5));
    for px in image.pixels().as_chunks::<4>().0 {
        assert_eq!(*px, [10, 20, 30, 255]);
    }
}

#[test]
fn triangle_corners_and_background() {
    let image = render_triangle(64);
    // NDC (x, y) maps to pixel ((x + 1) * 32, (1 - y) * 32).

    for (x, y) in [(0, 0), (63, 0), (0, 63), (63, 63), (32, 4), (4, 32)] {
        assert_eq!(
            image.pixel(x, y),
            [0, 0, 0, 255],
            "background at ({x}, {y})"
        );
    }

    assert_eq!(dominant(image.pixel(32, 18)), 0, "red near top corner");
    assert_eq!(dominant(image.pixel(18, 46)), 1, "green near bottom-left");
    assert_eq!(dominant(image.pixel(46, 46)), 2, "blue near bottom-right");

    // At the centroid the three colours mix evenly: about 1/3 linear each,
    // which is about 155 in sRGB.
    let [r, g, b, a] = image.pixel(32, 37);
    for c in [r, g, b] {
        assert!((130..=180).contains(&c), "centroid {:?}", [r, g, b]);
    }
    assert_eq!(a, 255);
}

#[test]
fn rendering_is_deterministic() {
    assert_eq!(render_triangle(64), render_triangle(64));
}

#[test]
fn validation_errors_are_returned_not_panicked() {
    let gpu = gpu();
    let target = OffscreenTarget::new(gpu, 16, 16);
    // A pipeline built for a different format than the target is invalid.
    let wrong = TrianglePipeline::new(gpu, keel_render::wgpu::TextureFormat::Bgra8UnormSrgb);

    let err = target
        .render(gpu, Color::BLACK, |pass| wrong.draw(pass))
        .unwrap_err();
    assert!(matches!(err, RenderError::Validation(_)), "{err}");

    // The device stays usable afterwards.
    target.render(gpu, Color::WHITE, |_| {}).unwrap();
}

#[test]
fn png_of_render_round_trips() {
    let image = render_triangle(32);
    let decoded = Image::decode_png(&image.encode_png().unwrap()).unwrap();
    assert_eq!(decoded, image);
}
