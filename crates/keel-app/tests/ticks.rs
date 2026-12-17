//! Headless `--ticks` and `--replay` runs and checks that happen before any
//! window opens. None of these need a display or GPU.

use std::path::PathBuf;

use keel_app::{Config, Context, Game, Inspector, KeyCode, Setup, Simulation, Tick, Value, wgpu};

struct Counter {
    ticks: u64,
    /// Ticks with jump held.
    airborne: u64,
}

impl Simulation for Counter {
    const ACTIONS: &'static [&'static str] = &["jump"];
    const SETTINGS: &'static [&'static str] = &["KEEL_TEST_START"];

    fn new(setup: &mut Setup<'_>) -> Self {
        Counter {
            ticks: setup.setting("KEEL_TEST_START", 0),
            airborne: 0,
        }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        self.ticks += 1;
        self.airborne += u64::from(tick.input.held("jump"));
    }

    fn inspect(&self, s: &mut Inspector<'_>) {
        s.field("ticks", self.ticks);
        s.field("airborne", self.airborne);
    }
}

/// The replay text with each `check` line's hash left out.
fn without_hashes(text: &str) -> String {
    text.lines()
        .map(|line| match line.strip_prefix("check ") {
            Some(rest) => format!("check {}\n", rest.split(' ').next().unwrap()),
            None => format!("{line}\n"),
        })
        .collect()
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
    assert_eq!(report.checkpoint.map(|c| c.tick), Some(90));
    assert_eq!(
        (report.checks, report.diverged_at, report.state),
        (0, None, None)
    );
}

#[test]
fn reports_selected_state_fields() {
    let report = keel_app::run_ticks::<Counter>(&config(&["--ticks", "90", "--fields", "ticks"]));
    assert_eq!(report.error, None);
    let state = report.state.unwrap();
    assert_eq!(state.to_string(), "ticks=90\n");
    assert_eq!(state.get("ticks"), Some(&Value::UInt(90)));
    assert!(report_json_has(
        &["--ticks", "1", "--fields", "*"],
        r#""state":{"ticks":1,"airborne":0}"#
    ));

    let report = keel_app::run_ticks::<Counter>(&config(&["--ticks", "1", "--fields", "hp"]));
    assert_eq!(
        report.error.as_deref(),
        Some("--fields: unknown state field \"hp\" (fields: ticks, airborne)")
    );
}

fn report_json_has(args: &[&str], part: &str) -> bool {
    let json = keel_app::run_ticks::<Counter>(&config(args)).to_json();
    json.contains(part) || panic!("{part} not in {json}")
}

/// A fresh directory for one test's files.
fn scratch(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("keel-ticks-{}-{test}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn arg(path: &std::path::Path) -> &str {
    path.to_str().unwrap()
}

#[test]
fn records_a_headless_run() {
    let dir = scratch("record");
    let out = dir.join("new/dir/run.replay");
    let report = keel_app::run_ticks::<Counter>(&config(&[
        "--ticks",
        "30",
        "--seed",
        "9",
        "--record",
        arg(&out),
    ]));
    assert_eq!(report.error, None);
    assert_eq!(report.record.as_deref(), Some(out.as_path()));
    let text = std::fs::read_to_string(&out).unwrap();
    assert_eq!(
        without_hashes(&text),
        "keel-replay 1\nseed 9\ntick_hz 60\nticks 30\ncheck 0\ncheck 30\n"
    );
    let last = report.checkpoint.unwrap().to_string();
    assert!(text.ends_with(&format!("check {last}\n")), "{text}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn plays_a_replay_back_and_records_it_again() {
    let dir = scratch("replay");
    let input = dir.join("in.replay");
    let text = "keel-replay 1\nseed 3\ntick_hz 30\ncontent rev-2\nticks 20\n0 +jump\n5 -jump\n";
    std::fs::write(&input, text).unwrap();
    let output = dir.join("out.replay");

    let mut c = config(&["--replay", arg(&input), "--record", arg(&output)]);
    c.content = Some("rev-2".into());
    let report = keel_app::run_ticks::<Counter>(&c);
    assert_eq!(report.error, None);
    assert_eq!((report.seed, report.tick_hz), (3, 30));
    assert_eq!(report.content.as_deref(), Some("rev-2"));
    assert_eq!((report.ticks, report.inputs), (20, 2));
    assert_eq!(report.replay.as_deref(), Some(input.as_path()));
    let recorded = std::fs::read_to_string(&output).unwrap();
    assert_eq!(
        without_hashes(&recorded),
        "keel-replay 1\nseed 3\ntick_hz 30\ncontent rev-2\nticks 20\n\
         check 0\n0 +jump\n5 -jump\ncheck 20\n"
    );

    // The recording plays back with both checkpoints matched and records
    // itself again.
    std::fs::write(&input, &recorded).unwrap();
    let mut c = config(&["--replay", arg(&input), "--record", arg(&output)]);
    c.content = Some("rev-2".into());
    let report = keel_app::run_ticks::<Counter>(&c);
    assert_eq!(
        (report.error, report.checks, report.diverged_at),
        (None, 2, None)
    );
    assert_eq!(std::fs::read_to_string(&output).unwrap(), recorded);

    // --ticks stops early or runs on past the end.
    for (ticks, inputs) in [("4", 1), ("8", 2), ("50", 2)] {
        let mut c = config(&["--replay", arg(&input), "--ticks", ticks]);
        c.content = Some("rev-2".into());
        let report = keel_app::run_ticks::<Counter>(&c);
        assert_eq!(report.error, None);
        assert_eq!(report.ticks.to_string(), ticks);
        assert_eq!(report.inputs, inputs);
    }
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn an_edited_replay_reports_where_it_diverges() {
    let dir = scratch("diverge");
    let original = dir.join("original.replay");
    let mut c = config(&["--ticks", "120", "--record", arg(&original)]);
    c.seed = 4;
    assert_eq!(keel_app::run_ticks::<Counter>(&c).error, None);
    let input = dir.join("edited.replay");
    let text = std::fs::read_to_string(&original).unwrap();
    // Counter takes no input, so add a jump between the checkpoints at 60 and 120.
    let edited = text.replace("\ncheck 120 ", "\n70 +jump\n80 -jump\ncheck 120 ");
    assert_ne!(edited, text);
    std::fs::write(&input, edited).unwrap();
    let output = dir.join("again.replay");

    let report = keel_app::run_ticks::<Counter>(&config(&[
        "--replay",
        arg(&input),
        "--record",
        arg(&output),
        "--fields",
        "airborne",
    ]));
    assert_eq!((report.checks, report.diverged_at), (2, Some(120)));
    let error = report.error.unwrap().replace(arg(&input), "edited.replay");
    assert_eq!(
        error,
        "replay edited.replay: state diverged from the replay at checkpoint 120: one of \
         ticks 60..=119 ran differently (checkpoint 60 matched). If the change is intended, \
         record the replay again: --replay edited.replay --record PATH"
    );
    // The run still went to the end, reported and recorded fresh checkpoints.
    assert_eq!(report.ticks, 120);
    assert_eq!(report.state.unwrap().to_string(), "airborne=10\n");
    let again = std::fs::read_to_string(&output).unwrap();
    let report = keel_app::run_ticks::<Counter>(&config(&["--replay", arg(&output)]));
    assert_eq!((report.error, report.checks), (None, 3));
    assert!(again.contains("70 +jump\n80 -jump\n"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn bad_replays_fail_with_the_file_and_reason() {
    let dir = scratch("bad");
    let run = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        let error = keel_app::run_ticks::<Counter>(&config(&["--replay", arg(&path)]))
            .error
            .unwrap();
        error.replace(arg(&path), name)
    };
    let head = "keel-replay 1\nseed 0\ntick_hz 60\nticks 9\n";
    assert_eq!(
        run(
            "content.replay",
            "keel-replay 1\nseed 0\ntick_hz 60\ncontent r1\nticks 9\n"
        ),
        "replay content.replay: replay was recorded with content \"r1\" but content none is loaded"
    );
    assert_eq!(
        run("action.replay", &format!("{head}2 +jmup\n")),
        "replay action.replay: unknown action \"jmup\" (declared: jump)"
    );
    assert_eq!(
        run("setting.replay", &format!("{head}setting SPEED 2\n")),
        "replay setting.replay: undeclared setting \"SPEED\" (declared: KEEL_TEST_START)"
    );
    assert_eq!(
        run("order.replay", &format!("{head}5 +jump\n2 -jump\n")),
        "replay order.replay: line 6: tick 2 comes after tick 5; input lines must be in tick order"
    );
    let missing = dir.join("missing.replay");
    let error = keel_app::run_ticks::<Counter>(&config(&["--replay", arg(&missing)]))
        .error
        .unwrap();
    assert!(error.starts_with("could not read replay "), "{error}");
    std::fs::remove_dir_all(dir).ok();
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
    assert!(keel_app::run::<Plain>(config(&["--replay", "a.replay"])).is_err());
}
