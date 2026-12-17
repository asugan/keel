use std::path::PathBuf;
use std::time::Duration;

/// How [`crate::run`] opens the window and when it stops.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub title: String,
    /// Initial window size in logical pixels.
    pub width: u32,
    pub height: u32,
    pub vsync: bool,
    /// Fixed simulation steps per second.
    pub update_hz: u32,
    /// Exit after this many presented frames. `None` runs until closed.
    /// When set, the window is not resizable, so tiling window managers
    /// keep the requested size and screenshots are predictable.
    pub frames: Option<u64>,
    /// Save the last frame as a PNG. Implies `frames` (default 60).
    pub screenshot: Option<PathBuf>,
    /// Give up if `frames` are not reached in this time. Default 30 s when
    /// `frames` is set, so an agent never waits on a hidden window forever.
    pub timeout: Option<Duration>,
    /// Print a JSON [`crate::RunReport`] line to stdout on exit.
    pub json: bool,
}

impl Config {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            width: 960,
            height: 540,
            vsync: true,
            update_hz: 60,
            frames: None,
            screenshot: None,
            timeout: None,
            json: false,
        }
    }

    pub const USAGE: &str = "\
Options:
  --frames N         exit after N presented frames
  --screenshot PATH  save the last frame as PNG (implies --frames 60)
  --size WxH         window size in logical pixels (default 960x540)
  --no-vsync         present as fast as possible
  --timeout SECS     fail if the frames are not reached in time (default 30 with --frames)
  --json             print a JSON report line on exit (implied by --frames)
  -h, --help         show this help";

    /// Applies the standard Keel options from the process arguments.
    /// Exits the process with usage text on `--help` or a bad option.
    pub fn parse_args(self) -> Self {
        match self.parse_from(std::env::args().skip(1)) {
            Ok(Some(config)) => config,
            Ok(None) => {
                println!("{}", Self::USAGE);
                std::process::exit(0);
            }
            Err(msg) => {
                eprintln!("error: {msg}\n\n{}", Self::USAGE);
                std::process::exit(2);
            }
        }
    }

    /// Applies options from `args`. `Ok(None)` means help was requested.
    pub fn parse_from(
        mut self,
        args: impl IntoIterator<Item = String>,
    ) -> Result<Option<Self>, String> {
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
            match arg.as_str() {
                "--frames" => {
                    let n: u64 = parse(&value("--frames")?, "--frames")?;
                    if n == 0 {
                        return Err("--frames must be at least 1".into());
                    }
                    self.frames = Some(n);
                }
                "--screenshot" => self.screenshot = Some(value("--screenshot")?.into()),
                "--size" => {
                    let v = value("--size")?;
                    let (w, h) = v
                        .split_once('x')
                        .ok_or_else(|| format!("--size expects WxH, got {v:?}"))?;
                    self.width = parse(w, "--size width")?;
                    self.height = parse(h, "--size height")?;
                    if self.width == 0 || self.height == 0 {
                        return Err("--size must be non-zero".into());
                    }
                }
                "--no-vsync" => self.vsync = false,
                "--timeout" => {
                    let secs: f64 = parse(&value("--timeout")?, "--timeout")?;
                    if !(secs > 0.0 && secs.is_finite()) {
                        return Err("--timeout must be a positive number of seconds".into());
                    }
                    self.timeout = Some(Duration::from_secs_f64(secs));
                }
                "--json" => self.json = true,
                "-h" | "--help" => return Ok(None),
                other => return Err(format!("unknown option {other:?}")),
            }
        }
        if self.screenshot.is_some() && self.frames.is_none() {
            self.frames = Some(60);
        }
        if self.frames.is_some() {
            self.json = true;
            self.timeout.get_or_insert(Duration::from_secs(30));
        }
        Ok(Some(self))
    }
}

fn parse<T: std::str::FromStr>(s: &str, name: &str) -> Result<T, String> {
    s.parse()
        .map_err(|_| format!("{name}: invalid value {s:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_args(args: &[&str]) -> Result<Option<Config>, String> {
        Config::new("t").parse_from(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn no_args_runs_until_closed() {
        let c = parse_args(&[]).unwrap().unwrap();
        assert_eq!(c, Config::new("t"));
    }

    #[test]
    fn screenshot_implies_frames_json_and_timeout() {
        let c = parse_args(&["--screenshot", "a.png"]).unwrap().unwrap();
        assert_eq!(c.frames, Some(60));
        assert!(c.json);
        assert_eq!(c.timeout, Some(Duration::from_secs(30)));
    }

    #[test]
    fn parses_all_options() {
        let c = parse_args(&[
            "--frames",
            "5",
            "--size",
            "320x200",
            "--no-vsync",
            "--timeout",
            "2.5",
        ])
        .unwrap()
        .unwrap();
        assert_eq!(c.frames, Some(5));
        assert_eq!((c.width, c.height), (320, 200));
        assert!(!c.vsync);
        assert_eq!(c.timeout, Some(Duration::from_millis(2500)));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse_args(&["--frames"]).is_err());
        assert!(parse_args(&["--frames", "0"]).is_err());
        assert!(parse_args(&["--size", "320"]).is_err());
        assert!(parse_args(&["--timeout", "-1"]).is_err());
        assert!(parse_args(&["--bogus"]).is_err());
        assert_eq!(parse_args(&["--help"]), Ok(None));
    }
}
