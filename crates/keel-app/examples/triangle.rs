//! The debug triangle in a window, spinning at a fixed simulation rate.
//!
//! ```sh
//! cargo run -p keel-app --example triangle
//! cargo run -p keel-app --example triangle -- --screenshot target/keel/window.png
//! ```

use keel_app::{Color, Config, Context, Game, wgpu};
use keel_render::debug::TrianglePipeline;

struct Triangle {
    pipeline: TrianglePipeline,
    /// Seconds of simulated time, advanced only by fixed steps.
    time: f64,
}

impl Game for Triangle {
    fn new(ctx: &Context<'_>) -> Self {
        Self {
            pipeline: TrianglePipeline::new(ctx.gpu, ctx.surface_format),
            time: 0.0,
        }
    }

    fn update(&mut self, step: f64) {
        self.time += step;
    }

    fn clear_color(&self) -> Color {
        // Slowly pulsing background, driven by simulated time.
        let t = (self.time * 0.5).sin() as f32 * 0.5 + 0.5;
        Color::rgb(0.01, 0.01 + 0.02 * t, 0.03)
    }

    fn render(&mut self, pass: &mut wgpu::RenderPass<'_>) {
        self.pipeline.draw(pass);
    }
}

fn main() {
    let config = Config::new("Keel triangle").parse_args();
    if let Err(err) = keel_app::run::<Triangle>(config) {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
