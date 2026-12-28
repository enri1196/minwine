//! `PropVariantClear`'s and `PropVariantCopy`'s rules (D435, D1487): which
//! VARTYPEs a PROPVARIANT may hold, and what clearing each one frees. combase
//! does the freeing.

use crate::hr::{DISP_E_BADVARTYPE, STG_E_INVALIDPARAMETER};

/// What clearing a PROPVARIANT of one type frees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// A value with nothing to free (scalars, `VT_EMPTY`, `VT_NULL`,
    /// `VT_DECIMAL`, a `VT_BYREF`).
    Nothing,
    /// The pointer at offset 8 is a BSTR (`SysFreeString`).
    Bstr,
    /// The pointer at offset 8 is CoTaskMem (`VT_LPSTR`, `VT_LPWSTR`,
    /// `VT_CLSID`).
    CoTask,
    /// A `BLOB` (`cbSize` at 8, `pBlobData` at 16): the data is CoTaskMem.
    Blob,
    /// The pointer at offset 8 is an interface to release, if not NULL.
    Interface,
    /// The pointer at offset 8 is a CoTaskMem `CLIPDATA` whose `pClipData`
    /// (offset 8 in it) is CoTaskMem too.
    ClipData,
    /// The pointer at offset 8 is a CoTaskMem `VERSIONEDSTREAM` whose
    /// `pStream` (offset 16 in it) is an interface to release.
    VersionedStream,
    /// The pointer at offset 8 is a SAFEARRAY (`SafeArrayDestroy`, which
    /// frees its elements by their type), if not NULL.
    SafeArray,
    /// A CoTaskMem record at offset 8, which the `IRecordInfo` after it clears
    /// (`RecordClear`), and a reference to that.
    Record,
    /// A counted array (`cElems` at 8, `pElems` at 16) of `size`-byte
    /// elements, each cleared by `each`, then the array freed (CoTaskMem).
    Vector { size: u64, each: Element },
}

/// What one element of a `VT_VECTOR` holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Element {
    Nothing,
    Bstr,
    /// A CoTaskMem string pointer (`VT_LPSTR`, `VT_LPWSTR`).
    CoTask,
    /// A `BLOB` in place (`BSTRBLOB`): its data is CoTaskMem.
    Blob,
    /// A `CLIPDATA` in place: its `pClipData` (offset 8) is CoTaskMem.
    ClipData,
    /// A PROPVARIANT in place (24 bytes), cleared by these rules.
    PropVariant,
}

pub const VT_EMPTY: u16 = 0;
pub const VT_NULL: u16 = 1;
pub const VT_I2: u16 = 2;
pub const VT_I4: u16 = 3;
pub const VT_R4: u16 = 4;
pub const VT_R8: u16 = 5;
pub const VT_CY: u16 = 6;
pub const VT_DATE: u16 = 7;
pub const VT_BSTR: u16 = 8;
pub const VT_DISPATCH: u16 = 9;
pub const VT_ERROR: u16 = 10;
pub const VT_BOOL: u16 = 11;
pub const VT_VARIANT: u16 = 12;
pub const VT_UNKNOWN: u16 = 13;
pub const VT_DECIMAL: u16 = 14;
pub const VT_I1: u16 = 16;
pub const VT_UI1: u16 = 17;
pub const VT_UI2: u16 = 18;
pub const VT_UI4: u16 = 19;
pub const VT_I8: u16 = 20;
pub const VT_UI8: u16 = 21;
pub const VT_INT: u16 = 22;
pub const VT_UINT: u16 = 23;
pub const VT_LPSTR: u16 = 30;
pub const VT_LPWSTR: u16 = 31;
pub const VT_RECORD: u16 = 36;
pub const VT_FILETIME: u16 = 64;
pub const VT_BLOB: u16 = 65;
pub const VT_STREAM: u16 = 66;
pub const VT_STORAGE: u16 = 67;
pub const VT_STREAMED_OBJECT: u16 = 68;
pub const VT_STORED_OBJECT: u16 = 69;
pub const VT_BLOB_OBJECT: u16 = 70;
pub const VT_CF: u16 = 71;
pub const VT_CLSID: u16 = 72;
pub const VT_VERSIONED_STREAM: u16 = 73;
pub const VT_BSTR_BLOB: u16 = 0xFFF;
pub const VT_VECTOR: u16 = 0x1000;
pub const VT_ARRAY: u16 = 0x2000;
pub const VT_BYREF: u16 = 0x4000;

/// The size of a PROPVARIANT (`nt_types::abi::PropVariant`: 24 on x64, 16
/// on x86).
pub const SIZE: u64 = core::mem::size_of::<nt_types::abi::PropVariant>() as u64;

/// A pointer vector element (`VT_BSTR`, `VT_LPSTR`, `VT_LPWSTR`).
const POINTER: u64 = core::mem::size_of::<nt_types::Ptr>() as u64;

/// A `CLIPDATA` vector element (`nt_types::abi::ClipData`: 16 on x64, 12 on
/// x86).
const CLIPDATA: u64 = core::mem::size_of::<nt_types::abi::ClipData>() as u64;

/// A `BSTRBLOB` vector element: a `ULONG` and a pointer.
pub const BLOB: u64 = 2 * POINTER;

/// The bytes of one value of a scalar type a vector may hold.
fn scalar_size(t: u16) -> Option<u64> {
    Some(match t {
        VT_I1 | VT_UI1 => 1,
        VT_I2 | VT_UI2 | VT_BOOL => 2,
        VT_I4 | VT_UI4 | VT_R4 | VT_ERROR => 4,
        VT_I8 | VT_UI8 | VT_R8 | VT_CY | VT_DATE | VT_FILETIME => 8,
        VT_CLSID => 16,
        _ => return None,
    })
}

/// The automation types: what a SAFEARRAY in a PROPVARIANT may hold and what a
/// `VT_BYREF` may point to (native run D9, 52177297165).
fn automation(t: u16) -> bool {
    matches!(
        t,
        VT_I2
            | VT_I4
            | VT_R4
            | VT_R8
            | VT_CY
            | VT_DATE
            | VT_BSTR
            | VT_DISPATCH
            | VT_ERROR
            | VT_BOOL
            | VT_VARIANT
            | VT_UNKNOWN
            | VT_DECIMAL
            | VT_I1
            | VT_UI1
            | VT_UI2
            | VT_UI4
            | VT_I8
            | VT_UI8
            | VT_INT
            | VT_UINT
            | VT_RECORD
    )
}

/// The plan for `vt`, or `None` for a type `PropVariantCopy` refuses
/// ([`not_copied`]).
pub fn plan(vt: u16) -> Option<Plan> {
    if vt & VT_BYREF != 0 {
        return automation(vt & !(VT_BYREF | VT_ARRAY)).then_some(Plan::Nothing);
    }
    if vt & VT_ARRAY != 0 {
        return automation(vt & !VT_ARRAY).then_some(Plan::SafeArray);
    }
    if vt & VT_VECTOR != 0 {
        let base = vt & !VT_VECTOR;
        let (size, each) = match base {
            VT_BSTR => (POINTER, Element::Bstr),
            VT_LPSTR | VT_LPWSTR => (POINTER, Element::CoTask),
            VT_CF => (CLIPDATA, Element::ClipData),
            VT_BSTR_BLOB => (BLOB, Element::Blob),
            VT_VARIANT => (SIZE, Element::PropVariant),
            t => (scalar_size(t)?, Element::Nothing),
        };
        return Some(Plan::Vector { size, each });
    }
    Some(match vt {
        VT_EMPTY | VT_NULL | VT_I1 | VT_UI1 | VT_I2 | VT_UI2 | VT_BOOL | VT_I4 | VT_UI4 | VT_R4 | VT_ERROR | VT_I8
        | VT_UI8 | VT_R8 | VT_CY | VT_DATE | VT_FILETIME | VT_INT | VT_UINT | VT_DECIMAL => Plan::Nothing,
        VT_BSTR => Plan::Bstr,
        VT_LPSTR | VT_LPWSTR | VT_CLSID => Plan::CoTask,
        VT_BLOB | VT_BLOB_OBJECT | VT_BSTR_BLOB => Plan::Blob,
        VT_RECORD => Plan::Record,
        VT_UNKNOWN | VT_DISPATCH | VT_STREAM | VT_STORAGE | VT_STREAMED_OBJECT | VT_STORED_OBJECT => Plan::Interface,
        VT_CF => Plan::ClipData,
        VT_VERSIONED_STREAM => Plan::VersionedStream,
        _ => return None,
    })
}

/// The plan for `vt` when it is cleared, or `None` for a type PropVariantClear
/// refuses (`STG_E_INVALIDPARAMETER`). It takes a few that cannot be copied, and
/// frees of them an array alone (native runs D9 and D12, 32-bit; the 64-bit one frees
/// what a reference to a CLSID points to).
pub fn plan_to_clear(vt: u16) -> Option<Plan> {
    match vt {
        VT_VARIANT | ALL_BITS => Some(Plan::Nothing),
        _ if vt & VT_BYREF != 0 && vt & !(VT_BYREF | VT_ARRAY) == VT_CLSID => Some(Plan::Nothing),
        _ if vt == VT_ARRAY | VT_CLSID => Some(Plan::SafeArray),
        _ => plan(vt),
    }
}

/// `VT_ILLEGAL`.
const ALL_BITS: u16 = 0xFFFF;

/// What `PropVariantCopy` answers for `vt`, which [`plan`] has not (native run
/// D9).
pub fn not_copied(vt: u16) -> u32 {
    match vt & !VT_VECTOR {
        VT_VARIANT => STG_E_INVALIDPARAMETER,
        VT_EMPTY | VT_NULL | VT_BLOB..=VT_BLOB_OBJECT | VT_VERSIONED_STREAM if vt & VT_VECTOR != 0 => {
            STG_E_INVALIDPARAMETER
        }
        _ => DISP_E_BADVARTYPE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_and_owned_types() {
        for t in [VT_EMPTY, VT_NULL, VT_I1, VT_UI1, VT_I2, VT_UI2, VT_I4, VT_UI4, VT_I8, VT_UI8, VT_R4, VT_R8, VT_BOOL]
        {
            assert_eq!(plan(t), Some(Plan::Nothing), "{t}");
        }
        assert_eq!(plan(VT_BSTR), Some(Plan::Bstr));
        assert_eq!(plan(VT_LPWSTR), Some(Plan::CoTask));
        assert_eq!(plan(VT_LPSTR), Some(Plan::CoTask));
        assert_eq!(plan(VT_CLSID), Some(Plan::CoTask));
        assert_eq!(plan(VT_BLOB), Some(Plan::Blob));
        assert_eq!(plan(VT_UNKNOWN), Some(Plan::Interface));
        assert_eq!(plan(VT_STREAM), Some(Plan::Interface));
        assert_eq!(plan(VT_CF), Some(Plan::ClipData));
        assert_eq!(plan(VT_VERSIONED_STREAM), Some(Plan::VersionedStream));
        assert_eq!(plan(VT_ARRAY | VT_I4), Some(Plan::SafeArray));
        assert_eq!(plan(VT_ARRAY | VT_BSTR), Some(Plan::SafeArray));
        assert_eq!(plan(VT_ARRAY | VT_I8), Some(Plan::SafeArray));
    }

    #[test]
    fn vectors_and_references() {
        assert_eq!(plan(VT_VECTOR | VT_UI1), Some(Plan::Vector { size: 1, each: Element::Nothing }));
        assert_eq!(plan(VT_VECTOR | VT_CLSID), Some(Plan::Vector { size: 16, each: Element::Nothing }));
        assert_eq!(plan(VT_VECTOR | VT_LPWSTR), Some(Plan::Vector { size: 8, each: Element::CoTask }));
        assert_eq!(plan(VT_VECTOR | VT_BSTR), Some(Plan::Vector { size: 8, each: Element::Bstr }));
        assert_eq!(plan(VT_VECTOR | VT_VARIANT), Some(Plan::Vector { size: 24, each: Element::PropVariant }));
        assert_eq!(plan(VT_VECTOR | VT_UNKNOWN), None, "no vector of interfaces");
        assert_eq!(plan(VT_VECTOR | VT_EMPTY), None);
        assert_eq!(plan(VT_BYREF | VT_I4), Some(Plan::Nothing));
        assert_eq!(plan(VT_BYREF | VT_VARIANT), Some(Plan::Nothing));
        assert_eq!(plan(VT_BYREF | VT_VECTOR | VT_I4), None);
        assert_eq!(plan(VT_BYREF | VT_ARRAY | VT_I8), Some(Plan::Nothing));
        for t in [VT_EMPTY, VT_NULL, VT_LPWSTR, VT_FILETIME, VT_BLOB, VT_CLSID] {
            assert_eq!(plan(VT_BYREF | t), None, "{t}");
        }
    }

    #[test]
    fn refused_types() {
        assert_eq!(plan(VT_VARIANT), None, "a bare VT_VARIANT");
        assert_eq!(plan(VT_ARRAY | VT_LPWSTR), None, "not an automation type");
        assert_eq!(plan(VT_ARRAY | VT_VECTOR | VT_I4), None);
        assert_eq!(plan(0x7FFF), None);
        assert_eq!(plan(15), None);
    }

    #[test]
    fn records_and_byte_strings() {
        assert_eq!(plan(VT_RECORD), Some(Plan::Record));
        assert_eq!(plan(VT_BSTR_BLOB), Some(Plan::Blob));
        assert_eq!(plan(VT_VECTOR | VT_BSTR_BLOB), Some(Plan::Vector { size: 16, each: Element::Blob }));
        assert_eq!(plan(VT_VECTOR | VT_RECORD), None);
    }

    #[test]
    fn what_is_cleared_and_not_copied() {
        for t in [VT_VARIANT, 0xFFFF, VT_BYREF | VT_CLSID, VT_BYREF | VT_ARRAY | VT_CLSID] {
            assert_eq!((plan(t), plan_to_clear(t)), (None, Some(Plan::Nothing)), "{t:#x}");
        }
        assert_eq!((plan(VT_ARRAY | VT_CLSID), plan_to_clear(VT_ARRAY | VT_CLSID)), (None, Some(Plan::SafeArray)));
        for t in [15, 0x7FFF, VT_VECTOR | VT_EMPTY, VT_BYREF | VT_LPWSTR] {
            assert_eq!(plan_to_clear(t), None, "{t:#x}");
        }
        assert_eq!(plan_to_clear(VT_BSTR), Some(Plan::Bstr));
    }

    #[test]
    fn what_a_copy_answers() {
        for t in [VT_VARIANT, VT_VECTOR, VT_VECTOR | VT_NULL, VT_VECTOR | VT_BLOB, VT_VECTOR | VT_VERSIONED_STREAM] {
            assert_eq!((plan(t), not_copied(t)), (None, STG_E_INVALIDPARAMETER), "{t:#x}");
        }
        for t in [
            15,
            0x7FFF,
            VT_VECTOR | VT_UNKNOWN,
            VT_VECTOR | VT_DECIMAL,
            VT_ARRAY | VT_LPWSTR,
            VT_ARRAY | VT_VARIANT | VT_VECTOR,
        ] {
            assert_eq!((plan(t), not_copied(t)), (None, DISP_E_BADVARTYPE), "{t:#x}");
        }
    }
}
