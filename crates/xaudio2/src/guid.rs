//! Interface identifiers (Microsoft's `xaudio2.h` and `unknwn.h`), as the
//! 16 bytes a `GUID` has in memory.

pub type Guid = [u8; 16];

/// A GUID from its text fields.
pub const fn of(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Guid {
    let a = d1.to_le_bytes();
    let b = d2.to_le_bytes();
    let c = d3.to_le_bytes();
    [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d4[0], d4[1], d4[2], d4[3], d4[4], d4[5], d4[6], d4[7]]
}

pub const IID_IUNKNOWN: Guid = of(0, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
/// IXAudio2, version 2.9.
pub const IID_IXAUDIO2: Guid = of(0x2B02_E3CF, 0x2E0B, 0x4EC3, [0xBE, 0x45, 0x1B, 0x2A, 0x3F, 0xE7, 0x21, 0x0D]);
/// IXAudio2Extension (2.9).
pub const IID_IXAUDIO2_EXTENSION: Guid =
    of(0x84AC_29BB, 0xD619, 0x44D2, [0xB1, 0x97, 0xE4, 0xAC, 0xF7, 0xDF, 0x3E, 0xD6]);

/// `KSDATAFORMAT_SUBTYPE_*` for a `WAVE_FORMAT_*` tag.
pub const fn subtype(tag: u16) -> Guid {
    of(tag as u32, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71])
}
