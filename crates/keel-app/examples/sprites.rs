//! Thousands of bouncing, spinning sprites: a sprite batch stress test.
//!
//! ```sh
//! cargo run --release -p keel-app --example sprites
//! KEEL_SPRITES=100000 cargo run --release -p keel-app --example sprites -- --frames 600 --no-vsync
//! cargo run -p keel-app --example sprites -- --screenshot target/keel/sprites.png
//! KEEL_SPRITES=100000 cargo run --release -p keel-app --example sprites -- --ticks 600
//! cargo run -p keel-cli -- web run --example sprites --frames 600 --setting KEEL_SPRITES=100000
//! ```
//!
//! Textures are generated in code, so the example needs no asset files.
//! The simulation is deterministic: the session's seeded generator (`--seed`),
//! fixed steps and a fixed 960×540 world that the camera fits to the window
//! height. `--ticks` runs it alone, without a window, to time the simulation.

use keel_app::{
    Camera2d, Color, Config, Context, Filter, Frame, Game, Image, Inspector, Setup, Simulation,
    Sprite, SpriteBatch, Tick, wgpu,
};

const WORLD: [f32; 2] = [960.0, 540.0];
const BALL: f32 = 16.0;
const CRATES: usize = 8;

struct Ball {
    position: [f32; 2],
    velocity: [f32; 2],
    rotation: f32,
    spin: f32,
    frame: u32,
}

/// The balls and the clock: everything that moves, without the GPU.
struct World {
    balls: Vec<Ball>,
    time: f32,
}

impl Simulation for World {
    const SETTINGS: &'static [&'static str] = &["KEEL_SPRITES"];

    fn new(setup: &mut Setup<'_>) -> Self {
        let count = setup.setting("KEEL_SPRITES", 10_000usize);
        let rng = &mut *setup.rng;
        let balls = (0..count)
            .map(|i| {
                let angle = rng.next_f32() * std::f32::consts::TAU;
                let speed = rng.range_f32(60.0, 240.0);
                Ball {
                    position: [rng.next_f32() * WORLD[0], rng.next_f32() * WORLD[1]],
                    velocity: [angle.cos() * speed, angle.sin() * speed],
                    rotation: 0.0,
                    spin: rng.range_f32(-4.0, 4.0),
                    frame: (i % 4) as u32,
                }
            })
            .collect();
        Self { balls, time: 0.0 }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        let dt = tick.dt32();
        self.time += dt;
        let half = BALL / 2.0;
        for ball in &mut self.balls {
            for axis in 0..2 {
                let p = ball.position[axis] + ball.velocity[axis] * dt;
                if p < half || p > WORLD[axis] - half {
                    ball.velocity[axis] = -ball.velocity[axis];
                }
                ball.position[axis] = p.clamp(half, WORLD[axis] - half);
            }
            ball.rotation += ball.spin * dt;
        }
    }

    fn inspect(&self, s: &mut Inspector<'_>) {
        s.field("time", self.time);
        s.list("ball", &self.balls, |s, ball| {
            s.field("x", ball.position[0]);
            s.field("y", ball.position[1]);
            s.field("vx", ball.velocity[0]);
            s.field("vy", ball.velocity[1]);
            s.field("rotation", ball.rotation);
            s.field("spin", ball.spin);
            s.field("frame", ball.frame);
        });
    }
}

struct Sprites {
    batch: SpriteBatch,
    balls_texture: keel_app::TextureId,
    crate_texture: keel_app::TextureId,
    frames: [[f32; 4]; 4],
}

/// Four 16×16 balls side by side, each a different colour, with soft edges.
fn ball_atlas() -> Image {
    let colours: [[u8; 3]; 4] = [
        [235, 87, 87],
        [242, 201, 76],
        [111, 207, 151],
        [86, 204, 242],
    ];
    let (w, h) = (16 * 4, 16);
    let mut pixels = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let [r, g, b] = colours[x / 16];
            let dx = (x % 16) as f32 + 0.5 - 8.0;
            let dy = y as f32 + 0.5 - 8.0;
            let d = (dx * dx + dy * dy).sqrt();
            let alpha = ((7.5 - d).clamp(0.0, 1.0) * 255.0) as u8;
            // A highlight, so the spin is visible.
            let shade = if dx > 0.0 && dy < 0.0 && d < 4.0 {
                60
            } else {
                0
            };
            pixels.extend_from_slice(&[
                r.saturating_add(shade),
                g.saturating_add(shade),
                b.saturating_add(shade),
                alpha,
            ]);
        }
    }
    Image::from_rgba8(w as u32, h as u32, pixels)
}

/// An 8×8 two-tone checker, drawn large with nearest filtering.
fn crate_texture() -> Image {
    let mut pixels = Vec::with_capacity(8 * 8 * 4);
    for y in 0..8 {
        for x in 0..8 {
            let light = (x + y) % 2 == 0;
            pixels.extend_from_slice(if light {
                &[160, 112, 72, 255]
            } else {
                &[120, 80, 50, 255]
            });
        }
    }
    Image::from_rgba8(8, 8, pixels)
}

impl Game for Sprites {
    type Sim = World;

    fn new(ctx: &Context<'_>, world: &World) -> Self {
        let mut batch = SpriteBatch::new(ctx.gpu, ctx.surface_format);
        let balls_texture = batch
            .add_texture(ctx.gpu, &ball_atlas(), Filter::Linear)
            .expect("small texture");
        let crate_texture = batch
            .add_texture(ctx.gpu, &crate_texture(), Filter::Nearest)
            .expect("small texture");
        let frames = [0, 1, 2, 3].map(|i| batch.uv_rect(balls_texture, i * 16, 0, 16, 16));

        eprintln!("sprites: {} balls + {CRATES} crates", world.balls.len());

        Self {
            batch,
            balls_texture,
            crate_texture,
            frames,
        }
    }

    fn clear_color(&self, _: &Frame<'_, World>) -> Color {
        Color::from_srgb8(24, 26, 34, 255)
    }

    fn prepare(&mut self, ctx: &Context<'_>, frame: &Frame<'_, World>) {
        let world = frame.sim;
        let batch = &mut self.batch;
        batch.clear();

        // Crates first (behind), then every ball in one run on the atlas.
        for i in 0..CRATES {
            let x = 60.0 + i as f32 * 110.0;
            let bob = (world.time * 2.0 + i as f32).sin() * 10.0;
            batch.push(
                &Sprite::new(self.crate_texture, [x, 420.0 + bob], [64.0, 64.0])
                    .with_pivot([0.5, 0.5])
                    .with_rotation(world.time * 0.5 + i as f32),
            );
        }
        for ball in &world.balls {
            batch.push(
                &Sprite::new(self.balls_texture, ball.position, [BALL, BALL])
                    .with_pivot([0.5, 0.5])
                    .with_rotation(ball.rotation)
                    .with_uv(self.frames[ball.frame as usize]),
            );
        }
        // A translucent bar on top.
        batch.rect(
            [0.0, 0.0],
            [WORLD[0], 32.0],
            Color::rgba(0.0, 0.0, 0.0, 0.5),
        );

        // Show the whole world height; the width follows the window.
        let (w, h) = ctx.size;
        let aspect = w as f32 / h as f32;
        let camera = Camera2d::new(
            [WORLD[0] / 2.0, WORLD[1] / 2.0],
            [WORLD[1] * aspect, WORLD[1]],
        );
        batch.prepare(ctx.gpu, &camera);
    }

    fn render(&mut self, pass: &mut wgpu::RenderPass<'_>) {
        self.batch.draw(pass);
    }
}

fn main() {
    keel_app::launch::<Sprites>(Config::new("Keel sprites"));
}
