use std::process::Command;

fn docs(args: &[&str], status: i32) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_keel"))
        .current_dir(std::env::temp_dir())
        .arg("docs")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(status));
    assert_eq!(out.stderr.is_empty(), status == 0);
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["schema"], 1);
    json
}

#[test]
fn offline_reference_is_short_until_an_example_is_requested() {
    let index = docs(&[], 0);
    assert_eq!(index["version"], env!("CARGO_PKG_VERSION"));
    assert!(
        index["topics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t == "camera")
    );
    let camera = docs(&["Draw::camera"], 0);
    assert!(
        camera["summary"]
            .as_str()
            .unwrap()
            .contains("Camera2d::new")
    );
    assert!(camera.get("example").is_none());
    let full = docs(&["camera", "--example"], 0);
    let code = full["example"].as_str().unwrap();
    assert!(code.starts_with("d.camera("));
    assert!(code.contains("d.visible()"));
    assert!(!code.contains("# "));
}

#[test]
fn scenario_is_discoverable_and_preserves_file_comments_and_newlines() {
    let index = docs(&[], 0);
    assert!(
        index["topics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t == "scenario")
    );
    let err = docs(&["scenaro"], 2);
    assert!(
        err["error"]
            .as_str()
            .unwrap()
            .contains("did you mean \"scenario\"")
    );
    let full = docs(&["scenario", "--example"], 0);
    let file = full["example"].as_str().unwrap();
    assert!(file.starts_with("keel-scenario 1\n# "));
    assert!(file.ends_with('\n'));
    assert!(!file.contains("```") && !file.contains("cargo run"));
}

#[test]
fn typos_suggest_a_topic_and_bad_flags_fail() {
    let err = docs(&["camrea"], 2);
    assert_eq!(err["error_code"], "E102");
    assert!(err["error"].as_str().unwrap().contains("camera"));
    docs(&["camera", "--examples"], 2);
}
