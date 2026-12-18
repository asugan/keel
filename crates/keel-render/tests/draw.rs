//! The game-facing drawing API on a real (or software) GPU: cameras, text
//! and sprites checked pixel by pixel.
//!
//! Without a GPU: `WGPU_ADAPTER_NAME=llvmpipe cargo test -p keel-render`.

use std::sync::OnceLock;

use keel_render::{
    Camera2d, Color, Draw, Filter, Gpu, Image, OffscreenTarget, Painter, Sprite, SpriteBatch,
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

fn painter() -> Painter {
    Painter::new(gpu(), OffscreenTarget::FORMAT)
}

/// Runs one frame of `draw` on `painter` and renders it.
fn frame(
    painter: &mut Painter,
    width: u32,
    height: u32,
    draw: impl FnOnce(&mut Draw<'_>),
) -> Image {
    let gpu = gpu();
    draw(&mut painter.begin(width, height));
    painter.prepare(gpu);
    let target = OffscreenTarget::new(gpu, width, height);
    target
        .render(gpu, painter.clear_color(), |pass| painter.render(pass))
        .unwrap()
}

fn assert_pixels(image: &Image, expected: impl Fn(u32, u32) -> [u8; 4]) {
    for y in 0..image.height() {
        for x in 0..image.width() {
            assert_eq!(image.pixel(x, y), expected(x, y), "pixel ({x}, {y})");
        }
    }
}

const RED_C: Color = Color::rgb(1.0, 0.0, 0.0);
const GREEN_C: Color = Color::rgb(0.0, 1.0, 0.0);

#[test]
fn default_camera_is_one_unit_per_pixel() {
    let image = frame(&mut painter(), 16, 16, |d| {
        d.rect([2.0, 3.0], [4.0, 5.0], RED_C);
    });
    assert_pixels(&image, |x, y| match (x, y) {
        (2..6, 3..8) => RED,
        _ => BG,
    });
}

#[test]
fn fit_keeps_the_aspect_and_shows_more_on_the_long_side() {
    let mut painter = painter();
    let mut visible = None;
    // A 16×9 area in a 32×24 window: 2 pixels per unit, 1.5 units extra
    // above and below.
    let image = frame(&mut painter, 32, 24, |d| {
        d.fit([16.0, 9.0]);
        visible = Some(d.visible());
        d.rect([0.0, 0.0], [16.0, 9.0], RED_C);
    });
    assert_eq!(visible, Some(([0.0, -1.5], [16.0, 10.5])));
    assert_pixels(&image, |_, y| if (3..21).contains(&y) { RED } else { BG });
}

#[test]
fn visible_matches_the_table_of_window_shapes() {
    let mut painter = painter();
    for (window, size) in [
        ((1280, 720), [320.0, 180.0]),
        ((800, 600), [320.0, 240.0]),
        ((2560, 1080), [2560.0 / 6.0, 180.0]),
        ((720, 1280), [320.0, 1280.0 / 2.25]),
    ] {
        let mut d = painter.begin(window.0, window.1);
        d.fit([320.0, 180.0]);
        let (min, max) = d.visible();
        let shown = [max[0] - min[0], max[1] - min[1]];
        for axis in 0..2 {
            assert!(
                (shown[axis] - size[axis]).abs() < 1e-3,
                "{window:?}: {shown:?}"
            );
            // Centred on the field.
            let centre = (min[axis] + max[axis]) / 2.0;
            assert!((centre - [160.0, 90.0][axis]).abs() < 1e-3, "{window:?}");
        }
    }
}

#[test]
fn camera_never_stretches_its_viewport() {
    // A 16×8 viewport in a 32×32 window: 2 pixels per unit on both axes, so
    // a 4×4 square stays square.
    let image = frame(&mut painter(), 32, 32, |d| {
        d.camera(Camera2d::new([8.0, 4.0], [16.0, 8.0]));
        assert_eq!(d.visible(), ([0.0, -4.0], [16.0, 12.0]));
        d.rect([0.0, 0.0], [4.0, 4.0], RED_C);
    });
    assert_pixels(&image, |x, y| match (x, y) {
        (0..8, 8..16) => RED,
        _ => BG,
    });
}

#[test]
fn zoom_shows_a_smaller_area() {
    let image = frame(&mut painter(), 16, 16, |d| {
        let mut camera = Camera2d::new([8.0, 8.0], [16.0, 16.0]);
        camera.zoom = 2.0;
        d.camera(camera);
        assert_eq!(d.visible(), ([4.0, 4.0], [12.0, 12.0]));
        d.rect([4.0, 4.0], [2.0, 2.0], RED_C);
    });
    assert_pixels(&image, |x, y| match (x, y) {
        (0..4, 0..4) => RED,
        _ => BG,
    });
}

#[test]
fn a_camera_applies_to_what_is_drawn_after_it() {
    let image = frame(&mut painter(), 16, 16, |d| {
        d.fit([8.0, 8.0]);
        d.rect([0.0, 0.0], [2.0, 2.0], RED_C); // 4×4 pixels
        d.camera(Camera2d::screen(16, 16));
        d.rect([12.0, 12.0], [2.0, 2.0], GREEN_C); // 2×2 pixels
    });
    assert_pixels(&image, |x, y| match (x, y) {
        (0..4, 0..4) => RED,
        (12..14, 12..14) => GREEN,
        _ => BG,
    });
}

#[test]
fn each_frame_starts_with_the_pixel_camera_and_black() {
    let mut painter = painter();
    frame(&mut painter, 16, 16, |d| {
        d.clear(Color::WHITE);
        d.fit([4.0, 4.0]);
    });
    let image = frame(&mut painter, 16, 16, |d| {
        d.rect([0.0, 0.0], [1.0, 1.0], RED_C);
    });
    assert_pixels(&image, |x, y| if (x, y) == (0, 0) { RED } else { BG });
}

#[test]
fn clear_sets_the_background_and_the_last_call_wins() {
    let mut painter = painter();
    let image = frame(&mut painter, 4, 4, |d| {
        d.rect([0.0, 0.0], [1.0, 1.0], RED_C);
        d.clear(Color::WHITE);
        d.clear(Color::rgb(0.0, 0.0, 1.0));
    });
    // Clearing later does not erase what was drawn before.
    assert_pixels(&image, |x, y| if (x, y) == (0, 0) { RED } else { BLUE });
}

/// The pixels of a character in the 5×8 font, as `#` and `.` rows.
fn glyph_rows(rows: [&str; 8]) -> impl Fn(u32, u32) -> bool {
    move |x, y| rows[y as usize].as_bytes()[x as usize] == b'#'
}

const ONE: [&str; 8] = [
    ".....", "..#..", ".##..", "..#..", "..#..", "..#..", ".###.", ".....",
];

#[test]
fn text_draws_the_font_at_one_pixel_per_font_pixel() {
    let mut size = [0.0; 2];
    let image = frame(&mut painter(), 12, 10, |d| {
        size = d.text([1.0, 1.0], 1, 8.0, Color::WHITE);
    });
    assert_eq!(size, [5.0, 8.0]);
    let one = glyph_rows(ONE);
    assert_pixels(&image, |x, y| {
        let inside = (1..6).contains(&x) && (1..9).contains(&y);
        if inside && one(x - 1, y - 1) {
            WHITE
        } else {
            BG
        }
    });
}

#[test]
fn text_scales_with_height_and_camera() {
    // Height 8 through a 2× camera and height 16 through the pixel camera
    // give the same pixels: each font pixel is a 2×2 block.
    let a = frame(&mut painter(), 24, 20, |d| {
        d.fit([12.0, 10.0]);
        d.text([1.0, 1.0], "1", 8.0, Color::WHITE);
    });
    let b = frame(&mut painter(), 24, 20, |d| {
        d.text([2.0, 2.0], "1", 16.0, Color::WHITE);
    });
    assert_eq!(a.pixels(), b.pixels());
    let one = glyph_rows(ONE);
    assert_pixels(&b, |x, y| {
        let inside = (2..12).contains(&x) && (2..18).contains(&y);
        if inside && one((x - 2) / 2, (y - 2) / 2) {
            WHITE
        } else {
            BG
        }
    });
}

#[test]
fn text_is_tinted_and_lays_out_lines() {
    let mut painter = painter();
    let mut drawn = [0.0; 2];
    let mut measured = [0.0; 2];
    let image = frame(&mut painter, 16, 20, |d| {
        measured = d.text_size("11\n1", 8.0);
        drawn = d.text([0.0, 0.0], format_args!("{}{}\n{}", 1, 1, 1), 8.0, RED_C);
    });
    assert_eq!(drawn, measured);
    assert_eq!(drawn, [10.0, 16.0]);
    let one = glyph_rows(ONE);
    assert_pixels(&image, |x, y| {
        let lit = match (x, y) {
            (0..10, 0..8) => one(x % 5, y),
            (0..5, 8..16) => one(x, y - 8),
            _ => false,
        };
        if lit { RED } else { BG }
    });
}

#[test]
fn text_size_counts_cells_in_camera_units() {
    let mut painter = painter();
    let mut d = painter.begin(100, 100);
    d.fit([50.0, 50.0]);
    assert_eq!(d.text_size("SCORE 12", 8.0), [40.0, 8.0]);
    assert_eq!(d.text_size("", 8.0), [0.0, 8.0]);
    assert_eq!(d.text_size("ab\n", 16.0), [20.0, 32.0]);
    assert_eq!(d.text_size(42u32, 4.0), [5.0, 4.0]);
    // A rounded origin moves the glyphs, not the size.
    assert_eq!(
        d.text([0.3, 0.3], "SCORE 12", 8.0, Color::WHITE),
        [40.0, 8.0]
    );
}

#[test]
fn unknown_characters_and_spaces_take_one_cell() {
    let mut painter = painter();
    assert_eq!(painter.begin(10, 10).text_size("ş é\t", 8.0), [20.0, 8.0]);
    painter
        .begin(10, 10)
        .text([0.0, 0.0], "a b", 8.0, Color::WHITE);
    assert_eq!(painter.len(), 2, "spaces queue nothing");
}

#[test]
fn rects_and_text_share_one_draw_call() {
    let mut painter = painter();
    {
        let mut d = painter.begin(64, 64);
        d.rect([0.0, 0.0], [64.0, 64.0], RED_C);
        d.fit([32.0, 32.0]);
        d.text([0.0, 0.0], "SCORE 3", 8.0, Color::WHITE);
        d.rect([0.0, 20.0], [4.0, 4.0], GREEN_C);
    }
    assert_eq!(painter.draw_calls(), 1);
}

#[test]
fn sprites_use_regions_and_flips() {
    let mut painter = painter();
    let strip = Image::from_rgba8(4, 1, [RED, GREEN, BLUE, WHITE].concat());
    let tex = painter.add_texture(gpu(), &strip, Filter::Nearest).unwrap();
    let image = frame(&mut painter, 4, 4, |d| {
        d.fit([2.0, 2.0]);
        d.sprite(Sprite::new(tex, [0.0, 0.0], [1.0, 1.0]).with_region(1, 0, 1, 1));
        d.sprite(
            Sprite::new(tex, [0.0, 1.0], [2.0, 1.0])
                .flip_x(true)
                .with_region(1, 0, 2, 1),
        );
    });
    assert_pixels(&image, |x, y| match (x, y) {
        (0..2, 0..2) => GREEN,
        (0..2, 2..4) => BLUE,
        (2..4, 2..4) => GREEN,
        _ => BG,
    });
}

#[test]
fn rotated_sprites_match_the_sprite_batch() {
    // With an aspect-keeping camera, moving the camera to the CPU must not
    // change rotated geometry: compare against SpriteBatch with the same
    // camera, within GPU rounding.
    let gpu = gpu();
    let (w, h) = (96, 64);
    let camera = Camera2d::new([30.0, 20.0], [60.0, 40.0]);
    let sprites = |tex| {
        (0..12).map(move |i| {
            let i = i as f32;
            Sprite::new(tex, [5.0 + i * 4.5, 10.0 + (i * 1.7) % 20.0], [7.0, 3.0])
                .with_pivot([0.5, 0.5])
                .with_rotation(i * 0.37)
                .with_color(Color::rgb(1.0, 0.5, 0.25))
        })
    };
    let checker = Image::from_rgba8(2, 2, [RED, GREEN, BLUE, WHITE].concat());

    let mut painter = painter();
    let tex = painter.add_texture(gpu, &checker, Filter::Nearest).unwrap();
    let drawn = frame(&mut painter, w, h, |d| {
        d.camera(camera);
        sprites(tex).for_each(|s| d.sprite(s));
    });

    let mut batch = SpriteBatch::new(gpu, OffscreenTarget::FORMAT);
    let tex = batch.add_texture(gpu, &checker, Filter::Nearest).unwrap();
    sprites(tex).for_each(|s| batch.push(&s));
    batch.prepare(gpu, &camera);
    let target = OffscreenTarget::new(gpu, w, h);
    let batched = target
        .render(gpu, Color::BLACK, |pass| batch.draw(pass))
        .unwrap();

    // Edge pixels may flip between the two by float rounding; count them.
    let differing = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let (a, b) = (drawn.pixel(x, y), batched.pixel(x, y));
            a.iter().zip(b).any(|(&a, b)| a.abs_diff(b) > 1)
        })
        .count();
    let lit = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .filter(|&(x, y)| batched.pixel(x, y) != BG)
        .count();
    assert!(lit > 300, "the sprites cover {lit} pixels");
    assert!(differing <= 4, "{differing} of {lit} pixels differ");
}

#[test]
fn rendering_a_prepared_frame_twice_gives_the_same_image() {
    let gpu = gpu();
    let mut painter = painter();
    {
        let mut d = painter.begin(32, 16);
        d.clear(Color::rgb(0.1, 0.2, 0.3));
        d.fit([16.0, 8.0]);
        d.text([1.0, 0.0], "AB", 8.0, Color::WHITE);
    }
    painter.prepare(gpu);
    let target = OffscreenTarget::new(gpu, 32, 16);
    let render = || {
        target
            .render(gpu, painter.clear_color(), |pass| painter.render(pass))
            .unwrap()
    };
    assert_eq!(render().pixels(), render().pixels());
}

#[test]
#[should_panic(expected = "camera area must be positive and finite")]
fn an_empty_camera_area_is_refused() {
    let mut painter = painter();
    painter.begin(8, 8).fit([0.0, 10.0]);
}

/// Linear intensity of an sRGB byte.
fn linear(c: u8) -> f64 {
    let c = f64::from(c) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Distance from `center` to the centre of pixel `(x, y)`.
fn distance(center: [f64; 2], x: u32, y: u32) -> f64 {
    (f64::from(x) + 0.5 - center[0]).hypot(f64::from(y) + 0.5 - center[1])
}

/// Checks a circle's or ring's pixels: `color` well inside the band
/// `inner..outer` (pixels from `center`), background well outside it,
/// only a blend of the two within a pixel of its edges, and the covered
/// area (in linear light) within 1% of the band's.
fn assert_band(image: &Image, center: [f64; 2], inner: f64, outer: f64, color: [u8; 4]) {
    let channel = color.iter().position(|&c| c == 255).unwrap();
    let mut area = 0.0;
    for y in 0..image.height() {
        for x in 0..image.width() {
            let (px, d) = (image.pixel(x, y), distance(center, x, y));
            area += linear(px[channel]);
            if d < outer - 1.0 && d > inner + 1.0 {
                assert_eq!(px, color, "pixel ({x}, {y}) at distance {d:.2}");
            } else if d > outer + 1.0 || d < inner - 1.0 {
                assert_eq!(px, BG, "pixel ({x}, {y}) at distance {d:.2}");
            } else {
                let other = (0..3).filter(|&c| c != channel);
                assert!(other.map(|c| px[c]).all(|c| c == 0), "({x}, {y}): {px:?}");
            }
        }
    }
    let expected = std::f64::consts::PI * (outer * outer - inner * inner);
    assert!(
        (area - expected).abs() < expected * 0.01,
        "covered {area:.1} pixels, expected {expected:.1}"
    );
}

#[test]
fn circles_are_round_with_one_pixel_edges() {
    let image = frame(&mut painter(), 64, 64, |d| {
        d.circle([32.0, 32.0], 20.0, RED_C);
    });
    assert_band(&image, [32.0, 32.0], 0.0, 20.0, RED);
}

#[test]
fn rings_draw_inwards_from_the_radius() {
    let image = frame(&mut painter(), 64, 64, |d| {
        d.ring([30.0, 33.0], 24.0, 6.0, GREEN_C);
    });
    assert_band(&image, [30.0, 33.0], 18.0, 24.0, GREEN);
}

#[test]
fn rings_follow_the_camera() {
    // 3 window pixels per unit: a ring of radius 9 and width 2 at (10, 10)
    // covers 21..27 pixels around (30, 30).
    let image = frame(&mut painter(), 60, 60, |d| {
        d.fit([20.0, 20.0]);
        d.ring([10.0, 10.0], 9.0, 2.0, RED_C);
    });
    assert_band(&image, [30.0, 30.0], 21.0, 27.0, RED);
}

#[test]
fn circles_blend_in_call_order_and_share_the_draw_call() {
    let mut painter = painter();
    let image = frame(&mut painter, 32, 32, |d| {
        d.rect([0.0, 0.0], [32.0, 32.0], RED_C);
        d.circle([16.0, 16.0], 10.0, GREEN_C);
        d.ring([16.0, 16.0], 10.0, 3.0, Color::rgba(0.0, 0.0, 1.0, 0.5));
        d.text([0.0, 0.0], "A", 8.0, Color::WHITE);
    });
    assert_eq!(painter.draw_calls(), 1);
    assert_eq!(image.pixel(31, 31), RED, "outside the circle");
    assert_eq!(image.pixel(16, 16), GREEN, "inside the ring's hole");
    // Half blue over green in linear light: 0.5 green, 0.5 blue.
    let [r, g, b, _] = image.pixel(16, 24);
    assert_eq!(r, 0);
    assert!(g.abs_diff(188) <= 1 && b.abs_diff(188) <= 1, "{g} {b}");
}

#[test]
fn a_ring_as_wide_as_its_radius_is_a_circle_and_empty_ones_draw_nothing() {
    let mut painter = painter();
    let ring = frame(&mut painter, 32, 32, |d| {
        d.ring([16.0, 16.0], 10.0, 15.0, RED_C)
    });
    let circle = frame(&mut painter, 32, 32, |d| {
        d.circle([16.0, 16.0], 10.0, RED_C)
    });
    assert_eq!(ring.pixels(), circle.pixels());
    {
        let mut d = painter.begin(32, 32);
        d.circle([16.0, 16.0], 0.0, RED_C);
        d.circle([16.0, 16.0], -3.0, RED_C);
        d.ring([16.0, 16.0], 10.0, 0.0, RED_C);
        d.circle([16.0, 16.0], f32::NAN, RED_C);
    }
    assert!(painter.is_empty());
}
