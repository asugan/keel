use serde_json::Value;
use std::{fs, process::Command};

#[test]
fn context_keeps_test_evidence_when_source_overflows() {
    let root = std::env::temp_dir().join(format!("keel-context-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    for dir in ["src/game", "scenarios", "target"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    fs::write(
        root.join("Cargo.toml"),
        "[dependencies]\nkeel-app = '1'\n[profile.dev]\ndebug = 0",
    )
    .unwrap();
    fs::write(
        root.join("keel.verify"),
        "keel-verify 1\n# skip: comment\ncoin: cargo test\n",
    )
    .unwrap();
    fs::write(
        root.join("src/game/sim.rs"),
        format!(
            "// start\nself.score += 1;\n{}",
            format!("// SCORE {}\n", "🪙".repeat(100)).repeat(100)
        ),
    )
    .unwrap();
    fs::write(root.join("scenarios/coin.scenario"), "expect 76 score = 1").unwrap();
    fs::write(root.join("target/ignored.rs"), [255]).unwrap();
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_keel"))
            .current_dir(&root)
            .arg("context")
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        assert!(out.stdout.len() <= 4096);
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let map = run(&[]);
    assert_eq!(map["checks"]["rows"], serde_json::json!(["coin"]));
    assert_eq!(
        map["dependencies"]["rows"],
        serde_json::json!(["keel-app = '1'"])
    );
    assert!(
        map["source"]["rows"][0]
            .as_str()
            .unwrap()
            .ends_with("102 lines")
    );
    let hits = run(&["Score"]);
    assert_eq!(hits, run(&["score"]));
    assert!(
        hits["source"]["rows"][0]
            .as_str()
            .unwrap()
            .ends_with(":2: self.score += 1;")
    );
    assert!(hits["source"]["omitted"].as_u64().unwrap() > 0);
    assert!(
        hits["tests"]["rows"][0]
            .as_str()
            .unwrap()
            .ends_with(":1: expect 76 score = 1")
    );
    assert_eq!(run(&["absent"])["source"]["rows"], serde_json::json!([]));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn nested_map_tracks_roles_not_starter_names() {
    let root = std::env::temp_dir().join(format!("keel-renamed-{}", std::process::id()));
    let nested = root.join("src/game");
    fs::create_dir_all(&nested).unwrap();
    fs::create_dir_all(root.join("tests")).unwrap();
    for (path, text) in [
        (
            "Cargo.toml",
            "[dependencies]\nkeel-app = { path = 'engine' }",
        ),
        (
            "keel.verify",
            "keel-verify 1\nfinish: cargo run -- --scenario tests/end.scenario",
        ),
        (
            "src/game/world.rs",
            "impl keel_core::Simulation for World {}",
        ),
        ("src/art.rs", "impl keel_app::Game for Screen {}"),
        ("tests/end.scenario", "keel-scenario 1\nticks 2"),
        ("engine/src/lib.rs", "impl Game for Dependency {}"),
    ] {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    let out = Command::new(env!("CARGO_BIN_EXE_keel"))
        .current_dir(&nested)
        .arg("context")
        .output()
        .unwrap();
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let map: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(map["root"], "../..");
    assert_eq!(
        map["source"]["rows"],
        serde_json::json!([
            "src/art.rs: view, 1 lines",
            "src/game/world.rs: simulation, 1 lines"
        ])
    );
    assert_eq!(
        map["tests"]["rows"][0],
        "tests/end.scenario: scenario, 2 lines"
    );
    assert_eq!(
        map["commands"]["rows"][0],
        "finish: cargo run -- --scenario tests/end.scenario"
    );
    fs::remove_dir_all(root).unwrap();
}
