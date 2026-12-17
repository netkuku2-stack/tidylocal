//! Near-duplicate detection: perceptual hashing for images and SimHash for
//! text.
//!
//! SHA-256 only finds byte-identical files. These fingerprints find files
//! that are *almost* the same — a re-encoded JPEG, a cropped screenshot, a
//! document with a changed footer. Images use 64-bit difference hashes
//! (dHash) computed from the already-decoded thumbnail pixels; text uses
//! SimHash over word unigrams + bigrams of the extracted preview. Files are
//! clustered with union-find and surfaced as `similarOf` pointers in the
//! scan preview; nothing is ever auto-trashed — disposal still requires the
//! user to explicitly select rows.

use crate::models::FileMeta;

/// Hamming bits tolerated for two image dHashes to count as similar.
/// 64-bit dHash at ≤10 bits is the conventional "visually near-identical"
/// band for re-encodes, crops and light edits.
pub const IMAGE_SIMILAR_THRESHOLD: u32 = 10;

/// Hamming bits tolerated for two text SimHashes. Text similarity is
/// hash-strict: ≤6 of 64 bits on unigram+bigram features already implies
/// heavy overlap.
pub const TEXT_SIMILAR_THRESHOLD: u32 = 12;

/// 64-bit difference hash over an RGB8 pixel buffer: 8×8 horizontal
/// gradient comparisons on a nearest-neighbour 9×8 grayscale sample.
/// Resolution-independent and stable across re-encodes.
pub fn dhash64_from_rgb8(rgb: &[u8], width: u32, height: u32) -> u64 {
    if width == 0 || height == 0 || rgb.len() < (width as usize * height as usize * 3) {
        return 0;
    }
    let gray = |grid_x: u32, grid_y: u32| -> f32 {
        let sample_x =
            ((((grid_x as f32 + 0.5) / 9.0) * width as f32) as u32).min(width.saturating_sub(1));
        let sample_y =
            ((((grid_y as f32 + 0.5) / 8.0) * height as f32) as u32).min(height.saturating_sub(1));
        let index = ((sample_y * width + sample_x) * 3) as usize;
        if index + 2 < rgb.len() {
            0.299 * rgb[index] as f32
                + 0.587 * rgb[index + 1] as f32
                + 0.114 * rgb[index + 2] as f32
        } else {
            0.0
        }
    };
    let mut hash = 0u64;
    for grid_y in 0..8 {
        for grid_x in 0..8 {
            hash <<= 1;
            if gray(grid_x, grid_y) > gray(grid_x + 1, grid_y) {
                hash |= 1;
            }
        }
    }
    hash
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Pushes one 64-bit feature hash into the SimHash accumulator.
fn accumulate_feature(buckets: &mut [i32; 64], feature: u64) {
    for (bit, bucket) in buckets.iter_mut().enumerate() {
        if feature & (1u64 << bit) != 0 {
            *bucket += 1;
        } else {
            *bucket -= 1;
        }
    }
}

/// 64-bit SimHash over lowercase word unigrams and bigrams. Identical
/// documents hash identically; documents sharing most vocabulary collide
/// within a few bits. Returns 0 only when there are no features at all.
pub fn simhash64(text: &str) -> u64 {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|word| {
            word.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .filter(|word| word.chars().count() >= 2)
        .collect();
    if words.is_empty() {
        return 0;
    }

    let mut buckets = [0i32; 64];
    for word in &words {
        accumulate_feature(&mut buckets, fnv1a64(word.as_bytes()));
    }
    for pair in words.windows(2) {
        let joined = format!("{} {}", pair[0], pair[1]);
        accumulate_feature(&mut buckets, fnv1a64(joined.as_bytes()));
    }

    let mut hash = 0u64;
    for (bit, bucket) in buckets.iter().enumerate() {
        if *bucket > 0 {
            hash |= 1u64 << bit;
        }
    }
    hash
}

pub fn hamming_distance(left: u64, right: u64) -> u32 {
    (left ^ right).count_ones()
}

fn threshold_for(kind: &str) -> u32 {
    if kind == "image" {
        IMAGE_SIMILAR_THRESHOLD
    } else {
        TEXT_SIMILAR_THRESHOLD
    }
}

/// Clusters scanned files by their similarity fingerprints. Groups of two or
/// more same-kind files within the kind's threshold become a cluster: the
/// representative (shortest path) gets `similarGroup` only, every other
/// member also gets `similarOf` pointing at it. Files already flagged as
/// exact duplicates keep those markers untouched — the two signals are
/// independent.
pub fn mark_similar(files: &mut [FileMeta]) {
    struct Entry {
        index: usize,
        hash: u64,
        kind: &'static str,
    }
    let entries: Vec<Entry> = files
        .iter()
        .enumerate()
        .filter_map(|(index, file)| {
            let hash = file
                .similar_hash
                .as_deref()
                .and_then(|hex| u64::from_str_radix(hex, 16).ok())?;
            let kind = match file.similar_kind.as_deref() {
                Some("image") => "image",
                Some("text") => "text",
                _ => return None,
            };
            if hash == 0 {
                return None;
            }
            Some(Entry { index, hash, kind })
        })
        .collect();

    let mut parent: Vec<usize> = (0..entries.len()).collect();
    fn find(parent: &mut [usize], mut node: usize) -> usize {
        while parent[node] != node {
            parent[node] = parent[parent[node]];
            node = parent[node];
        }
        node
    }
    for left in 0..entries.len() {
        for right in (left + 1)..entries.len() {
            if entries[left].kind != entries[right].kind {
                continue;
            }
            let threshold = threshold_for(entries[left].kind);
            if hamming_distance(entries[left].hash, entries[right].hash) <= threshold {
                let a = find(&mut parent, left);
                let b = find(&mut parent, right);
                if a != b {
                    parent[a] = b;
                }
            }
        }
    }

    // Group roots → member indices, keeping only clusters of 2+.
    let mut clusters: std::collections::HashMap<usize, Vec<usize>> =
        std::collections::HashMap::new();
    for position in 0..entries.len() {
        clusters
            .entry(find(&mut parent, position))
            .or_default()
            .push(position);
    }

    let mut group_index = 0usize;
    for mut members in clusters.into_values() {
        if members.len() < 2 {
            continue;
        }
        group_index += 1;
        let group_id = format!("sim-{group_index}");
        members.sort_by_key(|position| files[entries[*position].index].path.len());
        let representative = files[entries[members[0]].index].path.clone();
        for position in members {
            let file = &mut files[entries[position].index];
            file.similar_group = Some(group_id.clone());
            if file.path != representative {
                file.similar_of = Some(representative.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_rgb(size: u32, value: u8) -> (Vec<u8>, u32, u32) {
        (vec![value; (size * size * 3) as usize], size, size)
    }

    #[test]
    fn identical_images_hash_identically() {
        let (rgb, width, height) = solid_rgb(64, 128);
        assert_eq!(
            dhash64_from_rgb8(&rgb, width, height),
            dhash64_from_rgb8(&rgb, width, height)
        );
    }

    #[test]
    fn flat_images_have_zero_hash_and_zero_distance() {
        let (rgb, width, height) = solid_rgb(64, 200);
        assert_eq!(dhash64_from_rgb8(&rgb, width, height), 0);
        assert_eq!(
            hamming_distance(
                dhash64_from_rgb8(&rgb, width, height),
                dhash64_from_rgb8(&solid_rgb(64, 201).0, 64, 64)
            ),
            0
        );
    }

    #[test]
    fn gradient_and_inverse_gradient_differ_everywhere() {
        // horizontal ramp and its inverse: every comparison flips
        let size = 72u32;
        let mut ramp = Vec::with_capacity((size * size * 3) as usize);
        let mut inverse = Vec::with_capacity((size * size * 3) as usize);
        for _y in 0..size {
            for x in 0..size {
                let value = ((x * 255) / size) as u8;
                ramp.extend_from_slice(&[value, value, value]);
                inverse.extend_from_slice(&[255 - value, 255 - value, 255 - value]);
            }
        }
        let a = dhash64_from_rgb8(&ramp, size, size);
        let b = dhash64_from_rgb8(&inverse, size, size);
        assert_eq!(hamming_distance(a, b), 64);
    }

    #[test]
    fn malformed_buffer_hashes_to_zero() {
        assert_eq!(dhash64_from_rgb8(&[], 8, 8), 0);
        assert_eq!(dhash64_from_rgb8(&[1, 2, 3], 8, 8), 0);
    }

    #[test]
    fn identical_text_hashes_identically() {
        let text = "quarterly report about server hosting invoices";
        assert_eq!(simhash64(text), simhash64(text));
    }

    #[test]
    fn lightly_edited_text_stays_close() {
        let base = "the quarterly project report covers server hosting costs and invoice deadlines for the whole team";
        let edited = "the quarterly project report covers server hosting costs and invoice deadlines for the entire team and contractors";
        let distance = hamming_distance(simhash64(base), simhash64(edited));
        assert!(distance <= TEXT_SIMILAR_THRESHOLD, "distance {distance}");
    }

    #[test]
    fn unrelated_text_hashes_far_apart() {
        let a = "garden flowers bloom in spring sunshine and bees visit every petal";
        let b = "quantum encryption protocols require elliptic curve key exchange";
        assert!(hamming_distance(simhash64(a), simhash64(b)) > 20);
    }

    #[test]
    fn empty_text_hashes_to_zero() {
        assert_eq!(simhash64(""), 0);
        assert_eq!(simhash64("   "), 0);
        assert_eq!(
            simhash64("a b c"),
            0,
            "words below two chars carry no features"
        );
    }

    #[test]
    fn mark_similar_clusters_and_names_representatives() {
        let hash = simhash64("quarterly server hosting invoice report");
        let hex = format!("{hash:016x}");
        let mut files = vec![
            file_meta("/root/a/report-long-filename.txt", &hex, "text"),
            file_meta("/root/b/r.txt", &hex, "text"),
            file_meta(
                "/root/c/other.txt",
                &format!("{:016x}", hash ^ 0xFFFF_FFFF_FFFF_0000),
                "text",
            ),
        ];
        // unrelated third file
        files[2].similar_hash = Some(format!(
            "{:016x}",
            simhash64("quantum encryption protocols elliptic curve")
        ));
        mark_similar(&mut files);
        assert_eq!(
            files[0].similar_group, files[1].similar_group,
            "similar pair clusters"
        );
        assert_eq!(
            files[1].similar_of, None,
            "shortest path is the representative"
        );
        assert_eq!(files[0].similar_of, Some("/root/b/r.txt".to_string()));
        assert_eq!(
            files[2].similar_group, None,
            "unrelated file stays unclustered"
        );
        assert_eq!(files[2].similar_of, None);
    }

    #[test]
    fn different_kinds_never_cluster() {
        let hash = 0x1234_5678_9abc_def0u64;
        let mut files = vec![
            file_meta("/root/a.png", &format!("{hash:016x}"), "image"),
            file_meta("/root/b.txt", &format!("{hash:016x}"), "text"),
        ];
        mark_similar(&mut files);
        assert_eq!(files[0].similar_group, None);
        assert_eq!(files[1].similar_group, None);
    }

    fn file_meta(path: &str, hex: &str, kind: &str) -> FileMeta {
        FileMeta {
            id: path.to_string(),
            name: "name".to_string(),
            path: path.to_string(),
            size: 1,
            extension: "txt".to_string(),
            modified_at: "m".to_string(),
            category_hint: "document".to_string(),
            content_preview: None,
            thumbnail_base64: None,
            duplicate_group: None,
            duplicate_of: None,
            similar_hash: Some(hex.to_string()),
            similar_kind: Some(kind.to_string()),
            similar_group: None,
            similar_of: None,
            exif_date: None,
            exif_camera: None,
        }
    }
}
