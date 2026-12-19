//! A read-only game map. No Cargo invocation, dependency traversal or build scripts.
use std::{fs, io, path::Path};

use keel_core::{Code, Diagnostic};
use serde_json::{Value, json};

use crate::{Output, verify};

// Reserve space for tests even when a common term fills the source budget.
struct Section {
    remaining: usize,
    rows: Vec<String>,
    omitted: usize,
}

impl Section {
    fn new(remaining: usize) -> Self {
        Self {
            remaining,
            rows: vec![],
            omitted: 0,
        }
    }

    fn add(&mut self, mut row: String) {
        if row.len() > 180 {
            row.truncate(row.floor_char_boundary(177));
            row.push('…');
        }
        let cost = serde_json::to_vec(&row).unwrap().len() + 1;
        if cost <= self.remaining {
            self.remaining -= cost;
            self.rows.push(row);
        } else {
            self.omitted += 1;
        }
    }

    fn report(self) -> Value {
        json!({"rows": self.rows, "omitted": self.omitted})
    }
}

fn failure(path: &Path, err: io::Error) -> Diagnostic {
    Diagnostic::new(Code::READ_FAILED, format!("{}: {err}", path.display()))
}

fn read(path: &Path) -> Result<String, Diagnostic> {
    fs::read_to_string(path).map_err(|e| failure(path, e))
}

// Label ordinary trait implementations without loading a Rust syntax tree.
fn role(path: &Path, text: &str) -> &'static str {
    if path.extension().is_some_and(|ext| ext == "scenario") {
        return "scenario, ";
    }
    let mut simulation = false;
    let mut view = false;
    for line in text.lines() {
        let mut words = line.split_whitespace();
        if let (Some("impl"), Some(name), Some("for")) = (words.next(), words.next(), words.next())
        {
            match name.rsplit("::").next() {
                Some("Simulation") => simulation = true,
                Some("Game") => view = true,
                _ => {}
            }
        }
    }
    match (simulation, view) {
        (true, true) => "simulation + view, ",
        (true, false) => "simulation, ",
        (false, true) => "view, ",
        _ => "",
    }
}

fn scan(
    root: &Path,
    path: &Path,
    term: Option<&str>,
    section: &mut Section,
) -> Result<(), Diagnostic> {
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        result => result.map_err(|e| failure(path, e))?,
    };
    if meta.is_dir() {
        let mut children = fs::read_dir(path)
            .and_then(|entries| {
                entries
                    .map(|entry| entry.map(|e| e.path()))
                    .collect::<io::Result<Vec<_>>>()
            })
            .map_err(|e| failure(path, e))?;
        children.sort();
        for child in children {
            scan(root, &child, term, section)?;
        }
    } else if meta.is_file()
        && matches!(
            path.extension().and_then(|ext| ext.to_str()),
            Some("rs" | "scenario" | "js" | "cjs" | "mjs" | "ts")
        )
    {
        let text = read(path)?;
        let path = path.strip_prefix(root).unwrap();
        if let Some(term) = term {
            for (index, line) in text.lines().enumerate() {
                if line.to_ascii_lowercase().contains(term) {
                    section.add(format!("{}:{}: {}", path.display(), index + 1, line.trim()));
                }
            }
        } else {
            section.add(format!(
                "{}: {}{} lines",
                path.display(),
                role(path, &text),
                text.lines().count()
            ));
        }
    }
    Ok(())
}

pub fn command(args: &[&str]) -> Result<Output, Diagnostic> {
    let term = match args {
        [] => None,
        [arg] if arg.starts_with('-') => {
            return Err(Diagnostic::new(
                Code::UNKNOWN_OPTION,
                format!("unknown context option: {arg}"),
            ));
        }
        [arg] if !arg.trim().is_empty() => Some(arg.to_ascii_lowercase()),
        _ => {
            return Err(Diagnostic::new(
                Code::BAD_OPTION_VALUE,
                "expected keel context [TERM] with one non-empty search term",
            ));
        }
    };
    let cwd = std::env::current_dir().map_err(|e| failure(Path::new("."), e))?;
    let (depth, root) = cwd
        .ancestors()
        .take(41) // Keep the relative root under 120 bytes in the 4 KiB report.
        .enumerate()
        .find(|(_, dir)| dir.join("Cargo.toml").is_file())
        .ok_or_else(|| {
            Diagnostic::new(
                Code::READ_FAILED,
                "Cargo.toml not found within 40 parents; run keel context at the game root",
            )
        })?;
    let relative = if depth == 0 {
        ".".to_owned()
    } else {
        vec![".."; depth].join("/")
    };
    let mut dependencies = Section::new(512);
    let mut checks = Section::new(384);
    let mut commands = Section::new(512);
    let mut source = Section::new(1248 - relative.len());
    let mut tests = Section::new(960);

    // Show declarations as written, not Cargo's resolved dependency tree.
    let mut in_dependencies = false;
    for line in read(&root.join("Cargo.toml"))?.lines().map(str::trim) {
        if line.starts_with('[') {
            in_dependencies = line.ends_with("dependencies]");
        } else if in_dependencies && !line.starts_with('#') && line.contains('=') {
            dependencies.add(line.to_owned());
        }
    }
    let verify = root.join(verify::FILE_NAME);
    let verification = if verify.try_exists().map_err(|e| failure(&verify, e))? {
        for check in verify::VerifyFile::parse(&read(&verify)?, verify::FILE_NAME)?.checks {
            checks.add(check.name.clone());
            commands.add(format!("{}: {}", check.name, check.command));
        }
        Some(verify::FILE_NAME)
    } else {
        None
    };
    scan(root, &root.join("src"), term.as_deref(), &mut source)?;
    for dir in ["scenarios", "tests"] {
        scan(root, &root.join(dir), term.as_deref(), &mut tests)?;
    }
    Ok(Output {
        json: json!({
            "root": relative, "manifest": "Cargo.toml", "verification": verification,
            "commands": commands.report(), "dependencies": dependencies.report(), "checks": checks.report(),
            "source": source.report(), "tests": tests.report(),
        }),
        error: None,
    })
}
