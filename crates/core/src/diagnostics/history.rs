//! On relaunch the files are input. Only recover complete, known events,
//! including the fixed identifiers emitted by older sideloaded versions.
use std::{fs::File, io::Read, path::Path};

pub(super) fn read(path: &Path, mut remember: impl FnMut(String)) {
    let Ok(file) = File::open(path) else { return };
    let limit = super::LIMIT + 256;
    let mut bytes = Vec::new();
    if file.take(limit + 1).read_to_end(&mut bytes).is_err() || bytes.len() as u64 > limit {
        return;
    }
    for raw in bytes.split(|&b| b == b'\n') {
        if raw.len() <= 256
            && let Ok(line) = std::str::from_utf8(raw)
            && valid(line.trim_end_matches('\r'))
        {
            remember(format!("{}\n", line.trim_end_matches('\r')));
        }
    }
}

fn valid(line: &str) -> bool {
    let mut parts = line.split("  ");
    let (Some(stamp), Some(area), Some(event), Some(value), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return false;
    };
    const FORMAT: &[u8] = b"0000-00-00T00:00:00.000Z";
    stamp.len() == FORMAT.len()
        && stamp.bytes().zip(FORMAT).all(|(actual, &expected)| {
            if expected == b'0' {
                actual.is_ascii_digit()
            } else {
                actual == expected
            }
        })
        && super::schema::field(area, event).is_some()
        && ((digits(value) && value.parse::<u64>().is_ok())
            || (area == "app" && event == "started" && version(value)))
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn version(value: &str) -> bool {
    let Some((release, build)) = value.strip_suffix(')').and_then(|v| v.split_once(" (")) else {
        return false;
    };
    release.split('.').count() == 3
        && release.split('.').all(digits)
        && (build == "development"
            || build
                .strip_prefix("build ")
                .is_some_and(|v| v.split('.').all(digits)))
}
