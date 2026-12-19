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
    keel_with(dir, args, &[])
}

fn keel_with(dir: &Path, args: &[&str], env: &[(&str, &Path)]) -> Run {
    let out = Command::new(env!("CARGO_BIN_EXE_keel"))
        .args(args)
        .current_dir(dir)
        .envs(env.iter().copied())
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

    assert!(agents.contains("keel context"));
    let map = keel(&dir.join("src"), &["context"]);
    assert_eq!(map.status, 0, "{}", map.stderr);
    assert_eq!(map.json["root"], "..");
    assert_eq!(map.json["manifest"], "Cargo.toml");
    assert_eq!(map.json["verification"], "keel.verify");
    for (section, prefix) in [
        ("source", "src/sim.rs: simulation,"),
        ("source", "src/view.rs: view,"),
        ("tests", "scenarios/coin.scenario: scenario,"),
        (
            "commands",
            "coin: cargo run -q -- --scenario scenarios/coin.scenario",
        ),
    ] {
        assert!(
            map.json[section]["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row.as_str().unwrap().starts_with(prefix)),
            "{}",
            map.json
        );
    }

    let verify = keel(&dir, &["verify"]);
    assert_eq!(verify.status, 0, "{}\n{}", verify.json, verify.stderr);
    let passed: Vec<_> = verify.json["passed"].as_array().unwrap().clone();
    assert_eq!(passed, ["fmt", "clippy", "test", "coin"]);

    let docs = keel(&dir, &["docs", "scenario", "--example"]);
    assert_eq!(docs.status, 0, "{}", docs.stderr);
    let example = docs.json["example"].as_str().unwrap();
    let path = "scenarios/walk.scenario";
    let run = |text: &str| {
        std::fs::write(dir.join(path), text).unwrap();
        Command::new("cargo")
            .args(["run", "-q", "--", "--scenario", path])
            .current_dir(&dir)
            .env("CARGO_TARGET_DIR", tmp().join("new-target"))
            .output()
            .unwrap()
    };
    let pass = run(example);
    assert!(
        pass.status.success(),
        "{}",
        String::from_utf8_lossy(&pass.stderr)
    );
    let expected = "expect 76 score = 1";
    let line = example.lines().position(|s| s == expected).unwrap() + 1;
    let fail = run(&example.replace(expected, "expect 76 score = 0"));
    assert_eq!(fail.status.code(), Some(1));
    std::fs::write(dir.join("failure.json"), fail.stdout).unwrap();
    let diagnosis = keel(&dir, &["diagnose", "failure.json"]);
    assert_eq!(diagnosis.status, 0, "{}", diagnosis.stderr);
    assert_eq!(diagnosis.json["code"], "E402");
    assert_eq!(diagnosis.json["docs"], "keel docs scenario --example");
    assert!(
        diagnosis.json["message"]
            .as_str()
            .unwrap()
            .contains(&format!("{path}:{line}:"))
    );
    let stderr = String::from_utf8(fail.stderr).unwrap();
    assert!(
        stderr.contains(&format!(
            "error[E402]: {path}:{line}: expected score = 0 at tick 76, got 1"
        )),
        "{stderr}"
    );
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
fn a_project_becomes_a_git_repository_unless_it_is_inside_one() {
    // Git must not look above target/tmp/new, which is inside Keel's repository.
    let ceiling = tmp().join("new");
    let env = [("GIT_CEILING_DIRECTORIES", ceiling.as_path())];

    let dir = fresh("git-own");
    let run = keel_with(&tmp(), &["new", dir.to_str().unwrap()], &env);
    assert_eq!(run.status, 0, "{}", run.stderr);
    assert_eq!(run.json["git"], "initialized");
    assert!(dir.join(".git").is_dir());

    let dir = fresh("git-none");
    let run = keel_with(&tmp(), &["new", dir.to_str().unwrap(), "--no-git"], &env);
    assert_eq!(run.json["git"], "skipped");
    assert!(!dir.join(".git").exists());

    let outer = fresh("git-outer");
    std::fs::create_dir_all(&outer).unwrap();
    let init = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&outer)
        .status();
    assert!(init.unwrap().success());
    let dir = outer.join("game");
    let run = keel_with(&tmp(), &["new", dir.to_str().unwrap()], &env);
    assert_eq!(run.json["git"], "inside a repository");
    assert!(!dir.join(".git").exists());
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
