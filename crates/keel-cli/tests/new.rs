//! `keel new` as a process: the project it creates passes its own
//! `keel verify` (fmt, clippy, tests and the scenario) unchanged.
//!
//! That test builds the project against this checkout (about 100 s cold,
//! a minute after an engine change, 2 s warm), so it is ignored by
//! `cargo test` and runs as the `new-project` check in `keel.verify`.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Run {
    status: i32,
    json: Value,
    stderr: String,
}

fn keel(dir: &Path, args: &[&str]) -> Run {
    let out = Command::new(env!("CARGO_BIN_EXE_keel"))
        .args(args)
        .current_dir(dir)
        // Shared between runs, so only the first one builds wgpu.
        .env("CARGO_TARGET_DIR", tmp().join("new-target"))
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

fn tmp() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
}

/// A fresh, missing directory for a project.
fn fresh(name: &str) -> PathBuf {
    let dir = tmp().join("new").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
    dir
}

#[test]
#[ignore = "builds a whole project: keel verify new-project"]
fn a_new_project_passes_its_own_checks() {
    let dir = fresh("coin-game");
    let run = keel(&tmp(), &["new", dir.to_str().unwrap()]);
    assert_eq!(run.status, 0, "{}", run.stderr);
    assert!(run.stderr.is_empty(), "{}", run.stderr);
    assert_eq!(run.json["name"], "coin-game");
    for file in ["AGENTS.md", "Cargo.lock", "keel.verify", "src/sim.rs"] {
        assert!(dir.join(file).is_file(), "{file}");
    }
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(manifest.contains("name = \"coin-game\""), "{manifest}");
    let agents = std::fs::read_to_string(dir.join("AGENTS.md")).unwrap();
    assert!(!agents.contains("{{"), "placeholders left: {agents}");

    let verify = keel(&dir, &["verify"]);
    assert_eq!(verify.status, 0, "{}\n{}", verify.json, verify.stderr);
    let passed: Vec<_> = verify.json["passed"].as_array().unwrap().clone();
    assert_eq!(passed, ["fmt", "clippy", "test", "coin"]);
}

#[test]
fn the_name_can_differ_from_the_directory() {
    let dir = fresh("Odd Dir");
    let run = keel(
        &tmp(),
        &["new", dir.to_str().unwrap(), "--name", "odd_game"],
    );
    assert_eq!(run.status, 0, "{}", run.stderr);
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(manifest.contains("name = \"odd_game\""), "{manifest}");
}

#[test]
fn an_existing_project_is_never_overwritten() {
    let dir = fresh("taken");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("notes.txt"), "mine").unwrap();
    let run = keel(&tmp(), &["new", dir.to_str().unwrap()]);
    assert_eq!(run.status, 2);
    assert_eq!(run.json["error_code"], "E104");
    assert!(run.stderr.starts_with("error[E104]: "), "{}", run.stderr);
    let names: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert_eq!(names.len(), 1, "nothing written");
}

#[test]
fn bad_names_and_checkouts_are_usage_errors() {
    let dir = fresh("Capital");
    let run = keel(&tmp(), &["new", dir.to_str().unwrap()]);
    assert_eq!(
        (run.status, run.json["error_code"].as_str()),
        (2, Some("E102"))
    );
    assert!(run.stderr.contains("--name"), "{}", run.stderr);
    assert!(!dir.exists());

    let dir = fresh("elsewhere");
    let run = keel(&tmp(), &["new", dir.to_str().unwrap(), "--keel", "/"]);
    assert_eq!(
        (run.status, run.json["error_code"].as_str()),
        (2, Some("E102"))
    );
    assert!(run.stderr.contains("not a Keel checkout"), "{}", run.stderr);
    assert!(!dir.exists());
}
