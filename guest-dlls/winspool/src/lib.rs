//! Our winspool.drv (M9 Task 46, D753 §8): the seven functions SumatraPDF
//! 3.6.1 imports, answering as a machine with no printer installed.
//!
//! minwine has no spooler and no printer device contexts, so no printer
//! exists and no printer handle can be made:
//! - `EnumPrintersW` lists none;
//! - `GetDefaultPrinterW` finds none (`ERROR_FILE_NOT_FOUND`, Learn's
//!   answer when there is no default printer);
//! - `OpenPrinterW` and `DeviceCapabilitiesW` find no printer of the name
//!   (`ERROR_INVALID_PRINTER_NAME`);
//! - `ClosePrinter`, `GetPrinterW` and `DocumentPropertiesW` get no valid
//!   handle (`ERROR_INVALID_HANDLE`).
//!
//! Each is a failure Learn documents for the function. Windows gives these
//! codes for a missing printer name and a NULL handle (D756, observed on a
//! machine with a printer); `GetDefaultPrinterW` and `EnumPrintersW` on a
//! machine without one are inferred.
//! comdlg32's print dialogs ask these functions (D753 §8).

#![no_std]
#![allow(non_snake_case)]

mod ptr;

use guest_common::handle_types;
use guest_common::hwnd::Hwnd;
use guest_common::ptr::{GuestPtr, set_last_error};
use guest_common::win32::Win32;
use nt_types::abi::DevModeW;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

// Each export at its Windows ordinal (`exports.def`): an assembly label
// that jumps to the Rust function, as xinput1_4's and ws2_32's (D321).
guest_common::own_entry! {
    ClosePrinter,
    DeviceCapabilitiesW,
    DocumentPropertiesW,
    GetDefaultPrinterW,
    EnumPrintersW,
    GetPrinterW,
    OpenPrinterW,
}

const ERROR_INVALID_LEVEL: Win32 = Win32(124);
const ERROR_INVALID_PRINTER_NAME: Win32 = Win32(1801);

handle_types! {
    /// A printer's `HANDLE`. minwine hands out none.
    HPrinter;
}

/// `PRINTER_DEFAULTSW`, which is not read.
pub enum PrinterDefaults {}

/// Fail with `error`: `FALSE`, or the value a function answers on failure.
fn fail<T>(error: Win32, value: T) -> T {
    set_last_error(error.0);
    value
}

/// `BOOL EnumPrintersW(DWORD Flags, LPWSTR Name, DWORD Level, LPBYTE
/// pPrinterEnum, DWORD cbBuf, LPDWORD pcbNeeded, LPDWORD pcReturned)`:
/// none, at any of the levels Learn lists (1, 2, 4, 5): TRUE with
/// `*pcbNeeded` and `*pcReturned` 0. Another level is
/// `ERROR_INVALID_LEVEL`; a NULL count pointer `ERROR_INVALID_PARAMETER`
/// (inferred).
pub extern "system" fn EnumPrintersW(
    _flags: u32,
    _name: GuestPtr<u16>,
    level: u32,
    _buffer: GuestPtr<u8>,
    _size: u32,
    needed: GuestPtr<u32>,
    returned: GuestPtr<u32>,
) -> u32 {
    if !matches!(level, 1 | 2 | 4 | 5) {
        return fail(ERROR_INVALID_LEVEL, 0);
    }
    if needed.is_null() || returned.is_null() {
        return fail(Win32::INVALID_PARAMETER, 0);
    }
    needed.write(0);
    returned.write(0);
    1
}

/// `BOOL GetDefaultPrinterW(LPWSTR pszBuffer, LPDWORD pcchBuffer)`: there is
/// no default printer, `ERROR_FILE_NOT_FOUND` (Learn); the buffer and its
/// size are left as they are (inferred). A NULL `pcchBuffer` is
/// `ERROR_INVALID_PARAMETER` (inferred).
pub extern "system" fn GetDefaultPrinterW(_buffer: GuestPtr<u16>, size: GuestPtr<u32>) -> u32 {
    if size.is_null() {
        return fail(Win32::INVALID_PARAMETER, 0);
    }
    fail(Win32::FILE_NOT_FOUND, 0)
}

/// `BOOL OpenPrinterW(LPWSTR pPrinterName, LPHANDLE phPrinter,
/// LPPRINTER_DEFAULTSW pDefault)`: no printer of any name, the local print
/// server (NULL) included (inferred); `*phPrinter` is NULL.
pub extern "system" fn OpenPrinterW(
    _name: GuestPtr<u16>,
    printer: GuestPtr<HPrinter>,
    _defaults: GuestPtr<PrinterDefaults>,
) -> u32 {
    if !printer.is_null() {
        printer.write(HPrinter::NULL);
    }
    fail(ERROR_INVALID_PRINTER_NAME, 0)
}

/// `BOOL ClosePrinter(HANDLE hPrinter)`: no printer handle exists.
pub extern "system" fn ClosePrinter(_printer: HPrinter) -> u32 {
    fail(Win32::INVALID_HANDLE, 0)
}

/// `BOOL GetPrinterW(HANDLE hPrinter, DWORD Level, LPBYTE pPrinter, DWORD
/// cbBuf, LPDWORD pcbNeeded)`: no printer handle exists.
pub extern "system" fn GetPrinterW(
    _printer: HPrinter,
    _level: u32,
    _buffer: GuestPtr<u8>,
    _size: u32,
    _needed: GuestPtr<u32>,
) -> u32 {
    fail(Win32::INVALID_HANDLE, 0)
}

/// `LONG DocumentPropertiesW(HWND hWnd, HANDLE hPrinter, LPWSTR
/// pDeviceName, PDEVMODEW pDevModeOutput, PDEVMODEW pDevModeInput, DWORD
/// fMode)`: -1 with `ERROR_INVALID_HANDLE`, no printer handle existing
/// (D756, observed with a NULL handle and a missing name).
pub extern "system" fn DocumentPropertiesW(
    _hwnd: Hwnd,
    _printer: HPrinter,
    _device: GuestPtr<u16>,
    _output: GuestPtr<DevModeW>,
    _input: GuestPtr<DevModeW>,
    _mode: u32,
) -> i32 {
    fail(Win32::INVALID_HANDLE, -1)
}

/// `int DeviceCapabilitiesW(LPCWSTR pDevice, LPCWSTR pPort, WORD
/// fwCapability, LPWSTR pOutput, const DEVMODEW *pDevMode)`: -1, no printer
/// of the name (D753 §8).
pub extern "system" fn DeviceCapabilitiesW(
    _device: GuestPtr<u16>,
    _port: GuestPtr<u16>,
    _capability: u16,
    _output: GuestPtr<u16>,
    _devmode: GuestPtr<DevModeW>,
) -> i32 {
    fail(ERROR_INVALID_PRINTER_NAME, -1)
}
