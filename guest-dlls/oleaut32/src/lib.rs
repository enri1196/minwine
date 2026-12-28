//! Our oleaut32.dll (M9 Task 21, D321): BSTR, VARIANT and SAFEARRAY, and
//! the error-information functions over combase's, at Windows' ordinals
//! (`exports.def`, native run r2).

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

guest_common::explicit_allocators_only!();

mod active;
mod arith;
mod base;
mod bstr;
mod class;
mod color;
mod connect;
mod convert;
mod dispatch;
mod font;
mod format;
mod frame;
mod grid;
mod handle;
mod imports;
mod late;
mod locale;
mod members;
mod names;
mod old;
mod picture;
mod ptr;
mod safearray;
mod system;
mod time;
mod typelib;
mod variant;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

// Export `name` at its ordinal: rustc would export a `#[no_mangle]`
// function itself with an ordinal of its own choosing, so each export is
// an assembly label that jumps to the Rust function, and `exports.def`'s
// `name @N` line makes guest-build's `-export:name,@N` directive export
// that label (D321: the targets import oleaut32 by ordinal only).
guest_common::own_entry! {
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
    SafeArrayPtrOfIndex => safearray::SafeArrayPtrOfIndex,
    GetActiveObject => active::GetActiveObject,
    RegisterActiveObject => active::RegisterActiveObject,
    RevokeActiveObject => active::RevokeActiveObject,
    LHashValOfNameSys => names::LHashValOfNameSys,
    LHashValOfNameSysA => names::LHashValOfNameSysA,
    GetAltMonthNames => names::GetAltMonthNames,
    OleTranslateColor => color::OleTranslateColor,
    DllGetClassObject => class::DllGetClassObject,
    DllCanUnloadNow => class::DllCanUnloadNow,
    DllRegisterServer => class::DllRegisterServer,
    DllUnregisterServer => class::DllUnregisterServer,
    OleCreateFontIndirect => font::OleCreateFontIndirect,
    OleCreatePropertyFrame => frame::OleCreatePropertyFrame,
    OleCreatePropertyFrameIndirect => frame::OleCreatePropertyFrameIndirect,
    OleCreatePictureIndirect => picture::OleCreatePictureIndirect,
    OleLoadPicture => picture::OleLoadPicture,
    OleLoadPictureEx => picture::OleLoadPictureEx,
    OleLoadPictureFile => picture::OleLoadPictureFile,
    OleLoadPictureFileEx => picture::OleLoadPictureFileEx,
    OleLoadPicturePath => picture::OleLoadPicturePath,
    OleSavePictureFile => picture::OleSavePictureFile,
    OleIconToCursor => color::OleIconToCursor,
    SafeArrayGetVartype => safearray::SafeArrayGetVartype,
    VariantChangeTypeEx => variant::VariantChangeTypeEx,
    SysStringByteLen => bstr::SysStringByteLen,
    SysAllocStringByteLen => bstr::SysAllocStringByteLen,
    VarBstrCat => bstr::VarBstrCat,
    VarBstrCmp => bstr::VarBstrCmp,
    SafeArrayCreateVector => safearray::SafeArrayCreateVector,
    SafeArrayCreateEx => safearray::SafeArrayCreateEx,
    SafeArrayCreateVectorEx => safearray::SafeArrayCreateVectorEx,
    SafeArrayAllocDescriptor => safearray::SafeArrayAllocDescriptor,
    SafeArrayAllocDescriptorEx => safearray::SafeArrayAllocDescriptorEx,
    SafeArrayAllocData => safearray::SafeArrayAllocData,
    SafeArrayDestroyData => safearray::SafeArrayDestroyData,
    SafeArrayDestroyDescriptor => safearray::SafeArrayDestroyDescriptor,
    SafeArrayRedim => safearray::SafeArrayRedim,
    SafeArrayCopyData => safearray::SafeArrayCopyData,
    SafeArrayGetIID => safearray::SafeArrayGetIID,
    SafeArraySetIID => safearray::SafeArraySetIID,
    SafeArrayGetRecordInfo => safearray::SafeArrayGetRecordInfo,
    SafeArraySetRecordInfo => safearray::SafeArraySetRecordInfo,
    VectorFromBstr => safearray::VectorFromBstr,
    BstrFromVector => safearray::BstrFromVector,
    CreateDispTypeInfo => typelib::CreateDispTypeInfo,
    CreateStdDispatch => typelib::CreateStdDispatch,
    CreateTypeLib => typelib::CreateTypeLib,
    CreateTypeLib2 => typelib::CreateTypeLib2,
    DispCallFunc => typelib::DispCallFunc,
    DispGetIDsOfNames => typelib::DispGetIDsOfNames,
    DispGetParam => typelib::DispGetParam,
    DispInvoke => typelib::DispInvoke,
    GetRecordInfoFromGuids => typelib::GetRecordInfoFromGuids,
    GetRecordInfoFromTypeInfo => typelib::GetRecordInfoFromTypeInfo,
    LoadRegTypeLib => typelib::LoadRegTypeLib,
    LoadTypeLib => typelib::LoadTypeLib,
    LoadTypeLibEx => typelib::LoadTypeLibEx,
    QueryPathOfRegTypeLib => typelib::QueryPathOfRegTypeLib,
    RegisterTypeLib => typelib::RegisterTypeLib,
    RegisterTypeLibForUser => typelib::RegisterTypeLibForUser,
    UnRegisterTypeLib => typelib::UnRegisterTypeLib,
    UnRegisterTypeLibForUser => typelib::UnRegisterTypeLibForUser,
    ClearCustData => typelib::ClearCustData,
}

// `GetErrorInfo`, `SetErrorInfo` and `CreateErrorInfo` (ordinals 200 to
// 202) are oleaut32's own entries that run combase's functions of the same
// names (combase's thread state). They jump through the import: a label
// named like the import would be the import's own symbol, so a call to the
// import would reach the label and recurse until the stack overflowed
// (OpenTTD's stack overflow in Task 46 step 2, D738).
guest_common::own_entry! {
    import "oleaut32_":
    GetErrorInfo,
    SetErrorInfo,
    CreateErrorInfo,
}
