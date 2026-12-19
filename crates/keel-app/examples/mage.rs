//! An animated sprite from a sprite sheet: the fire mage idles, runs while
//! an arrow key or WASD is held and faces the way it last moved.
//!
//! ```sh
//! cargo run -p keel-app --example mage
//! cargo run -p keel-app --example mage -- --frames 60 --screenshot target/keel/mage.png
//! cargo run -p keel-app --example mage -- --scenario crates/keel-app/examples/mage.scenario
//! ```
//!
//! The sheet is `examples/assets/sprites/mage.png` with `mage.json`,
//! exported from `examples/art/mage.aseprite` as described in
//! `docs/asset-pipeline.md`: clips `idle` (4 frames, 167 ms) and `run`
//! (6 frames, 100 ms). The simulation knows nothing about the art; it only
//! records when the mage started running, so the run clip starts from its
//! first frame then.

use keel_app::{
    Clip, Color, Config, Context, Diagnostic, Draw, Frame, Game, Inspector, KeyCode, Setup,
    Simulation, Tick, geom, sheet,
};

const FIELD: [f32; 2] = [160.0, 90.0];
/// The mage's hit circle; the sprite is drawn centred on it.
const RADIUS: f32 = 6.0;
const SPEED: f32 = 48.0;

pub(crate) struct Mage {
    position: [f32; 2],
    previous: [f32; 2],
    facing_left: bool,
    /// The tick the mage started running, while it runs.
    running_since: Option<u64>,
}

impl Mage {
    fn facing_left(&self) -> bool {
        self.facing_left
    }

    fn running_since(&self) -> Option<u64> {
        self.running_since
    }
}

impl Simulation for Mage {
    const ACTIONS: &'static [&'static str] = &["left", "right", "up", "down"];

    fn new(_: &mut Setup<'_>) -> Self {
        let start = [FIELD[0] / 2.0, FIELD[1] / 2.0];
        Self {
            position: start,
            previous: start,
            facing_left: false,
            running_since: None,
        }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        let input = tick.input;
        // Length 1, so diagonals are not faster.
        let dir: [f32; 2] =
            geom::normalize([input.axis("left", "right"), input.axis("up", "down")]);
        self.previous = self.position;
        for axis in 0..2 {
            let p = self.position[axis] + dir[axis] * SPEED * tick.dt32();
            self.position[axis] = p.clamp(RADIUS, FIELD[axis] - RADIUS);
        }
        if dir[0] != 0.0 {
            self.facing_left = dir[0] < 0.0;
        }
        // Turning changes the facing, not the run clock. Only a fresh run restarts it.
        self.running_since = match (dir != [0.0, 0.0], self.running_since) {
            (false, _) => None,
            (true, None) => Some(tick.index),
            (true, since) => since,
        };
    }

    fn inspect(&self, s: &mut Inspector<'_>) {
        s.group("mage", |s| {
            s.field("x", self.position[0]);
            s.field("y", self.position[1]);
            s.field("facing_left", self.facing_left);
            s.field("running", self.running_since.is_some());
            s.field("running_since", self.running_since.unwrap_or(0));
        });
    }
}

pub(crate) struct View {
    idle: Clip,
    run: Clip,
}

impl Game for View {
    type Sim = Mage;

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

    fn new(ctx: &mut Context<'_>, _: &Mage) -> Result<Self, Diagnostic> {
        let mage = ctx.add_sheet(sheet!("mage", "examples/assets/sprites"))?;
        Ok(View {
            idle: mage.clip("idle")?,
            run: mage.clip("run")?,
        })
    }

    fn draw(&mut self, d: &mut Draw<'_>, frame: &Frame<'_, Mage>) {
        let mage = frame.sim;
        d.clear(Color::from_srgb8(0x11, 0x12, 0x1E, 255));
        d.fit(FIELD);
        d.rect([0.0, 0.0], FIELD, Color::from_srgb8(0x22, 0x23, 0x37, 255));
        let (clip, ms, name) = match mage.running_since() {
            Some(since) => (&self.run, frame.ms_since(since), "RUN"),
            None => (&self.idle, frame.ms(), "IDLE"),
        };
        let at = frame.lerp(mage.previous, mage.position);
        d.sprite(clip.sprite(ms, at).flip_x(mage.facing_left()));
        let size = d.text(
            [4.0, 4.0],
            format_args!("{name} {}", clip.frame_at(ms)),
            8.0,
            Color::from_srgb8(0xFF, 0xF3, 0xD6, 255),
        );
        d.ui_bounds("clip", [4.0, 4.0], size);
    }
}

fn main() {
    keel_app::launch::<View>(Config::new("Keel mage"));
}
