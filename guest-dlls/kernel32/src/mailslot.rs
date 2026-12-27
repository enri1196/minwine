//! Mailslots (M11, D1304): Win32's functions over ntdll's
//! `NtCreateMailslotFile` and the two information classes (D1301).

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::abi::{FileMailslotQueryInformation, IoStatusBlock, ObjectAttributes, SecurityAttributes};
use nt_types::file::{access as acc, info_class as ic};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

use crate::imports;
use crate::nt::{NtPath, bool_of, err, fail};

const INVALID_HANDLE_VALUE: u64 = u64::MAX;
/// `MAILSLOT_WAIT_FOREVER`.
const WAIT_FOREVER: u32 = u32::MAX;
const OBJ_CASE_INSENSITIVE: u32 = 0x40;
const OBJ_INHERIT: u32 = 2;

/// A time-out in milliseconds as `ReadTimeout`: relative, in 100 ns units; the
/// longest one waits for ever.
fn ticks(ms: u32) -> i64 {
    if ms == WAIT_FOREVER { i64::MIN } else { -10_000 * i64::from(ms) }
}

/// `HANDLE CreateMailslotW(LPCWSTR lpName, DWORD nMaxMessageSize, DWORD
/// lReadTimeout, LPSECURITY_ATTRIBUTES lpSecurityAttributes)`: an overlapped
/// handle that reads (Learn). A name that is not `\\.\mailslot\...` is
/// ERROR_INVALID_NAME and one that exists ERROR_ALREADY_EXISTS (both
/// inferred: Learn gives no codes); no name is ERROR_PATH_NOT_FOUND (known
/// only from Wine), and so is a name longer than a path may be (D1416: 257
/// characters are taken, 300 are not; that the limit is `MAX_PATH` is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CreateMailslotW(name: Ptr, max_message: u32, timeout: u32, sa: Ptr) -> u64 {
    const MAX_PATH: usize = 260;
    if name != 0 && ptr::wcslen(wide(name)) >= MAX_PATH {
        fail(err::PATH_NOT_FOUND);
        return INVALID_HANDLE_VALUE;
    }
    let mut path = match NtPath::new(wide(name)) {
        Ok(p) => p,
        Err(_) => {
            fail(err::PATH_NOT_FOUND);
            return INVALID_HANDLE_VALUE;
        }
    };
    let sa = GuestPtr::<SecurityAttributes>::new(wide(sa));
    let mut oa = ObjectAttributes::new(addr_of(&mut path.us), OBJ_CASE_INSENSITIVE);
    if !sa.is_null() {
        if field!(sa, SecurityAttributes.inherit_handle).read() != 0 {
            oa.attributes |= OBJ_INHERIT;
        }
        oa.security_descriptor = field!(sa, SecurityAttributes.security_descriptor).read();
    }
    let (mut h, mut iosb, mut wait) = (0u64, IoStatusBlock::default(), ticks(timeout));
    let s = imports::NtCreateMailslotFile(
        addr_of(&mut h),
        acc::GENERIC_READ | acc::SYNCHRONIZE | acc::WRITE_DAC,
        addr_of(&mut oa),
        addr_of(&mut iosb),
        0,
        0,
        max_message,
        addr_of(&mut wait),
    );
    if bool_of(s) == 0 { INVALID_HANDLE_VALUE } else { h }
}

/// `HANDLE CreateMailslotA(LPCSTR lpName, ...)`: as [`CreateMailslotW`].
#[unsafe(no_mangle)]
pub extern "system" fn CreateMailslotA(name: Ptr, max_message: u32, timeout: u32, sa: Ptr) -> u64 {
    match crate::wide(wide(name)) {
        Ok(w) => CreateMailslotW(narrow(w.as_ref().map_or(0, |w| w.addr())), max_message, timeout, sa),
        Err(()) => {
            fail(err::NOT_ENOUGH_MEMORY);
            INVALID_HANDLE_VALUE
        }
    }
}

/// `BOOL GetMailslotInfo(HANDLE hMailslot, LPDWORD lpMaxMessageSize, LPDWORD
/// lpNextSize, LPDWORD lpMessageCount, LPDWORD lpReadTimeout)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetMailslotInfo(h: SPtr, max_message: Ptr, next: Ptr, count: Ptr, timeout: Ptr) -> u32 {
    let (mut info, mut iosb) = (FileMailslotQueryInformation::default(), IoStatusBlock::default());
    let s = imports::NtQueryInformationFile(
        wide_s(h),
        addr_of(&mut iosb),
        addr_of(&mut info),
        size_of::<FileMailslotQueryInformation>() as u32,
        ic::FILE_MAILSLOT_QUERY_INFORMATION,
    );
    if bool_of(s) == 0 {
        return 0;
    }
    // Both of NT's times without bound (D1301).
    let wait = match info.read_timeout {
        i64::MIN | -1 => WAIT_FOREVER,
        t => (t.unsigned_abs() / 10_000).min(WAIT_FOREVER.into()) as u32,
    };
    for (out, value) in [
        (max_message, info.maximum_message_size),
        (next, info.next_message_size),
        (count, info.messages_available),
        (timeout, wait),
    ] {
        let out = GuestPtr::<u32>::new(wide(out));
        if !out.is_null() {
            out.write(value);
        }
    }
    1
}

/// `BOOL SetMailslotInfo(HANDLE hMailslot, DWORD lReadTimeout)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetMailslotInfo(h: SPtr, timeout: u32) -> u32 {
    // `FILE_MAILSLOT_SET_INFORMATION`: a pointer to the time.
    let mut wait = ticks(timeout);
    let (mut info, mut iosb) = (narrow(addr_of(&mut wait)), IoStatusBlock::default());
    bool_of(imports::NtSetInformationFile(
        wide_s(h),
        addr_of(&mut iosb),
        addr_of(&mut info),
        size_of::<Ptr>() as u32,
        ic::FILE_MAILSLOT_SET_INFORMATION,
    ))
}
