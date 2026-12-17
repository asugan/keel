//! Opens a real window, renders a few frames and checks the screenshot:
//! `Game::draw` output with a custom pipeline (`Game::render`) on top.
//!
//! winit needs the main thread, so this test runs without the libtest
//! harness (`harness = false`). Skips when there is no display.

use keel_app::{Color, Config, Context, Diagnostic, Draw, Frame, Game, wgpu};
use keel_render::Image;
use keel_render::debug::TrianglePipeline;

struct Triangle {
    pipeline: TrianglePipeline,
}

impl Game for Triangle {
    type Sim = ();

    fn new(ctx: &mut Context<'_>, _: &()) -> Result<Self, Diagnostic> {
        Ok(Self {
            pipeline: TrianglePipeline::new(ctx.gpu(), ctx.surface_format()),
        })
    }

    fn draw(&mut self, d: &mut Draw<'_>, _: &Frame<'_, ()>) {
        d.clear(Color::from_srgb8(10, 20, 30, 255));
        d.rect([10.0, 10.0], [10.0, 10.0], Color::rgb(1.0, 0.0, 0.0));
        // Under the triangle, which `render` draws on top.
        let (min, max) = d.visible();
        let centre = [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0];
        d.rect(
            [centre[0] - 4.0, centre[1] - 4.0],
            [8.0, 16.0],
            Color::rgb(0.0, 1.0, 0.0),
        );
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
    assert_eq!(image.pixel(15, 15), [255, 0, 0, 255], "drawn rectangle");
    // The centroid of the triangle is an even mix of red, green and blue.
    let [r, g, b, _] = image.pixel(w / 2, h * 7 / 12);
    for c in [r, g, b] {
        assert!((130..=180).contains(&c), "centroid {:?}", [r, g, b]);
    }

    println!("window test passed: {}", report.to_json());
}
