//! FR 0F94CE, AC .5: the CLI reference's `--trace` row describes the
//! shortening of long frames and still says the length comes first.

use std::path::PathBuf;

/// The `--trace` row of docs/reference/cli.md, emphasis and code marks
/// dropped, white space folded, lowercase.
fn trace_row() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/reference/cli.md");
    let doc =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let row = doc
        .lines()
        .find(|l| l.starts_with("| `--trace` |"))
        .expect("a `--trace` row in the CLI reference");
    row.replace(['*', '`'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[test]
fn f94ce_the_trace_row_names_the_512_byte_threshold() {
    let row = trace_row();
    assert!(row.contains("512"), "{row}");
}

#[test]
fn f94ce_the_trace_row_names_the_64_bytes_kept() {
    let row = trace_row();
    assert!(row.contains("64 bytes"), "{row}");
}

#[test]
fn f94ce_the_trace_row_shows_the_omission_note() {
    let row = trace_row();
    assert!(row.contains("… (+m bytes)"), "{row}");
}

#[test]
fn f94ce_the_trace_row_still_says_the_length_comes_first() {
    let row = trace_row();
    assert!(row.contains("length comes first"), "{row}");
}
