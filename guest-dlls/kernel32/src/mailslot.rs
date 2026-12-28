//! Mailslots (M11, D1304): Win32's functions over ntdll's
//! `NtCreateMailslotFile` and the two information classes (D1301).

use guest_common::field;
use nt_types::abi::{FileMailslotQueryInformation, IoStatusBlock, SecurityAttributes};
use nt_types::file::{access as acc, info_class as ic};

use crate::error::*;
use crate::handle::FileHandle;
use crate::imports;
use crate::nt::{NtPath, OBJ_INHERIT};
use crate::ptr::GuestPtr;
use crate::text::{Char, Text};
use crate::touch;

/// `MAILSLOT_WAIT_FOREVER`.
const WAIT_FOREVER: u32 = u32::MAX;

/// A time-out in milliseconds as `ReadTimeout`: relative, in 100 ns units; the
/// longest one waits for ever.
fn ticks(ms: u32) -> i64 {
    if ms == WAIT_FOREVER { i64::MIN } else { -10_000 * i64::from(ms) }
}

/// `CreateMailslot`, in either character.
fn create<T: Char>(
    name: GuestPtr<T>,
    max_message: u32,
    timeout: u32,
    sa: GuestPtr<SecurityAttributes>,
) -> R<FileHandle> {
    const MAX_PATH: usize = 260;
    // First, while there is nothing that a fault would leave.
    let security = (!sa.is_null()).then(|| {
        let inherit = field!(sa, SecurityAttributes.inherit_handle).read() != 0;
        (inherit, field!(sa, SecurityAttributes.security_descriptor).read())
    });
    touch!(name);
    let name = Text::optional(name)?.ok_or(Win32::PATH_NOT_FOUND)?;
    if name.units().len() >= MAX_PATH {
        return Err(Win32::PATH_NOT_FOUND);
    }
    let mut path = NtPath::new(name.ptr()).map_err(|_| Win32::PATH_NOT_FOUND)?;
    let mut attributes = path.attributes();
    if let Some((inherit, descriptor)) = security {
        attributes.attributes |= if inherit { OBJ_INHERIT } else { 0 };
        attributes.security_descriptor = descriptor;
    }
    let (mut h, mut iosb, mut wait) = (FileHandle::NULL, IoStatusBlock::default(), ticks(timeout));
    check(imports::NtCreateMailslotFile(
        GuestPtr::of(&mut h),
        acc::GENERIC_READ | acc::SYNCHRONIZE | acc::WRITE_DAC,
        GuestPtr::of(&mut attributes),
        GuestPtr::of(&mut iosb),
        0,
        0,
        max_message,
        GuestPtr::of(&mut wait),
    ))?;
    Ok(h)
}

/// `HANDLE CreateMailslotW(LPCWSTR lpName, DWORD nMaxMessageSize, DWORD
/// lReadTimeout, LPSECURITY_ATTRIBUTES lpSecurityAttributes)`: an overlapped
/// handle that reads (Learn). A name that is not `\\.\mailslot\...` is
/// ERROR_INVALID_NAME and one that exists ERROR_ALREADY_EXISTS (both
/// inferred: Learn gives no codes); no name is ERROR_PATH_NOT_FOUND (known
/// only from Wine), and so is a name longer than a path may be (D1416: 257
/// characters are taken, 300 are not; that the limit is `MAX_PATH` is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CreateMailslotW(
    name: GuestPtr<u16>,
    max_message: u32,
    timeout: u32,
    sa: GuestPtr<SecurityAttributes>,
) -> FileHandle {
    or_invalid(create(name, max_message, timeout, sa))
}

/// `HANDLE CreateMailslotA(LPCSTR lpName, ...)`: as [`CreateMailslotW`].
#[unsafe(no_mangle)]
pub extern "system" fn CreateMailslotA(
    name: GuestPtr<u8>,
    max_message: u32,
    timeout: u32,
    sa: GuestPtr<SecurityAttributes>,
) -> FileHandle {
    or_invalid(create(name, max_message, timeout, sa))
}

/// `BOOL GetMailslotInfo(HANDLE hMailslot, LPDWORD lpMaxMessageSize, LPDWORD
/// lpNextSize, LPDWORD lpMessageCount, LPDWORD lpReadTimeout)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetMailslotInfo(
    mailslot: FileHandle,
    max_message: GuestPtr<u32>,
    next: GuestPtr<u32>,
    count: GuestPtr<u32>,
    timeout: GuestPtr<u32>,
) -> u32 {
    let (mut info, mut iosb) = (FileMailslotQueryInformation::default(), IoStatusBlock::default());
    let status = imports::NtQueryInformationFile(
        mailslot,
        GuestPtr::of(&mut iosb),
        GuestPtr::of(&mut info).cast(),
        size_of::<FileMailslotQueryInformation>() as u32,
        ic::FILE_MAILSLOT_QUERY_INFORMATION,
    );
    if let Err(e) = check(status) {
        return boolean(Err(e));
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
        if !out.is_null() {
            out.write(value);
        }
    }
    1
}

/// `BOOL SetMailslotInfo(HANDLE hMailslot, DWORD lReadTimeout)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetMailslotInfo(mailslot: FileHandle, timeout: u32) -> u32 {
    // `FILE_MAILSLOT_SET_INFORMATION`: a pointer to the time.
    let mut wait = ticks(timeout);
    let (mut info, mut iosb) = (GuestPtr::of(&mut wait), IoStatusBlock::default());
    boolean(check(imports::NtSetInformationFile(
        mailslot,
        GuestPtr::of(&mut iosb),
        GuestPtr::of(&mut info).cast(),
        size_of::<GuestPtr<i64>>() as u32,
        ic::FILE_MAILSLOT_SET_INFORMATION,
    )))
}
