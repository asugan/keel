//! A box moved with the arrow keys or WASD, or towards the mouse or a
//! finger held down: input actions, pointers, fixed ticks and interpolated
//! drawing.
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
//! cargo run -p keel-app --example mover -- --scenario crates/keel-app/examples/mover-touch.scenario
//! ```
//!
//! The simulation knows only the actions `left`, `right`, `up` and `down`
//! and pointers in world units; the key bindings and the pointer area live
//! in the game. A seeded drift nudges the box each
//! tick, so different seeds give different runs and equal seeds equal ones.

use keel_app::{
    Color, Config, Context, Diagnostic, Draw, Frame, Game, Inspector, KeyCode, Setup, Simulation,
    Tick, geom,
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
            speed: setup.setting_checked(
                "KEEL_SPEED",
                90.0_f32,
                "finite non-negative speed",
                |v| v.is_finite() && *v >= 0.0,
            ),
        }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        let dt = tick.dt32();
        let input = tick.input;
        let mut dir = geom::normalize([input.axis("left", "right"), input.axis("up", "down")]);
        // Without keys, walk towards a held pointer until within a unit.
        if dir == [0.0, 0.0]
            && let Some(p) = input.pointers().find(|p| p.held)
            && geom::distance(self.position, p.position) > 1.0
        {
            dir = geom::direction(self.position, p.position);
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

struct View;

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

    /// Pointers arrive in world units, as `d.fit(WORLD)` shows them.
    const POINTER_AREA: Option<[f32; 2]> = Some(WORLD);

    fn new(_: &mut Context<'_>, _: &Mover) -> Result<Self, Diagnostic> {
        Ok(View)
    }

    fn draw(&mut self, d: &mut Draw<'_>, frame: &Frame<'_, Mover>) {
        let mover = frame.sim;
        d.clear(Color::from_srgb8(24, 26, 34, 255));
        d.fit(WORLD);
        d.rect([0.0, 0.0], WORLD, Color::from_srgb8(40, 44, 58, 255));
        let at = frame.lerp(mover.previous, mover.position);
        d.rect(
            [at[0] - SIZE / 2.0, at[1] - SIZE / 2.0],
            [SIZE, SIZE],
            Color::from_srgb8(242, 201, 76, 255),
        );
    }
}

fn main() {
    keel_app::launch::<View>(Config::new("Keel mover"));
}
