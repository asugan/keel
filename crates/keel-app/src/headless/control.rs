//! Native debug only. The simulation stays on the calling thread; a blocked
//! stdin read must not keep the game alive after the session deadline.
use std::io::{self, BufRead, Read, Write};
use std::sync::mpsc;
use std::time::Duration;

use keel_core::{Code, Diagnostic, Scenario, Session, Simulation};
use web_time::Instant;

use crate::{Config, TickReport};

fn bad(message: &str) -> Diagnostic {
    Diagnostic::new(Code::BAD_OPTION_VALUE, format!("--control: {message}"))
}

fn read_line(input: &mut impl BufRead) -> Result<Option<String>, Diagnostic> {
    let mut line = String::new();
    let n = input
        .take(1025)
        .read_line(&mut line)
        .map_err(|e| Diagnostic::new(Code::READ_FAILED, format!("cannot read stdin: {e}")))?;
    if n > 1024 {
        return Err(bad("command exceeds 1024 bytes"));
    }
    Ok((n != 0).then_some(line))
}

fn step<S: Simulation>(
    session: &mut Session<S>,
    line: &str,
    remaining: u64,
) -> Result<u64, Diagnostic> {
    let mut words = line.split_whitespace();
    if words.next() != Some("step") {
        return Err(bad("expected step N [+action -action ...] or quit"));
    }
    let count = words
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|n| (1..=remaining).contains(n))
        .ok_or_else(|| bad(&format!("step needs 1..={remaining} ticks")))?;
    // Reuse the scenario grammar for action edges and pointer coordinates.
    let events = words.collect::<Vec<_>>().join(" ");
    if !events.is_empty() {
        let input: Scenario = format!("keel-scenario 1\nticks 1\n0 {events}\n")
            .parse()
            .map_err(|e: keel_core::SimError| bad(&e.detail()))?;
        let tick = session.tick();
        for edge in input.inputs {
            session.schedule(tick, edge.action.as_str(), edge.edge)?;
        }
        for p in input.pointers {
            session.schedule_pointer(tick, p.pointer, p.event)?;
        }
    }
    Ok(count)
}

pub(super) fn run<S: Simulation>(
    config: &Config,
    session: &mut Session<S>,
    report: &mut TickReport,
    started: Instant,
) -> Result<(), Diagnostic> {
    let limit = config.ticks.unwrap_or_default().min(100_000);
    let timeout = config
        .timeout
        .unwrap_or(Duration::from_secs(30))
        .min(Duration::from_secs(300));
    let expired = || Diagnostic::new(Code::TIMED_OUT, "--control session timed out");
    let (tx, rx) = mpsc::sync_channel(0);
    let (request, requests) = mpsc::channel();
    std::thread::spawn(move || {
        while requests.recv().is_ok() {
            if tx.send(read_line(&mut io::stdin().lock())).is_err() {
                break;
            }
        }
    });
    for number in 1..=256 {
        super::progress(session, report);
        let (state, error) = super::finish(session, config);
        if let Some(err) = error {
            return Err(err);
        }
        report.state = state;
        report.checkpoint = Some(session.checkpoint());
        report.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        let mut json = report.to_json();
        json.insert_str(1, "\"awaiting_input\":true,");
        let mut output = io::stdout().lock();
        writeln!(output, "{json}")
            .and_then(|()| output.flush())
            .map_err(|e| {
                Diagnostic::new(Code::WRITE_FAILED, format!("cannot write stdout: {e}"))
            })?;
        drop(output);
        report.state = None;
        report.checkpoint = None;
        let left = timeout.checked_sub(started.elapsed()).ok_or_else(expired)?;
        let _ = request.send(());
        let Some(line) = rx
            .recv_timeout(left)
            .map_err(|_| expired())?
            .map_err(|e| e.context(format!("stdin:{number}")))?
        else {
            break;
        };
        if line.trim() == "quit" {
            break;
        }
        let count = step(session, &line, limit - session.tick())
            .map_err(|e| e.context(format!("stdin:{number}")))?;
        for _ in 0..count {
            session.step();
            if started.elapsed() >= timeout {
                return Err(expired());
            }
        }
        if session.tick() == limit {
            break;
        }
    }
    Ok(())
}
