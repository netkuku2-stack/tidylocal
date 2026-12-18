//! Named, reusable rule recipes.
//!
//! Four built-in recipes ship inside the binary (no missing-file risk after
//! installation). Users can add, override or remove recipes as small TOML
//! files in the app data directory, which keeps them portable and reviewable.
//! The same parser backs both the GUI commands and the `--json` CLI.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{
    error::TidyError,
    models::AnalysisRule,
    project_rules::{self, RuleEntry},
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recipe {
    pub name: String,
    pub description: String,
    pub rules: Vec<AnalysisRule>,
    pub built_in: bool,
}

#[derive(Debug, Deserialize)]
struct RecipeFile {
    recipe: RecipeMeta,
    #[serde(default)]
    rule: Vec<RuleEntry>,
}

#[derive(Debug, Deserialize)]
struct RecipeMeta {
    name: String,
    #[serde(default)]
    description: String,
}

const BUILT_IN_FILES: &[&str] = &[
    include_str!("../recipes/student.toml"),
    include_str!("../recipes/developer.toml"),
    include_str!("../recipes/finance.toml"),
    include_str!("../recipes/media.toml"),
];

/// Recipe names double as file names, so keep them to a conservative subset.
pub fn validate_name(name: &str) -> Result<(), TidyError> {
    let allowed = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if allowed {
        Ok(())
    } else {
        Err(TidyError::other(
            "recipe",
            "Recipe name must be 1-64 lowercase letters, digits, '-' or '_'",
        ))
    }
}

pub fn recipes_dir() -> Result<PathBuf, TidyError> {
    let database = crate::db::database_path_standalone()?;
    Ok(database
        .parent()
        .unwrap_or(Path::new("."))
        .join("recipes"))
}

fn parse(text: &str, source: &Path, built_in: bool) -> Result<Recipe, TidyError> {
    let parsed: RecipeFile = toml::from_str(text).map_err(|error| {
        TidyError::other(
            "recipe",
            format!("{}: invalid TOML: {error}", source.display()),
        )
    })?;
    validate_name(&parsed.recipe.name)?;
    let mut seen = std::collections::HashSet::new();
    let mut rules = Vec::with_capacity(parsed.rule.len());
    for entry in parsed.rule {
        let rule = project_rules::convert(entry, source)?;
        if !seen.insert(rule.id.clone()) {
            return Err(TidyError::other(
                "recipe",
                format!("{}: duplicate rule id {}", source.display(), rule.id),
            ));
        }
        rules.push(rule);
    }
    Ok(Recipe {
        name: parsed.recipe.name,
        description: parsed.recipe.description,
        rules,
        built_in,
    })
}

fn built_in_recipes() -> Result<Vec<Recipe>, TidyError> {
    BUILT_IN_FILES
        .iter()
        .map(|text| parse(text, Path::new("built-in"), true))
        .collect()
}

fn user_recipes(directory: &Path) -> Result<Vec<Recipe>, TidyError> {
    if !directory.is_dir() {
        return Ok(Vec::new());
    }
    let mut result = Vec::new();
    let entries = fs::read_dir(directory)?;
    for entry in entries {
        let path = entry?.path();
        if path.extension().and_then(|value| value.to_str()) != Some("toml") {
            continue;
        }
        let text = fs::read_to_string(&path)?;
        result.push(parse(&text, &path, false)?);
    }
    result.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(result)
}

/// Built-ins first, then user recipes; a user recipe with the same name wins.
pub fn list() -> Result<Vec<Recipe>, TidyError> {
    list_from(&recipes_dir()?)
}

fn list_from(directory: &Path) -> Result<Vec<Recipe>, TidyError> {
    let mut result = built_in_recipes()?;
    for recipe in user_recipes(directory)? {
        if let Some(existing) = result.iter_mut().find(|candidate| candidate.name == recipe.name) {
            *existing = recipe;
        } else {
            result.push(recipe);
        }
    }
    Ok(result)
}

pub fn load(name: &str) -> Result<Option<Recipe>, TidyError> {
    load_from(&recipes_dir()?, name)
}

fn load_from(directory: &Path, name: &str) -> Result<Option<Recipe>, TidyError> {
    validate_name(name)?;
    let path = directory.join(format!("{name}.toml"));
    if path.is_file() {
        let text = fs::read_to_string(&path)?;
        return parse(&text, &path, false).map(Some);
    }
    Ok(list_from(directory)?
        .into_iter()
        .find(|recipe| recipe.name == name))
}

fn quote(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t");
    format!("\"{escaped}\"")
}

fn render(recipe: &Recipe) -> String {
    let mut text = format!(
        "[recipe]\nname = {}\ndescription = {}\n",
        quote(&recipe.name),
        quote(&recipe.description)
    );
    for rule in &recipe.rules {
        text.push_str(&format!(
            "\n[[rule]]\nid = {}\nname = {}\nenabled = {}\nmatch = {}\ndestination = {}\n",
            quote(&rule.id),
            quote(&rule.name),
            rule.enabled,
            quote(&rule.match_pattern),
            quote(&rule.destination)
        ));
    }
    text
}

/// Persist a user recipe. Overwrites a recipe with the same name, including a
/// built-in one (a deliberate, reviewable override stored on disk).
pub fn save(name: &str, description: &str, rules: Vec<AnalysisRule>) -> Result<Recipe, TidyError> {
    save_to(&recipes_dir()?, name, description, rules)
}

fn save_to(
    directory: &Path,
    name: &str,
    description: &str,
    rules: Vec<AnalysisRule>,
) -> Result<Recipe, TidyError> {
    validate_name(name)?;
    let recipe = Recipe {
        name: name.to_string(),
        description: description.to_string(),
        rules,
        built_in: false,
    };
    let mut seen = std::collections::HashSet::new();
    for rule in &recipe.rules {
        if rule.id.trim().is_empty() || !seen.insert(rule.id.clone()) {
            return Err(TidyError::other(
                "recipe",
                "Every rule needs a unique, non-empty id",
            ));
        }
        project_rules::validate_destination(&rule.destination, Path::new(&recipe.name))?;
    }
    fs::create_dir_all(directory)?;
    let path = directory.join(format!("{name}.toml"));
    fs::write(&path, render(&recipe))?;
    Ok(recipe)
}

pub fn delete(name: &str) -> Result<(), TidyError> {
    validate_name(name)?;
    let path = recipes_dir()?.join(format!("{name}.toml"));
    if path.is_file() {
        fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> Vec<AnalysisRule> {
        vec![AnalysisRule {
            id: "test-1".into(),
            name: "Test rule".into(),
            enabled: true,
            match_pattern: "*invoice*".into(),
            destination: "Finance/Invoices".into(),
        }]
    }

    #[test]
    fn built_in_recipes_parse_with_rules() {
        let recipes = built_in_recipes().expect("built-ins");
        assert_eq!(recipes.len(), 4);
        assert!(recipes.iter().all(|recipe| recipe.built_in));
        assert!(recipes.iter().all(|recipe| !recipe.rules.is_empty()));
    }

    #[test]
    fn user_recipe_overrides_built_in_by_name() {
        let dir = std::env::temp_dir().join(format!(
            "tidylocal-recipes-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        let saved = save_to(&dir, "student", "Custom student rules", rules()).expect("save");
        assert!(!saved.built_in);
        let loaded = load_from(&dir, "student").expect("load").expect("exists");
        assert_eq!(loaded.description, "Custom student rules");
        assert!(!loaded.built_in);
        let listed = list_from(&dir).expect("list");
        assert_eq!(listed.len(), 4);
        assert_eq!(
            listed
                .iter()
                .find(|recipe| recipe.name == "student")
                .expect("student recipe")
                .description,
            "Custom student rules"
        );
        assert_eq!(list_from(&dir).expect("list").len(), 4);
        fs::remove_dir_all(dir).expect("cleanup");
    }

    #[test]
    fn rejects_unsafe_names_and_destinations() {
        for name in ["../escape", "A B", "", "with/slash"] {
            assert!(validate_name(name).is_err(), "name: {name}");
        }
        let dir = std::env::temp_dir().join(format!(
            "tidylocal-recipes-bad-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        let mut invalid = rules();
        invalid[0].destination = "../outside".into();
        assert!(save_to(&dir, "bad", "bad", invalid).is_err());
    }
}
