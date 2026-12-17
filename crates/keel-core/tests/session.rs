//! Headless sessions: input timing, determinism, settings and errors.

use keel_core::{Edge, Session, Setup, SimConfig, SimError, Simulation, Tick};

/// A walker on a line that can jump, with a seeded wind gust each tick.
#[derive(Debug, Clone, PartialEq)]
struct Walker {
    x: f32,
    y: f32,
    vy: f32,
    jumps: u32,
    speed: f32,
    wind: f32,
    /// Ticks on which input was seen, to check exact timing.
    moved_on: Vec<u64>,
}

impl Simulation for Walker {
    const ACTIONS: &'static [&'static str] = &["left", "right", "jump"];
    const SETTINGS: &'static [&'static str] = &["SPEED"];

    fn new(setup: &mut Setup<'_>) -> Self {
        let speed = setup.setting("SPEED", 120.0);
        Walker {
            x: 0.0,
            y: 0.0,
            vy: 0.0,
            jumps: 0,
            speed,
            wind: setup.rng.range_f32(-1.0, 1.0),
            moved_on: Vec::new(),
        }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        let dt = tick.dt32();
        let dir = tick.input.axis("left", "right");
        if dir != 0.0 {
            self.moved_on.push(tick.index);
        }
        self.x += (dir * self.speed + self.wind) * dt;
        self.wind = tick.rng.range_f32(-1.0, 1.0);
        if tick.input.pressed("jump") && self.y == 0.0 {
            self.vy = 300.0;
            self.jumps += 1;
        }
        self.vy -= 900.0 * dt;
        self.y = (self.y + self.vy * dt).max(0.0);
        if self.y == 0.0 {
            self.vy = 0.0;
        }
    }
}

fn session(seed: u64) -> Session<Walker> {
    Session::new(SimConfig::new(seed)).unwrap()
}

/// Walk right for a second, jump, walk left.
fn script(s: &mut Session<Walker>) {
    s.schedule(10, "right", Edge::Press).unwrap();
    s.schedule(70, "right", Edge::Release).unwrap();
    s.schedule(70, "jump", Edge::Press).unwrap();
    s.schedule(71, "jump", Edge::Release).unwrap();
    s.schedule(90, "left", Edge::Press).unwrap();
    s.run(120);
}

#[test]
fn same_seed_and_input_give_identical_state() {
    let (mut a, mut b) = (session(42), session(42));
    script(&mut a);
    script(&mut b);
    assert_eq!(a.sim(), b.sim());
    assert_eq!(a.sim().x.to_bits(), b.sim().x.to_bits());
    assert_eq!(a.rng(), b.rng());
    assert_eq!(a.sim().jumps, 1);
}

#[test]
fn a_different_seed_changes_the_result() {
    let (mut a, mut b) = (session(1), session(2));
    script(&mut a);
    script(&mut b);
    assert_ne!(a.sim().x, b.sim().x);
}

#[test]
fn input_applies_exactly_at_its_tick() {
    let mut s = session(0);
    s.schedule(10, "right", Edge::Press).unwrap();
    s.schedule(13, "right", Edge::Release).unwrap();
    s.run(20);
    assert_eq!(s.sim().moved_on, [10, 11, 12]);
    assert_eq!(s.tick(), 20);
    assert!(!s.held("right").unwrap());
}

#[test]
fn live_input_targets_the_next_tick() {
    let mut s = session(0);
    s.run(5);
    s.press("left").unwrap();
    s.step();
    assert!(s.held("left").unwrap());
    s.release_all();
    s.step();
    assert!(!s.held("left").unwrap());
    assert_eq!(s.sim().moved_on, [5]);
}

#[test]
fn a_tap_between_ticks_still_jumps() {
    let mut s = session(0);
    s.press("jump").unwrap();
    s.release("jump").unwrap();
    s.step();
    assert_eq!(s.sim().jumps, 1);
    assert!(s.sim().y > 0.0);
}

#[test]
fn runs_many_ticks_without_waiting() {
    let mut s = session(0);
    s.press("right").unwrap();
    s.run_until(100_000);
    assert_eq!(s.tick(), 100_000);
    assert!((s.time() - 100_000.0 / 60.0).abs() < 1e-9);
    s.run_until(10); // already past
    assert_eq!(s.tick(), 100_000);
}

#[test]
fn settings_must_be_declared_and_valid() {
    let fast = Session::<Walker>::new(SimConfig::new(0).with_setting("SPEED", "240")).unwrap();
    assert_eq!(fast.sim().speed, 240.0);

    let err = Session::<Walker>::new(SimConfig::new(0).with_setting("SPEDE", "1")).unwrap_err();
    assert_eq!(
        err.to_string(),
        "undeclared setting \"SPEDE\"; did you mean \"SPEED\"? (declared: SPEED)"
    );

    let err = Session::<Walker>::new(SimConfig::new(0).with_setting("SPEED", "fast")).unwrap_err();
    assert_eq!(
        err,
        SimError::BadSetting {
            name: "SPEED".into(),
            value: "fast".into(),
            expected: "f32"
        }
    );
}

#[test]
fn reading_an_undeclared_setting_fails_the_session() {
    struct Sneaky;
    impl Simulation for Sneaky {
        fn new(setup: &mut Setup<'_>) -> Self {
            setup.setting("SECRET", 0u32);
            Sneaky
        }
        fn step(&mut self, _: &mut Tick<'_>) {}
    }
    let err = Session::<Sneaky>::new(SimConfig::new(0)).err().unwrap();
    assert_eq!(
        err.to_string(),
        "undeclared setting \"SECRET\" (declared: none)"
    );
}

#[test]
fn bad_input_is_rejected() {
    let mut s = session(0);
    s.run(5);
    assert_eq!(
        s.schedule(4, "left", Edge::Press),
        Err(SimError::PastTick { tick: 4, next: 5 })
    );
    assert!(matches!(
        s.press("jmup"),
        Err(SimError::UnknownAction { .. })
    ));
    assert!(Session::<Walker>::new(SimConfig::new(0).with_tick_hz(0)).is_err());
}

#[test]
fn tick_rate_sets_dt() {
    let mut s = Session::<Walker>::new(SimConfig::new(0).with_tick_hz(30)).unwrap();
    s.press("right").unwrap();
    s.run(30);
    // One simulated second at 120 units/s, plus up to ±1 of wind.
    assert!((s.sim().x - 120.0).abs() <= 1.0, "x = {}", s.sim().x);
}
