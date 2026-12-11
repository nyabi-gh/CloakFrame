#![no_main]

use cloakframe_engine::photo::{
    decode::exif_orientation,
    metadata::{MetadataPolicy, extract_allowlisted},
};
use libfuzzer_sys::fuzz_target;

fn word(bytes: &[u8]) -> u16 {
    u16::from_le_bytes(bytes[..2].try_into().unwrap())
}

fn offset(bytes: &[u8]) -> usize {
    u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize
}

fn directory(block: &[u8], at: usize) -> impl Iterator<Item = &[u8]> {
    assert!((8..block.len()).contains(&at));
    let start = at + 2;
    let end = start + usize::from(word(&block[at..])) * 12;
    assert_eq!(offset(&block[end..]), 0, "unexpected next IFD");
    block[start..end].chunks_exact(12)
}

fuzz_target!(|bytes: &[u8]| {
    assert!((1..=8).contains(&exif_orientation(bytes)));
    for gps in [false, true] {
        let Some(block) = extract_allowlisted(bytes, MetadataPolicy::Allowlist { gps }) else {
            continue;
        };
        assert!(block.len() <= 65_527);
        assert_eq!(exif_orientation(&block), 1);
        assert_eq!(&block[..4], b"II*\0");
        for entry in directory(&block, offset(&block[4..])) {
            match word(entry) {
                0x8769 => {
                    for field in directory(&block, offset(&entry[8..])) {
                        assert!(!matches!(
                            word(field),
                            0x927C | 0x9286 | 0xA420 | 0xA430 | 0xA431 | 0xA435
                        ));
                    }
                }
                0x8825 => {
                    assert!(gps, "GPS IFD was preserved without consent");
                    assert!(directory(&block, offset(&entry[8..])).count() > 0);
                }
                tag => assert!(!matches!(
                    tag,
                    0x0111 | 0x0117 | 0x0131 | 0x013B | 0x0201 | 0x0202 | 0x8298 | 0xC62F
                )),
            }
        }
    }
});
