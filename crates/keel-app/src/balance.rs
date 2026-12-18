//! Native balance overrides. Build a candidate in isolation before swapping it in.
use crate::{
    Config, sim_config,
    verbose::{catch, note},
};
use keel_core::{Code, Diagnostic, Session, SimConfig, SimError, Simulation};
use std::{
    collections::BTreeMap,
    path::Path,
    time::{Duration, Instant},
};

fn read(path: &Path) -> Result<String, Diagnostic> {
    std::fs::read_to_string(path)
        .map_err(|e| Diagnostic::new(Code::READ_FAILED, format!("{}: {e}", path.display())))
}

pub(crate) fn load<S: Simulation, T>(
    config: &Config,
    build: impl FnOnce(SimConfig) -> Result<T, SimError>,
    fail: impl FnOnce(SimError) -> Diagnostic,
) -> Result<T, Diagnostic> {
    let base = sim_config::<S>(config);
    match &config.balance {
        Some(path) => apply(path, &read(path)?, base, build, fail),
        None => build(base).map_err(fail),
    }
}

fn apply<T>(
    path: &Path,
    text: &str,
    mut base: SimConfig,
    build: impl FnOnce(SimConfig) -> Result<T, SimError>,
    fail: impl FnOnce(SimError) -> Diagnostic,
) -> Result<T, Diagnostic> {
    // Editors can truncate a file before writing its replacement.
    if text.trim().is_empty() {
        return Err(Diagnostic::new(
            Code::BAD_BALANCE,
            format!(
                "{}:1: empty balance file; use a comment to reset defaults",
                path.display()
            ),
        ));
    }
    let mut lines = BTreeMap::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = |msg: &str| {
            Diagnostic::new(
                Code::BAD_BALANCE,
                format!("{}:{}: {msg}", path.display(), i + 1),
            )
        };
        let (name, value) = line
            .split_once('=')
            .map(|(k, v)| (k.trim(), v.trim()))
            .filter(|(k, v)| !k.is_empty() && !k.contains(char::is_whitespace) && !v.is_empty())
            .ok_or_else(|| bad("expected NAME=VALUE"))?;
        if lines.insert(name, i + 1).is_some() {
            return Err(bad(&format!("setting {name} is set twice")));
        }
        base = base.with_setting(name, value);
    }
    build(base).map_err(|err| {
        if let SimError::BadSetting { name, .. } | SimError::UndeclaredSetting { name, .. } = &err
            && let Some(line) = lines.get(name.as_str())
        {
            return Diagnostic::new(
                err.code(),
                format!("{}:{line}: {}", path.display(), err.detail()),
            );
        }
        fail(err)
    })
}

#[derive(Default)]
pub(crate) struct Watch {
    last: Option<Instant>,
    seen: Option<Result<String, Diagnostic>>,
}

impl Watch {
    pub(crate) fn poll<S: Simulation>(&mut self, config: &Config, session: &mut Session<S>) {
        let Some(path) = &config.balance else { return };
        if self
            .last
            .is_some_and(|t| t.elapsed() < Duration::from_millis(50))
        {
            return;
        }
        let start = Instant::now();
        self.last = Some(start);
        let file = read(path);
        if self.seen.as_ref() == Some(&file) {
            return;
        }
        self.seen = Some(file.clone());
        let result = file.and_then(|text| {
            catch(|| {
                apply(
                    path,
                    &text,
                    sim_config::<S>(config),
                    |candidate| {
                        if &candidate == session.config() {
                            Ok(None)
                        } else {
                            session.resimulate(candidate).map(Some)
                        }
                    },
                    Diagnostic::from,
                )
            })
            .unwrap_or_else(|msg| {
                Err(Diagnostic::new(
                    Code::PANICKED,
                    format!("{}: {msg}", path.display()),
                ))
            })
        });
        match result {
            Ok(Some(next)) => {
                *session = next;
                note(config, || {
                    format!(
                        "reloaded {} at tick {} in {:.2} ms",
                        path.display(),
                        session.tick(),
                        start.elapsed().as_secs_f64() * 1000.0
                    )
                });
            }
            Ok(None) => (),
            Err(err) => eprintln!("{}; keeping previous settings", err.line()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keel_core::{Inspector, Setup, Tick};

    struct Walk {
        speed: i32,
        x: i32,
    }
    impl Simulation for Walk {
        const ACTIONS: &'static [&'static str] = &["go"];
        const SETTINGS: &'static [&'static str] = &["WALK_SPEED"];
        fn new(setup: &mut Setup<'_>) -> Self {
            Self {
                speed: setup.setting_checked("WALK_SPEED", 1, "positive integer", |v| *v > 0),
                x: 0,
            }
        }
        fn step(&mut self, tick: &mut Tick<'_>) {
            if tick.input.held("go") {
                self.x += self.speed;
            }
        }
        fn inspect(&self, s: &mut Inspector<'_>) {
            s.field("x", self.x);
            s.field("speed", self.speed);
        }
    }

    #[test]
    fn live_edits_are_atomic_and_replayable() {
        let path = std::env::temp_dir().join(format!("keel-{}.balance", std::process::id()));
        let mut config = Config::new("test");
        config.balance = Some(path.clone());
        std::fs::write(&path, "# test\nWALK_SPEED = 2").unwrap();
        let mut session = crate::headless::start_session::<Walk>(&config)
            .unwrap()
            .session;
        session.press("go").unwrap();
        session.run(61);
        session.release("go").unwrap();
        let mut watch = Watch::default();
        for (text, code) in [
            ("WALK_SPEED=0", Code::BAD_SETTING),
            ("WALK_SPEED=x", Code::BAD_SETTING),
            ("WALK_SPED=3", Code::UNDECLARED_SETTING),
            ("WALK_SPEED=4\nWALK_SPEED=3", Code::BAD_BALANCE),
            ("WALK_SPEED", Code::BAD_BALANCE),
            ("", Code::BAD_BALANCE),
        ] {
            std::fs::write(&path, text).unwrap();
            let err = crate::headless::start_session::<Walk>(&config)
                .err()
                .unwrap();
            assert_eq!(err.code, code);
            assert!(
                err.line()
                    .contains(if text.contains('\n') { ":2:" } else { ":1:" })
            );
            watch.last = None;
            watch.poll(&config, &mut session);
            assert_eq!(session.sim().x, 122);
        }
        std::fs::remove_file(&path).unwrap();
        watch.last = None;
        watch.poll(&config, &mut session);
        assert_eq!(session.sim().speed, 2);
        std::fs::write(&path, "WALK_SPEED=3").unwrap();
        watch.last = None;
        watch.poll(&config, &mut session);
        std::fs::remove_file(path).unwrap();
        session.step();
        assert_eq!(session.tick(), 62);
        assert_eq!(session.sim().x, 183);
        let replayed = session.replay().run::<Walk>().unwrap();
        assert!(replayed.divergence().is_none());
        assert_eq!(replayed.sim().x, 183);
    }
}
