//! FR 0F94CD in the CLI: the old-bootloader path was flashed on one real
//! meter with bootloader 2.1 (firmware 2.0.7, 2026-12-02), so its texts stop
//! saying it was tested only in simulation.
//!
//! - AC .1 (regression): the warning printed before any frame with
//!   `--experimental-old-bootloader` on the simulated own-ids old
//!   bootloader (`POWERZ_SIM_MODE=legacy-bootloader-own-ids`, test-only).
//! - AC .4: the `--experimental-old-bootloader` help.
//!
//! Every run uses `--transport sim` on the fake sim clock; no real meter is
//! opened. Every container is synthetic.

#[path = "../../powerz-protocol/tests/support/fw_container.rs"]
mod fw_container;

use std::path::PathBuf;
use std::time::Duration;

use assert_cmd::Command;
use clap::CommandFactory;
use fw_container::*;
use powerz_cli::Cli;

const FLAG: &str = "--experimental-old-bootloader";
const ACK: &str = "--i-understand";
const OWN_IDS: &str = "legacy-bootloader-own-ids";
/// A phrase only the experimental warning carries (FR NCH7DW).
const WARNING_MARK: &str = "never sends a write below 0x4000";
/// The new claim, in place of "tested only in simulation".
const TESTED: &str = "tested on one real meter with bootloader 2.1";
const STALE: &str = "tested only in simulation";

const ENV_KNOBS: [&str; 10] = [
    "POWERZ_SIM_CLOCK",
    "POWERZ_SIM_FAULT",
    "POWERZ_SIM_CTRL_C_AFTER",
    "POWERZ_SIM_HEAD",
    "POWERZ_SIM_APP_VERSION",
    "POWERZ_SIM_MODE",
    "POWERZ_SIM_FLASH_FAULT",
    "POWERZ_SIM_REPLUG_AFTER",
    "POWERZ_SIM_PROBE_ANSWER",
    "POWERZ_SIM_JUMP_TO_OLD_BOOT",
];

/// Writes `bytes` to a path no other call shares (tests run in parallel).
fn write_file(name: &str, bytes: &[u8]) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("0f94cd-flash-cli");
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join(format!("{}-{n}-{name}", std::process::id()));
    std::fs::write(&path, bytes).expect("write container");
    path
}

fn valid_file(name: &str) -> PathBuf {
    let payload: Vec<u8> = (0..3 * 4080 + 100).map(|i| (i * 29 + 3) as u8).collect();
    write_file(
        name,
        &ContainerBuilder::new().payload_sized(&payload).build(),
    )
}

/// Markdown-free, white space folded, lowercase.
fn plain(s: &str) -> String {
    s.replace(['*', '`'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The warning line (stdout) of `powerz --trace --transport sim firmware
/// flash FILE --i-understand --experimental-old-bootloader` on the own-ids
/// old bootloader, plain.
fn warning(name: &str) -> String {
    let mut c = Command::cargo_bin("powerz").expect("powerz binary is built");
    for k in ENV_KNOBS {
        c.env_remove(k);
    }
    c.env("POWERZ_SIM_CLOCK", "fake");
    c.env("POWERZ_SIM_MODE", OWN_IDS);
    c.timeout(Duration::from_secs(60));
    c.args(["--trace", "--transport", "sim", "firmware", "flash"]);
    c.arg(valid_file(name));
    c.args([ACK, FLAG]);
    let out = c.output().expect("powerz runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    stdout
        .lines()
        .find(|l| plain(l).contains(WARNING_MARK))
        .map(plain)
        .unwrap_or_else(|| panic!("no warning on stdout:\n{stdout}\nstderr:\n{stderr}"))
}

fn assert_says(w: &str, phrase: &str) {
    assert!(w.contains(phrase), "the warning lacks {phrase:?}:\n{w}");
}

// ---------------------------------------------------------------- AC-0F94CD.1

#[test]
fn f0f94cd_cli_warning_says_tested_on_one_real_meter_with_bootloader_2_1() {
    let w = warning("tested.mencrypt");
    assert_says(&w, TESTED);
}

#[test]
fn f0f94cd_cli_warning_no_longer_says_tested_only_in_simulation() {
    let w = warning("stale.mencrypt");
    assert!(!w.contains(STALE), "stale claim:\n{w}");
    assert!(!w.contains("simulat"), "stale claim:\n{w}");
}

#[test]
fn f0f94cd_cli_warning_says_the_path_is_experimental() {
    let w = warning("experimental.mencrypt");
    assert_says(&w, "experimental");
}

#[test]
fn f0f94cd_cli_warning_says_the_run_started_from_the_bootloader() {
    let w = warning("from-boot.mencrypt");
    assert_says(&w, "started from the bootloader");
}

#[test]
fn f0f94cd_cli_warning_names_the_firmware_and_the_date_of_the_run() {
    let w = warning("when.mencrypt");
    assert_says(&w, "2.0.7");
    assert_says(&w, "2026-12-02");
}

#[test]
fn f0f94cd_cli_warning_says_a_start_from_the_application_is_not_yet_verified() {
    let w = warning("from-app.mencrypt");
    assert_says(&w, "a start from the application");
    assert_says(&w, "not yet verified on a real meter");
}

#[test]
fn f0f94cd_cli_warning_says_a_retry_after_a_failed_run_is_not_yet_verified() {
    let w = warning("retry-unverified.mencrypt");
    assert_says(&w, "a retry after a failed run");
    assert_says(&w, "not yet verified on a real meter");
}

#[test]
fn f0f94cd_cli_warning_keeps_no_write_below_0x4000() {
    let w = warning("below-4000.mencrypt");
    assert_says(&w, "open-powerz never sends a write below 0x4000");
}

#[test]
fn f0f94cd_cli_warning_says_how_to_retry() {
    let w = warning("how-retry.mencrypt");
    assert_says(&w, "hold back while plugging");
    assert_says(&w, "run the command again");
}

// ---------------------------------------------------------------- AC-0F94CD.4

/// Short and long help of `firmware flash --experimental-old-bootloader`.
fn flag_help() -> String {
    let cmd = Cli::command();
    let flash = cmd
        .find_subcommand("firmware")
        .and_then(|f| f.find_subcommand("flash"))
        .expect("a `firmware flash` subcommand");
    let arg = flash
        .get_arguments()
        .find(|a| a.get_long() == Some("experimental-old-bootloader"))
        .expect("an --experimental-old-bootloader argument");
    let short = arg.get_help().map(|h| h.to_string()).unwrap_or_default();
    let long = arg
        .get_long_help()
        .map(|h| h.to_string())
        .unwrap_or_default();
    plain(&format!("{short} {long}"))
}

#[test]
fn f0f94cd_flag_help_says_tested_on_one_real_meter_with_bootloader_2_1() {
    let h = flag_help();
    assert!(h.contains(TESTED), "{h}");
}

#[test]
fn f0f94cd_flag_help_says_from_the_bootloader() {
    let h = flag_help();
    assert!(h.contains("from the bootloader"), "{h}");
}

#[test]
fn f0f94cd_flag_help_no_longer_says_tested_only_in_simulation() {
    let h = flag_help();
    assert!(!h.contains(STALE), "{h}");
}

#[test]
fn f0f94cd_flag_help_still_says_experimental() {
    let h = flag_help();
    assert!(h.contains("experimental"), "{h}");
}

// ------------------------------------------------- PR #24 review (FR 0F94CD)

#[test]
fn f0f94cd_review_flag_help_names_both_open_questions() {
    let h = flag_help();
    assert!(
        h.contains(
            "a retry after a failed run and a start from the application are not yet verified"
        ),
        "{h}"
    );
}
