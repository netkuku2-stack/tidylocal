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
    let camera = tag_text(Tag::Model)
        .filter(|value| !value.eq_ignore_ascii_case("unknown"));

    if date.is_none() && camera.is_none() {
        return None;
    }

    Some(ExifInfo { date, camera })
}

pub fn category_for_extension(extension: &str) -> &'static str {
    match extension {
        "pdf" => "pdf",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "heic" | "tiff" | "tif" => "image",
        "doc" | "docx" | "txt" | "md" | "rtf" | "odt" | "xls" | "xlsx" | "csv" => {
            "document"
        }
        "zip" | "rar" | "7z" | "tar" | "gz" => "archive",
        "py" | "js" | "jsx" | "ts" | "tsx" | "rs" | "go" | "java" | "c" | "h" | "cpp"
        | "html" | "css" | "json" | "yaml" | "yml" | "toml" | "sh" => "code",
        _ => "other",
    }
}

fn normalize_whitespace(input: &str, limit: usize) -> String {
    let mut output = String::new();
    let mut previous_was_space = false;
    for character in input.chars() {
        if character.is_whitespace() {
            if !previous_was_space && !output.is_empty() {
                output.push(' ');
            }
            previous_was_space = true;
        } else {
            output.push(character);
            previous_was_space = false;
        }
        if output.chars().count() >= limit {
            break;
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
    let mut index = 0;

    while index < characters.len() {
        if characters[index] == '<' {
            let remaining = &characters[index..];
            if remaining.starts_with(&['<', '/', 'w', ':', 'p', '>'])
                || remaining.starts_with(&['<', 'w', ':', 'p', ' ', '/', '>'])
            {
                output.push('\n');
            } else if remaining.starts_with(&['<', 'w', ':', 't', 'b', '/', '>']) {
                output.push(' ');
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
                }
                index += position + 1;
            } else {
                output.push('&');
                index += 1;
            }
        } else {
            output.push(characters[index]);
            index += 1;
        }
        if output.chars().count() >= limit {
            break;
        }
    }

    normalize_whitespace(&output, limit)
}

fn extract_docx(path: &Path, limit: usize) -> Option<String> {
    if !within_parse_limit(path) {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let entry = archive.by_name("word/document.xml").ok()?;
    let mut bytes = Vec::new();
    entry
        .take(DOCX_XML_LIMIT)
        .read_to_end(&mut bytes)
        .ok()?;
    let xml = String::from_utf8_lossy(&bytes);
    Some(strip_xml(&xml, limit))
}

pub fn extract_text(path: &Path, extension: &str) -> Option<String> {
    let limit = PREVIEW_LIMIT;
    match extension {
        "txt" | "md" | "csv" | "json" | "log" | "py" | "js" | "jsx" | "ts" | "tsx"
        | "rs" | "go" | "java" | "c" | "h" | "cpp" | "html" | "css" | "yaml" | "yml"
        | "toml" | "xml" | "ini" | "sh" => read_plain_text(path, limit),
        "pdf" => extract_pdf(path, limit),
        "docx" | "odt" => extract_docx(path, limit),
        _ => None,
    }
}

/// Resized JPEG thumbnail encoded as base64 for Ollama vision models.
pub fn make_thumbnail(path: &Path) -> Option<String> {
    if !within_parse_limit(path) {
        return None;
    }
    let decoded = image::open(path).ok()?;
    let thumbnail = decoded.thumbnail(THUMBNAIL_SIZE, THUMBNAIL_SIZE);
    let mut buffer = Vec::new();
    thumbnail
        .write_to(&mut Cursor::new(&mut buffer), ImageOutputFormat::Jpeg(72))
        .ok()?;
    Some(base64::engine::general_purpose::STANDARD.encode(buffer))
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
        assert!(make_thumbnail(&path).is_none());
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
