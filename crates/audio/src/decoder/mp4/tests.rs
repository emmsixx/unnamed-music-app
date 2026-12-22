use super::*;

fn atom(name: &[u8; 4], contents: &[u8]) -> Vec<u8> {
    let size = u32::try_from(contents.len() + 8).unwrap().to_be_bytes();
    [&size[..], name, contents].concat()
}

fn nested(entry: &[u8]) -> Vec<u8> {
    PATH.iter().rev().fold(entry.to_vec(), |body, name| {
        let siblings = [atom(b"free", b"elst"), atom(name, &body)];
        siblings.concat()
    })
}

const ENTRY: [u8; 20] = [
    0, 0, 0, 0, // version, flags
    0, 0, 0, 1, // count
    0, 0, 0x20, 0x7d, // 8317 ticks
    0, 0, 4, 0, // 1024 samples
    0, 1, 0, 0, // normal speed
];

#[test]
fn headers_split_anywhere_and_edits_after_large_media() {
    let bytes = nested(&ENTRY);
    for split in 1..=bytes.len() {
        let result = OnceLock::new();
        let mut p = Probe::new(&result, None);
        for chunk in bytes.chunks(split) {
            if p.read(chunk).is_none() {
                break;
            }
        }
        assert_eq!(
            result.into_inner(),
            Some(Edit {
                start: 1024,
                duration: 8317
            })
        );
    }

    let end = (1u64 << 34) + 560;
    let result = OnceLock::new();
    let mut p = Probe::new(&result, Some(end + bytes.len() as u64));
    p.read(b"\0\0\0\x01mdat").unwrap();
    p.read(&end.to_be_bytes()).unwrap();
    // Even an entire plausible edit list inside media data is irrelevant.
    p.read(&bytes).unwrap();
    assert!(result.get().is_none());
    p.position = end;
    assert_eq!(p.read(&bytes), None);
    assert_eq!(result.into_inner(), Edit::parse(&ENTRY));
}

#[test]
fn invalid_or_missing_box_boundaries_do_not_supply_an_edit() {
    let valid = nested(&ENTRY);
    for bad in [
        atom(b"mdat", &valid),
        atom(b"moov", &valid[24..39]),
        [b"\0\0\0\x06free".to_vec(), valid.clone()].concat(),
        [b"\0\0\0\0mdat".to_vec(), valid.clone()].concat(),
        [
            b"\0\0\0\x01moov".to_vec(),
            u64::MAX.to_be_bytes().to_vec(),
            valid.clone(),
        ]
        .concat(),
        valid[..valid.len() - 1].to_vec(),
    ] {
        let result = OnceLock::new();
        let mut p = Probe::new(&result, Some(bad.len() as u64));
        p.read(&bad);
        assert!(result.get().is_none());
    }

    let result = OnceLock::new();
    let mut p = Probe::new(&result, None);
    p.read(&valid[..14]).unwrap();
    p.position += 1;
    assert_eq!(p.read(&valid[15..]), None);
    assert!(result.get().is_none());
}

#[test]
fn accept_only_a_single_positive_edit_and_normal_rate() {
    for (offset, value) in [
        (0, 2),
        (1, 1),
        (7, 2),
        (12, 0xff),
        (14, 0),
        (17, 2),
        (19, 1),
    ] {
        let mut bad = ENTRY;
        bad[offset] = value;
        assert_eq!(Edit::parse(&bad), None);
    }
    let mut version_one = [0u8; 28];
    version_one[0] = 1;
    version_one[7] = 1;
    version_one[8..16].copy_from_slice(&5_000_000_000u64.to_be_bytes());
    version_one[16..24].copy_from_slice(&2112u64.to_be_bytes());
    version_one[25] = 1;
    assert_eq!(
        Edit::parse(&version_one),
        Some(Edit {
            duration: 5_000_000_000,
            start: 2112
        })
    );
    version_one[16..24].fill(0xff);
    assert_eq!(Edit::parse(&version_one), None);
}

#[test]
fn keep_sample_precision_only_when_both_durations_agree() {
    let edit = Edit::parse(&ENTRY).unwrap();
    assert_eq!(edit.frames(367804, 44100, 1000, 8318), Some((1024, 366780)));
    assert_eq!(edit.frames(400240, 48000, 1000, 8317), Some((1024, 399216)));
    assert_eq!(edit.frames(400240, 48000, 1000, 8316), None);
    assert_eq!(edit.frames(400288, 48000, 1000, 8318), None);
    assert_eq!(edit.frames(512, 44100, 1000, 8317), None);
    assert_eq!(edit.frames(u64::MAX, 44100, u32::MAX, u64::MAX), None);
}
