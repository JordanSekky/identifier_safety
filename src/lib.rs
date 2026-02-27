//! Unicode confusable character detection and canonicalization.
//!
//! This crate provides tools for detecting and normalizing Unicode homoglyph
//! attacks — characters that look like Latin letters but come from other scripts
//! (Cyrillic а, Greek ο, Cherokee Ꭺ, etc.).
//!
//! # Quick start
//!
//! ```rust
//! use identifier_safety::{normalize, is_safe, skeleton, are_confusable, CONFUSABLE_MAP_FULL};
//!
//! // Normalize an identifier: NFKC + lowercase + strip leading @
//! let s = normalize("  Ｈｅｌｌｏ  ");
//! assert_eq!(s, "hello");
//!
//! // Reject identifiers containing homoglyph characters (recommended approach)
//! assert!(is_safe("hello"));
//! assert!(!is_safe("аdmin")); // Cyrillic а — looks Latin, isn't
//!
//! // Compare two strings for visual confusability via TR39 skeleton
//! assert!(are_confusable("admin", "аdmin")); // Cyrillic а vs Latin a
//! ```
//!
//! # Validation approach
//!
//! The recommended way to use this crate (as described in Unicode TR39 and
//! namespace-guard) is **detection and rejection**, not skeleton remapping:
//!
//! 1. [`normalize`] the input (NFKC + lowercase) — this collapses fullwidth
//!    forms, ligatures, math variants, and other compatibility characters.
//! 2. Call [`is_safe`] on the normalized string — this checks whether any
//!    character in the string is a known homoglyph of a Latin letter or digit.
//!    If it returns `false`, reject the identifier.
//!
//! ```rust
//! use identifier_safety::{normalize, is_safe};
//!
//! fn validate_handle(raw: &str) -> Result<String, &'static str> {
//!     let handle = normalize(raw);
//!     if !is_safe(&handle) {
//!         return Err("identifier contains characters that resemble Latin letters");
//!     }
//!     Ok(handle)
//! }
//!
//! assert!(validate_handle("hello").is_ok());
//! assert!(validate_handle("аdmin").is_err()); // Cyrillic а
//! assert!(validate_handle("gοοgle").is_err()); // Greek omicron
//! ```
//!
//! # Maps
//!
//! Two pre-built maps are exported:
//!
//! - [`CONFUSABLE_MAP`]: ~613 entries, NFKC-filtered. Use when your pipeline
//!   runs NFKC normalization before confusable detection (as [`normalize`] and
//!   [`is_safe`] do).
//! - [`CONFUSABLE_MAP_FULL`]: ~1,400 entries, unfiltered. Includes the 31
//!   entries where NFKC and TR39 disagree, and all entries NFKC would handle.
//!   Use when NOT applying NFKC first. This is the default for [`skeleton`] and
//!   [`are_confusable`].

use unicode_normalization::UnicodeNormalization;

mod generated;
pub use generated::{CONFUSABLE_MAP, CONFUSABLE_MAP_FULL};

/// Returns `true` if `ch` is a Unicode Default_Ignorable_Code_Point.
///
/// These are stripped in step 2 of the TR39 skeleton algorithm.
/// Source: Unicode TR39 §4, implemented from the regex in namespace-guard.
#[inline]
fn is_default_ignorable(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x00AD                      // SOFT HYPHEN
        | 0x034F                    // COMBINING GRAPHEME JOINER
        | 0x061C                    // ARABIC LETTER MARK
        | 0x115F                    // HANGUL CHOSEONG FILLER
        | 0x1160                    // HANGUL JUNGSEONG FILLER
        | 0x17B4                    // KHMER VOWEL INHERENT AQ
        | 0x17B5                    // KHMER VOWEL INHERENT AA
        | 0x180B..=0x180F           // MONGOLIAN FREE VARIATION SELECTORS
        | 0x200B..=0x200F           // ZERO WIDTH SPACE..RIGHT-TO-LEFT MARK
        | 0x202A..=0x202E           // LEFT-TO-RIGHT EMBEDDING..RIGHT-TO-LEFT OVERRIDE
        | 0x2060..=0x206F           // WORD JOINER..NOMINAL DIGIT SHAPES
        | 0xFE00..=0xFE0F           // VARIATION SELECTORS 1–16
        | 0xFEFF                    // ZERO WIDTH NO-BREAK SPACE (BOM)
        | 0xFFA0                    // HALFWIDTH HANGUL FILLER
        | 0xFFF0..=0xFFF8           // unassigned in Specials block
        | 0x1BCA0..=0x1BCA3         // SHORTHAND FORMAT CONTROLS
        | 0x1D173..=0x1D17A         // MUSICAL SYMBOL BEGIN/END BEAM etc.
        | 0xE0000..=0xE0FFF         // TAGS block
    )
}

/// Normalize a raw identifier string.
///
/// Steps:
/// 1. Trim leading/trailing whitespace
/// 2. Apply NFKC normalization (collapses fullwidth, ligatures, math variants, etc.)
/// 3. Lowercase
/// 4. Strip any leading `@` characters
///
/// This mirrors the `normalize()` function in namespace-guard.
pub fn normalize(raw: &str) -> String {
    let trimmed = raw.trim();
    let nfkc: String = trimmed.nfkc().collect();
    let lower = nfkc.to_lowercase();
    lower.trim_start_matches('@').to_string()
}

/// Returns `true` if `s` contains no characters that are known homoglyphs of
/// Latin letters or digits.
///
/// This is the recommended way to validate identifiers. The intended pipeline is:
///
/// 1. [`normalize`] the raw input (NFKC + lowercase)
/// 2. Call `is_safe` on the result — reject if it returns `false`
///
/// Uses [`CONFUSABLE_MAP`] (NFKC-filtered), since the input is expected to have
/// already been NFKC-normalized. Every character in that map is one that survives
/// NFKC unchanged yet visually mimics a Latin letter or digit.
///
/// # Example
/// ```rust
/// use identifier_safety::{normalize, is_safe};
///
/// // Pure ASCII is always safe
/// assert!(is_safe("hello123"));
///
/// // Normalize first, then check
/// let handle = normalize("аdmin"); // Cyrillic а survives NFKC unchanged
/// assert!(!is_safe(&handle));
///
/// // Fullwidth is collapsed by normalize() before the check, so it passes
/// let handle = normalize("Ｈｅｌｌｏ");
/// assert!(is_safe(&handle)); // "hello" — fullwidth was NFKC-collapsed
/// ```
pub fn is_safe(s: &str) -> bool {
    s.chars().all(|c| !CONFUSABLE_MAP.contains_key(&c))
}

/// Returns the first character in `s` that is a known homoglyph, along with
/// its Latin equivalent, or `None` if the string is safe.
///
/// Uses [`CONFUSABLE_MAP`] (NFKC-filtered). Call [`normalize`] on the input
/// before this function if the raw string has not been normalized yet.
///
/// # Example
/// ```rust
/// use identifier_safety::find_confusable;
///
/// assert_eq!(find_confusable("hello"), None);
/// assert_eq!(find_confusable("аdmin"), Some(('а', 'a'))); // Cyrillic а → a
/// ```
pub fn find_confusable(s: &str) -> Option<(char, char)> {
    s.chars()
        .find_map(|c| CONFUSABLE_MAP.get(&c).map(|&latin| (c, latin)))
}

/// Compute the TR39 skeleton of a string using the given confusable map.
///
/// The skeleton algorithm (Unicode Technical Standard #39, §4):
/// 1. NFD normalize the input
/// 2. Remove Default_Ignorable_Code_Point characters
/// 3. Replace each character via the confusable map (or leave it unchanged)
/// 4. NFD normalize the result
/// 5. Lowercase
///
/// Two strings whose skeletons are equal are considered confusable.
///
/// # Example
/// ```rust
/// use identifier_safety::{skeleton, CONFUSABLE_MAP_FULL};
/// let s1 = skeleton("admin", &CONFUSABLE_MAP_FULL);
/// let s2 = skeleton("аdmin", &CONFUSABLE_MAP_FULL); // Cyrillic а
/// assert_eq!(s1, s2);
/// ```
pub fn skeleton(input: &str, map: &phf::Map<char, char>) -> String {
    // Step 1: NFD normalize
    let nfd: String = input.nfd().collect();

    // Step 2: remove Default_Ignorable_Code_Point characters
    // Step 3: map each character through the confusable map
    let mapped: String = nfd
        .chars()
        .filter(|&c| !is_default_ignorable(c))
        .map(|c| *map.get(&c).unwrap_or(&c))
        .collect();

    // Step 4: NFD normalize again (mapped chars may not be normalized)
    let nfd2: String = mapped.as_str().nfd().collect();

    // Step 5: lowercase
    nfd2.to_lowercase()
}

/// Returns `true` if `a` and `b` are visually confusable under TR39.
///
/// Uses [`CONFUSABLE_MAP_FULL`] and [`skeleton`] comparison.
/// Two strings are confusable if they produce the same skeleton.
///
/// # Example
/// ```rust
/// use identifier_safety::are_confusable;
/// assert!(are_confusable("admin", "аdmin"));   // Cyrillic а → a
/// assert!(are_confusable("google", "ɡoogle")); // IPA Latin Small Letter Script G
/// assert!(!are_confusable("admin", "user"));
/// ```
pub fn are_confusable(a: &str, b: &str) -> bool {
    skeleton(a, &CONFUSABLE_MAP_FULL) == skeleton(b, &CONFUSABLE_MAP_FULL)
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── is_safe ──────────────────────────────────────────────────────────────

    #[test]
    fn is_safe_ascii_passes() {
        assert!(is_safe("hello123"));
        assert!(is_safe("user-name"));
        assert!(is_safe("abc"));
    }

    #[test]
    fn is_safe_cyrillic_rejected() {
        // Cyrillic а (U+0430) is in CONFUSABLE_MAP → unsafe
        assert!(!is_safe("аdmin")); // Cyrillic а
    }

    #[test]
    fn is_safe_greek_omicron_rejected() {
        // Greek ο (U+03BF) is in CONFUSABLE_MAP → unsafe
        assert!(!is_safe("gοοgle"));
    }

    #[test]
    fn is_safe_normalize_then_check() {
        // Fullwidth gets collapsed by normalize() → safe afterwards
        assert!(is_safe(&normalize("Ｈｅｌｌｏ")));
        // Cyrillic а survives normalize() unchanged → still unsafe
        assert!(!is_safe(&normalize("аdmin")));
    }

    #[test]
    fn is_safe_empty_string() {
        assert!(is_safe(""));
    }

    // ── find_confusable ───────────────────────────────────────────────────────

    #[test]
    fn find_confusable_none_for_ascii() {
        assert_eq!(find_confusable("hello"), None);
    }

    #[test]
    fn find_confusable_returns_first_hit() {
        // Cyrillic а (U+0430) → 'a'
        assert_eq!(find_confusable("аdmin"), Some(('\u{0430}', 'a')));
    }

    #[test]
    fn find_confusable_greek_omicron() {
        // Greek ο (U+03BF) → 'o'
        assert_eq!(find_confusable("gοοgle"), Some(('\u{03BF}', 'o')));
    }

    // ── normalize ────────────────────────────────────────────────────────────

    #[test]
    fn normalize_trims_whitespace() {
        assert_eq!(normalize("  hello  "), "hello");
    }

    #[test]
    fn normalize_lowercases() {
        assert_eq!(normalize("Hello"), "hello");
    }

    #[test]
    fn normalize_nfkc_fullwidth() {
        // Fullwidth Latin → ASCII
        assert_eq!(normalize("Ｈｅｌｌｏ"), "hello");
    }

    #[test]
    fn normalize_strips_leading_at() {
        assert_eq!(normalize("@@@user"), "user");
    }

    #[test]
    fn normalize_nfkc_superscript() {
        // Superscript 2 → digit 2
        assert_eq!(normalize("x²"), "x2");
    }

    // ── skeleton ─────────────────────────────────────────────────────────────

    #[test]
    fn skeleton_ascii_passthrough() {
        let s = skeleton("hello", &CONFUSABLE_MAP_FULL);
        assert_eq!(s, "hello");
    }

    #[test]
    fn skeleton_cyrillic_a_maps_to_a() {
        // Cyrillic а (U+0430) → a
        let s = skeleton("аdmin", &CONFUSABLE_MAP_FULL);
        assert_eq!(s, "admin");
    }

    #[test]
    fn skeleton_strips_default_ignorable() {
        // Zero-width space (U+200B) should be removed
        let with_zwsp = "hel\u{200B}lo";
        assert_eq!(skeleton(with_zwsp, &CONFUSABLE_MAP_FULL), "hello");
    }

    // ── are_confusable ───────────────────────────────────────────────────────

    #[test]
    fn are_confusable_cyrillic_admin() {
        // Cyrillic а in "аdmin"
        assert!(are_confusable("admin", "аdmin"));
    }

    #[test]
    fn are_confusable_identical_strings() {
        assert!(are_confusable("hello", "hello"));
    }

    #[test]
    fn not_confusable_different_strings() {
        assert!(!are_confusable("admin", "user"));
    }

    #[test]
    fn are_confusable_greek_omicron() {
        // Greek omicron ο (U+03BF) looks like Latin o
        assert!(are_confusable("google", "gοοgle")); // Greek οο
    }

    // ── map contents ─────────────────────────────────────────────────────────

    #[test]
    fn confusable_map_filtered_smaller_than_full() {
        assert!(CONFUSABLE_MAP.len() < CONFUSABLE_MAP_FULL.len());
    }

    #[test]
    fn confusable_map_cyrillic_entries_present() {
        // Cyrillic а → a
        assert_eq!(CONFUSABLE_MAP.get(&'\u{0430}'), Some(&'a'));
        assert_eq!(CONFUSABLE_MAP_FULL.get(&'\u{0430}'), Some(&'a'));
    }

    #[test]
    fn confusable_map_long_s_only_in_full() {
        // Long S U+017F: TR39 maps to 'f', NFKC maps to 's' (conflict)
        // Should be absent from NFKC-filtered map, present in full map
        assert_eq!(CONFUSABLE_MAP.get(&'\u{017F}'), None);
        assert_eq!(CONFUSABLE_MAP_FULL.get(&'\u{017F}'), Some(&'f'));
    }

    #[test]
    fn confusable_map_full_has_reasonable_entry_count() {
        assert!(CONFUSABLE_MAP_FULL.len() > 1000);
    }

    #[test]
    fn confusable_map_has_reasonable_entry_count() {
        assert!(CONFUSABLE_MAP.len() > 500);
    }
}
