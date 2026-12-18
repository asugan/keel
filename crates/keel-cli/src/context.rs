//! A read-only game map. No Cargo invocation, dependency traversal or build scripts.
use std::{fs, io, path::Path};

use keel_core::{Code, Diagnostic};
use serde_json::{Value, json};

use crate::Output;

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

fn scan(path: &Path, term: Option<&str>, section: &mut Section) -> Result<(), Diagnostic> {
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
            scan(&child, term, section)?;
        }
    } else if meta.is_file()
        && matches!(
            path.extension().and_then(|ext| ext.to_str()),
            Some("rs" | "scenario" | "js" | "cjs" | "mjs" | "ts")
        )
    {
        let text = read(path)?;
        if let Some(term) = term {
            for (index, line) in text.lines().enumerate() {
                if line.to_ascii_lowercase().contains(term) {
                    section.add(format!("{}:{}: {}", path.display(), index + 1, line.trim()));
                }
            }
        } else {
            section.add(format!(
                "{}: {} lines",
                path.display(),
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
    let mut dependencies = Section::new(512);
    let mut checks = Section::new(384);
    let mut source = Section::new(1664);
    let mut tests = Section::new(1152);

    // Show declarations as written, not Cargo's resolved dependency tree.
    let mut in_dependencies = false;
    for line in read(Path::new("Cargo.toml"))?.lines().map(str::trim) {
        if line.starts_with('[') {
            in_dependencies = line.ends_with("dependencies]");
        } else if in_dependencies && !line.starts_with('#') && line.contains('=') {
            dependencies.add(line.to_owned());
        }
    }
    let verify = Path::new("keel.verify");
    if verify.try_exists().map_err(|e| failure(verify, e))? {
        for line in read(verify)?.lines().map(str::trim) {
            if !line.starts_with('#')
                && let Some((name, _)) = line.split_once(':')
            {
                checks.add(name.trim().to_owned());
            }
        }
    }
    scan(Path::new("src"), term.as_deref(), &mut source)?;
    for dir in ["scenarios", "tests"] {
        scan(Path::new(dir), term.as_deref(), &mut tests)?;
    }
    Ok(Output {
        json: json!({
            "dependencies": dependencies.report(), "checks": checks.report(),
            "source": source.report(), "tests": tests.report(),
        }),
        error: None,
    })
}
