//! `keel new PATH`: a game project that builds, runs and passes its own
//! `keel verify` as created.
//!
//! The project depends on a Keel checkout by path and starts from that
//! checkout's `Cargo.lock` and `rust-toolchain.toml`, so it builds with the
//! dependency versions Keel is tested with (wasm-bindgen must match the CLI).

use std::path::{Path, PathBuf};

use serde_json::json;

use keel_core::{Code, Diagnostic};

use crate::args::NewArgs;
use crate::{Coded, Output};

/// Template files: path in the project, contents with `{{name}}`, `{{keel}}`
/// and `{{keel_app}}` placeholders.
const TEMPLATE: &[(&str, &str)] = &[
    ("Cargo.toml", include_str!("../template/Cargo.toml.in")),
    (".gitignore", include_str!("../template/gitignore")),
    ("AGENTS.md", include_str!("../template/AGENTS.md")),
    ("keel.verify", include_str!("../template/keel.verify")),
    ("src/main.rs", include_str!("../template/src/main.rs")),
    ("src/sim.rs", include_str!("../template/src/sim.rs")),
    ("src/view.rs", include_str!("../template/src/view.rs")),
    (
        "scenarios/coin.scenario",
        include_str!("../template/scenarios/coin.scenario"),
    ),
];

/// Copied from the Keel checkout when present.
const FROM_KEEL: &[&str] = &["Cargo.lock", "rust-toolchain.toml"];

/// Names a project cannot take: Keel's crates and names Cargo or Rust reserve.
const RESERVED: &[&str] = &[
    "keel-app",
    "keel-core",
    "keel-render",
    "keel-cli",
    "keel",
    "test",
    "std",
    "core",
    "alloc",
    "proc-macro",
    "build",
    "deps",
    "examples",
];

pub fn command(args: &NewArgs) -> Result<Output, Diagnostic> {
    let keel = keel_root(args.keel.as_deref())?;
    let name = match &args.name {
        Some(name) => name.clone(),
        None => args
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_owned)
            .ok_or_else(|| {
                bad(format!(
                    "{}: no project name; add --name",
                    args.path.display()
                ))
            })?,
    };
    check_name(&name)?;
    check_empty(&args.path)?;
    let files = generate(&args.path, &name, &keel)?;
    let git = if args.no_git {
        "skipped"
    } else {
        git_init(&args.path)
    };

    let mut json = json!({
        "path": args.path,
        "name": name,
        "keel": keel,
        "files": files,
        "git": git,
        "next": format!("cd {} && keel verify", args.path.display()),
    });
    if !on_path("keel") {
        json["install_keel"] = format!(
            "cargo install --locked --path {}",
            keel.join("crates/keel-cli").display()
        )
        .into();
    }
    Ok(Output { json, error: None })
}

/// Writes the project's files into `dir` (which may already hold other
/// files) for package `name`, depending on the Keel checkout at `keel`.
/// Returns the files written, sorted.
pub fn generate(dir: &Path, name: &str, keel: &Path) -> Result<Vec<&'static str>, Diagnostic> {
    check_name(name)?;
    let keel_text = keel.display().to_string();
    let keel_app = toml_string(&keel.join("crates/keel-app").display().to_string());
    let mut files = Vec::new();
    for (path, contents) in TEMPLATE {
        let contents = contents
            .replace("{{name}}", name)
            .replace("{{keel_app}}", &keel_app)
            .replace("{{keel}}", &keel_text);
        write(dir, path, contents.as_bytes())?;
        files.push(*path);
    }
    for path in FROM_KEEL {
        if let Ok(contents) = std::fs::read(keel.join(path)) {
            write(dir, path, &contents)?;
            files.push(*path);
        }
    }
    files.sort_unstable();
    Ok(files)
}

/// The Keel checkout to depend on: `--keel`, or the one this binary was
/// built from.
fn keel_root(given: Option<&Path>) -> Result<PathBuf, Diagnostic> {
    let (dir, source) = match given {
        Some(dir) => (dir.to_path_buf(), "--keel"),
        None => (
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
            "the checkout keel was built from",
        ),
    };
    let missing = || {
        bad(format!(
            "{} ({source}) is not a Keel checkout: no crates/keel-app/Cargo.toml; \
             pass --keel PATH to a clone of https://github.com/asugan/keel",
            dir.display()
        ))
    };
    let dir = dir.canonicalize().map_err(|_| missing())?;
    if !dir.join("crates/keel-app/Cargo.toml").is_file() {
        return Err(missing());
    }
    Ok(dir)
}

/// A Cargo package name that is also a usable binary name.
fn check_name(name: &str) -> Result<(), Diagnostic> {
    let valid = name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !valid {
        return Err(bad(format!(
            "bad project name {name:?}: use lowercase letters, digits, - and _, starting with a \
             letter (or pass --name)"
        )));
    }
    if RESERVED.contains(&name) {
        return Err(bad(format!(
            "project name {name:?} is taken by Keel or Cargo; pass --name"
        )));
    }
    Ok(())
}

/// Refuses to write into a directory that has anything in it.
fn check_empty(dir: &Path) -> Result<(), Diagnostic> {
    let exists = |message: String| Diagnostic::new(Code::DESTINATION_EXISTS, message);
    match std::fs::read_dir(dir) {
        Ok(mut entries) => match entries.next() {
            None => Ok(()),
            Some(_) => Err(exists(format!(
                "{} already exists and is not empty; choose a new directory",
                dir.display()
            ))),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) if dir.exists() => Err(exists(format!(
            "{} already exists and is not a directory",
            dir.display()
        ))),
        Err(err) => Err(Diagnostic::new(
            Code::WRITE_FAILED,
            format!("{}: {err}", dir.display()),
        )),
    }
}

fn write(root: &Path, path: &str, contents: &[u8]) -> Result<(), Diagnostic> {
    let path = root.join(path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("creating {}: {err}", parent.display()))
            .code(Code::WRITE_FAILED)?;
    }
    std::fs::write(&path, contents)
        .map_err(|err| format!("writing {}: {err}", path.display()))
        .code(Code::WRITE_FAILED)
}

/// A TOML basic string.
fn toml_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Makes the project a git repository, as `cargo new` does, unless it is
/// already inside one. Says what happened; a missing git is not an error.
fn git_init(dir: &Path) -> &'static str {
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
    };
    match git(&["rev-parse", "--is-inside-work-tree"]) {
        Err(_) => "git not found",
        Ok(status) if status.success() => "inside a repository",
        Ok(_) => match git(&["init", "-q"]) {
            Ok(status) if status.success() => "initialized",
            _ => "git init failed",
        },
    }
}

fn on_path(program: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    let exe = format!("{program}{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&paths).any(|dir| dir.join(&exe).is_file())
}

fn bad(message: String) -> Diagnostic {
    Diagnostic::new(Code::BAD_OPTION_VALUE, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_cargo_rules() {
        for good in ["game", "my-game", "space_rocks2"] {
            assert!(check_name(good).is_ok(), "{good}");
        }
        for bad in ["", "Game", "2048", "my game", "-x", "keel-core", "test"] {
            let err = check_name(bad).unwrap_err();
            assert_eq!(err.code, Code::BAD_OPTION_VALUE, "{bad}");
        }
    }

    #[test]
    fn paths_are_quoted_for_toml() {
        assert_eq!(toml_string("/home/a/keel"), r#""/home/a/keel""#);
        assert_eq!(toml_string(r#"C:\a "b""#), r#""C:\\a \"b\"""#);
    }

    #[test]
    fn every_placeholder_is_known() {
        for (path, contents) in TEMPLATE {
            let mut rest = *contents;
            while let Some(start) = rest.find("{{") {
                let end = rest[start..].find("}}").expect("closed placeholder") + start;
                let name = &rest[start + 2..end];
                assert!(
                    ["name", "keel", "keel_app"].contains(&name),
                    "{path}: unknown placeholder {name}"
                );
                rest = &rest[end..];
            }
        }
    }
}
