//! `--ticks`: run the simulation alone, without a window or GPU.

use keel_core::{Session, SimConfig, Simulation};
use web_time::Instant;

use crate::{Config, TickReport};

/// The simulation config for a run: seed and tick rate from `config`, plus
/// each setting `S` declares that is set (environment variable natively, URL
/// query parameter in a browser; see [`crate::setting`]).
pub fn sim_config<S: Simulation>(config: &Config) -> SimConfig {
    let mut sim = SimConfig::new(config.seed).with_tick_hz(config.update_hz);
    for name in S::SETTINGS {
        if let Some(value) = crate::setting(name) {
            sim = sim.with_setting(*name, value);
        }
    }
    sim
}

/// Runs exactly `config.ticks` ticks of `S` as fast as possible, with no
/// input, window or GPU, and reports. Fails (in [`TickReport::error`]) if
/// the simulation cannot be set up or `config.timeout` passes first.
///
/// With `config.json` the report is also printed to stdout as one JSON line
/// (in a browser: logged and passed to `window.keelReport`).
pub fn run_ticks<S: Simulation>(config: &Config) -> TickReport {
    let started = Instant::now();
    let sim_config = sim_config::<S>(config);
    let wanted = config.ticks.unwrap_or(0);
    let mut ticks = 0;
    let error = match Session::<S>::new(sim_config.clone()) {
        Err(err) => Some(err.to_string()),
        Ok(mut session) => {
            let mut error = None;
            while session.tick() < wanted {
                session.step();
                if config.timeout.is_some_and(|t| started.elapsed() >= t) {
                    error = Some(format!(
                        "timed out after {:.1} s with {}/{wanted} ticks run",
                        started.elapsed().as_secs_f64(),
                        session.tick()
                    ));
                    break;
                }
            }
            ticks = session.tick();
            error
        }
    };
    let report = TickReport {
        seed: sim_config.seed,
        tick_hz: sim_config.tick_hz,
        settings: sim_config
            .settings()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        ticks,
        sim_seconds: ticks as f64 * sim_config.dt(),
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
        error,
    };
    if config.json {
        #[cfg(not(target_arch = "wasm32"))]
        println!("{}", report.to_json());
        #[cfg(target_arch = "wasm32")]
        crate::web::report(&report.to_json(), None);
    }
    report
}
