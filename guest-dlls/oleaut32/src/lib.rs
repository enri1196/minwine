//! Our oleaut32.dll (M9 Task 21, D321): BSTR, VARIANT and SAFEARRAY, and
//! the error-information functions over combase's, at Windows' ordinals
//! (`exports.def`, native run r2).

#![no_std]
#![allow(non_snake_case)]

mod bstr;
mod imports;
mod safearray;
mod variant;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

/// Export `name` at its ordinal: rustc would export a `#[no_mangle]`
/// function itself with an ordinal of its own choosing, so each export is
/// an assembly label that jumps to the Rust function, and `exports.def`'s
/// `name @N` line makes guest-build's `-export:name,@N` directive export
/// that label (D321: the targets import oleaut32 by ordinal only).
macro_rules! export {
    ($($name:ident => $f:path),* $(,)?) => {
        $(
            #[cfg(windows)]
            core::arch::global_asm!(
                ".text",
                concat!(".globl ", stringify!($name)),
                concat!(".def ", stringify!($name), "; .scl 2; .type 32; .endef"),
                concat!(stringify!($name), ":"),
                "jmp {f}",
                f = sym $f,
            );
        )*
        // Elsewhere (a host type-check), keep the functions used.
        #[cfg(not(windows))]
        pub fn _exported() {
            $(let _ = $f as *const ();)*
        }
    };
}

export! {
    SysAllocString => bstr::SysAllocString,
    SysReAllocString => bstr::SysReAllocString,
    SysAllocStringLen => bstr::SysAllocStringLen,
    SysReAllocStringLen => bstr::SysReAllocStringLen,
    SysFreeString => bstr::SysFreeString,
    SysStringLen => bstr::SysStringLen,
    VariantInit => variant::VariantInit,
    VariantClear => variant::VariantClear,
    VariantCopy => variant::VariantCopy,
    VariantCopyInd => variant::VariantCopyInd,
    VariantChangeType => variant::VariantChangeType,
    SafeArrayCreate => safearray::SafeArrayCreate,
    SafeArrayDestroy => safearray::SafeArrayDestroy,
    SafeArrayGetDim => safearray::SafeArrayGetDim,
    SafeArrayGetElemsize => safearray::SafeArrayGetElemsize,
    SafeArrayGetUBound => safearray::SafeArrayGetUBound,
    SafeArrayGetLBound => safearray::SafeArrayGetLBound,
    SafeArrayLock => safearray::SafeArrayLock,
    SafeArrayUnlock => safearray::SafeArrayUnlock,
    SafeArrayAccessData => safearray::SafeArrayAccessData,
    SafeArrayUnaccessData => safearray::SafeArrayUnaccessData,
    SafeArrayGetElement => safearray::SafeArrayGetElement,
    SafeArrayPutElement => safearray::SafeArrayPutElement,
    SafeArrayCopy => safearray::SafeArrayCopy,
    SafeArrayGetVartype => safearray::SafeArrayGetVartype,
    VariantChangeTypeEx => variant::VariantChangeTypeEx,
    SysStringByteLen => bstr::SysStringByteLen,
    SysAllocStringByteLen => bstr::SysAllocStringByteLen,
    GetErrorInfo => GetErrorInfo,
    SetErrorInfo => SetErrorInfo,
    CreateErrorInfo => CreateErrorInfo,
    SafeArrayCreateVector => safearray::SafeArrayCreateVector,
}

/// `HRESULT GetErrorInfo(ULONG dwReserved, IErrorInfo **pperrinfo)` (combase's state)
pub extern "system" fn GetErrorInfo(reserved: u32, out: u64) -> u32 {
    imports::GetErrorInfo(reserved, out)
}

/// `HRESULT SetErrorInfo(ULONG dwReserved, IErrorInfo *perrinfo)`
pub extern "system" fn SetErrorInfo(reserved: u32, info: u64) -> u32 {
    imports::SetErrorInfo(reserved, info)
}

/// `HRESULT CreateErrorInfo(ICreateErrorInfo **pperrinfo)`
pub extern "system" fn CreateErrorInfo(out: u64) -> u32 {
    imports::CreateErrorInfo(out)
}
