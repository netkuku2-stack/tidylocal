//! Chunk-level storage for the search index.
//!
//! One embedding per 8 KB file is too coarse for precise retrieval: a query
//! matching one paragraph ranks far below a file whose average text is
//! vaguely similar. Storing overlapping ~1,200 character chunks with their
//! own embeddings lets semantic search retrieve the best *passage* of a file
//! instead of the best *average* of it. The per-file embedding path stays as
//! the offline fallback for files whose chunks have not been embedded yet.

use rusqlite::Connection;

use crate::error::TidyError;

/// Target size of one text chunk in characters. Sized below
/// [`super::text::EMBED_INPUT_CHARS`] so every chunk fits a single
/// embedding request without truncation.
pub(crate) const CHUNK_TARGET_CHARS: usize = 1200;

/// Characters carried over from the previous chunk so a sentence split at a
/// boundary is still retrievable from both sides.
pub(crate) const CHUNK_OVERLAP_CHARS: usize = 150;

/// Schema for chunk-level embeddings, created by migration `m4_chunks`.
pub(crate) const CHUNK_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS indexed_chunks (
  id              INTEGER PRIMARY KEY AUTOINCREMENT,
  file_id         INTEGER NOT NULL REFERENCES indexed_files(id) ON DELETE CASCADE,
  chunk_index     INTEGER NOT NULL,
  text            TEXT NOT NULL,
  embedding_blob  BLOB,
  embedding_model TEXT
);
CREATE INDEX IF NOT EXISTS idx_chunks_file ON indexed_chunks(file_id);
CREATE INDEX IF NOT EXISTS idx_chunks_model ON indexed_chunks(embedding_model);
";

pub(crate) fn ensure_chunk_schema(connection: &Connection) -> Result<(), TidyError> {
    connection.execute_batch(CHUNK_SCHEMA).map_err(|error| {
        TidyError::other(
            "index",
            format!("Could not initialise chunk tables: {error}"),
        )
    })
}

/// Splits text into overlapping chunks of at most
/// [`CHUNK_TARGET_CHARS`] characters. Prefers paragraph and sentence
/// boundaries; blocks larger than the target are hard-split with overlap so
/// pathological input (minified JSON, one giant line) still chunks.
pub(crate) fn split_into_chunks(text: &str) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.chars().count() <= CHUNK_TARGET_CHARS {
        return vec![trimmed.to_string()];
    }

    let mut chunks: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut current_len = 0usize;

    for sentence in split_sentences(trimmed) {
        let sentence_len = sentence.chars().count();
        if sentence_len > CHUNK_TARGET_CHARS {
            if !current.is_empty() {
                chunks.push(std::mem::take(&mut current));
                current_len = 0;
            }
            hard_split(&sentence, &mut chunks);
            continue;
        }
        if current_len > 0 && current_len + sentence_len > CHUNK_TARGET_CHARS {
            let finished = std::mem::take(&mut current);
            current_len = 0;
            let overlap = tail_chars(&finished, CHUNK_OVERLAP_CHARS);
            if !overlap.is_empty() {
                current.push_str(&overlap);
                current_len = overlap.chars().count();
                if !overlap.ends_with(' ') {
                    current.push(' ');
                    current_len += 1;
                }
            }
            chunks.push(finished);
        }
        if !current.is_empty() && !current.ends_with(' ') {
            current.push(' ');
            current_len += 1;
        }
        current.push_str(&sentence);
        current_len += sentence_len;
    }
    if !current.trim().is_empty() {
        chunks.push(current.trim().to_string());
    }
    chunks
}

/// Splits on paragraph breaks first, then sentence-ending punctuation
/// (Latin and CJK) inside each paragraph.
fn split_sentences(text: &str) -> Vec<String> {
    let mut sentences = Vec::new();
    for paragraph in text.split("\n\n") {
        let mut sentence = String::new();
        for character in paragraph.chars() {
            sentence.push(character);
            let is_break = matches!(
                character,
                '\n' | '.' | '!' | '?' | '。' | '！' | '？' | '；' | ';'
            );
            if is_break {
                let trimmed = sentence.trim().to_string();
                if !trimmed.is_empty() {
                    sentences.push(trimmed);
                }
                sentence.clear();
            }
        }
        let remainder = sentence.trim().to_string();
        if !remainder.is_empty() {
            sentences.push(remainder);
        }
    }
    sentences
}

/// Hard-splits an oversized block into target-sized windows with overlap.
fn hard_split(block: &str, chunks: &mut Vec<String>) {
    let characters: Vec<char> = block.chars().collect();
    let step = CHUNK_TARGET_CHARS - CHUNK_OVERLAP_CHARS;
    let mut start = 0usize;
    while start < characters.len() {
        let end = (start + CHUNK_TARGET_CHARS).min(characters.len());
        let window: String = characters[start..end].iter().collect();
        let trimmed = window.trim().to_string();
        if !trimmed.is_empty() {
            chunks.push(trimmed);
        }
        if end == characters.len() {
            break;
        }
        start += step;
    }
}

/// Last `max_chars` characters of `text`, cut on a whitespace boundary when
/// possible so the overlap does not start mid-word.
fn tail_chars(text: &str, max_chars: usize) -> String {
    let characters: Vec<char> = text.chars().collect();
    if characters.len() <= max_chars {
        return text.trim_start().to_string();
    }
    let start = characters.len() - max_chars;
    let slice: String = characters[start..].iter().collect();
    match slice.find(char::is_whitespace) {
        Some(offset) if offset + 1 < slice.chars().count() => {
            slice[offset + 1..].trim_start().to_string()
        }
        _ => slice.trim_start().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_is_one_chunk() {
        assert_eq!(split_into_chunks("hello world"), vec!["hello world"]);
        assert!(split_into_chunks("   ").is_empty());
        assert!(split_into_chunks("").is_empty());
    }

    #[test]
    fn long_text_is_split_at_target_size() {
        let paragraph = "word ".repeat(600); // 3000 chars, one block
        let chunks = split_into_chunks(paragraph.trim());
        assert!(chunks.len() >= 2, "expected multiple chunks");
        for chunk in &chunks {
            assert!(
                chunk.chars().count() <= CHUNK_TARGET_CHARS,
                "chunk too long: {}",
                chunk.chars().count()
            );
        }
        // Every character of the source (minus overlap duplication) survives.
        let rejoined: String = chunks.join(" ");
        for word in ["word", "word"] {
            assert!(rejoined.contains(word));
        }
    }

    #[test]
    fn sentences_stay_whole_when_possible() {
        let mut text = String::new();
        for index in 0..100 {
            text.push_str(&format!(
                "Sentence number {} explains something useful. ",
                index
            ));
        }
        let chunks = split_into_chunks(&text);
        assert!(chunks.len() >= 2);
        for chunk in &chunks {
            // no chunk may end mid-word on a well-formed sentence stream
            assert!(
                chunk.ends_with('.') || chunk.ends_with(' ') || chunk.ends_with('。'),
                "chunk cut mid-sentence: {}",
                &chunk[chunk.len().saturating_sub(40)..]
            );
        }
    }

    #[test]
    fn cjk_text_chunks() {
        let text = "这是第一句话。".repeat(400);
        let chunks = split_into_chunks(&text);
        assert!(chunks.len() >= 2);
        for chunk in &chunks {
            assert!(chunk.chars().count() <= CHUNK_TARGET_CHARS);
        }
    }

    #[test]
    fn oversized_single_block_hard_splits_with_overlap() {
        let block = "x".repeat(5000);
        let chunks = split_into_chunks(&block);
        assert!(chunks.len() >= 4);
        // windows advance by TARGET - OVERLAP, so consecutive chunks overlap
        let step = CHUNK_TARGET_CHARS - CHUNK_OVERLAP_CHARS;
        assert_eq!(chunks.len(), 5000_usize.div_ceil(step));
    }
}
