//! Explain one failure without running the game or opening logs from the report.
use keel_core::{Code, Diagnostic};
use serde_json::{Value, json};

use crate::{Output, inspect::read_report};

const CODES: &str = include_str!("../../../docs/diagnostics.md");

fn advice(code: Code) -> (&'static str, Option<&'static str>) {
    match code {
        Code::UNKNOWN_OPTION | Code::BAD_OPTION_VALUE | Code::OPTION_CONFLICT => (
            "Check --help on the failing command for accepted flags and values.",
            None,
        ),
        Code::DESTINATION_EXISTS => ("Pass a new directory to keel new.", None),
        Code::TOO_MANY_ACTIONS
        | Code::BAD_ACTION_NAME
        | Code::DUPLICATE_ACTION
        | Code::UNKNOWN_ACTION => (
            "Match bindings and input names to unique entries in Simulation::ACTIONS.",
            Some("input"),
        ),
        Code::UNDECLARED_SETTING | Code::BAD_SETTING | Code::BAD_BALANCE => (
            "Match each NAME=VALUE to SETTINGS and the type and range checked in Setup.",
            Some("simulation"),
        ),
        Code::PAST_TICK | Code::ZERO_TICK_RATE => (
            "Use a positive tick rate and schedule input before advancing the session.",
            Some("session"),
        ),
        Code::BUILD_FAILED => (
            "Fix the first compiler or wasm tool error above the final diagnostic.",
            None,
        ),
        Code::UNKNOWN_ASSET | Code::BAD_ASSET => (
            "Check the named file against docs/asset-pipeline.md and re-export it.",
            None,
        ),
        Code::BAD_POINTER => (
            "Use pointer indices 0 through 3 and finite coordinates.",
            Some("pointer"),
        ),
        Code::BAD_SOUND_NAME | Code::UNKNOWN_SOUND => (
            "Match unique SOUNDS entries to loaded files and play calls.",
            Some("sound"),
        ),
        Code::READ_FAILED | Code::WRITE_FAILED => (
            "Check the working directory, parent directory and file permissions.",
            None,
        ),
        Code::BAD_REPLAY | Code::INPUT_AFTER_END | Code::CHECK_AFTER_END => (
            "Check the replay header and ticks: input must precede the end; checks may include it.",
            Some("replay"),
        ),
        Code::BAD_SCENARIO | Code::UNKNOWN_FIELD => (
            "Check input ticks (0 through N-1 for ticks N), spelling and value types. List fields with --ticks 1 --fields '*'.",
            Some("scenario"),
        ),
        Code::CONTENT_MISMATCH => (
            "Restore the matching content revision before replaying the input.",
            Some("replay"),
        ),
        Code::BAD_VERIFY => (
            "Check the named line or pass --file PATH to keel verify.",
            None,
        ),
        Code::BAD_TASK | Code::BAD_SESSION => (
            "Check the task files and session format against bench/README.md.",
            None,
        ),
        Code::BAD_IMAGE => (
            "Use equally sized PNGs and keep the region inside both images.",
            None,
        ),
        Code::BAD_REPORT => (
            "Use the original schema 1 JSON: success with state for inspect, failure for diagnose.",
            None,
        ),
        Code::DIVERGED => (
            "Compare against the original input with --compare before replacing any checkpoints.",
            Some("replay"),
        ),
        Code::EXPECT_FAILED => (
            "Rerun the scenario with --fields NAME --at TICK to inspect the earliest failure before that tick's input.",
            Some("scenario"),
        ),
        Code::PANICKED => (
            "Repeat headlessly with --record PATH and reproduce with --replay PATH.",
            Some("replay"),
        ),
        Code::CHECK_FAILED => (
            "Read failed[].excerpt before opening the log; rerun only keel verify NAME.",
            None,
        ),
        Code::REJECTED | Code::WEAK_ACCEPTANCE => (
            "Read the failing case's accept.log and rerun keel bench check TASK.",
            None,
        ),
        Code::UI_BOUNDS => (
            "Inspect the saved frame and adjust the named peer boxes at the failing --size.",
            Some("ui_bounds"),
        ),
        Code::IMAGE_MISMATCH => (
            "Add --diff PATH and narrow --region to the reported bounds.",
            None,
        ),
        Code::NO_DISPLAY | Code::WINDOW_FAILED => (
            "Check the display or run headlessly with --ticks N instead of --frames N.",
            None,
        ),
        Code::NO_ADAPTER | Code::GPU_FAILED => (
            "Check adapter availability and retry with --verbose for GPU warnings.",
            None,
        ),
        Code::TIMED_OUT => (
            "Check for stalled startup in the log before increasing the timeout.",
            None,
        ),
        Code::MISSING_TOOL => (
            "Install the named tool at the requested version and check PATH.",
            None,
        ),
        Code::BROWSER_FAILED => (
            "Retry keel web run with --verbose and check the first page error.",
            None,
        ),
        Code::AGENT_FAILED => (
            "Read agent.err and check model access before retrying.",
            None,
        ),
        Code::BENCH_SCOPE => (
            "Check systemctl --user status and the journal for memory limit failures.",
            None,
        ),
        Code::TOKEN_LIMIT => (
            "Count the attempt as failed; read trace.json for where the tokens went.",
            None,
        ),
        _ => unreachable!("undocumented code {code}"),
    }
}

fn explain(code: Code) -> Value {
    let prefix = format!("| {code} | ");
    let (name, meaning) = CODES
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .and_then(|row| row.strip_suffix(" |")?.split_once(" | "))
        .unwrap();
    let (next, topic) = advice(code);
    let mut result = json!({"code":code.to_string(), "name":name.trim_matches('`'), "meaning":meaning, "exit_status":code.exit_status(), "next":next});
    if let Some(topic) = topic {
        result["docs"] = json!(format!("keel docs {topic} --example"));
    }
    result
}

pub fn command(args: &[&str]) -> Result<Output, Diagnostic> {
    let usage = || Diagnostic::new(Code::UNKNOWN_OPTION, "usage: keel diagnose CODE|REPORT|-");
    let &[arg] = args else {
        return Err(usage());
    };
    if arg.starts_with('-') && arg != "-" {
        return Err(usage());
    }
    let upper = arg.to_ascii_uppercase();
    let json = if upper
        .strip_prefix('E')
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
    {
        let code = Code::parse(&upper).ok_or_else(|| {
            Diagnostic::new(
                Code::BAD_OPTION_VALUE,
                format!("unknown Keel code {arg}; expected a code such as E402"),
            )
        })?;
        explain(code)
    } else {
        let report = read_report(arg)?;
        let bad = || {
            Diagnostic::new(
                Code::BAD_REPORT,
                format!(
                    "{arg}:1: expected a failed schema 1 report with a known error_code and error message"
                ),
            )
        };
        let code = report["error_code"]
            .as_str()
            .and_then(Code::parse)
            .ok_or_else(bad)?;
        if report["schema"] != 1 || !report["error"].is_string() {
            return Err(bad());
        }
        let mut result = explain(code);
        result["message"] = report["error"].clone();
        result
    };
    Ok(Output { json, error: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_has_guidance_and_resolvable_examples() {
        for &code in Code::ALL {
            let report = command(&[&code.to_string()]).unwrap().json;
            assert_eq!(report["code"], code.to_string());
            for key in ["meaning", "name", "next"] {
                assert!(!report[key].as_str().unwrap().is_empty());
            }
            if let Some(topic) = advice(code).1 {
                crate::docs::command(&[topic, "--example"]).unwrap();
            }
        }
    }
}
