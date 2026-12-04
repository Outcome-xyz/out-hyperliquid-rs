//! The binding crate restates the workspace's lint table rather than inheriting it, so that
//! `unsafe_code` could be relaxed for generated scaffolding without touching any other crate.
//! These tests keep that from drifting: every other lint equals the workspace's, `unsafe_code`
//! is never `allow`, and the crate's own sources never use the word `unsafe`.

use std::fs;
use std::path::Path;

use toml::{Table, Value};

fn manifest(path: &Path) -> Value {
    Value::Table(toml::from_str::<Table>(&fs::read_to_string(path).unwrap()).unwrap())
}

#[test]
fn lint_table_matches_workspace_except_unsafe_code() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest(&crate_dir.join("../../Cargo.toml"));
    let own = manifest(&crate_dir.join("Cargo.toml"));

    let mut expected = workspace["workspace"]["lints"].clone();
    let mut actual = own["lints"].clone();
    assert!(
        actual.get("workspace").is_none(),
        "the crate restates the table"
    );

    let unsafe_level = actual["rust"]
        .as_table_mut()
        .unwrap()
        .remove("unsafe_code")
        .expect("the crate sets unsafe_code");
    assert!(
        matches!(unsafe_level.as_str(), Some("forbid" | "deny")),
        "unsafe_code is {unsafe_level}"
    );
    expected["rust"]
        .as_table_mut()
        .unwrap()
        .remove("unsafe_code");
    assert_eq!(actual, expected);
}

#[test]
fn no_unsafe_word_in_sources() {
    fn walk(dir: &Path, found: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = fs::read_to_string(&path).unwrap();
                for (n, line) in text.lines().enumerate() {
                    let words = line.split(|c: char| !(c.is_alphanumeric() || c == '_'));
                    if words.into_iter().any(|w| w == "unsafe") {
                        found.push(format!("{}:{}", path.display(), n + 1));
                    }
                }
            }
        }
    }
    let mut found = Vec::new();
    walk(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut found,
    );
    assert!(found.is_empty(), "`unsafe` in {found:?}");
}
