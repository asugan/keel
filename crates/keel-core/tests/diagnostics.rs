//! `docs/diagnostics.md` lists every code, with its name, once.

use keel_core::Code;

#[test]
fn every_code_is_documented() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/diagnostics.md");
    let docs = std::fs::read_to_string(path).unwrap();
    let rows: Vec<(&str, &str)> = docs
        .lines()
        .filter_map(|line| {
            let mut cells = line.split('|').map(str::trim).skip(1);
            let code = cells.next()?;
            let name = cells.next()?.trim_matches('`');
            (code.len() == 4 && code.starts_with('E') && code[1..].parse::<u16>().is_ok())
                .then_some((code, name))
        })
        .collect();
    let documented: Vec<&str> = rows.iter().map(|(code, _)| *code).collect();
    let all: Vec<String> = Code::ALL.iter().map(ToString::to_string).collect();
    assert_eq!(
        documented, all,
        "docs/diagnostics.md must list every code in order"
    );
    for (code, name) in rows {
        assert!(
            name.chars().all(|c| c.is_ascii_uppercase() || c == '_'),
            "{code}: name {name:?}"
        );
    }
}
