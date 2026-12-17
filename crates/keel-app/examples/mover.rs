//! A box moved with the arrow keys or WASD: input actions, fixed ticks and
//! interpolated drawing.
//!
//! ```sh
//! cargo run -p keel-app --example mover
//! cargo run -p keel-app --example mover -- --ticks 600 --seed 7 --fields box
//! cargo run -p keel-app --example mover -- --screenshot target/keel/mover.png
//! # Play, then replay what you did headless or in a window:
//! cargo run -p keel-app --example mover -- --record target/keel/mover.replay
//! cargo run -p keel-app --example mover -- --replay target/keel/mover.replay
//! cargo run -p keel-app --example mover -- --replay target/keel/mover.replay --frames 600
//! # Check behaviour with a scenario (input plus expectations on fields):
//! cargo run -p keel-app --example mover -- --scenario crates/keel-app/examples/mover.scenario
//! ```
//!
//! The simulation knows only the actions `left`, `right`, `up` and `down`;
//! the key bindings live in the game. A seeded drift nudges the box each
//! tick, so different seeds give different runs and equal seeds equal ones.

use keel_app::{
    Camera2d, Color, Config, Context, Frame, Game, Inspector, KeyCode, Setup, Simulation,
    SpriteBatch, Tick, wgpu,
};

const WORLD: [f32; 2] = [320.0, 180.0];
const SIZE: f32 = 16.0;

struct Mover {
    position: [f32; 2],
    /// Position before the last tick, for interpolation.
    previous: [f32; 2],
    /// Units per second.
    speed: f32,
}

impl Simulation for Mover {
    const ACTIONS: &'static [&'static str] = &["left", "right", "up", "down"];
    const SETTINGS: &'static [&'static str] = &["KEEL_SPEED"];

    fn new(setup: &mut Setup<'_>) -> Self {
        let start = [WORLD[0] / 2.0, WORLD[1] / 2.0];
        Self {
            position: start,
            previous: start,
            speed: setup.setting("KEEL_SPEED", 90.0),
        }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        let dt = tick.dt32();
        let input = tick.input;
        let mut dir = [input.axis("left", "right"), input.axis("up", "down")];
        let len = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt();
        if len > 0.0 {
            dir = [dir[0] / len, dir[1] / len];
        }
        self.previous = self.position;
        let half = SIZE / 2.0;
        for axis in 0..2 {
            let drift = tick.rng.range_f32(-2.0, 2.0);
            let p = self.position[axis] + (dir[axis] * self.speed + drift) * dt;
            self.position[axis] = p.clamp(half, WORLD[axis] - half);
        }
    }

    /// `previous` only smooths drawing, so it is left out.
    fn inspect(&self, s: &mut Inspector<'_>) {
        s.group("box", |s| {
            s.field("x", self.position[0]);
            s.field("y", self.position[1]);
        });
        s.field("speed", self.speed);
    }
}

struct View {
    batch: SpriteBatch,
}

impl Game for View {
    type Sim = Mover;

    const BINDINGS: &'static [(KeyCode, &'static str)] = &[
        (KeyCode::ArrowLeft, "left"),
        (KeyCode::ArrowRight, "right"),
        (KeyCode::ArrowUp, "up"),
        (KeyCode::ArrowDown, "down"),
        (KeyCode::KeyA, "left"),
        (KeyCode::KeyD, "right"),
        (KeyCode::KeyW, "up"),
        (KeyCode::KeyS, "down"),
    ];

    fn new(ctx: &Context<'_>, _: &Mover) -> Self {
        Self {
            batch: SpriteBatch::new(ctx.gpu, ctx.surface_format),
        }
    }

    fn clear_color(&self, _: &Frame<'_, Mover>) -> Color {
        Color::from_srgb8(24, 26, 34, 255)
    }

    fn prepare(&mut self, ctx: &Context<'_>, frame: &Frame<'_, Mover>) {
        let mover = frame.sim;
        let t = frame.alpha as f32;
        let at = |axis: usize| {
            mover.previous[axis] + (mover.position[axis] - mover.previous[axis]) * t - SIZE / 2.0
        };
        let batch = &mut self.batch;
        batch.clear();
        batch.rect([0.0, 0.0], WORLD, Color::from_srgb8(40, 44, 58, 255));
        batch.rect(
            [at(0), at(1)],
            [SIZE, SIZE],
            Color::from_srgb8(242, 201, 76, 255),
        );

        // Fit the world to the window, letterboxed.
        let (w, h) = ctx.size;
        let scale = (w as f32 / WORLD[0]).min(h as f32 / WORLD[1]);
        let camera = Camera2d::new(
            [WORLD[0] / 2.0, WORLD[1] / 2.0],
            [w as f32 / scale, h as f32 / scale],
        );
        batch.prepare(ctx.gpu, &camera);
    }

    fn render(&mut self, pass: &mut wgpu::RenderPass<'_>) {
        self.batch.draw(pass);
    }
}

fn main() {
    keel_app::launch::<View>(Config::new("Keel mover"));
}
