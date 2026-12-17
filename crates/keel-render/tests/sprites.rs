//! Sprite batch rendering on a real (or software) GPU, checked pixel by pixel.
//!
//! Without a GPU: `WGPU_ADAPTER_NAME=llvmpipe cargo test -p keel-render`.

use std::f32::consts::FRAC_PI_2;
use std::sync::OnceLock;

use keel_render::{
    Camera2d, Color, Filter, Gpu, Image, OffscreenTarget, RenderError, Sprite, SpriteBatch,
};

const BG: [u8; 4] = [0, 0, 0, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| {
        let gpu = Gpu::new_blocking().unwrap_or_else(|err| panic!("{err}"));
        eprintln!("adapter: {:?}", gpu.adapter_summary());
        gpu
    })
}

fn batch() -> SpriteBatch {
    SpriteBatch::new(gpu(), OffscreenTarget::FORMAT)
}

/// Uploads the queued sprites with `camera` (default: one unit per pixel)
/// and renders them over `clear`.
fn render(
    batch: &mut SpriteBatch,
    width: u32,
    height: u32,
    clear: Color,
    camera: Option<Camera2d>,
) -> Image {
    let gpu = gpu();
    let target = OffscreenTarget::new(gpu, width, height);
    batch.prepare(gpu, &camera.unwrap_or(Camera2d::screen(width, height)));
    target.render(gpu, clear, |pass| batch.draw(pass)).unwrap()
}

fn image(width: u32, height: u32, pixels: &[[u8; 4]]) -> Image {
    Image::from_rgba8(width, height, pixels.concat())
}

/// Asserts every pixel: `expected(x, y)` inside, exact match.
fn assert_pixels(image: &Image, expected: impl Fn(u32, u32) -> [u8; 4]) {
    for y in 0..image.height() {
        for x in 0..image.width() {
            assert_eq!(image.pixel(x, y), expected(x, y), "pixel ({x}, {y})");
        }
    }
}

fn close(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(&a, b)| a.abs_diff(b) <= 1)
}

#[test]
fn rect_covers_exactly_its_pixels() {
    let mut batch = batch();
    batch.rect([2.0, 3.0], [4.0, 5.0], Color::rgb(1.0, 0.0, 0.0));
    let image = render(&mut batch, 16, 16, Color::BLACK, None);
    assert_pixels(&image, |x, y| {
        if (2..6).contains(&x) && (3..8).contains(&y) {
            RED
        } else {
            BG
        }
    });
}

#[test]
fn nearest_filter_scales_texels_to_blocks() {
    let mut batch = batch();
    let tex = batch
        .add_texture(
            gpu(),
            &image(2, 2, &[RED, GREEN, BLUE, WHITE]),
            Filter::Nearest,
        )
        .unwrap();
    assert_eq!(batch.texture_size(tex), (2, 2));
    batch.push(&Sprite::new(tex, [4.0, 4.0], [8.0, 8.0]));
    let image = render(&mut batch, 16, 16, Color::BLACK, None);
    assert_pixels(&image, |x, y| match (x, y) {
        (4..8, 4..8) => RED,
        (8..12, 4..8) => GREEN,
        (4..8, 8..12) => BLUE,
        (8..12, 8..12) => WHITE,
        _ => BG,
    });
}

#[test]
fn uv_rect_selects_a_frame_and_flip_mirrors_it() {
    let mut batch = batch();
    let strip = image(4, 1, &[RED, GREEN, BLUE, WHITE]);
    let tex = batch.add_texture(gpu(), &strip, Filter::Nearest).unwrap();
    let uv = batch.uv_rect(tex, 1, 0, 2, 1);
    assert_eq!(uv, [0.25, 0.0, 0.75, 1.0]);

    batch.push(&Sprite::new(tex, [0.0, 0.0], [2.0, 1.0]).with_uv(uv));
    batch.push(
        &Sprite::new(tex, [0.0, 1.0], [2.0, 1.0])
            .with_uv(uv)
            .flip_x(true),
    );
    let image = render(&mut batch, 2, 2, Color::BLACK, None);
    assert_pixels(&image, |x, y| match (x, y) {
        (0, 0) | (1, 1) => GREEN,
        _ => BLUE,
    });
}

#[test]
fn tint_multiplies_the_texture() {
    let mut batch = batch();
    let tex = batch
        .add_texture(gpu(), &image(1, 1, &[WHITE]), Filter::Nearest)
        .unwrap();
    batch.push(&Sprite::new(tex, [0.0, 0.0], [4.0, 4.0]).with_color(Color::rgb(0.0, 1.0, 0.0)));
    let image = render(&mut batch, 4, 4, Color::BLACK, None);
    assert_pixels(&image, |_, _| GREEN);
}

#[test]
fn alpha_blends_in_linear_space() {
    let mut batch = batch();
    // Half-transparent white over black: linear 0.5, which is sRGB 188.
    batch.rect([0.0, 0.0], [4.0, 4.0], Color::rgba(1.0, 1.0, 1.0, 0.5));
    let image = render(&mut batch, 4, 4, Color::BLACK, None);
    let px = image.pixel(1, 1);
    assert!(close(px, [188, 188, 188, 255]), "{px:?}");

    // A half-transparent texel blends the same way as a tinted rect.
    let mut batch = batch_with_texel([255, 255, 255, 128]);
    let image = render(&mut batch, 4, 4, Color::BLACK, None);
    let px = image.pixel(1, 1);
    assert!(close(px, [188, 188, 188, 255]), "{px:?}");
}

fn batch_with_texel(texel: [u8; 4]) -> SpriteBatch {
    let mut batch = batch();
    let tex = batch
        .add_texture(gpu(), &image(1, 1, &[texel]), Filter::Nearest)
        .unwrap();
    batch.push(&Sprite::new(tex, [0.0, 0.0], [4.0, 4.0]));
    batch
}

#[test]
fn linear_filtering_does_not_bleed_hidden_colour() {
    // An opaque green texel next to a fully transparent one that still
    // stores red, stretched with linear filtering. Premultiplying on upload
    // zeroes the hidden red, so no red appears in the blended edge.
    let mut batch = batch();
    let tex = batch
        .add_texture(
            gpu(),
            &image(2, 1, &[GREEN, [255, 0, 0, 0]]),
            Filter::Linear,
        )
        .unwrap();
    batch.push(&Sprite::new(tex, [0.0, 0.0], [32.0, 4.0]));
    let image = render(&mut batch, 32, 4, Color::BLACK, None);
    let mut last_green = 255;
    for x in 0..32 {
        let [r, g, b, _] = image.pixel(x, 2);
        assert_eq!((r, b), (0, 0), "pixel ({x}, 2) has red or blue");
        assert!(g <= last_green, "green fades monotonically at x = {x}");
        last_green = g;
    }
    assert_eq!(image.pixel(0, 2), GREEN);
    assert_eq!(image.pixel(31, 2), BG);
}

#[test]
fn linear_filtering_does_not_darken_transparent_edges() {
    // Opaque white next to transparent black over a white background: the
    // edge must stay white, not show a grey fringe.
    let mut batch = batch();
    let tex = batch
        .add_texture(gpu(), &image(2, 1, &[WHITE, [0, 0, 0, 0]]), Filter::Linear)
        .unwrap();
    batch.push(&Sprite::new(tex, [0.0, 0.0], [32.0, 4.0]));
    let image = render(&mut batch, 32, 4, Color::WHITE, None);
    for x in 0..32 {
        let px = image.pixel(x, 2);
        assert!(close(px, WHITE), "pixel ({x}, 2) is {px:?}");
    }
}

#[test]
fn later_sprites_draw_on_top_and_runs_share_draw_calls() {
    let mut batch = batch();
    let red = batch
        .add_texture(gpu(), &image(1, 1, &[RED]), Filter::Nearest)
        .unwrap();
    let blue = batch
        .add_texture(gpu(), &image(1, 1, &[BLUE]), Filter::Nearest)
        .unwrap();

    batch.push(&Sprite::new(red, [0.0, 0.0], [4.0, 4.0]));
    batch.push(&Sprite::new(red, [4.0, 0.0], [4.0, 4.0]));
    batch.push(&Sprite::new(blue, [2.0, 0.0], [4.0, 4.0]));
    batch.push(&Sprite::new(red, [5.0, 0.0], [1.0, 4.0]));
    assert_eq!(batch.len(), 4);
    assert_eq!(batch.draw_calls(), 3);

    let image = render(&mut batch, 8, 4, Color::BLACK, None);
    assert_pixels(&image, |x, _| match x {
        2..5 => BLUE,
        _ => RED,
    });
}

#[test]
fn rotation_turns_around_the_pivot() {
    let mut batch = batch();
    // An 8×2 bar centred on (8, 8), turned a quarter: now 2 wide, 8 tall.
    batch.push(
        &Sprite::new(batch.white(), [8.0, 8.0], [8.0, 2.0])
            .with_pivot([0.5, 0.5])
            .with_rotation(FRAC_PI_2)
            .with_color(Color::rgb(1.0, 0.0, 0.0)),
    );
    let image = render(&mut batch, 16, 16, Color::BLACK, None);
    // Skip pixels on the edges, where float error in cos(π/2) may decide.
    assert_pixels(&image, |x, y| {
        let inside = (7..9).contains(&x) && (4..12).contains(&y);
        let edge = (6..10).contains(&x) && (3..13).contains(&y) && !inside;
        if edge {
            image.pixel(x, y)
        } else if inside {
            RED
        } else {
            BG
        }
    });
    assert_eq!(image.pixel(8, 4), RED);
    assert_eq!(image.pixel(4, 8), BG);
}

#[test]
fn camera_zoom_and_centre_move_the_view() {
    let mut batch = batch();
    batch.rect([0.0, 0.0], [2.0, 2.0], Color::rgb(0.0, 0.0, 1.0));
    batch.rect([6.0, 6.0], [2.0, 2.0], Color::rgb(0.0, 1.0, 0.0));
    let mut camera = Camera2d::new([4.0, 4.0], [16.0, 16.0]);
    camera.zoom = 2.0;
    assert_eq!(camera.visible_area(), ([0.0, 0.0], [8.0, 8.0]));

    let image = render(&mut batch, 16, 16, Color::BLACK, Some(camera));
    assert_pixels(&image, |x, y| match (x, y) {
        (0..4, 0..4) => BLUE,
        (12..16, 12..16) => GREEN,
        _ => BG,
    });
}

#[test]
fn many_sprites_render_in_one_draw_call() {
    let (w, h) = (200u32, 100u32);
    let mut batch = batch();
    let color = |x: u32, y: u32| [(x * 255 / w) as u8, (y * 255 / h) as u8, 77, 255];

    // Grow the instance buffer in steps: a few sprites first, then 20 000.
    batch.rect([0.0, 0.0], [1.0, 1.0], Color::WHITE);
    render(&mut batch, w, h, Color::BLACK, None);
    batch.clear();

    for y in 0..h {
        for x in 0..w {
            let [r, g, b, a] = color(x, y);
            batch.rect(
                [x as f32, y as f32],
                [1.0, 1.0],
                Color::from_srgb8(r, g, b, a),
            );
        }
    }
    assert_eq!(batch.len(), 20_000);
    assert_eq!(batch.draw_calls(), 1);
    let image = render(&mut batch, w, h, Color::BLACK, None);
    assert_pixels(&image, color);
}

#[test]
fn cleared_batch_draws_nothing() {
    let mut batch = batch();
    batch.rect([0.0, 0.0], [4.0, 4.0], Color::WHITE);
    render(&mut batch, 4, 4, Color::BLACK, None);
    batch.clear();
    assert!(batch.is_empty());
    let image = render(&mut batch, 4, 4, Color::BLACK, None);
    assert_pixels(&image, |_, _| BG);
}

#[test]
fn rendering_is_deterministic() {
    let draw = || {
        let mut batch = batch();
        for i in 0..50 {
            let f = i as f32;
            batch.push(
                &Sprite::new(batch.white(), [f * 1.3, f * 0.7], [10.0, 6.0])
                    .with_pivot([0.5, 0.5])
                    .with_rotation(f * 0.37)
                    .with_color(Color::rgba(f / 50.0, 0.5, 1.0 - f / 50.0, 0.6)),
            );
        }
        render(&mut batch, 64, 48, Color::BLACK, None)
    };
    assert_eq!(draw(), draw());
}

#[test]
fn oversized_texture_is_an_error() {
    let mut batch = batch();
    let max = gpu().device().limits().max_texture_dimension_2d;
    let tall = Image::from_rgba8(1, max + 1, vec![0; (max as usize + 1) * 4]);
    let err = batch
        .add_texture(gpu(), &tall, Filter::Nearest)
        .unwrap_err();
    assert!(matches!(err, RenderError::Texture(_)), "{err}");
}
