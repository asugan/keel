//! `keel bench`: give an agent a task in a fresh copy of the project, check
//! its result and record what it cost.
//!
//! A task is a directory:
//!
//! ```text
//! bench/tasks/NAME/
//!   prompt.md       the prompt, given to the agent verbatim
//!   setup.patch     optional: applied to the copy before the agent starts
//!   accept.verify   a keel-verify file of acceptance checks, run from the
//!                   copy's root after the agent stops (the agent never sees it)
//!   accept/         optional: files those checks need, copied to accept/
//! ```
//!
//! The copy's first commit is `refs/bench/start`, so acceptance checks can
//! require files to be unchanged.
//!
//! `keel bench run TASK` copies the project's files (without the directory
//! holding the tasks) into a work directory, applies the setup, makes it a
//! git repository with one commit, runs the project's `keel verify` once to
//! warm the build (its result shows the problem the agent has to find), then
//! runs the agent headless: no display, a fresh session without extensions,
//! skills or MCP. Afterwards it records the changed files, runs the hidden
//! acceptance checks with this `keel` binary, and writes `trace.json` (see
//! [`crate::trace`]) to the run directory.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use keel_core::{Code, Diagnostic};
use serde_json::{Value, json};

use crate::args::{BenchRunArgs, BenchTraceArgs};
use crate::build::round;
use crate::verify::{VerifyFile, kill_tree, wait};
use crate::{Coded, Output, trace};

/// Default limit for the agent.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(1800);

/// The copy's starting commit, for acceptance checks such as
/// `git diff --exit-code refs/bench/start -- tests`.
pub const START_REF: &str = "refs/bench/start";

/// Variables that describe the session running `keel bench`, not the
/// agent's: a nested pi would otherwise inherit them.
const PARENT_SESSION_ENV: &[&str] = &[
    "PI_CODING_AGENT",
    "PI_SESSION_FILE",
    "PI_SESSION_ID",
    "PI_PROVIDER",
    "PI_MODEL",
    "PI_REASONING_LEVEL",
];

/// A task directory, read and checked.
struct Task {
    name: String,
    dir: PathBuf,
    prompt: String,
    setup: Option<PathBuf>,
}

impl Task {
    fn load(dir: &Path) -> Result<Self, Diagnostic> {
        let bad = |message: String| Diagnostic::new(Code::BAD_TASK, message);
        let dir = dir
            .canonicalize()
            .map_err(|err| bad(format!("{}: {err}", dir.display())))?;
        let prompt_path = dir.join("prompt.md");
        let prompt = std::fs::read_to_string(&prompt_path)
            .map_err(|err| bad(format!("{}: {err}", prompt_path.display())))?
            .trim()
            .to_string();
        if prompt.is_empty() {
            return Err(bad(format!("{} is empty", prompt_path.display())));
        }
        let accept = dir.join("accept.verify");
        let text = std::fs::read_to_string(&accept)
            .map_err(|err| bad(format!("{}: {err}", accept.display())))?;
        VerifyFile::parse(&text, &accept.display().to_string()).map_err(|err| bad(err.message))?;
        let setup = Some(dir.join("setup.patch")).filter(|p| p.is_file());
        let name = dir
            .file_name()
            .map_or_else(|| "task".into(), |n| n.to_string_lossy().into_owned());
        Ok(Task {
            name,
            dir,
            prompt,
            setup,
        })
    }
}

/// `git ARGS` in `dir`; its stdout, or an error with its stderr.
fn git(dir: &Path, args: &[&str], code: Code) -> Result<String, Diagnostic> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| Diagnostic::new(Code::MISSING_TOOL, format!("git: {err}")))?;
    if !out.status.success() {
        return Err(Diagnostic::new(
            code,
            format!(
                "git {}: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The same environment for every process of a run: headless, without the
/// parent agent session, plus `--env`.
fn environment(command: &mut Command, args: &BenchRunArgs) {
    command.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
    for key in PARENT_SESSION_ENV {
        command.env_remove(key);
    }
    command.envs(args.env.iter().map(|(k, v)| (k, v)));
}

/// Runs this `keel` binary's `verify` in `dir`: its report and whether it passed.
fn verify(
    dir: &Path,
    file: Option<&str>,
    args: &BenchRunArgs,
    log: &Path,
) -> Result<(Value, bool), Diagnostic> {
    let exe = std::env::current_exe().code(Code::MISSING_TOOL)?;
    let mut command = Command::new(exe);
    command.arg("verify");
    if let Some(file) = file {
        command.args(["--file", file]);
    }
    environment(&mut command, args);
    let out = command
        .current_dir(dir)
        .stdin(Stdio::null())
        .stderr(File::create(log).code(Code::WRITE_FAILED)?)
        .output()
        .code(Code::MISSING_TOOL)?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let report = stdout
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line).ok())
        .unwrap_or(Value::Null);
    Ok((report, out.status.success()))
}

/// Replaces `work` with a copy of the project's files except those under
/// `skip`, keeping its `target` directory so builds stay warm between runs.
fn copy_project(root: &Path, work: &Path, skip: &str) -> Result<usize, Diagnostic> {
    let write = |err: std::io::Error, path: &Path| {
        Diagnostic::new(Code::WRITE_FAILED, format!("{}: {err}", path.display()))
    };
    if work.exists() {
        for entry in std::fs::read_dir(work).map_err(|e| write(e, work))? {
            let path = entry.map_err(|e| write(e, work))?.path();
            if path.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            let removed = if path.is_dir() && !path.is_symlink() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            removed.map_err(|e| write(e, &path))?;
        }
    }
    std::fs::create_dir_all(work).map_err(|e| write(e, work))?;
    let listed = git(
        root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
        Code::BAD_TASK,
    )?;
    let mut copied = 0;
    for file in listed.split('\0').filter(|f| !f.is_empty()) {
        if file == skip || file.starts_with(&format!("{skip}/")) {
            continue;
        }
        let from = root.join(file);
        // Deleted but still tracked.
        if !from.is_file() {
            continue;
        }
        let to = work.join(file);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| write(e, parent))?;
        }
        std::fs::copy(&from, &to).map_err(|e| write(e, &to))?;
        copied += 1;
    }
    Ok(copied)
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn note(args: &BenchRunArgs, message: impl AsRef<str>) {
    if args.verbose {
        eprintln!("keel: bench: {}", message.as_ref());
    }
}

/// The arguments pi gets: print mode, a fresh session in `session_dir` and
/// nothing loaded from the user's setup except models and credentials.
fn pi_args(args: &BenchRunArgs, session_dir: &Path) -> Vec<String> {
    let mut list: Vec<String> = [
        "-p",
        "--no-extensions",
        "--no-skills",
        "--no-prompt-templates",
        "--no-themes",
        "--no-mcp",
        "--session-dir",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    list.push(session_dir.display().to_string());
    if let Some(model) = &args.model {
        list.extend(["--model".into(), model.clone()]);
    }
    if let Some(thinking) = &args.thinking {
        list.extend(["--thinking".into(), thinking.clone()]);
    }
    list
}

pub fn run(args: &BenchRunArgs) -> Result<Output, Diagnostic> {
    let task = Task::load(&args.task)?;
    let root =
        PathBuf::from(git(&task.dir, &["rev-parse", "--show-toplevel"], Code::BAD_TASK)?.trim());
    let base = git(&root, &["rev-parse", "--short", "HEAD"], Code::BAD_TASK)?
        .trim()
        .to_string();
    let dirty = !git(&root, &["status", "--porcelain"], Code::BAD_TASK)?
        .trim()
        .is_empty();
    // The agent must not see the tasks: they hold the setup and the checks.
    let skip = task
        .dir
        .strip_prefix(&root)
        .ok()
        .and_then(|rel| rel.components().next())
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .ok_or_else(|| {
            Diagnostic::new(
                Code::BAD_TASK,
                format!(
                    "{} is not inside the project at {}",
                    task.dir.display(),
                    root.display()
                ),
            )
        })?;

    let work = args
        .work
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("keel-bench").join(&task.name));
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let out = args.out.clone().unwrap_or_else(|| {
        root.join("target/keel/bench")
            .join(&task.name)
            .join(stamp.to_string())
    });
    std::fs::create_dir_all(&out)
        .map_err(|err| format!("{}: {err}", out.display()))
        .code(Code::WRITE_FAILED)?;
    // The agent runs in `work`: paths it is given must not depend on that.
    let cwd = std::env::current_dir().code(Code::READ_FAILED)?;
    let (out, work) = (cwd.join(out), cwd.join(work));

    note(
        args,
        format!("copying {} to {}", root.display(), work.display()),
    );
    let files = copy_project(&root, &work, &skip)?;
    git(&work, &["init", "-q"], Code::WRITE_FAILED)?;
    if let Some(patch) = &task.setup {
        git(
            &work,
            &["apply", &patch.display().to_string()],
            Code::BAD_TASK,
        )?;
    }
    git(&work, &["add", "-A"], Code::WRITE_FAILED)?;
    git(
        &work,
        &[
            "-c",
            "user.name=keel bench",
            "-c",
            "user.email=bench@keel.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            "Start",
        ],
        Code::WRITE_FAILED,
    )?;
    let start = git(&work, &["rev-parse", "HEAD"], Code::WRITE_FAILED)?
        .trim()
        .to_string();
    // For acceptance checks, even if the agent commits.
    git(
        &work,
        &["update-ref", START_REF, &start],
        Code::WRITE_FAILED,
    )?;

    note(args, "warming the build with keel verify");
    let warm_started = Instant::now();
    let (before, before_passed) = verify(&work, None, args, &out.join("before.log"))?;
    let warm_ms = warm_started.elapsed().as_secs_f64() * 1000.0;

    let session_dir = out.join("session");
    // A reused run directory must not mix sessions.
    if session_dir.exists() {
        std::fs::remove_dir_all(&session_dir)
            .map_err(|err| format!("{}: {err}", session_dir.display()))
            .code(Code::WRITE_FAILED)?;
    }
    let agent_args = pi_args(args, &session_dir);
    note(
        args,
        format!("running {} {}", args.agent, agent_args.join(" ")),
    );
    let mut command = Command::new(&args.agent);
    command.args(&agent_args).arg(&task.prompt);
    environment(&mut command, args);
    let agent_started = Instant::now();
    let mut child = command
        .current_dir(&work)
        .stdin(Stdio::null())
        .stdout(File::create(out.join("agent.out")).code(Code::WRITE_FAILED)?)
        .stderr(File::create(out.join("agent.err")).code(Code::WRITE_FAILED)?)
        .spawn()
        .map_err(|err| {
            Diagnostic::new(
                Code::AGENT_FAILED,
                format!("could not start {}: {err}", args.agent),
            )
        })?;
    let status = wait(&mut child, args.timeout).code(Code::AGENT_FAILED)?;
    if status.is_none() {
        kill_tree(&mut child);
    }
    let wall_ms = agent_started.elapsed().as_secs_f64() * 1000.0;
    note(args, format!("agent finished in {:.0} s", wall_ms / 1000.0));

    // What the agent changed, new files included.
    git(&work, &["add", "-A"], Code::WRITE_FAILED)?;
    let changes: Vec<Value> = git(
        &work,
        &["diff", "--cached", "--numstat", &start],
        Code::WRITE_FAILED,
    )?
    .lines()
    .filter_map(|line| {
        let mut cells = line.split('\t');
        let (added, removed, path) = (cells.next()?, cells.next()?, cells.next()?);
        Some(json!({
            "path": path,
            "added": added.parse::<u64>().ok(),
            "removed": removed.parse::<u64>().ok(),
        }))
    })
    .collect();
    std::fs::write(
        out.join("changes.diff"),
        git(&work, &["diff", "--cached", &start], Code::WRITE_FAILED)?,
    )
    .code(Code::WRITE_FAILED)?;

    note(args, "running the acceptance checks");
    std::fs::copy(task.dir.join("accept.verify"), work.join("accept.verify"))
        .code(Code::WRITE_FAILED)?;
    let extra = task.dir.join("accept");
    if extra.is_dir() {
        copy_dir(&extra, &work.join("accept")).code(Code::WRITE_FAILED)?;
    }
    let (accept, accepted) = verify(&work, Some("accept.verify"), args, &out.join("accept.log"))?;

    let sessions: Vec<PathBuf> = std::fs::read_dir(&session_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    let session = match sessions.as_slice() {
        [one] => one,
        [] => {
            return Err(Diagnostic::new(
                Code::AGENT_FAILED,
                format!(
                    "{} left no session in {} (see {})",
                    args.agent,
                    session_dir.display(),
                    out.join("agent.err").display()
                ),
            ));
        }
        _ => {
            return Err(Diagnostic::new(
                Code::BAD_SESSION,
                format!("more than one session in {}", session_dir.display()),
            ));
        }
    };
    let text = std::fs::read_to_string(session).code(Code::READ_FAILED)?;
    let mut trace = trace::pi_session(&text, &session.display().to_string())?;

    let failed: Vec<Value> = accept["failed"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| f["check"].clone())
        .collect();
    let exit = status.map(|s| s.code());
    let run = json!({
        "task": task.name,
        "base": base,
        "dirty": dirty,
        "files_copied": files,
        "work": work,
        "agent_command": std::iter::once(&args.agent).chain(&agent_args).collect::<Vec<_>>(),
        "env": args.env.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>(),
        "warm_ms": round(warm_ms),
        "before": { "passed": before_passed, "report": before },
        "wall_ms": round(wall_ms),
        "agent_exit": exit,
        "changes": changes,
        "accepted": accepted,
        "accept": accept,
    });
    if let (Value::Object(fields), Value::Object(run)) = (&mut trace, run) {
        fields.extend(run);
    }
    let trace_path = out.join("trace.json");
    std::fs::write(
        &trace_path,
        serde_json::to_string_pretty(&trace).expect("JSON") + "\n",
    )
    .code(Code::WRITE_FAILED)?;

    let error = if status.is_none() {
        Some(Diagnostic::new(
            Code::TIMED_OUT,
            format!(
                "{} still running after {} s and stopped; its result was checked anyway",
                args.agent,
                args.timeout.as_secs_f64()
            ),
        ))
    } else if status.is_some_and(|s| !s.success()) && !accepted {
        Some(Diagnostic::new(
            Code::AGENT_FAILED,
            format!(
                "{} {}; see {}",
                args.agent,
                exit.flatten().map_or_else(
                    || "was stopped".into(),
                    |c| format!("exited with status {c}")
                ),
                out.join("agent.err").display()
            ),
        ))
    } else if !accepted {
        Some(Diagnostic::new(
            Code::REJECTED,
            format!(
                "task {}: the agent's result failed acceptance: {}",
                task.name,
                accept["error"].as_str().unwrap_or("see accept.log")
            ),
        ))
    } else {
        None
    };
    let mut json = trace::summary(&trace);
    if let Value::Object(fields) = &mut json {
        fields.insert("task".into(), task.name.into());
        fields.insert("accepted".into(), accepted.into());
        fields.insert("failed".into(), failed.into());
        fields.insert("wall_ms".into(), round(wall_ms).into());
        fields.insert("trace".into(), trace_path.display().to_string().into());
    }
    Ok(Output { json, error })
}

/// `keel bench trace SESSION`: the summary on stdout, the whole trace in `--out`.
pub fn trace(args: &BenchTraceArgs) -> Result<Output, Diagnostic> {
    let shown = args.session.display().to_string();
    let text = std::fs::read_to_string(&args.session)
        .map_err(|err| format!("could not read {shown}: {err}"))
        .code(Code::READ_FAILED)?;
    let trace = trace::pi_session(&text, &shown)?;
    let mut json = trace::summary(&trace);
    if let Some(out) = &args.out {
        std::fs::write(
            out,
            serde_json::to_string_pretty(&trace).expect("JSON") + "\n",
        )
        .map_err(|err| format!("{}: {err}", out.display()))
        .code(Code::WRITE_FAILED)?;
        if let Value::Object(fields) = &mut json {
            fields.insert("trace".into(), out.display().to_string().into());
        }
    }
    Ok(Output { json, error: None })
}
