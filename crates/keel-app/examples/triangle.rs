//! The debug triangle in a window, spinning at a fixed simulation rate.
//!
//! ```sh
//! cargo run -p keel-app --example triangle
//! cargo run -p keel-app --example triangle -- --screenshot target/keel/window.png
//! cargo run -p keel-cli -- web run --example triangle --screenshot target/keel/web.png
//! ```

use keel_app::{Color, Config, Context, Frame, Game, Inspector, Setup, Simulation, Tick, wgpu};
use keel_render::debug::TrianglePipeline;

/// Seconds of simulated time, advanced only by fixed steps.
struct Clock {
    time: f64,
}

impl Simulation for Clock {
    fn new(_: &mut Setup<'_>) -> Self {
        Self { time: 0.0 }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        self.time += tick.dt;
    }

    fn inspect(&self, s: &mut Inspector<'_>) {
        s.field("time", self.time);
    }
}

struct Triangle {
    pipeline: TrianglePipeline,
}

impl Game for Triangle {
    type Sim = Clock;

    fn new(ctx: &Context<'_>, _: &Clock) -> Self {
        Self {
            pipeline: TrianglePipeline::new(ctx.gpu, ctx.surface_format),
        }
    }

    fn clear_color(&self, frame: &Frame<'_, Clock>) -> Color {
        // Slowly pulsing background, driven by simulated time.
        let t = (frame.sim.time * 0.5).sin() as f32 * 0.5 + 0.5;
        Color::rgb(0.01, 0.01 + 0.02 * t, 0.03)
    }

    fn render(&mut self, pass: &mut wgpu::RenderPass<'_>) {
        self.pipeline.draw(pass);
    }
}

fn main() {
    keel_app::launch::<Triangle>(Config::new("Keel triangle"));
}
