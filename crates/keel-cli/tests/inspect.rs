use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};

fn snapshot(ticks: u64, state: Value) -> Value {
    json!({"schema":1,"seed":0,"tick_hz":60,"content":null,"settings":{},"ticks":ticks,"checkpoint":"09d08ed03e3abaae","state":state,"error_code":null,"error":null})
}

fn run(report: &Value, args: &[&str], status: i32) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_keel"))
        .args(["inspect", "-"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(report.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(status), "{out:?}");
    assert_eq!(out.stderr.is_empty(), status == 0);
    assert!(out.stdout.len() < 4096);
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn summary_and_exact_group_selection_are_bounded() {
    let mut report = snapshot(10, json!({"hp":2,"enemy.len":1000,"paused":false}));
    for n in 0..1000 {
        report["state"][format!("enemy.{n}.hp")] = n.into();
    }
    let summary = run(&report, &[], 0);
    assert_eq!(
        summary["summary"],
        json!({"hp":2,"enemy.*":{"len":1000,"fields":1001},"paused":false})
    );
    let selected = run(&report, &["--fields", "enemy.1,paused"], 0);
    assert_eq!(selected["state"], json!({"enemy.1.hp":1,"paused":false}));
    let all = run(&report, &["--fields", "*"], 0);
    assert_eq!(
        all["omitted"].as_u64().unwrap() as usize + all["state"].as_object().unwrap().len(),
        1003
    );
    let typo = run(&report, &["--fields", "enmey"], 3);
    assert_eq!(typo["error_code"], "E307");
    assert!(
        typo["error"]
            .as_str()
            .unwrap()
            .contains("did you mean enemy?")
    );
}

#[test]
fn compares_the_union_and_rejects_bad_snapshots() {
    let path = std::env::temp_dir().join(format!("keel-inspect-{}.json", std::process::id()));
    let old = snapshot(5, json!({"mark.x":3,"hp":10,"score":1}));
    fs::write(&path, old.to_string()).unwrap();
    let mut now = snapshot(6, json!({"hp":8,"score":1,"paused":true}));
    let args = ["--since", path.to_str().unwrap()];
    assert_eq!(
        run(&now, &args, 0)["changes"],
        json!({"hp":[10,8],"mark.x":[3,null],"paused":[null,true]})
    );
    assert_eq!(
        run(&now, &[args[0], args[1], "--fields", "mark"], 0)["changes"],
        json!({"mark.x":[3,null]})
    );
    for (key, value) in [
        ("ticks", json!(4)),
        ("seed", json!(1)),
        ("state", Value::Null),
        ("checkpoint", json!("bad")),
    ] {
        now[key] = value;
        assert_eq!(run(&now, &args, 3)["error_code"], "E314");
        now[key] = old[key].clone();
    }
    fs::remove_file(path).unwrap();
}
