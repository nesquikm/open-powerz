//! FR 0F94CD: the old-bootloader path was flashed on one real meter with
//! bootloader 2.1, started from the bootloader (firmware 2.0.7,
//! 2026-12-02). The engine texts, their docs, the user docs and
//! docs/protocol.md say so, keep the path experimental, and no current text
//! says it was tested only in simulation.
//!
//! - AC .2: `LEGACY_BOOTLOADER_HELP` and `SWITCHED_TO_LEGACY_BOOTLOADER_HELP`.
//! - AC .4: the flash module doc and the `with_experimental_old_bootloader`
//!   doc.
//! - AC .5: the how-to, the CLI reference (command row and flashing
//!   section), the library API reference and the README.
//! - AC .6: docs/protocol.md records the field run.
//! - AC .7: a source and doc scan for the stale claim.

use std::path::{Path, PathBuf};

use powerz_protocol::firmware::flash::{
    LEGACY_BOOTLOADER_HELP, SWITCHED_TO_LEGACY_BOOTLOADER_HELP,
};

/// The new claim, in place of "tested only in simulation".
const TESTED: &str = "tested on one real meter with bootloader 2.1";
const FLAG: &str = "--experimental-old-bootloader";
/// The whole command, ready to copy.
const COMMAND: &str = "powerz firmware flash FILE --i-understand --experimental-old-bootloader";
const HOWTO_URL: &str = "https://github.com/nesquikm/open-powerz/blob/main/docs/how-to/update-firmware.md#old-bootloader";
/// The stale claims.
const STALE: [&str; 2] = ["tested only in simulation", "tested against the simulator"];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn read(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    String::from_utf8_lossy(&bytes).replace("\r\n", "\n")
}

/// Emphasis, code and comment marks and line continuations dropped, every
/// run of white space one space.
fn plain(s: &str) -> String {
    s.replace(['*', '`'], "")
        .split_whitespace()
        .filter(|w| !matches!(*w, "//" | "///" | "//!" | "\\" | "/" | ">"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Every phrase of `phrases` that `text` (compared lowercase) lacks.
fn missing(text: &str, phrases: &[&str]) -> Vec<String> {
    let lower = text.to_lowercase();
    phrases
        .iter()
        .filter(|p| !lower.contains(&p.to_lowercase()))
        .map(|p| (*p).to_owned())
        .collect()
}

fn assert_all(what: &str, text: &str, phrases: &[&str]) {
    let gaps = missing(text, phrases);
    assert!(gaps.is_empty(), "{what} lacks {gaps:?}:\n{text}");
}

fn assert_no_stale_claim(what: &str, text: &str) {
    let lower = plain(text).to_lowercase();
    for s in STALE {
        assert!(!lower.contains(s), "{what} still says {s:?}:\n{text}");
    }
}

// ---------------------------------------------------------------- AC-0F94CD.2

#[test]
fn f0f94cd_the_refusal_says_tested_on_one_real_meter() {
    assert_all("LEGACY_BOOTLOADER_HELP", LEGACY_BOOTLOADER_HELP, &[TESTED]);
}

#[test]
fn f0f94cd_the_refusal_no_longer_says_tested_only_in_simulation() {
    assert_no_stale_claim("LEGACY_BOOTLOADER_HELP", LEGACY_BOOTLOADER_HELP);
}

#[test]
fn f0f94cd_the_switched_refusal_says_tested_on_one_real_meter() {
    assert_all(
        "SWITCHED_TO_LEGACY_BOOTLOADER_HELP",
        SWITCHED_TO_LEGACY_BOOTLOADER_HELP,
        &[TESTED],
    );
}

#[test]
fn f0f94cd_the_switched_refusal_no_longer_says_tested_only_in_simulation() {
    assert_no_stale_claim(
        "SWITCHED_TO_LEGACY_BOOTLOADER_HELP",
        SWITCHED_TO_LEGACY_BOOTLOADER_HELP,
    );
}

#[test]
fn f0f94cd_the_switched_refusal_says_a_start_from_the_application_is_not_yet_verified() {
    assert_all(
        "SWITCHED_TO_LEGACY_BOOTLOADER_HELP",
        SWITCHED_TO_LEGACY_BOOTLOADER_HELP,
        &["a start from the application", "not yet verified"],
    );
}

fn assert_refusal_rest(what: &str, text: &str) {
    let command = format!("`{COMMAND}`");
    assert_all(
        what,
        text,
        &[
            "nothing was sent to it",
            &command,
            "unplug the meter and plug it back in (no buttons)",
            "application firmware",
            HOWTO_URL,
        ],
    );
}

#[test]
fn f0f94cd_the_refusal_keeps_the_rest_of_its_text() {
    assert_refusal_rest("LEGACY_BOOTLOADER_HELP", LEGACY_BOOTLOADER_HELP);
}

#[test]
fn f0f94cd_the_switched_refusal_keeps_the_rest_of_its_text() {
    assert_refusal_rest(
        "SWITCHED_TO_LEGACY_BOOTLOADER_HELP",
        SWITCHED_TO_LEGACY_BOOTLOADER_HELP,
    );
}

// ---------------------------------------------------------------- AC-0F94CD.4

fn flash_rs() -> String {
    read(
        &root()
            .join("crates")
            .join("powerz-protocol")
            .join("src")
            .join("firmware")
            .join("flash.rs"),
    )
}

/// The `//!` module doc of flash.rs, plain.
fn module_doc() -> String {
    let src = flash_rs();
    let lines: Vec<&str> = src
        .lines()
        .filter(|l| l.trim_start().starts_with("//!"))
        .collect();
    assert!(!lines.is_empty(), "flash.rs has no module doc");
    plain(&lines.join("\n"))
}

/// The `///` doc right above `pub fn with_experimental_old_bootloader`.
fn opt_in_doc() -> String {
    let src = flash_rs();
    let lines: Vec<&str> = src.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.contains("pub fn with_experimental_old_bootloader"))
        .expect("`pub fn with_experimental_old_bootloader` in flash.rs");
    let doc: Vec<&str> = lines[..at]
        .iter()
        .rev()
        .take_while(|l| {
            let t = l.trim_start();
            t.starts_with("///") || t.starts_with("#[")
        })
        .copied()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .filter(|l| l.trim_start().starts_with("///"))
        .collect();
    assert!(
        !doc.is_empty(),
        "with_experimental_old_bootloader has no doc"
    );
    plain(&doc.join("\n"))
}

#[test]
fn f0f94cd_the_module_doc_says_tested_on_one_real_meter_from_the_bootloader() {
    assert_all(
        "the flash module doc",
        &module_doc(),
        &[TESTED, "from the bootloader"],
    );
}

#[test]
fn f0f94cd_the_module_doc_no_longer_says_tested_only_in_simulation() {
    assert_no_stale_claim("the flash module doc", &module_doc());
}

#[test]
fn f0f94cd_the_opt_in_doc_says_tested_on_one_real_meter_from_the_bootloader() {
    assert_all(
        "the with_experimental_old_bootloader doc",
        &opt_in_doc(),
        &[TESTED, "from the bootloader"],
    );
}

#[test]
fn f0f94cd_the_opt_in_doc_no_longer_says_tested_only_in_simulation() {
    assert_no_stale_claim("the with_experimental_old_bootloader doc", &opt_in_doc());
}

// ---------------------------------------------------------------- AC-0F94CD.5

/// What every user doc place says about the old-bootloader path.
const DOC_PHRASES: [&str; 6] = [
    TESTED,
    "started from the bootloader",
    "a start from the application",
    "a retry after a failed run",
    "not yet verified",
    "experimental",
];

/// The `## <title>` section of `text` up to the next `## `.
fn section(text: &str, title: &str) -> String {
    let head = format!("\n## {title}\n");
    let start = text
        .find(&head)
        .unwrap_or_else(|| panic!("no `## {title}` section"));
    let body = &text[start + 1..];
    let end = body[3..].find("\n## ").map_or(body.len(), |i| i + 3);
    body[..end].to_owned()
}

fn how_to_section() -> String {
    let text = read(&root().join("docs/how-to/update-firmware.md"));
    plain(&section(&text, "Old bootloader"))
}

fn cli_md() -> String {
    read(&root().join("docs/reference/cli.md"))
}

fn cli_flash_row() -> String {
    let cli = cli_md();
    let row = cli
        .lines()
        .find(|l| l.starts_with("| `firmware flash`"))
        .expect("a `firmware flash` row in docs/reference/cli.md");
    plain(row)
}

/// The `--experimental-old-bootloader` bullet of `## Firmware flashing`.
fn cli_flashing_bullet() -> String {
    let s = section(&cli_md(), "Firmware flashing");
    let start = s
        .find(&format!("- **`{FLAG}`.**"))
        .unwrap_or_else(|| panic!("no {FLAG} bullet in `## Firmware flashing`:\n{s}"));
    let rest = &s[start + 2..];
    let end = rest.find("\n- ").map_or(rest.len(), |i| i + 2);
    plain(&s[start..start + end])
}

fn api_flash_ack_row() -> String {
    let text = read(&root().join("docs/reference/api/powerz-protocol.md"));
    let row = text
        .lines()
        .find(|l| l.starts_with("| `FlashAck`"))
        .expect("a `FlashAck` row in docs/reference/api/powerz-protocol.md");
    plain(row)
}

/// README lines about the 2.1 bootloader.
fn readme_old_bootloader() -> String {
    let text = read(&root().join("README.md"));
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("2.1") && l.to_lowercase().contains("bootloader"))
        .collect();
    assert!(
        !lines.is_empty(),
        "README says nothing about the 2.1 bootloader"
    );
    plain(&lines.join("\n"))
}

#[test]
fn f0f94cd_the_how_to_says_where_the_path_was_tested_and_what_is_not_yet_verified() {
    assert_all(
        "the how-to's old-bootloader section",
        &how_to_section(),
        &DOC_PHRASES,
    );
}

#[test]
fn f0f94cd_the_how_to_still_requires_the_flag() {
    assert_all(
        "the how-to's old-bootloader section",
        &how_to_section(),
        &[FLAG],
    );
}

#[test]
fn f0f94cd_the_how_to_no_longer_says_tested_only_in_simulation() {
    assert_no_stale_claim("the how-to's old-bootloader section", &how_to_section());
}

#[test]
fn f0f94cd_the_cli_reference_row_says_where_the_path_was_tested_and_what_is_not_yet_verified() {
    assert_all(
        "cli.md `firmware flash` row",
        &cli_flash_row(),
        &DOC_PHRASES,
    );
}

#[test]
fn f0f94cd_the_cli_reference_row_still_requires_the_flag() {
    assert_all("cli.md `firmware flash` row", &cli_flash_row(), &[FLAG]);
}

#[test]
fn f0f94cd_the_cli_reference_row_no_longer_says_tested_only_in_simulation() {
    assert_no_stale_claim("cli.md `firmware flash` row", &cli_flash_row());
}

#[test]
fn f0f94cd_the_cli_flashing_section_says_where_the_path_was_tested_and_what_is_not_yet_verified() {
    assert_all(
        "cli.md flashing bullet",
        &cli_flashing_bullet(),
        &DOC_PHRASES,
    );
}

#[test]
fn f0f94cd_the_cli_flashing_section_no_longer_says_tested_only_in_simulation() {
    assert_no_stale_claim("cli.md flashing bullet", &cli_flashing_bullet());
}

#[test]
fn f0f94cd_the_api_reference_says_where_the_path_was_tested_and_what_is_not_yet_verified() {
    assert_all(
        "powerz-protocol.md `FlashAck` row",
        &api_flash_ack_row(),
        &DOC_PHRASES,
    );
}

#[test]
fn f0f94cd_the_api_reference_no_longer_says_tested_only_in_simulation() {
    assert_no_stale_claim("powerz-protocol.md `FlashAck` row", &api_flash_ack_row());
}

#[test]
fn f0f94cd_the_readme_says_where_the_path_was_tested_and_what_is_not_yet_verified() {
    assert_all("README", &readme_old_bootloader(), &DOC_PHRASES);
}

#[test]
fn f0f94cd_the_readme_no_longer_says_tested_only_in_simulation() {
    assert_no_stale_claim("README", &readme_old_bootloader());
}

// ---------------------------------------------------------------- AC-0F94CD.6

/// The blank-line-separated paragraphs of docs/protocol.md, plain.
fn protocol_paragraphs() -> Vec<String> {
    read(&root().join("docs/protocol.md"))
        .split("\n\n")
        .map(plain)
        .filter(|p| !p.is_empty())
        .collect()
}

/// Whether one paragraph of docs/protocol.md holds every phrase.
fn assert_one_paragraph(what: &str, phrases: &[&str]) {
    let paragraphs = protocol_paragraphs();
    assert!(
        paragraphs.iter().any(|p| missing(p, phrases).is_empty()),
        "no paragraph of docs/protocol.md records {what} with all of {phrases:?}"
    );
}

#[test]
fn f0f94cd_protocol_records_the_whole_image_from_0x4000_and_the_return_seen_on_one_meter() {
    assert_one_paragraph(
        "the field run (whole image from 0x4000, back to application mode by itself after JUMP_APROM)",
        &[
            "2.1",
            "0x4000",
            "JUMP_APROM",
            "application mode",
            "by itself",
            "one meter",
            "[device]",
        ],
    );
}

#[test]
fn f0f94cd_protocol_records_the_reply_id_counter_reading_as_inferred() {
    assert_one_paragraph(
        "the reply-id counter reading (HEAD 0, erase ACCEPT 1, 0x71, 0x72 for FINISHED)",
        &[
            "HEAD",
            "erase",
            "0x71",
            "0x72",
            "FINISHED",
            "one trace",
            "[inferred]",
        ],
    );
}

#[test]
fn f0f94cd_protocol_records_the_first_connect_answered_at_once() {
    assert_one_paragraph(
        "the first CONNECT answered at once",
        &["first CONNECT", "at once"],
    );
}

#[test]
fn f0f94cd_protocol_no_longer_says_the_path_was_tested_only_against_the_simulator() {
    assert_no_stale_claim("docs/protocol.md", &read(&root().join("docs/protocol.md")));
}

// ---------------------------------------------------------------- AC-0F94CD.7

/// Each stale claim with old-bootloader text within 300 characters of it.
fn stale(text: &str) -> Vec<String> {
    let text = plain(text).to_lowercase();
    let mut found = Vec::new();
    for claim in STALE {
        for (at, _) in text.match_indices(claim) {
            let before: Vec<char> = text[..at].chars().rev().take(300).collect();
            let near: String = before
                .into_iter()
                .rev()
                .chain(text[at..].chars().take(300 + claim.len()))
                .collect();
            if ["bootloader", "boot loader", "legacy", "2.1"]
                .iter()
                .any(|w| near.contains(w))
            {
                found.push(near);
            }
        }
    }
    found
}

/// Text files under `dir`, without TypeScript tests (they may name the
/// phrase to say it is absent) and the generated wasm output.
fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("list {}: {e}", dir.display())) {
        let path = entry.expect("a directory entry").path();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if path.is_dir() {
            if name != "wasm" && name != "node_modules" {
                files(&path, out);
            }
        } else if [".rs", ".ts", ".svelte", ".md", ".html", ".json"]
            .iter()
            .any(|ext| name.ends_with(ext))
            && !name.ends_with(".test.ts")
        {
            out.push(path);
        }
    }
}

fn assert_no_stale(paths: &[PathBuf]) {
    let mut all = Vec::new();
    for p in paths {
        if p.is_file() {
            all.push(p.clone());
        } else {
            let before = all.len();
            files(p, &mut all);
            assert!(all.len() > before, "no files under {}", p.display());
        }
    }
    let mut hits = Vec::new();
    for path in &all {
        for near in stale(&read(path)) {
            hits.push(format!("{}: {near}", path.display()));
        }
    }
    assert!(
        hits.is_empty(),
        "the old bootloader is still tested only in simulation in:\n{}",
        hits.join("\n")
    );
}

#[test]
fn f0f94cd_the_scan_finds_the_claim_across_a_wrapped_comment() {
    let hits = stale("//! opts in (tested only\n//! in simulation) on the old bootloader");
    assert_eq!(hits.len(), 1, "{hits:?}");
}

#[test]
fn f0f94cd_the_scan_finds_the_simulator_claim() {
    let hits = stale("behind `--experimental-old-bootloader` (tested against the simulator)");
    assert_eq!(hits.len(), 1, "{hits:?}");
}

#[test]
fn f0f94cd_the_scan_ignores_the_claim_about_something_else() {
    assert!(stale("the recorder was tested only in simulation").is_empty());
}

#[test]
fn f0f94cd_no_crate_source_says_the_old_bootloader_was_tested_only_in_simulation() {
    let crates = root().join("crates");
    let dirs: Vec<PathBuf> = std::fs::read_dir(&crates)
        .expect("list crates")
        .map(|e| e.expect("a directory entry").path().join("src"))
        .filter(|p| p.is_dir())
        .collect();
    assert!(!dirs.is_empty(), "no crates under {}", crates.display());
    assert_no_stale(&dirs);
}

#[test]
fn f0f94cd_no_web_ui_source_says_the_old_bootloader_was_tested_only_in_simulation() {
    assert_no_stale(&[root().join("apps/desktop/src")]);
}

#[test]
fn f0f94cd_no_desktop_backend_source_says_the_old_bootloader_was_tested_only_in_simulation() {
    assert_no_stale(&[root().join("apps/desktop/src-tauri/src")]);
}

#[test]
fn f0f94cd_no_doc_says_the_old_bootloader_was_tested_only_in_simulation() {
    assert_no_stale(&[root().join("docs")]);
}

#[test]
fn f0f94cd_the_readme_does_not_say_the_old_bootloader_was_tested_only_in_simulation() {
    assert_no_stale(&[root().join("README.md")]);
}

// ------------------------------------------------- PR #24 review (FR 0F94CD)

/// Both open questions, in one phrase, wherever a text offers the old path.
const CAVEAT: &str =
    "a retry after a failed run and a start from the application are not yet verified";

#[test]
fn f0f94cd_review_the_refusal_names_both_open_questions() {
    assert_all(
        "LEGACY_BOOTLOADER_HELP",
        &plain(LEGACY_BOOTLOADER_HELP),
        &[CAVEAT],
    );
}

#[test]
fn f0f94cd_review_the_switched_refusal_names_both_open_questions() {
    assert_all(
        "SWITCHED_TO_LEGACY_BOOTLOADER_HELP",
        &plain(SWITCHED_TO_LEGACY_BOOTLOADER_HELP),
        &[CAVEAT],
    );
}

#[test]
fn f0f94cd_review_protocol_md_says_the_first_connect_id_does_not_fit_the_counter() {
    let text = plain(&read(&root().join("docs/protocol.md")));
    assert_all(
        "docs/protocol.md",
        &text,
        &[
            "The first CONNECT of that run got id 1, before HEAD got id 0.",
            "That does not fit the counter",
            "whether the id echoes something or comes from the counter is unknown",
        ],
    );
}
