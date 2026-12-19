//! Offline lookup in the same Markdown that keel-app runs through rustdoc.
use keel_core::{Code, Diagnostic, diag::suggest};
use serde_json::json;

use crate::Output;

const API: &str = include_str!("../../../docs/api.md");

struct Topic {
    name: &'static str,
    keys: &'static str,
    summary: &'static str,
    example: &'static str,
    rust: bool,
}

// Each marker names a topic and its aliases. Return the first paragraph and
// the first fenced example in that section. Reject untested fence types.
fn topics() -> impl Iterator<Item = Topic> {
    API.split("<!-- docs: ").skip(1).map(|section| {
        let (keys, body) = section.split_once(" -->").unwrap();
        let summary = body.trim_start().lines().next().unwrap();
        let (_, block) = body.split_once("\n```").unwrap();
        let (language, code) = block.split_once('\n').unwrap();
        let rust = match language.trim() {
            "rust" | "rust,no_run" => true,
            "text" => false,
            other => panic!("unsupported docs example: {other}"),
        };
        Topic {
            name: keys.split_whitespace().next().unwrap(),
            keys,
            summary,
            example: &code[..=code.find("\n```").unwrap()],
            rust,
        }
    })
}

pub fn command(args: &[&str]) -> Result<Output, Diagnostic> {
    let version = env!("CARGO_PKG_VERSION");
    let mut report = json!({"version":version});
    match args {
        [] => report["topics"] = json!(topics().map(|t| t.name).collect::<Vec<_>>()),
        [query] | [query, "--example"] if !query.starts_with('-') => {
            let qualified = query.trim_end_matches('!').to_ascii_lowercase();
            let key = qualified.rsplit([':', '.']).next().unwrap();
            // Prefer an explicit method alias (Clip::sprite) over a bare topic (sprite).
            let topic = [qualified.as_str(), key]
                .into_iter()
                .find_map(|name| topics().find(|t| t.keys.split_whitespace().any(|k| k == name)))
                .ok_or_else(|| {
                    let hint = suggest(key, topics().flat_map(|t| t.keys.split_whitespace()))
                        .map_or_else(
                            || "run `keel docs` to list topics".to_owned(),
                            |k| format!("did you mean \"{k}\"?"),
                        );
                    Diagnostic::new(
                        Code::BAD_OPTION_VALUE,
                        format!("unknown API topic \"{query}\"; {hint}"),
                    )
                })?;
            report["topic"] = json!(topic.name);
            report["summary"] = json!(topic.summary);
            if args.len() == 2 {
                report["example"] = if topic.rust {
                    // Hide rustdoc setup just as the rendered reference does.
                    let lines: Vec<_> = topic
                        .example
                        .lines()
                        .filter(|line| !line.starts_with("# ") && *line != "#")
                        .collect();
                    json!(lines.join("\n"))
                } else {
                    json!(topic.example)
                };
            }
        }
        _ => {
            return Err(Diagnostic::new(
                Code::UNKNOWN_OPTION,
                "usage: keel docs [TOPIC [--example]]",
            ));
        }
    }
    Ok(Output {
        json: report,
        error: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_key_resolves_to_one_tested_example() {
        let mut keys = std::collections::BTreeSet::new();
        for topic in topics() {
            for key in topic.keys.split_whitespace() {
                assert!(keys.insert(key), "duplicate docs key: {key}");
                assert_eq!(command(&[key]).unwrap().json["topic"], topic.name);
            }
            let report = command(&[topic.name, "--example"]).unwrap().json;
            assert!(!report["example"].as_str().unwrap().is_empty());
            assert!(topic.summary.len() < 800, "{}", topic.name);
        }
    }
}
