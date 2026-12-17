//! `keel`: command-line tools for Keel games.
//!
//! ```sh
//! keel web build --example sprites            # WASM + JS + index.html, sizes as JSON
//! keel web serve target/keel-web/sprites      # dev server
//! keel web run --example sprites --frames 120 --screenshot target/keel/web.png
//! ```
//!
//! Every command prints one JSON line on stdout; progress and browser logs go
//! to stderr. Exit codes: 0 success, 1 failure, 2 bad arguments.

mod args;
mod build;
mod run;
mod serve;

use std::process::ExitCode;

/// What a command prints on stdout, and whether it succeeded.
pub struct Output {
    pub json: serde_json::Value,
    pub ok: bool,
}

const USAGE: &str = "\
Usage: keel web <build|serve|run> [options]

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
        ["web", "build", rest @ ..] => args::BuildArgs::parse(rest).map(|a| build::command(&a)),
        ["web", "serve", rest @ ..] => args::ServeArgs::parse(rest).map(|a| serve::command(&a)),
        ["web", "run", rest @ ..] => args::RunArgs::parse(rest).map(|a| run::command(&a)),
        [] | ["-h" | "--help" | "help", ..] | ["web"] | ["web", "-h" | "--help"] => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        _ => Err(format!("unknown command: keel {}", args.join(" "))),
    };
    match result {
        Ok(Ok(output)) => {
            println!("{}", output.json);
            if output.ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Ok(Err(err)) => {
            eprintln!("error: {err}");
            println!("{}", serde_json::json!({ "error": err }));
            ExitCode::FAILURE
        }
        Err(err) => {
            eprintln!("error: {err}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
