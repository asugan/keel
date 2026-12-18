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

#[cfg(debug_assertions)]
fn control(dir: &std::path::Path) {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;

    let start = |extra: &[&str]| {
        Command::new(std::env::current_exe().unwrap())
            .env(CHILD, "1")
            .args([
                "--control",
                "--ticks",
                "65",
                "--fields",
                "ticks",
                "--timeout",
                "5",
            ])
            .args(extra)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let path = dir.join("control.replay");
    let path = path.to_str().unwrap();
    let mut child = start(&["--record", path]);
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    for (tick, command) in [
        (0, "step 60 +jump +pointer@2,3"),
        (60, "step 5 -jump -pointer"),
    ] {
        let prompt = lines.next().unwrap().unwrap();
        assert!(prompt.contains("\"awaiting_input\":true"));
        assert!(prompt.contains(&format!("\"state\":{{\"ticks\":{tick}}}")));
        writeln!(child.stdin.as_mut().unwrap(), "{command}").unwrap();
    }
    let last = lines.next().unwrap().unwrap();
    assert!(!last.contains("awaiting_input"));
    assert!(last.contains("\"ticks\":65,\"inputs\":4"), "{last}");
    assert!(lines.next().is_none());
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success() && out.stderr.is_empty());
    let replay = run(&["--replay", path], &[]);
    assert_eq!(replay.status, 0);
    let hash = last
        .split("\"checkpoint\":")
        .nth(1)
        .unwrap()
        .split(',')
        .next()
        .unwrap();
    assert!(replay.stdout.contains(&format!("\"checkpoint\":{hash}")));

    for cmd in ["step 66", "step 0", "eval", &"x".repeat(1025)] {
        let mut child = start(&[]);
        writeln!(child.stdin.as_mut().unwrap(), "{cmd}").unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&out.stderr).contains("stdin:1"));
    }
    // Keep the pipe open: timeout must not depend on input arriving.
    let mut child = start(&["--timeout", "0.1"]);
    let _pipe = child.stdin.take().unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&out.stdout).contains("E505"));
    for args in [
        vec!["--control"],
        vec!["--control", "--ticks", "100001"],
        vec!["--control", "--ticks", "1", "--timeout", "301"],
        vec!["--control", "--ticks", "1", "--replay", path],
    ] {
        assert_eq!(run(&args, &[]).status, 2);
    }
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

    #[cfg(debug_assertions)]
    control(&dir);
    #[cfg(not(debug_assertions))]
    assert!(
        run(&["--control", "--ticks", "1"], &[])
            .stderr
            .contains("E101")
    );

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
