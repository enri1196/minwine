//! ole32's own small functions of the COM library (P14, D1319); the rest
//! of them are combase's.

use com::hr;
use guest_common::com::{IForegroundTransfer, IUnknown};
use nt_types::abi::FileTime;
use ole_core::dosdate;

use crate::base::file_time;
use crate::handle::{HModule, Handle};
use crate::imports as k;
use crate::ptr::GuestPtr;

/// `rmm` and `rup` of the SDK's `ole2ver.h`: every 32-bit OLE since 1996.
const VERSION: u32 = 23 << 16 | 639;

/// `DWORD CoBuildVersion(void)`
#[unsafe(no_mangle)]
pub extern "system" fn CoBuildVersion() -> u32 {
    VERSION
}

/// `DWORD OleBuildVersion(void)`
#[unsafe(no_mangle)]
pub extern "system" fn OleBuildVersion() -> u32 {
    VERSION
}

/// `HRESULT CoAllowSetForegroundWindow(IUnknown *pUnk, LPVOID lpvReserved)`:
/// asks the object's `IForegroundTransfer`, which a proxy for another
/// process has; minwine has none, so what is left is a program's own.
#[unsafe(no_mangle)]
pub extern "system" fn CoAllowSetForegroundWindow(object: GuestPtr<IUnknown>, reserved: GuestPtr<u8>) -> u32 {
    if !reserved.is_null() || object.is_null() {
        return hr::E_INVALIDARG;
    }
    match object.query::<IForegroundTransfer>() {
        Ok(transfer) => transfer.ptr().allow_foreground_transfer(GuestPtr::null()),
        Err(e) => e,
    }
}

/// `BOOL CoDosDateTimeToFileTime(WORD nDosDate, WORD nDosTime, FILETIME
/// *lpFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn CoDosDateTimeToFileTime(date: u16, time: u16, out: GuestPtr<FileTime>) -> u32 {
    match dosdate::to_filetime(date, time) {
        Some(t) if !out.is_null() => {
            out.write(file_time(t));
            1
        }
        _ => 0,
    }
}

/// `BOOL CoFileTimeToDosDateTime(FILETIME *lpFileTime, LPWORD lpDosDate,
/// LPWORD lpDosTime)`
#[unsafe(no_mangle)]
pub extern "system" fn CoFileTimeToDosDateTime(
    from: GuestPtr<FileTime>,
    date: GuestPtr<u16>,
    time: GuestPtr<u16>,
) -> u32 {
    if from.is_null() || date.is_null() || time.is_null() {
        return 0;
    }
    let FileTime { low_date_time, high_date_time } = from.read();
    let t = u64::from(low_date_time) | u64::from(high_date_time) << 32;
    let Some((d, t)) = dosdate::from_filetime(t) else { return 0 };
    date.write(d);
    time.write(t);
    1
}

/// `HINSTANCE CoLoadLibrary(LPOLESTR lpszLibName, BOOL bAutoFree)`:
/// `LoadLibraryEx`, here with the DLL's own folder first (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CoLoadLibrary(name: GuestPtr<u16>, _auto_free: u32) -> HModule {
    const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 8;
    k::LoadLibraryExW(name, Handle::NULL, LOAD_WITH_ALTERED_SEARCH_PATH)
}

/// `void CoFreeLibrary(HINSTANCE hInst)`
#[unsafe(no_mangle)]
pub extern "system" fn CoFreeLibrary(module: HModule) {
    k::FreeLibrary(module);
}
