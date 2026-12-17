//! `keel web build`: cargo → wasm-bindgen → wasm-opt → index.html.

use std::io::{BufRead, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use serde_json::{Value, json};

use keel_core::{Code, Diagnostic};

use crate::args::BuildArgs;
use crate::{Coded, Output};

const TARGET: &str = "wasm32-unknown-unknown";
const SHELL: &str = include_str!("shell.html");

pub fn command(args: &BuildArgs) -> Result<Output, Diagnostic> {
    let build = build(args)?;
    Ok(Output {
        json: build.json(),
        error: None,
    })
}

/// A finished web build.
pub struct WebBuild {
    pub dir: PathBuf,
    sizes: Vec<FileSize>,
    wasm_opt: bool,
    build_ms: f64,
}

struct FileSize {
    name: &'static str,
    bytes: u64,
    gzip: u64,
    brotli: u64,
}

impl WebBuild {
    pub fn json(&self) -> Value {
        let mut files = serde_json::Map::new();
        let (mut gzip, mut brotli) = (0, 0);
        for f in &self.sizes {
            files.insert(
                f.name.into(),
                json!({ "bytes": f.bytes, "gzip": f.gzip, "brotli": f.brotli }),
            );
            gzip += f.gzip;
            brotli += f.brotli;
        }
        json!({
            "out": self.dir,
            "files": files,
            "download_gzip": gzip,
            "download_brotli": brotli,
            "wasm_opt": self.wasm_opt,
            "build_ms": round(self.build_ms),
        })
    }
}

pub fn out_dir(args: &BuildArgs) -> PathBuf {
    args.out
        .clone()
        .unwrap_or_else(|| Path::new("target/keel-web").join(args.name()))
}

pub fn build(args: &BuildArgs) -> Result<WebBuild, Diagnostic> {
    let started = Instant::now();
    check_wasm_bindgen()?;
    let wasm = cargo_build(args)?;

    let dir = out_dir(args);
    std::fs::create_dir_all(&dir)
        .map_err(|err| format!("creating {}: {err}", dir.display()))
        .code(Code::WRITE_FAILED)?;
    run_tool(
        Command::new("wasm-bindgen")
            .args([
                "--target",
                "web",
                "--no-typescript",
                "--out-name",
                "game",
                "--out-dir",
            ])
            .arg(&dir)
            .arg(&wasm),
        "wasm-bindgen",
    )?;

    let wasm_out = dir.join("game_bg.wasm");
    let wasm_opt = match which("wasm-opt") {
        Some(_) => {
            // Features come from the module's target_features section.
            let optimized = dir.join("game_bg.opt.wasm");
            run_tool(
                Command::new("wasm-opt")
                    .args([
                        "-Oz",
                        "--strip-debug",
                        "--strip-producers",
                        "--strip-target-features",
                    ])
                    .arg(&wasm_out)
                    .arg("-o")
                    .arg(&optimized),
                "wasm-opt",
            )?;
            std::fs::rename(&optimized, &wasm_out).code(Code::WRITE_FAILED)?;
            true
        }
        None => {
            eprintln!(
                "warning: wasm-opt not found, the build is about 40% larger. \
                 Install binaryen (https://github.com/WebAssembly/binaryen/releases)."
            );
            false
        }
    };

    let title = args
        .title
        .clone()
        .unwrap_or_else(|| args.name().to_string());
    let html = SHELL.replace("{{TITLE}}", &html_escape(&title));
    std::fs::write(dir.join("index.html"), html).code(Code::WRITE_FAILED)?;

    let sizes = ["game_bg.wasm", "game.js", "index.html"]
        .into_iter()
        .map(|name| file_size(&dir, name))
        .collect::<Result<_, _>>()?;
    Ok(WebBuild {
        dir,
        sizes,
        wasm_opt,
        build_ms: started.elapsed().as_secs_f64() * 1000.0,
    })
}

/// Runs cargo for the wasm target and returns the built `.wasm`.
fn cargo_build(args: &BuildArgs) -> Result<PathBuf, Diagnostic> {
    let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    cmd.args(["build", "--target", TARGET, "--profile", &args.profile])
        .args(["--message-format", "json-render-diagnostics"]);
    if let Some(example) = &args.example {
        cmd.args(["--example", example]);
    }
    if let Some(bin) = &args.bin {
        cmd.args(["--bin", bin]);
    }
    // Feature flags need a package in a virtual workspace, so find the one
    // that owns the target when none is given.
    let package = match &args.package {
        Some(package) => Some(package.clone()),
        None => owning_package(args)?,
    };
    if let Some(package) = &package {
        cmd.args(["-p", package]);
    }
    if let Some(features) = &args.features {
        cmd.args(["--features", features]);
    }
    if args.no_default_features {
        cmd.arg("--no-default-features");
    }
    eprintln!("building {} for the web ({})", args.name(), args.profile);
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|err| format!("could not run cargo: {err}"))
        .code(Code::MISSING_TOOL)?;

    let mut wasm = None;
    for line in BufReader::new(child.stdout.take().expect("piped")).lines() {
        let line = line.code(Code::BUILD_FAILED)?;
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if msg["reason"] != "compiler-artifact" {
            continue;
        }
        let kind_matches = msg["target"]["kind"]
            .as_array()
            .is_some_and(|kinds| kinds.iter().any(|k| k == "example" || k == "bin"));
        if kind_matches && msg["target"]["name"] == args.name() {
            wasm = msg["filenames"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .find(|f| f.ends_with(".wasm"))
                .map(PathBuf::from);
        }
    }
    let status = child.wait().code(Code::BUILD_FAILED)?;
    if !status.success() {
        if installed_targets().is_some_and(|t| !t.contains(TARGET)) {
            return Err(Diagnostic::new(
                Code::MISSING_TOOL,
                format!("cargo build failed: the target is missing: rustup target add {TARGET}"),
            ));
        }
        return Err(Diagnostic::new(
            Code::BUILD_FAILED,
            "cargo build failed (compiler errors above, on stderr)",
        ));
    }
    wasm.ok_or_else(|| format!("cargo built no .wasm for {:?}", args.name()))
        .code(Code::BUILD_FAILED)
}

/// The workspace package with an example or binary called `args.name()`.
fn owning_package(args: &BuildArgs) -> Result<Option<String>, Diagnostic> {
    let kind = if args.example.is_some() {
        "example"
    } else {
        "bin"
    };
    let out = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .output()
        .map_err(|err| format!("could not run cargo metadata: {err}"))
        .code(Code::MISSING_TOOL)?;
    let Ok(meta) = serde_json::from_slice::<Value>(&out.stdout) else {
        return Ok(None);
    };
    // (package, target name) for every target of the kind.
    let targets: Vec<(&str, &str)> = meta["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|pkg| {
            let package = pkg["name"].as_str().unwrap_or("");
            pkg["targets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|t| {
                    t["kind"]
                        .as_array()
                        .is_some_and(|kinds| kinds.iter().any(|k| k == kind))
                })
                .filter_map(move |t| Some((package, t["name"].as_str()?)))
        })
        .collect();
    let owners: Vec<&str> = targets
        .iter()
        .filter(|(_, name)| *name == args.name())
        .map(|(package, _)| *package)
        .collect();
    match owners.as_slice() {
        [] => {
            let hint = keel_core::diag::suggest(args.name(), targets.iter().map(|(_, n)| *n))
                .map_or_else(String::new, |s| format!("; did you mean {s:?}?"));
            Err(Diagnostic::new(
                Code::BAD_OPTION_VALUE,
                format!("no {kind} called {:?} in this workspace{hint}", args.name()),
            ))
        }
        [one] => Ok(Some((*one).to_string())),
        many => Err(Diagnostic::new(
            Code::OPTION_CONFLICT,
            format!(
                "several packages have a {kind} called {:?} ({}); pick one with -p",
                args.name(),
                many.join(", ")
            ),
        )),
    }
}

fn installed_targets() -> Option<String> {
    let out = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// wasm-bindgen's CLI must match the library version exactly.
fn check_wasm_bindgen() -> Result<(), Diagnostic> {
    let wanted = locked_version("wasm-bindgen");
    let install = |v: &str| format!("cargo install wasm-bindgen-cli --version {v} --locked");
    let Ok(out) = Command::new("wasm-bindgen").arg("--version").output() else {
        return Err(Diagnostic::new(
            Code::MISSING_TOOL,
            format!(
                "wasm-bindgen is not installed: {}",
                install(wanted.as_deref().unwrap_or("<version in Cargo.lock>"))
            ),
        ));
    };
    let have = String::from_utf8_lossy(&out.stdout);
    let have = have.split_whitespace().nth(1).unwrap_or("").to_string();
    match wanted {
        Some(wanted) if wanted != have => Err(Diagnostic::new(
            Code::MISSING_TOOL,
            format!(
                "wasm-bindgen CLI is {have} but Cargo.lock uses {wanted}: {}",
                install(&wanted)
            ),
        )),
        _ => Ok(()),
    }
}

/// The version of `package` in the nearest Cargo.lock.
fn locked_version(package: &str) -> Option<String> {
    let cwd = std::env::current_dir().ok()?;
    let lock = cwd
        .ancestors()
        .map(|dir| dir.join("Cargo.lock"))
        .find(|path| path.exists())?;
    let text = std::fs::read_to_string(lock).ok()?;
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        if line == format!("name = \"{package}\"") {
            let version = lines.next()?.strip_prefix("version = \"")?;
            return Some(version.trim_end_matches('"').to_string());
        }
    }
    None
}

fn run_tool(cmd: &mut Command, name: &str) -> Result<(), Diagnostic> {
    let status = cmd
        .status()
        .map_err(|err| format!("could not run {name}: {err}"))
        .code(Code::MISSING_TOOL)?;
    if status.success() {
        Ok(())
    } else {
        Err(Diagnostic::new(
            Code::BUILD_FAILED,
            format!("{name} failed ({status})"),
        ))
    }
}

pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

fn file_size(dir: &Path, name: &'static str) -> Result<FileSize, Diagnostic> {
    let data = std::fs::read(dir.join(name))
        .map_err(|err| format!("reading {name}: {err}"))
        .code(Code::READ_FAILED)?;
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    gz.write_all(&data).code(Code::READ_FAILED)?;
    let gzip = gz.finish().code(Code::READ_FAILED)?.len() as u64;
    let mut br = Vec::new();
    let params = brotli::enc::BrotliEncoderParams {
        quality: 11,
        ..Default::default()
    };
    brotli::BrotliCompress(&mut data.as_slice(), &mut br, &params).code(Code::READ_FAILED)?;
    Ok(FileSize {
        name,
        bytes: data.len() as u64,
        gzip,
        brotli: br.len() as u64,
    })
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn round(ms: f64) -> f64 {
    (ms * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_has_a_title_slot_and_loads_the_game() {
        assert!(SHELL.contains("<title>{{TITLE}}</title>"));
        assert!(SHELL.contains("./game.js"));
        assert_eq!(html_escape("a<b>&\""), "a&lt;b&gt;&amp;&quot;");
    }

    #[test]
    fn reads_locked_versions() {
        // This workspace's lock file pins wasm-bindgen for keel-app.
        let v = locked_version("wasm-bindgen").expect("in Cargo.lock");
        assert!(v.starts_with("0.2."), "{v}");
    }
}
