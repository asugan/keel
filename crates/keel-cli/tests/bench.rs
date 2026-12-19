//! `keel bench run` as a process, on a tiny project with a fake agent: a
//! shell script that behaves like `pi -p` (fixes the project or not, and
//! writes a session log).
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// A git repository whose `keel verify` fails while `broken` exists, with a
/// task that creates `broken` and accepts only its removal.
fn project(name: &str, agent_fixes: bool) -> (PathBuf, PathBuf) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("bench-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("repo");
    let task = repo.join("bench/tasks/fix");
    std::fs::create_dir_all(task.join("accept")).unwrap();
    std::fs::write(
        repo.join("keel.verify"),
        "keel-verify 1\nfixed: sh -c 'test ! -f broken'\n",
    )
    .unwrap();
    std::fs::write(repo.join("README"), "a project\n").unwrap();
    std::fs::write(repo.join(".gitignore"), "/out\n").unwrap();
    std::fs::write(task.join("prompt.md"), "Fix the project.\n").unwrap();
    std::fs::write(
        task.join("setup.patch"),
        "diff --git a/broken b/broken\nnew file mode 100644\n--- /dev/null\n+++ b/broken\n@@ -0,0 +1 @@\n+oops\n",
    )
    .unwrap();
    std::fs::write(task.join("accept/expected"), "a project\n").unwrap();
    std::fs::write(
        task.join("accept.verify"),
        "keel-verify 1\n\
         gone: sh -c 'test ! -f broken'\n\
         hidden: sh -c 'test ! -e bench && cmp README accept/expected'\n\
         headless: sh -c 'test -z \"$DISPLAY$WAYLAND_DISPLAY\" && test \"$BENCH_X\" = 1'\n\
         untouched: git diff --exit-code --stat refs/bench/start -- keel.verify\n\
         path: sh -c 'test \"$(command -v keel)\" = \"$PWD-bin/keel\"'\n",
    )
    .unwrap();

    // Writes a two-request session where the agent runs verify, then edits.
    let fix = if agent_fixes { "rm broken" } else { ":" };
    let agent = dir.join("fake-pi");
    std::fs::write(
        &agent,
        format!(
            r#"#!/bin/sh
set -e
test -z "$DISPLAY$WAYLAND_DISPLAY$PI_SESSION_FILE"
test "$BENCH_X" = 1
test "$CARGO_BUILD_JOBS" = 1
if test -d /run/systemd/system; then
  group=/sys/fs/cgroup$(cut -d: -f3 /proc/self/cgroup)
  test "$(cat "$group/memory.high")" -le 3221225472
  test "$(cat "$group/memory.max")" -le 5368709120
  test "$(cat "$group/memory.swap.max")" -le 268435456
  test "$(cat "$group/memory.oom.group")" = 1
fi
test ! -e bench
while [ $# -gt 1 ]; do
  if [ "$1" = --session-dir ]; then dir=$2; fi
  shift
done
test "$1" = "Fix the project."
{fix}
mkdir -p "$dir"
cat > "$dir/s.jsonl" <<'EOF'
{{"type":"session","version":3,"id":"s","timestamp":"t","cwd":"/w"}}
{{"type":"model_change","id":"a","parentId":null,"timestamp":"t","provider":"fake","modelId":"m1"}}
{{"type":"message","id":"b","parentId":"a","timestamp":"t","message":{{"role":"user","content":"Fix the project.","timestamp":1000}}}}
{{"type":"message","id":"c","parentId":"b","timestamp":"t","message":{{"role":"assistant","content":[{{"type":"toolCall","id":"1","name":"bash","arguments":{{"command":"keel verify"}}}}],"usage":{{"input":50,"output":5}},"stopReason":"toolUse","durationMs":100,"timestamp":1000}}}}
{{"type":"message","id":"d","parentId":"c","timestamp":"t","message":{{"role":"toolResult","toolCallId":"1","toolName":"bash","content":[{{"type":"text","text":"failed"}}],"isError":true,"durationMs":50,"timestamp":1150}}}}
{{"type":"message","id":"e","parentId":"d","timestamp":"t","message":{{"role":"assistant","content":[{{"type":"text","text":"Done."}}],"usage":{{"input":60,"output":10}},"stopReason":"stop","durationMs":100,"timestamp":1200}}}}
EOF
echo Done.
"#
        ),
    )
    .unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();

    let git = |args: &[&str]| {
        let ok = Command::new("git")
            .args(args)
            .current_dir(&repo)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-q",
        "-m",
        "init",
    ]);
    (dir, agent)
}

fn bench(dir: &Path, agent: &Path) -> (i32, Value, String) {
    bench_with(dir, agent, "bench/tasks/fix", &[])
}

fn bench_with(dir: &Path, agent: &Path, task: &str, extra: &[&str]) -> (i32, Value, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_keel"))
        .args(["bench", "run", task, "--agent"])
        .arg(agent)
        .args(["--env", "BENCH_X=1", "--work"])
        .arg(dir.join("work"))
        // Relative to the project, not to the work directory the agent runs in.
        .args(["--out", "out"])
        .args(extra)
        .env("DISPLAY", ":99")
        .env("PI_SESSION_FILE", "/parent/session.jsonl")
        .current_dir(dir.join("repo"))
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(stdout.lines().count(), 1, "one JSON line: {stdout}");
    (
        out.status.code().unwrap_or(-1),
        serde_json::from_str(&stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

/// A fake agent that runs `body`; `$dir` is its session directory.
fn agent_script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let agent = dir.join(name);
    std::fs::write(
        &agent,
        format!(
            "#!/bin/sh\nwhile [ $# -gt 1 ]; do\n  if [ \"$1\" = --session-dir ]; then dir=$2; fi\n  shift\ndone\n{body}\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    agent
}

/// A session of one request that used 1,000 tokens.
const SESSION: &str = r#"mkdir -p "$dir"
cat > "$dir/s.jsonl" <<'EOF'
{"type":"session","version":3,"id":"s","timestamp":"t","cwd":"/w"}
{"type":"model_change","id":"a","parentId":null,"timestamp":"t","provider":"fake","modelId":"m1"}
{"type":"message","id":"b","parentId":"a","timestamp":"t","message":{"role":"user","content":"Fix the project.","timestamp":1000}}
{"type":"message","id":"c","parentId":"b","timestamp":"t","message":{"role":"assistant","content":[{"type":"text","text":"Thinking."}],"usage":{"input":990,"output":10},"stopReason":"stop","durationMs":100,"timestamp":1000}}
EOF"#;

fn read_trace(dir: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(dir.join("repo/out/trace.json")).unwrap())
        .unwrap()
}

#[test]
fn an_accepted_run_writes_its_trace() {
    let (dir, agent) = project("accepted", true);
    let (status, json, stderr) = bench(&dir, &agent);
    assert_eq!(status, 0, "{json} {stderr}");
    assert_eq!(stderr, "");
    assert_eq!(json["accepted"], true);
    assert_eq!(json["outcome"], "accepted");
    assert_eq!(json["task"], "fix");
    assert_eq!(json["model"], "fake/m1");
    assert_eq!(json["tokens"], 125);
    assert_eq!(json["requests"], 2);

    let trace: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("repo/out/trace.json")).unwrap())
            .unwrap();
    // The warm-up saw the problem the agent had to fix.
    assert_eq!(trace["before"]["passed"], false);
    assert_eq!(trace["before"]["report"]["failed"][0]["check"], "fixed");
    assert_eq!(trace["changes"][0]["path"], "broken");
    assert_eq!(trace["changes"][0]["removed"], 1);
    assert_eq!(trace["checks"]["verify"]["failed"], 1);
    assert_eq!(trace["retries"], 0);
    assert_eq!(trace["agent_exit"], 0);
    assert_eq!(trace["env"][0], "BENCH_X=1");
    assert_eq!(trace["prompt"], "Fix the project.");
    assert_eq!(trace["accept"]["passed"].as_array().unwrap().len(), 5);
    assert_eq!(trace["project"]["kind"], "copy");
    assert_eq!(trace["engine_lookups"], Value::Null);
    assert_eq!(trace["start_tree"].as_str().unwrap().len(), 40);
    assert!(dir.join("repo/out/changes.diff").is_file());
    assert!(dir.join("repo/out/logs/hidden.log").is_file());
}

#[test]
fn a_rejected_run_still_has_a_trace() {
    let (dir, agent) = project("rejected", false);
    let (status, json, stderr) = bench(&dir, &agent);
    assert_eq!(status, 1, "{json}");
    assert_eq!(json["error_code"], "E405");
    assert_eq!(json["outcome"], "rejected");
    assert_eq!(json["accepted"], false);
    assert_eq!(json["failed"], serde_json::json!(["gone"]));
    assert!(stderr.starts_with("error[E405]: task fix:"), "{stderr}");
    assert!(dir.join("repo/out/trace.json").is_file());

    // A second run reuses the work directory from scratch.
    let (status, json, _) = bench(&dir, &agent);
    assert_eq!(status, 1, "{json}");
}

#[test]
fn a_run_without_a_session_is_still_recorded() {
    let (dir, _) = project("no-session", true);
    let agent = agent_script(&dir, "silent-pi", "rm broken; echo no model >&2; exit 0");
    let (status, json, stderr) = bench(&dir, &agent);
    assert_eq!(status, 4, "{json}");
    assert_eq!(json["error_code"], "E509");
    assert_eq!(json["outcome"], "no_session");
    assert!(stderr.contains("left no session"), "{stderr}");
    // The result is checked anyway; the cost is unknown, not zero.
    assert_eq!(json["accepted"], true);
    assert_eq!(json["tokens"], Value::Null);
    let trace = read_trace(&dir);
    assert_eq!(trace["outcome"], "no_session");
    assert_eq!(trace["session"], Value::Null);
    assert_eq!(trace["tokens"], Value::Null);
    assert_eq!(trace["agent_exit"], 0);
    assert_eq!(trace["changes"][0]["path"], "broken");
}

#[test]
fn a_timeout_is_recorded_with_its_session() {
    let (dir, _) = project("timeout", true);
    let agent = agent_script(&dir, "slow-pi", &format!("{SESSION}\nexec sleep 60"));
    let (status, json, _) = bench_with(&dir, &agent, "bench/tasks/fix", &["--timeout", "2"]);
    assert_eq!(status, 4, "{json}");
    assert_eq!(json["error_code"], "E505");
    assert_eq!(json["outcome"], "timed_out");
    assert_eq!(json["tokens"], 1000);
    let trace = read_trace(&dir);
    assert_eq!(trace["outcome"], "timed_out");
    assert_eq!(trace["agent_exit"], Value::Null);
    assert_eq!(trace["accepted"], false);
}

#[test]
fn the_token_ceiling_stops_the_agent() {
    let (dir, _) = project("tokens", true);
    let agent = agent_script(&dir, "costly-pi", &format!("{SESSION}\nexec sleep 60"));
    let started = std::time::Instant::now();
    let (status, json, stderr) =
        bench_with(&dir, &agent, "bench/tasks/fix", &["--max-tokens", "999"]);
    assert!(started.elapsed().as_secs() < 30, "stopped early");
    assert_eq!(status, 4, "{json}");
    assert_eq!(json["error_code"], "E511");
    assert_eq!(json["outcome"], "token_limit");
    assert!(stderr.contains("used 1000 tokens"), "{stderr}");
    let trace = read_trace(&dir);
    assert_eq!(trace["max_tokens"], 999);
    assert_eq!(trace["tokens"]["total"], 1000);

    // A fast agent can finish between polls. Even a correct fix then fails the budget.
    let fast = agent_script(&dir, "fast-pi", &format!("rm broken\n{SESSION}"));
    let (status, json, _) = bench_with(&dir, &fast, "bench/tasks/fix", &["--max-tokens", "999"]);
    assert_eq!(status, 4, "{json}");
    assert_eq!(json["outcome"], "token_limit");
    assert_eq!(json["accepted"], true);

    // Under the ceiling the agent finishes normally.
    let agent = agent_script(&dir, "cheap-pi", &format!("rm broken\n{SESSION}"));
    let (status, json, _) = bench_with(&dir, &agent, "bench/tasks/fix", &["--max-tokens", "1000"]);
    assert_eq!(status, 0, "{json}");
    assert_eq!(json["outcome"], "accepted");
}

/// A task that starts from `bench/starters/s`: a project of another engine
/// with its own warm-up, shared acceptance tools and lookup markers.
#[test]
fn a_starter_task_gets_the_starter_and_not_keel() {
    let (dir, _) = project("starter", true);
    let repo = dir.join("repo");
    let starter = repo.join("bench/starters/s");
    std::fs::create_dir_all(starter.join("project/src")).unwrap();
    std::fs::create_dir_all(starter.join("accept")).unwrap();
    std::fs::write(starter.join("project/src/game.txt"), "a game\n").unwrap();
    std::fs::write(starter.join("project/.gitignore"), "/deps\n").unwrap();
    std::fs::create_dir_all(starter.join("project/deps")).unwrap();
    std::fs::write(starter.join("project/deps/ignored"), "x\n").unwrap();
    std::fs::write(
        starter.join("warm.verify"),
        "keel-verify 1\ninstall: sh -c 'mkdir -p deps && echo installed > deps/engine'\n",
    )
    .unwrap();
    std::fs::write(starter.join("accept/tool"), "shared\n").unwrap();
    std::fs::write(starter.join("lookups"), "# engine source\ndeps/engine\n").unwrap();
    let task = repo.join("bench/tasks/other");
    std::fs::create_dir_all(task.join("accept")).unwrap();
    std::fs::write(task.join("project"), "starter s\n").unwrap();
    std::fs::write(task.join("prompt.md"), "Change the game.\n").unwrap();
    std::fs::write(task.join("accept/own"), "own\n").unwrap();
    std::fs::write(
        task.join("accept.verify"),
        "keel-verify 1\n\
         changed: sh -c 'test \"$(cat src/game.txt)\" = \"a changed game\"'\n\
         tools: sh -c 'test -f accept/tool && test -f accept/own'\n\
         keel: sh -c 'test \"$(command -v keel)\" = \"$PWD-bin/keel\"'\n",
    )
    .unwrap();
    let agent = agent_script(
        &dir,
        "starter-pi",
        &format!(
            "set -e\ntest -f src/game.txt && test ! -e deps/ignored && test ! -e bench\n\
             test ! -e .bench-warm.verify && test \"$(cat deps/engine)\" = installed\n\
             case \":$PATH:\" in *-bin:*) exit 9;; esac\n\
             test -z \"$(git status --porcelain)\"\n\
             echo 'a changed game' > src/game.txt\n{}",
            SESSION.replace(
                r#""content":[{"type":"text","text":"Thinking."}]"#,
                r#""content":[{"type":"toolCall","id":"1","name":"bash","arguments":{"command":"cat deps/engine/x.js"}}]"#
            )
        ),
    );
    let (status, json, stderr) = bench_with(&dir, &agent, "bench/tasks/other", &[]);
    assert_eq!(status, 0, "{json} {stderr}");
    assert_eq!(json["outcome"], "accepted");
    let trace = read_trace(&dir);
    assert_eq!(trace["project"]["kind"], "starter");
    assert_eq!(trace["project"]["name"], "s");
    assert_eq!(trace["before"]["passed"], true);
    assert_eq!(trace["before"]["report"]["passed"][0], "install");
    assert_eq!(trace["changes"].as_array().unwrap().len(), 1);
    assert_eq!(trace["engine_lookups"]["count"], 1);
}

#[test]
fn incomplete_tasks_are_rejected_before_anything_runs() {
    let (dir, agent) = project("incomplete", true);
    std::fs::remove_file(dir.join("repo/bench/tasks/fix/accept.verify")).unwrap();
    let (status, json, _) = bench(&dir, &agent);
    assert_eq!(status, 3, "{json}");
    assert_eq!(json["error_code"], "E309");
    assert!(!dir.join("work").exists());
}

fn check(dir: &Path) -> (i32, Value, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_keel"))
        .args([
            "bench",
            "check",
            "bench/tasks/fix",
            "--env",
            "BENCH_X=1",
            "--work",
        ])
        .arg(dir.join("work"))
        .args(["--out", "out"])
        .current_dir(dir.join("repo"))
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    (
        out.status.code().unwrap_or(-1),
        serde_json::from_str(&stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

const REMOVE_BROKEN: &str = "diff --git a/broken b/broken\ndeleted file mode 100644\n--- a/broken\n+++ /dev/null\n@@ -1 +0,0 @@\n-oops\n";
const EDIT_README: &str = "diff --git a/README b/README\n--- a/README\n+++ b/README\n@@ -1 +1 @@\n-a project\n+a fixed project\n";

#[test]
fn check_runs_acceptance_on_the_start_the_reference_and_wrong_fixes() {
    let (dir, _) = project("check", true);
    let task = dir.join("repo/bench/tasks/fix");

    // Without a reference there is nothing to check against.
    let (status, json, _) = check(&dir);
    assert_eq!(status, 3, "{json}");
    assert_eq!(json["error_code"], "E309");

    std::fs::write(task.join("reference.patch"), REMOVE_BROKEN).unwrap();
    // Fixes the README instead of the project: caught by `gone` and `hidden`.
    std::fs::write(task.join("wrong-readme.patch"), EDIT_README).unwrap();
    let (status, json, stderr) = check(&dir);
    assert_eq!(status, 0, "{json} {stderr}");
    assert_eq!(stderr, "");
    let cases = json["cases"].as_array().unwrap();
    let names: Vec<_> = cases.iter().map(|c| c["case"].as_str().unwrap()).collect();
    assert_eq!(names, ["start", "reference", "wrong-readme"]);
    assert_eq!(cases[0]["failed"], serde_json::json!(["gone"]));
    assert_eq!(cases[1]["accepted"], true);
    assert_eq!(cases[2]["failed"], serde_json::json!(["gone", "hidden"]));
    assert!(dir.join("repo/out/wrong-readme/accept.log").is_file());

    // A "wrong" fix that acceptance lets through.
    std::fs::write(task.join("wrong-too.patch"), REMOVE_BROKEN).unwrap();
    let (status, json, stderr) = check(&dir);
    assert_eq!(status, 1, "{json}");
    assert_eq!(json["error_code"], "E406");
    assert!(stderr.contains("wrong-too was accepted"), "{stderr}");

    // A patch that does not apply is the task's fault.
    std::fs::write(
        task.join("wrong-too.patch"),
        EDIT_README.replace("a project", "nothing"),
    )
    .unwrap();
    let (status, json, _) = check(&dir);
    assert_eq!(status, 3, "{json}");
    assert_eq!(json["error_code"], "E309");
}
