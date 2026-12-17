//! Small cross-cutting helpers shared by the analysis and file commands.
//!
//! Includes the path-containment engine used by every filesystem entry point:
//! all destinations must be relative paths resolved inside an explicitly
//! approved root, with symlinks rejected along the way.

use std::{
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::error::TidyError;

/// Maximum characters in a user/AI supplied relative folder path.
pub const MAX_TARGET_FOLDER_LEN: usize = 128;
/// Maximum number of directory components in a relative folder path.
pub const MAX_TARGET_FOLDER_DEPTH: usize = 6;
/// Maximum characters in a generated filename (leaves room for unique suffixes).
pub const MAX_FILENAME_LEN: usize = 180;

/// Strip accidental trailing duplicate-suffix spam from a filename stem:
/// `report 1 1 1 1`, `demo_1_1_1`, `notes 111111`, `file-1111`.
///
/// Only a trailing run of at least two separate `1` tokens, or a trailing
/// unbroken run of three or more `1`s, is removed. Real dates such as
/// `2026-11-11` (two-digit tokens) and a single `Part 1` are left untouched.
/// Returns the trimmed stem, or the original stem if nothing would remain.
pub fn strip_messy_suffix(stem: &str) -> String {
    let original = stem.trim();
    if original.is_empty() {
        return String::new();
    }
    let mut value = original.to_string();
    loop {
        let trimmed = value.trim_end_matches([' ', '_', '-']);
        if trimmed.is_empty() {
            break;
        }
        let tokens: Vec<&str> = trimmed.rsplit([' ', '_', '-']).collect();
        let trailing_ones = tokens.iter().take_while(|token| **token == "1").count();
        if trailing_ones >= 2 {
            let bytes = trimmed.as_bytes();
            let mut end = trimmed.len();
            for _ in 0..trailing_ones {
                while end > 0 && matches!(bytes[end - 1], b' ' | b'_' | b'-') {
                    end -= 1;
                }
                if end > 0 && bytes[end - 1] == b'1' {
                    end -= 1;
                }
            }
            let candidate = trimmed[..end].trim_end_matches([' ', '_', '-']).to_string();
            if !candidate.is_empty() {
                value = candidate;
                continue;
            }
            break;
        }
        let last_token = trimmed.rsplit([' ', '_', '-']).next().unwrap_or("");
        let trailing_digits = last_token.chars().rev().take_while(|ch| *ch == '1').count();
        if trailing_digits >= 3 {
            let cut = trimmed.len() - trailing_digits;
            let candidate = trimmed[..cut].trim_end_matches([' ', '_', '-']).to_string();
            if !candidate.is_empty() {
                value = candidate;
                continue;
            }
        }
        break;
    }
    let result = value.trim_end_matches([' ', '_', '-']).trim();
    if result.is_empty() {
        original.to_string()
    } else {
        result.to_string()
    }
}

fn is_windows_reserved(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches([' ', '.'])
        .to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    const NUMBERS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];
    stem.strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .map(|number| NUMBERS.contains(&number))
        .unwrap_or(false)
}

fn truncate_preserving_extension(name: &str, max_chars: usize) -> String {
    if name.chars().count() <= max_chars {
        return name.to_string();
    }
    let path = Path::new(name);
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or(name);
    if extension.is_empty() {
        return name.chars().take(max_chars).collect();
    }
    let suffix_len = extension.chars().count() + 1;
    if suffix_len >= max_chars {
        return name.chars().take(max_chars).collect();
    }
    let keep = max_chars - suffix_len;
    let truncated: String = stem.chars().take(keep).collect();
    format!("{}.{}", truncated.trim_end(), extension)
}

/// Replace characters that are unsafe in a filename and strip stray dots.
/// Never returns an empty string, so a move always has a usable target name.
/// Also strips control characters, caps length and avoids Windows reserved
/// device names (`CON`, `NUL`, `COM1`, …).
pub fn safe_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|character| !character.is_control())
        .map(|character| {
            if matches!(
                character,
                '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
            ) {
                '_'
            } else {
                character
            }
        })
        .collect();
    let mut trimmed = cleaned.trim().trim_matches('.').trim().to_string();
    if trimmed.is_empty() {
        return "untitled".to_string();
    }
    if trimmed.chars().count() > MAX_FILENAME_LEN {
        trimmed = truncate_preserving_extension(&trimmed, MAX_FILENAME_LEN);
    }
    if is_windows_reserved(&trimmed) {
        trimmed = format!("_{trimmed}");
    }
    trimmed
}

/// Split a filename stem into `(base, existing_counter)`. Recognises:
/// * `name_1`, `name_2`, … (underscore + trailing digits)
/// * `name1` (a single trailing digit) and repeated `1`s such as the old
///   `name111111` loop artifact, which normalise to `name` with counter 1.
///   Legitimate multi-digit endings without an underscore (dates, camera ids)
///   are left untouched so they are not mistaken for collision counters.
fn split_collision_suffix(stem: &str) -> (String, u64) {
    let bytes = stem.as_bytes();
    let mut digit_start = bytes.len();
    while digit_start > 0 && bytes[digit_start - 1].is_ascii_digit() {
        digit_start -= 1;
    }
    if digit_start == bytes.len() || digit_start == 0 {
        return (stem.to_string(), 0);
    }
    let digits = &stem[digit_start..];
    let before = &stem[..digit_start];
    let (base, counter) = match before.strip_suffix('_') {
        Some(base) if !base.trim().is_empty() => {
            // Only short, non-zero-padded suffixes (`_1` … `_999`) count as
            // collision counters. Multi-digit ids/years (`report_2026`,
            // `scan_0042`) keep their original stem and get a `_1` appended.
            if digits.len() > 3 || digits.starts_with('0') {
                return (stem.to_string(), 0);
            }
            let parsed = digits.parse::<u64>().ok().filter(|value| *value > 0);
            match parsed {
                Some(value) => (base.to_string(), value),
                None => return (stem.to_string(), 0),
            }
        }
        _ if (digits.len() == 1 && digits != "0") || digits.bytes().all(|byte| byte == b'1') => {
            (before.to_string(), 1)
        }
        _ => return (stem.to_string(), 0),
    };
    if base.trim().is_empty() {
        return (stem.to_string(), 0);
    }
    (base, counter)
}

/// Return a name that does not collide, appending `_1`, `_2` … before the
/// extension. If the stem already carries a collision suffix (`name_1`,
/// `name1`, or legacy `name111111`), the counter increments cleanly
/// (`name_2`, `name_3`, …) instead of concatenating more `1`s.
/// `exists` is a predicate so the logic is testable without I/O.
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
    let (base, current) = split_collision_suffix(stem);
    let start = current.saturating_add(1).max(1);

    for offset in 0..1000u64 {
        let index = start.saturating_add(offset);
        let candidate = match extension {
            Some(extension) => format!("{base}_{index}.{extension}"),
            None => format!("{base}_{index}"),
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
        Some(extension) => format!("{base}_{suffix}.{extension}"),
        None => format!("{base}_{suffix}"),
    }
}

/// True when any path component (or symlink) currently exists at `path`.
/// Uses `symlink_metadata` so broken symlinks also count as occupied.
fn path_occupied(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Resolve a non-colliding destination inside `directory`, never overwriting
/// existing entries (including dangling symlinks).
pub fn unique_path(directory: &Path, filename: &str) -> PathBuf {
    let sanitized = safe_filename(filename);
    let name = collision_safe_name(&sanitized, |candidate| {
        path_occupied(&directory.join(candidate))
    });
    directory.join(name)
}

pub fn normalize_separators(input: &str) -> String {
    if cfg!(windows) {
        input.replace('/', "\\")
    } else {
        input.replace('\\', "/")
    }
}

/// Lexical containment check: every tool move must stay inside the folder the
/// caller named. Rejects `..` traversal components and requires a real path
/// segment boundary (so `DownloadsEvil` is not inside `Downloads`). This is a
/// cheap first line of defence; filesystem operations additionally canonicalise
/// and reject symlinks via [`resolve_safe_target`].
pub fn path_within(root: &str, child: &str) -> bool {
    let root_normalized = normalize_separators(root);
    let child_normalized = normalize_separators(child);
    if root_normalized.trim().is_empty() || child_normalized.trim().is_empty() {
        return false;
    }

    let has_traversal = |value: &str| value.split(['/', '\\']).any(|part| part == "..");
    if has_traversal(&root_normalized) || has_traversal(&child_normalized) {
        return false;
    }

    let split = |value: &str| -> Vec<String> {
        value
            .split(['/', '\\'])
            .filter(|part| !part.is_empty() && *part != ".")
            .map(|part| {
                if cfg!(windows) {
                    part.to_ascii_lowercase()
                } else {
                    part.to_string()
                }
            })
            .collect()
    };

    let root_parts = split(&root_normalized);
    let child_parts = split(&child_normalized);
    if root_parts.is_empty() || child_parts.len() <= root_parts.len() {
        return false;
    }
    child_parts[..root_parts.len()] == root_parts[..]
}

/// Validate a destination folder supplied by a rule, the renderer, or an AI
/// model. Returns the normalised component list. An empty folder is allowed
/// for the non-strict path (meaning "stay in the source folder").
///
/// Rejects absolute paths, drive/UNC prefixes, `..`/`.` components, empty
/// components, control characters, reserved device names and over-long or
/// over-nested paths. `strict` additionally allows only ASCII alphanumerics,
/// spaces, `_`, `-` and forward slashes (used for AI output).
pub fn validate_relative_folder(folder: &str, strict: bool) -> Result<Vec<String>, TidyError> {
    let trimmed = folder.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.chars().count() > MAX_TARGET_FOLDER_LEN {
        return Err(TidyError::PathEscape(
            "Target folder path is too long".to_string(),
        ));
    }
    if trimmed.chars().any(|character| character.is_control()) {
        return Err(TidyError::PathEscape(
            "Target folder contains control characters".to_string(),
        ));
    }
    let first = trimmed.chars().next().unwrap_or_default();
    if first == '/' || first == '\\' {
        return Err(TidyError::PathEscape(
            "Target folder must be a relative path".to_string(),
        ));
    }
    if trimmed.contains(':') {
        return Err(TidyError::PathEscape(
            "Target folder must not contain ':' or a drive prefix".to_string(),
        ));
    }
    if trimmed.starts_with("//") || trimmed.starts_with("\\\\") {
        return Err(TidyError::PathEscape(
            "Target folder must not be a UNC path".to_string(),
        ));
    }
    if strict && trimmed.contains('\\') {
        return Err(TidyError::PathEscape(
            "Target folder must use '/' separators".to_string(),
        ));
    }

    let normalized = trimmed.replace('\\', "/");
    if normalized.contains("//") {
        return Err(TidyError::PathEscape(
            "Target folder contains an empty path component".to_string(),
        ));
    }

    let mut components = Vec::new();
    for raw in normalized.split('/') {
        let part = raw.trim();
        if part.is_empty() {
            return Err(TidyError::PathEscape(
                "Target folder contains an empty path component".to_string(),
            ));
        }
        if part == "." || part == ".." {
            return Err(TidyError::PathEscape(
                "Target folder must not contain '.' or '..' components".to_string(),
            ));
        }
        if part.ends_with('.') || part.ends_with(' ') {
            return Err(TidyError::PathEscape(
                "Target folder component ends with a dot or space".to_string(),
            ));
        }
        if part.chars().count() > 64 {
            return Err(TidyError::PathEscape(
                "Target folder component is too long".to_string(),
            ));
        }
        if is_windows_reserved(part) {
            return Err(TidyError::PathEscape(
                "Target folder uses a reserved device name".to_string(),
            ));
        }
        let allowed = if strict {
            part.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, ' ' | '_' | '-')
            })
        } else {
            part.chars().all(|character| {
                character.is_alphanumeric()
                    || matches!(
                        character,
                        ' ' | '_' | '-' | '.' | '&' | '\'' | '(' | ')' | '+' | ','
                    )
            })
        };
        if !allowed {
            return Err(TidyError::PathEscape(format!(
                "Target folder component contains unsupported characters: {part}"
            )));
        }
        components.push(part.to_string());
    }

    if components.is_empty() {
        return Err(TidyError::PathEscape("Target folder is empty".to_string()));
    }
    if components.len() > MAX_TARGET_FOLDER_DEPTH {
        return Err(TidyError::PathEscape(
            "Target folder is nested too deeply".to_string(),
        ));
    }
    Ok(components)
}

/// Sanitise a suggested filename for `source_name` while guaranteeing the
/// original file extension is preserved. Returns `None` when the suggestion is
/// invalid or would change/hide the extension (callers then keep the baseline).
pub fn suggested_name_for_source(source_name: &str, suggested_name: &str) -> Option<String> {
    let trimmed = suggested_name.trim();
    if trimmed.is_empty() || trimmed.contains('/') || trimmed.contains('\\') {
        return None;
    }
    let sanitized = safe_filename(trimmed);
    if sanitized == "untitled" {
        return None;
    }
    let source_extension = Path::new(source_name)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    let suggested_path = Path::new(&sanitized);
    let suggested_extension = suggested_path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("");

    if source_extension.is_empty() {
        // A file without an extension must not be given one by an AI proposal.
        if !suggested_extension.is_empty() {
            return None;
        }
        return Some(sanitized);
    }
    if !source_extension.eq_ignore_ascii_case(suggested_extension) {
        return None;
    }
    let stem = suggested_path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    if stem.trim().is_empty() {
        return None;
    }
    Some(safe_filename(&format!(
        "{stem}.{}",
        source_extension.to_ascii_lowercase()
    )))
}

/// Strip Windows verbatim prefixes (`\\?\C://…`, `\\?\UNC\…`) so paths
/// stored in history and shown in the UI stay user-friendly.
pub fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest.to_string());
        }
    }
    path
}

/// Canonicalise an approved root folder and verify it is a directory.
pub fn canonical_approved_root(approved_root: &Path) -> Result<PathBuf, TidyError> {
    let canonical = strip_verbatim_prefix(fs::canonicalize(approved_root).map_err(|error| {
        TidyError::PathEscape(format!(
            "Approved root is not accessible ({}): {error}",
            approved_root.display()
        ))
    })?);
    let metadata = fs::metadata(&canonical).map_err(|error| {
        TidyError::PathEscape(format!("Could not inspect approved root: {error}"))
    })?;
    if !metadata.is_dir() {
        return Err(TidyError::PathEscape(format!(
            "Approved root is not a directory: {}",
            approved_root.display()
        )));
    }
    Ok(canonical)
}

/// Canonicalise an existing regular file and verify it is strictly inside
/// `approved_root`, rejecting symlinks at the final component.
pub fn resolve_existing_within_root(
    approved_root: &Path,
    candidate: &Path,
) -> Result<PathBuf, TidyError> {
    let canonical_root = canonical_approved_root(approved_root)?;
    let metadata = fs::symlink_metadata(candidate).map_err(|error| {
        TidyError::PathEscape(format!(
            "File is not accessible ({}): {error}",
            candidate.display()
        ))
    })?;
    if metadata.file_type().is_symlink() {
        return Err(TidyError::PathEscape(format!(
            "Refusing to operate on symlink: {}",
            candidate.display()
        )));
    }
    if !metadata.is_file() {
        return Err(TidyError::PathEscape(format!(
            "Not a regular file: {}",
            candidate.display()
        )));
    }
    let canonical =
        strip_verbatim_prefix(fs::canonicalize(candidate).map_err(|error| {
            TidyError::PathEscape(format!("Could not resolve file path: {error}"))
        })?);
    if canonical == canonical_root || !canonical.starts_with(&canonical_root) {
        return Err(TidyError::PathEscape(format!(
            "Path is outside the approved folder: {}",
            candidate.display()
        )));
    }
    Ok(canonical)
}

/// Walk destination directory components under `canonical_root`, rejecting any
/// existing symlink/junction component. Returns the final directory path.
fn walk_safe_components(
    canonical_root: &Path,
    components: &[String],
) -> Result<PathBuf, TidyError> {
    let mut current = canonical_root.to_path_buf();
    for component in components {
        let next = current.join(component);
        match fs::symlink_metadata(&next) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(TidyError::PathEscape(format!(
                        "Refusing symlinked destination folder: {}",
                        next.display()
                    )));
                }
                if !metadata.is_dir() {
                    return Err(TidyError::PathEscape(format!(
                        "Destination component is not a directory: {}",
                        next.display()
                    )));
                }
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => {
                return Err(TidyError::PathEscape(format!(
                    "Could not inspect destination folder ({}): {error}",
                    next.display()
                )))
            }
        }
        current = next;
    }
    Ok(current)
}

/// Resolve a safe destination for moving `source` within `approved_root`.
///
/// * `target_folder` must be a short relative path (no drive/UNC prefix, no
///   `..`, safe depth/length, no unsupported characters).
/// * `source` must be a regular non-symlink file strictly inside the
///   canonicalised `approved_root`.
/// * every existing destination directory component must not be a symlink or
///   junction; missing components will be created by the caller.
/// * `suggested_name` is sanitised and must preserve the source extension.
///
/// Returns a non-colliding destination path (never overwrites an existing
/// entry).
pub fn resolve_safe_target(
    approved_root: &Path,
    source: &Path,
    target_folder: &str,
    suggested_name: &str,
) -> Result<PathBuf, TidyError> {
    let canonical_root = canonical_approved_root(approved_root)?;
    let components = validate_relative_folder(target_folder, false)?;
    let canonical_source = resolve_existing_within_root(&canonical_root, source)?;

    let destination_dir = walk_safe_components(&canonical_root, &components)?;

    let source_name = canonical_source
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("file");
    let filename = suggested_name_for_source(source_name, suggested_name).ok_or_else(|| {
        TidyError::PathEscape(format!(
            "Refusing suggested name that changes or hides the file extension: {suggested_name}"
        ))
    })?;
    // A row whose folder and name already match the file on disk is a no-op.
    // Return the source path itself instead of treating it as a collision and
    // silently renaming the file to `name_1.ext`.
    let target = destination_dir.join(&filename);
    if target == canonical_source {
        return Ok(canonical_source);
    }
    Ok(unique_path(&destination_dir, &filename))
}

/// Resolve the destination for restoring a recorded move, validating lexical
/// containment inside `approved_root` and rejecting symlinked directories.
/// Unlike [`resolve_safe_target`] this returns the exact recorded path so undo
/// can detect conflicts instead of silently renaming with `_1`.
pub fn resolve_restore_destination(
    approved_root: &Path,
    original_path: &Path,
) -> Result<PathBuf, TidyError> {
    let canonical_root = canonical_approved_root(approved_root)?;
    let relative = original_path
        .strip_prefix(&canonical_root)
        .or_else(|_| original_path.strip_prefix(approved_root))
        .map_err(|_| {
            TidyError::PathEscape(format!(
                "Recorded path is outside the approved folder: {}",
                original_path.display()
            ))
        })?;

    let mut components: Vec<String> = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(value) => {
                let text = value.to_str().ok_or_else(|| {
                    TidyError::PathEscape("Recorded path is not valid UTF-8".to_string())
                })?;
                components.push(text.to_string());
            }
            _ => {
                return Err(TidyError::PathEscape(
                    "Recorded path contains an unsafe component".to_string(),
                ));
            }
        }
    }
    let (filename, folder_components) = components
        .split_last()
        .ok_or_else(|| TidyError::PathEscape("Recorded path has no file name".to_string()))?;
    let folder = folder_components.join("/");
    let validated = validate_relative_folder(&folder, false)?;
    let directory = walk_safe_components(&canonical_root, &validated)?;
    Ok(directory.join(safe_filename(filename)))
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
    fn reserved_device_names_and_long_names_are_neutralised() {
        assert_eq!(safe_filename("CON"), "_CON");
        assert_eq!(safe_filename("nul.txt"), "_nul.txt");
        assert_eq!(safe_filename("COM1.log"), "_COM1.log");
        assert_eq!(safe_filename("LPT9"), "_LPT9");
        let long = format!("{}.pdf", "a".repeat(400));
        let sanitized = safe_filename(&long);
        assert!(sanitized.chars().count() <= MAX_FILENAME_LEN);
        assert!(sanitized.ends_with(".pdf"));
    }

    #[test]
    fn collision_appends_suffix_before_extension() {
        let taken: HashSet<String> = ["report.pdf".into(), "report_1.pdf".into()]
            .into_iter()
            .collect();
        let result = collision_safe_name("report.pdf", |name| taken.contains(name));
        assert_eq!(result, "report_2.pdf");
    }

    #[test]
    fn collision_without_extension_uses_plain_suffix() {
        let result = collision_safe_name("Makefile", |name| name == "Makefile");
        assert_eq!(result, "Makefile_1");
    }

    #[test]
    fn collision_suffixes_increment_cleanly_and_never_concatenate_ones() {
        // Repeated collisions walk _1 → _2 → _3 cleanly.
        let mut taken: HashSet<String> = ["name.png".into()].into_iter().collect();
        let mut next = "name.png".to_string();
        for expected in ["name_1.png", "name_2.png", "name_3.png"] {
            next = collision_safe_name(&next, |candidate| taken.contains(candidate));
            assert_eq!(next, expected);
            assert!(!next.contains("111"));
            taken.insert(next.clone());
        }

        // A stem that already ends with _1 increments to _2, then _3.
        let taken: HashSet<String> = ["name_1.png".into(), "name_2.png".into()]
            .into_iter()
            .collect();
        assert_eq!(
            collision_safe_name("name_1.png", |candidate| taken.contains(candidate)),
            "name_3.png"
        );

        // A stem ending in a bare 1 (or a legacy run of 1s) increments cleanly.
        assert_eq!(
            collision_safe_name("name1.png", |candidate| {
                candidate == "name1.png" || candidate == "name_1.png"
            }),
            "name_2.png"
        );
        let legacy: HashSet<String> = ["file1111111.png".into()].into_iter().collect();
        assert_eq!(
            collision_safe_name("file1111111.png", |candidate| legacy.contains(candidate)),
            "file_2.png"
        );

        // Real multi-digit endings are preserved, only a suffix is appended.
        let dated: HashSet<String> = ["report_2026.pdf".into()].into_iter().collect();
        assert_eq!(
            collision_safe_name("report_2026.pdf", |candidate| dated.contains(candidate)),
            "report_2026_1.pdf"
        );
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
    fn path_containment_rejects_parent_traversal() {
        assert!(!path_within(
            "C:/Downloads",
            "C:/Downloads/../Documents/secret.pdf"
        ));
        assert!(!path_within(
            "C:/Downloads",
            "C:\\Downloads\\..\\AppData\\evil.pdf"
        ));
        assert!(!path_within("C:/Downloads/..", "C:/Downloads/file.pdf"));
    }

    #[test]
    fn relative_folder_validation_rejects_unsafe_targets() {
        assert!(validate_relative_folder("Documents/Invoices", false).is_ok());
        assert!(validate_relative_folder("Photos/2026/2026-03", true).is_ok());
        assert!(validate_relative_folder("", false).unwrap().is_empty());

        for bad in [
            "D:/Sorted",
            "C:\\Windows\\System32",
            "\\\\server\\share\\folder",
            "/etc",
            "..",
            "../outside",
            "Documents/../../outside",
            "Documents/./Invoices",
            "Documents//Invoices",
            "Documents/",
            "bad:name",
        ] {
            assert!(
                validate_relative_folder(bad, false).is_err(),
                "should reject {bad}"
            );
        }
        // Strict mode rejects characters outside the AI allowlist.
        assert!(validate_relative_folder("Documents/Invoices!", true).is_err());
        assert!(validate_relative_folder("Documents\\Invoices", true).is_err());
        assert!(validate_relative_folder("a/b/c/d/e/f/g", false).is_err());
    }

    #[test]
    fn suggested_names_must_keep_the_source_extension() {
        assert_eq!(
            suggested_name_for_source("scan.pdf", "2026 Invoice.pdf").as_deref(),
            Some("2026 Invoice.pdf")
        );
        assert_eq!(
            suggested_name_for_source("scan.PDF", "2026 Invoice.PDF").as_deref(),
            Some("2026 Invoice.pdf")
        );
        assert!(suggested_name_for_source("scan.pdf", "2026 Invoice.exe").is_none());
        assert!(suggested_name_for_source("scan.pdf", "2026 Invoice").is_none());
        assert!(suggested_name_for_source("Makefile", "Makefile.exe").is_none());
        assert!(suggested_name_for_source("scan.pdf", "../evil.pdf").is_none());
    }

    fn temp_test_dir(label: &str) -> PathBuf {
        let unique = format!(
            "tidylocal-util-{}-{}-{}",
            label,
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        );
        let root = std::env::temp_dir().join(unique);
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[cfg(windows)]
    fn create_dir_link(link: &Path, target: &Path) -> bool {
        std::os::windows::fs::symlink_dir(target, link).is_ok()
    }
    #[cfg(unix)]
    fn create_dir_link(link: &Path, target: &Path) -> bool {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(all(not(windows), not(unix)))]
    fn create_dir_link(_link: &Path, _target: &Path) -> bool {
        false
    }

    #[cfg(windows)]
    fn create_file_link(link: &Path, target: &Path) -> bool {
        std::os::windows::fs::symlink_file(target, link).is_ok()
    }
    #[cfg(unix)]
    fn create_file_link(link: &Path, target: &Path) -> bool {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(all(not(windows), not(unix)))]
    fn create_file_link(_link: &Path, _target: &Path) -> bool {
        false
    }

    #[test]
    fn resolve_safe_target_accepts_valid_relative_targets() {
        let root = temp_test_dir("valid");
        let source = root.join("scan_0042.pdf");
        fs::write(&source, b"DATA").unwrap();
        let destination =
            resolve_safe_target(&root, &source, "Documents/Invoices", "2026 Invoice.pdf").unwrap();
        assert!(destination.starts_with(canonical_approved_root(&root).unwrap()));
        assert!(destination.ends_with("Documents/Invoices/2026 Invoice.pdf"));

        // Existing destination gets a collision-safe suffix.
        fs::create_dir_all(root.join("Documents/Invoices")).unwrap();
        fs::write(destination.clone(), b"EXISTING").unwrap();
        let second =
            resolve_safe_target(&root, &source, "Documents/Invoices", "2026 Invoice.pdf").unwrap();
        assert!(second.ends_with("Documents/Invoices/2026 Invoice_1.pdf"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn resolve_safe_target_rejects_traversal_absolute_and_outside_sources() {
        let root = temp_test_dir("reject");
        let outside = temp_test_dir("outside");
        let source = root.join("scan_0042.pdf");
        let outside_source = outside.join("secret.pdf");
        fs::write(&source, b"DATA").unwrap();
        fs::write(&outside_source, b"SECRET").unwrap();

        assert!(resolve_safe_target(&root, &source, "../outside", "a.pdf").is_err());
        assert!(resolve_safe_target(&root, &source, "Documents/../../outside", "a.pdf").is_err());
        assert!(resolve_safe_target(&root, &source, "D:/Sorted", "a.pdf").is_err());
        assert!(resolve_safe_target(&root, &source, r"\\server\share", "a.pdf").is_err());
        assert!(resolve_safe_target(&root, &source, "/etc", "a.pdf").is_err());
        assert!(resolve_safe_target(&root, &outside_source, "Documents", "secret.pdf").is_err());

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn resolve_safe_target_rejects_symlinked_destination_and_source() {
        let root = temp_test_dir("symlink");
        let outside = temp_test_dir("symtarget");
        let source = root.join("scan_0042.pdf");
        fs::write(&source, b"DATA").unwrap();
        let outside_source = outside.join("secret.pdf");
        fs::write(&outside_source, b"SECRET").unwrap();

        // Symlinked destination directory that points outside the root.
        if create_dir_link(&root.join("Linked"), &outside) {
            assert!(
                resolve_safe_target(&root, &source, "Linked", "a.pdf").is_err(),
                "symlinked destination folder must be rejected"
            );
        }

        // Symlinked source file that points outside the root.
        if create_file_link(&root.join("alias.pdf"), &outside_source) {
            assert!(
                resolve_safe_target(&root, &root.join("alias.pdf"), "Documents", "alias.pdf")
                    .is_err(),
                "symlinked source file must be rejected"
            );
        }

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn resolve_restore_destination_requires_recorded_paths_inside_root() {
        let root = temp_test_dir("restore");
        let outside = temp_test_dir("restoreoutside");
        let inside = canonical_approved_root(&root)
            .unwrap()
            .join("Documents/Invoice.pdf");
        let destination = resolve_restore_destination(&root, &inside).unwrap();
        assert!(destination.ends_with("Documents/Invoice.pdf"));
        assert!(resolve_restore_destination(&root, Path::new("D:/outside/Invoice.pdf")).is_err());
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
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

    #[test]
    fn messy_trailing_duplicate_suffixes_are_stripped() {
        assert_eq!(strip_messy_suffix("demo 2min 1 1 1 1 1_1"), "demo 2min");
        assert_eq!(strip_messy_suffix("notes_1_1_1"), "notes");
        assert_eq!(strip_messy_suffix("report 111111"), "report");
        assert_eq!(strip_messy_suffix("file-1111"), "file");
        assert_eq!(
            strip_messy_suffix("My Project 2026 11 25 at 02.56.11 1 1 1_1"),
            "My Project 2026 11 25 at 02.56.11"
        );
        // Real dates and meaningful single digits are preserved.
        assert_eq!(
            strip_messy_suffix("Invoice 2026-11-11"),
            "Invoice 2026-11-11"
        );
        assert_eq!(strip_messy_suffix("Part 1"), "Part 1");
        assert_eq!(strip_messy_suffix("IMG_4821"), "IMG_4821");
        // Nothing useful disappears.
        assert_eq!(strip_messy_suffix("1 1 1"), "1 1 1");
        assert_eq!(strip_messy_suffix(""), "");
    }
}
