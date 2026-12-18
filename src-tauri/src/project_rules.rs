//! Project-local rule files (`.tidylocal/rules.toml`).
//!
//! A folder can carry its own Tier 1 rules so a team can organise files the
//! same way on every machine. The file is opt-in, read-only at scan time, and
//! never executed: it only contains static `[[rule]]` entries. Destinations
//! must be relative to the scanned folder, which keeps a shared rules file
//! from steering files outside the tree the user explicitly selected.

use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

use crate::{error::TidyError, models::AnalysisRule};

/// Project-relative location of the rules file.
pub const RULES_FILE: &str = ".tidylocal/rules.toml";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct RuleFile {
    extends: Vec<String>,
    rule: Vec<RuleEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct RuleEntry {
    pub(crate) id: String,
    pub(crate) name: String,
    #[serde(rename = "match")]
    pub(crate) match_pattern: String,
    pub(crate) destination: String,
    #[serde(default = "enabled_by_default")]
    pub(crate) enabled: bool,
}

fn enabled_by_default() -> bool {
    true
}

/// A parsed rules file plus the path it came from, for diagnostics.
#[derive(Debug, Clone)]
pub struct ProjectRules {
    pub source: PathBuf,
    pub extends: Vec<String>,
    pub rules: Vec<AnalysisRule>,
}

pub(crate) fn validate_destination(destination: &str, source: &Path) -> Result<(), TidyError> {
    let path = Path::new(destination);
    if destination.trim().is_empty() {
        return Err(TidyError::other(
            "rules",
            format!("{}: rule destination must not be empty", source.display()),
        ));
    }
    for component in path.components() {
        match component {
            Component::Normal(_) => {}
            _ => {
                return Err(TidyError::PathEscape(format!(
                    "{}: rule destination must stay inside the scanned folder: {destination}",
                    source.display()
                )))
            }
        }
    }
    Ok(())
}

pub(crate) fn convert(entry: RuleEntry, source: &Path) -> Result<AnalysisRule, TidyError> {
    for (field, value) in [
        ("id", entry.id.as_str()),
        ("name", entry.name.as_str()),
        ("match", entry.match_pattern.as_str()),
    ] {
        if value.trim().is_empty() {
            return Err(TidyError::other(
                "rules",
                format!("{}: rule {field} must not be empty", source.display()),
            ));
        }
    }
    validate_destination(&entry.destination, source)?;
    Ok(AnalysisRule {
        id: entry.id,
        name: entry.name,
        enabled: entry.enabled,
        match_pattern: entry.match_pattern,
        destination: entry.destination,
    })
}

/// Parse a rules file at an explicit path. Useful for `--rules <path>` and
/// for tests; GUI/CLI callers normally use [`load_for_root`].
pub fn parse_file(path: &Path) -> Result<ProjectRules, TidyError> {
    let text = fs::read_to_string(path)?;
    let parsed: RuleFile = toml::from_str(&text).map_err(|error| {
        TidyError::other(
            "rules",
            format!("{}: invalid TOML: {error}", path.display()),
        )
    })?;

    let mut seen = std::collections::HashSet::new();
    let mut rules = Vec::with_capacity(parsed.rule.len());
    for entry in parsed.rule {
        let rule = convert(entry, path)?;
        if !seen.insert(rule.id.clone()) {
            return Err(TidyError::other(
                "rules",
                format!("{}: duplicate rule id {}", path.display(), rule.id),
            ));
        }
        rules.push(rule);
    }

    Ok(ProjectRules {
        source: path.to_path_buf(),
        extends: parsed.extends,
        rules,
    })
}

/// Load `<root>/.tidylocal/rules.toml`. A missing file is not an error.
pub fn load_for_root(root: &Path) -> Result<Option<ProjectRules>, TidyError> {
    let path = root.join(RULES_FILE);
    if !path.is_file() {
        return Ok(None);
    }
    parse_file(&path).map(Some)
}

/// Merge rule sets by id: later sources override earlier ones with the same
/// id, new ids are appended in order. This makes project rules a predictable
/// overlay on top of recipes without duplicating entries.
pub fn merge_rules(base: Vec<AnalysisRule>, overlay: Vec<AnalysisRule>) -> Vec<AnalysisRule> {
    let mut result = base;
    for rule in overlay {
        if let Some(existing) = result.iter_mut().find(|candidate| candidate.id == rule.id) {
            *existing = rule;
        } else {
            result.push(rule);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str, body: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "tidylocal-rules-{}-{}-{name}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&path).expect("fixture dir");
        fs::write(path.join("rules.toml"), body).expect("fixture file");
        path
    }

    #[test]
    fn parses_project_rules_and_defaults_enabled() {
        let root = fixture(
            "valid",
            r#"
extends = ["team-basics"]

[[rule]]
id = "client-a"
name = "Client A"
match = "*client-a*"
destination = "Clients/Client A"

[[rule]]
id = "disabled"
name = "Old rule"
match = "obsolete"
destination = "Archive"
enabled = false
"#,
        );
        let parsed = parse_file(&root.join("rules.toml")).expect("parse");
        assert_eq!(parsed.extends, vec!["team-basics"]);
        assert_eq!(parsed.rules.len(), 2);
        assert!(parsed.rules[0].enabled);
        assert!(!parsed.rules[1].enabled);
        assert_eq!(parsed.rules[0].destination, "Clients/Client A");
        fs::remove_dir_all(root).expect("cleanup");
    }

    #[test]
    fn rejects_destinations_that_escape_the_scanned_folder() {
        for destination in ["../secret", "/etc", "C:\\Windows", "Docs/../../up"] {
            let root = fixture(
                "escape",
                &format!(
                    "[[rule]]\nid = \"x\"\nname = \"X\"\nmatch = \"x\"\ndestination = \"{}\"\n",
                    destination.replace('\\', "\\\\")
                ),
            );
            let error = parse_file(&root.join("rules.toml")).expect_err("must reject");
            assert_eq!(error.code(), "path_escape", "destination: {destination}");
            fs::remove_dir_all(root).expect("cleanup");
        }
    }

    #[test]
    fn missing_rules_file_is_not_an_error() {
        let root = std::env::temp_dir().join(format!(
            "tidylocal-rules-missing-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        assert!(load_for_root(&root).expect("load").is_none());
    }

    #[test]
    fn overlay_overrides_by_id_and_appends_new_rules() {
        let base = vec![
            AnalysisRule {
                id: "a".into(),
                name: "A".into(),
                enabled: true,
                match_pattern: "a".into(),
                destination: "Old".into(),
            },
            AnalysisRule {
                id: "b".into(),
                name: "B".into(),
                enabled: true,
                match_pattern: "b".into(),
                destination: "B".into(),
            },
        ];
        let overlay = vec![AnalysisRule {
            id: "a".into(),
            name: "A2".into(),
            enabled: false,
            match_pattern: "aa".into(),
            destination: "New".into(),
        }];
        let merged = merge_rules(base, overlay);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].name, "A2");
        assert_eq!(merged[0].destination, "New");
        assert_eq!(merged[1].id, "b");
    }
}
