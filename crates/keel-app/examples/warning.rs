//! A boss warning, as in Last Ember: every two seconds a 28-unit circle is
//! marked where the player stands, and one second later it strikes. The
//! warning is a ring closing in on a fixed outline, readable without
//! colour, with a sound when the circle is marked and another when it hits.
//!
//! ```sh
//! cargo run -p keel-app --example warning
//! cargo run -p keel-app --example warning -- --ticks 150 --screenshot target/keel/warning.png
//! cargo run -p keel-app --example warning -- --scenario crates/keel-app/examples/warning.scenario
//! ```
//!
//! The simulation plays `mark` and `hit` by name (`tick.play`), and the
//! scenario checks how often each played (`@sound.hit`). The view loads one
//! WAV per name and derives the ring from simulation time, so drawing has no
//! state of its own.

use keel_app::{
    Circle, Color, Config, Context, Diagnostic, Draw, Frame, Game, Inspector, KeyCode, Rect, Setup,
    Simulation, Tick, geom, sound,
};

const WORLD: [f32; 2] = [480.0, 270.0];
const SPEED: f32 = 88.0;
const PLAYER_RADIUS: f32 = 6.0;
const WARNING_RADIUS: f32 = 28.0;
/// Ticks between marks, and from a mark to its strike.
const EVERY: u64 = 120;
const DELAY: u64 = 60;
const DAMAGE: i32 = 25;

struct Arena {
    player: [f32; 2],
    previous: [f32; 2],
    hp: i32,
    hits: u32,
    /// The marked circle and the tick it was marked.
    warning: Option<([f32; 2], u64)>,
}

impl Simulation for Arena {
    const ACTIONS: &'static [&'static str] = &["left", "right", "up", "down"];
    const SOUNDS: &'static [&'static str] = &["mark", "hit"];

    fn new(_: &mut Setup<'_>) -> Self {
        let start = [WORLD[0] / 2.0, WORLD[1] / 2.0];
        Self {
            player: start,
            previous: start,
            hp: 100,
            hits: 0,
            warning: None,
        }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        let input = tick.input;
        let mut dir = geom::normalize([input.axis("left", "right"), input.axis("up", "down")]);
        if dir == [0.0, 0.0]
            && let Some(p) = input.pointers().find(|p| p.held)
            && geom::distance(self.player, p.position) > 1.0
        {
            dir = geom::direction(self.player, p.position);
        }
        self.previous = self.player;
        let step = SPEED * tick.dt32();
        let moved = [0, 1].map(|i| self.player[i] + dir[i] * step);
        self.player = Rect::new([0.0, 0.0], WORLD).keep_inside(Circle::new(moved, PLAYER_RADIUS));

        if let Some((center, marked)) = self.warning
            && tick.index == marked + DELAY
        {
            self.warning = None;
            if Circle::new(center, WARNING_RADIUS)
                .overlaps(&Circle::new(self.player, PLAYER_RADIUS))
            {
                self.hp -= DAMAGE;
                self.hits += 1;
                tick.play("hit");
            }
        }
        if tick.index % EVERY == EVERY - 1 {
            self.warning = Some((self.player, tick.index));
            tick.play("mark");
        }
    }

    fn inspect(&self, s: &mut Inspector<'_>) {
        s.group("player", |s| {
            s.field("x", self.player[0]);
            s.field("y", self.player[1]);
            s.field("hp", self.hp);
            s.field("hits", self.hits);
        });
        s.field("warning", self.warning.is_some());
    }
}

struct View;

impl Game for View {
    type Sim = Arena;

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
    const POINTER_AREA: Option<[f32; 2]> = Some(WORLD);

    fn new(ctx: &mut Context<'_>, _: &Arena) -> Result<Self, Diagnostic> {
        ctx.add_sound(sound!("mark", "examples/assets/sounds").volume(0.6))?;
        ctx.add_sound(sound!("hit", "examples/assets/sounds"))?;
        Ok(View)
    }

    fn draw(&mut self, d: &mut Draw<'_>, frame: &Frame<'_, Arena>) {
        let arena = frame.sim;
        let red = Color::from_srgb8(255, 80, 100, 255);
        d.clear(Color::from_srgb8(17, 18, 30, 255));
        d.fit(WORLD);
        d.rect([0.0, 0.0], WORLD, Color::from_srgb8(34, 35, 55, 255));
        if let Some((center, marked)) = arena.warning {
            // 0 when marked, 1 when it strikes.
            let t = (frame.ms_since(marked) as f32 / 1000.0).min(1.0);
            d.circle(center, WARNING_RADIUS, Color { a: 0.15, ..red });
            d.ring(center, WARNING_RADIUS, 1.0, red);
            d.ring(center, WARNING_RADIUS + 40.0 * (1.0 - t), 2.0, red);
        }
        let at = frame.lerp(arena.previous, arena.player);
        d.circle(at, PLAYER_RADIUS, Color::from_srgb8(255, 137, 61, 255));
        d.text(
            [8.0, 8.0],
            format_args!("HP {}", arena.hp),
            8.0,
            Color::from_srgb8(255, 243, 214, 255),
        );
    }
}

fn main() {
    keel_app::launch::<View>(Config::new("Keel warning"));
}
