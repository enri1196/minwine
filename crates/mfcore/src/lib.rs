//! mfplat.dll's pure logic (M11, D1002). The values are the Windows SDK's
//! (`mferror.h`, `mfapi.h`, `mfobjects.h`); the rules marked "inferred"
//! are not observed on Windows yet.

#![no_std]
#![forbid(unsafe_code)]

pub mod engine;

/// A GUID in its in-memory byte order.
pub type Guid = [u8; 16];

/// The in-memory bytes of `{d1-d2-d3-d4}`.
pub const fn guid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Guid {
    let a = d1.to_le_bytes();
    let b = d2.to_le_bytes();
    let c = d3.to_le_bytes();
    [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d4[0], d4[1], d4[2], d4[3], d4[4], d4[5], d4[6], d4[7]]
}

/// HRESULTs (`winerror.h`, `mferror.h`).
pub mod hr {
    pub const S_OK: u32 = 0;
    pub const S_FALSE: u32 = 1;
    pub const E_NOTIMPL: u32 = 0x8000_4001;
    pub const E_NOINTERFACE: u32 = 0x8000_4002;
    pub const E_POINTER: u32 = 0x8000_4003;
    pub const E_FAIL: u32 = 0x8000_4005;
    pub const E_HANDLE: u32 = 0x8007_0006;
    pub const E_OUTOFMEMORY: u32 = 0x8007_000E;
    pub const E_INVALIDARG: u32 = 0x8007_0057;
    /// `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)`.
    pub const E_NOT_SUFFICIENT_BUFFER: u32 = 0x8007_007A;
    pub const CLASS_E_NOAGGREGATION: u32 = 0x8004_0110;
    pub const CLASS_E_CLASSNOTAVAILABLE: u32 = 0x8004_0111;
    pub const MF_E_BUFFERTOOSMALL: u32 = 0xC00D_36B1;
    pub const MF_E_INVALIDMEDIATYPE: u32 = 0xC00D_36B4;
    pub const MF_E_UNSUPPORTED_REPRESENTATION: u32 = 0xC00D_36B7;
    pub const MF_E_INVALIDTYPE: u32 = 0xC00D_36BD;
    pub const MF_E_UNSUPPORTED_BYTESTREAM_TYPE: u32 = 0xC00D_36C4;
    pub const MF_E_BAD_STARTUP_VERSION: u32 = 0xC00D_36E3;
    pub const MF_E_ATTRIBUTENOTFOUND: u32 = 0xC00D_36E6;
    pub const MF_E_DXGI_DEVICE_NOT_INITIALIZED: u32 = 0x8004_1000;
    pub const MF_E_DXGI_NEW_VIDEO_DEVICE: u32 = 0x8004_1001;
    pub const MF_E_DXGI_VIDEO_DEVICE_LOCKED: u32 = 0x8004_1002;
    pub const MF_E_NO_MORE_TYPES: u32 = 0xC00D_36B9;
    pub const MF_E_UNSUPPORTED_SERVICE: u32 = 0xC00D_36BA;
    pub const MF_E_INVALIDREQUEST: u32 = 0xC00D_36B2;
    pub const MF_E_INVALIDSTREAMNUMBER: u32 = 0xC00D_36B3;
    pub const MF_E_NOTACCEPTING: u32 = 0xC00D_36B5;
    pub const MF_E_UNSUPPORTED_TIME_FORMAT: u32 = 0xC00D_36C5;
    pub const MF_E_UNSUPPORTED_RATE: u32 = 0xC00D_36D0;
    pub const MF_E_SHUTDOWN: u32 = 0xC00D_3E85;
    pub const MF_E_TRANSFORM_TYPE_NOT_SET: u32 = 0xC00D_6D60;
    pub const MF_E_TRANSFORM_NEED_MORE_INPUT: u32 = 0xC00D_6D72;
}

/// Interface IDs and attribute keys.
pub mod ids {
    use super::{Guid, guid};
    pub const IID_IUNKNOWN: Guid = guid(0, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    pub const IID_IMFATTRIBUTES: Guid =
        guid(0x2cd2d921, 0xc447, 0x44a7, [0xa1, 0x3c, 0x4a, 0xda, 0xbf, 0xc2, 0x47, 0xe3]);
    pub const IID_IMFMEDIATYPE: Guid =
        guid(0x44ae0fa8, 0xea31, 0x4109, [0x8d, 0x2e, 0x4c, 0xae, 0x49, 0x97, 0xc5, 0x55]);
    pub const IID_IMFAUDIOMEDIATYPE: Guid =
        guid(0x26a0adc3, 0xce26, 0x4672, [0x93, 0x04, 0x69, 0x55, 0x2e, 0xdd, 0x3f, 0xaf]);
    pub const IID_IMFDXGIDEVICEMANAGER: Guid =
        guid(0xeb533d5d, 0x2db6, 0x40f8, [0x97, 0xa9, 0x49, 0x46, 0x92, 0x01, 0x4f, 0x07]);
    pub const IID_IMFASYNCRESULT: Guid =
        guid(0xac6b7889, 0x0740, 0x4d51, [0x86, 0x19, 0x90, 0x59, 0x94, 0xa5, 0x5c, 0xc6]);
    pub const IID_ID3D11DEVICE: Guid =
        guid(0xdb6f6ddb, 0xac77, 0x4e88, [0x82, 0x53, 0x81, 0x9d, 0xf9, 0xbb, 0xf1, 0x40]);
    pub const MF_MT_MAJOR_TYPE: Guid =
        guid(0x48eba18e, 0xf8c9, 0x4687, [0xbf, 0x11, 0x0a, 0x74, 0xc9, 0xf9, 0x6a, 0x8f]);
    pub const MF_MT_SUBTYPE: Guid = guid(0xf7e34c9a, 0x42e8, 0x4714, [0xb7, 0x4b, 0xcb, 0x29, 0xd7, 0x2c, 0x35, 0xe5]);
    pub const MF_MT_COMPRESSED: Guid =
        guid(0x3afd0cee, 0x18f2, 0x4ba5, [0xa1, 0x10, 0x8b, 0xea, 0x50, 0x2e, 0x1f, 0x92]);
    pub const MF_MT_ALL_SAMPLES_INDEPENDENT: Guid =
        guid(0xc9173739, 0x5e56, 0x461c, [0xb7, 0x13, 0x46, 0xfb, 0x99, 0x5c, 0xb9, 0x5f]);
    pub const MF_MT_AUDIO_PREFER_WAVEFORMATEX: Guid =
        guid(0xa901aaba, 0xe037, 0x458a, [0xbd, 0xf6, 0x54, 0x5b, 0xe2, 0x07, 0x40, 0x42]);
    pub const MF_MT_USER_DATA: Guid =
        guid(0xb6bc765f, 0x4c3b, 0x40a4, [0xbd, 0x51, 0x25, 0x35, 0xb6, 0x6f, 0xe0, 0x9d]);

    // The source reader's (D1005), from the SDK's `mfapi.h`, `mfidl.h`,
    // `mfreadwrite.h` and `mfobjects.h`.
    pub const IID_IMFSOURCEREADER: Guid =
        guid(0x70ae66f2, 0xc809, 0x4e4f, [0x89, 0x15, 0xbd, 0xcb, 0x40, 0x6b, 0x79, 0x93]);
    pub const IID_IMFSOURCEREADERCALLBACK: Guid =
        guid(0xdeec8d99, 0xfa1d, 0x4d82, [0x84, 0xc2, 0x2c, 0x89, 0x69, 0x94, 0x48, 0x67]);
    pub const MF_MT_FRAME_SIZE: Guid =
        guid(0x1652c33d, 0xd6b2, 0x4012, [0xb8, 0x34, 0x72, 0x03, 0x08, 0x49, 0xa3, 0x7d]);
    pub const MF_MT_FRAME_RATE: Guid =
        guid(0xc459a2e8, 0x3d2c, 0x4e44, [0xb1, 0x32, 0xfe, 0xe5, 0x15, 0x6c, 0x7b, 0xb0]);
    pub const MF_MT_PIXEL_ASPECT_RATIO: Guid =
        guid(0xc6376a1e, 0x8d0a, 0x4027, [0xbe, 0x45, 0x6d, 0x9a, 0x0a, 0xd3, 0x9b, 0xb6]);
    pub const MF_MT_INTERLACE_MODE: Guid =
        guid(0xe2724bb8, 0xe676, 0x4806, [0xb4, 0xb2, 0xa8, 0xd6, 0xef, 0xb4, 0x4c, 0xcd]);
    pub const MF_MT_AVG_BITRATE: Guid =
        guid(0x20332624, 0xfb0d, 0x4d9e, [0xbd, 0x0d, 0xcb, 0xf6, 0x78, 0x6c, 0x10, 0x2e]);
    pub const MF_MT_DEFAULT_STRIDE: Guid =
        guid(0x644b4e48, 0x1e02, 0x4516, [0xb0, 0xeb, 0xc0, 0x1c, 0xa9, 0xd4, 0x9a, 0xc6]);
    pub const MF_MT_SAMPLE_SIZE: Guid =
        guid(0xdad3ab78, 0x1990, 0x408b, [0xbc, 0xe2, 0xeb, 0xa6, 0x73, 0xda, 0xcc, 0x10]);
    pub const MF_MT_FIXED_SIZE_SAMPLES: Guid =
        guid(0xb8ebefaf, 0xb718, 0x4e04, [0xb0, 0xa9, 0x11, 0x67, 0x75, 0xe3, 0x32, 0x1b]);
    pub const MF_MT_AUDIO_NUM_CHANNELS: Guid =
        guid(0x37e48bf5, 0x645e, 0x4c5b, [0x89, 0xde, 0xad, 0xa9, 0xe2, 0x9b, 0x69, 0x6a]);
    pub const MF_MT_AUDIO_SAMPLES_PER_SECOND: Guid =
        guid(0x5faeeae7, 0x0290, 0x4c31, [0x9e, 0x8a, 0xc5, 0x34, 0xf6, 0x8d, 0x9d, 0xba]);
    pub const MF_MT_AUDIO_AVG_BYTES_PER_SECOND: Guid =
        guid(0x1aab75c8, 0xcfef, 0x451c, [0xab, 0x95, 0xac, 0x03, 0x4b, 0x8e, 0x17, 0x31]);
    pub const MF_MT_AUDIO_CHANNEL_MASK: Guid =
        guid(0x55fb5765, 0x644a, 0x4caf, [0x84, 0x79, 0x93, 0x89, 0x83, 0xbb, 0x15, 0x88]);
    pub const MF_MT_AUDIO_BLOCK_ALIGNMENT: Guid =
        guid(0x322de230, 0x9eeb, 0x43bd, [0xab, 0x7a, 0xff, 0x41, 0x22, 0x51, 0x54, 0x1d]);
    pub const MF_MT_AUDIO_BITS_PER_SAMPLE: Guid =
        guid(0xf2deb57f, 0x40fa, 0x4764, [0xaa, 0x33, 0xed, 0x4f, 0x2d, 0x1f, 0xf6, 0x69]);
    pub const MF_PD_DURATION: Guid = guid(0x6c990d33, 0xbb8e, 0x477a, [0x85, 0x98, 0x0d, 0x5d, 0x96, 0xfc, 0xd8, 0x8a]);
    pub const MF_SOURCE_READER_ASYNC_CALLBACK: Guid =
        guid(0x1e3dbeac, 0xbb43, 0x4c35, [0xb5, 0x07, 0xcd, 0x64, 0x44, 0x64, 0xc9, 0x65]);
    pub const MF_SOURCE_READER_D3D_MANAGER: Guid =
        guid(0xec822da2, 0xe1e9, 0x4b29, [0xa0, 0xd8, 0x56, 0x3c, 0x71, 0x9f, 0x52, 0x69]);
    pub const MF_SOURCE_READER_MEDIASOURCE_CHARACTERISTICS: Guid =
        guid(0x6d23f5c8, 0xc5d7, 0x4a9b, [0x99, 0x71, 0x5d, 0x11, 0xf8, 0xbc, 0xa8, 0x80]);
    pub const MFMEDIATYPE_VIDEO: Guid = subtype(0x7364_6976);
    pub const MFMEDIATYPE_AUDIO: Guid = subtype(0x7364_7561);

    // The WMA decoder's (D1602), from the SDK's `mftransform.h` and
    // `wmcodecdsp.h`.
    pub const IID_IMFTRANSFORM: Guid =
        guid(0xbf94c121, 0x5b05, 0x4e6f, [0x80, 0x00, 0xba, 0x59, 0x89, 0x61, 0x41, 0x4d]);
    pub const CLSID_CWMADECMEDIAOBJECT: Guid =
        guid(0x2eeb4adf, 0x4578, 0x4d10, [0xbc, 0xa7, 0xbb, 0x95, 0x5f, 0x56, 0x32, 0x0a]);
    /// `MFAudioFormat_PCM`, `MFAudioFormat_Float`, `MFAudioFormat_WMAudioV8`
    /// and `MFAudioFormat_WMAudioV9`.
    pub const MFAUDIOFORMAT_PCM: Guid = subtype(1);
    pub const MFAUDIOFORMAT_FLOAT: Guid = subtype(3);
    pub const MFAUDIOFORMAT_WMAUDIOV8: Guid = subtype(super::wma::WMAUDIO2 as u32);
    pub const MFAUDIOFORMAT_WMAUDIOV9: Guid = subtype(super::wma::WMAUDIO3 as u32);

    /// A media subtype of the FOURCC or format tag `tag`:
    /// `{tag-0000-0010-8000-00AA00389B71}`.
    pub const fn subtype(tag: u32) -> Guid {
        guid(tag, 0, 0x10, [0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71])
    }
}

/// `MF_VERSION` of the Windows 7 and later SDKs, and of Vista's.
pub const MF_VERSION: u32 = 0x0002_0070;
pub const MF_VERSION_VISTA: u32 = 0x0001_0070;

/// MFStartup's answer to `version` (its flags are not checked): any
/// version whose high word, the SDK version, is at most `MF_VERSION`'s
/// (D1006: native run 50536350875 accepts 0, 0x10000, 0x20000, 0x20071,
/// 0x20170 and refuses 0x30070 and 0xFFFFFFFF; the cut at the high word is
/// inferred from those).
pub fn startup(version: u32) -> u32 {
    if version >> 16 <= MF_VERSION >> 16 { hr::S_OK } else { hr::MF_E_BAD_STARTUP_VERSION }
}

/// `MFllMulDiv(a, b, c, d)` (D1006, native run 50536350875): `a * b + d`
/// in 128 bits, its magnitude divided by `c`'s (truncated), that quotient
/// taken as 64 bits and negated when the signs differ, so a quotient of
/// 2^63 up to 2^64 - 1 wraps. A quotient of 2^64 or more gives `i64::MIN`
/// (one observation). Division by zero gives `i64::MAX`, or `i64::MIN` when
/// `a * b + d` is negative.
pub fn ll_mul_div(a: i64, b: i64, c: i64, d: i64) -> i64 {
    let n = i128::from(a) * i128::from(b) + i128::from(d);
    if c == 0 {
        return if n < 0 { i64::MIN } else { i64::MAX };
    }
    let q = n.unsigned_abs() / u128::from(c.unsigned_abs());
    let Ok(q) = u64::try_from(q) else { return i64::MIN };
    let q = q as i64;
    if (n < 0) != (c < 0) { q.wrapping_neg() } else { q }
}

/// `FOURCC` of four ASCII bytes.
pub const fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*s)
}

/// MFGetStrideForBitmapInfoHeader's stride for `format` (a FOURCC or a
/// D3DFORMAT) `width` pixels wide (D1006, native run 50536350875): the
/// row's bytes, padded to 4 for the RGB and packed 4:2:2 formats, negative
/// (bottom-up) for the D3DFORMATs, in 32 bits that wrap; `None`
/// (MF_E_INVALIDMEDIATYPE) for width 0, a format without an entry, or a
/// row past 32 bits. The planar 8-bit formats and MJPG also refuse a width
/// of 2^30 that fits 32 bits: modelled as a row whose four times overflows
/// (inferred; only 1920 and 2^30 were observed).
pub fn stride(format: u32, width: u32) -> Option<i32> {
    // (bits per pixel, padded to 4, bottom-up, strict)
    let (bits, pad, up, strict): (u64, bool, bool, bool) = match format {
        20 => (24, true, true, false),
        21 | 22 | 31 | 32 | 35 => (32, true, true, false),
        23..=26 | 51 => (16, true, true, false),
        28 | 41 | 50 => (8, true, true, false),
        36 => (64, true, true, false),
        80 | 81 => (16, true, false, false),
        f if f == fourcc(b"YUY2") || f == fourcc(b"UYVY") || f == fourcc(b"YVYU") => (16, true, false, false),
        f if f == fourcc(b"P010") || f == fourcc(b"P016") => (16, false, false, false),
        f if f == fourcc(b"AYUV") || f == fourcc(b"Y410") || f == fourcc(b"Y210") => (32, false, false, false),
        f if f == fourcc(b"Y41P") => (12, false, false, false),
        f if f == fourcc(b"MJPG") => (24, false, false, true),
        f if f == fourcc(b"NV12")
            || f == fourcc(b"NV11")
            || f == fourcc(b"YV12")
            || f == fourcc(b"I420")
            || f == fourcc(b"IYUV") =>
        {
            (8, false, false, true)
        }
        _ => return None,
    };
    if width == 0 {
        return None;
    }
    let mut row = u64::from(width) * bits / 8;
    if pad {
        row = row.div_ceil(4) * 4;
    }
    if row > u64::from(u32::MAX) || (strict && row * 4 > u64::from(u32::MAX)) {
        return None;
    }
    let s = row as u32 as i32;
    Some(if up { s.wrapping_neg() } else { s })
}

/// An attribute's value, its strings and blobs borrowed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value<'a> {
    U32(u32),
    U64(u64),
    F64(f64),
    Guid(Guid),
    Str(&'a [u16]),
    Blob(&'a [u8]),
    Unknown(u64),
}

/// `MF_ATTRIBUTE_TYPE`, the PROPVARIANT type of each kind.
pub mod vt {
    pub const UINT32: u16 = 19;
    pub const UINT64: u16 = 21;
    pub const DOUBLE: u16 = 5;
    pub const GUID: u16 = 72;
    pub const STRING: u16 = 31;
    pub const BLOB: u16 = 0x1011;
    pub const IUNKNOWN: u16 = 13;
}

impl Value<'_> {
    /// The value's `MF_ATTRIBUTE_TYPE`.
    pub fn vt(&self) -> u16 {
        match self {
            Value::U32(_) => vt::UINT32,
            Value::U64(_) => vt::UINT64,
            Value::F64(_) => vt::DOUBLE,
            Value::Guid(_) => vt::GUID,
            Value::Str(_) => vt::STRING,
            Value::Blob(_) => vt::BLOB,
            Value::Unknown(_) => vt::IUNKNOWN,
        }
    }

    /// Equal as IMFAttributes::CompareItem compares: same type and value;
    /// interfaces by pointer (inferred). Doubles compare bit for bit.
    pub fn same(&self, other: &Value<'_>) -> bool {
        match (self, other) {
            (Value::F64(a), Value::F64(b)) => a.to_bits() == b.to_bits(),
            _ => self == other,
        }
    }
}

/// `MF_ATTRIBUTES_MATCH_TYPE`.
pub mod match_type {
    pub const OUR_ITEMS: u32 = 0;
    pub const THEIR_ITEMS: u32 = 1;
    pub const ALL_ITEMS: u32 = 2;
    pub const INTERSECTION: u32 = 3;
    pub const SMALLER: u32 = 4;
}

/// IMFAttributes::Compare over two stores, given each one's count and a
/// lookup of the other side: `ours_in_theirs` is true when every item of
/// ours is equal in theirs, and so on. `None` for an unknown match type.
pub fn compare(
    kind: u32,
    ours: usize,
    theirs: usize,
    ours_in_theirs: bool,
    theirs_in_ours: bool,
    common_equal: bool,
) -> Option<bool> {
    Some(match kind {
        match_type::OUR_ITEMS => ours_in_theirs,
        match_type::THEIR_ITEMS => theirs_in_ours,
        match_type::ALL_ITEMS => ours == theirs && ours_in_theirs,
        match_type::INTERSECTION => common_equal,
        match_type::SMALLER => {
            if ours <= theirs {
                ours_in_theirs
            } else {
                theirs_in_ours
            }
        }
        _ => return None,
    })
}

/// IMFMediaType::IsEqual's flags (`MF_MEDIATYPE_EQUAL_*`).
pub mod equal {
    pub const MAJOR_TYPES: u32 = 1;
    pub const FORMAT_TYPES: u32 = 2;
    pub const FORMAT_DATA: u32 = 4;
    pub const FORMAT_USER_DATA: u32 = 8;
}

/// MFCopyImage's rows: each `(dst offset, src offset)` of `lines` rows,
/// the strides signed (a bottom-up image has a negative one).
pub fn rows(dst_stride: i32, src_stride: i32, lines: u32) -> impl Iterator<Item = (i64, i64)> {
    (0..i64::from(lines)).map(move |i| (i * i64::from(dst_stride), i * i64::from(src_stride)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wma_formats() {
        let v2 = wma::Format {
            tag: wma::WMAUDIO2,
            channels: 2,
            rate: 44_100,
            bytes_per_second: 12_000,
            block_align: 2230,
            bits: 16,
        };
        assert!(wma::decodes(&v2));
        assert!(!wma::decodes(&wma::Format { channels: 3, ..v2 }));
        assert!(!wma::decodes(&wma::Format { channels: 0, ..v2 }));
        assert!(!wma::decodes(&wma::Format { rate: 96_000, ..v2 }));
        assert!(!wma::decodes(&wma::Format { block_align: 0, ..v2 }));
        assert!(!wma::decodes(&wma::Format { bytes_per_second: 0, ..v2 }));
        assert!(!wma::decodes(&wma::Format { tag: 0x163, ..v2 }), "WMA Lossless");
        let pro = wma::Format { tag: wma::WMAUDIO3, channels: 6, rate: 48_000, ..v2 };
        assert!(wma::decodes(&pro));
        assert!(!wma::decodes(&wma::Format { channels: 9, ..pro }));
        assert!(!wma::decodes(&wma::Format { rate: 16_000, ..pro }));
        assert!(!wma::decodes(&wma::Format { bits: 0, ..pro }));
    }

    #[test]
    fn startup_versions() {
        // Native run 50536350875 (D1006).
        for v in [0, 0x10070, 0x20070, 0x20071, 0x2006F, 0x20000, 0x10000, 0x10071, 0x70, 0x20170] {
            assert_eq!(startup(v), hr::S_OK, "{v:#x}");
        }
        assert_eq!(startup(0x30070), hr::MF_E_BAD_STARTUP_VERSION);
        assert_eq!(startup(u32::MAX), hr::MF_E_BAD_STARTUP_VERSION);
    }

    /// Every `muldiv.*` line of native run 50536350875 (D1006).
    #[test]
    fn mul_div() {
        #[rustfmt::skip]
        let cases: &[(i64, i64, i64, i64, i64)] = &[
        (0xa_u64 as i64, 0x3_u64 as i64, 0x4_u64 as i64, 0x0_u64 as i64, 0x7_u64 as i64),
        (0xa_u64 as i64, 0x3_u64 as i64, 0x4_u64 as i64, 0x2_u64 as i64, 0x8_u64 as i64),
        (0xa_u64 as i64, 0x3_u64 as i64, 0x4_u64 as i64, 0x3_u64 as i64, 0x8_u64 as i64),
        (0xa_u64 as i64, 0x3_u64 as i64, 0x4_u64 as i64, 0xfffffffffffffffe_u64 as i64, 0x7_u64 as i64),
        (0xfffffffffffffff6_u64 as i64, 0x3_u64 as i64, 0x4_u64 as i64, 0x0_u64 as i64, 0xfffffffffffffff9_u64 as i64),
        (0xfffffffffffffff6_u64 as i64, 0x3_u64 as i64, 0x4_u64 as i64, 0x2_u64 as i64, 0xfffffffffffffff9_u64 as i64),
        (0xfffffffffffffff6_u64 as i64, 0x3_u64 as i64, 0x4_u64 as i64, 0xfffffffffffffffe_u64 as i64, 0xfffffffffffffff8_u64 as i64),
        (0xa_u64 as i64, 0xfffffffffffffffd_u64 as i64, 0x4_u64 as i64, 0x0_u64 as i64, 0xfffffffffffffff9_u64 as i64),
        (0xa_u64 as i64, 0x3_u64 as i64, 0xfffffffffffffffc_u64 as i64, 0x0_u64 as i64, 0xfffffffffffffff9_u64 as i64),
        (0xa_u64 as i64, 0x3_u64 as i64, 0xfffffffffffffffc_u64 as i64, 0x2_u64 as i64, 0xfffffffffffffff8_u64 as i64),
        (0x1_u64 as i64, 0x1_u64 as i64, 0x0_u64 as i64, 0x0_u64 as i64, 0x7fffffffffffffff_u64 as i64),
        (0xffffffffffffffff_u64 as i64, 0x1_u64 as i64, 0x0_u64 as i64, 0x0_u64 as i64, 0x8000000000000000_u64 as i64),
        (0x0_u64 as i64, 0x0_u64 as i64, 0x0_u64 as i64, 0x0_u64 as i64, 0x7fffffffffffffff_u64 as i64),
        (0x0_u64 as i64, 0x5_u64 as i64, 0x0_u64 as i64, 0x0_u64 as i64, 0x7fffffffffffffff_u64 as i64),
        (0x5_u64 as i64, 0x7_u64 as i64, 0x0_u64 as i64, 0x3_u64 as i64, 0x7fffffffffffffff_u64 as i64),
        (0x7fffffffffffffff_u64 as i64, 0x2_u64 as i64, 0x1_u64 as i64, 0x0_u64 as i64, 0xfffffffffffffffe_u64 as i64),
        (0x8000000000000000_u64 as i64, 0x2_u64 as i64, 0x1_u64 as i64, 0x0_u64 as i64, 0x8000000000000000_u64 as i64),
        (0x7fffffffffffffff_u64 as i64, 0xfffffffffffffffe_u64 as i64, 0x1_u64 as i64, 0x0_u64 as i64, 0x2_u64 as i64),
        (0x7fffffffffffffff_u64 as i64, 0x7fffffffffffffff_u64 as i64, 0x7fffffffffffffff_u64 as i64, 0x0_u64 as i64, 0x7fffffffffffffff_u64 as i64),
        (0x7fffffffffffffff_u64 as i64, 0x3_u64 as i64, 0x2_u64 as i64, 0x0_u64 as i64, 0xbffffffffffffffe_u64 as i64),
        (0x4000000000000000_u64 as i64, 0x4_u64 as i64, 0x3_u64 as i64, 0x0_u64 as i64, 0x5555555555555555_u64 as i64),
        (0x7fffffffffffffff_u64 as i64, 0x1_u64 as i64, 0x1_u64 as i64, 0x1_u64 as i64, 0x8000000000000000_u64 as i64),
        (0x7fffffffffffffff_u64 as i64, 0x1_u64 as i64, 0x1_u64 as i64, 0x7fffffffffffffff_u64 as i64, 0xfffffffffffffffe_u64 as i64),
        (0x8000000000000000_u64 as i64, 0x1_u64 as i64, 0xffffffffffffffff_u64 as i64, 0x0_u64 as i64, 0x8000000000000000_u64 as i64),
        (0x8000000000000000_u64 as i64, 0xffffffffffffffff_u64 as i64, 0x1_u64 as i64, 0x0_u64 as i64, 0x8000000000000000_u64 as i64),
        (0x989680_u64 as i64, 0x3e9_u64 as i64, 0x7530_u64 as i64, 0x0_u64 as i64, 0x51762_u64 as i64),
        (0x989680_u64 as i64, 0x3e9_u64 as i64, 0x7530_u64 as i64, 0x3a98_u64 as i64, 0x51763_u64 as i64),
        (0x1cbe991a14_u64 as i64, 0x989680_u64 as i64, 0xbb80_u64 as i64, 0x5dc0_u64 as i64, 0x17647142e39c_u64 as i64),
        ];
        for &(a, b, c, d, want) in cases {
            assert_eq!(ll_mul_div(a, b, c, d), want, "({a:#x}, {b:#x}, {c:#x}, {d:#x})");
        }
    }

    /// Every `stride.*` line of native run 50536350875 (D1006).
    #[test]
    fn strides() {
        #[rustfmt::skip]
        let cases: &[(u32, u32, Option<i32>)] = &[
        (0x00000014, 0, None),
        (0x00000014, 1, Some(-4)),
        (0x00000014, 2, Some(-8)),
        (0x00000014, 3, Some(-12)),
        (0x00000014, 5, Some(-16)),
        (0x00000014, 7, Some(-24)),
        (0x00000014, 1920, Some(-5760)),
        (0x00000014, 1073741824, Some(1073741824)),
        (0x00000015, 0, None),
        (0x00000015, 1, Some(-4)),
        (0x00000015, 2, Some(-8)),
        (0x00000015, 3, Some(-12)),
        (0x00000015, 5, Some(-20)),
        (0x00000015, 7, Some(-28)),
        (0x00000015, 1920, Some(-7680)),
        (0x00000015, 1073741824, None),
        (0x00000016, 0, None),
        (0x00000016, 1, Some(-4)),
        (0x00000016, 2, Some(-8)),
        (0x00000016, 3, Some(-12)),
        (0x00000016, 5, Some(-20)),
        (0x00000016, 7, Some(-28)),
        (0x00000016, 1920, Some(-7680)),
        (0x00000016, 1073741824, None),
        (0x00000017, 0, None),
        (0x00000017, 1, Some(-4)),
        (0x00000017, 2, Some(-4)),
        (0x00000017, 3, Some(-8)),
        (0x00000017, 5, Some(-12)),
        (0x00000017, 7, Some(-16)),
        (0x00000017, 1920, Some(-3840)),
        (0x00000017, 1073741824, Some(-2147483648)),
        (0x00000018, 0, None),
        (0x00000018, 1, Some(-4)),
        (0x00000018, 2, Some(-4)),
        (0x00000018, 3, Some(-8)),
        (0x00000018, 5, Some(-12)),
        (0x00000018, 7, Some(-16)),
        (0x00000018, 1920, Some(-3840)),
        (0x00000018, 1073741824, Some(-2147483648)),
        (0x00000019, 0, None),
        (0x00000019, 1, Some(-4)),
        (0x00000019, 2, Some(-4)),
        (0x00000019, 3, Some(-8)),
        (0x00000019, 5, Some(-12)),
        (0x00000019, 7, Some(-16)),
        (0x00000019, 1920, Some(-3840)),
        (0x00000019, 1073741824, Some(-2147483648)),
        (0x0000001A, 0, None),
        (0x0000001A, 1, Some(-4)),
        (0x0000001A, 2, Some(-4)),
        (0x0000001A, 3, Some(-8)),
        (0x0000001A, 5, Some(-12)),
        (0x0000001A, 7, Some(-16)),
        (0x0000001A, 1920, Some(-3840)),
        (0x0000001A, 1073741824, Some(-2147483648)),
        (0x0000001C, 0, None),
        (0x0000001C, 1, Some(-4)),
        (0x0000001C, 2, Some(-4)),
        (0x0000001C, 3, Some(-4)),
        (0x0000001C, 5, Some(-8)),
        (0x0000001C, 7, Some(-8)),
        (0x0000001C, 1920, Some(-1920)),
        (0x0000001C, 1073741824, Some(-1073741824)),
        (0x0000001F, 0, None),
        (0x0000001F, 1, Some(-4)),
        (0x0000001F, 2, Some(-8)),
        (0x0000001F, 3, Some(-12)),
        (0x0000001F, 5, Some(-20)),
        (0x0000001F, 7, Some(-28)),
        (0x0000001F, 1920, Some(-7680)),
        (0x0000001F, 1073741824, None),
        (0x00000020, 0, None),
        (0x00000020, 1, Some(-4)),
        (0x00000020, 2, Some(-8)),
        (0x00000020, 3, Some(-12)),
        (0x00000020, 5, Some(-20)),
        (0x00000020, 7, Some(-28)),
        (0x00000020, 1920, Some(-7680)),
        (0x00000020, 1073741824, None),
        (0x00000023, 0, None),
        (0x00000023, 1, Some(-4)),
        (0x00000023, 2, Some(-8)),
        (0x00000023, 3, Some(-12)),
        (0x00000023, 5, Some(-20)),
        (0x00000023, 7, Some(-28)),
        (0x00000023, 1920, Some(-7680)),
        (0x00000023, 1073741824, None),
        (0x00000024, 0, None),
        (0x00000024, 1, Some(-8)),
        (0x00000024, 2, Some(-16)),
        (0x00000024, 3, Some(-24)),
        (0x00000024, 5, Some(-40)),
        (0x00000024, 7, Some(-56)),
        (0x00000024, 1920, Some(-15360)),
        (0x00000024, 1073741824, None),
        (0x00000029, 0, None),
        (0x00000029, 1, Some(-4)),
        (0x00000029, 2, Some(-4)),
        (0x00000029, 3, Some(-4)),
        (0x00000029, 5, Some(-8)),
        (0x00000029, 7, Some(-8)),
        (0x00000029, 1920, Some(-1920)),
        (0x00000029, 1073741824, Some(-1073741824)),
        (0x00000032, 0, None),
        (0x00000032, 1, Some(-4)),
        (0x00000032, 2, Some(-4)),
        (0x00000032, 3, Some(-4)),
        (0x00000032, 5, Some(-8)),
        (0x00000032, 7, Some(-8)),
        (0x00000032, 1920, Some(-1920)),
        (0x00000032, 1073741824, Some(-1073741824)),
        (0x00000033, 0, None),
        (0x00000033, 1, Some(-4)),
        (0x00000033, 2, Some(-4)),
        (0x00000033, 3, Some(-8)),
        (0x00000033, 5, Some(-12)),
        (0x00000033, 7, Some(-16)),
        (0x00000033, 1920, Some(-3840)),
        (0x00000033, 1073741824, Some(-2147483648)),
        (0x00000050, 0, None),
        (0x00000050, 1, Some(4)),
        (0x00000050, 2, Some(4)),
        (0x00000050, 3, Some(8)),
        (0x00000050, 5, Some(12)),
        (0x00000050, 7, Some(16)),
        (0x00000050, 1920, Some(3840)),
        (0x00000050, 1073741824, Some(-2147483648)),
        (0x00000051, 0, None),
        (0x00000051, 1, Some(4)),
        (0x00000051, 2, Some(4)),
        (0x00000051, 3, Some(8)),
        (0x00000051, 5, Some(12)),
        (0x00000051, 7, Some(16)),
        (0x00000051, 1920, Some(3840)),
        (0x00000051, 1073741824, Some(-2147483648)),
        (0x00000000, 0, None),
        (0x00000000, 1, None),
        (0x00000000, 2, None),
        (0x00000000, 3, None),
        (0x00000000, 5, None),
        (0x00000000, 7, None),
        (0x00000000, 1920, None),
        (0x00000000, 1073741824, None),
        (0x3231564E, 0, None),
        (0x3231564E, 1, Some(1)),
        (0x3231564E, 2, Some(2)),
        (0x3231564E, 3, Some(3)),
        (0x3231564E, 5, Some(5)),
        (0x3231564E, 7, Some(7)),
        (0x3231564E, 1920, Some(1920)),
        (0x3231564E, 1073741824, None),
        (0x32315659, 0, None),
        (0x32315659, 1, Some(1)),
        (0x32315659, 2, Some(2)),
        (0x32315659, 3, Some(3)),
        (0x32315659, 5, Some(5)),
        (0x32315659, 7, Some(7)),
        (0x32315659, 1920, Some(1920)),
        (0x32315659, 1073741824, None),
        (0x30323449, 0, None),
        (0x30323449, 1, Some(1)),
        (0x30323449, 2, Some(2)),
        (0x30323449, 3, Some(3)),
        (0x30323449, 5, Some(5)),
        (0x30323449, 7, Some(7)),
        (0x30323449, 1920, Some(1920)),
        (0x30323449, 1073741824, None),
        (0x56555949, 0, None),
        (0x56555949, 1, Some(1)),
        (0x56555949, 2, Some(2)),
        (0x56555949, 3, Some(3)),
        (0x56555949, 5, Some(5)),
        (0x56555949, 7, Some(7)),
        (0x56555949, 1920, Some(1920)),
        (0x56555949, 1073741824, None),
        (0x32595559, 0, None),
        (0x32595559, 1, Some(4)),
        (0x32595559, 2, Some(4)),
        (0x32595559, 3, Some(8)),
        (0x32595559, 5, Some(12)),
        (0x32595559, 7, Some(16)),
        (0x32595559, 1920, Some(3840)),
        (0x32595559, 1073741824, Some(-2147483648)),
        (0x59565955, 0, None),
        (0x59565955, 1, Some(4)),
        (0x59565955, 2, Some(4)),
        (0x59565955, 3, Some(8)),
        (0x59565955, 5, Some(12)),
        (0x59565955, 7, Some(16)),
        (0x59565955, 1920, Some(3840)),
        (0x59565955, 1073741824, Some(-2147483648)),
        (0x55595659, 0, None),
        (0x55595659, 1, Some(4)),
        (0x55595659, 2, Some(4)),
        (0x55595659, 3, Some(8)),
        (0x55595659, 5, Some(12)),
        (0x55595659, 7, Some(16)),
        (0x55595659, 1920, Some(3840)),
        (0x55595659, 1073741824, Some(-2147483648)),
        (0x56555941, 0, None),
        (0x56555941, 1, Some(4)),
        (0x56555941, 2, Some(8)),
        (0x56555941, 3, Some(12)),
        (0x56555941, 5, Some(20)),
        (0x56555941, 7, Some(28)),
        (0x56555941, 1920, Some(7680)),
        (0x56555941, 1073741824, None),
        (0x30313050, 0, None),
        (0x30313050, 1, Some(2)),
        (0x30313050, 2, Some(4)),
        (0x30313050, 3, Some(6)),
        (0x30313050, 5, Some(10)),
        (0x30313050, 7, Some(14)),
        (0x30313050, 1920, Some(3840)),
        (0x30313050, 1073741824, Some(-2147483648)),
        (0x36313050, 0, None),
        (0x36313050, 1, Some(2)),
        (0x36313050, 2, Some(4)),
        (0x36313050, 3, Some(6)),
        (0x36313050, 5, Some(10)),
        (0x36313050, 7, Some(14)),
        (0x36313050, 1920, Some(3840)),
        (0x36313050, 1073741824, Some(-2147483648)),
        (0x30313259, 0, None),
        (0x30313259, 1, Some(4)),
        (0x30313259, 2, Some(8)),
        (0x30313259, 3, Some(12)),
        (0x30313259, 5, Some(20)),
        (0x30313259, 7, Some(28)),
        (0x30313259, 1920, Some(7680)),
        (0x30313259, 1073741824, None),
        (0x30313459, 0, None),
        (0x30313459, 1, Some(4)),
        (0x30313459, 2, Some(8)),
        (0x30313459, 3, Some(12)),
        (0x30313459, 5, Some(20)),
        (0x30313459, 7, Some(28)),
        (0x30313459, 1920, Some(7680)),
        (0x30313459, 1073741824, None),
        (0x3131564E, 0, None),
        (0x3131564E, 1, Some(1)),
        (0x3131564E, 2, Some(2)),
        (0x3131564E, 3, Some(3)),
        (0x3131564E, 5, Some(5)),
        (0x3131564E, 7, Some(7)),
        (0x3131564E, 1920, Some(1920)),
        (0x3131564E, 1073741824, None),
        (0x50313459, 0, None),
        (0x50313459, 1, Some(1)),
        (0x50313459, 2, Some(3)),
        (0x50313459, 3, Some(4)),
        (0x50313459, 5, Some(7)),
        (0x50313459, 7, Some(10)),
        (0x50313459, 1920, Some(2880)),
        (0x50313459, 1073741824, Some(1610612736)),
        (0x30303859, 0, None),
        (0x30303859, 1, None),
        (0x30303859, 2, None),
        (0x30303859, 3, None),
        (0x30303859, 5, None),
        (0x30303859, 7, None),
        (0x30303859, 1920, None),
        (0x30303859, 1073741824, None),
        (0x47504A4D, 0, None),
        (0x47504A4D, 1, Some(3)),
        (0x47504A4D, 2, Some(6)),
        (0x47504A4D, 3, Some(9)),
        (0x47504A4D, 5, Some(15)),
        (0x47504A4D, 7, Some(21)),
        (0x47504A4D, 1920, Some(5760)),
        (0x47504A4D, 1073741824, None),
        (0x34363248, 0, None),
        (0x34363248, 1, None),
        (0x34363248, 2, None),
        (0x34363248, 3, None),
        (0x34363248, 5, None),
        (0x34363248, 7, None),
        (0x34363248, 1920, None),
        (0x34363248, 1073741824, None),
        (0x32564D57, 0, None),
        (0x32564D57, 1, None),
        (0x32564D57, 2, None),
        (0x32564D57, 3, None),
        (0x32564D57, 5, None),
        (0x32564D57, 7, None),
        (0x32564D57, 1920, None),
        (0x32564D57, 1073741824, None),
        (0x12345678, 0, None),
        (0x12345678, 1, None),
        (0x12345678, 2, None),
        (0x12345678, 3, None),
        (0x12345678, 5, None),
        (0x12345678, 7, None),
        (0x12345678, 1920, None),
        (0x12345678, 1073741824, None),
        ];
        for &(f, w, want) in cases {
            assert_eq!(stride(f, w), want, "{f:#x} {w}");
        }
    }

    #[test]
    fn guids() {
        assert_eq!(ids::IID_IUNKNOWN[8], 0xC0);
        assert_eq!(ids::MF_MT_MAJOR_TYPE[..4], [0x8e, 0xa1, 0xeb, 0x48]);
    }

    #[test]
    fn values() {
        assert!(Value::U32(1).same(&Value::U32(1)));
        assert!(!Value::U32(1).same(&Value::U64(1)));
        assert!(Value::F64(f64::NAN).same(&Value::F64(f64::NAN)));
        assert!(Value::Str(&[65, 66]).same(&Value::Str(&[65, 66])));
        assert_eq!(Value::Blob(&[]).vt(), 0x1011);
    }

    #[test]
    fn compares() {
        use match_type::*;
        assert_eq!(compare(OUR_ITEMS, 1, 2, true, false, true), Some(true));
        assert_eq!(compare(THEIR_ITEMS, 1, 2, true, false, true), Some(false));
        assert_eq!(compare(ALL_ITEMS, 2, 2, true, true, true), Some(true));
        assert_eq!(compare(ALL_ITEMS, 1, 2, true, false, true), Some(false));
        assert_eq!(compare(SMALLER, 3, 2, false, true, true), Some(true));
        assert_eq!(compare(9, 0, 0, true, true, true), None);
    }

    #[test]
    fn copy_rows() {
        let r: [(i64, i64); 2] = {
            let mut it = rows(-8, 4, 2);
            [it.next().unwrap(), it.next().unwrap()]
        };
        assert_eq!(r, [(0, 0), (-8, 4)]);
    }
}

/// Windows Media Audio in packets, the sound of xWMA (D1602).
pub mod wma {
    /// `WAVE_FORMAT_WMAUDIO2`: Windows Media Audio 7, 8 and 9.
    pub const WMAUDIO2: u16 = 0x161;
    /// `WAVE_FORMAT_WMAUDIO3`: Windows Media Audio Professional.
    pub const WMAUDIO3: u16 = 0x162;

    /// What a `WAVEFORMATEX` says of such a stream.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Format {
        /// [`WMAUDIO2`] or [`WMAUDIO3`].
        pub tag: u16,
        pub channels: u32,
        pub rate: u32,
        pub bytes_per_second: u32,
        /// The bytes of a packet.
        pub block_align: u32,
        /// Bits per sample.
        pub bits: u32,
    }

    /// The most bytes of a codec's own data (`MF_MT_USER_DATA`) that the host
    /// takes: WMA v2 has 10, WMA Pro 18.
    pub const MAX_EXTRA: usize = 64;

    /// The lowest rate of a voice of XAudio2's.
    const MIN_RATE: u32 = 1000;
    /// Far more than either codec has.
    const MAX_BYTES_PER_SECOND: u32 = 1 << 20;
    /// The most channels of each codec, and the rates.
    const V2_CHANNELS: u32 = 2;
    const V2_MAX_RATE: u32 = 50_000;
    const PRO_CHANNELS: u32 = 8;
    /// At and below it, WMA Pro's smallest blocks would be too short.
    const PRO_ABOVE_RATE: u32 = 16_000;
    const PRO_MAX_RATE: u32 = 200_000;

    /// Does the host's decoder take `f`? `xaudio2_9.dll` asks before FAudio
    /// sees a format, for FAudio does not check what the decoder answers, and
    /// `wmadmod.dll` asks for an input type.
    pub fn decodes(f: &Format) -> bool {
        if f.block_align == 0 || !(1..=MAX_BYTES_PER_SECOND).contains(&f.bytes_per_second) {
            return false;
        }
        match f.tag {
            WMAUDIO2 => (1..=V2_CHANNELS).contains(&f.channels) && (MIN_RATE..=V2_MAX_RATE).contains(&f.rate),
            WMAUDIO3 => {
                (1..=PRO_CHANNELS).contains(&f.channels)
                    && f.rate > PRO_ABOVE_RATE
                    && f.rate <= PRO_MAX_RATE
                    && (1..=32).contains(&f.bits)
            }
            _ => false,
        }
    }
}

/// The media host extension's ABI (D1005): what `mfreadwrite.dll` sends
/// through `MinwineExtension` to `crates/media`, which reads containers and
/// decodes with FFmpeg on the host. Every call carries a block of
/// [`bridge::SLOTS`] `u64`s; slot [`bridge::REPLY`] is the guest address of
/// a [`bridge::REPLY_SLOTS`]-slot reply the host writes. An operation that
/// needs the stream's bytes answers [`bridge::NEED`] with the offset and
/// length in the reply; the guest reads them from its `IMFByteStream` and
/// sends them with [`bridge::op::FEED`], which continues the operation.
pub mod bridge {
    /// The extension's id (`docs/abi.md`, "Host extensions").
    pub const EXTENSION_ID: u32 = 2;
    /// Slots in a block, and the block's size in bytes.
    pub const SLOTS: usize = 8;
    pub const BLOCK_SIZE: usize = SLOTS * 8;
    /// The slot holding the reply's address.
    pub const REPLY: usize = 7;
    /// Slots in a reply.
    pub const REPLY_SLOTS: usize = 10;

    /// Operations.
    pub mod op {
        /// `[length]`: a new session for a stream of `length` bytes; the
        /// result is its handle.
        pub const CREATE: u64 = 0;
        /// `[handle]`: probe the container. DONE: reply `[streams, duration]`.
        pub const PROBE: u64 = 1;
        /// `[handle, data, bytes, buffer, capacity]`: the bytes NEED asked
        /// for (fewer at the stream's end, 0 on a read error), and, when
        /// the operation is a READ, the READ's buffer again; the operation
        /// goes on and answers as itself.
        pub const FEED: u64 = 2;
        /// `[handle, stream]`: DONE: reply `[kind, codec, width, height,
        /// rate numerator, rate denominator, sample rate, channels, bit rate]`.
        pub const INFO: u64 = 3;
        /// `[handle, stream, format, buffer, capacity]`: the next frame.
        /// DONE: reply `[bytes, time, duration, flags]`; SMALL: reply
        /// `[bytes needed]`, the frame kept for the next READ.
        pub const READ: u64 = 4;
        /// `[handle, time]`: seek every stream (100-ns units).
        pub const SEEK: u64 = 5;
        /// `[handle]`: end the session, or the packet decoder.
        pub const CLOSE: u64 = 6;
        /// `[tag, rate, channels, bytes per second, block alignment, data,
        /// bytes]`: a decoder for WMA in packets ([`super::super::wma`]), with
        /// the codec's own `bytes` of `data`; the result is its handle (D1602).
        pub const OPEN_PACKETS: u64 = 7;
        /// `[handle, packet, bytes, format]`: decode one packet to `format`,
        /// or, of 0 bytes, what the decoder still holds at the stream's end. A
        /// packet that cannot be decoded is logged and gives nothing.
        pub const SEND: u64 = 8;
        /// `[handle, buffer, capacity]`: the next of what SEND decoded, in
        /// whole frames. DONE: reply `[bytes]`, 0 when there is no more.
        pub const RECEIVE: u64 = 9;
        /// `[handle]`: forget the stream so far; another begins.
        pub const RESTART: u64 = 10;
    }

    /// Results.
    pub const DONE: u64 = 0;
    /// Reply `[offset, length]`: send those bytes with FEED.
    pub const NEED: u64 = 1;
    /// The operation failed; it is logged on the host.
    pub const FAILED: u64 = 2;
    /// READ's buffer is too small.
    pub const SMALL: u64 = 3;

    /// READ's flags.
    pub const END_OF_STREAM: u64 = 1;

    /// INFO's kinds.
    pub const VIDEO: u64 = 1;
    pub const AUDIO: u64 = 2;

    /// INFO's codecs.
    pub const CODEC_OTHER: u64 = 0;
    pub const CODEC_WMV2: u64 = 1;
    pub const CODEC_WMAV2: u64 = 2;
    pub const CODEC_H264: u64 = 3;
    pub const CODEC_AAC: u64 = 4;

    /// READ's formats.
    pub const NV12: u64 = 1;
    pub const YUY2: u64 = 2;
    pub const RGB32: u64 = 3;
    pub const ARGB32: u64 = 4;
    pub const I420: u64 = 5;
    pub const PCM16: u64 = 16;
    pub const FLOAT: u64 = 17;
}
