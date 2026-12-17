//! `keel`: command-line tools for Keel games.
//!
//! ```sh
//! keel web build --example sprites            # WASM + JS + index.html, sizes as JSON
//! keel web serve target/keel-web/sprites      # dev server
//! keel web run --example sprites --frames 120 --screenshot target/keel/web.png
//! keel verify                                 # the checks in keel.verify
//! ```
//!
//! Every command prints one JSON line on stdout; progress and browser logs go
//! to stderr. A failure prints `error[CODE]: message` on stderr and exits
//! with the code's status (see `keel_core::Code::exit_status`).

mod args;
mod build;
mod run;
mod serve;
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
Usage: keel web <build|serve|run> [options]
       keel verify [NAME...] [options]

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
        ["verify", "-h" | "--help", ..] => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        ["verify", rest @ ..] => args::VerifyArgs::parse(rest).and_then(|a| verify::command(&a)),
        [] | ["-h" | "--help" | "help", ..] | ["web"] | ["web", "-h" | "--help"] => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        rest => {
            let hint = match rest {
                ["web", command, ..] => {
                    keel_core::diag::suggest(command, ["build", "serve", "run"])
                        .map_or_else(String::new, |s| format!("; did you mean \"web {s}\"?"))
                }
                [command, ..] => keel_core::diag::suggest(command, ["web", "verify"])
                    .map_or_else(String::new, |s| format!("; did you mean \"{s}\"?")),
                _ => String::new(),
            };
            Err(Diagnostic::new(
                Code::UNKNOWN_OPTION,
                format!(
                    "unknown command: keel {}{hint} (expected keel web build|serve|run or keel verify)",
                    args.join(" ")
                ),
            ))
        }
    };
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
