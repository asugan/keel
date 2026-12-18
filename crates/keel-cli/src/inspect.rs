//! Offline inspection of the flat state maps emitted by keel-app.
use std::{collections::BTreeSet, fs, io};

use keel_core::{Code, Diagnostic, diag::suggest};
use serde_json::{Map, Value, json};

use crate::Output;

type Fields = Map<String, Value>;

pub(crate) fn read_report(path: &str) -> Result<Value, Diagnostic> {
    let bytes = if path == "-" {
        io::read_to_string(io::stdin())
    } else {
        fs::read_to_string(path)
    }
    .map_err(|e| Diagnostic::new(Code::READ_FAILED, format!("{path}: {e}")))?;
    serde_json::from_str(&bytes)
        .map_err(|e| Diagnostic::new(Code::BAD_REPORT, format!("{path}:{}: {e}", e.line())))
}

fn load(path: &str) -> Result<Value, Diagnostic> {
    let report = read_report(path)?;
    let bad = |msg: &str| Diagnostic::new(Code::BAD_REPORT, format!("{path}:1: {msg}"));
    if report["schema"] != 1
        || !report["error_code"].is_null()
        || !report["error"].is_null()
        || !report["ticks"].is_u64()
        || !report["seed"].is_u64()
        || !report["tick_hz"].is_u64()
        || !report["checkpoint"]
            .as_str()
            .is_some_and(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(bad(
            "expected a successful schema 1 game report with a checkpoint",
        ));
    }
    if !report["state"].as_object().is_some_and(|fields| {
        fields
            .values()
            .all(|v| v.is_boolean() || v.is_number() || v.is_string())
    }) {
        return Err(bad(
            "expected flat state; capture the game with --fields '*'",
        ));
    }
    Ok(report)
}

fn matches(name: &str, pattern: &str) -> bool {
    pattern == "*"
        || name == pattern
        || name
            .strip_prefix(pattern)
            .is_some_and(|tail| tail.starts_with('.'))
}

fn summary(state: &Fields) -> Fields {
    let mut rows = Fields::new();
    for (name, value) in state {
        if let Some((group, tail)) = name.split_once('.') {
            let row = rows
                .entry(format!("{group}.*"))
                .or_insert_with(|| json!({"fields":0}));
            row["fields"] = (row["fields"].as_u64().unwrap() + 1).into();
            if tail == "len" {
                row["len"] = value.clone();
            }
        } else {
            rows.insert(name.clone(), value.clone());
        }
    }
    rows
}

// Account for escaped strings, not just their UTF-8 length. Leave room for metadata.
fn bounded(rows: Fields) -> (Fields, usize) {
    let mut budget = 3600;
    let mut result = Fields::new();
    let count = rows.len();
    for (name, value) in rows {
        let size = serde_json::to_vec(&(&name, &value)).unwrap().len();
        if size <= budget {
            budget -= size;
            result.insert(name, value);
        }
    }
    let omitted = count - result.len();
    (result, omitted)
}

pub fn command(args: &[&str]) -> Result<Output, Diagnostic> {
    let usage = || {
        Diagnostic::new(
            Code::BAD_OPTION_VALUE,
            "expected keel inspect REPORT [--fields LIST] [--since REPORT]",
        )
    };
    let (path, mut rest) = args.split_first().ok_or_else(usage)?;
    let mut since = None;
    let mut patterns = Vec::new();
    while !rest.is_empty() {
        let [flag, value, tail @ ..] = rest else {
            return Err(usage());
        };
        match *flag {
            "--fields" if patterns.is_empty() => {
                patterns = value.split(',').map(str::trim).collect();
                if patterns.contains(&"") {
                    return Err(usage());
                }
            }
            "--since" if since.is_none() && *value != "-" => since = Some(*value),
            "--since" | "--fields" => return Err(usage()),
            _ => {
                let hint = suggest(flag, ["--fields", "--since"])
                    .map_or(String::new(), |s| format!("; did you mean {s}?"));
                return Err(Diagnostic::new(
                    Code::UNKNOWN_OPTION,
                    format!("unknown inspect option {flag}{hint}"),
                ));
            }
        }
        rest = tail;
    }
    let current = load(path)?;
    let state = current["state"].as_object().unwrap();
    let mut out = json!({"ticks":current["ticks"], "checkpoint":current["checkpoint"]});
    let (key, rows) = if let Some(baseline) = since {
        let old = load(baseline)?;
        for key in ["seed", "tick_hz", "content", "settings", "ticks"] {
            let incompatible = if key == "ticks" {
                old[key].as_u64() > current[key].as_u64()
            } else {
                old[key] != current[key]
            };
            if incompatible {
                return Err(Diagnostic::new(
                    Code::BAD_REPORT,
                    format!("{path}:1: incompatible {key} with {baseline}:1"),
                ));
            }
        }
        let fields = old["state"].as_object().unwrap();
        out["since"] = json!({"ticks":old["ticks"], "checkpoint":old["checkpoint"]});
        ("changes", select(path, state, Some(fields), &patterns)?)
    } else if patterns.is_empty() {
        ("summary", summary(state))
    } else {
        ("state", select(path, state, None, &patterns)?)
    };
    let (rows, omitted) = bounded(rows);
    out[key] = rows.into();
    out["omitted"] = omitted.into();
    Ok(Output {
        json: out,
        error: None,
    })
}

fn select(
    path: &str,
    state: &Fields,
    before: Option<&Fields>,
    patterns: &[&str],
) -> Result<Fields, Diagnostic> {
    // Match against both snapshots: a conditional group may have disappeared.
    let mut names: BTreeSet<_> = state.keys().collect();
    if let Some(old) = before {
        names.extend(old.keys());
    }
    for pattern in patterns {
        if !names.iter().any(|name| matches(name, pattern)) {
            let candidates = names.iter().flat_map(|name| {
                std::iter::successors(Some(name.as_str()), |s| s.rsplit_once('.').map(|p| p.0))
            });
            let hint = suggest(pattern, candidates)
                .map_or(String::new(), |s| format!("; did you mean {s}?"));
            return Err(Diagnostic::new(
                Code::UNKNOWN_FIELD,
                format!("{path}:1: unknown field {pattern}{hint}"),
            ));
        }
    }
    let mut rows = Fields::new();
    for name in names {
        if !patterns.is_empty() && !patterns.iter().any(|p| matches(name, p)) {
            continue;
        }
        if let Some(old) = before {
            if old.get(name) != state.get(name) {
                rows.insert(name.clone(), json!([old.get(name), state.get(name)]));
            }
        } else {
            rows.insert(name.clone(), state[name].clone());
        }
    }
    Ok(rows)
}
