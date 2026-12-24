//! `PrintDlgA/W` and `PrintDlgExW` over a machine with no printer
//! installed (D753 §8): winspool finds no default printer and lists
//! none, so no dialog shows and the calls fail as Windows does without a
//! printer (`PDERR_NODEFAULTPRN`). Nothing claims a printer.

use commdlg::err;
use guest_common::field;
use nt_types::abi::{PrintDlgExW, PrintDlgW};

use crate::imports as k;
use crate::ptr::{self, GuestPtr};
use nt_types::Ptr;

const PD_RETURNDEFAULT: u32 = 0x400;
const PRINTER_ENUM_LOCAL: u32 = 0x2;
const PRINTER_ENUM_CONNECTIONS: u32 = 0x4;

const E_FAIL: u32 = 0x8000_4005;
const E_POINTER: u32 = 0x8000_4003;
const E_INVALIDARG: u32 = 0x8007_0057;

/// Whether winspool knows a printer: a default one, or any listed.
fn any_printer() -> bool {
    let mut size = 0u32;
    if k::GetDefaultPrinterW(0, ptr::addr_of(&mut size)) != 0 || size != 0 {
        return true;
    }
    let (mut needed, mut count) = (0u32, 0u32);
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    k::EnumPrintersW(flags, 0, 2, 0, 0, ptr::addr_of(&mut needed), ptr::addr_of(&mut count));
    count != 0 || needed != 0
}

/// The common checks and the answer: the error to report.
fn check(flags: u32, dev_mode: u64, dev_names: u64) -> u32 {
    if flags & PD_RETURNDEFAULT != 0 && (dev_mode != 0 || dev_names != 0) {
        return err::PDERR_RETDEFFAILURE;
    }
    if !any_printer() {
        return err::PDERR_NODEFAULTPRN;
    }
    // A printer winspool knows: never with D753's winspool.
    crate::not_built(0x100, b"the print dialog with a printer installed");
    err::CDERR_INITIALIZATION
}

fn print_dlg(p: u64) -> u32 {
    if p == 0 {
        crate::set_error(err::CDERR_INITIALIZATION);
        return 0;
    }
    let pd = GuestPtr::<PrintDlgW>::new(p);
    if field!(pd, PrintDlgW.struct_size).read() != core::mem::size_of::<PrintDlgW>() as u32 {
        crate::set_error(err::CDERR_STRUCTSIZE);
        return 0;
    }
    let e = check(
        field!(pd, PrintDlgW.flags).read(),
        nt_types::wide(field!(pd, PrintDlgW.dev_mode).read()),
        nt_types::wide(field!(pd, PrintDlgW.dev_names).read()),
    );
    crate::set_error(e);
    0
}

/// `BOOL PrintDlgW(LPPRINTDLGW)`: FALSE with `PDERR_NODEFAULTPRN`, with
/// or without `PD_RETURNDEFAULT` (D753 §8).
#[unsafe(no_mangle)]
pub extern "system" fn PrintDlgW(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    print_dlg(p)
}

/// `BOOL PrintDlgA(LPPRINTDLGA)`: as `PrintDlgW` (the same layout).
#[unsafe(no_mangle)]
pub extern "system" fn PrintDlgA(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    print_dlg(p)
}

/// `HRESULT PrintDlgExW(LPPRINTDLGEXW)`: `E_FAIL` with
/// `PDERR_NODEFAULTPRN` (inferred: Learn lists E_FAIL among its failures);
/// a wrong size is `E_INVALIDARG` (D753 §8). NULL faults, as on Windows
/// (D756, observed).
#[unsafe(no_mangle)]
pub extern "system" fn PrintDlgExW(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    if p == 0 {
        crate::fault();
        return E_POINTER;
    }
    let pd = GuestPtr::<PrintDlgExW>::new(p);
    if field!(pd, PrintDlgExW.struct_size).read() != core::mem::size_of::<PrintDlgExW>() as u32 {
        crate::set_error(err::CDERR_STRUCTSIZE);
        return E_INVALIDARG;
    }
    let e = check(
        field!(pd, PrintDlgExW.flags).read(),
        nt_types::wide(field!(pd, PrintDlgExW.dev_mode).read()),
        nt_types::wide(field!(pd, PrintDlgExW.dev_names).read()),
    );
    crate::set_error(e);
    if e == err::PDERR_RETDEFFAILURE { E_INVALIDARG } else { E_FAIL }
}
