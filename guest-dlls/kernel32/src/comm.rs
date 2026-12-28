//! The communication functions that are kernel32's own (D1305): device
//! definition strings, and what a device's configuration DLL would do.

use guest_common::hwnd::Hwnd;
use nt_types::serial::{CommConfig, Dcb, SerialTimeouts};

use crate::error::*;
use crate::ptr::GuestPtr;
use crate::text::{Char, Text};

/// `BuildCommDCBAndTimeouts`, in either character. Nothing is held while the
/// program's structures are written.
fn build<T: Char>(def: GuestPtr<T>, dcb: GuestPtr<Dcb>, timeouts: GuestPtr<SerialTimeouts>) -> R<()> {
    let (def, dcb) = (given(def)?, given(dcb)?);
    let old = dcb.read();
    let made = Text::new(def).map(|def| rtl::comm::build(def.units().iter().copied(), &old))?;
    let (new, times) = made.ok_or(Win32::INVALID_PARAMETER)?;
    dcb.write(new);
    if let Some(times) = times.filter(|_| !timeouts.is_null()) {
        timeouts.write(times);
    }
    Ok(())
}

/// `BOOL BuildCommDCBAndTimeoutsW(LPCWSTR lpDef, LPDCB lpDCB, LPCOMMTIMEOUTS
/// lpCommTimeouts)`: the members `lpDef` names; a string that is no
/// definition is `ERROR_INVALID_PARAMETER` and changes nothing (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn BuildCommDCBAndTimeoutsW(
    def: GuestPtr<u16>,
    dcb: GuestPtr<Dcb>,
    timeouts: GuestPtr<SerialTimeouts>,
) -> u32 {
    boolean(build(def, dcb, timeouts))
}

/// `BOOL BuildCommDCBAndTimeoutsA(LPCSTR lpDef, LPDCB lpDCB, LPCOMMTIMEOUTS
/// lpCommTimeouts)`
#[unsafe(no_mangle)]
pub extern "system" fn BuildCommDCBAndTimeoutsA(
    def: GuestPtr<u8>,
    dcb: GuestPtr<Dcb>,
    timeouts: GuestPtr<SerialTimeouts>,
) -> u32 {
    boolean(build(def, dcb, timeouts))
}

/// `BOOL BuildCommDCBW(LPCWSTR lpDef, LPDCB lpDCB)`
#[unsafe(no_mangle)]
pub extern "system" fn BuildCommDCBW(def: GuestPtr<u16>, dcb: GuestPtr<Dcb>) -> u32 {
    boolean(build(def, dcb, GuestPtr::null()))
}

/// `BOOL BuildCommDCBA(LPCSTR lpDef, LPDCB lpDCB)`
#[unsafe(no_mangle)]
pub extern "system" fn BuildCommDCBA(def: GuestPtr<u8>, dcb: GuestPtr<Dcb>) -> u32 {
    boolean(build(def, dcb, GuestPtr::null()))
}

/// What the functions of a vendor's DLL answer.
fn no_vendor() -> u32 {
    boolean(Err(Win32::INVALID_PARAMETER))
}

/// `BOOL CommConfigDialogW(LPCWSTR lpszName, HWND hWnd, LPCOMMCONFIG lpCC)`:
/// the dialog is in a DLL of the device's vendor (Learn). No device has one
/// here, so this and the functions for its defaults fail (D1305), as this one
/// does on Windows for a port that is not there (D1416; the others' error is
/// inferred from it).
#[unsafe(no_mangle)]
pub extern "system" fn CommConfigDialogW(_name: GuestPtr<u16>, _window: Hwnd, _config: GuestPtr<CommConfig>) -> u32 {
    no_vendor()
}

/// `BOOL CommConfigDialogA(LPCSTR lpszName, HWND hWnd, LPCOMMCONFIG lpCC)`
#[unsafe(no_mangle)]
pub extern "system" fn CommConfigDialogA(_name: GuestPtr<u8>, _window: Hwnd, _config: GuestPtr<CommConfig>) -> u32 {
    no_vendor()
}

/// `BOOL GetDefaultCommConfigW(LPCWSTR lpszName, LPCOMMCONFIG lpCC, LPDWORD
/// lpdwSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDefaultCommConfigW(
    _name: GuestPtr<u16>,
    _config: GuestPtr<CommConfig>,
    _size: GuestPtr<u32>,
) -> u32 {
    no_vendor()
}

/// `BOOL GetDefaultCommConfigA(LPCSTR lpszName, LPCOMMCONFIG lpCC, LPDWORD
/// lpdwSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDefaultCommConfigA(
    _name: GuestPtr<u8>,
    _config: GuestPtr<CommConfig>,
    _size: GuestPtr<u32>,
) -> u32 {
    no_vendor()
}

/// `BOOL SetDefaultCommConfigW(LPCWSTR lpszName, LPCOMMCONFIG lpCC, DWORD
/// dwSize)`
#[unsafe(no_mangle)]
pub extern "system" fn SetDefaultCommConfigW(_name: GuestPtr<u16>, _config: GuestPtr<CommConfig>, _size: u32) -> u32 {
    no_vendor()
}

/// `BOOL SetDefaultCommConfigA(LPCSTR lpszName, LPCOMMCONFIG lpCC, DWORD
/// dwSize)`
#[unsafe(no_mangle)]
pub extern "system" fn SetDefaultCommConfigA(_name: GuestPtr<u8>, _config: GuestPtr<CommConfig>, _size: u32) -> u32 {
    no_vendor()
}
