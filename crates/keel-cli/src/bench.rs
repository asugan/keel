//! `keel bench`: give an agent a task in a fresh copy of the project, check
//! its result and record what it cost.
//!
//! A task is a directory:
//!
//! ```text
//! bench/tasks/NAME/
//!   prompt.md       the prompt, given to the agent verbatim
//!   project         optional: `keel new NAME` to start from a newly generated
//!                   game instead of a copy of the repository, or
//!                   `starter NAME` to start from `bench/starters/NAME`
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
//! A starter is a project for another engine, kept beside the tasks:
//!
//! ```text
//! bench/starters/NAME/
//!   project/        the files the agent starts with (git's view: ignored
//!                   files such as node_modules are not copied)
//!   warm.verify     optional: the warm-up instead of `keel verify`, a
//!                   keel-verify file run from the work directory
//!   accept/         optional: acceptance tools shared by its tasks, copied
//!                   to accept/ before the task's own
//!   lookups         optional: one path fragment per line that marks an
//!                   engine source lookup (e.g. node_modules/phaser)
//! ```
//!
//! The agent of a starter task does not get this `keel` on `PATH`; the
//! warm-up and acceptance do.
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
use crate::verify::{VerifyFile, kill_tree};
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
    /// `bench/starters/NAME/project`, a project for another engine.
    Starter(String),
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
                ["starter", name]
                    if name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) =>
                {
                    Some(Self::Starter((*name).into()))
                }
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
    /// `bench/starters/NAME` for a starter task.
    starter: Option<PathBuf>,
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
                    "{}: expected one line, keel new NAME or starter NAME",
                    project.display()
                ))
            })?,
        };
        // Starters live beside the tasks: TASKS/../starters/NAME.
        let starter = match &start {
            Start::Starter(name) => {
                let path = dir
                    .parent()
                    .and_then(Path::parent)
                    .map(|p| p.join("starters").join(name))
                    .filter(|p| p.join("project").is_dir())
                    .ok_or_else(|| {
                        bad(format!(
                            "{}: no starter {name:?} (expected starters/{name}/project beside the tasks)",
                            project.display()
                        ))
                    })?;
                Some(path)
            }
            _ => None,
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
            starter,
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
/// parent agent session, with `bin` (this `keel`) first on `PATH` if given,
/// plus `--env`.
fn environment(command: &mut Command, env: &[(String, String)], bin: Option<&Path>) {
    command.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
    for key in PARENT_SESSION_ENV {
        command.env_remove(key);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    if let Ok(path) = std::env::join_paths(
        bin.map(Path::to_path_buf)
            .into_iter()
            .chain(std::env::split_paths(&path)),
    ) {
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
    environment(&mut command, &ws.env, Some(&ws.bin));
    command
        .current_dir(dir)
        .stdin(Stdio::null())
        .stderr(File::create(log).code(Code::WRITE_FAILED)?);
    let out = output_retrying_busy(&mut command).code(Code::MISSING_TOOL)?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let report = stdout
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line).ok())
        .unwrap_or(Value::Null);
    Ok((report, out.status.success()))
}

/// `command.output()`, retried briefly when the freshly copied executable
/// is still busy (ETXTBSY: another thread forked while the copy was open
/// for writing).
fn output_retrying_busy(command: &mut Command) -> std::io::Result<std::process::Output> {
    let mut tries = 0;
    loop {
        match command.output() {
            Err(err) if err.raw_os_error() == Some(26) && tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            result => return result,
        }
    }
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
    // Keep compiler caches, never expose a previous run's hidden logs or images.
    for relative in ["target/accept", "target/keel/verify"] {
        let old = work.join(relative);
        if old.is_dir() {
            let archive = sibling(work, "-reports").join(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
                    .to_string(),
            );
            std::fs::create_dir_all(&archive).map_err(|e| write(e, &archive))?;
            std::fs::rename(&old, archive.join(old.file_name().unwrap()))
                .map_err(|e| write(e, &old))?;
        }
    }
    std::fs::create_dir_all(work).map_err(|e| write(e, work))
}

/// Replaces `work` with a copy of the project's files except those under
/// `skip`, keeping its `target` directory.
fn copy_project(root: &Path, work: &Path, skip: &str) -> Result<usize, Diagnostic> {
    copy_listed(root, None, work, Some(skip), &[])
}

/// Replaces `work` with the files git lists under `root/dir` (all of
/// `root` without `dir`), except those under `skip`, keeping `work`'s
/// `target` directory. Ignored files, such as `node_modules`, are left out.
fn copy_listed(
    root: &Path,
    dir: Option<&str>,
    work: &Path,
    skip: Option<&str>,
    paths: &[&str],
) -> Result<usize, Diagnostic> {
    let write = write_error;
    clear(work)?;
    let mut args = vec![
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
    ];
    args.push("--");
    args.extend(dir);
    args.extend_from_slice(paths);
    let listed = git(root, &args, Code::BAD_TASK)?;
    let prefix = dir.map(|d| format!("{}/", d.trim_end_matches('/')));
    let mut copied = 0;
    for file in listed.split('\0').filter(|f| !f.is_empty()) {
        if skip.is_some_and(|skip| file == skip || file.starts_with(&format!("{skip}/"))) {
            continue;
        }
        let from = root.join(file);
        // Deleted but still tracked.
        if !from.is_file() {
            continue;
        }
        let relative = match &prefix {
            Some(prefix) => match file.strip_prefix(prefix.as_str()) {
                Some(rest) => rest,
                None => continue,
            },
            None => file,
        };
        let to = work.join(relative);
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
    /// `bench/starters/NAME` for a starter task.
    starter: Option<PathBuf>,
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
                // Make the whole dependency searchable without exposing study
                // plans, previous results or the repository's agent instructions.
                copy_listed(
                    &root,
                    None,
                    &engine,
                    Some(&skip),
                    &[
                        "Cargo.toml",
                        "Cargo.lock",
                        "rust-toolchain.toml",
                        "crates",
                        "docs/api.md",
                        "docs/diagnostics.md",
                    ],
                )?;
                clear(&work)?;
                let files = crate::new::generate(&work, name, &engine)
                    .map_err(|err| Diagnostic::new(Code::BAD_TASK, err.message))?;
                (files.len(), Some(engine))
            }
            Start::Starter(name) => {
                let starter = task.starter.as_ref().expect("loaded with the task");
                let project = starter.join("project");
                let relative = project
                    .strip_prefix(&root)
                    .map_err(|_| {
                        Diagnostic::new(
                            Code::BAD_TASK,
                            format!("{} is not inside {}", project.display(), root.display()),
                        )
                    })?
                    .to_string_lossy()
                    .into_owned();
                note(
                    verbose,
                    format!("copying starter {name} to {}", work.display()),
                );
                (copy_listed(&root, Some(&relative), &work, None, &[])?, None)
            }
        };
        // The binary under test, not whatever `keel` is installed.
        let bin = sibling(&work, "-bin");
        std::fs::create_dir_all(&bin).map_err(|e| write_error(e, &bin))?;
        // Cargo can replace the executable between calibration cases. On Linux
        // copy the running inode, not a path that may now end in " (deleted)".
        #[cfg(target_os = "linux")]
        let exe = PathBuf::from("/proc/self/exe");
        #[cfg(not(target_os = "linux"))]
        let exe = std::env::current_exe().code(Code::MISSING_TOOL)?;
        std::fs::copy(&exe, bin.join(KEEL_EXE)).map_err(|e| write_error(e, &exe))?;

        git(&work, &["init", "-q"], Code::WRITE_FAILED)?;
        if task.starter.is_some() {
            // Logs of `keel verify` (warm-up, acceptance) are not the agent's
            // changes; a starter need not ignore them itself.
            let exclude = work.join(".git/info/exclude");
            let mut text = std::fs::read_to_string(&exclude).unwrap_or_default();
            text.push_str("/target/\n");
            std::fs::write(&exclude, text).map_err(|e| write_error(e, &exclude))?;
        }
        if let Some(patch) = &task.setup {
            apply(&work, patch)?;
        }
        Ok(Self {
            root,
            base,
            dirty,
            work,
            engine,
            starter: task.starter.clone(),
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

    /// The warm-up: the project's `keel verify`, or a starter's
    /// `warm.verify`, which is removed again so the agent never sees it.
    fn warm(&self, log: &Path) -> Result<(Value, bool), Diagnostic> {
        let Some(file) = self
            .starter
            .as_ref()
            .map(|s| s.join("warm.verify"))
            .filter(|f| f.is_file())
        else {
            return verify(self, None, log);
        };
        const NAME: &str = ".bench-warm.verify";
        let copy = self.work.join(NAME);
        std::fs::copy(&file, &copy).map_err(|e| write_error(e, &copy))?;
        let result = verify(self, Some(NAME), log);
        std::fs::remove_file(&copy).map_err(|e| write_error(e, &copy))?;
        result
    }

    /// Copies the task's acceptance checks in (after the starter's shared
    /// tools) and runs them.
    fn accept(&self, task: &Task, log: &Path) -> Result<(Value, bool), Diagnostic> {
        std::fs::copy(
            task.dir.join("accept.verify"),
            self.work.join("accept.verify"),
        )
        .code(Code::WRITE_FAILED)?;
        let shared = self.starter.as_ref().map(|s| s.join("accept"));
        for extra in shared.into_iter().chain([task.dir.join("accept")]) {
            if extra.is_dir() {
                copy_dir(&extra, &self.work.join("accept")).code(Code::WRITE_FAILED)?;
            }
        }
        let result = verify(self, Some("accept.verify"), log)?;
        let out = log.parent().expect("acceptance log directory");
        for (source, name) in [
            ("target/keel/verify", "logs"),
            ("target/accept", "captures"),
        ] {
            let dir = self.work.join(source);
            if dir.is_dir() {
                copy_dir(&dir, &out.join(name)).code(Code::WRITE_FAILED)?;
            }
        }
        Ok(result)
    }

    /// `PATH` for the agent: this `keel` first, except for a starter, whose
    /// agent works with its own engine's tools.
    fn agent_bin(&self) -> Option<&Path> {
        self.starter.is_none().then_some(self.bin.as_path())
    }

    /// Paths whose appearance in a tool call suggests the agent looked at
    /// engine or dependency source rather than the game and its docs. Only
    /// for generated games: in a copy of the repository the engine is the
    /// workspace.
    fn lookup_markers(&self) -> Vec<String> {
        if let Some(starter) = &self.starter {
            return std::fs::read_to_string(starter.join("lookups"))
                .unwrap_or_default()
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(String::from)
                .collect();
        }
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
            (Start::Starter(name), _) => json!({ "kind": "starter", "name": name }),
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

/// How the agent's process ended.
enum Stop {
    Exited(std::process::ExitStatus),
    TimedOut,
    /// Stopped at `--max-tokens`, with the total seen.
    TokenLimit(u64),
    /// The agent could not start.
    NotStarted(String),
}

/// Total tokens in the session logs of `dir` so far; 0 while there are none.
fn session_tokens(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .filter_map(|p| std::fs::read_to_string(&p).ok())
        .filter_map(|text| trace::pi_session(&text, "session").ok())
        .filter_map(|t| t["tokens"]["total"].as_u64())
        .sum()
}

/// Waits for the agent up to `timeout`, stopping it early once its session
/// passes `max_tokens`. The session is read every two seconds, so a
/// request in flight can overshoot the ceiling.
fn watch(
    child: &mut std::process::Child,
    timeout: Duration,
    max_tokens: Option<u64>,
    session_dir: &Path,
) -> std::io::Result<Stop> {
    let started = Instant::now();
    let mut next_count = started;
    loop {
        if let Some(status) = child.try_wait()? {
            // A short session can finish between polls. Its final usage still counts.
            if let Some(limit) = max_tokens {
                let used = session_tokens(session_dir);
                if used > limit {
                    return Ok(Stop::TokenLimit(used));
                }
            }
            return Ok(Stop::Exited(status));
        }
        let now = Instant::now();
        if now >= started + timeout {
            kill_tree(child);
            return Ok(Stop::TimedOut);
        }
        if let Some(limit) = max_tokens
            && now >= next_count
        {
            next_count = now + Duration::from_secs(2);
            let used = session_tokens(session_dir);
            if used > limit {
                kill_tree(child);
                return Ok(Stop::TokenLimit(used));
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Starts the agent, retrying briefly while its executable is busy.
fn spawn_agent(command: &mut Command) -> std::io::Result<std::process::Child> {
    let mut tries = 0;
    loop {
        match command.spawn() {
            Err(err) if err.raw_os_error() == Some(26) && tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            result => return result,
        }
    }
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
    note(args.verbose, "warming the build");
    let warm_started = Instant::now();
    let (before, before_passed) = ws.warm(&out.join("before.log"))?;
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
    environment(&mut command, &ws.env, ws.agent_bin());
    command
        .current_dir(&work)
        .stdin(Stdio::null())
        .stdout(File::create(out.join("agent.out")).code(Code::WRITE_FAILED)?)
        .stderr(File::create(out.join("agent.err")).code(Code::WRITE_FAILED)?);
    let agent_started = Instant::now();
    let stop = match spawn_agent(&mut command) {
        Ok(mut child) => watch(&mut child, args.timeout, args.max_tokens, &session_dir)
            .code(Code::AGENT_FAILED)?,
        Err(err) => Stop::NotStarted(format!("could not start {}: {err}", args.agent)),
    };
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

    // The session, if exactly one was left. Without it the run is still
    // recorded, with its cost unknown.
    let sessions: Vec<PathBuf> = std::fs::read_dir(&session_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    let (mut trace, session_error) = match sessions.as_slice() {
        [one] => {
            let text = std::fs::read_to_string(one).code(Code::READ_FAILED)?;
            match trace::pi_session(&text, &one.display().to_string()) {
                Ok(mut trace) => {
                    let markers = ws.lookup_markers();
                    let lookups = (!markers.is_empty()).then(|| trace::lookups(&text, &markers));
                    if let Value::Object(fields) = &mut trace {
                        fields.insert("engine_lookups".into(), lookups.into());
                    }
                    (trace, None)
                }
                Err(err) => (json!({ "session": null }), Some(err)),
            }
        }
        [] => (
            json!({ "session": null }),
            Some(Diagnostic::new(
                Code::AGENT_FAILED,
                format!(
                    "{} left no session in {} (see {})",
                    args.agent,
                    session_dir.display(),
                    out.join("agent.err").display()
                ),
            )),
        ),
        _ => (
            json!({ "session": null }),
            Some(Diagnostic::new(
                Code::BAD_SESSION,
                format!("more than one session in {}", session_dir.display()),
            )),
        ),
    };

    let failed: Vec<Value> = accept["failed"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| f["check"].clone())
        .collect();
    let exit = match &stop {
        Stop::Exited(status) => Some(status.code()),
        _ => None,
    };
    let error = match &stop {
        Stop::TimedOut => Some(Diagnostic::new(
            Code::TIMED_OUT,
            format!(
                "{} still running after {} s and stopped; its result was checked anyway",
                args.agent,
                args.timeout.as_secs_f64()
            ),
        )),
        Stop::TokenLimit(used) => Some(Diagnostic::new(
            Code::TOKEN_LIMIT,
            format!(
                "{} used {used} tokens, more than --max-tokens {}; its result was checked anyway",
                args.agent,
                args.max_tokens.unwrap_or_default()
            ),
        )),
        Stop::NotStarted(message) => Some(Diagnostic::new(Code::AGENT_FAILED, message.clone())),
        Stop::Exited(status) if !status.success() => Some(Diagnostic::new(
            Code::AGENT_FAILED,
            format!(
                "{} {}; see {}",
                args.agent,
                status.code().map_or_else(
                    || "was stopped".into(),
                    |c| format!("exited with status {c}")
                ),
                out.join("agent.err").display()
            ),
        )),
        Stop::Exited(_) => None,
    }
    .or(session_error)
    .or_else(|| {
        (!accepted).then(|| {
            Diagnostic::new(
                Code::REJECTED,
                format!(
                    "task {}: the agent's result failed acceptance: {}",
                    task.name,
                    accept["error"].as_str().unwrap_or("see accept.log")
                ),
            )
        })
    });
    // Provider failures can leave only error messages with empty usage.
    if error.is_some() && trace["tokens"]["total"] == 0 {
        trace["tokens"] = Value::Null;
    }
    // One word per run, for tallying a schedule of runs.
    let outcome = match (&stop, &error) {
        (Stop::TimedOut, _) => "timed_out",
        (Stop::TokenLimit(_), _) => "token_limit",
        (Stop::NotStarted(_), _) => "agent_failed",
        (_, Some(e)) if e.code == Code::AGENT_FAILED && trace["session"].is_null() => "no_session",
        (_, Some(e)) if e.code == Code::AGENT_FAILED => "agent_failed",
        (_, Some(e)) if e.code == Code::BAD_SESSION => "bad_session",
        _ if accepted => "accepted",
        _ => "rejected",
    };
    let run = json!({
        "task": task.name,
        "outcome": outcome,
        "error_code": error.as_ref().map(|e| e.code.to_string()),
        "base": ws.base,
        "dirty": ws.dirty,
        "project": ws.project(&task),
        "files_copied": ws.files,
        "work": work,
        "start_tree": start_tree,
        "agent_command": std::iter::once(&args.agent).chain(&agent_args).collect::<Vec<_>>(),
        "env": args.env.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>(),
        "timeout_s": args.timeout.as_secs_f64(),
        "max_tokens": args.max_tokens,
        "warm_ms": round(warm_ms),
        "before": { "passed": before_passed, "report": before },
        "wall_ms": round(wall_ms),
        "agent_exit": exit,
        "changes": changes,
        "accepted": accepted,
        "accept": accept,
        "requested_model": args.model,
        "requested_thinking": args.thinking,
        "task_prompt": task.prompt,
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

    let mut json = trace::summary(&trace);
    if let Value::Object(fields) = &mut json {
        fields.insert("task".into(), task.name.into());
        fields.insert("outcome".into(), outcome.into());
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
            (&["task"][..], "cliproxy-openai/gpt-6-luna", "xhigh"),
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
