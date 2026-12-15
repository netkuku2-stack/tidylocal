//! Small cross-cutting helpers shared by the analysis and file commands.

use std::{path::Path, time::{SystemTime, UNIX_EPOCH}};

/// Replace characters that are unsafe in a filename and strip stray dots.
/// Never returns an empty string, so a move always has a usable target name.
pub fn safe_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|character| {
            if matches!(character, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                character
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').to_string();
    if trimmed.is_empty() {
        "untitled".to_string()
    } else {
        trimmed
    }
}

/// Return a name that does not collide, appending `_1`, `_2` … before the
/// extension. `exists` is a predicate so the logic is testable without I/O.
pub fn collision_safe_name<F>(filename: &str, exists: F) -> String
where
    F: Fn(&str) -> bool,
{
    if !exists(filename) {
        return filename.to_string();
    }

    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("file");
    let extension = path.extension().and_then(|value| value.to_str());

    for index in 1..1000 {
        let candidate = match extension {
            Some(extension) => format!("{stem}_{index}.{extension}"),
            None => format!("{stem}_{index}"),
        };
        if !exists(&candidate) {
            return candidate;
        }
    }

    // Extremely unlikely, but never overwrite even if every suffix is taken.
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let suffix = format!("{}_{}", std::process::id(), nanos);
    match extension {
        Some(extension) => format!("{stem}_{suffix}.{extension}"),
        None => format!("{stem}_{suffix}"),
    }
}

/// Resolve the actual destination path inside `directory`, never overwriting.
pub fn unique_path(directory: &Path, filename: &str) -> std::path::PathBuf {
    let name = collision_safe_name(filename, |candidate| directory.join(candidate).exists());
    directory.join(name)
}

pub fn normalize_separators(input: &str) -> String {
    if cfg!(windows) {
        input.replace('/', "\\")
    } else {
        input.replace('\\', "/")
    }
}

/// Lexical containment check used by the MCP server: every tool move must stay
/// inside the folder the caller named. No filesystem access, so it is testable.
pub fn path_within(root: &str, child: &str) -> bool {
    let separator = if cfg!(windows) { '\\' } else { '/' };
    let root_owned = normalize_separators(root);
    let root_normalized = root_owned.trim_end_matches(separator);
    let child_normalized = normalize_separators(child);
    if root_normalized.is_empty() {
        return false;
    }
    let prefix = format!("{root_normalized}{separator}");
    if cfg!(windows) {
        child_normalized.to_lowercase().starts_with(&prefix.to_lowercase())
    } else {
        child_normalized.starts_with(&prefix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn sanitizes_unsafe_filename_characters() {
        let result = safe_filename("  report:Q1?.pdf  ");
        assert_eq!(result, "report_Q1_.pdf");

        let result = safe_filename("..\\bad|name<>:\"/");
        assert!(!result.contains('\\'));
        assert!(!result.contains('/'));
        assert!(!result.contains(':'));
        assert!(result.starts_with("_bad_name"));
    }

    #[test]
    fn empty_names_do_not_produce_an_empty_filename() {
        assert_eq!(safe_filename("   ...   "), "untitled");
        assert_eq!(safe_filename(""), "untitled");
    }

    #[test]
    fn collision_appends_suffix_before_extension() {
        let taken: HashSet<String> = ["report.pdf".into(), "report_1.pdf".into()].into_iter().collect();
        let result = collision_safe_name("report.pdf", |name| taken.contains(name));
        assert_eq!(result, "report_2.pdf");
    }

    #[test]
    fn collision_without_extension_uses_plain_suffix() {
        let result = collision_safe_name("Makefile", |name| name == "Makefile");
        assert_eq!(result, "Makefile_1");
    }

    #[test]
    fn unique_name_is_returned_unchanged_when_free() {
        let result = collision_safe_name("notes.md", |_| false);
        assert_eq!(result, "notes.md");
    }

    #[test]
    fn path_containment_accepts_children_and_rejects_siblings() {
        assert!(path_within("C:/Downloads", "C:\\Downloads\\invoice.pdf"));
        assert!(!path_within("C:/Downloads", "C:/Documents/invoice.pdf"));
        assert!(!path_within("C:/Downloads", "C:/DownloadsEvil/file.pdf"));
        assert!(!path_within("", "C:/Downloads/file.pdf"));
    }

    #[test]
    fn separators_match_the_current_platform() {
        let input = "Documents/Invoices\\2026";
        let output = normalize_separators(input);
        if cfg!(windows) {
            assert_eq!(output, "Documents\\Invoices\\2026");
        } else {
            assert_eq!(output, "Documents/Invoices/2026");
        }
    }
}
