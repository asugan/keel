//! Plays a replay back in a real window and records it again.
//!
//! A separate binary from `window.rs` because winit allows one event loop
//! per process; `harness = false` because it needs the main thread. Skips
//! when there is no display.

use keel_app::{
    Config, Context, Diagnostic, Draw, Frame, Game, Inspector, Replay, Session, Setup, Simulation,
    Tick,
};

/// Counts jumps; drawn as nothing.
struct Jumps(u32);

impl Simulation for Jumps {
    const ACTIONS: &'static [&'static str] = &["jump"];
    fn new(_: &mut Setup<'_>) -> Self {
        Jumps(0)
    }
    fn step(&mut self, tick: &mut Tick<'_>) {
        self.0 += u32::from(tick.input.pressed("jump"));
    }
    fn inspect(&self, s: &mut Inspector<'_>) {
        s.field("jumps", self.0);
    }
}

struct JumpView;

impl Game for JumpView {
    type Sim = Jumps;
    fn new(_: &mut Context<'_>, _: &Jumps) -> Result<Self, Diagnostic> {
        Ok(JumpView)
    }
    fn draw(&mut self, _: &mut Draw<'_>, _: &Frame<'_, Jumps>) {}
}

/// A windowed playback applies the replay's input as ticks pass, checks
/// its checkpoints, and recording it gives back the replay up to the tick
/// reached.
fn replay_in_a_window() {
    let dir = std::env::temp_dir();
    let input = dir.join(format!("keel-window-test-{}.replay", std::process::id()));
    let output = dir.join(format!(
        "keel-window-test-{}-out.replay",
        std::process::id()
    ));
    let mut session = Session::<Jumps>::new(keel_app::SimConfig::new(5)).unwrap();
    session.set_checkpoint_every(10);
    for tick in 0..300 {
        session
            .schedule(tick * 2, "jump", keel_app::Edge::Press)
            .unwrap();
        session
            .schedule(tick * 2 + 1, "jump", keel_app::Edge::Release)
            .unwrap();
    }
    session.run(600);
    let replay = session.replay();
    assert_eq!(replay.checkpoints.len(), 61);
    std::fs::write(&input, replay.to_string()).unwrap();

    let config = Config::new("keel replay test")
        .parse_from(
            [
                "--frames",
                "120",
                "--size",
                "200x150",
                "--replay",
                input.to_str().unwrap(),
                "--record",
                output.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap()
        .unwrap();
    let report = keel_app::run::<JumpView>(config).unwrap_or_else(|err| panic!("{err}"));
    let recorded: Replay = std::fs::read_to_string(&output).unwrap().parse().unwrap();
    std::fs::remove_file(&input).ok();
    std::fs::remove_file(&output).ok();

    assert!(report.ticks > 0, "no ticks in 120 frames");
    assert_eq!(report.diverged_at, None);
    assert_eq!(
        report.checks,
        report.ticks / 10 + 1,
        "checkpoints 0, 10, … reached"
    );
    assert_eq!(recorded.ticks, report.ticks);
    assert_eq!(recorded.config, replay.config);
    let expected: Vec<_> = replay
        .inputs
        .iter()
        .filter(|i| i.tick < report.ticks)
        .cloned()
        .collect();
    assert_eq!(recorded.inputs, expected);
    assert_eq!(report.inputs, expected.len() as u64);
    assert_eq!(report.record.as_deref(), Some(output.as_path()));
    println!("replay window test passed: {}", report.to_json());
}

fn main() {
    let has_display = ["DISPLAY", "WAYLAND_DISPLAY"]
        .iter()
        .any(|var| std::env::var_os(var).is_some_and(|v| !v.is_empty()));
    if cfg!(target_os = "linux") && !has_display {
        println!("replay window test skipped: no DISPLAY or WAYLAND_DISPLAY");
        return;
    }
    replay_in_a_window();
}
