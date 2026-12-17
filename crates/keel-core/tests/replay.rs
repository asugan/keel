//! Recording runs and playing them back: same state, same generator, and
//! a changed input that shows up at the expected tick.

use keel_core::{Edge, Replay, Session, Setup, SimConfig, SimError, Simulation, Tick};

/// A walker on a line that can jump, with a seeded wind gust each tick.
#[derive(Debug, Clone, PartialEq)]
struct Walker {
    x: f32,
    y: f32,
    vy: f32,
    jumps: u32,
    /// Tick of each jump.
    jumped_on: Vec<u64>,
    speed: f32,
    wind: f32,
}

impl Simulation for Walker {
    const ACTIONS: &'static [&'static str] = &["left", "right", "jump"];
    const SETTINGS: &'static [&'static str] = &["SPEED"];

    fn new(setup: &mut Setup<'_>) -> Self {
        Walker {
            x: 0.0,
            y: 0.0,
            vy: 0.0,
            jumps: 0,
            jumped_on: Vec::new(),
            speed: setup.setting("SPEED", 120.0),
            wind: setup.rng.range_f32(-1.0, 1.0),
        }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        let dt = tick.dt32();
        self.x += (tick.input.axis("left", "right") * self.speed + self.wind) * dt;
        self.wind = tick.rng.range_f32(-1.0, 1.0);
        if tick.input.pressed("jump") && self.y == 0.0 {
            self.vy = 300.0;
            self.jumps += 1;
            self.jumped_on.push(tick.index);
        }
        self.vy -= 900.0 * dt;
        self.y = (self.y + self.vy * dt).max(0.0);
        if self.y == 0.0 {
            self.vy = 0.0;
        }
    }
}

/// A run driven the way a window drives it: scheduled input, live presses
/// between ticks, key repeat, a tap and a focus loss.
fn played() -> Session<Walker> {
    let config = SimConfig::new(42)
        .with_setting("SPEED", "150")
        .with_content("rev-1");
    let mut s = Session::<Walker>::new(config).unwrap();
    s.schedule(10, "right", Edge::Press).unwrap();
    s.run(30);
    s.press("right").unwrap(); // key repeat: already held, not recorded
    s.press("jump").unwrap();
    s.release("jump").unwrap(); // a tap
    s.run(40);
    s.press("left").unwrap();
    s.run(20);
    s.release_all(); // focus lost: only the held actions are recorded
    s.run(30);
    s
}

#[test]
fn records_only_inputs_that_changed_something() {
    let s = played();
    assert_eq!(
        s.replay().to_string(),
        "keel-replay 1\nseed 42\ntick_hz 60\ncontent rev-1\nsetting SPEED 150\nticks 120\n\
         10 +right\n30 +jump -jump\n70 +left\n90 -left -right\n"
    );
    assert_eq!(s.inputs_applied(), 6);
}

#[test]
fn a_replay_reproduces_the_run_bit_for_bit() {
    let original = played();
    let replay: Replay = original.replay().to_string().parse().unwrap();
    let again = replay.run::<Walker>().unwrap();
    assert_eq!(again.tick(), original.tick());
    assert_eq!(again.sim(), original.sim());
    assert_eq!(again.sim().x.to_bits(), original.sim().x.to_bits());
    assert_eq!(again.rng(), original.rng());
    assert_eq!(again.sim().jumped_on, [30]);
    // Playing back records the same replay again.
    assert_eq!(again.replay(), original.replay());
}

#[test]
fn playback_can_stop_early_or_keep_going() {
    let original = played();
    let mut s = Session::<Walker>::from_replay(&original.replay()).unwrap();
    s.run_until(60);
    assert_eq!(s.replay().ticks, 60);
    assert_eq!(s.replay().inputs.len(), 3);
    s.run_until(200); // past the end: no more input
    assert_eq!(s.inputs_applied(), 6);
    assert_eq!(s.tick(), 200);
}

#[test]
fn changing_one_input_changes_the_run_at_that_tick() {
    let replay = played().replay();
    let text = replay
        .to_string()
        .replace("30 +jump -jump", "45 +jump -jump");
    let changed = text.parse::<Replay>().unwrap().run::<Walker>().unwrap();
    assert_eq!(changed.sim().jumped_on, [45]);

    // Identical before tick 30, where the original jumps.
    let mut a = Session::<Walker>::from_replay(&replay).unwrap();
    let mut b = Session::<Walker>::from_replay(&text.parse().unwrap()).unwrap();
    let first_difference = (0..replay.ticks).find(|_| {
        a.step();
        b.step();
        a.sim() != b.sim()
    });
    assert_eq!(first_difference, Some(30));
}

#[test]
fn hand_written_replays_play_too() {
    let text = "keel-replay 1\nseed 1\ntick_hz 60\nticks 61\n# run right, jump once\n\
                0 +right\n59 +jump\n60 -jump -right\n";
    let s = text.parse::<Replay>().unwrap().run::<Walker>().unwrap();
    assert_eq!(s.sim().jumped_on, [59]);
    assert!(s.sim().x > 115.0, "x = {}", s.sim().x);
}

#[test]
fn playback_rejects_what_the_simulation_does_not_declare() {
    let base = Replay::new(SimConfig::new(0), 10);
    let err = Session::<Walker>::from_replay(&base.clone().press(1, "jmup")).unwrap_err();
    assert_eq!(
        err.to_string(),
        "unknown action \"jmup\" (declared: left, right, jump)"
    );
    let mut bad_setting = base.clone();
    bad_setting.config = bad_setting.config.with_setting("SPEDE", "1");
    assert!(matches!(
        Session::<Walker>::from_replay(&bad_setting),
        Err(SimError::UndeclaredSetting { .. })
    ));
    assert_eq!(
        Session::<Walker>::from_replay(&base.press(10, "jump")).unwrap_err(),
        SimError::InputAfterEnd {
            tick: 10,
            ticks: 10
        }
    );
}
