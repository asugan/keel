//! Hand-rolled option parsing: few options, no dependency.

use std::path::PathBuf;
use std::time::Duration;

use keel_core::{Code, Diagnostic};

const BUILD_OPTIONS: &[&str] = &[
    "--example",
    "--bin",
    "--package",
    "--features",
    "--no-default-features",
    "--profile",
    "--out",
    "--title",
];
const RUN_OPTIONS: &[&str] = &[
    "--skip-build",
    "--frames",
    "--screenshot",
    "--size",
    "--backend",
    "--setting",
    "--fields",
    "--headful",
    "--timeout",
    "--verbose",
];

const VERIFY_OPTIONS: &[&str] = &["--file", "--list", "--fail-fast", "--timeout", "--verbose"];

const BENCH_RUN_OPTIONS: &[&str] = &[
    "--agent",
    "--model",
    "--thinking",
    "--env",
    "--timeout",
    "--max-tokens",
    "--work",
    "--out",
    "--verbose",
];

const IMAGE_COMPARE_OPTIONS: &[&str] = &["--region", "--tolerance", "--diff", "--review"];

/// `unknown option "--x"`, with the closest of `options`.
fn unknown<'a>(arg: &str, options: impl IntoIterator<Item = &'a str>) -> Diagnostic {
    let hint = keel_core::diag::suggest(arg, options)
        .map_or_else(String::new, |s| format!("; did you mean {s:?}?"));
    Diagnostic::new(
        Code::UNKNOWN_OPTION,
        format!("unknown option {arg:?}{hint}"),
    )
}

fn bad(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Code::BAD_OPTION_VALUE, message)
}

fn conflict(message: &str) -> Diagnostic {
    Diagnostic::new(Code::OPTION_CONFLICT, message)
}

/// What to build and how.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BuildArgs {
    pub example: Option<String>,
    pub bin: Option<String>,
    pub package: Option<String>,
    pub features: Option<String>,
    pub no_default_features: bool,
    pub profile: String,
    pub out: Option<PathBuf>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServeArgs {
    pub dir: PathBuf,
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunArgs {
    pub build: BuildArgs,
    pub skip_build: bool,
    pub frames: u64,
    pub screenshot: Option<PathBuf>,
    pub size: Option<(u32, u32)>,
    pub backend: Option<String>,
    pub settings: Vec<(String, String)>,
    /// State fields to report, passed through as `fields=`.
    pub fields: Option<String>,
    pub headful: bool,
    pub timeout: Duration,
    /// Pass `verbose` to the game, whose `keel:` notes then reach stderr.
    pub verbose: bool,
}

/// `keel verify [NAME...]`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VerifyArgs {
    /// Run only these checks (all when empty).
    pub checks: Vec<String>,
    /// The file to use instead of the nearest `keel.verify`.
    pub file: Option<PathBuf>,
    pub list: bool,
    pub fail_fast: bool,
    /// Per-check limit, overriding the file's `timeout`.
    pub timeout: Option<Duration>,
    pub verbose: bool,
}

/// `keel bench run TASK`.
#[derive(Debug, Clone, PartialEq)]
pub struct BenchRunArgs {
    pub task: PathBuf,
    /// The agent program; only pi's command line is supported.
    pub agent: String,
    pub model: String,
    pub thinking: String,
    /// Extra environment for the warm-up, the agent and the acceptance checks.
    pub env: Vec<(String, String)>,
    /// Limit for the agent.
    pub timeout: Duration,
    /// Stop the agent once its session has used more tokens than this.
    pub max_tokens: Option<u64>,
    pub work: Option<PathBuf>,
    pub out: Option<PathBuf>,
    pub verbose: bool,
}

impl BenchRunArgs {
    pub fn parse(args: &[&str]) -> Result<Self, Diagnostic> {
        let mut task = None;
        let mut bench = Self {
            task: PathBuf::new(),
            agent: "pi".into(),
            model: "cliproxy-openai/gpt-6-luna".into(),
            thinking: "xhigh".into(),
            env: Vec::new(),
            timeout: crate::bench::DEFAULT_TIMEOUT,
            max_tokens: None,
            work: None,
            out: None,
            verbose: false,
        };
        let mut rest = args.iter().copied();
        while let Some(arg) = rest.next() {
            let mut value = || {
                rest.next()
                    .ok_or_else(|| bad(format!("{arg} needs a value")))
            };
            match arg {
                "--agent" => bench.agent = value()?.into(),
                "--model" => bench.model = value()?.into(),
                "--thinking" => bench.thinking = value()?.into(),
                "--env" => {
                    let v = value()?;
                    let (key, val) = v
                        .split_once('=')
                        .filter(|(k, _)| !k.is_empty())
                        .ok_or_else(|| bad(format!("--env: expected KEY=VALUE, got {v:?}")))?;
                    bench.env.push((key.into(), val.into()));
                }
                "--timeout" => {
                    let v = value()?;
                    bench.timeout = crate::verify::parse_secs(v)
                        .map_err(|err| bad(format!("--timeout: {err}")))?;
                }
                "--max-tokens" => {
                    let v = value()?;
                    bench.max_tokens =
                        Some(v.parse().ok().filter(|&n: &u64| n > 0).ok_or_else(|| {
                            bad(format!(
                                "--max-tokens: expected a positive number, got {v:?}"
                            ))
                        })?);
                }
                "--work" => bench.work = Some(value()?.into()),
                "--out" => bench.out = Some(value()?.into()),
                "-v" | "--verbose" => bench.verbose = true,
                _ if arg.starts_with('-') => {
                    return Err(unknown(arg, BENCH_RUN_OPTIONS.iter().copied()));
                }
                path if task.is_none() => task = Some(PathBuf::from(path)),
                extra => return Err(bad(format!("one task at a time; unexpected {extra:?}"))),
            }
        }
        bench.task = task.ok_or_else(|| {
            bad("keel bench run needs a task directory, e.g. bench/tasks/mover-dt")
        })?;
        Ok(bench)
    }
}

/// `keel bench check TASK`.
#[derive(Debug, Clone, PartialEq)]
pub struct BenchCheckArgs {
    pub task: PathBuf,
    /// Extra environment for the acceptance checks.
    pub env: Vec<(String, String)>,
    pub work: Option<PathBuf>,
    pub out: Option<PathBuf>,
    pub verbose: bool,
}

impl BenchCheckArgs {
    pub fn parse(args: &[&str]) -> Result<Self, Diagnostic> {
        // The same options as `bench run`, without the agent's.
        let (mut run, mut task) = (Vec::new(), false);
        let mut rest = args.iter().copied();
        while let Some(arg) = rest.next() {
            match arg {
                "--env" | "--work" | "--out" => {
                    run.push(arg);
                    run.extend(rest.next());
                }
                "-v" | "--verbose" => run.push(arg),
                _ if arg.starts_with('-') => {
                    return Err(unknown(arg, ["--env", "--work", "--out", "--verbose"]));
                }
                _ => {
                    task = true;
                    run.push(arg);
                }
            }
        }
        if !task {
            return Err(bad(
                "keel bench check needs a task directory, e.g. bench/tasks/b01-enemy-lives",
            ));
        }
        let run = BenchRunArgs::parse(&run)?;
        Ok(Self {
            task: run.task,
            env: run.env,
            work: run.work,
            out: run.out,
            verbose: run.verbose,
        })
    }
}

/// `keel bench trace SESSION`.
#[derive(Debug, Clone, PartialEq)]
pub struct BenchTraceArgs {
    pub session: PathBuf,
    /// Where to write the whole trace.
    pub out: Option<PathBuf>,
}

impl BenchTraceArgs {
    pub fn parse(args: &[&str]) -> Result<Self, Diagnostic> {
        let (mut session, mut out) = (None, None);
        let mut rest = args.iter().copied();
        while let Some(arg) = rest.next() {
            match arg {
                "--out" => {
                    out = Some(PathBuf::from(
                        rest.next().ok_or_else(|| bad("--out needs a value"))?,
                    ));
                }
                _ if arg.starts_with('-') => return Err(unknown(arg, ["--out"])),
                path if session.is_none() => session = Some(PathBuf::from(path)),
                extra => return Err(bad(format!("one session at a time; unexpected {extra:?}"))),
            }
        }
        Ok(Self {
            session: session
                .ok_or_else(|| bad("keel bench trace needs a session file (.jsonl)"))?,
            out,
        })
    }
}

/// A rectangle in pixels, from the top left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl std::fmt::Display for Region {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{},{},{},{}", self.x, self.y, self.w, self.h)
    }
}

/// `keel image compare ACTUAL EXPECTED`.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageCompareArgs {
    pub actual: PathBuf,
    pub expected: PathBuf,
    /// Compare only this rectangle; the whole image when `None`. Whether it
    /// is empty or fits is checked against the images.
    pub region: Option<Region>,
    /// Allowed difference per channel, alpha included.
    pub tolerance: u8,
    /// Where to write the diff image.
    pub diff: Option<PathBuf>,
    pub review: Option<PathBuf>,
}

impl ImageCompareArgs {
    pub fn parse(args: &[&str]) -> Result<Self, Diagnostic> {
        let mut paths = Vec::new();
        let mut review = None;
        let (mut region, mut tolerance, mut diff) = (None, 1, None);
        let mut rest = args.iter().copied();
        while let Some(arg) = rest.next() {
            let mut value = || {
                rest.next()
                    .ok_or_else(|| bad(format!("{arg} needs a value")))
            };
            match arg {
                "--region" => {
                    let v = value()?;
                    let numbers: Vec<u32> = v
                        .split(',')
                        .map(|n| n.trim().parse())
                        .collect::<Result<_, _>>()
                        .map_err(|_| {
                            bad(format!("--region expects X,Y,W,H in pixels, got {v:?}"))
                        })?;
                    let [x, y, w, h] = numbers[..] else {
                        return Err(bad(format!(
                            "--region expects X,Y,W,H in pixels, got {v:?}"
                        )));
                    };
                    region = Some(Region { x, y, w, h });
                }
                "--tolerance" => {
                    let v = value()?;
                    tolerance = v.parse().map_err(|_| {
                        bad(format!(
                            "--tolerance expects 0 to 255 per channel, got {v:?}"
                        ))
                    })?;
                }
                "--diff" => diff = Some(PathBuf::from(value()?)),
                "--review" => review = Some(PathBuf::from(value()?)),
                _ if arg.starts_with('-') && arg.len() > 1 => {
                    return Err(unknown(arg, IMAGE_COMPARE_OPTIONS.iter().copied()));
                }
                path => paths.push(PathBuf::from(path)),
            }
        }
        let [actual, expected]: [PathBuf; 2] = paths.try_into().map_err(|paths: Vec<_>| {
            bad(format!(
                "keel image compare needs two PNGs, ACTUAL and EXPECTED; got {}",
                paths.len()
            ))
        })?;
        if let Some(path) = &review
            && (path == &actual || path == &expected || Some(path) == diff.as_ref())
        {
            return Err(bad("--review needs a separate output path".to_owned()));
        }
        Ok(Self {
            actual,
            expected,
            region,
            tolerance,
            diff,
            review,
        })
    }
}

/// `keel new PATH`.
#[derive(Debug, Clone, PartialEq)]
pub struct NewArgs {
    pub path: PathBuf,
    /// Package name; defaults to the directory's name.
    pub name: Option<String>,
    /// Keel checkout to depend on; defaults to the one `keel` was built from.
    pub keel: Option<PathBuf>,
    /// Do not make the project a git repository.
    pub no_git: bool,
}

impl NewArgs {
    pub fn parse(args: &[&str]) -> Result<Self, Diagnostic> {
        let (mut path, mut name, mut keel, mut no_git) = (None, None, None, false);
        let mut rest = args.iter().copied();
        while let Some(arg) = rest.next() {
            let mut value = || {
                rest.next()
                    .ok_or_else(|| bad(format!("{arg} needs a value")))
            };
            match arg {
                "--name" => name = Some(value()?.to_owned()),
                "--keel" => keel = Some(PathBuf::from(value()?)),
                "--no-git" => no_git = true,
                _ if arg.starts_with('-') => {
                    return Err(unknown(arg, ["--name", "--keel", "--no-git"]));
                }
                p if path.is_none() => path = Some(PathBuf::from(p)),
                extra => return Err(bad(format!("one project at a time; unexpected {extra:?}"))),
            }
        }
        Ok(Self {
            path: path.ok_or_else(|| bad("keel new needs a directory: keel new PATH"))?,
            name,
            keel,
            no_git,
        })
    }
}

impl VerifyArgs {
    pub fn parse(args: &[&str]) -> Result<Self, Diagnostic> {
        let mut verify = Self::default();
        let mut rest = args.iter().copied();
        while let Some(arg) = rest.next() {
            let mut value = || {
                rest.next()
                    .ok_or_else(|| bad(format!("{arg} needs a value")))
            };
            match arg {
                "--file" => verify.file = Some(value()?.into()),
                "--list" => verify.list = true,
                "--fail-fast" => verify.fail_fast = true,
                "--timeout" => {
                    let v = value()?;
                    verify.timeout = Some(
                        crate::verify::parse_secs(v)
                            .map_err(|err| bad(format!("--timeout: {err}")))?,
                    );
                }
                "-v" | "--verbose" => verify.verbose = true,
                _ if arg.starts_with('-') => {
                    return Err(unknown(arg, VERIFY_OPTIONS.iter().copied()));
                }
                name => verify.checks.push(name.into()),
            }
        }
        Ok(verify)
    }
}

impl BuildArgs {
    pub fn parse(args: &[&str]) -> Result<Self, Diagnostic> {
        let mut build = Self::new();
        let mut rest = args.iter().copied();
        while let Some(arg) = rest.next() {
            if !build.take(arg, &mut rest)? {
                return Err(unknown(arg, BUILD_OPTIONS.iter().copied()));
            }
        }
        build.check()?;
        Ok(build)
    }

    fn new() -> Self {
        Self {
            profile: "wasm-release".into(),
            ..Self::default()
        }
    }

    /// Consumes `arg` (and its value) if it is a build option.
    fn take<'a>(
        &mut self,
        arg: &str,
        rest: &mut impl Iterator<Item = &'a str>,
    ) -> Result<bool, Diagnostic> {
        let mut value = || {
            rest.next()
                .map(str::to_string)
                .ok_or_else(|| bad(format!("{arg} needs a value")))
        };
        match arg {
            "--example" => self.example = Some(value()?),
            "--bin" => self.bin = Some(value()?),
            "-p" | "--package" => self.package = Some(value()?),
            "--features" => self.features = Some(value()?),
            "--no-default-features" => self.no_default_features = true,
            "--profile" => self.profile = value()?,
            "--out" => self.out = Some(value()?.into()),
            "--title" => self.title = Some(value()?),
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn check(&self) -> Result<(), Diagnostic> {
        match (&self.example, &self.bin) {
            (None, None) => Err(conflict("say what to build: --example NAME or --bin NAME")),
            (Some(_), Some(_)) => Err(conflict("--example and --bin are exclusive")),
            _ => Ok(()),
        }
    }

    /// The example or binary name.
    pub fn name(&self) -> &str {
        self.example
            .as_deref()
            .or(self.bin.as_deref())
            .expect("checked when parsing")
    }
}

impl ServeArgs {
    pub fn parse(args: &[&str]) -> Result<Self, Diagnostic> {
        let mut dir = None;
        let mut port = 8000;
        let mut rest = args.iter().copied();
        while let Some(arg) = rest.next() {
            match arg {
                "--port" => {
                    let v = rest.next().ok_or_else(|| bad("--port needs a value"))?;
                    port = v
                        .parse()
                        .map_err(|_| bad(format!("--port: invalid port {v:?}")))?;
                }
                _ if arg.starts_with('-') => return Err(unknown(arg, ["--port"])),
                _ if dir.is_none() => dir = Some(PathBuf::from(arg)),
                _ => {
                    return Err(Diagnostic::new(
                        Code::UNKNOWN_OPTION,
                        format!("unexpected argument {arg:?}"),
                    ));
                }
            }
        }
        Ok(Self {
            dir: dir.ok_or_else(|| {
                conflict("say which build to serve, e.g. target/keel-web/sprites")
            })?,
            port,
        })
    }
}

impl RunArgs {
    pub fn parse(args: &[&str]) -> Result<Self, Diagnostic> {
        let mut run = Self {
            build: BuildArgs::new(),
            skip_build: false,
            frames: 60,
            screenshot: None,
            size: None,
            backend: None,
            settings: Vec::new(),
            fields: None,
            headful: false,
            timeout: Duration::from_secs(60),
            verbose: false,
        };
        let mut rest = args.iter().copied();
        while let Some(arg) = rest.next() {
            if run.build.take(arg, &mut rest)? {
                continue;
            }
            let mut value = || {
                rest.next()
                    .ok_or_else(|| bad(format!("{arg} needs a value")))
            };
            match arg {
                "--skip-build" => run.skip_build = true,
                "--frames" => {
                    let v = value()?;
                    run.frames = v.parse().ok().filter(|&n| n > 0).ok_or_else(|| {
                        bad(format!("--frames: expected a positive number, got {v:?}"))
                    })?;
                }
                "--screenshot" => run.screenshot = Some(value()?.into()),
                "--size" => {
                    let v = value()?;
                    let parsed = v.split_once('x').and_then(|(w, h)| {
                        let size = (w.parse().ok()?, h.parse().ok()?);
                        (size.0 > 0 && size.1 > 0).then_some(size)
                    });
                    run.size =
                        Some(parsed.ok_or_else(|| bad(format!("--size expects WxH, got {v:?}")))?);
                }
                "--backend" => {
                    let v = value()?;
                    if !matches!(v, "webgpu" | "webgl2") {
                        return Err(bad(format!(
                            "--backend: expected webgpu or webgl2, got {v:?}"
                        )));
                    }
                    run.backend = Some(v.into());
                }
                "--setting" => {
                    let v = value()?;
                    let (key, val) = v
                        .split_once('=')
                        .filter(|(key, _)| key.starts_with(|c: char| c.is_ascii_uppercase()))
                        .ok_or_else(|| {
                            bad(format!(
                                "--setting expects KEY=VALUE with an upper-case KEY, got {v:?}"
                            ))
                        })?;
                    run.settings.push((key.into(), val.into()));
                }
                "--fields" => run.fields = Some(value()?.into()),
                "--headful" => run.headful = true,
                "-v" | "--verbose" => run.verbose = true,
                "--timeout" => {
                    let v = value()?;
                    let secs: f64 = v
                        .parse()
                        .ok()
                        .filter(|s: &f64| *s > 0.0 && s.is_finite())
                        .ok_or_else(|| bad(format!("--timeout: expected seconds, got {v:?}")))?;
                    run.timeout = Duration::from_secs_f64(secs);
                }
                _ => {
                    let options = BUILD_OPTIONS.iter().chain(RUN_OPTIONS).copied();
                    return Err(unknown(arg, options));
                }
            }
        }
        run.build.check()?;
        Ok(run)
    }

    /// The page URL query carrying the game's options (see
    /// `keel_app::Config::parse_query`).
    pub fn query(&self) -> String {
        let mut pairs = vec![
            ("frames".to_string(), self.frames.to_string()),
            ("KEEL_REPORT".to_string(), "1".to_string()),
        ];
        // The page does not save the screenshot; any value turns capture on.
        if self.screenshot.is_some() {
            pairs.push(("screenshot".into(), "shot.png".into()));
        }
        if let Some((w, h)) = self.size {
            pairs.push(("size".into(), format!("{w}x{h}")));
        }
        if let Some(backend) = &self.backend {
            pairs.push(("backend".into(), backend.clone()));
        }
        if let Some(fields) = &self.fields {
            pairs.push(("fields".into(), fields.clone()));
        }
        if self.verbose {
            pairs.push(("verbose".into(), String::new()));
        }
        // The page waits on the browser; the CLI enforces the timeout.
        pairs.push(("timeout".into(), self.timeout.as_secs_f64().to_string()));
        pairs.extend(self.settings.iter().cloned());
        let encoded: Vec<String> = pairs
            .iter()
            .map(|(k, v)| match v.as_str() {
                // A flag such as `verbose` has no value.
                "" => encode(k),
                v => format!("{}={}", encode(k), encode(v)),
            })
            .collect();
        format!("?{}", encoded.join("&"))
    }
}

fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_needs_a_target() {
        assert!(BuildArgs::parse(&[]).is_err());
        assert!(BuildArgs::parse(&["--example", "a", "--bin", "b"]).is_err());
        let b = BuildArgs::parse(&["--example", "sprites", "--no-default-features"]).unwrap();
        assert_eq!(b.name(), "sprites");
        assert_eq!(b.profile, "wasm-release");
        assert!(b.no_default_features);
    }

    #[test]
    fn run_builds_the_page_query() {
        let r = RunArgs::parse(&[
            "--example",
            "sprites",
            "--frames",
            "10",
            "--screenshot",
            "a.png",
            "--backend",
            "webgl2",
            "--fields",
            "box,speed",
            "--setting",
            "KEEL_SPRITES=100 000",
            "--timeout",
            "5",
        ])
        .unwrap();
        assert_eq!(
            r.query(),
            "?frames=10&KEEL_REPORT=1&screenshot=shot.png&backend=webgl2&fields=box%2Cspeed\
             &timeout=5&KEEL_SPRITES=100%20000"
        );
    }

    #[test]
    fn run_rejects_bad_options() {
        let bad: [&[&str]; 5] = [
            &["--example", "a", "--frames", "0"],
            &["--example", "a", "--backend", "vulkan"],
            &["--example", "a", "--setting", "lower=1"],
            &["--example", "a", "--size", "10"],
            &["--example", "a", "--bogus"],
        ];
        for args in bad {
            assert!(RunArgs::parse(args).is_err(), "{args:?}");
        }
        let err = RunArgs::parse(&["--example", "a", "--frame", "3"]).unwrap_err();
        assert_eq!(err.code, Code::UNKNOWN_OPTION);
        assert_eq!(
            err.message,
            "unknown option \"--frame\"; did you mean \"--frames\"?"
        );
        assert_eq!(
            RunArgs::parse(&["--example", "a", "--frames", "0"])
                .unwrap_err()
                .code,
            Code::BAD_OPTION_VALUE
        );
        assert_eq!(RunArgs::parse(&[]).unwrap_err().code, Code::OPTION_CONFLICT);
    }

    #[test]
    fn verify_takes_names_and_options() {
        let v =
            VerifyArgs::parse(&["test", "--fail-fast", "fmt", "--timeout", "2.5", "-v"]).unwrap();
        assert_eq!(v.checks, ["test", "fmt"]);
        assert!(v.fail_fast && v.verbose && !v.list);
        assert_eq!(v.timeout, Some(Duration::from_millis(2500)));
        let err = VerifyArgs::parse(&["--fail-fats"]).unwrap_err();
        assert_eq!(err.code, Code::UNKNOWN_OPTION);
        assert!(
            err.message.ends_with("did you mean \"--fail-fast\"?"),
            "{err}"
        );
        assert_eq!(
            VerifyArgs::parse(&["--timeout", "0"]).unwrap_err().code,
            Code::BAD_OPTION_VALUE
        );
        assert_eq!(
            VerifyArgs::parse(&["--file"]).unwrap_err().code,
            Code::BAD_OPTION_VALUE
        );
    }

    #[test]
    fn image_compare_takes_two_paths_and_options() {
        let a = ImageCompareArgs::parse(&[
            "a.png",
            "--region",
            "420,210,120,120",
            "b.png",
            "--tolerance",
            "0",
            "--diff",
            "d.png",
        ])
        .unwrap();
        assert_eq!(
            (a.actual, a.expected, a.tolerance, a.diff),
            ("a.png".into(), "b.png".into(), 0, Some("d.png".into()))
        );
        assert_eq!(a.region.unwrap().to_string(), "420,210,120,120");
        let a = ImageCompareArgs::parse(&["a.png", "b.png"]).unwrap();
        assert_eq!((a.region, a.tolerance, a.diff), (None, 1, None));

        let err = ImageCompareArgs::parse(&["a.png", "b.png", "--tolerence", "2"]).unwrap_err();
        assert_eq!(err.code, Code::UNKNOWN_OPTION);
        assert!(
            err.message.ends_with("did you mean \"--tolerance\"?"),
            "{err}"
        );
        for bad in [
            &["a.png", "b.png", "--region"][..],
            &["a.png", "b.png", "--region", "1,2,3"],
            &["a.png", "b.png", "--region", "1,2,3,-4"],
            &["a.png", "b.png", "--tolerance", "256"],
            &["a.png", "b.png", "--diff"],
            &["a.png"],
            &["a.png", "b.png", "c.png"],
        ] {
            let err = ImageCompareArgs::parse(bad).unwrap_err();
            assert_eq!(err.code, Code::BAD_OPTION_VALUE, "{bad:?}: {err}");
        }
    }

    #[test]
    fn serve_takes_a_dir_and_port() {
        let s = ServeArgs::parse(&["out", "--port", "9000"]).unwrap();
        assert_eq!((s.dir, s.port), (PathBuf::from("out"), 9000));
        assert!(ServeArgs::parse(&[]).is_err());
    }
}
