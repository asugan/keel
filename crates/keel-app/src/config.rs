use std::path::PathBuf;
use std::time::Duration;

use keel_render::wgpu;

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
    /// Seed for the simulation's generator ([`keel_core::SimConfig::seed`]).
    pub seed: u64,
    /// Run exactly this many simulation ticks without a window or GPU,
    /// as fast as possible, and report (see [`crate::run_ticks`]).
    pub ticks: Option<u64>,
    /// Play back a replay file (see [`keel_core::Replay`]): its seed, tick
    /// rate, settings and input replace the usual ones, and live keys are
    /// ignored. Headless for the replay's length unless `ticks` or `frames`
    /// say otherwise. Native only.
    pub replay: Option<PathBuf>,
    /// Write the run as a replay file when it ends. Native only.
    pub record: Option<PathBuf>,
    /// Run a scenario file headless (see [`keel_core::Scenario`]): its
    /// input, settings and expectations, failing the run if one does not
    /// hold. Its seed and tick rate, when it sets them; `--seed` overrides
    /// the seed. Native only.
    pub scenario: Option<PathBuf>,
    /// Run a replay or scenario file side by side with this headless run
    /// and report the first tick where the state differs, and how (see
    /// [`keel_core::Session::compare`]). Native only.
    pub compare: Option<PathBuf>,
    /// State fields to put in the report, by name or group (`*` for all;
    /// see [`keel_core::State::select`]). Empty for none.
    pub fields: Vec<String>,
    /// Revision of the game content the simulation is built from (see
    /// [`keel_core::SimConfig::with_content`]), set by the game, e.g. from a
    /// build script. Recorded in replays; a replay made with another
    /// revision is refused.
    pub content: Option<String>,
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
    /// Restrict the GPU backends, e.g. to test the WebGL2 fallback in a
    /// browser that has WebGPU. `None` lets wgpu choose.
    pub backends: Option<wgpu::Backends>,
    /// `--seed` was given, so it overrides a scenario's seed.
    pub(crate) seed_given: bool,
}

impl Config {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            width: 960,
            height: 540,
            vsync: true,
            update_hz: 60,
            seed: 0,
            ticks: None,
            replay: None,
            record: None,
            scenario: None,
            compare: None,
            fields: Vec::new(),
            content: None,
            frames: None,
            screenshot: None,
            timeout: None,
            json: false,
            backends: None,
            seed_given: false,
        }
    }

    pub const USAGE: &str = "\
Options:
  --ticks N          run N simulation ticks headless (no window, no GPU), report, exit
  --seed N           seed for the simulation (default 0)
  --record PATH      write the run's seed, settings and input to a replay file
  --replay PATH      play a replay file back headless (add --frames N or
                     --screenshot to watch it in a window, --ticks N to
                     stop early or run on past its end)
  --scenario PATH    run a scenario file headless and check its expectations
                     (--seed N overrides its seed)
  --compare PATH     run a replay or scenario file alongside a headless run
                     and report the first tick and fields that differ
  --fields LIST      report these state fields at the end, comma-separated
                     names or groups (e.g. player,score; * for all)
  --frames N         exit after N presented frames
  --screenshot PATH  save the last frame as PNG (implies --frames 60)
  --size WxH         window size in logical pixels (default 960x540)
  --no-vsync         present as fast as possible
  --timeout SECS     fail if the frames or ticks are not reached in time
                     (default 30 with --frames)
  --json             print a JSON report line on exit (implied by --frames and --ticks)
  --backend NAMES    GPU backends to allow, comma-separated: vulkan, metal,
                     dx12, gl, webgpu, webgl2 (default: best available)
  -h, --help         show this help

In a browser, the same options come from the page URL without the leading
dashes, e.g. ?frames=120&screenshot=shot.png&backend=webgl2 (except the
options that take files: --record, --replay, --scenario and --compare). Upper-case query keys are game settings (see
keel_app::setting).";

    /// Whether the run is simulation only, without a window: `--ticks`,
    /// `--scenario`, or `--replay` without `--frames`.
    pub fn is_headless(&self) -> bool {
        self.ticks.is_some()
            || self.scenario.is_some()
            || (self.replay.is_some() && self.frames.is_none())
    }

    /// Applies the standard Keel options from the process arguments.
    /// Exits the process with usage text on `--help` or a bad option.
    #[cfg(not(target_arch = "wasm32"))]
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
        let mut seed_given = false;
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
                "--ticks" => {
                    let n: u64 = parse(&value("--ticks")?, "--ticks")?;
                    if n == 0 {
                        return Err("--ticks must be at least 1".into());
                    }
                    self.ticks = Some(n);
                }
                "--seed" => {
                    self.seed = parse(&value("--seed")?, "--seed")?;
                    seed_given = true;
                }
                "--record" => self.record = Some(value("--record")?.into()),
                "--fields" => {
                    self.fields = value("--fields")?
                        .split(',')
                        .map(str::trim)
                        .filter(|f| !f.is_empty())
                        .map(String::from)
                        .collect();
                    if self.fields.is_empty() {
                        return Err("--fields needs at least one field name".into());
                    }
                }
                "--replay" => self.replay = Some(value("--replay")?.into()),
                "--scenario" => self.scenario = Some(value("--scenario")?.into()),
                "--compare" => self.compare = Some(value("--compare")?.into()),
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
                "--backend" => self.backends = Some(parse_backends(&value("--backend")?)?),
                "-h" | "--help" => return Ok(None),
                other => return Err(format!("unknown option {other:?}")),
            }
        }
        if seed_given && self.replay.is_some() {
            return Err("--seed cannot be combined with --replay: the replay sets the seed".into());
        }
        self.seed_given = seed_given;
        let watching = self.frames.is_some() || self.screenshot.is_some();
        if self.scenario.is_some() {
            if self.replay.is_some() {
                return Err("--scenario and --replay both supply the input; use one".into());
            }
            if self.ticks.is_some() {
                return Err(
                    "--scenario sets its own length; change its \"ticks\" line instead of \
                     passing --ticks"
                        .into(),
                );
            }
            if watching {
                return Err(
                    "--scenario runs headless; to watch one, add --record PATH and \
                            then run --replay PATH --frames N"
                        .into(),
                );
            }
            self.json = true;
            return Ok(Some(self));
        }
        if self.compare.is_some() && (watching || (self.ticks.is_none() && self.replay.is_none())) {
            return Err(
                "--compare needs a headless run: --ticks N, --replay PATH or --scenario PATH, \
                 without --frames or --screenshot"
                    .into(),
            );
        }
        if self.replay.is_some() && self.ticks.is_none() && !watching {
            self.json = true;
            return Ok(Some(self));
        }
        if self.ticks.is_some() {
            if self.frames.is_some() || self.screenshot.is_some() {
                return Err("--ticks runs without a window; it cannot be combined with \
                            --frames or --screenshot"
                    .into());
            }
            self.json = true;
            return Ok(Some(self));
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

    /// Applies options from a URL query string such as
    /// `?frames=60&no-vsync&backend=webgl2`: each `key=value` becomes
    /// `--key value` and each bare `key` becomes `--key`. Keys starting with
    /// an upper-case letter are game settings and are skipped.
    pub fn parse_query(self, query: &str) -> Result<Option<Self>, String> {
        let mut args = Vec::new();
        for pair in query.trim_start_matches('?').split('&') {
            if pair.is_empty() || pair.starts_with(|c: char| c.is_ascii_uppercase()) {
                continue;
            }
            let (key, value) = match pair.split_once('=') {
                Some((key, value)) => (key, Some(value)),
                None => (pair, None),
            };
            args.push(format!("--{}", percent_decode(key)?));
            args.extend(value.map(percent_decode).transpose()?);
        }
        let config = self.parse_from(args)?;
        if config.as_ref().is_some_and(|c| {
            c.record.is_some() || c.replay.is_some() || c.scenario.is_some() || c.compare.is_some()
        }) {
            return Err(
                "record, replay, scenario and compare need files; they do not work in a \
                 browser yet"
                    .into(),
            );
        }
        Ok(config)
    }
}

/// Decodes `%XX` escapes and `+` (space) in a URL query component.
pub(crate) fn percent_decode(s: &str) -> Result<String, String> {
    let mut bytes = Vec::with_capacity(s.len());
    let mut rest = s.bytes();
    while let Some(b) = rest.next() {
        match b {
            b'+' => bytes.push(b' '),
            b'%' => {
                let hex = [rest.next(), rest.next()];
                let byte = match hex {
                    [Some(h), Some(l)] => std::str::from_utf8(&[h, l])
                        .ok()
                        .and_then(|hex| u8::from_str_radix(hex, 16).ok()),
                    _ => None,
                };
                bytes.push(byte.ok_or_else(|| format!("bad %-escape in {s:?}"))?);
            }
            b => bytes.push(b),
        }
    }
    String::from_utf8(bytes).map_err(|_| format!("{s:?} is not UTF-8"))
}

fn parse_backends(list: &str) -> Result<wgpu::Backends, String> {
    let mut backends = wgpu::Backends::empty();
    for name in list.split(',') {
        backends |= match name.trim().to_ascii_lowercase().as_str() {
            "vulkan" | "vk" => wgpu::Backends::VULKAN,
            "metal" => wgpu::Backends::METAL,
            "dx12" | "d3d12" => wgpu::Backends::DX12,
            "gl" | "gles" | "opengl" | "webgl" | "webgl2" => wgpu::Backends::GL,
            "webgpu" => wgpu::Backends::BROWSER_WEBGPU,
            other => {
                return Err(format!(
                    "--backend: unknown backend {other:?} \
                     (expected vulkan, metal, dx12, gl, webgpu or webgl2)"
                ));
            }
        };
    }
    Ok(backends)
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
    fn ticks_run_headless() {
        let c = parse_args(&["--ticks", "600", "--seed", "42"])
            .unwrap()
            .unwrap();
        assert_eq!(c.ticks, Some(600));
        assert_eq!(c.seed, 42);
        assert!(c.json);
        assert_eq!(c.timeout, None);
        assert_eq!(c.frames, None);
        assert!(parse_args(&["--ticks", "0"]).is_err());
        assert!(parse_args(&["--seed", "-1"]).is_err());
        assert!(parse_args(&["--ticks", "5", "--frames", "5"]).is_err());
        assert!(parse_args(&["--ticks", "5", "--screenshot", "a.png"]).is_err());
        let c = Config::new("t")
            .parse_query("ticks=9&seed=3")
            .unwrap()
            .unwrap();
        assert_eq!((c.ticks, c.seed), (Some(9), 3));
    }

    #[test]
    fn parses_fields() {
        let c = parse_args(&["--ticks", "5", "--fields", "player, score,"])
            .unwrap()
            .unwrap();
        assert_eq!(c.fields, ["player", "score"]);
        assert!(parse_args(&["--fields", ","]).is_err());
        let c = Config::new("t")
            .parse_query("ticks=1&fields=a%2Cb")
            .unwrap()
            .unwrap();
        assert_eq!(c.fields, ["a", "b"]);
    }

    #[test]
    fn replays_run_headless_unless_watched() {
        let c = parse_args(&["--replay", "a.replay", "--record", "b.replay"])
            .unwrap()
            .unwrap();
        assert_eq!(c.replay, Some("a.replay".into()));
        assert_eq!(c.record, Some("b.replay".into()));
        assert!(c.is_headless() && c.json);
        assert_eq!((c.ticks, c.frames, c.timeout), (None, None, None));

        let c = parse_args(&["--replay", "a.replay", "--ticks", "10"])
            .unwrap()
            .unwrap();
        assert!(c.is_headless());

        let c = parse_args(&["--replay", "a.replay", "--screenshot", "a.png"])
            .unwrap()
            .unwrap();
        assert!(!c.is_headless());
        assert_eq!(c.frames, Some(60));

        let c = parse_args(&["--record", "b.replay"]).unwrap().unwrap();
        assert!(!c.is_headless());

        let err = parse_args(&["--replay", "a.replay", "--seed", "1"]).unwrap_err();
        assert!(err.contains("the replay sets the seed"), "{err}");
        assert!(parse_args(&["--seed", "1", "--replay", "a"]).is_err());
        assert!(Config::new("t").parse_query("replay=a").is_err());
        assert!(Config::new("t").parse_query("record=a").is_err());
    }

    #[test]
    fn scenarios_run_headless() {
        let c = parse_args(&["--scenario", "walk.scenario", "--seed", "3"])
            .unwrap()
            .unwrap();
        assert_eq!(c.scenario, Some("walk.scenario".into()));
        assert!(c.is_headless() && c.json && c.seed_given);
        assert_eq!((c.seed, c.frames, c.timeout), (3, None, None));
        let c = parse_args(&["--scenario", "a", "--record", "b", "--compare", "c"])
            .unwrap()
            .unwrap();
        assert!(!c.seed_given);
        assert_eq!(c.compare, Some("c".into()));

        let err = |args: &[&str]| parse_args(args).unwrap_err();
        assert!(err(&["--scenario", "a", "--replay", "b"]).contains("use one"));
        assert!(err(&["--scenario", "a", "--ticks", "5"]).contains("\"ticks\" line"));
        assert!(err(&["--scenario", "a", "--frames", "5"]).contains("runs headless"));
        assert!(err(&["--scenario", "a", "--screenshot", "a.png"]).contains("runs headless"));
        assert!(Config::new("t").parse_query("scenario=a").is_err());
    }

    #[test]
    fn compare_needs_a_headless_run() {
        for args in [
            &["--ticks", "5", "--compare", "a"][..],
            &["--replay", "b", "--compare", "a"],
        ] {
            let c = parse_args(args).unwrap().unwrap();
            assert!(c.is_headless());
            assert_eq!(c.compare, Some("a".into()));
        }
        assert!(parse_args(&["--compare", "a"]).is_err());
        assert!(parse_args(&["--replay", "b", "--frames", "5", "--compare", "a"]).is_err());
        assert!(Config::new("t").parse_query("ticks=5&compare=a").is_err());
    }

    #[test]
    fn parses_backends() {
        let c = parse_args(&["--backend", "webgl2"]).unwrap().unwrap();
        assert_eq!(c.backends, Some(wgpu::Backends::GL));
        let c = parse_args(&["--backend", "Vulkan, webgpu"])
            .unwrap()
            .unwrap();
        assert_eq!(
            c.backends,
            Some(wgpu::Backends::VULKAN | wgpu::Backends::BROWSER_WEBGPU)
        );
        assert!(parse_args(&["--backend", "glide"]).is_err());
    }

    #[test]
    fn parses_url_queries() {
        let c = Config::new("t")
            .parse_query("?frames=5&no-vsync&screenshot=out%2Fa+b.png&KEEL_SPRITES=9&&")
            .unwrap()
            .unwrap();
        assert_eq!(c.frames, Some(5));
        assert!(!c.vsync);
        assert_eq!(c.screenshot, Some("out/a b.png".into()));
        assert_eq!(Config::new("t").parse_query(""), Ok(Some(Config::new("t"))));
        assert!(Config::new("t").parse_query("frames=%zz").is_err());
        assert!(Config::new("t").parse_query("bogus=1").is_err());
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
