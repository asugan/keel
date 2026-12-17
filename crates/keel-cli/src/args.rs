//! Hand-rolled option parsing: few options, no dependency.

use std::path::PathBuf;
use std::time::Duration;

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
}

impl BuildArgs {
    pub fn parse(args: &[&str]) -> Result<Self, String> {
        let mut build = Self::new();
        let mut rest = args.iter().copied();
        while let Some(arg) = rest.next() {
            if !build.take(arg, &mut rest)? {
                return Err(format!("unknown option {arg:?}"));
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
    ) -> Result<bool, String> {
        let mut value = || {
            rest.next()
                .map(str::to_string)
                .ok_or_else(|| format!("{arg} needs a value"))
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

    fn check(&self) -> Result<(), String> {
        match (&self.example, &self.bin) {
            (None, None) => Err("say what to build: --example NAME or --bin NAME".into()),
            (Some(_), Some(_)) => Err("--example and --bin are exclusive".into()),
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
    pub fn parse(args: &[&str]) -> Result<Self, String> {
        let mut dir = None;
        let mut port = 8000;
        let mut rest = args.iter().copied();
        while let Some(arg) = rest.next() {
            match arg {
                "--port" => {
                    let v = rest.next().ok_or("--port needs a value")?;
                    port = v
                        .parse()
                        .map_err(|_| format!("--port: invalid port {v:?}"))?;
                }
                _ if arg.starts_with('-') => return Err(format!("unknown option {arg:?}")),
                _ if dir.is_none() => dir = Some(PathBuf::from(arg)),
                _ => return Err(format!("unexpected argument {arg:?}")),
            }
        }
        Ok(Self {
            dir: dir.ok_or("say which build to serve, e.g. target/keel-web/sprites")?,
            port,
        })
    }
}

impl RunArgs {
    pub fn parse(args: &[&str]) -> Result<Self, String> {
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
        };
        let mut rest = args.iter().copied();
        while let Some(arg) = rest.next() {
            if run.build.take(arg, &mut rest)? {
                continue;
            }
            let mut value = || rest.next().ok_or_else(|| format!("{arg} needs a value"));
            match arg {
                "--skip-build" => run.skip_build = true,
                "--frames" => {
                    let v = value()?;
                    run.frames = v.parse().ok().filter(|&n| n > 0).ok_or_else(|| {
                        format!("--frames: expected a positive number, got {v:?}")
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
                        Some(parsed.ok_or_else(|| format!("--size expects WxH, got {v:?}"))?);
                }
                "--backend" => {
                    let v = value()?;
                    if !matches!(v, "webgpu" | "webgl2") {
                        return Err(format!("--backend: expected webgpu or webgl2, got {v:?}"));
                    }
                    run.backend = Some(v.into());
                }
                "--setting" => {
                    let v = value()?;
                    let (key, val) = v
                        .split_once('=')
                        .filter(|(key, _)| key.starts_with(|c: char| c.is_ascii_uppercase()))
                        .ok_or_else(|| {
                            format!("--setting expects KEY=VALUE with an upper-case KEY, got {v:?}")
                        })?;
                    run.settings.push((key.into(), val.into()));
                }
                "--fields" => run.fields = Some(value()?.into()),
                "--headful" => run.headful = true,
                "--timeout" => {
                    let v = value()?;
                    let secs: f64 = v
                        .parse()
                        .ok()
                        .filter(|s: &f64| *s > 0.0 && s.is_finite())
                        .ok_or_else(|| format!("--timeout: expected seconds, got {v:?}"))?;
                    run.timeout = Duration::from_secs_f64(secs);
                }
                _ => return Err(format!("unknown option {arg:?}")),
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
        // The page waits on the browser; the CLI enforces the timeout.
        pairs.push(("timeout".into(), self.timeout.as_secs_f64().to_string()));
        pairs.extend(self.settings.iter().cloned());
        let encoded: Vec<String> = pairs
            .iter()
            .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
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
    }

    #[test]
    fn serve_takes_a_dir_and_port() {
        let s = ServeArgs::parse(&["out", "--port", "9000"]).unwrap();
        assert_eq!((s.dir, s.port), (PathBuf::from("out"), 9000));
        assert!(ServeArgs::parse(&[]).is_err());
    }
}
