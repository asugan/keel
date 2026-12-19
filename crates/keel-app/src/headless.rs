//! `--ticks` and `--replay`: run the simulation alone, without a window or
//! GPU. Also the session setup and recording shared with windowed runs.

use std::path::Path;

#[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
mod control;

use keel_core::{Code, Diagnostic, Expectations, Replay, Session, SimConfig, Simulation, State};
#[cfg(not(target_arch = "wasm32"))]
use keel_core::{Scenario, SimError};
use web_time::Instant;

use crate::verbose::{catch, note};
use crate::{CompareReport, Config, Game, ScenarioReport, TickReport};

/// The simulation config for a run: seed and tick rate from `config`, its
/// content revision, plus each setting `S` declares that is set
/// (environment variable natively, URL query parameter in a browser; see
/// [`crate::setting`]). This is the base before native `--balance` overrides.
pub fn sim_config<S: Simulation>(config: &Config) -> SimConfig {
    let mut sim = SimConfig::new(config.seed).with_tick_hz(config.update_hz);
    if let Some(content) = &config.content {
        sim = sim.with_content(content.clone());
    }
    for name in S::SETTINGS {
        if let Some(value) = crate::setting(name) {
            sim = sim.with_setting(*name, value);
        }
    }
    sim
}

/// What a run starts from.
pub(crate) struct Start<S> {
    pub session: Session<S>,
    /// How long the replay or scenario lasts, if the run plays one.
    pub length: Option<u64>,
    /// The scenario's expectations, if the run plays one.
    pub expectations: Option<Expectations>,
}

/// The session a run starts with: from `config.scenario` or
/// `config.replay` (whose content revision must match `config.content`),
/// otherwise new from [`sim_config`].
pub(crate) fn start_session<S: Simulation>(config: &Config) -> Result<Start<S>, Diagnostic> {
    // Browsers have no files (`Config::parse_query` refuses the options):
    // leave replays and scenarios out of the web build.
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(path) = &config.scenario {
            return start_scenario(path, &read(path, "scenario")?, config, config.seed_given);
        }
        if let Some(path) = &config.replay {
            return start_replay(path, &read(path, "replay")?, config);
        }
    }
    let fail = |err: keel_core::SimError| Diagnostic::from(err).context("simulation setup failed");
    #[cfg(not(target_arch = "wasm32"))]
    let session = crate::balance::load::<S, _>(config, Session::new, fail)?;
    #[cfg(target_arch = "wasm32")]
    let session = Session::new(sim_config::<S>(config)).map_err(fail)?;
    Ok(Start {
        session,
        length: None,
        expectations: None,
    })
}

/// The baseline of `--compare`, if it is set. Never in a browser.
fn start_compare<S: Simulation>(config: &Config) -> Result<Option<Session<S>>, Diagnostic> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(path) = &config.compare {
        return start_baseline(path, config).map(Some);
    }
    let _ = config;
    Ok(None)
}

#[cfg(not(target_arch = "wasm32"))]
/// The run `--compare` checks against: a replay or a scenario, told apart
/// by their first line. `--seed` does not override its seed.
fn start_baseline<S: Simulation>(path: &Path, config: &Config) -> Result<Session<S>, Diagnostic> {
    let text = read(path, "--compare file")?;
    let first = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'));
    let start = if first.is_some_and(|l| l.starts_with("keel-scenario")) {
        start_scenario(path, &text, config, false)
    } else {
        start_replay(path, &text, config)
    };
    start
        .map(|start| start.session)
        .map_err(|err| err.context("--compare"))
}

#[cfg(not(target_arch = "wasm32"))]
fn read(path: &Path, what: &str) -> Result<String, Diagnostic> {
    std::fs::read_to_string(path).map_err(|err| {
        Diagnostic::new(
            Code::READ_FAILED,
            format!("could not read {what} {}: {err}", path.display()),
        )
    })
}

/// `err` with the file and, when one is to blame, the line in front:
/// `walk.scenario:9: expected x = 3 at tick 60, got 2`.
fn in_file(path: &Path, text: Option<&str>, err: &keel_core::SimError) -> Diagnostic {
    let line = match text {
        Some(text) => keel_core::replay::locate(text, err),
        None => err.line(),
    };
    let at = line.map_or_else(String::new, |line| format!(":{line}"));
    Diagnostic::new(
        err.code(),
        format!("{}{at}: {}", path.display(), err.detail()),
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn start_replay<S: Simulation>(
    path: &Path,
    text: &str,
    config: &Config,
) -> Result<Start<S>, Diagnostic> {
    let fail = |err| in_file(path, Some(text), &err);
    let replay: Replay = text.parse().map_err(fail)?;
    replay
        .check_content(config.content.as_deref())
        .and_then(|()| Session::from_replay(&replay))
        .map(|session| Start {
            session,
            length: Some(replay.ticks),
            expectations: None,
        })
        .map_err(fail)
}

#[cfg(not(target_arch = "wasm32"))]
fn start_scenario<S: Simulation>(
    path: &Path,
    text: &str,
    config: &Config,
    override_seed: bool,
) -> Result<Start<S>, Diagnostic> {
    let fail = |err: SimError| in_file(path, Some(text), &err);
    let mut scenario: Scenario = text.parse().map_err(fail)?;
    if override_seed {
        scenario.seed = Some(config.seed);
    }
    let (session, expectations) =
        crate::balance::load::<S, _>(config, |base| scenario.start::<S>(&base), fail)?;
    Ok(Start {
        session,
        length: Some(scenario.ticks),
        expectations: Some(expectations),
    })
}

/// Writes a replay file, creating missing parent directories.
pub(crate) fn save_replay(replay: &Replay, path: &Path) -> Result<(), Diagnostic> {
    let write = || {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, replay.to_string())
    };
    write().map_err(|err| {
        Diagnostic::new(
            Code::WRITE_FAILED,
            format!("could not write replay {}: {err}", path.display()),
        )
    })
}

/// The end of a run: the selected state fields (`config.fields`) and why
/// the run failed, if a replay checkpoint did not match or a field pattern
/// matches nothing.
pub(crate) fn finish<S: Simulation>(
    session: &Session<S>,
    config: &Config,
) -> (Option<State>, Option<Diagnostic>) {
    let mut error = session.divergence().map(|divergence| {
        let message = if let Some(path) = &config.scenario {
            format!(
                "{}: {divergence}. If the change is intended, update or delete the \
                 scenario's check lines",
                path.display()
            )
        } else {
            let path = config
                .replay
                .as_ref()
                .map_or_else(|| "the replay".into(), |p| p.display().to_string());
            format!(
                "{path}: {divergence}. If the change is intended, record the replay \
                 again: --replay {path} --record PATH"
            )
        };
        Diagnostic::new(Code::DIVERGED, message)
    });
    let state = if config.fields.is_empty() {
        None
    } else {
        match session.fields(&config.fields) {
            Ok(state) => Some(state),
            Err(err) => {
                error.get_or_insert(Diagnostic::from(err).context("--fields"));
                None
            }
        }
    };
    (state, error)
}

/// What a run plays: `ticks`, `replay PATH` or `scenario PATH`.
fn what(config: &Config) -> String {
    match (&config.scenario, &config.replay) {
        (Some(path), _) => format!("scenario {}", path.display()),
        (None, Some(path)) => format!("replay {}", path.display()),
        (None, None) => "ticks".into(),
    }
}

/// `seed 7, 60 Hz, content none, settings A=1 B=2`.
pub(crate) fn describe(sim: &SimConfig) -> String {
    let settings: Vec<String> = sim.settings().map(|(k, v)| format!("{k}={v}")).collect();
    format!(
        "seed {}, {} Hz, content {}, settings {}",
        sim.seed,
        sim.tick_hz,
        sim.content().unwrap_or("none"),
        if settings.is_empty() {
            "none".into()
        } else {
            settings.join(" ")
        }
    )
}

/// The diagnostic for a panic in the simulation.
/// `when` is e.g. `in tick 37`.
fn panicked(message: &str, when: impl std::fmt::Display) -> Diagnostic {
    Diagnostic::new(
        Code::PANICKED,
        format!("simulation panicked {when}: {message}"),
    )
}

/// Runs `S` as fast as possible, with no window or GPU, and reports: exactly
/// `config.ticks` ticks without input, a replay file played back
/// (`config.replay`, for its length unless `config.ticks` is set) or a
/// scenario file with its expectations checked (`config.scenario`). With
/// `config.compare` a replay or scenario runs alongside and the report
/// names the first tick where their states differ. With `config.record`
/// the run is saved as a replay file at the end.
///
/// Fails (in [`TickReport::error`]) if the simulation, replay or scenario
/// cannot be set up, an expectation does not hold, a replay checkpoint does
/// not match, the simulation panics (natively; the run stops at that tick
/// and still records), `config.timeout` passes first or the replay cannot be
/// written. A difference found by `config.compare` is not a failure.
///
/// With `config.json` the report is also printed to stdout as one JSON line
/// (in a browser: logged and passed to `window.keelReport`).
pub fn run_ticks<S: Simulation>(config: &Config) -> TickReport {
    run_with::<S>(config, |_, _| {})
}

/// [`run_ticks`] for a game, plus `config.screenshot`: once the ticks have
/// run (and unless the simulation panicked), `G` draws that state once,
/// offscreen, at `config.width` × `config.height` pixels, and the image is
/// saved as a PNG. Needs a GPU, not a display. The frame has `alpha` 1, so
/// `Frame::lerp` gives the current state. The report adds `screenshot` and
/// `adapter`; a failure to draw or save is the run's error unless it
/// already failed. [`crate::launch`] runs this for `--ticks`, `--scenario`
/// and headless `--replay`.
pub fn run_headless<G: Game>(config: &Config) -> TickReport {
    run_with::<G::Sim>(config, |session, report| {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = &config.screenshot {
            let shot =
                crate::verbose::catch(|| crate::offscreen::screenshot::<G>(session, config, path))
                    .unwrap_or_else(|panic| {
                        Err(Diagnostic::new(
                            Code::PANICKED,
                            format!("the game panicked while drawing the screenshot: {panic}"),
                        ))
                    });
            match shot {
                Ok((adapter, layout)) => {
                    if let Some(err) = layout {
                        report.error.get_or_insert(err);
                    }
                    note(config, || {
                        format!("screenshot {} on {adapter}", path.display())
                    });
                    report.screenshot = Some(path.clone());
                    report.adapter = Some(adapter);
                }
                Err(err) => {
                    report.error.get_or_insert(err);
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (session, report);
    })
}

/// [`run_ticks`] with `after` called on the finished session, before the
/// report is printed. Not called if the simulation panicked.
fn run_with<S: Simulation>(
    config: &Config,
    after: impl FnOnce(&Session<S>, &mut TickReport),
) -> TickReport {
    let started = Instant::now();
    let mut report = TickReport {
        seed: config.seed,
        tick_hz: config.update_hz,
        content: config.content.clone(),
        settings: Vec::new(),
        ticks: 0,
        inputs: 0,
        sim_seconds: 0.0,
        elapsed_ms: 0.0,
        checkpoint: None,
        checks: 0,
        diverged_at: None,
        state: None,
        replay: config.replay.clone(),
        record: None,
        scenario: None,
        compare: None,
        screenshot: None,
        adapter: None,
        error: None,
    };
    let start = catch(|| {
        start_session::<S>(config).and_then(|start| Ok((start, start_compare::<S>(config)?)))
    })
    .unwrap_or_else(|panic| Err(panicked(&panic, "during setup")));
    match start {
        Err(err) => report.error = Some(err),
        Ok((start, baseline)) => play(config, start, baseline, &mut report, started, after),
    }
    report.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    note(config, || {
        let checkpoint = report
            .checkpoint
            .map_or_else(|| "none".into(), |c| c.to_string());
        format!(
            "ran {} ticks in {:.3} ms, checkpoint {checkpoint}, {}",
            report.ticks,
            report.elapsed_ms,
            report
                .error
                .as_ref()
                .map_or_else(|| "ok".into(), |e| format!("failed: {}", e.code))
        )
    });
    if config.json {
        #[cfg(not(target_arch = "wasm32"))]
        println!("{}", report.to_json());
        #[cfg(target_arch = "wasm32")]
        crate::web::report(&report.to_json(), None);
    }
    report
}

/// Steps a started run to its end and fills in `report`.
fn play<S: Simulation>(
    config: &Config,
    start: Start<S>,
    mut baseline: Option<Session<S>>,
    report: &mut TickReport,
    started: Instant,
    after: impl FnOnce(&Session<S>, &mut TickReport),
) {
    let Start {
        mut session,
        length,
        mut expectations,
    } = start;
    let wanted = config.ticks.or(length).unwrap_or(0);
    note(config, || {
        format!(
            "{}: {}, {wanted} ticks",
            what(config),
            describe(session.config())
        )
    });
    let scenario_path = config.scenario.as_deref().unwrap_or(Path::new(""));
    let mut samples = Vec::new();
    let mut sample_error = None;
    if config.at.len() > 64 || config.at.iter().any(|&t| t > wanted) {
        report.error = Some(Diagnostic::new(
            Code::BAD_OPTION_VALUE,
            format!("--at accepts up to 64 ticks in 0..={wanted}"),
        ));
        return;
    }
    let mut ticks = config.at.clone();
    ticks.sort_unstable();
    ticks.dedup();
    let mut pending = ticks.into_iter().peekable();
    let mut difference = baseline.as_ref().and_then(|b| session.difference(b));
    let stepped = catch(|| {
        #[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
        if config.control {
            report.error = control::run(config, &mut session, report, started).err();
            return;
        }
        loop {
            if pending.next_if_eq(&session.tick()).is_some() {
                match session.fields(&config.fields) {
                    Ok(state) => samples.push((session.tick(), state)),
                    Err(err) => {
                        sample_error.get_or_insert_with(|| {
                            Diagnostic::from(err).context(format!("--at tick {}", session.tick()))
                        });
                    }
                }
            }
            if session.tick() >= wanted {
                break;
            }
            session.step();
            if let Some(expectations) = &mut expectations
                && let Err(err) = expectations.check(&session)
            {
                report.error = Some(in_file(scenario_path, None, &err));
                break;
            }
            if difference.is_none()
                && let Some(baseline) = &mut baseline
            {
                baseline.step();
                difference = session.difference(baseline);
            }
            if config.timeout.is_some_and(|t| started.elapsed() >= t) {
                report.error = Some(Diagnostic::new(
                    Code::TIMED_OUT,
                    format!(
                        "timed out after {:.1} s with {}/{wanted} ticks run",
                        started.elapsed().as_secs_f64(),
                        session.tick()
                    ),
                ));
                break;
            }
        }
    });
    let sane = match stepped {
        Ok(()) => true,
        Err(panic) => {
            report.error = Some(panicked(&panic, format_args!("in tick {}", session.tick())));
            false
        }
    };
    if let (Some(expectations), Some(path)) = (&expectations, &config.scenario) {
        if let Err(err) = expectations.result() {
            report.error.get_or_insert(in_file(path, None, &err));
        }
        for failure in expectations.failures() {
            note(config, || {
                format!("{}:{}: {}", path.display(), failure.line, failure.detail())
            });
        }
        let failures: Vec<String> = expectations
            .failures()
            .iter()
            .map(ToString::to_string)
            .collect();
        report.scenario = Some(ScenarioReport {
            path: path.clone(),
            expects: expectations.len() as u64,
            passed: expectations.passed() as u64,
            failed_at: expectations.failed_at(),
            failures,
            samples,
        });
    }
    if let Some(path) = &config.compare {
        note(config, || match &difference {
            Some(d) => format!("--compare {}: {d}", path.display()),
            None => format!("--compare {}: no difference", path.display()),
        });
        report.compare = Some(CompareReport {
            path: path.clone(),
            difference,
        });
    }
    // A missing sampled field must not mask an expectation failure.
    report.error = report.error.take().or(sample_error);
    // After a panic the state may be half-updated, so it is not read. The
    // recording then includes the tick that panicked and reproduces it.
    let replay = if sane {
        let ended = catch(|| {
            let (state, error) = finish(&session, config);
            report.state = state;
            report.checkpoint = Some(session.checkpoint());
            (error, config.record.is_some().then(|| session.replay()))
        });
        match ended {
            Ok((error, replay)) => {
                if let Some(err) = error {
                    report.error.get_or_insert(err);
                }
                replay
            }
            Err(panic) => {
                let when = format!("reading its state after tick {}", session.tick());
                report.error = Some(panicked(&panic, when));
                None
            }
        }
    } else {
        config
            .record
            .is_some()
            .then(|| session.replay_of_unfinished_tick())
    };
    if let (Some(replay), Some(path)) = (replay, &config.record) {
        match save_replay(&replay, path) {
            Ok(()) => report.record = Some(path.clone()),
            Err(err) => {
                report.error.get_or_insert(err);
            }
        }
    }
    report.checks = session.checkpoints_matched();
    report.diverged_at = session.divergence().map(|d| d.tick);
    note(config, || {
        let diverged = report
            .diverged_at
            .map_or_else(String::new, |t| format!(", diverged at {t}"));
        format!("{} checkpoints matched{diverged}", report.checks)
    });
    progress(&session, report);
    if sane {
        after(&session, report);
    }
}

fn progress<S: Simulation>(session: &Session<S>, report: &mut TickReport) {
    let sim = session.config();
    report.seed = sim.seed;
    report.tick_hz = sim.tick_hz;
    report.content = sim.content().map(String::from);
    report.settings = sim
        .settings()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    report.ticks = session.tick();
    report.inputs = session.inputs_applied() as u64;
    report.sim_seconds = session.time();
}
