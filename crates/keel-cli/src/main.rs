//! `keel`: command-line tools for Keel games.
//!
//! ```sh
//! keel web build --example sprites            # WASM + JS + index.html, sizes as JSON
//! keel web serve target/keel-web/sprites      # dev server
//! keel web run --example sprites --frames 120 --screenshot target/keel/web.png
//! keel new my-game                             # a project that passes keel verify
//! keel verify                                 # the checks in keel.verify
//! keel bench run bench/tasks/mover-dt          # an agent on a task, traced
//! keel bench check bench/tasks/mover-dt        # does acceptance tell right from wrong?
//! keel image compare a.png b.png --region 420,210,120,120
//! ```
//!
//! Every command prints one JSON line on stdout; progress and browser logs go
//! to stderr. A failure prints `error[CODE]: message` on stderr and exits
//! with the code's status (see `keel_core::Code::exit_status`).

mod args;
mod bench;
#[cfg(target_os = "linux")]
mod bench_scope;
mod build;
mod context;
mod diagnose;
mod docs;
mod image;
mod inspect;
mod new;
mod run;
mod serve;
mod trace;
mod verify;

use std::process::ExitCode;

use keel_core::{Code, Diagnostic};

/// What a command prints on stdout, and why it failed, if it did.
pub struct Output {
    pub json: serde_json::Value,
    pub error: Option<Diagnostic>,
}

/// Gives an error its code: `fs::write(..).code(Code::WRITE_FAILED)?`.
pub trait Coded<T> {
    fn code(self, code: Code) -> Result<T, Diagnostic>;
}

impl<T, E: std::fmt::Display> Coded<T> for Result<T, E> {
    fn code(self, code: Code) -> Result<T, Diagnostic> {
        self.map_err(|err| Diagnostic::new(code, err.to_string()))
    }
}
const USAGE: &str = "\
Usage: keel new PATH [options]
       keel context [TERM]
       keel inspect REPORT [--fields LIST] [--since REPORT]
       keel diagnose CODE|REPORT|-
       keel docs [TOPIC [--example]]
       keel web <build|serve|run> [options]
       keel verify [NAME...] [options]
       keel bench <run|check|trace> [options]
       keel image compare ACTUAL.png EXPECTED.png [options]

keel new PATH     Create a game project in PATH (new or empty) with
                  AGENTS.md, one scene, one scenario and keel.verify
  --name NAME           package name (default: the directory's name)
  --keel PATH           Keel checkout to depend on (default: the one this
                        keel was built from); its Cargo.lock and
                        rust-toolchain.toml are copied
  --no-git              do not run git init (skipped anyway inside a
                        git repository; \"git\" in the output says which)

keel context      Map game files, dependencies and checks from the game root
  TERM                  show matching lines instead of file sizes (ASCII case insensitive)

keel inspect      Summarize a game JSON report captured with --fields '*' (- for stdin)
  --fields LIST         comma-separated fields or groups, * for all
  --since REPORT        show only changes from an earlier game report

keel diagnose     Explain a code or failed JSON report (- for stdin) and suggest a next step
keel docs         List game API topics embedded in this build of Keel
  TOPIC                 show a short reference by topic or symbol (camera, Draw::ring)
  --example             include the topic's tested example

keel verify       Run the project's required checks, listed in keel.verify
  NAME...               run only these checks
  --file PATH           use this file instead of the nearest keel.verify
  --list                print the checks without running them
  --fail-fast           stop at the first failed check
  --timeout SECS        limit for each check (default: the file's, or 600)
  -v, --verbose         say what runs and how long it took (keel: lines)
  A keel.verify file starts with \"keel-verify 1\", then has one check per
  line: NAME: [KEY=VALUE ...] PROGRAM ARGS..., run in order from the file's
  directory without a shell ('quotes' group words). Output goes to
  target/keel/verify/NAME.log; a failure reports its log lines that matter.

keel bench run TASK   Give an agent (pi) a task in a fresh copy of the
                      project (or a game from keel new), check its result,
                      write trace.json
  --model PATTERN       the agent's model (default: cliproxy-openai/gpt-6-luna)
  --thinking LEVEL      the agent's thinking level (default: xhigh)
  --env KEY=VALUE       environment for the agent and the checks (repeatable)
  --timeout SECS        limit for the agent (default 1800)
  --max-tokens N        stop the agent once its session passes N total
                        tokens (checked between requests; E511)
  --work DIR            the copy (default: $TMPDIR/keel-bench/TASK; its
                        target/ is kept between runs; DIR-keel and DIR-bin
                        beside it hold the engine and this keel)
  --out DIR             run directory (default target/keel/bench/TASK/TIME)
  --agent PROGRAM       the pi executable (default pi)
  -v, --verbose         say what runs (keel: lines)
  Both run and check use one Cargo job. On systemd Linux they share a
  3 GiB soft / 5 GiB hard memory limit and 256 MiB swap per invocation.
  A task directory holds prompt.md, accept.verify (hidden acceptance checks,
  run from the copy's root afterwards), optionally project (\"keel new NAME\"
  to start from a generated game, \"starter NAME\" for bench/starters/NAME),
  setup.patch (applied before the agent starts) and accept/ (files the
  checks need). The agent runs without a display, extensions, skills or
  MCP, with this keel first on PATH (not for a starter); see
  bench/README.md.

keel bench check TASK  Run the acceptance checks without an agent on the
                      starting state, reference.patch and each wrong-*.patch;
                      fail unless only the reference passes
  --env, --work, -v     as for bench run
  --out DIR             logs, one directory per case (default
                        target/keel/bench/TASK/check/CASE)

keel bench trace SESSION.jsonl   What a pi session cost: tokens, time, tools
  --out PATH            write the whole trace (every call) here

keel image compare ACTUAL.png EXPECTED.png   Compare two PNGs of the same
                      size pixel by pixel (RGBA8, any PNG colour type);
                      fails with E407 when a pixel differs by more than the
                      tolerance. The report gives the count, max_diff, the
                      first difference (row by row) and its bounds
  --region X,Y,W,H      compare only this rectangle (pixels from the top
                        left; default: the whole image)
  --tolerance N         allowed difference per channel, alpha included
                        (default 1: GPUs round differently)
  --review PATH         save actual region, or full frame if pixels outside
                        also differ; outside changes do not fail the check
  --diff PATH           write an image: magenta where pixels differ, pale
                        grey of EXPECTED where they match, dark outside
                        the region (written on success too)

keel web build    Build a game for the browser into target/keel-web/<name>/
  --example NAME        build this example (or --bin NAME)
  --bin NAME            build this binary
  -p, --package NAME    cargo package (default: the workspace's choice)
  --features LIST       cargo features
  --no-default-features e.g. drop keel-app's `webgl` fallback (WebGPU only)
  --profile NAME        cargo profile (default wasm-release)
  --out DIR             output directory
  --title TEXT          page title (default: the game's name)

keel web serve [DIR]  Serve a build on http://127.0.0.1:PORT/
  --port N              port (default 8000)

keel web run      Build, open in headless Chrome, print the game's report
  (all build options)
  --skip-build          reuse the last build in the output directory
  --frames N            presented frames before the game exits (default 60)
  --screenshot PATH     save the last frame as PNG
  --size WxH            canvas size in CSS pixels (default 960x540)
  --backend NAME        webgpu or webgl2 (default: WebGPU, WebGL2 fallback)
  --setting KEY=VALUE   game setting, e.g. KEEL_SPRITES=100000 (repeatable)
  --fields LIST         report these state fields at the end (e.g. box,speed)
  --headful             show the browser window
  --timeout SECS        give up after this long (default 60)
  -v, --verbose         pass the game's keel: notes through to stderr

Every command prints one JSON line on stdout (with \"schema\":1). A failure
adds \"error_code\" and \"error\", prints error[CODE]: message on stderr and
exits with 1 when a check failed (E4xx), 2 for bad arguments (E1xx), 3 for a
bad game or input (E2xx, E3xx), 4 when the environment failed (E5xx). Codes
are listed in docs/diagnostics.md.

Environment: KEEL_CHROME overrides the Chrome/Chromium binary.
Needs: rustup target wasm32-unknown-unknown, wasm-bindgen-cli matching the
wasm-bindgen version in Cargo.lock, and optionally wasm-opt (binaryen).";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(target_os = "linux")]
    if args.first().is_some_and(|s| s == "bench")
        && matches!(args.get(1).map(String::as_str), Some("run" | "check"))
        && !matches!(
            args.get(2).map(String::as_str),
            None | Some("--help" | "-h")
        )
    {
        match bench_scope::enter(&args) {
            Ok(Some(status)) => return status,
            Ok(None) => (),
            Err(err) => return report(Err(err)),
        }
    }
    let result = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["web", "build", rest @ ..] => {
            args::BuildArgs::parse(rest).and_then(|a| build::command(&a))
        }
        ["web", "serve", rest @ ..] => {
            args::ServeArgs::parse(rest).and_then(|a| serve::command(&a))
        }
        ["web", "run", rest @ ..] => args::RunArgs::parse(rest).and_then(|a| run::command(&a)),
        [
            "new" | "diagnose" | "docs" | "context" | "inspect",
            "-h" | "--help",
            ..,
        ] => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        ["inspect", rest @ ..] => inspect::command(rest),
        ["context", rest @ ..] => context::command(rest),
        ["diagnose", rest @ ..] => diagnose::command(rest),
        ["docs", rest @ ..] => docs::command(rest),
        ["new", rest @ ..] => args::NewArgs::parse(rest).and_then(|a| new::command(&a)),
        ["verify", "-h" | "--help", ..] => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        ["verify", rest @ ..] => args::VerifyArgs::parse(rest).and_then(|a| verify::command(&a)),
        ["bench", "run" | "check" | "trace", "-h" | "--help", ..] => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        ["bench", "run", rest @ ..] => args::BenchRunArgs::parse(rest).and_then(|a| bench::run(&a)),
        ["bench", "check", rest @ ..] => {
            args::BenchCheckArgs::parse(rest).and_then(|a| bench::check(&a))
        }
        ["bench", "trace", rest @ ..] => {
            args::BenchTraceArgs::parse(rest).and_then(|a| bench::trace(&a))
        }
        ["image", "compare", "-h" | "--help", ..] => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        ["image", "compare", rest @ ..] => {
            args::ImageCompareArgs::parse(rest).and_then(|a| image::command(&a))
        }
        []
        | ["-h" | "--help" | "help", ..]
        | ["web" | "bench" | "image"]
        | ["web" | "bench" | "image", "-h" | "--help", ..] => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        rest => {
            let hint = match rest {
                ["web", command, ..] => {
                    keel_core::diag::suggest(command, ["build", "serve", "run"])
                        .map_or_else(String::new, |s| format!("; did you mean \"web {s}\"?"))
                }
                ["bench", command, ..] => {
                    keel_core::diag::suggest(command, ["run", "check", "trace"])
                        .map_or_else(String::new, |s| format!("; did you mean \"bench {s}\"?"))
                }
                ["image", command, ..] => keel_core::diag::suggest(command, ["compare"])
                    .map_or_else(String::new, |s| format!("; did you mean \"image {s}\"?")),
                [command, ..] => keel_core::diag::suggest(
                    command,
                    [
                        "new", "context", "inspect", "diagnose", "docs", "web", "verify", "bench",
                        "image",
                    ],
                )
                .map_or_else(String::new, |s| format!("; did you mean \"{s}\"?")),
                _ => String::new(),
            };
            Err(Diagnostic::new(
                Code::UNKNOWN_OPTION,
                format!(
                    "unknown command: keel {}{hint} (expected keel new, keel context, keel inspect, keel diagnose, keel docs, keel web build|serve|run, \
                     keel verify, keel bench run|check|trace or keel image compare)",
                    args.join(" ")
                ),
            ))
        }
    };
    report(result)
}

fn report(result: Result<Output, Diagnostic>) -> ExitCode {
    let (mut json, error) = match result {
        Ok(output) => (output.json, output.error),
        Err(err) => (serde_json::json!({}), Some(err)),
    };
    // serde_json sorts the keys.
    let mut out = serde_json::Map::new();
    out.insert("schema".into(), 1.into());
    if let serde_json::Value::Object(fields) = &mut json {
        out.append(fields);
    }
    out.insert(
        "error_code".into(),
        error.as_ref().map(|e| e.code.to_string()).into(),
    );
    out.insert(
        "error".into(),
        error.as_ref().map(|e| e.message.clone()).into(),
    );
    println!("{}", serde_json::Value::Object(out));
    match error {
        None => ExitCode::SUCCESS,
        Some(err) => {
            let help = if err.code.exit_status() == 2 {
                " (keel --help lists the options)"
            } else {
                ""
            };
            eprintln!("{}{help}", err.line());
            ExitCode::from(err.code.exit_status())
        }
    }
}
