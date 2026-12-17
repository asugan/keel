//! Scenarios: timed input, expectations on state fields and the first tick
//! where a run goes wrong. Together they are the Phase 2 exit check: run
//! the same movement scenario twice with equal checkpoints, change one
//! input and see the expectation fail at the expected tick.

use keel_core::{
    Inspector, Scenario, Session, Setup, SimConfig, SimError, Simulation, Tick, Value,
};

/// A runner on integer positions: walks 2 units per tick (or `SPEED`),
/// jumps, and draws a seeded gust value every tick.
#[derive(Debug, Clone, PartialEq)]
struct Runner {
    x: i64,
    y: i64,
    vy: i64,
    jumps: u32,
    speed: i64,
    gust: u32,
    name: String,
}

impl Simulation for Runner {
    const ACTIONS: &'static [&'static str] = &["left", "right", "jump"];
    const SETTINGS: &'static [&'static str] = &["SPEED"];

    fn new(setup: &mut Setup<'_>) -> Self {
        Runner {
            x: 0,
            y: 0,
            vy: 0,
            jumps: 0,
            speed: setup.setting("SPEED", 2),
            gust: 0,
            name: "runner".into(),
        }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        let input = tick.input;
        self.x += input.axis("left", "right") as i64 * self.speed;
        if input.pressed("jump") && self.y == 0 {
            self.vy = 5;
            self.jumps += 1;
        }
        self.y = (self.y + self.vy).max(0);
        self.vy = if self.y > 0 { self.vy - 1 } else { 0 };
        self.gust = tick.rng.below(100);
    }

    fn inspect(&self, s: &mut Inspector<'_>) {
        s.group("runner", |s| {
            s.field("x", self.x);
            s.field("y", self.y);
            s.field("vy", self.vy);
        });
        s.field("jumps", self.jumps);
        s.field("speed", self.speed);
        s.field("gust", self.gust);
        s.field("name", self.name.as_str());
    }
}

const WALK: &str = "\
keel-scenario 1
# Walk right for a second, jump once, then stop.
seed 7
ticks 90
0 +right
30 +jump
31 -jump
60 -right
expect 30 runner.x = 60
expect 0..=end runner.y >= 0
expect 31..36 runner.y > 0
expect 60..=end runner.x = 120
expect end jumps = 1
expect end name = \"runner\"
";

#[test]
fn the_same_scenario_twice_gives_equal_checkpoints() {
    let scenario: Scenario = WALK.parse().unwrap();
    assert_eq!(scenario.ticks, 90);
    let first = scenario.run::<Runner>().unwrap();
    let second = scenario.run::<Runner>().unwrap();
    assert_eq!(first.checkpoints(), second.checkpoints());
    assert_eq!(first.checkpoint(), second.checkpoint());
    assert_eq!(first.sim(), second.sim());
    assert_eq!(first.config().seed, 7);
}

#[test]
fn a_changed_input_fails_at_the_expected_tick() {
    // Release right at tick 40 instead of 60: the walk ends 40 units short.
    let edited: Scenario = WALK.replace("60 -right", "40 -right").parse().unwrap();
    let err = edited.run::<Runner>().unwrap_err();
    assert_eq!(
        err.to_string(),
        "line 12: expected runner.x = 120 at ticks 60..=90, got 80 at tick 60"
    );

    // The same check step by step: counts and every failure.
    let (mut session, mut expectations) = edited.start::<Runner>(&SimConfig::new(0)).unwrap();
    while session.tick() < edited.ticks {
        session.step();
        expectations.check(&session).unwrap();
    }
    assert_eq!((expectations.len(), expectations.passed()), (6, 5));
    assert_eq!(expectations.failed_at(), Some(60));
    let failure = expectations.failures()[0];
    assert_eq!(
        (failure.line, failure.tick, &failure.actual),
        (12, 60, &Value::Int(80))
    );

    // Run side by side with the original: the first difference is right
    // after the moved release, at tick 41, with the cause and the effect.
    let original: Scenario = WALK.parse().unwrap();
    let defaults = SimConfig::new(0);
    let (mut baseline, _) = original.start::<Runner>(&defaults).unwrap();
    let (mut session, _) = edited.start::<Runner>(&defaults).unwrap();
    let difference = session.compare(&mut baseline, edited.ticks).unwrap();
    assert_eq!(difference.tick, 41);
    assert_eq!(
        difference.to_string(),
        "state first differs at tick 41 (tick 40 ran differently): \
         @held: \"right\" -> \"\", runner.x: 82 -> 80"
    );
}

#[test]
fn a_range_reports_the_first_tick_it_fails_at() {
    let err = Scenario::new(40)
        .tap(10, "jump")
        .expect_during(0.., "runner.y < 12")
        .run::<Runner>()
        .unwrap_err();
    // y after the jump: 5, 9, 12, … (tick 10 runs the jump).
    assert_eq!(
        err.to_string(),
        "expected runner.y < 12 at ticks 0..=40, got 12 at tick 13 (held at 0..=12)"
    );
}

#[test]
fn several_failures_report_the_earliest_and_count_the_rest() {
    let err = Scenario::new(10)
        .press(0, "right")
        .expect(10, "runner.x = 0")
        .expect(5, "jumps = 1")
        .expect(10, "jumps = 1")
        .run::<Runner>()
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "expected jumps = 1 at tick 5, got 0 (2 more failed expectations)"
    );
}

#[test]
fn settings_seed_and_tick_rate_come_from_the_scenario() {
    let scenario: Scenario = "keel-scenario 1\nsetting SPEED 3\ntick_hz 30\n\
                              0 +right\nexpect 10 runner.x = 30\nexpect 10 speed = 3\n"
        .parse()
        .unwrap();
    let session = scenario.run::<Runner>().unwrap();
    assert_eq!(session.config().tick_hz, 30);
    assert_eq!(session.config().seed, 0);

    // Runner defaults fill in what the scenario leaves out.
    let (session, _) = scenario
        .start::<Runner>(&SimConfig::new(42).with_setting("SPEED", "9"))
        .unwrap();
    assert_eq!(session.config().seed, 42);
    assert_eq!(session.config().setting("SPEED"), Some("3"));
}

#[test]
fn bad_fields_and_values_are_errors_with_their_line() {
    let run = |expect: &str| {
        format!("keel-scenario 1\nticks 5\n{expect}\n")
            .parse::<Scenario>()
            .unwrap()
            .run::<Runner>()
            .unwrap_err()
    };
    let err = run("expect 1 mana = 3");
    assert!(matches!(err, SimError::BadScenario { line: 3, .. }));
    assert_eq!(
        err.to_string(),
        "line 3: unknown state field \"mana\" (fields: runner.*, jumps, speed, gust, name)"
    );
    assert_eq!(
        run("expect 1 runner = 3").to_string(),
        "line 3: \"runner\" is a group, not a field; name one of its fields \
         (runner.x, runner.y, runner.vy)"
    );
    assert_eq!(
        run("expect 1 name > 3").to_string(),
        "line 3: name is a string (\"runner\"); it cannot be compared with 3"
    );
    assert!(matches!(
        "keel-scenario 1\n0 +fly\n"
            .parse::<Scenario>()
            .unwrap()
            .run::<Runner>(),
        Err(SimError::UnknownAction { .. })
    ));
}

#[test]
fn check_lines_still_catch_divergence() {
    // Record checkpoints with a passing run, then edit the input.
    let scenario: Scenario = WALK.parse().unwrap();
    let mut with_checks = scenario.clone();
    with_checks.checkpoints = scenario.run::<Runner>().unwrap().checkpoints().to_vec();
    assert_eq!(with_checks.checkpoints.len(), 2);
    let text = with_checks.to_string();
    assert!(text.contains("\ncheck 60 "), "{text}");
    let reread: Scenario = text.parse().unwrap();
    reread.run::<Runner>().unwrap();

    // A different seed changes the gusts, so checkpoint 60 does not match,
    // while every expectation still holds.
    let mut reseeded = reread.clone();
    reseeded.seed = Some(8);
    let err = reseeded.run::<Runner>().unwrap_err();
    assert!(
        matches!(err, SimError::Diverged(ref d) if d.tick == 0),
        "{err}"
    );
}

#[test]
fn compare_reports_setup_differences_at_tick_zero() {
    let a = Session::<Runner>::new(SimConfig::new(1)).unwrap();
    let b = Session::<Runner>::new(SimConfig::new(1).with_setting("SPEED", "4")).unwrap();
    let difference = b.difference(&a).unwrap();
    assert_eq!(
        difference.to_string(),
        "state differs before the first tick (setup or settings): speed: 2 -> 4"
    );
    let mut a2 = a.clone();
    let mut c = a.clone();
    assert_eq!(c.compare(&mut a2, 100), None);
    assert_eq!((c.tick(), a2.tick()), (100, 100));
    assert_eq!(b.tick(), 0);
}
