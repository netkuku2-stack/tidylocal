use std::fs::File;
use std::io::Read;
use std::path::Path;

use sha2::{Digest, Sha256};

/// Extracted text stored per file is capped at 8 KB to keep the database small.
pub(crate) const INDEX_TEXT_LIMIT: usize = 8 * 1024;

/// Characters of name + text sent to the embedding model per file.
pub(crate) const EMBED_INPUT_CHARS: usize = 1800;

pub(crate) fn embedding_input(name: &str, text: &str) -> String {
    let mut input = String::with_capacity(name.len() + text.len().min(EMBED_INPUT_CHARS * 4));
    input.push_str(name);
    if !text.trim().is_empty() {
        input.push('\n');
        input.extend(text.chars().take(EMBED_INPUT_CHARS));
    }
    input
}

pub(crate) fn preview_text(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let mut preview: String = trimmed.chars().take(max_chars).collect();
    preview.push('…');
    preview
}

/// Streaming SHA-256 of a file's exact bytes.
pub(crate) fn file_sha256(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut buffer = [0u8; 64 * 1024];
    let mut hasher = Sha256::new();
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Some(hex::encode(hasher.finalize()))
}
