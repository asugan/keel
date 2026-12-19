//! Headless `--ticks` and `--replay` runs and checks that happen before any
//! window opens. None of these need a display or GPU.

use std::path::PathBuf;

use keel_app::{
    Config, Context, Diagnostic, Draw, Frame, Game, Inspector, KeyCode, Setup, Simulation, Tick,
    Value,
};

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
        report.error.unwrap().line(),
        "error[E307]: --fields: unknown state field \"hp\" (fields: ticks, airborne)"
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
    let error = report
        .error
        .unwrap()
        .line()
        .replace(arg(&input), "edited.replay");
    assert_eq!(
        error,
        "error[E401]: edited.replay: state diverged from the replay at checkpoint 120: one of \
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
        error.line().replace(arg(&path), name)
    };
    let head = "keel-replay 1\nseed 0\ntick_hz 60\nticks 9\n";
    assert_eq!(
        run(
            "content.replay",
            "keel-replay 1\nseed 0\ntick_hz 60\ncontent r1\nticks 9\n"
        ),
        "error[E304]: content.replay:4: replay was recorded with content \"r1\" but content none \
         is loaded"
    );
    assert_eq!(
        run("action.replay", &format!("{head}2 +jmup\n")),
        "error[E204]: action.replay:5: unknown action \"jmup\"; did you mean \"jump\"? \
         (declared: jump)"
    );
    assert_eq!(
        run("setting.replay", &format!("{head}setting SPEED 2\n")),
        "error[E205]: setting.replay:5: undeclared setting \"SPEED\" (declared: KEEL_TEST_START)"
    );
    assert_eq!(
        run("order.replay", &format!("{head}5 +jump\n2 -jump\n")),
        "error[E302]: order.replay:6: tick 2 comes after tick 5; input lines must be in tick order"
    );
    let missing = dir.join("missing.replay");
    let error = keel_app::run_ticks::<Counter>(&config(&["--replay", arg(&missing)]))
        .error
        .unwrap();
    assert_eq!(error.code, keel_app::Code::READ_FAILED);
    assert!(
        error.message.starts_with("could not read replay "),
        "{error}"
    );
    std::fs::remove_dir_all(dir).ok();
}

const SCENARIO: &str = "keel-scenario 1
seed 3
setting KEEL_TEST_START 100
10 +jump
20 -jump
expect 30 airborne = 10
expect 0..=end ticks >= 100
";

#[test]
fn balance_is_a_scenario_default_and_recordings_are_self_contained() {
    let dir = scratch("balance");
    let path = dir.join("jump.scenario");
    let balance = dir.join("game.balance");
    let replay = dir.join("jump.replay");
    let run = || {
        keel_app::run_ticks::<Counter>(&config(&[
            "--balance",
            arg(&balance),
            "--scenario",
            arg(&path),
            "--record",
            arg(&replay),
        ]))
    };
    std::fs::write(&balance, "KEEL_TEST_START=200").unwrap();
    std::fs::write(&path, SCENARIO).unwrap();
    assert_eq!(run().settings[0].1, "100");
    std::fs::write(&path, SCENARIO.replace("setting KEEL_TEST_START 100", "")).unwrap();
    let report = run();
    assert_eq!(report.error, None);
    assert_eq!(report.settings[0].1, "200");
    std::fs::remove_file(balance).unwrap();
    let played = keel_app::run_ticks::<Counter>(&config(&["--replay", arg(&replay)]));
    assert_eq!((played.error, played.checkpoint), (None, report.checkpoint));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn runs_a_scenario_and_reports_its_expectations() {
    let dir = scratch("scenario");
    let path = dir.join("jump.scenario");
    std::fs::write(&path, SCENARIO).unwrap();
    let replay = dir.join("jump.replay");

    let report = keel_app::run_ticks::<Counter>(&config(&[
        "--scenario",
        arg(&path),
        "--record",
        arg(&replay),
    ]));
    assert_eq!(report.error, None);
    assert_eq!((report.seed, report.ticks, report.inputs), (3, 30, 2));
    assert_eq!(report.settings, [("KEEL_TEST_START".into(), "100".into())]);
    let scenario = report.scenario.clone().unwrap();
    assert_eq!(scenario.path, path);
    assert_eq!((scenario.expects, scenario.passed), (2, 2));
    assert_eq!((scenario.failed_at, scenario.failures.len()), (None, 0));
    let json = report.to_json();
    assert!(
        json.contains(r#""expects":2,"passed":2,"failed_at":null,"failures":[]}"#),
        "{json}"
    );
    assert!(!json.contains("\"compare\""), "{json}");

    // The recording replays the same run.
    let played = keel_app::run_ticks::<Counter>(&config(&["--replay", arg(&replay)]));
    assert_eq!((played.error, played.checkpoint), (None, report.checkpoint));

    // --seed overrides the scenario's seed.
    let report =
        keel_app::run_ticks::<Counter>(&config(&["--scenario", arg(&path), "--seed", "5"]));
    assert_eq!((report.error, report.seed), (None, 5));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn scenario_samples_match_session_and_keep_late_checks() {
    use keel_core::{Code, Scenario, SimConfig};
    let path = scratch("samples").join("jump.scenario");
    let fixture = format!("{SCENARIO}expect 11 airborne = 1\nexpect end ticks = 130\n");
    std::fs::write(&path, &fixture).unwrap();
    let run = |at: &str, fields: &str| {
        keel_app::run_ticks::<Counter>(&config(&[
            "--scenario",
            arg(&path),
            "--fields",
            fields,
            "--at",
            at,
        ]))
    };
    let report = run("30,11,0,29,11", "*");
    assert_eq!(report.error, None);
    assert_eq!(report.seed, 3);
    let scenario: Scenario = fixture.parse().unwrap();
    let (mut session, _) = scenario.start::<Counter>(&SimConfig::new(0)).unwrap();
    let mut expected = Vec::new();
    for tick in [0, 11, 29, 30] {
        while session.tick() < tick {
            session.step();
        }
        expected.push((tick, session.state()));
    }
    assert_eq!(report.scenario.as_ref().unwrap().samples, expected);
    assert_eq!(report.state, Some(session.state()));
    assert_eq!(report.checkpoint, Some(session.checkpoint()));
    assert!(report.to_json().contains(r#""samples":[{"tick":0,"state":{"ticks":100,"airborne":0}},{"tick":11,"state":{"ticks":111,"airborne":1}}"#));
    assert_eq!(
        run("31", "ticks").error.unwrap().code,
        Code::BAD_OPTION_VALUE
    );
    assert_eq!(
        run("11", "missing").error.unwrap().code,
        Code::UNKNOWN_FIELD
    );
    let failing = fixture.replace("ticks = 130", "ticks = 131");
    std::fs::write(&path, &failing).unwrap();
    let report = run("11,30", "ticks");
    assert_eq!(report.error.unwrap().code, Code::EXPECT_FAILED);
    let result = report.scenario.unwrap();
    assert_eq!(result.failed_at, Some(30));
    assert_eq!(result.samples[1].1.get("ticks"), Some(&Value::UInt(130)));
    assert_eq!(
        run("11", "missing").error.unwrap().code,
        Code::EXPECT_FAILED
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), failing);
    std::fs::write(&path, "keel-scenario 1\nticks 30\n30 +jump\n").unwrap();
    let err = run("30", "ticks").error.unwrap();
    assert_eq!(err.code, Code::BAD_SCENARIO);
    assert!(err.line().contains("increase ticks to at least 31"));
}

#[test]
fn a_failing_scenario_names_the_line_tick_and_value() {
    let dir = scratch("scenario-fail");
    let path = dir.join("jump.scenario");
    std::fs::write(&path, SCENARIO.replace("20 -jump", "15 -jump")).unwrap();
    let report = keel_app::run_ticks::<Counter>(&config(&["--scenario", arg(&path)]));
    let error = report
        .error
        .clone()
        .unwrap()
        .line()
        .replace(arg(&path), "jump.scenario");
    assert_eq!(
        error,
        "error[E402]: jump.scenario:6: expected airborne = 10 at tick 30, got 5"
    );
    let scenario = report.scenario.unwrap();
    assert_eq!((scenario.passed, scenario.failed_at), (1, Some(30)));
    assert_eq!(
        scenario.failures,
        ["line 6: expected airborne = 10 at tick 30, got 5"]
    );
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn compare_reports_the_first_difference() {
    let dir = scratch("compare");
    let original = dir.join("original.scenario");
    std::fs::write(&original, SCENARIO).unwrap();
    let edited = dir.join("edited.scenario");
    std::fs::write(&edited, SCENARIO.replace("20 -jump", "15 -jump")).unwrap();

    let report = keel_app::run_ticks::<Counter>(&config(&[
        "--scenario",
        arg(&edited),
        "--compare",
        arg(&original),
    ]));
    let compare = report.compare.clone().unwrap();
    assert_eq!(compare.path, original);
    let difference = compare.difference.unwrap();
    assert_eq!(difference.tick, 16);
    assert_eq!(
        difference.to_string(),
        "state first differs at tick 16 (tick 15 ran differently): \
         @held: \"jump\" -> \"\", airborne: 6 -> 5"
    );
    assert!(report.to_json().contains(r#""compare":{"path":"#));

    // The same run compared with itself, and a recorded replay of it: no
    // difference, and not an error.
    let replay = dir.join("original.replay");
    let report = keel_app::run_ticks::<Counter>(&config(&[
        "--scenario",
        arg(&original),
        "--compare",
        arg(&original),
        "--record",
        arg(&replay),
    ]));
    assert_eq!(report.error, None);
    assert_eq!(report.compare.unwrap().difference, None);
    let report = keel_app::run_ticks::<Counter>(&config(&[
        "--replay",
        arg(&replay),
        "--compare",
        arg(&original),
    ]));
    assert_eq!(
        (report.error, report.compare.unwrap().difference),
        (None, None)
    );

    // Plain ticks against the scenario: the setting differs from the start.
    let report =
        keel_app::run_ticks::<Counter>(&config(&["--ticks", "30", "--compare", arg(&original)]));
    assert_eq!(report.error, None);
    let difference = report.compare.unwrap().difference.unwrap();
    assert_eq!(difference.tick, 0);
    assert!(
        difference.to_string().contains("ticks: 100 -> 0"),
        "{difference}"
    );
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn bad_scenarios_fail_with_the_file_and_reason() {
    let dir = scratch("scenario-bad");
    let run = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        let error = keel_app::run_ticks::<Counter>(&config(&["--scenario", arg(&path)]))
            .error
            .unwrap();
        error.line().replace(arg(&path), name)
    };
    assert_eq!(
        run(
            "field.scenario",
            "keel-scenario 1\nticks 5\nexpect 2 hp = 3\n"
        ),
        "error[E303]: field.scenario:3: unknown state field \"hp\" (fields: ticks, airborne)"
    );
    assert_eq!(
        run("replay.scenario", "keel-replay 1\n"),
        "error[E303]: replay.scenario:1: not a Keel scenario: the first line must be \
         \"keel-scenario 1\""
    );
    assert_eq!(
        run(
            "content.scenario",
            "keel-scenario 1\ncontent r1\nexpect 1 ticks = 1\n"
        ),
        "error[E304]: content.scenario:2: scenario is for content \"r1\" but content none is \
         loaded"
    );
    let missing = dir.join("missing.scenario");
    let report = keel_app::run_ticks::<Counter>(&config(&["--scenario", arg(&missing)]));
    assert!(
        report
            .error
            .unwrap()
            .message
            .starts_with("could not read scenario "),
        "{missing:?}"
    );
    let report =
        keel_app::run_ticks::<Counter>(&config(&["--ticks", "1", "--compare", arg(&missing)]));
    assert!(
        report
            .error
            .unwrap()
            .message
            .starts_with("could not read --compare file "),
        "{missing:?}"
    );
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn rejects_a_wrong_key_binding_before_opening_a_window() {
    struct BadBinding;
    impl Game for BadBinding {
        type Sim = Counter;
        const BINDINGS: &'static [(KeyCode, &'static str)] = &[(KeyCode::Space, "jmup")];
        fn new(_: &mut Context<'_>, _: &Counter) -> Result<Self, Diagnostic> {
            Ok(BadBinding)
        }
        fn draw(&mut self, _: &mut Draw<'_>, _: &Frame<'_, Counter>) {}
    }
    let err = keel_app::run::<BadBinding>(config(&[])).unwrap_err();
    assert_eq!(err.code, keel_app::Code::UNKNOWN_ACTION);
    assert_eq!(
        err.message,
        "bad key binding Space: unknown action \"jmup\"; did you mean \"jump\"? (declared: jump)"
    );
}

#[test]
fn windowed_run_refuses_ticks() {
    struct Plain;
    impl Game for Plain {
        type Sim = ();
        fn new(_: &mut Context<'_>, _: &()) -> Result<Self, Diagnostic> {
            Ok(Plain)
        }
        fn draw(&mut self, _: &mut Draw<'_>, _: &Frame<'_, ()>) {}
    }
    assert!(keel_app::run::<Plain>(config(&["--ticks", "1"])).is_err());
    assert!(keel_app::run::<Plain>(config(&["--replay", "a.replay"])).is_err());
    assert!(keel_app::run::<Plain>(config(&["--scenario", "a.scenario"])).is_err());
}
