//! Tier 1 — fast, deterministic analysis. No AI, no network, works everywhere.

use regex::Regex;

use crate::{
    extract::{category_for_extension, exif_supported},
    models::{AnalysisRule, FileMeta, Suggestion},
    util,
};

/// (needle, destination folder, display label)
const KEYWORDS: &[(&str, &str, &str)] = &[
    ("invoice", "Documents/Invoices", "Invoice"),
    ("receipt", "Documents/Receipts", "Receipt"),
    ("expense", "Finance/Expenses", "Expense"),
    ("resume", "Documents/Resumes", "Resume"),
    ("cv", "Documents/Resumes", "Resume"),
    ("contract", "Documents/Contracts", "Contract"),
    ("agreement", "Documents/Contracts", "Agreement"),
    ("screenshot", "Pictures/Screenshots", "Screenshot"),
    ("report", "Documents/Reports", "Report"),
    ("meeting", "Documents/Meetings", "Meeting Minutes"),
    ("minutes", "Documents/Meetings", "Meeting Minutes"),
    ("notes", "Documents/Notes", "Notes"),
    ("tax", "Documents/Taxes", "Tax Document"),
    ("photo", "Pictures/Photos", "Photo"),
];

fn matches_pattern(pattern: &str, name: &str) -> bool {
    let haystack = name.to_lowercase();
    let needle = pattern.to_lowercase();

    if !needle.contains('*') {
        return haystack.contains(&needle);
    }

    let parts: Vec<&str> = needle.split('*').collect();
    let mut cursor = 0usize;
    for (index, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if index == 0 {
            if !haystack.starts_with(*part) {
                return false;
            }
            cursor = part.len();
        } else if index == parts.len() - 1 {
            if !haystack[cursor..].ends_with(*part) {
                return false;
            }
        } else {
            match haystack[cursor..].find(*part) {
                Some(position) => cursor += position + part.len(),
                None => return false,
            }
        }
    }
    true
}

fn clean_stem(stem: &str) -> String {
    // Accidental duplicate-suffix spam (" 1 1 1 1", "_1_1", "111111") is
    // stripped before any keyword/date naming so it never reaches a filename.
    let without_spam = util::strip_messy_suffix(stem);
    let duplicate = Regex::new(r"(?i)[\s_\-]*\(\d+\)").ok();
    let noise = Regex::new(r"(?i)[\s_\-]*(final|draft|copy|v\d+)").ok();
    let mut cleaned = without_spam;
    if let Some(pattern) = duplicate {
        cleaned = pattern.replace_all(&cleaned, "").into_owned();
    }
    if let Some(pattern) = noise {
        cleaned = pattern.replace_all(&cleaned, "").into_owned();
    }
    let collapsed = Regex::new(r"[\s_\-]+").ok();
    if let Some(pattern) = collapsed {
        cleaned = pattern.replace_all(&cleaned, " ").into_owned();
    }
    cleaned.trim().to_string()
}

const MEDIA_EXTENSIONS: &[&str] = &[
    "mp4", "mkv", "mov", "avi", "webm", "wmv", "flv", "m4v", "mpg", "mpeg", "mp3", "wav", "flac",
    "m4a", "ogg", "aac", "wma", "opus",
];
const INSTALLER_EXTENSIONS: &[&str] = &[
    "exe", "msi", "msix", "appx", "dmg", "pkg", "deb", "rpm", "apk", "appimage",
];
const SHEET_EXTENSIONS: &[&str] = &["xls", "xlsx", "xlsm", "ods", "csv", "tsv", "numbers"];

/// Concrete, non-empty destination folder for every file category. Rules and
/// AI analysis always land files in one of these folders (or a keyword/rule
/// subfolder) unless the user explicitly chooses "Rename in place".
pub fn default_folder_for(extension: &str, category: &str) -> &'static str {
    let ext = extension.to_lowercase();
    if INSTALLER_EXTENSIONS.contains(&ext.as_str()) {
        return "Installers";
    }
    if MEDIA_EXTENSIONS.contains(&ext.as_str()) {
        return "Media";
    }
    if SHEET_EXTENSIONS.contains(&ext.as_str()) {
        return "Documents";
    }
    match category {
        "image" => "Images",
        "code" => "Code",
        "archive" => "Archives",
        "pdf" | "document" => "Documents",
        _ => "Others",
    }
}

fn find_date(text: &str) -> Option<String> {
    // Two-digit alternatives come first: without a trailing boundary the regex
    // would otherwise accept just the first digit of a day such as "18" → "01".
    let iso = Regex::new(r"(20\d{2})[-_.](1[0-2]|0?[1-9])[-_.](3[01]|[12]\d|0?[1-9])").ok()?;
    if let Some(captures) = iso.captures(text) {
        return Some(format!(
            "{}-{:02}-{:02}",
            &captures[1],
            captures[2].parse::<u32>().ok()?,
            captures[3].parse::<u32>().ok()?
        ));
    }

    let months = [
        ("jan", "01"),
        ("feb", "02"),
        ("mar", "03"),
        ("apr", "04"),
        ("may", "05"),
        ("jun", "06"),
        ("jul", "07"),
        ("aug", "08"),
        ("sep", "09"),
        ("oct", "10"),
        ("nov", "11"),
        ("dec", "12"),
    ];
    let lower = text.to_lowercase();
    for (month, number) in months {
        let pattern = format!(r"{}\w*\s+(\d{{1,2}}),?\s+(20\d{{2}})", month);
        if let Ok(regex) = Regex::new(&pattern) {
            if let Some(captures) = regex.captures(&lower) {
                return Some(format!(
                    "{}-{}-{:02}",
                    &captures[2],
                    number,
                    captures[1].parse::<u32>().ok()?
                ));
            }
        }
    }
    None
}

fn extension_of(name: &str) -> String {
    std::path::Path::new(name)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_lowercase()
}

/// Convert EXIF's `YYYY:MM:DD HH:MM:SS` into the ISO date used in filenames.
pub fn exif_date_to_iso(raw: &str) -> Option<String> {
    let date = raw.split_whitespace().next().unwrap_or("");
    let parts: Vec<&str> = date.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let year: u32 = parts[0].parse().ok()?;
    let month: u32 = parts[1].parse().ok()?;
    let day: u32 = parts[2].parse().ok()?;
    if !(1970..=2100).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

/// The exact post-sort folder for a photo: `Photos/YYYY/YYYY-MM`.
/// Falls back to the file timestamp when EXIF has no usable date.
pub fn photos_folder(exif_date: Option<&str>, modified_at: &str) -> String {
    let iso = exif_date
        .and_then(exif_date_to_iso)
        .or_else(|| find_date(modified_at))
        .unwrap_or_else(|| modified_at.chars().take(10).collect::<String>());
    if iso.len() < 7 {
        return "Photos".to_string();
    }
    format!("Photos/{}/{}", &iso[..4], &iso[..7])
}

/// Camera strings go into filenames, so strip separators and collapse spaces.
pub fn camera_label(raw: Option<&str>) -> Option<String> {
    let value = raw?.trim();
    if value.is_empty() {
        return None;
    }
    let safe = util::safe_filename(value);
    let collapsed = safe.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        None
    } else {
        Some(collapsed)
    }
}

pub fn analyze(files: &[FileMeta], custom_rules: &[AnalysisRule]) -> Vec<Suggestion> {
    files
        .iter()
        .map(|file| {
            let extension = extension_of(&file.name);
            let category = category_for_extension(&extension).to_string();
            let preview = file.content_preview.clone().unwrap_or_default();
            let stem = std::path::Path::new(&file.name)
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or(&file.name);
            let cleaned = clean_stem(stem);
            let modified_date = file.modified_at.chars().take(10).collect::<String>();
            let content_date = find_date(&preview);
            let date = content_date.clone().unwrap_or(modified_date.clone());

            // User rules always win over heuristics. A rule with an unsafe
            // destination (absolute, traversal, unsupported characters) is
            // ignored so it can never influence a move target.
            let matched_rule = custom_rules.iter().find_map(|rule| {
                if !rule.enabled || !matches_pattern(&rule.match_pattern, &file.name) {
                    return None;
                }
                match util::validate_relative_folder(&rule.destination, false) {
                    Ok(components) if !components.is_empty() => Some((rule, components.join("/"))),
                    Ok(_) => None,
                    Err(error) => {
                        tracing::warn!("Ignoring custom rule '{}': {error}", rule.name);
                        None
                    }
                }
            });

            if let Some((rule, destination)) = matched_rule {
                let suggested_name = if cleaned.is_empty() {
                    file.name.clone()
                } else {
                    format!("{}.{}", cleaned, extension)
                };
                return Suggestion {
                    id: file.id.clone(),
                    original_name: file.name.clone(),
                    original_path: file.path.clone(),
                    suggested_name: util::safe_filename(&suggested_name),
                    target_folder: destination,
                    category,
                    confidence: 98,
                    reason: format!("Custom rule: {}", rule.name),
                    size_bytes: file.size,
                    modified_at: file.modified_at.clone(),
                    duplicate_group: file.duplicate_group.clone(),
                    duplicate_of: file.duplicate_of.clone(),
                    similar_group: file.similar_group.clone(),
                    similar_of: file.similar_of.clone(),
                    similar_kind: file.similar_kind.clone(),
                    content_preview: file.content_preview.clone(),
                    exif_date: file.exif_date.clone(),
                    exif_camera: file.exif_camera.clone(),
                };
            }

            // Tier 1 photo sorting: EXIF metadata is deterministic, offline and
            // free. Custom rules above still take precedence when configured.
            let exif_date_raw = file.exif_date.as_deref();
            let exif_iso = exif_date_raw.and_then(exif_date_to_iso);
            let camera = camera_label(file.exif_camera.as_deref());
            let has_exif = exif_supported(&extension) && (exif_iso.is_some() || camera.is_some());

            if has_exif {
                let date = exif_iso
                    .clone()
                    .or_else(|| content_date.clone())
                    .unwrap_or_else(|| modified_date.clone());
                let core = if cleaned.is_empty() {
                    date.clone()
                } else {
                    format!("{date} {cleaned}")
                };
                let suggested_name = util::safe_filename(&match &camera {
                    Some(model) if !cleaned.to_lowercase().contains(&model.to_lowercase()) => {
                        format!("{core} - {model}.{extension}")
                    }
                    _ => format!("{core}.{extension}"),
                });
                let reason = match (&camera, &exif_iso) {
                    (Some(model), Some(_)) => {
                        format!("EXIF DateTimeOriginal + {model} · zero-AI photo sort")
                    }
                    (Some(model), None) => {
                        format!("EXIF camera {model} · date from file timestamp")
                    }
                    _ => "EXIF DateTimeOriginal · zero-AI photo sort".to_string(),
                };

                return Suggestion {
                    id: file.id.clone(),
                    original_name: file.name.clone(),
                    original_path: file.path.clone(),
                    suggested_name,
                    target_folder: photos_folder(exif_date_raw, &file.modified_at),
                    category,
                    confidence: if exif_iso.is_some() { 94 } else { 88 },
                    reason,
                    size_bytes: file.size,
                    modified_at: file.modified_at.clone(),
                    duplicate_group: file.duplicate_group.clone(),
                    duplicate_of: file.duplicate_of.clone(),
                    similar_group: file.similar_group.clone(),
                    similar_of: file.similar_of.clone(),
                    similar_kind: file.similar_kind.clone(),
                    content_preview: file.content_preview.clone(),
                    exif_date: file.exif_date.clone(),
                    exif_camera: file.exif_camera.clone(),
                };
            }

            // Score every keyword instead of taking the first match: real
            // documents mention several categories (a contract's payment
            // clause often contains "invoice"). A filename hit outweighs an
            // incidental body mention; ties keep KEYWORDS priority order.
            let lower_name = file.name.to_lowercase();
            let lower_preview = preview.to_lowercase();
            let mut best: Option<(&str, &str, &str, u32)> = None;
            for (needle, folder, label) in KEYWORDS {
                let name_hits = lower_name.matches(needle).count() as u32;
                let content_hits = lower_preview.matches(needle).count().min(4) as u32;
                if name_hits == 0 && content_hits == 0 {
                    continue;
                }
                let score = name_hits * 12 + content_hits;
                if best.is_none_or(|(_, _, _, best_score)| score > best_score) {
                    best = Some((needle, folder, label, score));
                }
            }
            let (destination, label, in_content, in_name) = match best {
                Some((needle, folder, label, _)) => (
                    folder.to_string(),
                    label.to_string(),
                    lower_preview.contains(needle),
                    lower_name.contains(needle),
                ),
                // Never leave the destination empty: unmatched files still get
                // a concrete category folder unless the user opted into
                // "Rename in place" (handled by the caller).
                None => (
                    default_folder_for(&extension, &category).to_string(),
                    String::new(),
                    false,
                    false,
                ),
            };

            let suggested_name = util::safe_filename(&if !label.is_empty() {
                if cleaned.is_empty()
                    || cleaned.to_lowercase().contains(&label.to_lowercase())
                    || cleaned.len() < 10
                {
                    format!("{} {}.{}", date, label, extension)
                } else {
                    format!("{} {} - {}.{}", date, label, cleaned, extension)
                }
            } else if cleaned.is_empty() {
                file.name.clone()
            } else {
                format!("{}.{}", cleaned, extension)
            });

            let mut confidence: u8 = 62;
            if in_content {
                confidence += 18;
            }
            if in_name {
                confidence += 10;
            }
            if content_date.is_some() {
                confidence += 8;
            }
            if !extension.is_empty() {
                confidence += 6;
            }
            if preview.is_empty() {
                confidence = confidence.saturating_sub(8);
            }
            confidence = confidence.min(96);

            let reason = if !label.is_empty() {
                let source = if in_content {
                    "text content"
                } else if in_name {
                    "file name"
                } else {
                    "keyword"
                };
                let date_source = if content_date.is_some() {
                    "date found in content"
                } else {
                    "date from file timestamp"
                };
                format!(
                    "Matched '{}' in {} · {}",
                    label.to_lowercase(),
                    source,
                    date_source
                )
            } else {
                format!(
                    "Classified by extension · date from {}",
                    if content_date.is_some() {
                        "content"
                    } else {
                        "file timestamp"
                    }
                )
            };

            Suggestion {
                id: file.id.clone(),
                original_name: file.name.clone(),
                original_path: file.path.clone(),
                suggested_name,
                target_folder: destination,
                category,
                confidence,
                reason,
                size_bytes: file.size,
                modified_at: file.modified_at.clone(),
                duplicate_group: file.duplicate_group.clone(),
                duplicate_of: file.duplicate_of.clone(),
                similar_group: file.similar_group.clone(),
                similar_of: file.similar_of.clone(),
                similar_kind: file.similar_kind.clone(),
                content_preview: file.content_preview.clone(),
                exif_date: file.exif_date.clone(),
                exif_camera: file.exif_camera.clone(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_file(name: &str, preview: &str) -> FileMeta {
        let extension = extension_of(name);
        FileMeta {
            id: "f-test".into(),
            name: name.into(),
            path: format!("C:/Downloads/{name}"),
            size: 1024,
            extension: extension.clone(),
            modified_at: "2026-12-15T10:00:00".into(),
            category_hint: category_for_extension(&extension).into(),
            content_preview: if preview.is_empty() {
                None
            } else {
                Some(preview.into())
            },
            thumbnail_base64: None,
            duplicate_group: None,
            duplicate_of: None,
            similar_hash: None,
            similar_kind: None,
            similar_group: None,
            similar_of: None,
            exif_date: None,
            exif_camera: None,
        }
    }

    fn sample_photo(date: &str, camera: &str) -> FileMeta {
        let mut file = sample_file("IMG_4821.JPG", "");
        file.exif_date = Some(date.into());
        file.exif_camera = Some(camera.into());
        file
    }

    fn rule(match_pattern: &str, destination: &str, enabled: bool) -> AnalysisRule {
        AnalysisRule {
            id: "r-test".into(),
            name: "ACME files".into(),
            enabled,
            match_pattern: match_pattern.into(),
            destination: destination.into(),
        }
    }

    #[test]
    fn keyword_in_filename_selects_folder_and_date() {
        let result = analyze(&[sample_file("Invoice_ACME_2026-03-15.pdf", "")], &[]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].target_folder, "Documents/Invoices");
        assert!(result[0].suggested_name.contains("Invoice"));
        assert!(result[0].suggested_name.contains("2026-12-15"));
        assert_eq!(result[0].category, "pdf");
        assert!(result[0].confidence >= 70);
    }

    #[test]
    fn keyword_in_content_outscores_filename_only_and_uses_content_date() {
        let result = analyze(
            &[sample_file(
                "scan_001.pdf",
                "Please find the receipt attached for March 3, 2024",
            )],
            &[],
        );
        assert_eq!(result[0].target_folder, "Documents/Receipts");
        assert!(result[0].reason.contains("text content"));
        assert!(result[0].reason.contains("date found in content"));
        assert!(result[0].suggested_name.contains("2024-03-03"));
        assert!(result[0].confidence > 80);
    }

    #[test]
    fn custom_rule_wins_over_keyword_heuristics() {
        let files = [sample_file("ACME Invoice.pdf", "")];
        let result = analyze(&files, &[rule("*acme*", "Finance/Vendors", true)]);
        assert_eq!(result[0].target_folder, "Finance/Vendors");
        assert_eq!(result[0].reason, "Custom rule: ACME files");
        assert_eq!(result[0].confidence, 98);
    }

    #[test]
    fn disabled_custom_rule_falls_back_to_heuristics() {
        let files = [sample_file("ACME Invoice.pdf", "")];
        let result = analyze(&files, &[rule("*acme*", "Finance/Vendors", false)]);
        assert_eq!(result[0].target_folder, "Documents/Invoices");
    }

    #[test]
    fn wildcard_patterns_match_expected_names() {
        assert!(matches_pattern("report*.pdf", "report-final.pdf"));
        assert!(matches_pattern(
            "Screenshot (*).png",
            "Screenshot (128).png"
        ));
        assert!(matches_pattern("*invoice*.pdf", "draft-invoice-acme.pdf"));
        assert!(!matches_pattern("report*.pdf", "my-report.pdf"));
    }

    #[test]
    fn extracts_iso_and_named_dates() {
        assert_eq!(find_date("dated 2026.03.09"), Some("2026-03-09".into()));
        assert_eq!(find_date("March 3, 2024"), Some("2024-03-03".into()));
        assert_eq!(find_date("no date here"), None);

        // Regression: two-digit days and months must not be truncated to their
        // first digit ("18" used to parse as "01").
        assert_eq!(
            find_date("Receipt Date: 2026-02-18"),
            Some("2026-02-18".into())
        );
        assert_eq!(
            find_date("Report Date: 2026-04-12"),
            Some("2026-04-12".into())
        );
        assert_eq!(find_date("due 2026-12-27"), Some("2026-12-27".into()));
    }

    #[test]
    fn filename_keyword_beats_incidental_content_mention() {
        // A contract's payment clause mentions "invoice" — the filename and
        // the repeated "contract" must still win.
        let contract = sample_file(
            "contract_draft_final_v2.docx",
            "SERVICE AGREEMENT between the parties. Payment: Net 30 days following each invoice. Signed 2026-02-27.",
        );
        let result = analyze(&[contract], &[]);
        assert_eq!(result[0].target_folder, "Documents/Contracts");
        assert!(result[0].suggested_name.contains("Contract"));
        assert!(result[0].suggested_name.contains("2026-02-27"));
        assert!(
            result[0].reason.contains("file name"),
            "{}",
            result[0].reason
        );

        // Lecture notes mention "report" once; the filename says notes.
        let notes = sample_file(
            "lecture_notes_week3.md",
            "## Syllabus\nSubmit the report as PDF. Assignment 3 due 2026-03-20.",
        );
        let result = analyze(&[notes], &[]);
        assert_eq!(result[0].target_folder, "Documents/Notes");

        // Expense exports mention "receipt" in a header column.
        let expenses = sample_file(
            "expenses_2026.csv",
            "date,vendor,category,amount,receipt\n2026-01-08,Acme Cloud,Hosting,120.00,scan_0031.pdf",
        );
        let result = analyze(&[expenses], &[]);
        assert_eq!(result[0].target_folder, "Finance/Expenses");
        assert!(result[0].suggested_name.contains("2026-01-08"));
    }

    #[test]
    fn extension_only_files_are_classified_without_a_keyword() {
        let result = analyze(&[sample_file("archive.zip", "")], &[]);
        assert_eq!(result[0].category, "archive");
        assert_eq!(result[0].target_folder, "Archives");
        assert!(result[0].reason.starts_with("Classified by extension"));
    }

    #[test]
    fn every_file_gets_a_concrete_default_folder() {
        let cases = [
            ("scan_0025.pdf", "Documents"),
            ("diagram.png", "Images"),
            ("photo_copy.jpg", "Images"), // keyword 'photo' → Pictures/Photos (below)
            ("script.py", "Code"),
            ("data.json", "Code"),
            ("bundle.7z", "Archives"),
            ("clip.mp4", "Media"),
            ("track.mp3", "Media"),
            ("setup.exe", "Installers"),
            ("app.msi", "Installers"),
            ("budget.xlsx", "Documents"),
            ("cashflow.ods", "Documents"),
            ("random.bin", "Others"),
            ("no_extension", "Others"),
        ];
        for (name, expected) in cases {
            let result = analyze(&[sample_file(name, "")], &[]);
            if name == "photo_copy.jpg" {
                // Keyword heuristics still take precedence when they match.
                assert_eq!(result[0].target_folder, "Pictures/Photos");
                continue;
            }
            assert_eq!(
                result[0].target_folder, expected,
                "{name} should be sorted into {expected}"
            );
            assert!(!result[0].target_folder.is_empty());
        }
        assert_eq!(default_folder_for("PNG", "image"), "Images");
        assert_eq!(default_folder_for("exe", "other"), "Installers");
        assert_eq!(default_folder_for("xlsx", "other"), "Documents");
    }

    #[test]
    fn messy_duplicate_suffix_spam_is_cleaned_from_suggested_names() {
        let result = analyze(&[sample_file("notes 1 1 1 1 1_1.txt", "")], &[]);
        assert_eq!(result[0].target_folder, "Documents/Notes");
        assert!(
            !result[0].suggested_name.contains("1 1"),
            "spam suffix survived: {}",
            result[0].suggested_name
        );
        assert!(!result[0].suggested_name.contains("_1"));
        assert!(result[0].suggested_name.ends_with(".txt"));

        let result = analyze(&[sample_file("scan_0042 111111.pdf", "")], &[]);
        assert!(
            !result[0].suggested_name.contains("111111"),
            "digit-run spam survived: {}",
            result[0].suggested_name
        );
        assert_eq!(result[0].target_folder, "Documents");
    }

    #[test]
    fn exif_timestamp_converts_to_iso_date() {
        assert_eq!(
            exif_date_to_iso("2026:03:15 10:22:31"),
            Some("2026-03-15".into())
        );
        assert_eq!(exif_date_to_iso("2026:13:15 10:22:31"), None);
        assert_eq!(exif_date_to_iso("not a date"), None);
    }

    #[test]
    fn photo_folder_uses_year_and_year_month() {
        assert_eq!(
            photos_folder(Some("2026:03:15 10:22:31"), "2026-12-15T10:00:00"),
            "Photos/2026/2026-03"
        );
        assert_eq!(
            photos_folder(None, "2026-12-15T10:00:00"),
            "Photos/2026/2026-12"
        );
    }

    #[test]
    fn exif_photo_sorts_without_ai_and_keeps_camera_in_name() {
        let result = analyze(&[sample_photo("2026:03:15 10:22:31", "Canon EOS R6")], &[]);
        assert_eq!(result[0].target_folder, "Photos/2026/2026-03");
        assert!(result[0].suggested_name.starts_with("2026-03-15 IMG 4821"));
        // Extensions are normalised to lowercase by `extension_of`.
        assert!(result[0].suggested_name.contains("Canon EOS R6.jpg"));
        assert!(result[0].reason.contains("EXIF DateTimeOriginal"));
        assert_eq!(result[0].confidence, 94);
    }

    #[test]
    fn camera_only_photo_falls_back_to_timestamp() {
        let result = analyze(&[sample_photo("", "Nikon Z6")], &[]);
        assert_eq!(result[0].target_folder, "Photos/2026/2026-12");
        assert!(result[0].suggested_name.contains("2026-12-15"));
        assert_eq!(result[0].confidence, 88);
    }

    #[test]
    fn custom_rule_overrides_exif_photo_sorting() {
        let files = [sample_photo("2026:03:15 10:22:31", "Canon EOS R6")];
        let result = analyze(&files, &[rule("*IMG*", "Archive/Cameras", true)]);
        assert_eq!(result[0].target_folder, "Archive/Cameras");
    }

    #[test]
    fn exif_metadata_is_ignored_for_unsupported_containers() {
        // "diagram.png" avoids the `photo` keyword so only EXIF support is tested.
        let mut file = sample_file("diagram.png", "");
        file.exif_date = Some("2026:03:15 10:22:31".into());
        file.exif_camera = Some("Canon EOS R6".into());
        let result = analyze(&[file], &[]);
        assert_eq!(result[0].target_folder, "Images");
        assert!(!result[0].reason.contains("EXIF"));
    }

    #[test]
    fn unsafe_custom_rule_destination_is_ignored() {
        let files = [sample_file("ACME Invoice.pdf", "")];
        let result = analyze(&files, &[rule("*acme*", "../Outside", true)]);
        assert_eq!(result[0].target_folder, "Documents/Invoices");
        let result = analyze(&files, &[rule("*acme*", "D:/Sorted", true)]);
        assert_eq!(result[0].target_folder, "Documents/Invoices");
    }

    #[test]
    fn duplicate_metadata_survives_analysis() {
        let mut file = sample_file("scan.png", "");
        file.duplicate_group = Some("sha-123".into());
        file.duplicate_of = Some("C:/Downloads/keep.png".into());
        let result = analyze(&[file], &[]);
        assert_eq!(result[0].duplicate_group.as_deref(), Some("sha-123"));
        assert_eq!(
            result[0].duplicate_of.as_deref(),
            Some("C:/Downloads/keep.png")
        );
    }
}
