//! mfplat.dll's pure logic (M11, D1002). The values are the Windows SDK's
//! (`mferror.h`, `mfapi.h`, `mfobjects.h`); the rules marked "inferred"
//! are not observed on Windows yet.

#![no_std]
#![forbid(unsafe_code)]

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
    pub const MF_E_INVALIDMEDIATYPE: u32 = 0xC00D_36B4;
    pub const MF_E_UNSUPPORTED_REPRESENTATION: u32 = 0xC00D_36B7;
    pub const MF_E_INVALIDTYPE: u32 = 0xC00D_36BD;
    pub const MF_E_UNSUPPORTED_BYTESTREAM_TYPE: u32 = 0xC00D_36C4;
    pub const MF_E_BAD_STARTUP_VERSION: u32 = 0xC00D_36E3;
    pub const MF_E_ATTRIBUTENOTFOUND: u32 = 0xC00D_36E6;
    pub const MF_E_DXGI_DEVICE_NOT_INITIALIZED: u32 = 0x8004_1000;
    pub const MF_E_DXGI_NEW_VIDEO_DEVICE: u32 = 0x8004_1001;
    pub const MF_E_DXGI_VIDEO_DEVICE_LOCKED: u32 = 0x8004_1002;
}

/// Interface IDs and attribute keys.
pub mod ids {
    use super::{Guid, guid};
    pub const IID_IUNKNOWN: Guid = guid(0, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    pub const IID_IMFATTRIBUTES: Guid =
        guid(0x2cd2d921, 0xc447, 0x44a7, [0xa1, 0x3c, 0x4a, 0xda, 0xbf, 0xc2, 0x47, 0xe3]);
    pub const IID_IMFMEDIATYPE: Guid =
        guid(0x44ae0fa8, 0xea31, 0x4109, [0x8d, 0x2e, 0x4c, 0xae, 0x49, 0x97, 0xc5, 0x55]);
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
    pub const MF_MT_USER_DATA: Guid =
        guid(0xb6bc765f, 0x4c3b, 0x40a4, [0xbd, 0x51, 0x25, 0x35, 0xb6, 0x6f, 0xe0, 0x9d]);
}

/// `MF_VERSION` of the Windows 7 and later SDKs, and of Vista's.
pub const MF_VERSION: u32 = 0x0002_0070;
pub const MF_VERSION_VISTA: u32 = 0x0001_0070;

/// MFStartup's answer to `version` (its flags are not checked).
pub fn startup(version: u32) -> u32 {
    if version == MF_VERSION || version == MF_VERSION_VISTA { hr::S_OK } else { hr::MF_E_BAD_STARTUP_VERSION }
}

/// `MFllMulDiv(a, b, c, d)`: `(a * b + d) / c` in 128 bits, truncated
/// toward zero. Division by zero and a quotient outside 64 bits saturate
/// to `i64::MAX` or `i64::MIN` by the sign (inferred, not observed).
pub fn ll_mul_div(a: i64, b: i64, c: i64, d: i64) -> i64 {
    let n = i128::from(a) * i128::from(b) + i128::from(d);
    if c == 0 {
        return if n < 0 { i64::MIN } else { i64::MAX };
    }
    let q = n / i128::from(c);
    i64::try_from(q).unwrap_or(if q < 0 { i64::MIN } else { i64::MAX })
}

/// `FOURCC` of four ASCII bytes.
pub const fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*s)
}

/// MFGetStrideForBitmapInfoHeader's stride for `format` (a FOURCC or a
/// D3DFORMAT) `width` pixels wide: RGB formats are padded to 4 bytes,
/// planar and packed YUV are not (the SDK's "Image Stride" rule). `None`
/// for a format without a table entry (MF_E_INVALIDMEDIATYPE).
pub fn stride(format: u32, width: u32) -> Option<i32> {
    let w = u64::from(width);
    let rgb = |bpp: u64| (w * bpp).div_ceil(32) * 4;
    let bytes = match format {
        // D3DFMT_R8G8B8, A8R8G8B8, X8R8G8B8, R5G6B5, X1R5G5B5, A1R5G5B5, P8, A2B10G10R10, A2R10G10B10, A16B16G16R16F
        20 => rgb(24),
        21 | 22 | 31 | 35 => rgb(32),
        23..=25 => rgb(16),
        41 => rgb(8),
        113 => rgb(64),
        f if f == fourcc(b"YUY2") || f == fourcc(b"UYVY") || f == fourcc(b"YVYU") => w * 2,
        f if f == fourcc(b"AYUV") || f == fourcc(b"Y410") => w * 4,
        f if f == fourcc(b"NV12")
            || f == fourcc(b"YV12")
            || f == fourcc(b"I420")
            || f == fourcc(b"IYUV")
            || f == fourcc(b"NV11")
            || f == fourcc(b"IMC2")
            || f == fourcc(b"IMC4") =>
        {
            w
        }
        f if f == fourcc(b"P010") || f == fourcc(b"P016") || f == fourcc(b"Y210") || f == fourcc(b"Y216") => {
            if f == fourcc(b"Y210") || f == fourcc(b"Y216") { w * 4 } else { w * 2 }
        }
        _ => return None,
    };
    i32::try_from(bytes).ok()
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
    fn startup_versions() {
        assert_eq!(startup(0x20070), hr::S_OK);
        assert_eq!(startup(0x10070), hr::S_OK);
        assert_eq!(startup(0x20071), hr::MF_E_BAD_STARTUP_VERSION);
        assert_eq!(startup(0), hr::MF_E_BAD_STARTUP_VERSION);
    }

    #[test]
    fn mul_div() {
        assert_eq!(ll_mul_div(10, 20, 3, 0), 66);
        assert_eq!(ll_mul_div(10, 20, 3, 1), 67);
        assert_eq!(ll_mul_div(-10, 20, 3, 0), -66);
        assert_eq!(ll_mul_div(i64::MAX, 2, 2, 0), i64::MAX);
        assert_eq!(ll_mul_div(i64::MAX, 4, 2, 0), i64::MAX);
        assert_eq!(ll_mul_div(i64::MIN, 4, 2, 0), i64::MIN);
        assert_eq!(ll_mul_div(1, 1, 0, 0), i64::MAX);
        assert_eq!(ll_mul_div(-1, 1, 0, 0), i64::MIN);
        assert_eq!(ll_mul_div(10_000_000, 1001, 30_000, 0), 333_666);
    }

    #[test]
    fn strides() {
        assert_eq!(stride(22, 3), Some(12));
        assert_eq!(stride(20, 3), Some(12));
        assert_eq!(stride(20, 4), Some(12));
        assert_eq!(stride(23, 3), Some(8));
        assert_eq!(stride(41, 5), Some(8));
        assert_eq!(stride(fourcc(b"NV12"), 1921), Some(1921));
        assert_eq!(stride(fourcc(b"YUY2"), 3), Some(6));
        assert_eq!(stride(fourcc(b"P010"), 10), Some(20));
        assert_eq!(stride(fourcc(b"ABCD"), 10), None);
        assert_eq!(stride(22, u32::MAX), None);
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
