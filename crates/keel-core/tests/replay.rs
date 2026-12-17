//! Recording runs and playing them back: same state, same generator, same
//! checkpoints, and a changed input that shows up at the expected tick.

use keel_core::{
    Checkpoint, Divergence, Edge, Inspector, Replay, Session, Setup, SimConfig, SimError,
    Simulation, Tick, Value,
};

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

    fn inspect(&self, s: &mut Inspector<'_>) {
        s.field("x", self.x);
        s.field("y", self.y);
        s.field("vy", self.vy);
        s.field("speed", self.speed);
        s.field("wind", self.wind);
        s.list("jump", &self.jumped_on, |s, &tick| s.field("tick", tick));
    }
}

/// `check TICK HASH` lines with the hash left out.
fn without_hashes(text: &str) -> String {
    text.lines()
        .map(|line| match line.strip_prefix("check ") {
            Some(rest) => format!("check {}", rest.split(' ').next().unwrap()),
            None => line.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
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
        without_hashes(&s.replay().to_string()),
        "keel-replay 1\nseed 42\ntick_hz 60\ncontent rev-1\nsetting SPEED 150\nticks 120\n\
         check 0\n10 +right\n30 +jump -jump\ncheck 60\n70 +left\n90 -left -right\ncheck 120"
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
    let edited: Replay = text.parse().unwrap();
    // The recorded checkpoints catch it: tick 0 still matches, tick 60 not.
    let SimError::Diverged(divergence) = edited.run::<Walker>().unwrap_err() else {
        panic!("expected a divergence");
    };
    assert_eq!((divergence.tick, divergence.last_match), (60, Some(0)));
    assert_eq!(
        SimError::Diverged(divergence).to_string(),
        "state diverged from the replay at checkpoint 60: one of ticks 0..=59 ran \
         differently (checkpoint 0 matched)"
    );
    let changed = edited.without_checkpoints().run::<Walker>().unwrap();
    assert_eq!(changed.sim().jumped_on, [45]);

    // Identical before tick 30, where the original jumps.
    let mut a = Session::<Walker>::from_replay(&replay).unwrap();
    let mut b = Session::<Walker>::from_replay(&text.parse().unwrap()).unwrap();
    let first_difference = (0..replay.ticks).find(|_| {
        a.step();
        b.step();
        a.checkpoint() != b.checkpoint()
    });
    assert_eq!(first_difference, Some(30));
    // After tick 30 has run, the jump shows in the fields.
    let changes = a.state().diff(&b.state());
    let names: Vec<_> = changes.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["y", "vy", "jump.0.tick", "jump.len"]);
    assert_eq!(changes[2].to_string(), "jump.0.tick: 30 -> (none)");
    assert_eq!(changes[3].to_string(), "jump.len: 1 -> 0");
}

#[test]
fn the_same_run_twice_has_the_same_checkpoints() {
    let replay = played().replay();
    let a = replay.run::<Walker>().unwrap();
    let b = replay.run::<Walker>().unwrap();
    assert_eq!(a.checkpoints(), b.checkpoints());
    assert_eq!(a.checkpoints_matched(), 3);
    let ticks: Vec<_> = a.checkpoints().iter().map(|c| c.tick).collect();
    assert_eq!(ticks, [0, 60, 120]);
    assert_eq!(a.checkpoints(), replay.checkpoints);
    assert_eq!(a.checkpoint(), *replay.checkpoints.last().unwrap());
}

#[test]
fn checkpoints_cover_fields_generator_and_held_actions() {
    let fresh = || Session::<Walker>::new(SimConfig::new(1)).unwrap();
    let base = fresh().checkpoint();
    assert_eq!(fresh().checkpoint(), base, "same setup, same hash");

    let mut field = fresh();
    field.sim_mut().speed += 1.0;
    assert_ne!(field.checkpoint(), base);

    // A field left out of inspect does not count.
    let mut seed = Session::<Walker>::new(SimConfig::new(2)).unwrap();
    assert_ne!(seed.checkpoint(), base, "different wind and generator");
    seed.sim_mut().wind = fresh().sim().wind;
    assert_ne!(seed.checkpoint(), base, "generator state differs");

    // Holding left and right cancels out: same fields, different input.
    let mut both = fresh();
    both.press("left").unwrap();
    both.press("right").unwrap();
    both.step();
    let mut none = fresh();
    none.step();
    assert_eq!(both.state(), none.state());
    assert_ne!(both.checkpoint(), none.checkpoint(), "held actions differ");

    // Input scheduled for later is not state yet.
    let before = none.checkpoint();
    none.schedule(5, "jump", Edge::Press).unwrap();
    assert_eq!(none.checkpoint(), before);
}

#[test]
fn the_state_reads_by_name() {
    let s = played();
    let state = s.state();
    assert_eq!(state.get("speed"), Some(&Value::F32(150.0)));
    assert_eq!(state.get("jump.len"), Some(&Value::UInt(1)));
    assert_eq!(state.get("jump.0.tick").and_then(Value::as_f64), Some(30.0));
    assert_eq!(
        state.select(&["speed", "jump"]).unwrap().to_string(),
        "speed=150\njump.0.tick=30\njump.len=1\n"
    );
    assert_eq!(state.select(&["*"]).unwrap(), state);
    assert_eq!(
        state.select(&["hp"]).unwrap_err().to_string(),
        "unknown state field \"hp\" (fields: x, y, vy, speed, wind, jump.*)"
    );
}

#[test]
fn checkpoint_interval_can_change() {
    let mut s = Session::<Walker>::new(SimConfig::new(0).with_tick_hz(30)).unwrap();
    s.run(65);
    let ticks = |s: &Session<Walker>| s.checkpoints().iter().map(|c| c.tick).collect::<Vec<_>>();
    assert_eq!(ticks(&s), [0, 30, 60]);
    s.set_checkpoint_every(10);
    s.run(15);
    assert_eq!(ticks(&s), [0, 30, 60, 70, 80]);
    s.set_checkpoint_every(0);
    s.run(30);
    assert_eq!(ticks(&s), [0, 30, 60, 70, 80]);
    let replay = s.replay();
    let last = replay.checkpoints.last().unwrap();
    assert_eq!(*last, s.checkpoint());
    assert_eq!(last.tick, 110);
}

#[test]
fn a_changed_setting_diverges_before_the_first_tick() {
    let replay = played().replay();
    let text = replay.to_string().replace("SPEED 150", "SPEED 151");
    let err = text.parse::<Replay>().unwrap().run::<Walker>().unwrap_err();
    let SimError::Diverged(Divergence {
        tick: 0,
        last_match: None,
        ..
    }) = err
    else {
        panic!("{err}");
    };
    assert!(
        err.to_string()
            .starts_with("state differs from the replay before the first tick")
    );
    assert!(
        err.to_string()
            .ends_with("setup, settings or the simulation code changed")
    );

    // Playback keeps going after a divergence and reports only the first.
    let mut s = Session::<Walker>::from_replay(&text.parse().unwrap()).unwrap();
    s.run_until(replay.ticks);
    assert_eq!(s.divergence().map(|d| d.tick), Some(0));
    assert_eq!((s.tick(), s.checkpoints_matched()), (120, 0));
}

#[test]
fn checkpoints_must_be_reachable() {
    let mut replay = Replay::new(SimConfig::new(0), 10);
    replay.checkpoints.push(Checkpoint { tick: 11, hash: 0 });
    assert_eq!(
        Session::<Walker>::from_replay(&replay).unwrap_err(),
        SimError::CheckpointAfterEnd {
            tick: 11,
            ticks: 10
        }
    );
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
        "unknown action \"jmup\"; did you mean \"jump\"? (declared: left, right, jump)"
    );
    assert_eq!(err.code(), keel_core::Code::UNKNOWN_ACTION);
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

#[test]
fn errors_are_located_in_the_replay_text() {
    use keel_core::replay::locate;
    let text = "keel-replay 1\nseed 0\ntick_hz 60\ncontent r1\nsetting SPEDE 2\nticks 10\n\
                # 2 +jmup\n1 +left\n2 -left +jmup\n";
    let replay: Replay = text.parse().unwrap();
    let err = Session::<Walker>::from_replay(&replay).unwrap_err();
    assert!(matches!(err, SimError::UndeclaredSetting { .. }), "{err}");
    assert_eq!(locate(text, &err), Some(5));
    let replay = replay.clone();
    let mut no_setting = replay.clone();
    no_setting.config = SimConfig::new(0).with_content("r1");
    let err = Session::<Walker>::from_replay(&no_setting).unwrap_err();
    assert_eq!(locate(text, &err), Some(9));
    let err = replay.check_content(None).unwrap_err();
    assert_eq!(err.code(), keel_core::Code::CONTENT_MISMATCH);
    assert_eq!(locate(text, &err), Some(4));
    let err = "keel-replay 1\nseed 0\ntick_hz 60\ntciks 3\n"
        .parse::<Replay>()
        .unwrap_err();
    assert_eq!((err.line(), locate("", &err)), (Some(4), Some(4)));
    assert!(
        err.detail()
            .starts_with("unknown line \"tciks\"; did you mean \"ticks\"?"),
        "{err}"
    );
    assert_eq!(locate(text, &SimError::ZeroTickRate), None);
}
