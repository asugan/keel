//! `--ticks` and `--replay`: run the simulation alone, without a window or
//! GPU. Also the session setup and recording shared with windowed runs.

use std::path::Path;

use keel_core::{Expectations, Replay, Session, SimConfig, Simulation, State};
#[cfg(not(target_arch = "wasm32"))]
use keel_core::{Scenario, SimError};
use web_time::Instant;

use crate::{CompareReport, Config, ScenarioReport, TickReport};

/// The simulation config for a run: seed and tick rate from `config`, its
/// content revision, plus each setting `S` declares that is set
/// (environment variable natively, URL query parameter in a browser; see
/// [`crate::setting`]).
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
pub(crate) fn start_session<S: Simulation>(config: &Config) -> Result<Start<S>, String> {
    // Browsers have no files (`Config::parse_query` refuses the option):
    // leave scenarios out of the web build.
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(path) = &config.scenario {
        return start_scenario(path, &read(path, "scenario")?, config, config.seed_given);
    }
    if let Some(path) = &config.replay {
        return start_replay(path, &read(path, "replay")?, config);
    }
    let session = Session::new(sim_config::<S>(config))
        .map_err(|err| format!("simulation setup failed: {err}"))?;
    Ok(Start {
        session,
        length: None,
        expectations: None,
    })
}

/// The baseline of `--compare`, if it is set. Never in a browser.
fn start_compare<S: Simulation>(config: &Config) -> Result<Option<Session<S>>, String> {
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
fn start_baseline<S: Simulation>(path: &Path, config: &Config) -> Result<Session<S>, String> {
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
        .map_err(|err| format!("--compare: {err}"))
}

fn read(path: &Path, what: &str) -> Result<String, String> {
    std::fs::read_to_string(path)
        .map_err(|err| format!("could not read {what} {}: {err}", path.display()))
}

fn start_replay<S: Simulation>(
    path: &Path,
    text: &str,
    config: &Config,
) -> Result<Start<S>, String> {
    let shown = path.display();
    let replay: Replay = text
        .parse()
        .map_err(|err| format!("replay {shown}: {err}"))?;
    replay
        .check_content(config.content.as_deref())
        .and_then(|()| Session::from_replay(&replay))
        .map(|session| Start {
            session,
            length: Some(replay.ticks),
            expectations: None,
        })
        .map_err(|err| format!("replay {shown}: {err}"))
}

#[cfg(not(target_arch = "wasm32"))]
fn start_scenario<S: Simulation>(
    path: &Path,
    text: &str,
    config: &Config,
    override_seed: bool,
) -> Result<Start<S>, String> {
    let shown = path.display();
    let fail = |err: SimError| format!("scenario {shown}: {err}");
    let mut scenario: Scenario = text.parse().map_err(fail)?;
    if override_seed {
        scenario.seed = Some(config.seed);
    }
    let (session, expectations) = scenario
        .start::<S>(&sim_config::<S>(config))
        .map_err(fail)?;
    Ok(Start {
        session,
        length: Some(scenario.ticks),
        expectations: Some(expectations),
    })
}

/// Writes the session so far as a replay file, creating missing parent
/// directories.
pub(crate) fn save_replay<S: Simulation>(session: &Session<S>, path: &Path) -> Result<(), String> {
    let write = || {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, session.replay().to_string())
    };
    write().map_err(|err| format!("could not write replay {}: {err}", path.display()))
}

/// The end of a run: the selected state fields (`config.fields`) and why
/// the run failed, if a replay checkpoint did not match or a field pattern
/// matches nothing.
pub(crate) fn finish<S: Simulation>(
    session: &Session<S>,
    config: &Config,
) -> (Option<State>, Option<String>) {
    let mut error = session.divergence().map(|divergence| {
        if let Some(path) = &config.scenario {
            return format!(
                "scenario {}: {divergence}. If the change is intended, update or delete \
                 the scenario's check lines",
                path.display()
            );
        }
        let path = config
            .replay
            .as_ref()
            .map_or_else(|| "the replay".into(), |p| p.display().to_string());
        format!(
            "replay {path}: {divergence}. If the change is intended, record the replay \
             again: --replay {path} --record PATH"
        )
    });
    let state = if config.fields.is_empty() {
        None
    } else {
        match session.fields(&config.fields) {
            Ok(state) => Some(state),
            Err(err) => {
                error.get_or_insert(format!("--fields: {err}"));
                None
            }
        }
    };
    (state, error)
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
/// not match, `config.timeout` passes first or the replay cannot be
/// written. A difference found by `config.compare` is not a failure.
///
/// With `config.json` the report is also printed to stdout as one JSON line
/// (in a browser: logged and passed to `window.keelReport`).
pub fn run_ticks<S: Simulation>(config: &Config) -> TickReport {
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
        error: None,
    };
    let start =
        start_session::<S>(config).and_then(|start| Ok((start, start_compare::<S>(config)?)));
    match start {
        Err(err) => report.error = Some(err),
        Ok((start, mut baseline)) => {
            let Start {
                mut session,
                length,
                mut expectations,
            } = start;
            let mut difference = baseline.as_ref().and_then(|b| session.difference(b));
            let wanted = config.ticks.or(length).unwrap_or(0);
            let scenario_path = || {
                config
                    .scenario
                    .as_ref()
                    .map_or_else(String::new, |p| p.display().to_string())
            };
            while session.tick() < wanted {
                session.step();
                if let Some(expectations) = &mut expectations
                    && let Err(err) = expectations.check(&session)
                {
                    report.error = Some(format!("scenario {}: {err}", scenario_path()));
                    break;
                }
                if difference.is_none()
                    && let Some(baseline) = &mut baseline
                {
                    baseline.step();
                    difference = session.difference(baseline);
                }
                if config.timeout.is_some_and(|t| started.elapsed() >= t) {
                    report.error = Some(format!(
                        "timed out after {:.1} s with {}/{wanted} ticks run",
                        started.elapsed().as_secs_f64(),
                        session.tick()
                    ));
                    break;
                }
            }
            if let (Some(expectations), Some(path)) = (&expectations, &config.scenario) {
                if let Err(err) = expectations.result() {
                    report
                        .error
                        .get_or_insert(format!("scenario {}: {err}", path.display()));
                }
                report.scenario = Some(ScenarioReport {
                    path: path.clone(),
                    expects: expectations.len() as u64,
                    passed: expectations.passed() as u64,
                    failed_at: expectations.failed_at(),
                    failures: expectations
                        .failures()
                        .iter()
                        .map(ToString::to_string)
                        .collect(),
                });
            }
            if let Some(path) = &config.compare {
                report.compare = Some(CompareReport {
                    path: path.clone(),
                    difference,
                });
            }
            let (state, error) = finish(&session, config);
            if let Some(err) = error {
                report.error.get_or_insert(err);
            }
            report.state = state;
            report.checkpoint = Some(session.checkpoint());
            report.checks = session.checkpoints_matched();
            report.diverged_at = session.divergence().map(|d| d.tick);
            if let Some(path) = &config.record {
                match save_replay(&session, path) {
                    Ok(()) => report.record = Some(path.clone()),
                    Err(err) => {
                        report.error.get_or_insert(err);
                    }
                }
            }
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
    }
    report.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    if config.json {
        #[cfg(not(target_arch = "wasm32"))]
        println!("{}", report.to_json());
        #[cfg(target_arch = "wasm32")]
        crate::web::report(&report.to_json(), None);
    }
    report
}
