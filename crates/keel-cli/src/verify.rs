//! `keel verify`: run the project's required checks, listed in `keel.verify`.
//!
//! ```text
//! keel-verify 1
//! # NAME: [KEY=VALUE ...] PROGRAM ARGS..., run in order from this directory
//! fmt: cargo fmt --all --check
//! test: cargo test
//! walk: cargo run -q --example mover -- --scenario scenarios/walk.scenario
//! ```
//!
//! Each check's output goes to `target/keel/verify/NAME.log`; stdout gets
//! one short JSON line. A failed check that printed a Keel report fails with
//! that report's code (`E402` for a scenario); any other failure is `E404`
//! with the log lines most likely to explain it.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use keel_core::{Code, Diagnostic};
use serde_json::{Value, json};

use crate::args::VerifyArgs;
use crate::build::round;
use crate::{Coded, Output};

pub const FILE_NAME: &str = "keel.verify";
const HEADER: &str = "keel-verify 1";
/// How long one check may run unless the file or `--timeout` says otherwise.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(600);
/// Where check logs go, relative to the file's directory.
const LOG_DIR: &str = "target/keel/verify";
/// Most log lines a failure carries in its `excerpt`.
const EXCERPT_LINES: usize = 8;
const EXCERPT_WIDTH: usize = 240;
/// The tail of a check's stdout kept to find its Keel report.
const STDOUT_TAIL: usize = 64 * 1024;

/// A parsed `keel.verify` file.
#[derive(Debug, Clone, PartialEq)]
pub struct VerifyFile {
    pub timeout: Option<Duration>,
    pub checks: Vec<Check>,
}

/// One `NAME: COMMAND` line.
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub name: String,
    pub line: usize,
    /// The command as written.
    pub command: String,
    pub env: Vec<(String, String)>,
    pub program: String,
    pub args: Vec<String>,
}

impl VerifyFile {
    /// Parses `text`; errors name `path` and the line.
    pub fn parse(text: &str, path: &str) -> Result<Self, Diagnostic> {
        let bad = |line: usize, message: String| {
            Diagnostic::new(Code::BAD_VERIFY, format!("{path}:{line}: {message}"))
        };
        let mut file = VerifyFile {
            timeout: None,
            checks: Vec::new(),
        };
        let mut header = false;
        for (index, raw) in text.lines().enumerate() {
            let n = index + 1;
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if !header {
                if line != HEADER {
                    return Err(bad(
                        n,
                        format!("expected {HEADER:?} as the first line, got {line:?}"),
                    ));
                }
                header = true;
                continue;
            }
            if let Some((name, command)) = line.split_once(':')
                && !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                if let Some(first) = file.checks.iter().find(|c| c.name == name) {
                    return Err(bad(
                        n,
                        format!("check {name:?} is already defined on line {}", first.line),
                    ));
                }
                let mut words = split_words(command).map_err(|err| bad(n, err))?.into_iter();
                let mut env = Vec::new();
                let program = loop {
                    match words.next() {
                        Some(word) => match env_assignment(&word) {
                            Some(pair) => env.push(pair),
                            None => break word,
                        },
                        None => {
                            return Err(bad(n, format!("check {name:?} has no command")));
                        }
                    }
                };
                file.checks.push(Check {
                    name: name.into(),
                    line: n,
                    command: command.trim().into(),
                    env,
                    program,
                    args: words.collect(),
                });
                continue;
            }
            let words = split_words(line).map_err(|err| bad(n, err))?;
            match words
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .as_slice()
            {
                ["timeout", secs] => {
                    if file.timeout.is_some() {
                        return Err(bad(n, "timeout is set twice".into()));
                    }
                    file.timeout = Some(parse_secs(secs).map_err(|err| bad(n, err))?);
                }
                [word, ..] => {
                    let hint = keel_core::diag::suggest(word, ["timeout"])
                        .map_or_else(String::new, |s| format!("; did you mean {s:?}?"));
                    return Err(bad(
                        n,
                        format!(
                            "expected `NAME: COMMAND` or `timeout SECS`, got {line:?}{hint} \
                             (names use letters, digits, - and _)"
                        ),
                    ));
                }
                [] => unreachable!("the line is not empty"),
            }
        }
        if !header {
            return Err(bad(1, format!("empty file; start it with {HEADER:?}")));
        }
        if file.checks.is_empty() {
            return Err(Diagnostic::new(
                Code::BAD_VERIFY,
                format!("{path}: no checks; add one such as `test: cargo test`"),
            ));
        }
        Ok(file)
    }
}

pub fn parse_secs(text: &str) -> Result<Duration, String> {
    text.parse::<f64>()
        .ok()
        .filter(|s| *s > 0.0 && s.is_finite())
        .map(Duration::from_secs_f64)
        .ok_or_else(|| format!("expected a positive number of seconds, got {text:?}"))
}

/// Splits a command into words at whitespace. `'single'` quotes are literal;
/// `"double"` quotes take `\"` and `\\`. No variables, globs or pipes: write
/// `sh -c '...'` for those.
fn split_words(text: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut chars = text.chars().peekable();
    loop {
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        if chars.peek().is_none() {
            return Ok(words);
        }
        let mut word = String::new();
        while let Some(c) = chars.next_if(|c| !c.is_whitespace()) {
            match c {
                '\'' => loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => word.push(c),
                        None => return Err("unclosed ' quote".into()),
                    }
                },
                '"' => loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c @ ('"' | '\\')) => word.push(c),
                            Some(c) => word.extend(['\\', c]),
                            None => return Err("unclosed \" quote".into()),
                        },
                        Some(c) => word.push(c),
                        None => return Err("unclosed \" quote".into()),
                    }
                },
                c => word.push(c),
            }
        }
        words.push(word);
    }
}

/// `KEY=VALUE` with a shell-style variable name.
fn env_assignment(word: &str) -> Option<(String, String)> {
    let (key, value) = word.split_once('=')?;
    let mut chars = key.chars();
    let first = chars.next()?;
    (first.is_ascii_alphabetic() || first == '_')
        .then_some(())
        .filter(|()| chars.all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .map(|()| (key.into(), value.into()))
}

/// `keel.verify` in `start` or the nearest parent that has one.
fn find(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .map(|dir| dir.join(FILE_NAME))
        .find(|path| path.is_file())
}

/// Why a check failed.
#[derive(Debug, Clone, PartialEq)]
struct Failure {
    code: Code,
    message: String,
    excerpt: Vec<String>,
}

impl Failure {
    fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            excerpt: Vec::new(),
        }
    }
}

pub fn command(args: &VerifyArgs) -> Result<Output, Diagnostic> {
    let path = match &args.file {
        Some(path) => path.clone(),
        None => {
            let cwd = std::env::current_dir().code(Code::READ_FAILED)?;
            let found = find(&cwd).ok_or_else(|| {
                Diagnostic::new(
                    Code::BAD_VERIFY,
                    format!(
                        "no {FILE_NAME} in {} or its parents; create one starting with \
                         {HEADER:?}, then one `NAME: COMMAND` line per check",
                        cwd.display()
                    ),
                )
            })?;
            // Show paths relative to the current directory when possible.
            found
                .strip_prefix(&cwd)
                .map(Path::to_path_buf)
                .unwrap_or(found)
        }
    };
    let shown = path.display().to_string();
    let text = std::fs::read_to_string(&path)
        .map_err(|err| format!("could not read {shown}: {err}"))
        .code(Code::READ_FAILED)?;
    let file = VerifyFile::parse(&text, &shown)?;
    // Empty for a file in the current directory, so paths stay short.
    let base = path.parent().unwrap_or(Path::new("")).to_path_buf();
    let dir = if base.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        base.clone()
    };
    let timeout = args.timeout.or(file.timeout).unwrap_or(DEFAULT_TIMEOUT);

    for name in &args.checks {
        if !file.checks.iter().any(|c| &c.name == name) {
            let names = file.checks.iter().map(|c| c.name.as_str());
            let hint = keel_core::diag::suggest(name, names.clone())
                .map_or_else(String::new, |s| format!("; did you mean {s:?}?"));
            return Err(Diagnostic::new(
                Code::UNKNOWN_OPTION,
                format!(
                    "{shown} has no check {name:?}{hint} (checks: {})",
                    names.collect::<Vec<_>>().join(", ")
                ),
            ));
        }
    }

    if args.list {
        let checks: Vec<Value> = file
            .checks
            .iter()
            .map(|c| json!({ "name": c.name, "line": c.line, "command": c.command }))
            .collect();
        return Ok(Output {
            json: json!({
                "file": shown,
                "timeout": timeout.as_secs_f64(),
                "checks": checks,
            }),
            error: None,
        });
    }

    let log_dir = base.join(LOG_DIR);
    std::fs::create_dir_all(&log_dir)
        .map_err(|err| format!("creating {}: {err}", log_dir.display()))
        .code(Code::WRITE_FAILED)?;

    let started = Instant::now();
    let (mut passed, mut failed, mut skipped) = (Vec::new(), Vec::new(), Vec::new());
    // (check, failure, log) for the error line.
    let mut failures: Vec<(&Check, Failure)> = Vec::new();
    for check in &file.checks {
        let selected = args.checks.is_empty() || args.checks.contains(&check.name);
        if !selected || (args.fail_fast && !failures.is_empty()) {
            skipped.push(check.name.clone());
            continue;
        }
        let log = log_dir.join(format!("{}.log", check.name));
        if args.verbose {
            eprintln!("keel: verify: {}: {}", check.name, check.command);
        }
        let check_started = Instant::now();
        let failure = run(check, &dir, &log, timeout);
        let ms = check_started.elapsed().as_secs_f64() * 1000.0;
        match failure {
            None => {
                if args.verbose {
                    eprintln!("keel: verify: {} passed in {:.0} ms", check.name, ms);
                }
                passed.push(check.name.clone());
            }
            Some(failure) => {
                if args.verbose {
                    eprintln!(
                        "keel: verify: {} failed in {:.0} ms: error[{}]: {}",
                        check.name, ms, failure.code, failure.message
                    );
                }
                failed.push(json!({
                    "check": check.name,
                    "line": check.line,
                    "error_code": failure.code.to_string(),
                    "error": failure.message,
                    "excerpt": failure.excerpt,
                    "log": log,
                    "ms": round(ms),
                }));
                failures.push((check, failure));
            }
        }
    }

    let error = summarize(&shown, &failures);
    Ok(Output {
        json: json!({
            "file": shown,
            "passed": passed,
            "failed": failed,
            "skipped": skipped,
            "ms": round(started.elapsed().as_secs_f64() * 1000.0),
        }),
        error,
    })
}

/// The error for the whole run: the first failure that is about the
/// project, or else the first environment failure, naming the others.
fn summarize(path: &str, failures: &[(&Check, Failure)]) -> Option<Diagnostic> {
    let environment = |f: &Failure| f.code.exit_status() == 4;
    let (check, failure) = failures
        .iter()
        .find(|(_, f)| !environment(f))
        .or_else(|| failures.first())?;
    let others: Vec<&str> = failures
        .iter()
        .filter(|(c, _)| c.name != check.name)
        .map(|(c, _)| c.name.as_str())
        .collect();
    let more = match others.len() {
        0 => String::new(),
        1 => format!(" (1 more failed check: {})", others[0]),
        n => format!(" ({n} more failed checks: {})", others.join(", ")),
    };
    Some(Diagnostic::new(
        failure.code,
        format!(
            "{path}:{}: check {:?}: {}{more}",
            check.line, check.name, failure.message
        ),
    ))
}

/// Runs one check with its output in `log`; `None` if it passed.
fn run(check: &Check, dir: &Path, log: &Path, timeout: Duration) -> Option<Failure> {
    let write_failed =
        |err: std::io::Error| Failure::new(Code::WRITE_FAILED, format!("{}: {err}", log.display()));
    let mut file = match File::create(log) {
        Ok(file) => file,
        Err(err) => return Some(write_failed(err)),
    };
    if let Err(err) = writeln!(file, "$ {}", check.command) {
        return Some(write_failed(err));
    }
    let mut child = match Command::new(&check.program)
        .args(&check.args)
        .envs(check.env.iter().map(|(k, v)| (k, v)))
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            let message = if err.kind() == std::io::ErrorKind::NotFound {
                format!("{} not found; install it or fix the command", check.program)
            } else {
                format!("could not run {}: {err}", check.program)
            };
            let _ = writeln!(file, "# keel verify: {message}");
            return Some(Failure::new(Code::MISSING_TOOL, message));
        }
    };

    // Both streams go into the log as they arrive, so it reads like a
    // terminal; stdout's tail is kept for the Keel report.
    let shared = Arc::new(Mutex::new(file));
    let tail = Arc::new(Mutex::new(Vec::new()));
    let copiers = [
        copy(
            child.stdout.take().expect("piped"),
            &shared,
            Some(Arc::clone(&tail)),
        ),
        copy(child.stderr.take().expect("piped"), &shared, None),
    ];
    let note = |message: &str| {
        let _ = writeln!(
            shared.lock().expect("not poisoned"),
            "\n# keel verify: {message}"
        );
    };

    let status = match wait(&mut child, timeout) {
        Ok(Some(status)) => status,
        Ok(None) => {
            kill_tree(&mut child);
            // Not joined: a process that escaped may still hold a pipe open.
            drop(copiers);
            let message = format!(
                "still running after {} s and stopped; raise `timeout` in {FILE_NAME} \
                 or pass --timeout",
                timeout.as_secs_f64()
            );
            note(&message);
            let mut failure = Failure::new(Code::TIMED_OUT, message);
            failure.excerpt = excerpt(&read_log(log));
            return Some(failure);
        }
        Err(err) => {
            kill_tree(&mut child);
            return Some(Failure::new(
                Code::CHECK_FAILED,
                format!("waiting for {}: {err}", check.program),
            ));
        }
    };
    for copier in copiers {
        let _ = copier.join();
    }

    let stdout = String::from_utf8_lossy(&tail.lock().expect("not poisoned")).into_owned();
    if let Some(failure) = keel_report_error(&stdout) {
        return Some(failure);
    }
    if status.success() {
        return None;
    }
    let mut failure = Failure::new(
        Code::CHECK_FAILED,
        format!("{} {}", check.program, describe(status)),
    );
    failure.excerpt = excerpt(&read_log(log));
    Some(failure)
}

/// Copies `from` into the log until it closes, keeping the last
/// [`STDOUT_TAIL`] bytes in `tail`.
fn copy(
    mut from: impl Read + Send + 'static,
    log: &Arc<Mutex<File>>,
    tail: Option<Arc<Mutex<Vec<u8>>>>,
) -> std::thread::JoinHandle<()> {
    let log = Arc::clone(log);
    std::thread::spawn(move || {
        let mut buf = [0; 8192];
        while let Ok(n @ 1..) = from.read(&mut buf) {
            let _ = log.lock().expect("not poisoned").write_all(&buf[..n]);
            if let Some(tail) = &tail {
                let mut tail = tail.lock().expect("not poisoned");
                tail.extend_from_slice(&buf[..n]);
                let cut = tail.len().saturating_sub(STDOUT_TAIL);
                tail.drain(..cut);
            }
        }
    })
}

/// The exit status, or `None` once `timeout` has passed.
pub(crate) fn wait(child: &mut Child, timeout: Duration) -> std::io::Result<Option<ExitStatus>> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(None);
        }
        std::thread::sleep(left.min(Duration::from_millis(10)));
    }
}

fn describe(status: ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("exited with status {code}"),
        None => format!("was stopped ({status})"),
    }
}

fn read_log(log: &Path) -> String {
    std::fs::read(log)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

/// The failure a Keel report on the last line of stdout describes.
fn keel_report_error(stdout: &str) -> Option<Failure> {
    let last = stdout.lines().rev().find(|l| !l.trim().is_empty())?.trim();
    if !last.starts_with("{\"schema\":") {
        return None;
    }
    let report: Value = serde_json::from_str(last).ok()?;
    let message = report["error"].as_str()?;
    let code = report["error_code"]
        .as_str()
        .and_then(Code::parse)
        .unwrap_or(Code::CHECK_FAILED);
    Some(Failure::new(code, message))
}

/// The log lines most likely to explain a failure: compiler errors with
/// their location, panics with their message, failed tests, rustfmt diffs.
/// Falls back to the last lines.
fn excerpt(log: &str) -> Vec<String> {
    let lines: Vec<String> = log.lines().map(strip_ansi).collect();
    let mut picked: Vec<String> = Vec::new();
    let mut matched = 0;
    let mut pick = |line: &str, picked: &mut Vec<String>| {
        let line = line.trim();
        if line.is_empty() || picked.iter().any(|p| p == line) {
            return;
        }
        matched += 1;
        if picked.len() < EXCERPT_LINES {
            let mut line = line.to_string();
            if line.chars().count() > EXCERPT_WIDTH {
                line = line.chars().take(EXCERPT_WIDTH - 1).collect::<String>() + "…";
            }
            picked.push(line);
        }
    };
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        let next = |k: usize| lines.get(i + k).map_or("", |l| l.trim());
        if t.starts_with("error") {
            pick(t, &mut picked);
            if next(1).starts_with("--> ") {
                pick(next(1), &mut picked);
            }
        } else if t.contains("panicked at") {
            pick(t, &mut picked);
            // The panic message follows on its own lines.
            for k in 1..=2 {
                let n = next(k);
                if n.is_empty() || n.starts_with("note:") || n.starts_with("stack backtrace") {
                    break;
                }
                pick(n, &mut picked);
            }
        } else if t.starts_with("Diff in ")
            || t.starts_with("test result: FAILED")
            || (t.starts_with("test ") && t.ends_with("FAILED"))
        {
            pick(t, &mut picked);
        }
    }
    if picked.is_empty() {
        let last: Vec<&String> = lines
            .iter()
            .filter(|l| !l.trim().is_empty() && !l.starts_with("$ "))
            .collect();
        for line in &last[last.len().saturating_sub(3)..] {
            pick(line, &mut picked);
        }
    }
    if matched > picked.len() {
        picked.push(format!(
            "… {} more lines in the log",
            matched - picked.len()
        ));
    }
    picked
}

/// Drops terminal colour codes (`ESC [ ... letter`).
fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.next() == Some('[') {
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Stops a check and everything it started (cargo's test binaries, say).
pub(crate) fn kill_tree(child: &mut Child) {
    #[cfg(unix)]
    {
        let mut pids = vec![child.id()];
        let mut i = 0;
        while i < pids.len() {
            pids.extend(children(pids[i]));
            i += 1;
        }
        let _ = Command::new("kill")
            .arg("-KILL")
            .args(pids.iter().map(ToString::to_string))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(unix)]
fn children(pid: u32) -> Vec<u32> {
    let parse = |text: &str| -> Vec<u32> {
        text.split_whitespace()
            .filter_map(|p| p.parse().ok())
            .collect()
    };
    // Linux lists children per thread; elsewhere ask pgrep.
    if let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) {
        return tasks
            .flatten()
            .flat_map(|task| {
                parse(&std::fs::read_to_string(task.path().join("children")).unwrap_or_default())
            })
            .collect();
    }
    Command::new("pgrep")
        .args(["-P", &pid.to_string()])
        .output()
        .map(|out| parse(&String::from_utf8_lossy(&out.stdout)))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<VerifyFile, Diagnostic> {
        VerifyFile::parse(text, "keel.verify")
    }

    #[test]
    fn parses_checks_env_and_timeout() {
        let file = parse(
            "# required checks\nkeel-verify 1\ntimeout 90\n\n\
             fmt: cargo fmt --all --check\n\
             gpu-soft: WGPU_ADAPTER_NAME=llvmpipe cargo test -p keel-render\n\
             say: sh -c 'echo \"a b\"; exit 0' \"x\\\"y\" ''\n",
        )
        .unwrap();
        assert_eq!(file.timeout, Some(Duration::from_secs(90)));
        let names: Vec<&str> = file.checks.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["fmt", "gpu-soft", "say"]);
        let fmt = &file.checks[0];
        assert_eq!((fmt.line, fmt.program.as_str()), (5, "cargo"));
        assert_eq!(fmt.args, ["fmt", "--all", "--check"]);
        assert_eq!(fmt.command, "cargo fmt --all --check");
        let soft = &file.checks[1];
        assert_eq!(
            soft.env,
            [("WGPU_ADAPTER_NAME".to_string(), "llvmpipe".to_string())]
        );
        assert_eq!(soft.program, "cargo");
        assert_eq!(
            file.checks[2].args,
            ["-c", "echo \"a b\"; exit 0", "x\"y", ""]
        );
    }

    #[test]
    fn rejects_bad_files_with_the_line() {
        let cases = [
            ("", "keel.verify:1: empty file"),
            (
                "keel-verify 2\n",
                "keel.verify:1: expected \"keel-verify 1\"",
            ),
            ("keel-verify 1\n", "keel.verify: no checks"),
            (
                "keel-verify 1\na: x\na: y\n",
                "keel.verify:3: check \"a\" is already defined on line 2",
            ),
            (
                "keel-verify 1\na:\n",
                "keel.verify:2: check \"a\" has no command",
            ),
            (
                "keel-verify 1\na: X=1\n",
                "keel.verify:2: check \"a\" has no command",
            ),
            (
                "keel-verify 1\na: sh -c 'x\n",
                "keel.verify:2: unclosed ' quote",
            ),
            ("keel-verify 1\ntimeot 5\n", "did you mean \"timeout\"?"),
            (
                "keel-verify 1\ntimeout 0\n",
                "keel.verify:2: expected a positive number",
            ),
            (
                "keel-verify 1\ntimeout 5\ntimeout 6\n",
                "keel.verify:3: timeout is set twice",
            ),
            ("keel-verify 1\nmy check: x\n", "expected `NAME: COMMAND`"),
        ];
        for (text, wanted) in cases {
            let err = parse(text).unwrap_err();
            assert_eq!(err.code, Code::BAD_VERIFY, "{text:?}");
            assert!(err.message.contains(wanted), "{text:?}: {}", err.message);
        }
    }

    #[test]
    fn reads_the_keel_report_on_the_last_line() {
        let report = "noise\n{\"schema\":1,\"error_code\":\"E402\",\"error\":\"walk.scenario:7: expected x\"}\n";
        let failure = keel_report_error(report).unwrap();
        assert_eq!(failure.code, Code::EXPECT_FAILED);
        assert_eq!(failure.message, "walk.scenario:7: expected x");
        assert_eq!(
            keel_report_error("{\"schema\":1,\"error_code\":null,\"error\":null}\n"),
            None
        );
        assert_eq!(keel_report_error("test result: ok\n"), None);
        // A report that is not last is someone else's output.
        assert_eq!(
            keel_report_error("{\"schema\":1,\"error_code\":\"E402\",\"error\":\"x\"}\nmore\n"),
            None
        );
    }

    #[test]
    fn excerpts_compiler_errors_panics_and_failed_tests() {
        let log = "\
$ cargo test
   Compiling keel-core v0.1.0
\u{1b}[1m\u{1b}[31merror[E0425]\u{1b}[0m: cannot find value `x` in this scope
  --> crates/keel-core/src/lib.rs:3:5
   |
running 2 tests
test sim::tests::a ... ok
test sim::tests::b ... FAILED

---- sim::tests::b stdout ----

thread 'sim::tests::b' panicked at crates/keel-core/src/sim.rs:10:5:
assertion `left == right` failed
  left: 1
note: run with `RUST_BACKTRACE=1`

test result: FAILED. 1 passed; 1 failed; 0 ignored
error: test failed, to rerun pass `-p keel-core --lib`
";
        assert_eq!(
            excerpt(log),
            [
                "error[E0425]: cannot find value `x` in this scope",
                "--> crates/keel-core/src/lib.rs:3:5",
                "test sim::tests::b ... FAILED",
                "thread 'sim::tests::b' panicked at crates/keel-core/src/sim.rs:10:5:",
                "assertion `left == right` failed",
                "left: 1",
                "test result: FAILED. 1 passed; 1 failed; 0 ignored",
                "error: test failed, to rerun pass `-p keel-core --lib`",
            ]
        );
        assert_eq!(excerpt("$ x\na\n\nb\nc\nd\n"), ["b", "c", "d"]);
        let many: String = (0..20).map(|i| format!("error: e{i}\n")).collect();
        let lines = excerpt(&many);
        assert_eq!(lines.len(), EXCERPT_LINES + 1);
        assert_eq!(lines[EXCERPT_LINES], "… 12 more lines in the log");
    }

    #[test]
    fn prefers_project_failures_over_the_environment() {
        let file = parse("keel-verify 1\nweb: a\ntest: b\nfmt: c\n").unwrap();
        let [web, test, fmt] = &file.checks[..] else {
            unreachable!()
        };
        let failures = vec![
            (web, Failure::new(Code::MISSING_TOOL, "chrome not found")),
            (
                test,
                Failure::new(Code::CHECK_FAILED, "b exited with status 101"),
            ),
            (
                fmt,
                Failure::new(Code::CHECK_FAILED, "c exited with status 1"),
            ),
        ];
        let err = summarize("keel.verify", &failures).unwrap();
        assert_eq!(err.code, Code::CHECK_FAILED);
        assert_eq!(
            err.message,
            "keel.verify:3: check \"test\": b exited with status 101 \
             (2 more failed checks: web, fmt)"
        );
        let err = summarize("keel.verify", &failures[..1]).unwrap();
        assert_eq!(err.code.exit_status(), 4);
        assert_eq!(summarize("keel.verify", &[]), None);
    }
}
