//! `keel web run`: build, serve, open headless Chrome, collect the report.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use keel_core::{Code, Diagnostic};
use serde_json::{Value, json};

use crate::args::RunArgs;
use crate::build::{self, round};
use crate::serve::{self, PageEvent};
use crate::{Coded, Output};

/// Extra time after the game's own timeout for its report to arrive.
const GRACE: Duration = Duration::from_secs(10);

pub fn command(args: &RunArgs) -> Result<Output, Diagnostic> {
    let build = if args.skip_build {
        None
    } else {
        Some(build::build(&args.build)?)
    };
    let dir = build::out_dir(&args.build);
    if !dir.join("index.html").is_file() {
        return Err(Diagnostic::new(
            Code::OPTION_CONFLICT,
            format!("{} has no build; drop --skip-build", dir.display()),
        ));
    }

    let (tx, rx) = std::sync::mpsc::channel();
    let addr = serve::start(&dir, 0, tx)?;
    let url = format!("http://{addr}/{}", args.query());
    let profile = std::env::temp_dir().join(format!("keel-chrome-{}", std::process::id()));
    let chrome = find_chrome()?;
    eprintln!("opening {url}");
    let started = Instant::now();
    let mut browser = Browser(
        chrome_command(&chrome, args, &profile, &url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("could not start {}: {err}", chrome.display()))
            .code(Code::MISSING_TOOL)?,
        profile,
    );

    let deadline = started + args.timeout + GRACE;
    let mut screenshot = None;
    let mut errors = Vec::new();
    let page = loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(PageEvent::Log(line)) => {
                eprintln!("page {line}");
                if line.starts_with("error:") {
                    errors.push(line);
                }
            }
            Ok(PageEvent::Screenshot(png)) => screenshot = Some(png),
            Ok(PageEvent::Report(body)) => {
                break serde_json::from_str::<Value>(&body)
                    .map_err(|err| format!("bad report from the page: {err}"))
                    .code(Code::BROWSER_FAILED)?;
            }
            Err(RecvTimeoutError::Timeout) => {
                if let Ok(Some(status)) = browser.0.try_wait() {
                    return Err(Diagnostic::new(
                        Code::BROWSER_FAILED,
                        format!("the browser exited early ({status})"),
                    ));
                }
                return Err(Diagnostic::new(
                    Code::TIMED_OUT,
                    format!(
                        "no report from the page after {:.0} s{}",
                        started.elapsed().as_secs_f64(),
                        errors
                            .last()
                            .map(|e| format!("; last page error: {e}"))
                            .unwrap_or_default()
                    ),
                ));
            }
            Err(RecvTimeoutError::Disconnected) => unreachable!("the server keeps a sender"),
        }
    };
    let wall_ms = started.elapsed().as_secs_f64() * 1000.0;
    browser.stop();

    let report = page["report"].clone();
    // The game's own failure, with its code (older pages send none).
    let mut error = report["error"].as_str().map(|message| {
        let code = report["error_code"]
            .as_str()
            .and_then(Code::parse)
            .unwrap_or(Code::BROWSER_FAILED);
        Diagnostic::new(code, message)
    });
    let saved = match (&args.screenshot, screenshot) {
        (Some(path), Some(png)) => match save(path, &png) {
            Ok(()) => Some(path.clone()),
            Err(err) => {
                error.get_or_insert(Diagnostic::new(Code::WRITE_FAILED, err));
                None
            }
        },
        (Some(_), None) => {
            error.get_or_insert(Diagnostic::new(
                Code::BROWSER_FAILED,
                "the page sent no screenshot",
            ));
            None
        }
        (None, _) => None,
    };

    let mut out = json!({
        "url": url,
        "browser": chrome,
        "report": report,
        "page": page["page"],
        "browser_wall_ms": round(wall_ms),
        "screenshot": saved,
        "page_errors": errors,
    });
    if let Some(build) = build {
        out["build"] = build.json();
    }
    Ok(Output { json: out, error })
}

fn save(path: &Path, png: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    std::fs::write(path, png).map_err(|err| format!("could not save {}: {err}", path.display()))
}

fn find_chrome() -> Result<PathBuf, Diagnostic> {
    if let Some(path) = std::env::var_os("KEEL_CHROME") {
        return Ok(path.into());
    }
    let names = [
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
        "chrome",
    ];
    if let Some(found) = names.iter().find_map(|name| build::which(name)) {
        return Ok(found);
    }
    let mac = PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome");
    if mac.is_file() {
        return Ok(mac);
    }
    Err(Diagnostic::new(
        Code::MISSING_TOOL,
        "Chrome or Chromium not found; set KEEL_CHROME to its path",
    ))
}

fn chrome_command(chrome: &Path, args: &RunArgs, profile: &Path, url: &str) -> Command {
    let mut cmd = Command::new(chrome);
    let (w, h) = args.size.unwrap_or((960, 540));
    cmd.arg(format!("--user-data-dir={}", profile.display()))
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-extensions",
            "--disable-background-timer-throttling",
            "--disable-renderer-backgrounding",
            "--disable-backgrounding-occluded-windows",
            // WebGPU is still behind a flag on Linux.
            "--enable-unsafe-webgpu",
            "--enable-features=Vulkan",
            // Nobody presses a key in an automated run; let Web Audio
            // start anyway so a game's sounds take the real path.
            "--autoplay-policy=no-user-gesture-required",
        ])
        .arg(format!("--window-size={},{}", w + 40, h + 160));
    if !args.headful {
        // Played, never heard.
        cmd.args(["--headless", "--mute-audio"]);
        if cfg!(target_os = "linux") {
            // Headless Chrome needs ANGLE on Vulkan to reach the GPU.
            cmd.arg("--use-angle=vulkan");
        }
    }
    cmd.arg(url);
    cmd
}

/// The browser process and its throwaway profile; both are cleaned up on drop.
struct Browser(Child, PathBuf);

impl Browser {
    fn stop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        let _ = std::fs::remove_dir_all(&self.1);
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.stop();
    }
}
