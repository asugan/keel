//! Last Ember spawn preview, not combat. Enter or tap to start, pause,
//! resume or play again. R restarts even during a wave.
mod content;

use content::{Prefab, WAVES};
use keel_app::{
    Color, Config, Context, Diagnostic, Draw, Frame, Game, Inspector, KeyCode, Setup, Simulation,
    Tick,
};

#[derive(Clone, Copy, PartialEq)]
enum Scene {
    Title,
    Arena,
    Paused,
    Dawn,
}

impl Scene {
    fn name(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Arena => "Arena",
            Self::Paused => "Paused",
            Self::Dawn => "Dawn",
        }
    }
}

struct Enemy {
    prefab: &'static Prefab,
    x: f32,
    hp: u32,
}

#[derive(Default)]
struct Run {
    elapsed: u64,
    spawned: u32,
    enemies: Vec<Enemy>,
}

impl Run {
    fn spawn(&mut self, prefab: &'static Prefab) {
        self.enemies.push(Enemy {
            prefab,
            x: 480. - prefab.radius,
            hp: prefab.hp,
        });
        self.spawned += 1;
    }

    fn advance(&mut self, hz: u64, dt: f32) -> Scene {
        for e in &mut self.enemies {
            e.x -= e.prefab.speed * dt;
        }
        self.enemies.retain(|e| e.x >= -e.prefab.radius);

        let minute = 60 * hz;
        let wave = &WAVES[(self.elapsed / minute) as usize];
        let local = self.elapsed % minute;
        // Count spawn times in [local, local + 1), without rounding the interval.
        let before = |tick: u64| (tick * 1000).div_ceil(hz * u64::from(wave.interval_ms));
        for i in before(local)..before(local + 1) {
            self.spawn(wave.sequence[i as usize % wave.sequence.len()]);
        }
        if local == 0
            && let Some(extra) = wave.extra
        {
            self.spawn(extra);
        }
        self.elapsed += 1;
        if self.elapsed == minute * WAVES.len() as u64 {
            Scene::Dawn
        } else {
            Scene::Arena
        }
    }
}

struct Preview {
    scene: Scene,
    run: Run,
    hz: u64,
}

impl Simulation for Preview {
    const ACTIONS: &'static [&'static str] = &["advance", "restart"];

    fn new(setup: &mut Setup<'_>) -> Self {
        Self {
            scene: Scene::Title,
            run: Run::default(),
            hz: setup.config().tick_hz.into(),
        }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        let advance = tick.input.pressed("advance") || tick.input.pointers().any(|p| p.pressed);
        if tick.input.pressed("restart")
            || (advance && matches!(self.scene, Scene::Title | Scene::Dawn))
        {
            self.run = Run::default();
            self.scene = Scene::Arena;
        } else if advance {
            self.scene = if self.scene == Scene::Paused {
                Scene::Arena
            } else {
                Scene::Paused
            };
        } else if self.scene == Scene::Arena {
            self.scene = self.run.advance(self.hz, tick.dt32());
        }
    }

    fn inspect(&self, s: &mut Inspector<'_>) {
        s.field("scene", self.scene.name());
        s.field("hz", self.hz);
        s.field("elapsed", self.run.elapsed);
        s.field("spawned", self.run.spawned);
        s.list("enemies", &self.run.enemies, |s, e| {
            s.field("kind", e.prefab.name);
            s.field("hp", e.hp);
            s.field("x", e.x);
        });
    }
}

struct View;
impl Game for View {
    type Sim = Preview;
    const BINDINGS: &'static [(KeyCode, &'static str)] =
        &[(KeyCode::Enter, "advance"), (KeyCode::KeyR, "restart")];
    const POINTER_AREA: Option<[f32; 2]> = Some([480., 270.]);
    fn new(_: &mut Context<'_>, _: &Preview) -> Result<Self, Diagnostic> {
        Ok(Self)
    }
    fn draw(&mut self, d: &mut Draw<'_>, frame: &Frame<'_, Preview>) {
        let sim = frame.sim;
        let ink = Color::from_srgb8(255, 243, 214, 255);
        d.clear(Color::from_srgb8(17, 18, 30, 255));
        d.fit([480., 270.]);
        d.rect([0., 0.], [480., 270.], Color::from_srgb8(34, 35, 55, 255));
        let sec = sim.run.elapsed / sim.hz;
        d.text(
            [10., 10.],
            format_args!(
                "{}  {}:{:02}  Spawned {}",
                sim.scene.name(),
                sec / 60,
                sec % 60,
                sim.run.spawned
            ),
            10.,
            ink,
        );
        if sim.scene == Scene::Arena {
            use content::{BAT, GOLEM, KING, SKELETON};
            d.text(
                [300., 10.],
                format_args!("Enter: pause   R: restart"),
                8.,
                ink,
            );
            for (lane, prefab) in [&SKELETON, &BAT, &GOLEM, &KING].into_iter().enumerate() {
                let y = 60. + lane as f32 * 54.;
                for e in &sim.run.enemies {
                    if std::ptr::eq(e.prefab, prefab) {
                        d.circle(
                            [e.x, y],
                            prefab.radius,
                            Color::from_srgb8(179, 116, 239, 255),
                        );
                    }
                }
                d.rect(
                    [0., y - 22.],
                    [80., 44.],
                    Color::from_srgb8(17, 18, 30, 255),
                );
                d.text([10., y - 12.], format_args!("{}", prefab.name), 9., ink);
                d.text([10., y + 3.], format_args!("{} HP", prefab.hp), 8., ink);
            }
        } else {
            let prompt = match sim.scene {
                Scene::Title => "Start waves",
                Scene::Dawn => "Play again",
                _ => "Resume",
            };
            d.text(
                [100., 128.],
                format_args!("Enter or tap: {prompt}"),
                12.,
                ink,
            );
        }
    }
}
fn main() {
    let mut config = Config::new("Keel waves");
    config.content = Some("waves-1".into());
    keel_app::launch::<View>(config);
}
