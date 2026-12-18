//! Sounds a simulation plays: counted by the session, checked by scenarios,
//! never part of the state.

use keel_core::{
    Code, Edge, Inspector, Scenario, Session, Setup, SimConfig, SimError, Simulation, Tick,
};

/// Fires on `fire`, and a warning goes off one second after each shot.
#[derive(Debug, Clone)]
struct Turret {
    shots: u32,
    warning_at: Option<u64>,
    mute: bool,
}

impl Simulation for Turret {
    const ACTIONS: &'static [&'static str] = &["fire"];
    const SOUNDS: &'static [&'static str] = &["shot", "warning"];

    fn new(_: &mut Setup<'_>) -> Self {
        Turret {
            shots: 0,
            warning_at: None,
            mute: false,
        }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        if tick.input.pressed("fire") {
            self.shots += 1;
            self.warning_at = Some(tick.index + 60);
            if !self.mute {
                tick.play("shot");
            }
        }
        if self.warning_at == Some(tick.index) {
            tick.play("warning");
            tick.play("warning");
        }
    }

    fn inspect(&self, s: &mut Inspector<'_>) {
        s.field("shots", self.shots);
    }
}

#[test]
fn the_session_reports_each_ticks_sounds_and_counts_them() {
    let mut session = Session::<Turret>::new(SimConfig::new(0)).unwrap();
    assert_eq!(session.sound_names().names(), ["shot", "warning"]);
    session.schedule(10, "fire", Edge::Press).unwrap();
    session.run(10);
    assert_eq!(session.sounds().count(), 0);
    session.step();
    assert_eq!(session.sounds().collect::<Vec<_>>(), ["shot"]);
    assert_eq!(session.sound_indices().collect::<Vec<_>>(), [0]);
    session.step();
    assert_eq!(session.sounds().count(), 0, "only the tick that played it");
    session.run_until(71);
    assert_eq!(session.sounds().collect::<Vec<_>>(), ["warning", "warning"]);
    assert_eq!(session.played("shot"), Ok(1));
    assert_eq!(session.played("warning"), Ok(2));
    let err = session.played("warnign").unwrap_err();
    assert_eq!(err.code(), Code::UNKNOWN_SOUND);
    assert!(
        err.to_string().contains("did you mean \"warning\"?"),
        "{err}"
    );
}

#[test]
fn sounds_are_not_state() {
    let run = |mute: bool| {
        let mut session = Session::<Turret>::new(SimConfig::new(0)).unwrap();
        session.sim_mut().mute = mute;
        session.schedule(5, "fire", Edge::Press).unwrap();
        session.run(30);
        session
    };
    let (loud, quiet) = (run(false), run(true));
    assert_eq!(loud.played("shot"), Ok(1));
    assert_eq!(quiet.played("shot"), Ok(0));
    assert_eq!(loud.checkpoint(), quiet.checkpoint());
    assert_eq!(loud.replay().to_string(), quiet.replay().to_string());
}

#[test]
fn a_replay_plays_the_same_sounds() {
    let mut session = Session::<Turret>::new(SimConfig::new(0)).unwrap();
    session.schedule(3, "fire", Edge::Press).unwrap();
    session.schedule(4, "fire", Edge::Release).unwrap();
    session.schedule(20, "fire", Edge::Press).unwrap();
    session.run(100);
    let again = session.replay().run::<Turret>().unwrap();
    for name in ["shot", "warning"] {
        assert_eq!(again.played(name), session.played(name));
    }
    assert_eq!(again.played("shot"), Ok(2));
}

#[test]
fn scenarios_check_sound_counts() {
    let text = "keel-scenario 1\n\
                10 +fire\n\
                expect 0..=10 @sound.shot = 0\n\
                expect 11 @sound.shot = 1\n\
                expect 70 @sound.warning = 0\n\
                expect 71 @sound.warning = 2\n\
                expect 71 shots = 1\n";
    text.parse::<Scenario>().unwrap().run::<Turret>().unwrap();

    let err = "keel-scenario 1\n10 +fire\nexpect 30 @sound.shot = 2\n"
        .parse::<Scenario>()
        .unwrap()
        .run::<Turret>()
        .unwrap_err();
    assert_eq!(err.code(), Code::EXPECT_FAILED);
    assert_eq!(
        err.to_string(),
        "line 3: expected @sound.shot = 2 at tick 30, got 1"
    );

    let err = "keel-scenario 1\nexpect 5 @sound.shoot = 0\n"
        .parse::<Scenario>()
        .unwrap()
        .run::<Turret>()
        .unwrap_err();
    assert_eq!(err.code(), Code::BAD_SCENARIO);
    assert_eq!(
        err.to_string(),
        "line 2: @sound.shoot: unknown sound \"shoot\"; did you mean \"shot\"? \
         (declared: shot, warning)"
    );
}

struct Typo;

impl Simulation for Typo {
    const SOUNDS: &'static [&'static str] = &["hit"];
    fn new(_: &mut Setup<'_>) -> Self {
        Typo
    }
    fn step(&mut self, tick: &mut Tick<'_>) {
        tick.play("hti");
    }
}

#[test]
#[should_panic(expected = "unknown sound \"hti\"; did you mean \"hit\"? (declared: hit)")]
fn playing_an_undeclared_sound_panics() {
    Session::<Typo>::new(SimConfig::new(0)).unwrap().step();
}

#[derive(Debug)]
struct Twice;

impl Simulation for Twice {
    const SOUNDS: &'static [&'static str] = &["hit", "hit"];
    fn new(_: &mut Setup<'_>) -> Self {
        Twice
    }
    fn step(&mut self, _: &mut Tick<'_>) {}
}

#[test]
fn bad_sound_declarations_fail_the_session() {
    let err = Session::<Twice>::new(SimConfig::new(0)).unwrap_err();
    assert_eq!(
        err,
        SimError::BadSounds("sound \"hit\" declared twice".into())
    );
    assert_eq!(err.code(), Code::BAD_SOUND_NAME);
}
