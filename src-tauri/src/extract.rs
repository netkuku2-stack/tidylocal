//! Content extraction engine. Produces short, AI-friendly previews from real
//! file contents plus small base64 thumbnails for vision models.

use std::{
    fs,
    io::{BufReader, Cursor, Read},
    path::Path,
};

use base64::Engine;
use exif::{Reader, Tag, Value};
use image::ImageOutputFormat;

const PREVIEW_LIMIT: usize = 1500;
const THUMBNAIL_SIZE: u32 = 320;
/// Plain-text previews only read the first 8 KB of a file.
const PLAIN_TEXT_READ_LIMIT: u64 = 8 * 1024;
/// Maximum decompressed size of `word/document.xml` inside a DOCX/ODT file.
const DOCX_XML_LIMIT: u64 = 2 * 1024 * 1024;
/// PDFs and images larger than this are skipped instead of decoded.
const MAX_PARSE_FILE_BYTES: u64 = 50 * 1024 * 1024;

/// Maximum decompressed size of a single XLSX/ODS XML entry.
const SPREADSHEET_XML_LIMIT: u64 = 2 * 1024 * 1024;

/// Metadata that lets Tier 1 sort photos with zero AI and zero network calls.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExifInfo {
    /// Raw EXIF timestamp, e.g. `2026:03:15 10:22:31`.
    pub date: Option<String>,
    /// Camera maker/model string, e.g. `Canon EOS R6`.
    pub camera: Option<String>,
}

/// Only these containers are sent to the EXIF parser. `kamadak-exif` handles
/// JPEG, TIFF and WebP containers directly, so no extra decoder is required.
pub fn exif_supported(extension: &str) -> bool {
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "jpg" | "jpeg" | "tiff" | "tif" | "webp"
    )
}

/// Extract the raw text from an ASCII EXIF value.
///
/// `Field::display_value()` wraps ASCII in literal quotes and renders the NUL
/// terminator as `\x00`, so camera names would otherwise become `_Canon EOS R6_`
/// after filename sanitising. Reading `Value::Ascii` directly keeps the exact
/// string (`Canon EOS R6`).
fn ascii_text(value: &Value) -> Option<String> {
    let Value::Ascii(parts) = value else {
        return None;
    };
    let mut text = String::new();
    for part in parts {
        let chunk = String::from_utf8_lossy(part);
        let chunk = chunk.trim_matches('\0').trim();
        if chunk.is_empty() {
            continue;
        }
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(chunk);
    }
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Reads DateTimeOriginal and camera Model from a supported image. Partial
/// EXIF blocks are accepted because many photos contain a few malformed tags.
///
/// `DateTimeOriginal` lives in the Exif sub-IFD, while `Model` lives in IFD0,
/// so fields are searched across every IFD instead of `In::PRIMARY` only.
pub fn read_exif(path: &Path, extension: &str) -> Option<ExifInfo> {
    if !exif_supported(extension) {
        return None;
    }

    let file = fs::File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let metadata = Reader::new()
        .continue_on_error(true)
        .read_from_container(&mut reader)
        .or_else(|error| error.distill_partial_result(|_| {}))
        .ok()?;

    let tag_text = |tag: Tag| -> Option<String> {
        metadata
            .fields()
            .find(|field| field.tag == tag)
            .and_then(|field| ascii_text(&field.value))
    };

    // Most cameras write DateTimeOriginal; fall back to IFD0 DateTime when the
    // Exif sub-IFD is absent (common on edited/scanned images).
    let date = tag_text(Tag::DateTimeOriginal).or_else(|| tag_text(Tag::DateTime));
    let camera = tag_text(Tag::Model).filter(|value| !value.eq_ignore_ascii_case("unknown"));

    if date.is_none() && camera.is_none() {
        return None;
    }

    Some(ExifInfo { date, camera })
}

pub fn category_for_extension(extension: &str) -> &'static str {
    match extension {
        "pdf" => "pdf",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "heic" | "tiff" | "tif" => "image",
        "doc" | "docx" | "txt" | "md" | "rtf" | "odt" | "xls" | "xlsx" | "csv" => "document",
        "zip" | "rar" | "7z" | "tar" | "gz" => "archive",
        "py" | "js" | "jsx" | "ts" | "tsx" | "rs" | "go" | "java" | "c" | "h" | "cpp" | "html"
        | "css" | "json" | "yaml" | "yml" | "toml" | "sh" => "code",
        _ => "other",
    }
}

/// Category used by the search index. Spreadsheets get their own bucket so
/// the Search workspace can filter them separately from prose documents.
pub fn index_category_for_extension(extension: &str) -> &'static str {
    match extension {
        "xls" | "xlsx" | "ods" | "csv" => "sheet",
        _ => category_for_extension(extension),
    }
}

fn normalize_whitespace(input: &str, limit: usize) -> String {
    let mut output = String::new();
    let mut count = 0usize;
    let mut previous_was_space = false;
    for character in input.chars() {
        if count >= limit {
            break;
        }
        if character.is_whitespace() {
            if !previous_was_space && !output.is_empty() {
                output.push(' ');
                count += 1;
            }
            previous_was_space = true;
        } else {
            output.push(character);
            count += 1;
            previous_was_space = false;
        }
    }
    output.trim().to_string()
}

fn within_parse_limit(path: &Path) -> bool {
    fs::metadata(path)
        .map(|metadata| metadata.len() <= MAX_PARSE_FILE_BYTES)
        .unwrap_or(false)
}

fn read_plain_text(path: &Path, limit: usize) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(PLAIN_TEXT_READ_LIMIT)
        .read_to_end(&mut bytes)
        .ok()?;
    let text = String::from_utf8_lossy(&bytes);
    Some(normalize_whitespace(&text, limit))
}

/// PDF text preview via lopdf's built-in extractor. Complex encoded/CMaps PDFs
/// may yield partial text — the filename still feeds the rule engine.
fn extract_pdf(path: &Path, limit: usize) -> Option<String> {
    use lopdf::Document;

    if !within_parse_limit(path) {
        return None;
    }
    let document = Document::load(path).ok()?;
    let pages: Vec<u32> = document.get_pages().keys().copied().collect();
    let text = document.extract_text(&pages).ok()?;
    Some(normalize_whitespace(&text, limit))
}

fn strip_xml(xml: &str, limit: usize) -> String {
    let characters: Vec<char> = xml.chars().collect();
    let mut output = String::new();
    let mut count = 0usize;
    let mut index = 0;

    while index < characters.len() {
        if characters[index] == '<' {
            let remaining = &characters[index..];
            if remaining.starts_with(&['<', '/', 'w', ':', 'p', '>'])
                || remaining.starts_with(&['<', 'w', ':', 'p', ' ', '/', '>'])
            {
                output.push('\n');
                count += 1;
            } else if remaining.starts_with(&['<', 'w', ':', 't', 'b', '/', '>']) {
                output.push(' ');
                count += 1;
            }
            while index < characters.len() && characters[index] != '>' {
                index += 1;
            }
            index += 1;
        } else if characters[index] == '&' {
            let end = (index + 12).min(characters.len());
            let fragment: String = characters[index..end].iter().collect();
            if let Some(position) = fragment.find(';') {
                let entity = &fragment[..=position];
                let decoded = match entity {
                    "&amp;" => Some('&'),
                    "&lt;" => Some('<'),
                    "&gt;" => Some('>'),
                    "&quot;" => Some('"'),
                    "&apos;" | "&#39;" => Some('\''),
                    "&nbsp;" => Some(' '),
                    _ => None,
                };
                if let Some(character) = decoded {
                    output.push(character);
                    count += 1;
                }
                index += position + 1;
            } else {
                output.push('&');
                count += 1;
                index += 1;
            }
        } else {
            output.push(characters[index]);
            count += 1;
            index += 1;
        }
        if count >= limit {
            break;
        }
    }

    normalize_whitespace(&output, limit)
}

/// Strips XML tags and decodes the common entities, inserting a space where
/// each tag used to be so adjacent spreadsheet cells never run together.
fn xml_to_text(xml: &str, limit: usize) -> String {
    static TAG_PATTERN: std::sync::OnceLock<Option<regex::Regex>> = std::sync::OnceLock::new();
    let pattern = TAG_PATTERN.get_or_init(|| regex::Regex::new(r"<[^>]*>").ok());
    let stripped = pattern
        .as_ref()
        .map(|pattern| pattern.replace_all(xml, " ").into_owned())
        .unwrap_or_else(|| xml.to_string());
    let decoded = stripped
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&");
    normalize_whitespace(&decoded, limit)
}

fn extract_zip_text_entry(path: &Path, entry_name: &str, limit: usize) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let entry = archive.by_name(entry_name).ok()?;
    let mut bytes = Vec::new();
    entry
        .take(SPREADSHEET_XML_LIMIT)
        .read_to_end(&mut bytes)
        .ok()?;
    let xml = String::from_utf8_lossy(&bytes);
    let text = xml_to_text(&xml, limit);
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn combine_text_pieces(pieces: Vec<String>, limit: usize) -> Option<String> {
    if pieces.is_empty() {
        return None;
    }
    let joined = normalize_whitespace(&pieces.join(" "), limit);
    if joined.is_empty() {
        None
    } else {
        Some(joined)
    }
}

/// Lightweight XLSX text extraction with the bundled `zip` crate: shared
/// strings plus the first worksheet (inline strings and numeric values).
fn extract_xlsx(path: &Path, limit: usize) -> Option<String> {
    if !within_parse_limit(path) {
        return None;
    }
    let mut pieces = Vec::new();
    if let Some(shared) = extract_zip_text_entry(path, "xl/sharedStrings.xml", limit) {
        pieces.push(shared);
    }
    if let Some(sheet) = extract_zip_text_entry(path, "xl/worksheets/sheet1.xml", limit) {
        pieces.push(sheet);
    }
    combine_text_pieces(pieces, limit)
}

/// ODS text lives in `content.xml`; the same zip-based XML strip handles it.
fn extract_ods(path: &Path, limit: usize) -> Option<String> {
    if !within_parse_limit(path) {
        return None;
    }
    extract_zip_text_entry(path, "content.xml", limit)
}

fn extract_docx(path: &Path, limit: usize) -> Option<String> {
    if !within_parse_limit(path) {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let entry = archive.by_name("word/document.xml").ok()?;
    let mut bytes = Vec::new();
    entry.take(DOCX_XML_LIMIT).read_to_end(&mut bytes).ok()?;
    let xml = String::from_utf8_lossy(&bytes);
    Some(strip_xml(&xml, limit))
}

pub fn extract_text(path: &Path, extension: &str) -> Option<String> {
    extract_text_with_limit(path, extension, PREVIEW_LIMIT)
}

/// Same extraction pipeline with a configurable output budget. The search
/// indexer uses this to store up to 8 KB of text per file while scan previews
/// stay short.
pub fn extract_text_with_limit(path: &Path, extension: &str, limit: usize) -> Option<String> {
    match extension {
        "txt" | "md" | "csv" | "json" | "log" | "py" | "js" | "jsx" | "ts" | "tsx" | "rs"
        | "go" | "java" | "c" | "h" | "cpp" | "html" | "css" | "yaml" | "yml" | "toml" | "xml"
        | "ini" | "sh" => read_plain_text(path, limit),
        "pdf" => extract_pdf(path, limit),
        "docx" | "odt" => extract_docx(path, limit),
        "xlsx" => extract_xlsx(path, limit),
        "ods" => extract_ods(path, limit),
        _ => None,
    }
}

/// Resized JPEG thumbnail encoded as base64 for Ollama vision models.
/// Thumbnail plus the 64-bit difference hash of the same decoded image, so
/// the near-duplicate detector reuses the decode that the thumbnail already
/// paid for instead of re-reading the file.
pub fn make_thumbnail_with_hash(path: &Path) -> Option<(String, u64)> {
    if !within_parse_limit(path) {
        return None;
    }
    let decoded = image::open(path).ok()?;
    let thumbnail = decoded.thumbnail(THUMBNAIL_SIZE, THUMBNAIL_SIZE);
    let rgb = thumbnail.to_rgb8();
    let hash = crate::similar::dhash64_from_rgb8(rgb.as_raw(), rgb.width(), rgb.height());
    let mut buffer = Vec::new();
    thumbnail
        .write_to(&mut Cursor::new(&mut buffer), ImageOutputFormat::Jpeg(72))
        .ok()?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(buffer);
    Some((encoded, hash))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exif_parser_accepts_only_photo_containers() {
        for extension in ["jpg", "JPEG", "tiff", "tif", "webp"] {
            assert!(exif_supported(extension), "{extension} should be supported");
        }
        for extension in ["png", "gif", "pdf", "docx", ""] {
            assert!(!exif_supported(extension), "{extension} should be skipped");
        }
    }

    #[test]
    fn plain_text_reads_are_capped_at_eight_kilobytes() {
        let unique = format!(
            "tidylocal-extract-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        );
        let path = std::env::temp_dir().join(unique);
        let mut contents = vec![b' '; PLAIN_TEXT_READ_LIMIT as usize];
        contents.extend_from_slice(b"MARKER_AFTER_CAP");
        fs::write(&path, &contents).unwrap();
        let preview = read_plain_text(&path, PREVIEW_LIMIT).unwrap();
        assert!(!preview.contains("MARKER_AFTER_CAP"));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn oversized_pdf_and_image_files_are_skipped() {
        let unique = format!(
            "tidylocal-extract-big-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        );
        let path = std::env::temp_dir().join(unique);
        let file = fs::File::create(&path).unwrap();
        file.set_len(MAX_PARSE_FILE_BYTES + 1).unwrap();
        assert!(!within_parse_limit(&path));
        assert!(extract_pdf(&path, PREVIEW_LIMIT).is_none());
        assert!(make_thumbnail_with_hash(&path).is_none());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn xlsx_extraction_reads_shared_strings_and_sheet_values() {
        use std::io::Write;

        let unique = format!(
            "tidylocal-extract-xlsx-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        );
        let path = std::env::temp_dir().join(unique);
        let shared = r#"<?xml version="1.0"?><sst><si><t>Invoice</t></si><si><t>ACME &amp; Co</t></si><si><t>Total</t></si></sst>"#;
        let sheet =
            r#"<worksheet><sheetData><row><c><v>1250</v></c></row></sheetData></worksheet>"#;
        {
            let file = fs::File::create(&path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            writer
                .start_file(
                    "xl/sharedStrings.xml",
                    zip::write::FileOptions::<()>::default(),
                )
                .unwrap();
            writer.write_all(shared.as_bytes()).unwrap();
            writer
                .start_file(
                    "xl/worksheets/sheet1.xml",
                    zip::write::FileOptions::<()>::default(),
                )
                .unwrap();
            writer.write_all(sheet.as_bytes()).unwrap();
            writer.finish().unwrap();
        }

        let text = extract_text(&path, "xlsx").unwrap();
        assert!(text.contains("Invoice"), "missing cell text: {text}");
        assert!(text.contains("ACME & Co"), "entities not decoded: {text}");
        assert!(text.contains("Total"), "missing cell text: {text}");
        assert!(text.contains("1250"), "missing numeric cell: {text}");
        assert!(
            text.contains("Invoice ACME & Co Total"),
            "cells must stay separated: {text}"
        );
        assert!(extract_text(&path, "xlsx").is_some());
        assert_eq!(index_category_for_extension("xlsx"), "sheet");
        assert_eq!(index_category_for_extension("ods"), "sheet");
        assert_eq!(index_category_for_extension("pdf"), "pdf");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn ods_extraction_reads_content_xml() {
        use std::io::Write;

        let unique = format!(
            "tidylocal-extract-ods-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        );
        let path = std::env::temp_dir().join(unique);
        let content = r#"<office:document-content><office:body><office:spreadsheet><table:table><table:row><table:cell><text:p>Quarterly Budget</text:p></table:cell><table:cell><text:p>4200</text:p></table:cell></table:row></table:table></office:spreadsheet></office:body></office:document-content>"#;
        {
            let file = fs::File::create(&path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            writer
                .start_file("content.xml", zip::write::FileOptions::<()>::default())
                .unwrap();
            writer.write_all(content.as_bytes()).unwrap();
            writer.finish().unwrap();
        }

        let text = extract_text(&path, "ods").unwrap();
        assert!(
            text.contains("Quarterly Budget"),
            "missing ODS text: {text}"
        );
        assert!(text.contains("4200"), "missing ODS number: {text}");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn ascii_exif_values_drop_quotes_and_nul_terminators() {
        // display_value() would yield "\"Canon EOS R6\\x00\""; ascii_text keeps
        // the clean camera name so filenames never contain underscores.
        let camera = Value::Ascii(vec![b"Canon EOS R6\0".to_vec()]);
        assert_eq!(ascii_text(&camera).as_deref(), Some("Canon EOS R6"));

        let date = Value::Ascii(vec![b"2026:03:15 14:20:00\0".to_vec()]);
        assert_eq!(ascii_text(&date).as_deref(), Some("2026:03:15 14:20:00"));

        let blank = Value::Ascii(vec![b"\0".to_vec()]);
        assert_eq!(ascii_text(&blank), None);

        assert_eq!(ascii_text(&Value::Short(vec![7])), None);
    }
}
