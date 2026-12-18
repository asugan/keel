//! Sounds a game loads, checked without an audio device: every name the
//! simulation declares needs a WAV, every WAV a declared name.
//!
//! The fixtures are the `warning` example's sounds.

use keel_app::{
    Code, Context, Diagnostic, Draw, Frame, Game, Session, Setup, SimConfig, Simulation, SoundFile,
    Tick, check_game, sound,
};

const MARK: SoundFile = sound!("mark", "examples/assets/sounds");
const HIT: SoundFile = sound!("hit", "examples/assets/sounds");

struct Boss;

impl Simulation for Boss {
    const SOUNDS: &'static [&'static str] = &["mark", "hit"];
    fn new(_: &mut Setup<'_>) -> Self {
        Boss
    }
    fn step(&mut self, tick: &mut Tick<'_>) {
        if tick.index == 2 {
            tick.play("mark");
        }
    }
}

/// A view of `Boss` that loads `files(CASE)`.
struct View<const CASE: u8>;

fn files(case: u8) -> Vec<SoundFile> {
    match case {
        // Both, quieter shots.
        0 => vec![HIT, MARK.volume(0.4)],
        // One missing.
        1 => vec![MARK],
        // A file the simulation does not declare.
        2 => vec![MARK, HIT, SoundFile { name: "hti", ..HIT }],
        // The same name twice.
        3 => vec![MARK, HIT, MARK],
        // Not a WAV file.
        _ => vec![
            HIT,
            SoundFile {
                wav: b"ID3\x04 an mp3",
                ..MARK
            },
        ],
    }
}

impl<const CASE: u8> Game for View<CASE> {
    type Sim = Boss;

    fn new(ctx: &mut Context<'_>, _: &Boss) -> Result<Self, Diagnostic> {
        for file in files(CASE) {
            ctx.add_sound(file)?;
        }
        Ok(View)
    }

    fn draw(&mut self, _: &mut Draw<'_>, _: &Frame<'_, Boss>) {}
}

#[test]
fn the_example_sounds_load() {
    check_game::<View<0>>().unwrap();
    let mark = MARK.load().unwrap();
    assert_eq!((mark.rate(), mark.channels()), (22_050, 1));
    assert_eq!(mark.duration_ms(), 280);
    assert_eq!(MARK.volume(0.4).volume, 0.4);
    assert_eq!(MARK.path(), "examples/assets/sounds/mark.wav");
}

#[test]
fn a_declared_sound_without_a_file_fails() {
    let err = check_game::<View<1>>().unwrap_err();
    assert_eq!(err.code, Code::UNKNOWN_SOUND);
    assert_eq!(
        err.message,
        "the simulation plays sound \"hit\" but the game loads no file for it: add \
         ctx.add_sound(sound!(\"hit\"))? to Game::new (assets/sounds/hit.wav)"
    );
}

#[test]
fn a_file_the_simulation_does_not_declare_fails() {
    let err = check_game::<View<2>>().unwrap_err();
    assert_eq!(err.code, Code::UNKNOWN_SOUND);
    assert_eq!(
        err.message,
        "examples/assets/sounds/hti.wav: the simulation declares no sound \"hti\"; did you mean \
         \"hit\"? (Simulation::SOUNDS: mark, hit); declare it or rename the file"
    );
}

#[test]
fn loading_a_sound_twice_fails() {
    let err = check_game::<View<3>>().unwrap_err();
    assert_eq!(err.code, Code::BAD_SOUND_NAME);
    assert_eq!(
        err.message,
        "examples/assets/sounds/mark.wav: sound \"mark\" is loaded twice"
    );
}

#[test]
fn a_file_that_is_not_wav_fails_with_its_path() {
    let err = check_game::<View<4>>().unwrap_err();
    assert_eq!(err.code, Code::BAD_ASSET);
    assert!(
        err.message
            .starts_with("examples/assets/sounds/mark.wav: not a WAV file"),
        "{}",
        err.message
    );
}

#[test]
fn headless_sessions_count_what_plays() {
    let mut session = Session::<Boss>::new(SimConfig::new(0)).unwrap();
    session.run(3);
    assert_eq!(session.sounds().collect::<Vec<_>>(), ["mark"]);
    assert_eq!(session.played("mark"), Ok(1));
    assert_eq!(session.played("hit"), Ok(0));
}
