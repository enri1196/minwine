//! Our comdlg32.dll (M9 Task 46, D753): the common dialogs the M9 target
//! set calls, built from user32's own controls in templates made in code.
//!
//! - [`file`]: the file dialog's engine, which three ways in share:
//!   [`ofn`]'s `GetOpenFileName` and `GetSaveFileName` (A and W), and
//!   [`com`]'s `FileOpenDialog` and `FileSaveDialog` classes.
//! - [`color`]: `ChooseColor`; [`font`]: `ChooseFont`.
//! - [`print`]: `PrintDlg` and `PrintDlgEx`, over winspool's machine with
//!   no printer installed (D753 §8).
//! - `CommDlgExtendedError`, per thread (D753 §3, inferred).
//!
//! The pure rules (filters, names, results, colours, sizes) are the host
//! crate `commdlg`'s.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod color;
mod com;
mod file;
mod font;
mod imports;
mod ofn;
mod print;
mod prop;
mod ptr;
mod text;
mod tpl;

use core::sync::atomic::{AtomicU32, Ordering};

use imports as k;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

/// The once-a-process diagnostics (D753 §3 "Not built").
pub(crate) static NOTED: guest_common::log::Once = guest_common::log::Once::new();

/// `STATUS_ACCESS_VIOLATION`.
const ACCESS_VIOLATION: u32 = 0xC000_0005;

/// Fault as Windows does on a NULL structure or array it reads without a
/// check (D756): the guest's access violation, raised without reading
/// NULL (as bcrypt's probes do).
pub(crate) fn fault() {
    k::RtlRaiseStatus(ACCESS_VIOLATION);
}

/// One diagnostic line a process for `bit`.
pub(crate) fn not_built(bit: u64, what: &[u8]) {
    NOTED.log(bit, &[b"comdlg32: ", what, b" not built yet (D753)"]);
}

// ------------------------------------------------------------ CommDlgExtendedError

/// `TLS_OUT_OF_INDEXES`, and the slot before the first error is set.
const NO_SLOT: u32 = u32::MAX;

/// The TLS slot of the thread's last common-dialog error (D753 §3,
/// inferred: per thread).
static SLOT: AtomicU32 = AtomicU32::new(NO_SLOT);

fn slot() -> Option<u32> {
    let s = SLOT.load(Ordering::Acquire);
    if s != NO_SLOT {
        return Some(s);
    }
    let n = k::TlsAlloc();
    if n == NO_SLOT {
        return None;
    }
    match SLOT.compare_exchange(NO_SLOT, n, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => Some(n),
        Err(other) => {
            k::TlsFree(n);
            Some(other)
        }
    }
}

/// Set the calling thread's `CommDlgExtendedError` value.
pub(crate) fn set_error(e: u32) {
    if e == 0 && SLOT.load(Ordering::Acquire) == NO_SLOT {
        return;
    }
    if let Some(s) = slot() {
        let last = ptr::last_error();
        k::TlsSetValue(s, u64::from(e));
        ptr::set_last_error(last);
    }
}

/// `DWORD CommDlgExtendedError(void)`: the calling thread's last common
/// dialog error, 0 after a success or a cancel.
#[unsafe(no_mangle)]
pub extern "system" fn CommDlgExtendedError() -> u32 {
    let s = SLOT.load(Ordering::Acquire);
    if s == NO_SLOT {
        return 0;
    }
    let last = ptr::last_error();
    let v = k::TlsGetValue(s) as u32;
    ptr::set_last_error(last);
    v
}

// ------------------------------------------------------------ COM

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`.
#[unsafe(no_mangle)]
pub extern "system" fn DllGetClassObject(clsid: u64, iid: u64, out: u64) -> u32 {
    com::get_class_object(clsid, iid, out)
}

/// `HRESULT DllCanUnloadNow(void)`.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> u32 {
    com::can_unload_now()
}
