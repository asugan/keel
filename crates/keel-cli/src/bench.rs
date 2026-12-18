//! `keel bench`: give an agent a task in a fresh copy of the project, check
//! its result and record what it cost.
//!
//! A task is a directory:
//!
//! ```text
//! bench/tasks/NAME/
//!   prompt.md       the prompt, given to the agent verbatim
//!   project         optional: `keel new NAME` to start from a newly generated
//!                   game instead of a copy of the repository
//!   setup.patch     optional: applied to the copy before the agent starts
//!   accept.verify   a keel-verify file of acceptance checks, run from the
//!                   copy's root after the agent stops (the agent never sees it)
//!   accept/         optional: files those checks need, copied to accept/
//!   reference.patch a known-good solution, for `keel bench check`
//!   wrong-*.patch   plausible wrong solutions, for `keel bench check`
//! ```
//!
//! The copy's first commit is `refs/bench/start`, so acceptance checks can
//! require files to be unchanged.
//!
//! `keel bench run TASK` copies the project's files (without the directory
//! holding the tasks) into a work directory, or, for a `project` task,
//! copies them next to it and generates a game there that depends on that
//! copy. It applies the setup, runs the project's `keel verify` once to warm
//! the build (its result shows the problem the agent has to find), makes the
//! directory a git repository with one commit, then runs the agent headless:
//! no display, a fresh session without extensions, skills or MCP, with this
//! `keel` binary first on `PATH`. Afterwards it records the changed files,
//! runs the hidden acceptance checks with this `keel` binary, and writes
//! `trace.json` (see [`crate::trace`]) to the run directory.
//!
//! `keel bench check TASK` runs the acceptance checks without an agent on
//! the starting state, `reference.patch` and every `wrong-*.patch`, and
//! fails unless only the reference passes.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use keel_core::{Code, Diagnostic};
use serde_json::{Value, json};

use crate::args::{BenchCheckArgs, BenchRunArgs, BenchTraceArgs};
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

/// Where the agent starts.
#[derive(Debug, Clone, PartialEq)]
enum Start {
    /// A copy of the repository holding the task, without the tasks.
    Copy,
    /// A game from `keel new NAME` that depends on such a copy.
    New(String),
}

impl Start {
    /// The contents of a task's `project` file.
    fn parse(text: &str) -> Option<Self> {
        let lines: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        match lines.as_slice() {
            [line] => match line.split_whitespace().collect::<Vec<_>>().as_slice() {
                ["keel", "new", name] => Some(Self::New((*name).into())),
                _ => None,
            },
            _ => None,
        }
    }
}

/// A task directory, read and checked.
struct Task {
    name: String,
    dir: PathBuf,
    prompt: String,
    start: Start,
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
        let project = dir.join("project");
        let start = match std::fs::read_to_string(&project) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Start::Copy,
            Err(err) => return Err(bad(format!("{}: {err}", project.display()))),
            Ok(text) => Start::parse(&text).ok_or_else(|| {
                bad(format!(
                    "{}: expected one line, keel new NAME",
                    project.display()
                ))
            })?,
        };
        let setup = Some(dir.join("setup.patch")).filter(|p| p.is_file());
        let name = dir
            .file_name()
            .map_or_else(|| "task".into(), |n| n.to_string_lossy().into_owned());
        Ok(Task {
            name,
            dir,
            prompt,
            start,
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
/// parent agent session, with `bin` (this `keel`) first on `PATH`, plus
/// `--env`.
fn environment(command: &mut Command, env: &[(String, String)], bin: &Path) {
    command.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
    for key in PARENT_SESSION_ENV {
        command.env_remove(key);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    if let Ok(path) =
        std::env::join_paths(std::iter::once(bin.to_path_buf()).chain(std::env::split_paths(&path)))
    {
        command.env("PATH", path);
    }
    command.envs(env.iter().map(|(k, v)| (k, v)));
    // Keep the warm-up, agent and acceptance builds serial, even if the
    // launching shell or --env requested more Cargo workers.
    command
        .env("CARGO_BUILD_JOBS", "1")
        .env("RUST_TEST_THREADS", "1")
        .env("LP_NUM_THREADS", "1");
}

/// Runs `keel verify` in the work directory: its report and whether it passed.
fn verify(ws: &Workspace, file: Option<&str>, log: &Path) -> Result<(Value, bool), Diagnostic> {
    let mut command = Command::new(ws.bin.join(KEEL_EXE));
    command.arg("verify");
    if let Some(file) = file {
        command.args(["--file", file]);
    }
    let dir = &ws.work;
    environment(&mut command, &ws.env, &ws.bin);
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

fn write_error(err: std::io::Error, path: &Path) -> Diagnostic {
    Diagnostic::new(Code::WRITE_FAILED, format!("{}: {err}", path.display()))
}

/// Empties `work` except its `target` directory, so builds stay warm
/// between runs, and creates it if needed.
fn clear(work: &Path) -> Result<(), Diagnostic> {
    let write = write_error;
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
    std::fs::create_dir_all(work).map_err(|e| write(e, work))
}

/// Replaces `work` with a copy of the project's files except those under
/// `skip`, keeping its `target` directory.
fn copy_project(root: &Path, work: &Path, skip: &str) -> Result<usize, Diagnostic> {
    let write = write_error;
    clear(work)?;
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

fn note(verbose: bool, message: impl AsRef<str>) {
    if verbose {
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
    list.extend([
        "--model".into(),
        args.model.clone(),
        "--thinking".into(),
        args.thinking.clone(),
    ]);
    list
}

/// `keel` as the agent and the checks find it on `PATH`.
const KEEL_EXE: &str = if cfg!(windows) { "keel.exe" } else { "keel" };

/// A task's work directory and what surrounds it.
struct Workspace {
    /// The repository holding the task.
    root: PathBuf,
    /// Its commit, and whether it had uncommitted changes.
    base: String,
    dirty: bool,
    /// Where the agent works.
    work: PathBuf,
    /// The copy of the repository a generated game depends on.
    engine: Option<PathBuf>,
    /// The directory with a copy of this `keel`, first on `PATH`.
    bin: PathBuf,
    /// Files copied or generated.
    files: usize,
    env: Vec<(String, String)>,
}

/// `PATH` with `-SUFFIX` appended to its last component: siblings of the
/// work directory.
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

impl Workspace {
    /// Fills the work directory (default `$TMPDIR/keel-bench/TASK`) from the
    /// repository holding the task, without its tasks, and applies the
    /// task's setup. Not committed yet: see [`Workspace::commit`].
    fn prepare(
        task: &Task,
        work: Option<&Path>,
        env: &[(String, String)],
        verbose: bool,
    ) -> Result<Self, Diagnostic> {
        let root = PathBuf::from(
            git(&task.dir, &["rev-parse", "--show-toplevel"], Code::BAD_TASK)?.trim(),
        );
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
        // The agent runs in `work`: paths it is given must not depend on that.
        let cwd = std::env::current_dir().code(Code::READ_FAILED)?;
        let work = cwd.join(work.map_or_else(
            || std::env::temp_dir().join("keel-bench").join(&task.name),
            Path::to_path_buf,
        ));

        let (files, engine) = match &task.start {
            Start::Copy => {
                note(
                    verbose,
                    format!("copying {} to {}", root.display(), work.display()),
                );
                (copy_project(&root, &work, &skip)?, None)
            }
            Start::New(name) => {
                let engine = sibling(&work, "-keel");
                note(
                    verbose,
                    format!(
                        "copying {} to {}, keel new {name} in {}",
                        root.display(),
                        engine.display(),
                        work.display()
                    ),
                );
                copy_project(&root, &engine, &skip)?;
                clear(&work)?;
                let files = crate::new::generate(&work, name, &engine)
                    .map_err(|err| Diagnostic::new(Code::BAD_TASK, err.message))?;
                (files.len(), Some(engine))
            }
        };
        // The binary under test, not whatever `keel` is installed.
        let bin = sibling(&work, "-bin");
        std::fs::create_dir_all(&bin).map_err(|e| write_error(e, &bin))?;
        let exe = std::env::current_exe().code(Code::MISSING_TOOL)?;
        std::fs::copy(&exe, bin.join(KEEL_EXE)).map_err(|e| write_error(e, &bin))?;

        git(&work, &["init", "-q"], Code::WRITE_FAILED)?;
        if let Some(patch) = &task.setup {
            apply(&work, patch)?;
        }
        Ok(Self {
            root,
            base,
            dirty,
            work,
            engine,
            bin,
            files,
            env: env.to_vec(),
        })
    }

    /// Commits everything as the starting state, also kept as
    /// [`START_REF`]. Returns the commit and its tree, which is the same for
    /// the same files.
    fn commit(&self) -> Result<(String, String), Diagnostic> {
        let work = &self.work;
        git(work, &["add", "-A"], Code::WRITE_FAILED)?;
        git(
            work,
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
        let start = git(work, &["rev-parse", "HEAD"], Code::WRITE_FAILED)?
            .trim()
            .to_string();
        let tree = git(work, &["rev-parse", "HEAD^{tree}"], Code::WRITE_FAILED)?
            .trim()
            .to_string();
        // For acceptance checks, even if the agent commits.
        git(work, &["update-ref", START_REF, &start], Code::WRITE_FAILED)?;
        Ok((start, tree))
    }

    /// Copies the task's acceptance checks in and runs them.
    fn accept(&self, task: &Task, log: &Path) -> Result<(Value, bool), Diagnostic> {
        std::fs::copy(
            task.dir.join("accept.verify"),
            self.work.join("accept.verify"),
        )
        .code(Code::WRITE_FAILED)?;
        let extra = task.dir.join("accept");
        if extra.is_dir() {
            copy_dir(&extra, &self.work.join("accept")).code(Code::WRITE_FAILED)?;
        }
        verify(self, Some("accept.verify"), log)
    }

    /// Paths whose appearance in a tool call suggests the agent looked at
    /// engine or dependency source rather than the game and its docs. Only
    /// for generated games: in a copy of the repository the engine is the
    /// workspace.
    fn lookup_markers(&self) -> Vec<String> {
        let Some(engine) = &self.engine else {
            return Vec::new();
        };
        // The directory's name also catches relative paths and `cd`.
        let name = engine.file_name().unwrap_or_default().to_string_lossy();
        vec![
            name.into_owned(),
            self.root.display().to_string(),
            ".cargo/registry/".into(),
            ".cargo/git/".into(),
        ]
    }

    fn project(&self, task: &Task) -> Value {
        match (&task.start, &self.engine) {
            (Start::New(name), Some(engine)) => {
                json!({ "kind": "keel new", "name": name, "engine": engine })
            }
            _ => json!({ "kind": "copy" }),
        }
    }
}

/// `git apply PATCH` in `dir`.
fn apply(dir: &Path, patch: &Path) -> Result<(), Diagnostic> {
    git(
        dir,
        &["apply", &patch.display().to_string()],
        Code::BAD_TASK,
    )
    .map(drop)
}

fn run_dir(
    root: &Path,
    task: &Task,
    given: Option<&Path>,
    leaf: &str,
) -> Result<PathBuf, Diagnostic> {
    let out = given.map_or_else(
        || root.join("target/keel/bench").join(&task.name).join(leaf),
        Path::to_path_buf,
    );
    std::fs::create_dir_all(&out).map_err(|e| write_error(e, &out))?;
    let cwd = std::env::current_dir().code(Code::READ_FAILED)?;
    Ok(cwd.join(out))
}

pub fn run(args: &BenchRunArgs) -> Result<Output, Diagnostic> {
    let task = Task::load(&args.task)?;
    let ws = Workspace::prepare(&task, args.work.as_deref(), &args.env, args.verbose)?;
    let work = ws.work.clone();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let out = run_dir(&ws.root, &task, args.out.as_deref(), &stamp.to_string())?;

    // Before the start commit, so files the build settles (a generated
    // game's Cargo.lock) are not counted as the agent's changes.
    note(args.verbose, "warming the build with keel verify");
    let warm_started = Instant::now();
    let (before, before_passed) = verify(&ws, None, &out.join("before.log"))?;
    let warm_ms = warm_started.elapsed().as_secs_f64() * 1000.0;
    let (start, start_tree) = ws.commit()?;

    let session_dir = out.join("session");
    // A reused run directory must not mix sessions.
    if session_dir.exists() {
        std::fs::remove_dir_all(&session_dir)
            .map_err(|err| format!("{}: {err}", session_dir.display()))
            .code(Code::WRITE_FAILED)?;
    }
    let agent_args = pi_args(args, &session_dir);
    note(
        args.verbose,
        format!("running {} {}", args.agent, agent_args.join(" ")),
    );
    let mut command = Command::new(&args.agent);
    command.args(&agent_args).arg(&task.prompt);
    environment(&mut command, &ws.env, &ws.bin);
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
    note(
        args.verbose,
        format!("agent finished in {:.0} s", wall_ms / 1000.0),
    );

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

    note(args.verbose, "running the acceptance checks");
    let (accept, accepted) = ws.accept(&task, &out.join("accept.log"))?;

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
    let markers = ws.lookup_markers();
    let lookups = (!markers.is_empty()).then(|| trace::lookups(&text, &markers));

    let failed: Vec<Value> = accept["failed"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| f["check"].clone())
        .collect();
    let exit = status.map(|s| s.code());
    let run = json!({
        "task": task.name,
        "base": ws.base,
        "dirty": ws.dirty,
        "project": ws.project(&task),
        "files_copied": ws.files,
        "work": work,
        "start_tree": start_tree,
        "agent_command": std::iter::once(&args.agent).chain(&agent_args).collect::<Vec<_>>(),
        "env": args.env.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>(),
        "warm_ms": round(warm_ms),
        "before": { "passed": before_passed, "report": before },
        "wall_ms": round(wall_ms),
        "agent_exit": exit,
        "changes": changes,
        "engine_lookups": lookups,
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

/// `keel bench check TASK`: whether the acceptance checks reject the
/// starting state and every `wrong-*.patch` and accept `reference.patch`.
pub fn check(args: &BenchCheckArgs) -> Result<Output, Diagnostic> {
    let task = Task::load(&args.task)?;
    let reference = task.dir.join("reference.patch");
    if !reference.is_file() {
        return Err(Diagnostic::new(
            Code::BAD_TASK,
            format!(
                "{}: no reference.patch, a known-good solution to check acceptance against",
                task.dir.display()
            ),
        ));
    }
    let mut wrong: Vec<PathBuf> = std::fs::read_dir(&task.dir)
        .code(Code::READ_FAILED)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("wrong-") && n.ends_with(".patch"))
        })
        .collect();
    wrong.sort();
    // (name, patch, whether acceptance should pass)
    let mut cases: Vec<(String, Option<PathBuf>, bool)> = vec![("start".into(), None, false)];
    cases.push(("reference".into(), Some(reference), true));
    for patch in wrong {
        let name = patch
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        cases.push((name, Some(patch), false));
    }

    let mut results = Vec::new();
    let mut wrong_cases = Vec::new();
    let mut root = None;
    for (name, patch, expected) in &cases {
        let ws = Workspace::prepare(&task, args.work.as_deref(), &args.env, args.verbose)?;
        ws.commit()?;
        if let Some(patch) = patch {
            apply(&ws.work, patch)?;
        }
        let out = run_dir(
            &ws.root,
            &task,
            args.out.as_ref().map(|o| o.join(name)).as_deref(),
            &format!("check/{name}"),
        )?;
        note(
            args.verbose,
            format!("{name}: running the acceptance checks"),
        );
        let (report, accepted) = ws.accept(&task, &out.join("accept.log"))?;
        let failed: Vec<Value> = report["failed"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| f["check"].clone())
            .collect();
        if accepted != *expected {
            wrong_cases.push(name.clone());
        }
        results.push(json!({
            "case": name,
            "accepted": accepted,
            "expected": expected,
            "failed": failed,
            "log": out.join("accept.log"),
        }));
        root.get_or_insert(ws);
    }
    let ws = root.expect("at least one case");
    let error = (!wrong_cases.is_empty()).then(|| {
        Diagnostic::new(
            Code::WEAK_ACCEPTANCE,
            format!(
                "task {}: acceptance does not tell right from wrong: {}",
                task.name,
                wrong_cases
                    .iter()
                    .map(|c| if c == "reference" {
                        "reference.patch was rejected".to_string()
                    } else {
                        format!("{c} was accepted")
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
    });
    Ok(Output {
        json: json!({
            "task": task.name,
            "base": ws.base,
            "dirty": ws.dirty,
            "project": ws.project(&task),
            "cases": results,
        }),
        error,
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn benchmark_pi_defaults_can_be_overridden_for_one_run() {
        for (args, model, thinking) in [
            (&["task"][..], "openai/gpt-6-luna", "xhigh"),
            (
                &["task", "--model", "other", "--thinking", "low"][..],
                "other",
                "low",
            ),
        ] {
            let run = BenchRunArgs::parse(args).unwrap();
            let flags = pi_args(&run, Path::new("session"));
            assert!(flags.ends_with(&[
                "--model".into(),
                model.into(),
                "--thinking".into(),
                thinking.into()
            ]));
        }
    }

    #[test]
    fn a_project_file_names_a_generated_game() {
        assert_eq!(
            Start::parse("keel new game\n"),
            Some(Start::New("game".into()))
        );
        assert_eq!(
            Start::parse("# the coin game\n\nkeel new coin\n"),
            Some(Start::New("coin".into()))
        );
        for bad in [
            "",
            "keel new",
            "keel new a b",
            "cargo new game",
            "keel new a\nkeel new b",
        ] {
            assert_eq!(Start::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn siblings_extend_the_last_component() {
        assert_eq!(
            sibling(Path::new("/tmp/keel-bench/b01"), "-keel"),
            Path::new("/tmp/keel-bench/b01-keel")
        );
    }
}
