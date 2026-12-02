//! FR 0F94CE, AC .4: `powerz --transport sim --trace firmware flash` prints
//! each 4080-byte payload block as one short line (its first 64 bytes and
//! `… (+4016 bytes)`), while CONNECT, HEAD, the 68-byte descriptor and every
//! reply stay whole.
//!
//! Every run uses `--transport sim` on the fake sim clock; no real meter.

#[path = "../../powerz-protocol/tests/support/fw_container.rs"]
mod fw_container;

use std::path::PathBuf;
use std::time::Duration;

use assert_cmd::Command;
use fw_container::*;

/// Simulator knobs cleared before the run.
const ENV_KNOBS: [&str; 8] = [
    "POWERZ_SIM_CLOCK",
    "POWERZ_SIM_FAULT",
    "POWERZ_SIM_CTRL_C_AFTER",
    "POWERZ_SIM_HEAD",
    "POWERZ_SIM_APP_VERSION",
    "POWERZ_SIM_MODE",
    "POWERZ_SIM_FLASH_FAULT",
    "POWERZ_SIM_REPLUG_AFTER",
];

/// 3 whole blocks plus a remainder.
const P: usize = 3 * 4080 + 100;

/// One parsed trace line.
struct Line {
    marker: char,
    len: usize,
    hex: Vec<String>,
    /// `Some(M)` when the line ends with `… (+M bytes)`.
    left_out: Option<usize>,
    raw: String,
}

/// Lines of the form `<marker> [<len>] …`; other stderr lines are skipped.
fn trace(stderr: &str) -> Vec<Line> {
    stderr
        .lines()
        .filter_map(|l| {
            let mut t = l.split(' ');
            let marker = t.next()?;
            if !matches!(marker, ">" | "<" | "x") {
                return None;
            }
            let len: usize = t
                .next()?
                .strip_prefix('[')?
                .strip_suffix(']')?
                .parse()
                .ok()?;
            let mut rest: Vec<&str> = t.collect();
            let mut left_out = None;
            if let [.., "…", more, "bytes)"] = rest.as_slice() {
                left_out = Some(
                    more.strip_prefix("(+")
                        .and_then(|m| m.parse().ok())
                        .unwrap_or_else(|| panic!("bad omission note: {l}")),
                );
                rest.truncate(rest.len() - 3);
            }
            for b in &rest {
                assert!(
                    b.len() == 2 && b.chars().all(|c| c.is_ascii_hexdigit()),
                    "hex byte expected, got {b:?}: {l}"
                );
            }
            Some(Line {
                marker: marker.chars().next()?,
                len,
                hex: rest.iter().map(|s| s.to_string()).collect(),
                left_out,
                raw: l.to_owned(),
            })
        })
        .collect()
}

fn flash_trace() -> Vec<Line> {
    let payload: Vec<u8> = (0..P).map(|i| (i * 29 + 3) as u8).collect();
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("0f94ce-flash-trace");
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let file = dir.join("trace.mencrypt");
    std::fs::write(
        &file,
        ContainerBuilder::new().payload_sized(&payload).build(),
    )
    .expect("write container");

    let mut c = Command::cargo_bin("powerz").expect("powerz binary is built");
    for k in ENV_KNOBS {
        c.env_remove(k);
    }
    c.env("POWERZ_SIM_CLOCK", "fake")
        .timeout(Duration::from_secs(60))
        .args(["--transport", "sim", "--trace", "firmware", "flash"])
        .arg(&file)
        .arg("--i-understand");
    let out = c.assert().success().get_output().clone();
    trace(&String::from_utf8_lossy(&out.stderr))
}

/// The type byte (extend bit dropped) of a traced line.
fn ty(l: &Line) -> Option<u8> {
    l.hex
        .first()
        .and_then(|b| u8::from_str_radix(b, 16).ok())
        .map(|b| b & 0x7F)
}

#[test]
fn f94ce_each_payload_block_is_one_line_of_64_bytes_and_the_note() {
    let lines = flash_trace();
    let blocks: Vec<&Line> = lines
        .iter()
        .filter(|l| l.marker == '>' && l.len == 4080)
        .collect();
    assert!(blocks.len() >= 3, "the payload blocks are traced");
    for b in blocks {
        assert_eq!(b.hex.len(), 64, "64 bytes of hex kept: {}", b.raw);
        assert_eq!(b.left_out, Some(4016), "`… (+4016 bytes)`: {}", b.raw);
        assert!(b.raw.ends_with(" … (+4016 bytes)"), "{}", b.raw);
    }
}

#[test]
fn f94ce_connect_head_the_descriptor_and_every_reply_are_whole() {
    let lines = flash_trace();
    for l in lines.iter().filter(|l| l.len <= 512) {
        assert_eq!(l.left_out, None, "not cut: {}", l.raw);
        assert_eq!(l.hex.len(), l.len, "printed whole: {}", l.raw);
    }
    let sent = |t: u8| {
        lines
            .iter()
            .filter(move |l| l.marker == '>' && ty(l) == Some(t))
    };
    assert!(sent(0x02).count() >= 1, "CONNECT traced");
    assert!(sent(0x40).count() >= 1, "HEAD traced");
    let descriptors: Vec<&Line> = sent(0x42).collect();
    assert!(!descriptors.is_empty(), "the descriptor traced");
    for d in descriptors {
        assert_eq!(d.len, 68, "{}", d.raw);
        assert_eq!(d.hex.len(), 68, "the descriptor whole: {}", d.raw);
    }
    let replies: Vec<&Line> = lines.iter().filter(|l| l.marker == '<').collect();
    assert!(!replies.is_empty(), "replies traced");
    for r in replies {
        assert_eq!(r.left_out, None, "a reply is never cut: {}", r.raw);
        assert_eq!(r.hex.len(), r.len, "a reply whole: {}", r.raw);
    }
}
