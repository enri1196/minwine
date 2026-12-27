//! ole32's own small functions of the COM library (P14, D1319); the rest
//! of them are combase's.

use com::guid::IID_IFOREGROUNDTRANSFER;
use com::hr;
use guest_common::handle::{HModule, Handle};
use guest_common::invoke;
use guest_common::object::{code, query};
use nt_types::abi::IForegroundTransferVtbl;
use nt_types::{Ptr, wide};
use ole_core::dosdate;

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
pub extern "system" fn CoAllowSetForegroundWindow(object: Ptr, reserved: Ptr) -> u32 {
    let object = wide(object);
    if wide(reserved) != 0 || object == 0 {
        return hr::E_INVALIDARG;
    }
    code(
        query(object, &IID_IFOREGROUNDTRANSFER)
            .and_then(|f| invoke!(f.addr(), IForegroundTransferVtbl.allow_foreground_transfer(0u64))),
    )
}

/// `BOOL CoDosDateTimeToFileTime(WORD nDosDate, WORD nDosTime, FILETIME
/// *lpFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn CoDosDateTimeToFileTime(date: u32, time: u32, out: Ptr) -> u32 {
    let out = wide(out);
    match dosdate::to_filetime(date as u16, time as u16) {
        Some(t) if out != 0 => {
            GuestPtr::<u64>::new(out).write(t);
            1
        }
        _ => 0,
    }
}

/// `BOOL CoFileTimeToDosDateTime(FILETIME *lpFileTime, LPWORD lpDosDate,
/// LPWORD lpDosTime)`
#[unsafe(no_mangle)]
pub extern "system" fn CoFileTimeToDosDateTime(from: Ptr, date: Ptr, time: Ptr) -> u32 {
    let (from, date, time) = (wide(from), wide(date), wide(time));
    if from == 0 || date == 0 || time == 0 {
        return 0;
    }
    let Some((d, t)) = dosdate::from_filetime(GuestPtr::<u64>::new(from).read()) else { return 0 };
    GuestPtr::<u16>::new(date).write(d);
    GuestPtr::<u16>::new(time).write(t);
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
pub extern "system" fn CoFreeLibrary(module: Ptr) {
    k::FreeLibrary(wide(module));
}
