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
//! - `GetFileTitleA/W` (D798 item 8).
//! - [`browse`]: shell32's `SHBrowseForFolder` dialog (D1145).
//!
//! The pure rules (filters, names, results, colours, sizes) are the host
//! crate `commdlg`'s.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod browse;
mod color;
mod com;
mod file;
mod font;
mod handle;
mod imports;
mod items;
mod modal;
mod object;
mod ofn;
mod print;
mod prop;
mod ptr;
mod text;
mod tpl;
mod window;

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::com::IUnknown;
use imports as k;
use nt_types::abi::Guid;
use ptr::GuestPtr;
use text::Text;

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

// shell32, which this DLL imports from, exports both names too, and the
// linker would take its import for the 32-bit export (D1143).
guest_common::own_entry! {
    own_DllGetClassObject => DllGetClassObject,
    own_DllCanUnloadNow => DllCanUnloadNow,
}

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`.
pub extern "system" fn DllGetClassObject(
    clsid: GuestPtr<Guid>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    com::get_class_object(clsid, iid, out)
}

/// `HRESULT DllCanUnloadNow(void)`.
pub extern "system" fn DllCanUnloadNow() -> u32 {
    com::can_unload_now()
}

// ------------------------------------------------------------ titles

/// `short GetFileTitleW(LPCWSTR lpszFile, LPWSTR Buf, WORD cchSize)` (D798
/// item 8): the name of the file without its path (`commdlg::name::
/// file_title`, extension kept, inferred). 0 when it is copied with its
/// NUL; when `cchSize` is too small (Learn: also NULL with 0, to ask), the
/// size needed in characters with the NUL, nothing written; an illegal
/// name (Learn: an unknown result) is -1 (inferred). Nothing touches the
/// common dialog error.
#[unsafe(no_mangle)]
pub extern "system" fn GetFileTitleW(file: GuestPtr<u16>, buf: GuestPtr<u16>, size: u16) -> i16 {
    file_title(Text::W(file), Text::W(buf), size)
}

/// `short GetFileTitleA(LPCSTR lpszFile, LPSTR Buf, WORD cchSize)`: the W
/// form's title in the ANSI code page, sizes in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn GetFileTitleA(file: GuestPtr<u8>, buf: GuestPtr<u8>, size: u16) -> i16 {
    file_title(Text::A(file), Text::A(buf), size)
}

fn file_title(file: Text, buf: Text, size: u16) -> i16 {
    let path = file.read();
    let Some(title) = commdlg::name::file_title(&path) else { return -1 };
    if buf.write(usize::from(size), title) { 0 } else { buf.needed(title).min(i16::MAX as usize) as i16 }
}
