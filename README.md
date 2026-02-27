# identifier_safety

Unicode homoglyph detection and identifier canonicalization for Rust.

Defends against impersonation attacks where someone registers `аdmin` with a
Cyrillic "а" (U+0430) instead of Latin "a" (U+0061). The characters are
visually identical; this crate helps you catch them.

Built on [Unicode Technical Standard #39](https://unicode.org/reports/tr39/)
(Security Mechanisms) and informed by the NFKC/TR39 interaction described in
[*confusables.txt and NFKC disagree on 31 characters*](https://paultendo.github.io/posts/unicode-confusables-nfkc-conflict/).

## Usage

```rust
use identifier_safety::{normalize, is_safe};

fn validate_handle(raw: &str) -> Result<String, &'static str> {
    // Step 1: NFKC normalize + lowercase + strip leading @
    let handle = normalize(raw);

    // Step 2: reject if any character is a known homoglyph
    if !is_safe(&handle) {
        return Err("identifier contains characters that resemble Latin letters");
    }

    Ok(handle)
}

assert!(validate_handle("hello").is_ok());
assert!(validate_handle("аdmin").is_err());  // Cyrillic а (U+0430)
assert!(validate_handle("gοοgle").is_err()); // Greek omicron (U+03BF)
assert!(validate_handle("Ｈｅｌｌｏ").is_ok()); // fullwidth → "hello" after normalize
```

## API

### `normalize(raw: &str) -> String`

Canonicalizes a raw identifier string:

1. Trim leading/trailing whitespace
2. NFKC normalize — collapses fullwidth letters, ligatures, mathematical
   variants, superscripts, and other Unicode compatibility forms to their
   plain ASCII equivalents
3. Lowercase
4. Strip leading `@` characters

```rust
assert_eq!(normalize("  Ｈｅｌｌｏ  "), "hello"); // fullwidth → ASCII
assert_eq!(normalize("x²"),            "x2");    // superscript → digit
assert_eq!(normalize("@@@user"),       "user");  // strip @
```

### `is_safe(s: &str) -> bool`

Returns `true` if `s` contains no characters that are known homoglyphs of
Latin letters or digits. Call this on a normalized string to detect
impersonation attempts.

Uses `CONFUSABLE_MAP` (NFKC-filtered, 613 entries). Every entry in that map
is a character that survives NFKC unchanged yet visually mimics a Latin
letter — exactly the characters your system will encounter after normalizing.

```rust
assert!( is_safe("hello123"));
assert!(!is_safe("аdmin"));    // Cyrillic а
assert!(!is_safe("gοοgle"));   // Greek omicron
```

### `find_confusable(s: &str) -> Option<(char, char)>`

Returns the first homoglyph character and its Latin equivalent, or `None` if
the string is safe. Useful for generating error messages.

```rust
assert_eq!(find_confusable("hello"),  None);
assert_eq!(find_confusable("аdmin"),  Some(('а', 'a'))); // Cyrillic а → a
assert_eq!(find_confusable("gοοgle"), Some(('ο', 'o'))); // Greek ο → o
```

### `skeleton(input: &str, map: &phf::Map<char, char>) -> String`

Computes the [TR39 skeleton](https://unicode.org/reports/tr39/#def-skeleton) of
a string — NFD normalize, strip default-ignorable code points, replace
confusable characters via map, NFD normalize again, lowercase. Two strings
with equal skeletons are visually confusable.

Uses `CONFUSABLE_MAP_FULL` by default (unfiltered, ~1,400 entries), which is
appropriate for pipelines that have not already applied NFKC.

```rust
use identifier_safety::{skeleton, CONFUSABLE_MAP_FULL};

let s1 = skeleton("admin",  &CONFUSABLE_MAP_FULL);
let s2 = skeleton("аdmin", &CONFUSABLE_MAP_FULL); // Cyrillic а
assert_eq!(s1, s2);
```

### `are_confusable(a: &str, b: &str) -> bool`

Shorthand for comparing skeletons. Returns `true` if `a` and `b` are
visually confusable under TR39.

```rust
assert!( are_confusable("admin", "аdmin"));  // Cyrillic а
assert!(!are_confusable("admin", "user"));
```

### Maps

Two PHF maps are exported for direct use:

| Map | Entries | Use when |
|-----|---------|----------|
| `CONFUSABLE_MAP` | 613 | Pipeline runs NFKC first (use with `is_safe`) |
| `CONFUSABLE_MAP_FULL` | 1,425 | No NFKC normalization (use with `skeleton`) |

## The NFKC / TR39 interaction

NFKC normalization and confusables detection serve different purposes and
sometimes disagree. There are 31 characters where `confusables.txt` maps to a
different Latin letter than NFKC does — the classic example is Long S (U+017F):

- TR39 maps ſ → `f` (it looks like f)
- NFKC maps ſ → `s` (it is linguistically s)

If you apply NFKC first (as `normalize` does), those 31 entries are
unreachable — NFKC has already transformed the character. `CONFUSABLE_MAP`
excludes them, keeping only entries that will actually fire after NFKC.
`CONFUSABLE_MAP_FULL` retains all TR39 entries for pipelines without NFKC.

See the blog post [*confusables.txt and NFKC disagree on 31 characters*](https://paultendo.github.io/posts/unicode-confusables-nfkc-conflict/) for a full explanation.

## Keeping the maps current

The confusable maps are generated from the official Unicode `confusables.txt`
and checked in as `src/generated.rs`. To regenerate against the latest Unicode
data:

```sh
cargo run --bin generate --features generate
```

This downloads `confusables.txt` from `unicode.org`, applies the NFKC filter,
and overwrites `src/generated.rs`.

## Dependencies

| Crate | Used for |
|-------|----------|
| [`phf`](https://crates.io/crates/phf) | Compile-time perfect hash maps for zero-cost lookups |
| [`unicode-normalization`](https://crates.io/crates/unicode-normalization) | NFKC and NFD normalization |

The generator binary additionally requires `phf_codegen` and `ureq`, but these
are optional dependencies gated behind `--features generate` and are not
compiled into the library.

## Data source

Confusable mappings from
[Unicode confusables.txt](https://unicode.org/Public/security/latest/confusables.txt).  
Copyright 1991–Present Unicode, Inc. Licensed under the
[Unicode License v3](https://www.unicode.org/terms_of_use.html).
