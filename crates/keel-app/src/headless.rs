//! `--ticks` and `--replay`: run the simulation alone, without a window or
//! GPU. Also the session setup and recording shared with windowed runs.

use std::path::Path;

use keel_core::{Replay, Session, SimConfig, Simulation, State};
use web_time::Instant;

use crate::{Config, TickReport};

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

/// The session a run starts with, and the replay's length when there is
/// one: played back from `config.replay` (whose content revision must
/// match `config.content`), otherwise new from [`sim_config`].
pub(crate) fn start_session<S: Simulation>(
    config: &Config,
) -> Result<(Session<S>, Option<u64>), String> {
    let Some(path) = &config.replay else {
        let session = Session::new(sim_config::<S>(config))
            .map_err(|err| format!("simulation setup failed: {err}"))?;
        return Ok((session, None));
    };
    let shown = path.display();
    let text = std::fs::read_to_string(path)
        .map_err(|err| format!("could not read replay {shown}: {err}"))?;
    let replay: Replay = text
        .parse()
        .map_err(|err| format!("replay {shown}: {err}"))?;
    replay
        .check_content(config.content.as_deref())
        .and_then(|()| Session::from_replay(&replay))
        .map(|session| (session, Some(replay.ticks)))
        .map_err(|err| format!("replay {shown}: {err}"))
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
/// `config.ticks` ticks without input, or a replay file played back
/// (`config.replay`, for its length unless `config.ticks` is set). With
/// `config.record` the run is saved as a replay file at the end.
///
/// Fails (in [`TickReport::error`]) if the simulation or replay cannot be
/// set up, `config.timeout` passes first or the replay cannot be written.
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
        error: None,
    };
    match start_session::<S>(config) {
        Err(err) => report.error = Some(err),
        Ok((mut session, replay_ticks)) => {
            let wanted = config.ticks.or(replay_ticks).unwrap_or(0);
            while session.tick() < wanted {
                session.step();
                if config.timeout.is_some_and(|t| started.elapsed() >= t) {
                    report.error = Some(format!(
                        "timed out after {:.1} s with {}/{wanted} ticks run",
                        started.elapsed().as_secs_f64(),
                        session.tick()
                    ));
                    break;
                }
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
