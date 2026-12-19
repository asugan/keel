//! `keel bench trace`: what an agent session cost, read from its log.
//!
//! Reads a [pi](https://github.com/earendil-works/pi) session file (JSON
//! lines, session format 3) and returns one JSON object: the prompt, the
//! model, the context the agent started with, tokens, time, every tool call
//! and the checks it ran. Definitions:
//!
//! - `tokens`: the provider's usage summed over every model request,
//!   including usage entries (cache warming, compaction). `input` excludes
//!   cached input, which is `cache_read`/`cache_write`. `peak_context` is the
//!   largest prompt of a single request.
//! - `elapsed_ms`: from the first user message to the end of the last
//!   message. `model_ms` and `tool_ms` sum request and tool durations.
//! - `checks`: shell commands that build, test or run the project, by kind
//!   (`verify`, `run`, `test`, `build`), and how many of them failed.
//! - `retries`: failed checks after the agent's first successful file edit.
//!   Failures before it reproduce the problem; failures after it are attempts
//!   that did not work yet.
//! - `tool_errors`: every tool call that returned an error, checks included.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use keel_core::{Code, Diagnostic};
use serde_json::{Map, Value, json};

/// Longest tool input kept per call in `calls`.
const INPUT_WIDTH: usize = 300;
/// Longest final answer kept.
const ANSWER_WIDTH: usize = 2000;

#[derive(Default)]
struct Tokens {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
    peak_context: u64,
}

impl Tokens {
    fn add(&mut self, usage: &Value) {
        let get = |key: &str| usage[key].as_u64().unwrap_or(0);
        let (input, read, write) = (get("input"), get("cacheRead"), get("cacheWrite"));
        self.input += input;
        self.output += get("output");
        self.cache_read += read;
        self.cache_write += write;
        self.peak_context = self.peak_context.max(input + read + write);
    }

    fn json(&self) -> Value {
        json!({
            "input": self.input,
            "output": self.output,
            "cache_read": self.cache_read,
            "cache_write": self.cache_write,
            "total": self.input + self.output + self.cache_read + self.cache_write,
            "peak_context": self.peak_context,
        })
    }
}

struct Call {
    tool: String,
    input: String,
    /// The file a read, edit or write touched.
    path: Option<String>,
    /// `verify`, `run`, `test` or `build` for a shell command that checks the project.
    check: Option<&'static str>,
    ms: Option<u64>,
    error: Option<bool>,
    /// A check that failed: the tool's error, or a failure in its output
    /// when the command hid the exit status (`cmd; echo $?`, `| tail`).
    failed: Option<bool>,
    result_chars: usize,
}

/// Summarizes a pi session log. `path` names the file in errors.
pub fn pi_session(text: &str, path: &str) -> Result<Value, Diagnostic> {
    let bad = |line: usize, message: String| {
        Diagnostic::new(Code::BAD_SESSION, format!("{path}:{line}: {message}"))
    };
    let mut header: Option<Value> = None;
    let mut model = None;
    let mut thinking = None;
    let mut sections: BTreeMap<String, usize> = BTreeMap::new();
    let mut tools: BTreeMap<String, usize> = BTreeMap::new();
    let mut injected_chars = 0;
    let mut prompts: Vec<String> = Vec::new();
    let mut tokens = Tokens::default();
    let mut requests = 0;
    let mut stops: BTreeMap<String, u64> = BTreeMap::new();
    let (mut model_ms, mut tool_ms) = (0, 0);
    let (mut first, mut last): (Option<u64>, u64) = (None, 0);
    let mut answer = String::new();
    let mut calls: Vec<Call> = Vec::new();
    let mut by_id: HashMap<String, usize> = HashMap::new();
    let mut compactions = 0;

    for (index, line) in text.lines().enumerate() {
        let n = index + 1;
        if line.trim().is_empty() {
            continue;
        }
        let entry: Value =
            serde_json::from_str(line).map_err(|err| bad(n, format!("not JSON: {err}")))?;
        if header.is_none() {
            if entry["type"] != "session" {
                return Err(bad(n, "expected a session header first".into()));
            }
            header = Some(entry);
            continue;
        }
        match entry["type"].as_str().unwrap_or("") {
            "model_change" => {
                model = Some(format!(
                    "{}/{}",
                    entry["provider"].as_str().unwrap_or("?"),
                    entry["modelId"].as_str().unwrap_or("?")
                ));
            }
            "thinking_level_change" => thinking = entry["thinkingLevel"].as_str().map(String::from),
            "custom_message" => injected_chars += text_chars(&entry["content"]),
            "usage" => tokens.add(&entry["usage"]),
            "compaction" => {
                compactions += 1;
                tokens.add(&entry["usage"]);
            }
            "message" => {
                let message = &entry["message"];
                let time = message["timestamp"].as_u64();
                match message["role"].as_str().unwrap_or("") {
                    "system" => {
                        if let Some(map) = message["sections"].as_object() {
                            for (name, value) in map {
                                match value.as_str() {
                                    Some(s) => sections.insert(name.clone(), s.chars().count()),
                                    None => sections.remove(name),
                                };
                            }
                        }
                        for tool in message["toolsAdded"].as_array().into_iter().flatten() {
                            if let Some(name) = tool["name"].as_str() {
                                tools.insert(name.into(), tool.to_string().chars().count());
                            }
                        }
                        for tool in message["toolsRemoved"].as_array().into_iter().flatten() {
                            if let Some(name) = tool["name"].as_str() {
                                tools.remove(name);
                            }
                        }
                    }
                    "user" => {
                        if first.is_none() {
                            first = time;
                        }
                        prompts.push(text_of(&message["content"]));
                    }
                    "assistant" => {
                        requests += 1;
                        tokens.add(&message["usage"]);
                        let ms = message["durationMs"].as_u64().unwrap_or(0);
                        model_ms += ms;
                        if let Some(t) = time {
                            last = last.max(t + ms);
                        }
                        let stop = message["stopReason"].as_str().unwrap_or("?");
                        *stops.entry(stop.into()).or_default() += 1;
                        let said = text_of(&message["content"]);
                        if !said.trim().is_empty() {
                            answer = said;
                        }
                        for block in message["content"].as_array().into_iter().flatten() {
                            if block["type"] == "toolCall" {
                                let call = describe_call(
                                    block["name"].as_str().unwrap_or("?"),
                                    &block["arguments"],
                                );
                                if let Some(id) = block["id"].as_str() {
                                    by_id.insert(id.into(), calls.len());
                                }
                                calls.push(call);
                            }
                        }
                    }
                    "toolResult" => {
                        let ms = message["durationMs"].as_u64();
                        tool_ms += ms.unwrap_or(0);
                        if let Some(t) = time {
                            last = last.max(t);
                        }
                        let id = message["toolCallId"].as_str().unwrap_or("");
                        if let Some(&i) = by_id.get(id) {
                            let call = &mut calls[i];
                            call.ms = ms;
                            let error = message["isError"].as_bool().unwrap_or(false);
                            let output = text_of(&message["content"]);
                            call.error = Some(error);
                            call.failed = call.check.map(|_| error || reports_failure(&output));
                            call.result_chars = output.chars().count();
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    let Some(header) = header else {
        return Err(bad(1, "empty file".into()));
    };
    let cwd = header["cwd"].as_str().unwrap_or("");

    let mut per_tool: BTreeMap<&str, u64> = BTreeMap::new();
    let mut checks: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    let (mut read, mut edited) = (BTreeSet::new(), BTreeSet::new());
    let (mut tool_errors, mut retries, mut result_chars) = (0, 0, 0);
    let mut changed = false;
    for call in &calls {
        *per_tool.entry(&call.tool).or_default() += 1;
        let error = call.error == Some(true);
        tool_errors += u64::from(error);
        result_chars += call.result_chars;
        if let Some(kind) = call.check {
            let failed = call.failed == Some(true);
            let entry = checks.entry(kind).or_default();
            entry.0 += 1;
            entry.1 += u64::from(failed);
            retries += u64::from(failed && changed);
        }
        if let Some(path) = &call.path {
            let path = relative(path, cwd);
            match call.tool.as_str() {
                "read" => {
                    read.insert(path);
                }
                "edit" | "write" if !error => {
                    edited.insert(path);
                    changed = true;
                }
                _ => {}
            }
        }
    }

    let mut answer_short: String = answer.chars().take(ANSWER_WIDTH).collect();
    if answer.chars().count() > ANSWER_WIDTH {
        answer_short.push('…');
    }
    let system_chars: usize = sections.values().sum();
    let schema_chars: usize = tools.values().sum();
    Ok(json!({
        "agent": "pi",
        "session": header["id"],
        "cwd": cwd,
        "model": model,
        "thinking": thinking,
        "prompt": prompts.first(),
        "user_messages": prompts.len(),
        "context": {
            "system_chars": system_chars,
            "sections": sections,
            "tool_schema_chars": schema_chars,
            "tools": tools.keys().collect::<Vec<_>>(),
            "injected_chars": injected_chars,
        },
        "requests": requests,
        "stops": stops,
        "compactions": compactions,
        "tokens": tokens.json(),
        "elapsed_ms": first.map_or(0, |f| last.saturating_sub(f)),
        "model_ms": model_ms,
        "tool_ms": tool_ms,
        "tool_calls": calls.len(),
        "tools": per_tool,
        "tool_errors": tool_errors,
        "result_chars": result_chars,
        "checks": checks
            .into_iter()
            .map(|(kind, (runs, failed))| (kind.to_string(), json!({ "runs": runs, "failed": failed })))
            .collect::<Map<_, _>>(),
        "retries": retries,
        "files": { "read": read, "edited": edited },
        "answer": answer_short,
        "calls": calls
            .iter()
            .map(|c| json!({
                "tool": c.tool,
                "input": c.input,
                "check": c.check,
                "ms": c.ms,
                "error": c.error,
                "failed": c.failed,
                "result_chars": c.result_chars,
            }))
            .collect::<Vec<_>>(),
    }))
}

/// The parts of a trace worth a line on stdout.
pub fn summary(trace: &Value) -> Value {
    json!({
        "model": trace["model"],
        "requests": trace["requests"],
        "tokens": trace["tokens"]["total"],
        "elapsed_ms": trace["elapsed_ms"],
        "tool_calls": trace["tool_calls"],
        "tool_errors": trace["tool_errors"],
        "retries": trace["retries"],
    })
}

/// Tool calls whose input mentions one of `markers`, such as the engine's
/// directory or Cargo's registry, other than to reach its public docs
/// (`MARKER/docs/`, `MARKER/README`, and for packages that ship them, agent
/// skills and type declarations: `MARKER/skills/`, `MARKER/types/`):
/// candidate engine source lookups, to
/// review by hand. `index` counts every tool call in the session, in order,
/// like `calls` in [`pi_session`].
pub fn lookups(text: &str, markers: &[String]) -> Value {
    let mut found = Vec::new();
    let mut index = 0;
    for line in text.lines() {
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let message = &entry["message"];
        if entry["type"] != "message" || message["role"] != "assistant" {
            continue;
        }
        for block in message["content"].as_array().into_iter().flatten() {
            if block["type"] != "toolCall" {
                continue;
            }
            let args = &block["arguments"];
            let input = args["command"]
                .as_str()
                .or_else(|| args["path"].as_str())
                .map_or_else(|| args.to_string(), String::from);
            if markers.iter().any(|m| looks_up(&input, m)) {
                found.push(json!({
                    "index": index,
                    "tool": block["name"],
                    "input": input.chars().take(INPUT_WIDTH).collect::<String>(),
                }));
            }
            index += 1;
        }
    }
    json!({ "count": found.len(), "markers": markers, "calls": found })
}

/// Whether `input` mentions `marker` other than as the start of a path to
/// public docs.
fn looks_up(input: &str, marker: &str) -> bool {
    const PUBLIC: &[&str] = &["/docs/", "/README", "/skills/", "/types/"];
    input.match_indices(marker).any(|(at, _)| {
        let rest = &input[at + marker.len()..];
        !PUBLIC.iter().any(|p| rest.starts_with(p))
    })
}

fn describe_call(tool: &str, args: &Value) -> Call {
    let path = args["path"].as_str().map(String::from);
    let (input, check) = match tool {
        "bash" => {
            let command = args["command"].as_str().unwrap_or("");
            (command.to_string(), check_kind(command))
        }
        _ => match &path {
            Some(p) => (p.clone(), None),
            None => (args.to_string(), None),
        },
    };
    let mut short: String = input.chars().take(INPUT_WIDTH).collect();
    if input.chars().count() > INPUT_WIDTH {
        short.push('…');
    }
    Call {
        tool: tool.into(),
        input: short,
        path,
        check,
        ms: None,
        error: None,
        failed: None,
        result_chars: 0,
    }
}

/// What kind of project check a shell command is, if it is one. The most
/// thorough kind in the command wins.
fn check_kind(command: &str) -> Option<&'static str> {
    let has = |s: &str| command.contains(s);
    if (has("keel-cli") || has("keel ")) && has(" verify") {
        Some("verify")
    } else if has("cargo test") {
        Some("test")
    } else if ["--scenario", "--compare", "--replay", "--ticks"]
        .iter()
        .any(|s| has(s))
    {
        Some("run")
    } else if ["cargo build", "cargo check", "cargo clippy", "cargo fmt"]
        .iter()
        .any(|s| has(s))
    {
        Some("build")
    } else {
        None
    }
}

/// Whether a check's output shows it failed, whatever its exit status: a
/// Keel or compiler diagnostic, a Keel report with an error, failed tests,
/// a failed build or a nonzero status the agent echoed.
fn reports_failure(output: &str) -> bool {
    output.lines().any(|line| {
        let line = line.trim();
        line.starts_with("error[E")
            || line.starts_with("error: could not compile")
            || line.starts_with("test result: FAILED")
            || (line.starts_with("{\"") && line.contains("\"error_code\":\"E"))
            || line
                .split_once("exit=")
                .or_else(|| line.split_once("exit code: "))
                .is_some_and(|(_, code)| code.trim().parse::<i32>().is_ok_and(|c| c != 0))
    })
}

fn relative(path: &str, cwd: &str) -> String {
    match path.strip_prefix(cwd) {
        Some(rest) if !cwd.is_empty() => rest.trim_start_matches('/').to_string(),
        _ => path.to_string(),
    }
}

/// The text of a message's content: a string or text blocks.
fn text_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn text_chars(content: &Value) -> usize {
    text_of(content).chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookups_skip_public_docs() {
        let call = |id: &str, args: &str| {
            format!(
                r#"{{"type":"message","message":{{"role":"assistant","content":[{{"type":"toolCall","id":"{id}","name":"bash","arguments":{args}}}]}}}}"#
            )
        };
        let text = [
            call("1", r#"{"command":"cat /t/e/docs/diagnostics.md /t/e/README.md"}"#),
            call("2", r#"{"command":"cd /t/e && grep -rn fn crates"}"#),
            call("3", r#"{"command":"cargo build"}"#),
            call("4", r#"{"command":"ls ~/.cargo/registry/src"}"#),
            r#"{"type":"message","message":{"role":"assistant","content":[{"type":"toolCall","id":"5","name":"read","arguments":{"path":"/t/e/crates/keel-app/src/lib.rs"}}]}}"#.into(),
        ]
        .join("\n");
        let found = lookups(&text, &["/t/e".into(), ".cargo/registry/".into()]);
        assert_eq!(found["count"], 3);
        let at: Vec<_> = found["calls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["index"].as_u64().unwrap())
            .collect();
        assert_eq!(at, [1, 3, 4]);
        assert_eq!(found["calls"][2]["tool"], "read");
    }

    const SESSION: &str = r#"{"type":"session","version":3,"id":"s1","timestamp":"2026-12-17T10:00:00.000Z","cwd":"/w"}
{"type":"model_change","id":"a","parentId":null,"timestamp":"t","provider":"p","modelId":"m"}
{"type":"thinking_level_change","id":"b","parentId":"a","timestamp":"t","thinkingLevel":"medium"}
{"type":"message","id":"c","parentId":"b","timestamp":"t","message":{"role":"system","content":"","sections":{"preamble":"You code.","agents":"Rules"},"toolsAdded":[{"name":"bash"},{"name":"edit"},{"name":"read"}],"timestamp":1000}}
{"type":"message","id":"d","parentId":"c","timestamp":"t","message":{"role":"user","content":[{"type":"text","text":"Fix it."}],"timestamp":1000}}
{"type":"message","id":"e","parentId":"d","timestamp":"t","message":{"role":"assistant","content":[{"type":"thinking","thinking":"hm"},{"type":"toolCall","id":"1","name":"bash","arguments":{"command":"cargo run -q -p keel-cli -- verify"}},{"type":"toolCall","id":"2","name":"read","arguments":{"path":"/w/src/a.rs"}}],"usage":{"input":100,"output":10,"cacheRead":0,"cacheWrite":0},"stopReason":"toolUse","durationMs":500,"timestamp":1100}}
{"type":"message","id":"f","parentId":"e","timestamp":"t","message":{"role":"toolResult","toolCallId":"1","toolName":"bash","content":[{"type":"text","text":"fail\nCommand exited with code 1"}],"isError":true,"durationMs":2000,"timestamp":3700}}
{"type":"message","id":"g","parentId":"f","timestamp":"t","message":{"role":"toolResult","toolCallId":"2","toolName":"read","content":[{"type":"text","text":"abcd"}],"isError":false,"durationMs":1,"timestamp":3701}}
{"type":"message","id":"h","parentId":"g","timestamp":"t","message":{"role":"assistant","content":[{"type":"toolCall","id":"3","name":"edit","arguments":{"path":"src/a.rs","edits":[]}}],"usage":{"input":20,"output":30,"cacheRead":200,"cacheWrite":0},"stopReason":"toolUse","durationMs":800,"timestamp":3800}}
{"type":"message","id":"i","parentId":"h","timestamp":"t","message":{"role":"toolResult","toolCallId":"3","toolName":"edit","content":[{"type":"text","text":"ok"}],"isError":false,"durationMs":5,"timestamp":4605}}
{"type":"message","id":"j","parentId":"i","timestamp":"t","message":{"role":"assistant","content":[{"type":"toolCall","id":"4","name":"bash","arguments":{"command":"cargo run -q -p keel-app --example mover -- --scenario x.scenario"}}],"usage":{"input":5,"output":5,"cacheRead":300,"cacheWrite":0},"stopReason":"toolUse","durationMs":300,"timestamp":4700}}
{"type":"message","id":"k","parentId":"j","timestamp":"t","message":{"role":"toolResult","toolCallId":"4","toolName":"bash","content":[{"type":"text","text":"error[E402]: x.scenario:3: expected\nexit=1"}],"isError":false,"durationMs":100,"timestamp":5100}}
{"type":"message","id":"l","parentId":"k","timestamp":"t","message":{"role":"assistant","content":[{"type":"toolCall","id":"5","name":"bash","arguments":{"command":"cargo fmt --all && cargo run -q -p keel-cli -- verify"}}],"usage":{"input":5,"output":5,"cacheRead":400,"cacheWrite":0},"stopReason":"toolUse","durationMs":300,"timestamp":5200}}
{"type":"message","id":"m","parentId":"l","timestamp":"t","message":{"role":"toolResult","toolCallId":"5","toolName":"bash","content":[{"type":"text","text":"{}"}],"isError":false,"durationMs":3000,"timestamp":8500}}
{"type":"custom","customType":"x","data":{},"id":"n","parentId":"m","timestamp":"t"}
{"type":"message","id":"o","parentId":"n","timestamp":"t","message":{"role":"assistant","content":[{"type":"text","text":"Fixed."}],"usage":{"input":5,"output":20,"cacheRead":500,"cacheWrite":0},"stopReason":"stop","durationMs":400,"timestamp":8600}}
"#;

    #[test]
    fn summarizes_a_session() {
        let t = pi_session(SESSION, "s.jsonl").unwrap();
        assert_eq!(t["model"], "p/m");
        assert_eq!(t["thinking"], "medium");
        assert_eq!(t["prompt"], "Fix it.");
        assert_eq!(t["context"]["system_chars"], 14);
        assert_eq!(t["context"]["tools"], json!(["bash", "edit", "read"]));
        assert_eq!(t["requests"], 5);
        assert_eq!(t["stops"], json!({"stop": 1, "toolUse": 4}));
        assert_eq!(
            t["tokens"],
            json!({"input": 135, "output": 70, "cache_read": 1400, "cache_write": 0,
                   "total": 1605, "peak_context": 505})
        );
        // From the user message at 1000 to the last answer's end at 9000.
        assert_eq!(t["elapsed_ms"], 8000);
        assert_eq!(t["model_ms"], 2300);
        assert_eq!(t["tool_ms"], 5106);
        assert_eq!(t["tool_calls"], 5);
        assert_eq!(t["tools"], json!({"bash": 3, "edit": 1, "read": 1}));
        // The scenario run hid its status (`; echo exit=$?`): not a tool
        // error, but still a failed check.
        assert_eq!(t["tool_errors"], 1);
        assert_eq!(t["calls"][3]["error"], false);
        assert_eq!(t["calls"][3]["failed"], true);
        assert_eq!(t["calls"][1]["failed"], Value::Null);
        // The first failed verify reproduces; the failed run after the edit is a retry.
        assert_eq!(
            t["checks"],
            json!({"run": {"runs": 1, "failed": 1}, "verify": {"runs": 2, "failed": 1}})
        );
        assert_eq!(t["retries"], 1);
        assert_eq!(t["files"]["read"], json!(["src/a.rs"]));
        assert_eq!(t["files"]["edited"], json!(["src/a.rs"]));
        assert_eq!(t["answer"], "Fixed.");
        assert_eq!(t["calls"][0]["check"], "verify");
        assert_eq!(t["calls"][0]["error"], true);
        assert_eq!(t["calls"][0]["ms"], 2000);
        assert_eq!(t["calls"][1]["result_chars"], 4);
    }

    #[test]
    fn bad_sessions_name_the_line() {
        let err = pi_session("{\"type\":\"model_change\"}\n", "s.jsonl").unwrap_err();
        assert_eq!(err.code, Code::BAD_SESSION);
        assert!(err.message.starts_with("s.jsonl:1: "), "{}", err.message);
        let err = pi_session("{\"type\":\"session\"}\nnope\n", "s.jsonl").unwrap_err();
        assert!(
            err.message.starts_with("s.jsonl:2: not JSON"),
            "{}",
            err.message
        );
        assert_eq!(
            pi_session("", "s.jsonl").unwrap_err().code,
            Code::BAD_SESSION
        );
    }

    #[test]
    fn finds_failures_in_check_output() {
        assert!(reports_failure("x\nerror[E402]: a.scenario:3: expected"));
        assert!(reports_failure("error[E0308]: mismatched types"));
        assert!(reports_failure("test result: FAILED. 1 passed; 1 failed"));
        assert!(reports_failure(
            r#"{"schema":1,"error_code":"E404","error":"x"}"#
        ));
        assert!(reports_failure("done\nexit=101"));
        assert!(!reports_failure("exit=0"));
        assert!(!reports_failure(
            r#"{"schema":1,"error_code":null,"error":null}"#
        ));
        assert!(!reports_failure("test result: ok. 3 passed"));
    }

    #[test]
    fn classifies_check_commands() {
        assert_eq!(
            check_kind("cargo run -q -p keel-cli -- verify scenario"),
            Some("verify")
        );
        assert_eq!(check_kind("keel verify"), Some("verify"));
        assert_eq!(check_kind("cargo test -p keel-core"), Some("test"));
        assert_eq!(
            check_kind("cargo run --example mover -- --ticks 60"),
            Some("run")
        );
        assert_eq!(check_kind("cargo clippy --all-targets"), Some("build"));
        assert_eq!(check_kind("rg -n verify src"), None);
        assert_eq!(check_kind("ls"), None);
    }
}
