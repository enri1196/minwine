//! What Notepad++'s sender check needs (D543): read-only process tokens
//! (`OpenProcessToken`, `GetTokenInformation` for `TokenIntegrityLevel`, the
//! two SID readers), which advapi32 forwards here as Windows' does through
//! the API sets, and `QueryFullProcessImageNameW`.

use guest_common::ptr::{self, GuestPtr};
use nt_types::NtStatus;
use nt_types::abi::UnicodeString;

use crate::base::{bool_of, fail};
use crate::imports::{self, HeapBlock};

/// `ERROR_CALL_NOT_IMPLEMENTED`: a token class minwine does not answer.
const CALL_NOT_IMPLEMENTED: u32 = 120;

/// OpenProcessToken (D543): through `NtOpenProcessToken`; only query rights
/// are granted.
#[unsafe(no_mangle)]
pub extern "system" fn OpenProcessToken(process: u64, access: u32, token: u64) -> u32 {
    bool_of(imports::NtOpenProcessToken(process, access, token))
}

/// GetTokenInformation (D543): `TokenIntegrityLevel` only; a buffer too
/// small is ERROR_INSUFFICIENT_BUFFER with the size in `ReturnLength`, any
/// other class ERROR_CALL_NOT_IMPLEMENTED.
#[unsafe(no_mangle)]
pub extern "system" fn GetTokenInformation(token: u64, class: u32, info: u64, length: u32, ret: u64) -> u32 {
    let s = imports::NtQueryInformationToken(token, class, info, length, ret);
    if s == NtStatus::NOT_IMPLEMENTED.to_raw() {
        return fail(CALL_NOT_IMPLEMENTED);
    }
    bool_of(s)
}

/// GetSidSubAuthority: the address of the SID's sub-authority `n`, not
/// checked against its count (as on Windows); the last error is 0.
#[unsafe(no_mangle)]
pub extern "system" fn GetSidSubAuthority(sid: u64, n: u32) -> u64 {
    ptr::set_last_error(0);
    sid + 8 + 4 * u64::from(n)
}

/// GetSidSubAuthorityCount: the address of the SID's sub-authority count;
/// the last error is 0.
#[unsafe(no_mangle)]
pub extern "system" fn GetSidSubAuthorityCount(sid: u64) -> u64 {
    ptr::set_last_error(0);
    sid + 1
}

const INVALID_PARAMETER: u32 = 87;
const INSUFFICIENT_BUFFER: u32 = 122;
const NOT_ENOUGH_MEMORY: u32 = 8;

/// QueryFullProcessImageNameW (D543): the main image's path, as
/// `GetModuleFileNameW(0)` gives it in that process, through
/// `NtQueryInformationProcess(ProcessImageFileNameWin32)`. Flags 0 only
/// (`PROCESS_NAME_NATIVE` is ERROR_INVALID_PARAMETER); a buffer too small
/// for the path and its NUL is ERROR_INSUFFICIENT_BUFFER; `*size` becomes
/// the length without the NUL.
#[unsafe(no_mangle)]
pub extern "system" fn QueryFullProcessImageNameW(process: u64, flags: u32, out: u64, size: u64) -> u32 {
    use nt_types::memory::PROCESS_IMAGE_FILE_NAME_WIN32 as CLASS;
    if flags != 0 || size == 0 {
        return fail(INVALID_PARAMETER);
    }
    // The size first: a 0-length query gives it in ReturnLength.
    let mut need = 0u32;
    let s = imports::NtQueryInformationProcess(process, CLASS, 0, 0, ptr::addr_of(&mut need));
    if s != NtStatus::INFO_LENGTH_MISMATCH.to_raw() {
        return bool_of(if NtStatus(s).is_success() { NtStatus::UNSUCCESSFUL.to_raw() } else { s });
    }
    let Some(name) = HeapBlock::new(u64::from(need)) else {
        return fail(NOT_ENOUGH_MEMORY);
    };
    let buf = name.addr();
    let s = imports::NtQueryInformationProcess(process, CLASS, buf, need, 0);
    if !NtStatus(s).is_success() {
        return bool_of(s);
    }
    // A `UNICODE_STRING`, its text after it in the block.
    let name = GuestPtr::<UnicodeString>::new(buf).read();
    let units = u32::from(name.length) / 2;
    let text = name.buffer.addr();
    if units + 1 > ptr::read_u32(size) {
        return fail(INSUFFICIENT_BUFFER);
    }
    let (text, dst) = (GuestPtr::<u16>::new(text), GuestPtr::<u16>::new(out));
    for i in 0..units as usize {
        dst.add(i).write(text.add(i).read());
    }
    dst.add(units as usize).write(0);
    ptr::write_u32(size, units);
    1
}
