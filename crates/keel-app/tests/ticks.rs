//! Headless `--ticks` runs and checks that happen before any window opens.
//! None of these need a display or GPU.

use keel_app::{Config, Context, Game, KeyCode, Setup, Simulation, Tick, wgpu};

struct Counter {
    ticks: u64,
}

impl Simulation for Counter {
    const ACTIONS: &'static [&'static str] = &["jump"];
    const SETTINGS: &'static [&'static str] = &["KEEL_TEST_START"];

    fn new(setup: &mut Setup<'_>) -> Self {
        Counter {
            ticks: setup.setting("KEEL_TEST_START", 0),
        }
    }

    fn step(&mut self, _: &mut Tick<'_>) {
        self.ticks += 1;
    }
}

fn config(args: &[&str]) -> Config {
    Config::new("t")
        .parse_from(args.iter().map(|s| s.to_string()))
        .unwrap()
        .unwrap()
}

#[test]
fn runs_exact_ticks_and_reports() {
    let report = keel_app::run_ticks::<Counter>(&config(&["--ticks", "90", "--seed", "5"]));
    assert_eq!(report.error, None);
    assert_eq!(report.ticks, 90);
    assert_eq!(report.seed, 5);
    assert_eq!(report.sim_seconds, 1.5);
    assert!(report.settings.is_empty());
}

#[test]
fn rejects_a_wrong_key_binding_before_opening_a_window() {
    struct BadBinding;
    impl Game for BadBinding {
        type Sim = Counter;
        const BINDINGS: &'static [(KeyCode, &'static str)] = &[(KeyCode::Space, "jmup")];
        fn new(_: &Context<'_>, _: &Counter) -> Self {
            BadBinding
        }
        fn render(&mut self, _: &mut wgpu::RenderPass<'_>) {}
    }
    let err = keel_app::run::<BadBinding>(config(&[])).unwrap_err();
    assert_eq!(
        err.message,
        "bad key binding Space: unknown action \"jmup\" (declared: jump)"
    );
}

#[test]
fn windowed_run_refuses_ticks() {
    struct Plain;
    impl Game for Plain {
        type Sim = ();
        fn new(_: &Context<'_>, _: &()) -> Self {
            Plain
        }
        fn render(&mut self, _: &mut wgpu::RenderPass<'_>) {}
    }
    assert!(keel_app::run::<Plain>(config(&["--ticks", "1"])).is_err());
}
