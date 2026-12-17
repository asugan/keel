//! `keel verify` as a process, with checks written as `sh -c` commands.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::Value;

struct Run {
    status: i32,
    json: Value,
    stderr: String,
}

/// A fresh project directory holding `keel.verify` with `checks`.
fn project(name: &str, checks: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("verify-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub/deeper")).unwrap();
    std::fs::write(dir.join("keel.verify"), format!("keel-verify 1\n{checks}")).unwrap();
    dir
}

fn keel(dir: &Path, args: &[&str]) -> Run {
    let out = Command::new(env!("CARGO_BIN_EXE_keel"))
        .arg("verify")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(stdout.lines().count(), 1, "one JSON line: {stdout}");
    Run {
        status: out.status.code().unwrap_or(-1),
        json: serde_json::from_str(&stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    }
}

fn names(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect()
}

#[test]
fn passing_checks_print_a_short_summary() {
    let dir = project(
        "pass",
        "# comments and blank lines are fine\n\n\
         hello: sh -c 'echo hello from $WHO; echo to stderr >&2'\n\
         env: WHO=keel sh -c 'test \"$WHO\" = keel'\n\
         report: sh -c 'echo \"{\\\"schema\\\":1,\\\"error_code\\\":null,\\\"error\\\":null}\"'\n",
    );
    // Found from a subdirectory; paths stay relative to where it was found.
    let run = keel(&dir.join("sub/deeper"), &[]);
    assert_eq!(run.status, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "", "success is quiet on stderr");
    assert_eq!(names(&run.json["passed"]), ["hello", "env", "report"]);
    assert_eq!(run.json["failed"], Value::Array(vec![]));
    assert_eq!(run.json["error_code"], Value::Null);
    let log = std::fs::read_to_string(dir.join("target/keel/verify/hello.log")).unwrap();
    assert!(log.starts_with("$ sh -c 'echo hello"), "{log}");
    assert!(
        log.contains("hello from\n") && log.contains("to stderr"),
        "{log}"
    );
    // Short enough for an agent to read every time.
    let line = run.json.to_string();
    assert!(line.len() < 260, "{} bytes: {line}", line.len());
}

#[test]
fn failures_carry_their_code_excerpt_and_log() {
    let dir = project(
        "fail",
        "browser: no-such-program-for-keel --run\n\
         plain: sh -c 'echo compiling; echo \"error: expected one thing\" >&2; exit 3'\n\
         scenario: sh -c 'echo \"{\\\"schema\\\":1,\\\"error_code\\\":\\\"E402\\\",\\\"error\\\":\\\"walk.scenario:7: expected x > 1 at tick 60, got 0\\\"}\"; echo \"error[E402]: walk\" >&2; exit 1'\n\
         after: true\n",
    );
    let run = keel(&dir, &[]);
    assert_eq!(run.status, 1, "a project failure outranks the missing tool");
    assert_eq!(run.json["error_code"], "E404");
    assert_eq!(
        run.json["error"],
        "keel.verify:3: check \"plain\": sh exited with status 3 \
         (2 more failed checks: browser, scenario)"
    );
    assert_eq!(
        run.stderr.trim_end(),
        format!("error[E404]: {}", run.json["error"].as_str().unwrap())
    );
    assert_eq!(names(&run.json["passed"]), ["after"]);
    let failed = run.json["failed"].as_array().unwrap();
    let codes: Vec<&str> = failed
        .iter()
        .map(|f| f["error_code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["E507", "E404", "E402"]);
    assert_eq!(failed[1]["excerpt"][0], "error: expected one thing");
    assert_eq!(failed[1]["log"], "target/keel/verify/plain.log");
    assert_eq!(
        failed[2]["error"],
        "walk.scenario:7: expected x > 1 at tick 60, got 0"
    );

    // Only the selected checks, in file order, and nothing after the first
    // failure.
    let run = keel(&dir, &["--fail-fast", "after", "plain", "scenario"]);
    assert_eq!(run.status, 1);
    assert_eq!(names(&run.json["passed"]), Vec::<&str>::new());
    assert_eq!(
        names(&run.json["skipped"]),
        ["browser", "scenario", "after"]
    );
    assert_eq!(
        run.json["error"],
        "keel.verify:3: check \"plain\": sh exited with status 3"
    );

    // Only the environment failed: status 4, the check did not run.
    let run = keel(&dir, &["browser"]);
    assert_eq!(
        (run.status, run.json["error_code"].as_str()),
        (4, Some("E507"))
    );
}

#[test]
fn a_check_that_hangs_is_stopped_with_its_children() {
    let dir = project(
        "hang",
        "timeout 0.5\nhang: sh -c 'sleep 30 & echo $! > sleeper.pid; wait'\n",
    );
    let started = Instant::now();
    let run = keel(&dir, &[]);
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(
        (run.status, run.json["error_code"].as_str()),
        (4, Some("E505"))
    );
    assert!(
        run.json["error"]
            .as_str()
            .unwrap()
            .contains("still running after 0.5 s"),
        "{}",
        run.json
    );
    if Path::new("/proc").is_dir() {
        let pid = std::fs::read_to_string(dir.join("sleeper.pid")).unwrap();
        let alive = Path::new("/proc").join(pid.trim());
        // Killed, possibly not yet reaped by init.
        std::thread::sleep(Duration::from_millis(100));
        let state = std::fs::read_to_string(alive.join("stat")).unwrap_or_default();
        assert!(state.is_empty() || state.contains(") Z"), "{state}");
    }
    // --timeout overrides the file.
    let run = keel(&dir, &["--timeout", "0.2"]);
    assert!(run.json["error"].as_str().unwrap().contains("after 0.2 s"));
}

#[test]
fn usage_and_file_errors_have_their_codes() {
    let dir = project("usage", "test: true\nlint: true\n");
    let run = keel(&dir, &["tset"]);
    assert_eq!(
        (run.status, run.json["error_code"].as_str()),
        (2, Some("E101"))
    );
    assert!(
        run.json["error"]
            .as_str()
            .unwrap()
            .contains("no check \"tset\"; did you mean \"test\"?"),
        "{}",
        run.json
    );

    let run = keel(&dir, &["--list"]);
    assert_eq!(run.status, 0);
    assert_eq!(run.json["checks"][1]["command"], "true");
    assert_eq!(run.json["checks"][1]["line"], 3);
    assert_eq!(run.json["timeout"], 600.0);

    std::fs::write(dir.join("keel.verify"), "keel-verify 1\ntest true\n").unwrap();
    let run = keel(&dir, &[]);
    assert_eq!(
        (run.status, run.json["error_code"].as_str()),
        (3, Some("E308"))
    );
    assert!(
        run.stderr.starts_with("error[E308]: keel.verify:2: "),
        "{}",
        run.stderr
    );

    // Outside the workspace, which has its own keel.verify.
    let empty = std::env::temp_dir().join(format!("keel-verify-none-{}", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    let run = keel(&empty, &[]);
    if !std::env::temp_dir().join("keel.verify").exists() {
        assert_eq!(
            (run.status, run.json["error_code"].as_str()),
            (3, Some("E308"))
        );
        assert!(
            run.json["error"]
                .as_str()
                .unwrap()
                .contains("no keel.verify in ")
        );
    }
    let run = keel(&empty, &["--file", "missing.verify"]);
    assert_eq!(
        (run.status, run.json["error_code"].as_str()),
        (3, Some("E301"))
    );
    let _ = std::fs::remove_dir_all(&empty);
}
