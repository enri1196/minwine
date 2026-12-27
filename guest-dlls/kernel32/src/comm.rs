//! The communication functions that are kernel32's own (D1305): device
//! definition strings, and what a device's configuration DLL would do.

use guest_common::ptr::{self, GuestPtr, GuestSlice};
use nt_types::serial::{Dcb, SerialTimeouts};
use nt_types::{Ptr, SPtr, narrow, wide};

use crate::ERROR_INVALID_PARAMETER;
use crate::nt::fail;

/// `BOOL BuildCommDCBAndTimeoutsW(LPCWSTR lpDef, LPDCB lpDCB, LPCOMMTIMEOUTS
/// lpCommTimeouts)`: the members `lpDef` names; a string that is no
/// definition is `ERROR_INVALID_PARAMETER` and changes nothing (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn BuildCommDCBAndTimeoutsW(def: Ptr, dcb: Ptr, timeouts: Ptr) -> u32 {
    let def = wide(def);
    let dcb = GuestPtr::<Dcb>::new(wide(dcb));
    if def == 0 || dcb.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let text = GuestSlice::new(GuestPtr::<u16>::new(def), ptr::wcslen(def));
    let Some((new, times)) = rtl::comm::build(text.iter(), &dcb.read()) else {
        return fail(ERROR_INVALID_PARAMETER);
    };
    dcb.write(new);
    if let Some(t) = times.filter(|_| timeouts != 0) {
        GuestPtr::<SerialTimeouts>::new(wide(timeouts)).write(t);
    }
    1
}

/// `BOOL BuildCommDCBAndTimeoutsA(LPCSTR lpDef, LPDCB lpDCB, LPCOMMTIMEOUTS
/// lpCommTimeouts)`
#[unsafe(no_mangle)]
pub extern "system" fn BuildCommDCBAndTimeoutsA(def: Ptr, dcb: Ptr, timeouts: Ptr) -> u32 {
    crate::with_wide(wide(def), |w| BuildCommDCBAndTimeoutsW(narrow(w), dcb, timeouts).into()) as u32
}

/// `BOOL BuildCommDCBW(LPCWSTR lpDef, LPDCB lpDCB)`
#[unsafe(no_mangle)]
pub extern "system" fn BuildCommDCBW(def: Ptr, dcb: Ptr) -> u32 {
    BuildCommDCBAndTimeoutsW(def, dcb, 0)
}

/// `BOOL BuildCommDCBA(LPCSTR lpDef, LPDCB lpDCB)`
#[unsafe(no_mangle)]
pub extern "system" fn BuildCommDCBA(def: Ptr, dcb: Ptr) -> u32 {
    BuildCommDCBAndTimeoutsA(def, dcb, 0)
}

/// `BOOL CommConfigDialogW(LPCWSTR lpszName, HWND hWnd, LPCOMMCONFIG lpCC)`:
/// the dialog is in a DLL of the device's vendor (Learn). No device has one
/// here, so this and the functions for its defaults fail (D1305), as this one
/// does on Windows for a port that is not there (D1416; the others' error is
/// inferred from it).
#[unsafe(no_mangle)]
pub extern "system" fn CommConfigDialogW(_name: Ptr, _window: SPtr, _config: Ptr) -> u32 {
    fail(ERROR_INVALID_PARAMETER)
}

/// `BOOL CommConfigDialogA(LPCSTR lpszName, HWND hWnd, LPCOMMCONFIG lpCC)`
#[unsafe(no_mangle)]
pub extern "system" fn CommConfigDialogA(_name: Ptr, _window: SPtr, _config: Ptr) -> u32 {
    fail(ERROR_INVALID_PARAMETER)
}

/// `BOOL GetDefaultCommConfigW(LPCWSTR lpszName, LPCOMMCONFIG lpCC, LPDWORD
/// lpdwSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDefaultCommConfigW(_name: Ptr, _config: Ptr, _size: Ptr) -> u32 {
    fail(ERROR_INVALID_PARAMETER)
}

/// `BOOL GetDefaultCommConfigA(LPCSTR lpszName, LPCOMMCONFIG lpCC, LPDWORD
/// lpdwSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDefaultCommConfigA(_name: Ptr, _config: Ptr, _size: Ptr) -> u32 {
    fail(ERROR_INVALID_PARAMETER)
}

/// `BOOL SetDefaultCommConfigW(LPCWSTR lpszName, LPCOMMCONFIG lpCC, DWORD
/// dwSize)`
#[unsafe(no_mangle)]
pub extern "system" fn SetDefaultCommConfigW(_name: Ptr, _config: Ptr, _size: u32) -> u32 {
    fail(ERROR_INVALID_PARAMETER)
}

/// `BOOL SetDefaultCommConfigA(LPCSTR lpszName, LPCOMMCONFIG lpCC, DWORD
/// dwSize)`
#[unsafe(no_mangle)]
pub extern "system" fn SetDefaultCommConfigA(_name: Ptr, _config: Ptr, _size: u32) -> u32 {
    fail(ERROR_INVALID_PARAMETER)
}
