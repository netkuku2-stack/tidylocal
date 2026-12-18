//! Headless JSON CLI (`tidylocal --json ...`).
//!
//! Complements `--mcp`: instead of a long-lived JSON-RPC server, this mode
//! runs one scan, prints a single JSON document and exits. It never opens a
//! window, never moves files, and uses only the deterministic Tier 1 engine
//! unless the caller explicitly asks for Ollama/cloud.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::{
    commands::{analyze::analyze_files, scan::scan_files_with_progress},
    error::TidyError,
    models::{AnalysisOptions, AnalysisRule, ScanOptions, Suggestion},
    project_rules, recipes,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone)]
struct Args {
    root: Option<String>,
    mode: String,
    recipe: Option<String>,
    rules_file: Option<PathBuf>,
    output: Option<PathBuf>,
    recursive: bool,
    extract_content: bool,
    list_recipes: bool,
    help: bool,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            root: None,
            mode: "rules".to_string(),
            recipe: None,
            rules_file: None,
            output: None,
            recursive: false,
            extract_content: true,
            list_recipes: false,
            help: false,
        }
    }
}

fn value_for(args: &[String], index: &mut usize, flag: &str) -> Result<String, TidyError> {
    *index += 1;
    args.get(*index).cloned().ok_or_else(|| {
        TidyError::other(
            "cli",
            format!("{flag} needs a value; see --json --help"),
        )
    })
}

fn parse_args(args: &[String]) -> Result<Args, TidyError> {
    let mut parsed = Args::default();
    let mut index = 0usize;
    while index < args.len() {
        match args[index].as_str() {
            "--help" | "-h" => parsed.help = true,
            "--list-recipes" => parsed.list_recipes = true,
            "--recursive" | "-r" => parsed.recursive = true,
            "--no-content" => parsed.extract_content = false,
            "--mode" => parsed.mode = value_for(args, &mut index, "--mode")?,
            "--recipe" => parsed.recipe = Some(value_for(args, &mut index, "--recipe")?),
            "--rules" => {
                parsed.rules_file = Some(PathBuf::from(value_for(args, &mut index, "--rules")?))
            }
            "--out" => parsed.output = Some(PathBuf::from(value_for(args, &mut index, "--out")?)),
            argument if argument.starts_with('-') => {
                return Err(TidyError::other(
                    "cli",
                    format!("Unknown option: {argument}; see --json --help"),
                ))
            }
            argument => {
                if parsed.root.is_some() {
                    return Err(TidyError::other(
                        "cli",
                        "Only one folder can be scanned per --json run",
                    ));
                }
                parsed.root = Some(argument.to_string());
            }
        }
        index += 1;
    }
    if !parsed.help && !parsed.list_recipes && parsed.root.is_none() {
        return Err(TidyError::other("cli", "Missing folder; see --json --help"));
    }
    if !matches!(parsed.mode.as_str(), "rules" | "ollama" | "cloud") {
        return Err(TidyError::other(
            "cli",
            "--mode must be one of rules, ollama, cloud",
        ));
    }
    Ok(parsed)
}

fn help() -> &'static str {
    "TidyLocal headless JSON mode\n\
     \n\
     Usage: tidylocal --json <folder> [options]\n\
       tidylocal --json --list-recipes\n\
     \n\
     Options:\n\
       -r, --recursive       Include subfolders\n\
       --no-content          Skip file text extraction\n\
       --mode <mode>         rules (default), ollama or cloud\n\
       --recipe <name>       Start from a named rule recipe\n\
       --rules <path>        Overlay an extra .toml rules file\n\
       --out <path>          Write JSON to a file instead of stdout\n\
       -h, --help            Show this help\n\
     \n\
     A folder may carry .tidylocal/rules.toml; its rules and `extends` list\n\
     are merged over the selected recipe. No files are ever moved."
}

/// Assemble the effective rule list. Kept separate so it can be tested
/// without touching the real user data directory.
fn effective_rules(args: &Args, root: &Path) -> Result<(Vec<AnalysisRule>, Vec<String>), TidyError> {
    let mut sources = Vec::new();
    let mut rules = Vec::new();

    if let Some(name) = &args.recipe {
        let recipe = recipes::load(name)?.ok_or_else(|| {
            TidyError::other("cli", format!("Unknown recipe: {name}; use --list-recipes"))
        })?;
        rules = recipe.rules;
        sources.push(format!("recipe:{name}"));
    }

    if let Some(project) = project_rules::load_for_root(root)? {
        for name in &project.extends {
            let recipe = recipes::load(name)?.ok_or_else(|| {
                TidyError::other(
                    "cli",
                    format!(
                        "{}: unknown recipe in extends: {name}",
                        project.source.display()
                    ),
                )
            })?;
            rules = project_rules::merge_rules(rules, recipe.rules);
            sources.push(format!("recipe:{name}"));
        }
        sources.push(json_path(&project.source));
        rules = project_rules::merge_rules(rules, project.rules);
    }

    if let Some(path) = &args.rules_file {
        let extra = project_rules::parse_file(path)?;
        sources.push(json_path(path));
        rules = project_rules::merge_rules(rules, extra.rules);
    }

    Ok((rules, sources))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct JsonReport {
    version: &'static str,
    root: String,
    mode: String,
    recursive: bool,
    rule_sources: Vec<String>,
    rules: Vec<AnalysisRule>,
    count: usize,
    suggestions: Vec<Suggestion>,
}

/// JSON reports always use forward slashes, even when the caller passed a
/// backslash-separated Windows path. This keeps scripts portable.
fn json_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn render_report(report: &JsonReport) -> Result<String, TidyError> {
    serde_json::to_string_pretty(report).map_err(|error| TidyError::other("cli", error.to_string()))
}

fn write_output(text: &str, output: Option<&Path>) -> Result<(), TidyError> {
    match output {
        Some(path) => {
            if let Some(parent) = path.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent)?;
                }
            }
            fs::write(path, text)?;
        }
        None => {
            use std::io::Write;
            let mut stdout = std::io::stdout().lock();
            stdout.write_all(text.as_bytes())?;
            stdout.write_all(b"\n")?;
        }
    }
    Ok(())
}

/// Entry point used by `main.rs`. Returns a process exit code.
pub fn run(args: &[String]) -> i32 {
    crate::init_tracing();
    let parsed = match parse_args(args) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("tidylocal: {error}");
            return 1;
        }
    };

    if parsed.help {
        println!("{}", help());
        return 0;
    }

    let text = match render_output(&parsed) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("tidylocal: {}", error.message());
            return 2;
        }
    };
    match write_output(&text, parsed.output.as_deref()) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("tidylocal: {error}");
            2
        }
    }
}

fn render_output(parsed: &Args) -> Result<String, TidyError> {
    if parsed.list_recipes {
        let recipes = recipes::list()?;
        return serde_json::to_string_pretty(&serde_json::json!({
            "version": VERSION,
            "count": recipes.len(),
            "recipes": recipes
        }))
        .map_err(|error| TidyError::other("cli", error.to_string()));
    }

    let root = PathBuf::from(parsed.root.as_deref().unwrap_or("."));
    if !root.is_dir() {
        return Err(TidyError::other(
            "cli",
            format!("Not a directory: {}", root.display()),
        ));
    }
    let (rules, sources) = effective_rules(parsed, &root)?;
    let options = AnalysisOptions {
        model: "llama3.2".to_string(),
        ollama_endpoint: "http://127.0.0.1:11434".to_string(),
        cloud_endpoint: "https://api.openai.com/v1".to_string(),
        cloud_model: "gpt-4o-mini".to_string(),
        custom_rules: rules.clone(),
        mode: parsed.mode.clone(),
        rename_in_place: false,
        ocr_enabled: false,
        ocr_model: String::new(),
    };

    let files = scan_files_with_progress(
        &root.to_string_lossy(),
        ScanOptions {
            recursive: Some(parsed.recursive),
            extract_content: Some(parsed.extract_content),
            include_thumbnails: Some(false),
        },
        None::<fn(u32, &str)>,
    )?;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| TidyError::other("cli", format!("Could not start runtime: {error}")))?;
    let suggestions: Vec<Suggestion> = runtime.block_on(analyze_files(files, options))?;

    render_report(&JsonReport {
        version: VERSION,
        root: json_path(&root),
        mode: parsed.mode.clone(),
        recursive: parsed.recursive,
        rule_sources: sources,
        rules,
        count: suggestions.len(),
        suggestions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flags_and_rejects_bad_usage() {
        // main.rs consumes the `--json` marker before calling cli::run.
        let args = vec![
            "/tmp/scan".to_string(),
            "--recursive".to_string(),
            "--mode".to_string(),
            "ollama".to_string(),
            "--recipe".to_string(),
            "student".to_string(),
        ];
        let parsed = parse_args(&args).expect("parse");
        assert_eq!(parsed.root.as_deref(), Some("/tmp/scan"));
        assert!(parsed.recursive);
        assert_eq!(parsed.mode, "ollama");
        assert_eq!(parsed.recipe.as_deref(), Some("student"));

        assert!(parse_args(&["--mode".into()]).is_err());
        assert!(parse_args(&["/a".into(), "--bogus".into()]).is_err());
        assert!(parse_args(&["/a".into(), "/b".into()]).is_err());
    }

    #[test]
    fn help_lists_json_mode_and_recipe_flags() {
        let text = help();
        assert!(text.contains("--json"));
        assert!(text.contains("--recipe"));
        assert!(text.contains("--list-recipes"));
    }

    #[test]
    fn project_rules_overlay_a_recipe() {
        let root = std::env::temp_dir().join(format!(
            "tidylocal-cli-rules-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(root.join(".tidylocal")).expect("dirs");
        fs::write(
            root.join(".tidylocal/rules.toml"),
            "extends = [\"student\"]\n\n[[rule]]\nid = \"recipe-student-1\"\nname = \"Custom papers\"\nmatch = \"*thesis*\"\ndestination = \"Study/Theses\"\n",
        )
        .expect("rules file");
        let args = Args {
            root: Some(root.display().to_string()),
            ..Args::default()
        };
        let (rules, sources) = effective_rules(&args, &root).expect("merge");
        assert_eq!(rules.len(), 4);
        assert_eq!(rules[0].destination, "Study/Theses");
        assert!(sources.iter().any(|source| source.contains("student")));
        fs::remove_dir_all(root).expect("cleanup");
    }
}
