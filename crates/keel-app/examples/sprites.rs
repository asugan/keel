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
//! Drawing settings, to measure the cost of each part of [`Draw`] (compare
//! `frame_cpu` in the report):
//!
//! - `KEEL_CAMERA=fit` (default): the whole world, as large as fits.
//!   `pixel`: no camera, one unit per pixel. `moving`: half the world,
//!   circling.
//! - `KEEL_ROTATE=0`: no rotation.
//! - `KEEL_HUD=1`: a fixed HUD after the world (a second camera, a panel
//!   and two lines of text).
//! - `KEEL_TEXT=N`: N more lines of 40 characters on top.
//! - `KEEL_PATH=batch`: the same frame through a `SpriteBatch` of the
//!   example's own (`Game::prepare`/`render`) instead of `Draw`, for
//!   comparison; no HUD or text.
//!
//! Textures are generated in code, so the example needs no asset files.
//! The simulation is deterministic: the session's seeded generator (`--seed`),
//! fixed steps and a fixed 960×540 world that the camera fits to the window
//! height. `--ticks` runs it alone, without a window, to time the simulation.

use keel_app::{
    Camera2d, Color, Config, Context, Draw, Filter, Frame, Game, Image, Inspector, Setup,
    Simulation, Sprite, SpriteBatch, TextureId, Tick, wgpu,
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

/// Drawing options read once at start; see the module documentation.
struct Options {
    camera: String,
    rotate: bool,
    hud: bool,
    text: usize,
}

struct Sprites {
    options: Options,
    balls_texture: TextureId,
    crate_texture: TextureId,
    /// Only with `KEEL_PATH=batch`: the low-level path, with textures of
    /// its own.
    batch: Option<(SpriteBatch, TextureId, TextureId)>,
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

impl Sprites {
    /// The camera for this frame, in world units.
    fn camera(&self, world: &World) -> Option<Camera2d> {
        match self.options.camera.as_str() {
            "pixel" => None,
            "moving" => {
                let t = world.time * 0.3;
                let center = [
                    WORLD[0] / 2.0 + t.cos() * WORLD[0] / 4.0,
                    WORLD[1] / 2.0 + t.sin() * WORLD[1] / 4.0,
                ];
                Some(Camera2d::new(center, [WORLD[0] / 2.0, WORLD[1] / 2.0]))
            }
            _ => Some(Camera2d::new([WORLD[0] / 2.0, WORLD[1] / 2.0], WORLD)),
        }
    }

    /// Gives `push` every sprite of the world, back to front: crates, then
    /// the balls in one run on the atlas.
    fn sprites(
        &self,
        world: &World,
        balls: TextureId,
        crates: TextureId,
        mut push: impl FnMut(Sprite),
    ) {
        let rotate = self.options.rotate;
        for i in 0..CRATES {
            let x = 60.0 + i as f32 * 110.0;
            let bob = (world.time * 2.0 + i as f32).sin() * 10.0;
            let rotation = if rotate {
                world.time * 0.5 + i as f32
            } else {
                0.0
            };
            push(
                Sprite::new(crates, [x, 420.0 + bob], [64.0, 64.0])
                    .with_pivot([0.5, 0.5])
                    .with_rotation(rotation),
            );
        }
        // The four frames of the atlas, computed once rather than per ball.
        let frame = Sprite::new(balls, [0.0; 2], [BALL; 2]);
        let frames = [0, 1, 2, 3].map(|i| frame.with_region(i * 16, 0, 16, 16).uv);
        for ball in &world.balls {
            push(
                Sprite::new(balls, ball.position, [BALL, BALL])
                    .with_pivot([0.5, 0.5])
                    .with_rotation(if rotate { ball.rotation } else { 0.0 })
                    .with_uv(frames[ball.frame as usize]),
            );
        }
    }
}

impl Game for Sprites {
    type Sim = World;

    fn new(ctx: &mut Context<'_>, world: &World) -> Self {
        let setting = |name, default: &str| keel_app::setting(name).unwrap_or(default.into());
        let options = Options {
            camera: setting("KEEL_CAMERA", "fit"),
            rotate: setting("KEEL_ROTATE", "1") != "0",
            hud: setting("KEEL_HUD", "0") != "0",
            text: setting("KEEL_TEXT", "0").parse().unwrap_or(0),
        };
        let balls = ctx
            .add_texture(&ball_atlas(), Filter::Linear)
            .expect("small texture");
        let crates = ctx
            .add_texture(&crate_texture(), Filter::Nearest)
            .expect("small texture");
        let batch = (setting("KEEL_PATH", "draw") == "batch").then(|| {
            let mut batch = SpriteBatch::new(ctx.gpu(), ctx.surface_format());
            let mut add = |image: &Image, filter| {
                batch
                    .add_texture(ctx.gpu(), image, filter)
                    .expect("small texture")
            };
            let balls = add(&ball_atlas(), Filter::Linear);
            let crates = add(&crate_texture(), Filter::Nearest);
            (batch, balls, crates)
        });

        eprintln!(
            "sprites: {} balls + {CRATES} crates, camera {}, path {}",
            world.balls.len(),
            options.camera,
            if batch.is_some() { "batch" } else { "draw" }
        );

        Self {
            options,
            balls_texture: balls,
            crate_texture: crates,
            batch,
        }
    }

    fn draw(&mut self, d: &mut Draw<'_>, frame: &Frame<'_, World>) {
        let world = frame.sim;
        d.clear(Color::from_srgb8(24, 26, 34, 255));
        if self.batch.is_some() {
            return;
        }
        if let Some(camera) = self.camera(world) {
            d.camera(camera);
        }
        self.sprites(world, self.balls_texture, self.crate_texture, |s| {
            d.sprite(s)
        });
        // A translucent bar on top.
        d.rect(
            [0.0, 0.0],
            [WORLD[0], 32.0],
            Color::rgba(0.0, 0.0, 0.0, 0.5),
        );

        if self.options.hud || self.options.text > 0 {
            d.fit([320.0, 180.0]);
            let (min, _) = d.visible();
            let at = [min[0] + 4.0, min[1] + 4.0];
            if self.options.hud {
                d.rect(at, [92.0, 20.0], Color::rgba(0.0, 0.0, 0.0, 0.6));
                d.text(
                    [at[0] + 2.0, at[1] + 2.0],
                    format_args!("TICK {}", frame.tick),
                    8.0,
                    Color::WHITE,
                );
                d.text(
                    [at[0] + 2.0, at[1] + 10.0],
                    format_args!("BALLS {}", world.balls.len()),
                    8.0,
                    Color::from_srgb8(242, 201, 76, 255),
                );
            }
            for line in 0..self.options.text {
                d.text(
                    [at[0], at[1] + 24.0 + line as f32 * 4.0],
                    format_args!("LINE {line:4} THE QUICK BROWN FOX JUMPS 0123"),
                    4.0,
                    Color::WHITE,
                );
            }
        }
    }

    fn prepare(&mut self, ctx: &mut Context<'_>, frame: &Frame<'_, World>) {
        let Some((mut batch, balls, crates)) = self.batch.take() else {
            return;
        };
        let world = frame.sim;
        batch.clear();
        self.sprites(world, balls, crates, |s| batch.push(&s));
        batch.rect(
            [0.0, 0.0],
            [WORLD[0], 32.0],
            Color::rgba(0.0, 0.0, 0.0, 0.5),
        );
        // The same view as `Draw::camera`: the area kept whole, the window's
        // aspect ratio filled with more world.
        let (w, h) = ctx.size();
        let camera = match self.camera(world) {
            None => Camera2d::screen(w, h),
            Some(c) => {
                let scale = (w as f32 / c.viewport[0]).min(h as f32 / c.viewport[1]);
                Camera2d::new(c.center, [w as f32 / scale, h as f32 / scale])
            }
        };
        batch.prepare(ctx.gpu(), &camera);
        self.batch = Some((batch, balls, crates));
    }

    fn render(&mut self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some((batch, ..)) = &self.batch {
            batch.draw(pass);
        }
    }
}

fn main() {
    keel_app::launch::<Sprites>(Config::new("Keel sprites"));
}
