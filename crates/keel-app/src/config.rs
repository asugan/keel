use std::path::PathBuf;
use std::time::Duration;

use keel_core::{Code, Diagnostic};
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
    /// Step a native development session over stdin, up to `ticks`.
    #[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
    pub control: bool,
    /// Native NAME=VALUE settings file, watched during live play.
    pub balance: Option<PathBuf>,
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
    /// Additional scenario snapshots for `--fields` (up to 64 ticks).
    pub at: Vec<u64>,
    /// Revision of the game content the simulation is built from (see
    /// [`keel_core::SimConfig::with_content`]), set by the game, e.g. from a
    /// build script. Recorded in replays; a replay made with another
    /// revision is refused.
    pub content: Option<String>,
    /// Exit after this many presented frames. `None` runs until closed.
    /// When set, the window is not resizable, so tiling window managers
    /// keep the requested size and screenshots are predictable.
    pub frames: Option<u64>,
    /// Save the last frame as a PNG. In a window it implies `frames`
    /// (default 60). With `ticks` or `scenario` the game draws the state
    /// after the last tick once, offscreen, at `width` × `height` pixels
    /// (native only; needs a GPU but no display).
    pub screenshot: Option<PathBuf>,
    /// Give up if `frames` are not reached in this time. Default 30 s when
    /// `frames` is set, so an agent never waits on a hidden window forever.
    pub timeout: Option<Duration>,
    /// Print a JSON [`crate::RunReport`] line to stdout on exit.
    pub json: bool,
    /// Describe the run on stderr as it goes (`keel: ...` lines: what was
    /// loaded, checkpoints, every failure, the GPU, skipped frames) and
    /// show wgpu's warnings. `KEEL_LOG=info|debug|trace` shows more of
    /// wgpu's log.
    pub verbose: bool,
    /// Keep the audio device closed: the simulation still plays sounds
    /// (the report counts them), nothing is heard.
    pub mute: bool,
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
            #[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
            control: false,
            balance: None,
            replay: None,
            record: None,
            scenario: None,
            compare: None,
            fields: Vec::new(),
            at: Vec::new(),
            content: None,
            frames: None,
            screenshot: None,
            timeout: None,
            json: false,
            verbose: false,
            mute: false,
            backends: None,
            seed_given: false,
        }
    }

    pub const USAGE: &str = "\
Options:
  --ticks N          run N simulation ticks headless (no window, no GPU), report, exit
  --seed N           seed for the simulation (default 0)
  --balance PATH     load NAME=VALUE settings; watch during live play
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
  --at LIST          also sample --fields during --scenario at up to 64
                     comma-separated ticks (0 through the final tick)
  --frames N         exit after N presented frames
  --screenshot PATH  save the last frame as PNG (implies --frames 60); with
                     --ticks or --scenario, draw the state after the last
                     tick offscreen instead (no window; needs a GPU)
  --size WxH         window size in logical pixels (default 960x540); the
                     image size of a --ticks screenshot
  --no-vsync         present as fast as possible
  --mute             play no sounds in a window (they are still counted)
  --timeout SECS     fail if the frames or ticks are not reached in time
                     (default 30 with --frames)
  --json             print a JSON report line on exit (implied by --frames and --ticks)
  -v, --verbose      describe the run on stderr (keel: lines) and show wgpu warnings
  --backend NAMES    GPU backends to allow, comma-separated: vulkan, metal,
                     dx12, gl, webgpu, webgl2 (default: best available)
  -h, --help         show this help

A failed run prints error[CODE]: message on stderr and its report on stdout
(\"error_code\" and \"error\"), and exits with 1 when a check failed (E4xx),
2 for a bad option (E1xx), 3 for a bad game or input file (E2xx, E3xx) and
4 when the environment failed (E5xx). Codes: docs/diagnostics.md.

In a browser, the same options come from the page URL without the leading
dashes, e.g. ?frames=120&screenshot=shot.png&backend=webgl2 (except the
options that take files: --balance, --record, --replay, --scenario and --compare). Upper-case query keys are game settings (see
keel_app::setting).";

    /// Whether the run is simulation only, without a window: `--ticks`,
    /// `--scenario`, or `--replay` without `--frames`.
    pub fn is_headless(&self) -> bool {
        self.ticks.is_some()
            || self.scenario.is_some()
            || (self.replay.is_some() && self.frames.is_none())
    }

    /// Applies the standard Keel options from the process arguments.
    /// Exits the process with usage text on `--help`; on a bad option,
    /// prints the error (stderr) and its JSON (stdout) and exits with 2.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn parse_args(self) -> Self {
        match self.parse_from(std::env::args().skip(1)) {
            Ok(Some(config)) => config,
            Ok(None) => {
                println!("{}", Self::USAGE);
                #[cfg(debug_assertions)]
                println!(
                    "  --control          step over stdin (step N [+action -action ...] or quit); --ticks sets the limit"
                );
                std::process::exit(0);
            }
            Err(err) => {
                eprintln!("{} (--help lists the options)", err.line());
                println!("{}", crate::report::error_json(&err));
                std::process::exit(i32::from(err.code.exit_status()));
            }
        }
    }

    /// Applies options from `args`. `Ok(None)` means help was requested.
    /// Errors are [`Code::UNKNOWN_OPTION`], [`Code::BAD_OPTION_VALUE`] or
    /// [`Code::OPTION_CONFLICT`].
    pub fn parse_from(
        self,
        args: impl IntoIterator<Item = String>,
    ) -> Result<Option<Self>, Diagnostic> {
        self.parse_inner(args)
            .map_err(|(code, message)| Diagnostic::new(code, message))
    }

    fn parse_inner(
        mut self,
        args: impl IntoIterator<Item = String>,
    ) -> Result<Option<Self>, (Code, String)> {
        let mut args = args.into_iter();
        let mut seed_given = false;
        while let Some(arg) = args.next() {
            let mut value = |name: &str| {
                args.next()
                    .ok_or_else(|| (Code::BAD_OPTION_VALUE, format!("{name} needs a value")))
            };
            match arg.as_str() {
                "--frames" => {
                    let n: u64 = parse(&value("--frames")?, "--frames")?;
                    if n == 0 {
                        return Err(bad("--frames must be at least 1"));
                    }
                    self.frames = Some(n);
                }
                #[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
                "--control" => self.control = true,
                "--ticks" => {
                    let n: u64 = parse(&value("--ticks")?, "--ticks")?;
                    if n == 0 {
                        return Err(bad("--ticks must be at least 1"));
                    }
                    self.ticks = Some(n);
                }
                "--seed" => {
                    self.seed = parse(&value("--seed")?, "--seed")?;
                    seed_given = true;
                }
                "--record" => self.record = Some(value("--record")?.into()),
                "--at" => {
                    for tick in value("--at")?.split(',') {
                        if self.at.len() >= 64 {
                            return Err(bad("--at accepts at most 64 ticks"));
                        }
                        self.at.push(parse(tick.trim(), "--at")?);
                    }
                }
                "--fields" => {
                    self.fields = value("--fields")?
                        .split(',')
                        .map(str::trim)
                        .filter(|f| !f.is_empty())
                        .map(String::from)
                        .collect();
                    if self.fields.is_empty() {
                        return Err(bad("--fields needs at least one field name"));
                    }
                }
                "--balance" => self.balance = Some(value("--balance")?.into()),
                "--replay" => self.replay = Some(value("--replay")?.into()),
                "--scenario" => self.scenario = Some(value("--scenario")?.into()),
                "--compare" => self.compare = Some(value("--compare")?.into()),
                "--screenshot" => self.screenshot = Some(value("--screenshot")?.into()),
                "--size" => {
                    let v = value("--size")?;
                    let (w, h) = v
                        .split_once('x')
                        .ok_or_else(|| bad(format!("--size expects WxH, got {v:?}")))?;
                    self.width = parse(w, "--size width")?;
                    self.height = parse(h, "--size height")?;
                    if self.width == 0 || self.height == 0 {
                        return Err(bad("--size must be non-zero"));
                    }
                }
                "--no-vsync" => self.vsync = false,
                "--mute" => self.mute = true,
                "--timeout" => {
                    let secs: f64 = parse(&value("--timeout")?, "--timeout")?;
                    if !(secs > 0.0 && secs.is_finite()) {
                        return Err(bad("--timeout must be a positive number of seconds"));
                    }
                    self.timeout = Some(
                        Duration::try_from_secs_f64(secs)
                            .map_err(|_| bad("--timeout is too large"))?,
                    );
                }
                "--json" => self.json = true,
                "-v" | "--verbose" => self.verbose = true,
                "--backend" => self.backends = Some(parse_backends(&value("--backend")?)?),
                "-h" | "--help" => return Ok(None),
                other => {
                    let hint = keel_core::diag::suggest(other, OPTIONS.iter().copied())
                        .map_or_else(String::new, |s| format!("; did you mean {s:?}?"));
                    return Err((
                        Code::UNKNOWN_OPTION,
                        format!("unknown option {other:?}{hint}"),
                    ));
                }
            }
        }
        if self.balance.is_some() && self.replay.is_some() {
            return Err(conflict("--balance cannot override --replay settings"));
        }
        if seed_given && self.replay.is_some() {
            return Err(conflict(
                "--seed cannot be combined with --replay: the replay sets the seed",
            ));
        }
        self.seed_given = seed_given;
        #[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
        if self.control {
            if self.ticks.is_none()
                || self.replay.is_some()
                || self.scenario.is_some()
                || self.compare.is_some()
                || self.frames.is_some()
            {
                return Err(conflict(
                    "--control requires --ticks and cannot play, compare or run windowed",
                ));
            }
            if self.ticks > Some(100_000)
                || *self.timeout.get_or_insert(Duration::from_secs(30)) > Duration::from_secs(300)
            {
                return Err(bad("--control allows at most 100000 ticks and 300 seconds"));
            }
        }
        // With --ticks or --scenario a screenshot is drawn offscreen after
        // the run; otherwise it means watching in a window.
        let offscreen = self.ticks.is_some() || self.scenario.is_some();
        if !self.at.is_empty() && (self.scenario.is_none() || self.fields.is_empty()) {
            return Err(conflict("--at needs --scenario PATH and --fields LIST"));
        }
        let watching = self.frames.is_some() || (self.screenshot.is_some() && !offscreen);
        if self.scenario.is_some() {
            if self.replay.is_some() {
                return Err(conflict(
                    "--scenario and --replay both supply the input; use one",
                ));
            }
            if self.ticks.is_some() {
                return Err(conflict(
                    "--scenario sets its own length; change its \"ticks\" line instead of \
                     passing --ticks",
                ));
            }
            if watching {
                return Err(conflict(
                    "--scenario runs headless; to watch one, add --record PATH and \
                            then run --replay PATH --frames N (--screenshot PATH saves \
                            the end of the scenario without a window)",
                ));
            }
            self.json = true;
            return Ok(Some(self));
        }
        if self.compare.is_some() && (watching || (self.ticks.is_none() && self.replay.is_none())) {
            return Err(conflict(
                "--compare needs a headless run: --ticks N, --replay PATH or --scenario PATH, \
                 without --frames",
            ));
        }
        if self.replay.is_some() && self.ticks.is_none() && !watching {
            self.json = true;
            return Ok(Some(self));
        }
        if self.ticks.is_some() {
            if self.frames.is_some() {
                return Err(conflict(
                    "--ticks runs without a window; it cannot be combined with --frames \
                     (--screenshot PATH saves the state after the last tick)",
                ));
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
    pub fn parse_query(self, query: &str) -> Result<Option<Self>, Diagnostic> {
        let mut args = Vec::new();
        for pair in query.trim_start_matches('?').split('&') {
            if pair.is_empty() || pair.starts_with(|c: char| c.is_ascii_uppercase()) {
                continue;
            }
            let (key, value) = match pair.split_once('=') {
                Some((key, value)) => (key, Some(value)),
                None => (pair, None),
            };
            let decode =
                |s: &str| percent_decode(s).map_err(|e| Diagnostic::new(Code::BAD_OPTION_VALUE, e));
            args.push(format!("--{}", decode(key)?));
            args.extend(value.map(decode).transpose()?);
        }
        let config = self.parse_from(args)?;
        if config
            .as_ref()
            .is_some_and(|c| c.is_headless() && c.screenshot.is_some())
        {
            return Err(Diagnostic::new(
                Code::OPTION_CONFLICT,
                "a screenshot after headless ticks does not work in a browser yet; use frames",
            ));
        }
        if config.as_ref().is_some_and(|c| {
            c.balance.is_some()
                || c.record.is_some()
                || c.replay.is_some()
                || c.scenario.is_some()
                || c.compare.is_some()
        }) {
            return Err(Diagnostic::new(
                Code::OPTION_CONFLICT,
                "balance, record, replay, scenario and compare need files; they do not work in a \
                 browser yet",
            ));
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

fn parse_backends(list: &str) -> Result<wgpu::Backends, (Code, String)> {
    let mut backends = wgpu::Backends::empty();
    for name in list.split(',') {
        backends |= match name.trim().to_ascii_lowercase().as_str() {
            "vulkan" | "vk" => wgpu::Backends::VULKAN,
            "metal" => wgpu::Backends::METAL,
            "dx12" | "d3d12" => wgpu::Backends::DX12,
            "gl" | "gles" | "opengl" | "webgl" | "webgl2" => wgpu::Backends::GL,
            "webgpu" => wgpu::Backends::BROWSER_WEBGPU,
            other => {
                return Err(bad(format!(
                    "--backend: unknown backend {other:?} \
                     (expected vulkan, metal, dx12, gl, webgpu or webgl2)"
                )));
            }
        };
    }
    Ok(backends)
}

fn parse<T: std::str::FromStr>(s: &str, name: &str) -> Result<T, (Code, String)> {
    s.parse()
        .map_err(|_| bad(format!("{name}: invalid value {s:?}")))
}

fn bad(message: impl Into<String>) -> (Code, String) {
    (Code::BAD_OPTION_VALUE, message.into())
}

fn conflict(message: &str) -> (Code, String) {
    (Code::OPTION_CONFLICT, message.into())
}

/// Every option, for suggestions.
const OPTIONS: &[&str] = &[
    #[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
    "--control",
    "--ticks",
    "--seed",
    "--record",
    "--balance",
    "--replay",
    "--scenario",
    "--compare",
    "--fields",
    "--at",
    "--frames",
    "--screenshot",
    "--size",
    "--no-vsync",
    "--mute",
    "--timeout",
    "--json",
    "--verbose",
    "--backend",
    "--help",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_args(args: &[&str]) -> Result<Option<Config>, String> {
        Config::new("t")
            .parse_from(args.iter().map(|s| s.to_string()))
            .map_err(|e| e.message)
    }

    #[test]
    fn errors_have_codes_and_suggestions() {
        let code = |args: &[&str]| {
            Config::new("t")
                .parse_from(args.iter().map(|s| s.to_string()))
                .unwrap_err()
        };
        let err = code(&["--tick", "5"]);
        assert_eq!(err.code, Code::UNKNOWN_OPTION);
        assert_eq!(
            err.message,
            "unknown option \"--tick\"; did you mean \"--ticks\"?"
        );
        assert_eq!(code(&["--bogus"]).message, "unknown option \"--bogus\"");
        assert_eq!(code(&["--ticks", "x"]).code, Code::BAD_OPTION_VALUE);
        assert_eq!(code(&["--ticks"]).code, Code::BAD_OPTION_VALUE);
        assert_eq!(code(&["--backend", "glide"]).code, Code::BAD_OPTION_VALUE);
        assert_eq!(
            code(&["--ticks", "1", "--frames", "2"]).code,
            Code::OPTION_CONFLICT
        );
        let err = Config::new("t").parse_query("scenario=a").unwrap_err();
        assert_eq!(err.code, Code::OPTION_CONFLICT);
        let c = Config::new("t")
            .parse_query("ticks=1&verbose")
            .unwrap()
            .unwrap();
        assert!(c.verbose);
        assert!(parse_args(&["-v"]).unwrap().unwrap().verbose);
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
        let c = parse_args(&["--ticks", "5", "--screenshot", "a.png"])
            .unwrap()
            .unwrap();
        assert!(c.is_headless() && c.frames.is_none() && c.timeout.is_none());
        assert!(
            Config::new("t")
                .parse_query("ticks=5&screenshot=a.png")
                .is_err()
        );
        let c = Config::new("t")
            .parse_query("ticks=9&seed=3")
            .unwrap()
            .unwrap();
        assert_eq!((c.ticks, c.seed), (Some(9), 3));
    }

    #[test]
    fn sample_ticks_require_fields_and_a_scenario() {
        assert!(parse_args(&["--at", "1", "--fields", "x"]).is_err());
        assert!(parse_args(&["--at", "1", "--scenario", "a"]).is_err());
        let too_many = vec!["0"; 65].join(",");
        for list in ["", "1,", "-1", &too_many] {
            assert!(parse_args(&["--scenario", "a", "--fields", "x", "--at", list]).is_err());
        }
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
        assert!(err(&["--scenario", "a", "--frames", "5"]).contains("runs headless"));
        let c = parse_args(&["--scenario", "a", "--screenshot", "a.png"])
            .unwrap()
            .unwrap();
        assert!(c.is_headless() && c.frames.is_none());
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
