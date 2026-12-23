//! `MiniDumpWriteDump` in the 32-bit dbghelp.dll (D1119): not written yet.
//! The x64 writer (`minidump.rs`) reads the x64 CONTEXT, so a crash handler
//! is told that no dump was made.

use nt_types::{Ptr, SPtr};

const ERROR_NOT_SUPPORTED: u32 = 50;

/// `BOOL MiniDumpWriteDump(...)`: FALSE, `ERROR_NOT_SUPPORTED`.
#[unsafe(no_mangle)]
pub extern "system" fn MiniDumpWriteDump(
    _process: SPtr,
    _pid: u32,
    _file: SPtr,
    _dump_type: u32,
    _exception: Ptr,
    _user: Ptr,
    _callback: Ptr,
) -> u32 {
    guest_common::ptr::set_last_error(ERROR_NOT_SUPPORTED);
    0
}
