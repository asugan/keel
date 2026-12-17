//! Opens a real window, renders a few frames and checks the screenshot.
//!
//! winit needs the main thread, so this test runs without the libtest
//! harness (`harness = false`). Skips when there is no display.

use keel_app::{Color, Config, Context, Game, wgpu};
use keel_render::Image;
use keel_render::debug::TrianglePipeline;

struct Triangle {
    pipeline: TrianglePipeline,
    steps: u64,
}

impl Game for Triangle {
    fn new(ctx: &Context<'_>) -> Self {
        Self {
            pipeline: TrianglePipeline::new(ctx.gpu, ctx.surface_format),
            steps: 0,
        }
    }

    fn update(&mut self, _step: f64) {
        self.steps += 1;
    }

    fn clear_color(&self) -> Color {
        Color::from_srgb8(10, 20, 30, 255)
    }

    fn render(&mut self, pass: &mut wgpu::RenderPass<'_>) {
        self.pipeline.draw(pass);
    }
}

fn main() {
    let has_display = ["DISPLAY", "WAYLAND_DISPLAY"]
        .iter()
        .any(|var| std::env::var_os(var).is_some_and(|v| !v.is_empty()));
    if cfg!(target_os = "linux") && !has_display {
        println!("window test skipped: no DISPLAY or WAYLAND_DISPLAY");
        return;
    }

    let path = std::env::temp_dir().join(format!("keel-window-test-{}.png", std::process::id()));
    let config = Config::new("keel window test")
        .parse_from(
            [
                "--frames",
                "10",
                "--size",
                "200x150",
                "--screenshot",
                path.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap()
        .unwrap();

    let report = keel_app::run::<Triangle>(config).unwrap_or_else(|err| panic!("{err}"));

    assert_eq!(report.frames, 10);
    assert_eq!(report.screenshot.as_deref(), Some(path.as_path()));
    assert!(report.error.is_none());

    let image = Image::decode_png(&std::fs::read(&path).unwrap()).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(
        (image.width(), image.height()),
        (report.width, report.height)
    );

    // Corners are the clear colour, whatever the window size.
    let (w, h) = (image.width(), image.height());
    for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
        assert_eq!(image.pixel(x, y), [10, 20, 30, 255], "corner ({x}, {y})");
    }
    // The centroid of the triangle is an even mix of red, green and blue.
    let [r, g, b, _] = image.pixel(w / 2, h * 7 / 12);
    for c in [r, g, b] {
        assert!((130..=180).contains(&c), "centroid {:?}", [r, g, b]);
    }

    println!("window test passed: {}", report.to_json());
}
