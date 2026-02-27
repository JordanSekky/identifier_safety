//! Generator binary: downloads Unicode TR39 confusables.txt, applies NFKC filtering,
//! and writes `src/generated.rs` containing two phf::Map<char, char> statics:
//!
//! - `CONFUSABLE_MAP`: NFKC-filtered (~613 entries), for pipelines that run NFKC first
//! - `CONFUSABLE_MAP_FULL`: unfiltered (~1,400 entries), for standalone use without NFKC
//!
//! Run with: cargo run --bin generate --features generate
//!
//! The output file is checked in and loaded by the library via `include!`.

use phf_codegen::Map as PhfMap;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as FmtWrite;
use std::fs;
use std::path::PathBuf;
use unicode_normalization::UnicodeNormalization;

const CONFUSABLES_URL: &str =
    "https://unicode.org/Public/security/latest/confusables.txt";

// Unicode block ranges for grouping comments in generated output
const BLOCKS: &[(&str, u32, u32)] = &[
    ("Latin-1 Supplement", 0x0080, 0x00FF),
    ("Latin Extended-A", 0x0100, 0x017F),
    ("Latin Extended-B", 0x0180, 0x024F),
    ("IPA Extensions", 0x0250, 0x02AF),
    ("Spacing Modifier Letters", 0x02B0, 0x02FF),
    ("Combining Diacritical Marks", 0x0300, 0x036F),
    ("Greek and Coptic", 0x0370, 0x03FF),
    ("Cyrillic", 0x0400, 0x04FF),
    ("Cyrillic Supplement", 0x0500, 0x052F),
    ("Armenian", 0x0530, 0x058F),
    ("Hebrew", 0x0590, 0x05FF),
    ("Arabic", 0x0600, 0x06FF),
    ("NKo", 0x07C0, 0x07FF),
    ("Indic", 0x0900, 0x0DFF),
    ("Thai", 0x0E00, 0x0E7F),
    ("Lao", 0x0E80, 0x0EFF),
    ("Myanmar", 0x1000, 0x109F),
    ("Georgian", 0x10A0, 0x10FF),
    ("Ethiopic", 0x1200, 0x137F),
    ("Cherokee", 0x13A0, 0x13FF),
    ("Unified Canadian Aboriginal Syllabics", 0x1400, 0x167F),
    ("Runic", 0x16A0, 0x16FF),
    ("Khmer", 0x1780, 0x17FF),
    ("Phonetic Extensions", 0x1D00, 0x1D7F),
    ("Phonetic Extensions Supplement", 0x1D80, 0x1DBF),
    ("Latin Extended Additional", 0x1E00, 0x1EFF),
    ("Greek Extended", 0x1F00, 0x1FFF),
    ("General Punctuation", 0x2000, 0x206F),
    ("Letterlike Symbols", 0x2100, 0x214F),
    ("Number Forms", 0x2150, 0x218F),
    ("Mathematical Operators", 0x2200, 0x22FF),
    ("Miscellaneous Technical", 0x2300, 0x23FF),
    ("Enclosed Alphanumerics", 0x2460, 0x24FF),
    ("Box Drawing", 0x2500, 0x257F),
    ("Geometric Shapes", 0x25A0, 0x25FF),
    ("Miscellaneous Symbols", 0x2600, 0x26FF),
    ("Coptic", 0x2C80, 0x2CFF),
    ("Tifinagh", 0x2D30, 0x2D7F),
    ("Latin Extended-C", 0x2C60, 0x2C7F),
    ("Cyrillic Extended-A", 0x2DE0, 0x2DFF),
    ("CJK Symbols and Punctuation", 0x3000, 0x303F),
    ("CJK Compatibility", 0x3300, 0x33FF),
    ("Lisu", 0xA4D0, 0xA4FF),
    ("Cyrillic Extended-B", 0xA640, 0xA69F),
    ("Bamum", 0xA6A0, 0xA6FF),
    ("Latin Extended-D", 0xA720, 0xA7FF),
    ("Latin Extended-E", 0xAB30, 0xAB6F),
    ("Cherokee Supplement", 0xAB70, 0xABBF),
    ("Alphabetic Presentation Forms", 0xFB00, 0xFB4F),
    ("Arabic Presentation Forms-A", 0xFB50, 0xFDFF),
    ("Arabic Presentation Forms-B", 0xFE70, 0xFEFF),
    ("Halfwidth and Fullwidth Forms", 0xFF00, 0xFFEF),
    ("Mathematical Alphanumeric Symbols", 0x1D400, 0x1D7FF),
    ("Enclosed Alphanumeric Supplement", 0x1F100, 0x1F1FF),
];

fn block_name(cp: u32) -> String {
    for &(name, start, end) in BLOCKS {
        if cp >= start && cp <= end {
            return name.to_string();
        }
    }
    format!("Other (U+{:04X})", cp)
}

fn is_basic_latin(cp: u32) -> bool {
    cp <= 0x007F
}

fn normalized_target(target_cp: u32) -> Option<char> {
    let ch = char::from_u32(target_cp)?;
    match ch {
        'a'..='z' => Some(ch),
        'A'..='Z' => Some(ch.to_ascii_lowercase()),
        '0'..='9' => Some(ch),
        _ => None,
    }
}

/// Apply NFKC normalization and lowercase to a char, returning the result string.
fn nfkc_lower(ch: char) -> String {
    let s: String = std::iter::once(ch).nfkc().collect();
    s.to_lowercase()
}

/// Returns true if the string consists entirely of ASCII letters/digits/hyphens.
fn is_slug_fragment(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

#[derive(Clone)]
struct Entry {
    source: u32,
    target: char,
}

fn main() {
    eprintln!("Fetching confusables.txt from Unicode...");
    let response = ureq::get(CONFUSABLES_URL)
        .call()
        .expect("failed to fetch confusables.txt");
    let text = response.into_body().read_to_string().expect("failed to read body");
    eprintln!("Downloaded {:.1} KB", text.len() as f64 / 1024.0);

    let mut entries: Vec<Entry> = Vec::new();       // NFKC-filtered
    let mut entries_full: Vec<Entry> = Vec::new();  // Unfiltered

    let mut seen: HashSet<u32> = HashSet::new();
    let mut seen_full: HashSet<u32> = HashSet::new();
    let mut nfkc_conflicts = 0u32;
    let mut nfkc_handled = 0u32;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        // Format: SOURCE_HEX ; TARGET_HEX(S) ; TYPE # comment
        let data_part = if let Some(idx) = trimmed.find('#') {
            &trimmed[..idx]
        } else {
            trimmed
        };

        let parts: Vec<&str> = data_part.split(';').map(str::trim).collect();
        if parts.len() < 2 {
            continue;
        }

        let source_cp = match u32::from_str_radix(parts[0].trim(), 16) {
            Ok(v) => v,
            Err(_) => continue,
        };

        if is_basic_latin(source_cp) {
            continue;
        }

        let target_hexes: Vec<u32> = parts[1]
            .split_whitespace()
            .filter_map(|h| u32::from_str_radix(h, 16).ok())
            .collect();

        if target_hexes.len() != 1 {
            continue;
        }

        let target_cp = target_hexes[0];
        let target_char = match normalized_target(target_cp) {
            Some(c) => c,
            None => continue,
        };

        // Always add to full map (first mapping wins)
        if !seen_full.contains(&source_cp) {
            seen_full.insert(source_cp);
            entries_full.push(Entry { source: source_cp, target: target_char });
        }

        // NFKC analysis
        let source_char = match char::from_u32(source_cp) {
            Some(c) => c,
            None => continue,
        };
        let nfkc_result = nfkc_lower(source_char);
        let target_str = target_char.to_string();

        // Skip if NFKC already collapses to the same target
        if nfkc_result == target_str {
            continue;
        }

        // Skip if NFKC maps to a different valid Latin letter/digit (conflict)
        if nfkc_result.len() == 1 {
            let nfkc_ch = nfkc_result.chars().next().unwrap();
            if nfkc_ch.is_ascii_alphanumeric() && nfkc_ch != target_char {
                nfkc_conflicts += 1;
                continue;
            }
        }

        // Skip if NFKC produces something the slug regex would accept
        if is_slug_fragment(&nfkc_result) {
            nfkc_handled += 1;
            continue;
        }

        if seen.contains(&source_cp) {
            continue;
        }
        seen.insert(source_cp);
        entries.push(Entry { source: source_cp, target: target_char });
    }

    eprintln!("\nNFKC-filtered: {} entries", entries.len());
    eprintln!(
        "  Skipped {} NFKC-conflict entries (NFKC maps to different Latin char)",
        nfkc_conflicts
    );
    eprintln!(
        "  Skipped {} NFKC-handled entries (NFKC produces valid slug fragment)",
        nfkc_handled
    );
    eprintln!("Unfiltered: {} entries", entries_full.len());

    // Supplemental mappings: Latin small capitals visually identical to uppercase
    // Latin letters, absent from confusables.txt and not collapsed by NFKC.
    let supplemental: &[(u32, char)] = &[
        (0x1D00, 'a'), // LATIN LETTER SMALL CAPITAL A
        (0x1D05, 'd'), // LATIN LETTER SMALL CAPITAL D
        (0x1D07, 'e'), // LATIN LETTER SMALL CAPITAL E
        (0x1D0A, 'j'), // LATIN LETTER SMALL CAPITAL J
        (0x1D0B, 'k'), // LATIN LETTER SMALL CAPITAL K
        (0x1D0D, 'm'), // LATIN LETTER SMALL CAPITAL M
        (0x1D18, 'p'), // LATIN LETTER SMALL CAPITAL P
        (0x1D1B, 't'), // LATIN LETTER SMALL CAPITAL T
    ];

    let mut supplemental_count = 0u32;
    let mut supplemental_full_count = 0u32;

    for &(source_cp, target_char) in supplemental {
        if !seen_full.contains(&source_cp) {
            seen_full.insert(source_cp);
            entries_full.push(Entry { source: source_cp, target: target_char });
            supplemental_full_count += 1;
        }

        if seen.contains(&source_cp) {
            continue;
        }
        let source_char = char::from_u32(source_cp).unwrap();
        let nfkc_result = nfkc_lower(source_char);
        if nfkc_result == target_char.to_string() {
            continue;
        }
        seen.insert(source_cp);
        entries.push(Entry { source: source_cp, target: target_char });
        supplemental_count += 1;
    }

    eprintln!("Added {} supplemental entries to NFKC-filtered map", supplemental_count);
    eprintln!("Added {} supplemental entries to full map", supplemental_full_count);
    eprintln!("\nCONFUSABLE_MAP: {} entries", entries.len());
    eprintln!("CONFUSABLE_MAP_FULL: {} entries", entries_full.len());

    // Sort both maps by source codepoint
    entries.sort_by_key(|e| e.source);
    entries_full.sort_by_key(|e| e.source);

    // Determine output path: relative to project root (two levels up from src/bin/)
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            // Fallback: go up from current exe location
            std::env::current_exe()
                .unwrap()
                .parent().unwrap()  // bin/
                .parent().unwrap()  // target/debug or target/release
                .parent().unwrap()  // target/
                .parent().unwrap()  // crate root
                .to_path_buf()
        });
    let out_path = manifest_dir.join("src").join("generated.rs");

    let output = emit_generated_rs(&entries, &entries_full);
    fs::write(&out_path, &output).expect("failed to write generated.rs");
    eprintln!("Wrote {}", out_path.display());
}

fn emit_generated_rs(filtered: &[Entry], full: &[Entry]) -> String {
    let mut buf = String::new();

    writeln!(buf, "// @generated by `cargo run --bin generate --features generate`").unwrap();
    writeln!(buf, "// Do not edit by hand. Re-run the generator to update.").unwrap();
    writeln!(buf, "//").unwrap();
    writeln!(buf, "// Data source: Unicode confusables.txt").unwrap();
    writeln!(buf, "// https://unicode.org/Public/security/latest/confusables.txt").unwrap();
    writeln!(buf, "// Copyright 1991-Present Unicode, Inc. Licensed under the Unicode License v3.").unwrap();
    writeln!(buf, "// https://www.unicode.org/terms_of_use.html").unwrap();
    writeln!(buf).unwrap();

    emit_phf_map(&mut buf, "CONFUSABLE_MAP", filtered);
    writeln!(buf).unwrap();
    emit_phf_map(&mut buf, "CONFUSABLE_MAP_FULL", full);

    buf
}

fn emit_phf_map(buf: &mut String, name: &str, entries: &[Entry]) {
    // Group entries by Unicode block for comments
    let mut groups: Vec<(String, Vec<&Entry>)> = Vec::new();
    let mut block_map: HashMap<String, Vec<&Entry>> = HashMap::new();

    for entry in entries {
        block_map
            .entry(block_name(entry.source))
            .or_default()
            .push(entry);
    }

    // Sort groups by the first codepoint in each group
    let mut group_names: Vec<String> = block_map.keys().cloned().collect();
    group_names.sort_by_key(|g| block_map[g][0].source);

    for name in &group_names {
        let mut group_entries = block_map.remove(name).unwrap();
        group_entries.sort_by_key(|e| e.source);
        groups.push((name.clone(), group_entries));
    }

    // Build the phf_codegen map. phf_codegen stores keys as their own type and
    // values as &str (raw Rust expressions emitted verbatim). We need owned
    // Strings alive for the lifetime of the builder.
    let value_strings: Vec<(char, String)> = entries
        .iter()
        .filter_map(|e| {
            char::from_u32(e.source).map(|ch| (ch, format!("'{}'", e.target)))
        })
        .collect();

    let mut map_builder: PhfMap<char> = PhfMap::new();
    for (ch, val) in &value_strings {
        map_builder.entry(*ch, val.as_str());
    }

    writeln!(
        buf,
        "/// {} entries. See crate docs for usage.",
        entries.len()
    )
    .unwrap();
    write!(
        buf,
        "pub static {}: phf::Map<char, char> = ",
        name
    )
    .unwrap();

    // phf_codegen writes the map value (without the `static NAME: Type =` prefix)
    // into a Display impl. We capture it.
    let map_str = map_builder.build();
    write!(buf, "{}", map_str).unwrap();
    writeln!(buf, ";").unwrap();
}
