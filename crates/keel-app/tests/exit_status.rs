//! `launch` as a process: diagnostics on stderr, one JSON line on stdout and
//! the exit status of each kind of failure. The test runs itself again as
//! the game (`harness = false`, so it has its own `main`).

use std::process::Command;

use keel_app::{
    Config, Context, Diagnostic, Draw, Frame, Game, Inspector, Setup, Simulation, Tick,
};

/// Panics in tick `KEEL_TEST_PANIC_AT`, if set.
struct Faulty {
    ticks: u64,
    panic_at: u64,
}

impl Simulation for Faulty {
    const ACTIONS: &'static [&'static str] = &["jump"];
    const SETTINGS: &'static [&'static str] = &["KEEL_TEST_PANIC_AT"];

    fn new(setup: &mut Setup<'_>) -> Self {
        Faulty {
            ticks: 0,
            panic_at: setup.setting("KEEL_TEST_PANIC_AT", u64::MAX),
        }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        if tick.index == self.panic_at {
            panic!("boom at {}", tick.index);
        }
        self.ticks += 1;
    }

    fn inspect(&self, s: &mut Inspector<'_>) {
        s.field("ticks", self.ticks);
    }
}

struct View;

impl Game for View {
    type Sim = Faulty;
    fn new(_: &mut Context<'_>, _: &Faulty) -> Result<Self, Diagnostic> {
        Ok(View)
    }
    fn draw(&mut self, _: &mut Draw<'_>, _: &Frame<'_, Faulty>) {}
}

const CHILD: &str = "KEEL_EXIT_STATUS_CHILD";

struct Run {
    status: i32,
    stdout: String,
    stderr: String,
}

fn run(args: &[&str], env: &[(&str, &str)]) -> Run {
    let out = Command::new(std::env::current_exe().unwrap())
        .args(args)
        .env(CHILD, "1")
        .envs(env.iter().copied())
        .output()
        .unwrap();
    let run = Run {
        status: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    };
    assert_eq!(
        run.stdout.lines().count(),
        1,
        "one JSON line on stdout: {}",
        run.stdout
    );
    assert!(run.stdout.starts_with("{\"schema\":1,"), "{}", run.stdout);
    run
}

fn main() {
    if std::env::var_os(CHILD).is_some() {
        keel_app::launch::<View>(Config::new("exit status"));
        return;
    }
    let dir = std::env::temp_dir().join(format!("keel-exit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path.to_str().unwrap().to_string()
    };

    // Success: no stderr, exit 0.
    let ok = run(&["--ticks", "3"], &[]);
    assert_eq!((ok.status, ok.stderr.as_str()), (0, ""));
    assert!(ok.stdout.contains("\"error_code\":null,\"error\":null}"));

    // Bad option: 2, a short line with a suggestion instead of the usage.
    let usage = run(&["--tick", "3"], &[]);
    assert_eq!(usage.status, 2);
    assert_eq!(
        usage.stderr,
        "error[E101]: unknown option \"--tick\"; did you mean \"--ticks\"? (--help lists the \
         options)\n"
    );
    assert!(usage.stdout.contains("\"error_code\":\"E101\""));

    // Bad input file: 3, with file and line.
    let replay = file(
        "bad.replay",
        "keel-replay 1\nseed 0\ntick_hz 60\nticks 5\n1 +jmup\n",
    );
    let bad = run(&["--replay", &replay], &[]);
    assert_eq!(bad.status, 3);
    assert_eq!(
        bad.stderr,
        format!(
            "error[E204]: {replay}:5: unknown action \"jmup\"; did you mean \"jump\"? \
             (declared: jump)\n"
        )
    );

    // A failed expectation: 1.
    let scenario = file("s.scenario", "keel-scenario 1\nexpect 5 ticks = 6\n");
    let failed = run(&["--scenario", &scenario], &[]);
    assert_eq!(failed.status, 1);
    assert_eq!(
        failed.stderr,
        format!("error[E402]: {scenario}:2: expected ticks = 6 at tick 5, got 5\n")
    );

    // A panic: 1, with the tick, and the recording reproduces it.
    let recorded = dir.join("panic.replay");
    let panic_env = [("KEEL_TEST_PANIC_AT", "4")];
    let panicked = run(
        &["--ticks", "10", "--record", recorded.to_str().unwrap()],
        &panic_env,
    );
    assert_eq!(panicked.status, 1);
    assert!(
        panicked
            .stderr
            .starts_with("error[E403]: simulation panicked in tick 4: boom at 4 ("),
        "{}",
        panicked.stderr
    );
    assert_eq!(panicked.stderr.lines().count(), 1, "{}", panicked.stderr);
    assert!(
        panicked.stdout.contains("\"ticks\":4,"),
        "{}",
        panicked.stdout
    );
    let text = std::fs::read_to_string(&recorded).unwrap();
    assert!(
        text.contains("setting KEEL_TEST_PANIC_AT 4\nticks 5\n"),
        "{text}"
    );
    let again = run(&["--replay", recorded.to_str().unwrap()], &[]);
    assert_eq!(again.status, 1);
    assert!(
        again
            .stderr
            .starts_with("error[E403]: simulation panicked in tick 4"),
        "{}",
        again.stderr
    );

    // --verbose describes the run on stderr; stdout is unchanged.
    let verbose = run(&["--ticks", "2", "-v"], &[]);
    assert_eq!(verbose.status, 0);
    let lines: Vec<&str> = verbose.stderr.lines().collect();
    assert_eq!(
        lines[0],
        "keel: ticks: seed 0, 60 Hz, content none, settings none, 2 ticks"
    );
    assert!(lines.iter().all(|l| l.starts_with("keel: ")), "{lines:?}");

    std::fs::remove_dir_all(&dir).ok();
    println!("exit status test passed");
}
