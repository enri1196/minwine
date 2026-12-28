//! Keys' security descriptors and changes, and flushing (D306, D307).

use core::sync::atomic::AtomicU64;

use guest_common::ptr::gate_call;
use nt_types::abi::{IoStatusBlock, SecurityDescriptor};
use nt_types::registry::notify;
use nt_types::{NtStatus, RawCall, Sysno};

use super::key::Key;
use crate::answer::*;
use crate::handle::{HKey, Handle};
use crate::nt::{IoContext, imports as ntdll};
use crate::ptr::{FnPtr, GuestPtr};
use crate::text::touch_out;

/// The parts `info` of `key`'s security descriptor to the `room` bytes at `to`, and how many
/// they are to `size`. ntdll has no function for it: the call is minwine's own (D307).
pub fn key_security(
    key: HKey,
    info: u32,
    to: GuestPtr<SecurityDescriptor>,
    room: u32,
    size: GuestPtr<u32>,
) -> NtStatus {
    let arguments = [key.wide(), info.into(), to.addr(), room.into(), size.addr()];
    gate_call(&RawCall::new(Sysno::MinwineQueryKeySecurity, &arguments))
}

/// `LSTATUS RegGetKeySecurity(HKEY hKey, SECURITY_INFORMATION SecurityInformation,
/// PSECURITY_DESCRIPTOR pSecurityDescriptor, LPDWORD lpcbSecurityDescriptor)`
#[unsafe(no_mangle)]
pub extern "system" fn RegGetKeySecurity(
    key: HKey,
    info: u32,
    to: GuestPtr<SecurityDescriptor>,
    size: GuestPtr<u32>,
) -> Win32 {
    let ask = || {
        let size = given(size)?;
        touch_out(size);
        let room = size.read();
        check(key_security(Key::of(key)?.handle(), info, to, room, size))
    };
    ask().into()
}

/// `LSTATUS RegSetKeySecurity(HKEY hKey, SECURITY_INFORMATION SecurityInformation,
/// PSECURITY_DESCRIPTOR pSecurityDescriptor)`: one that cannot be read is
/// `ERROR_INVALID_PARAMETER`, as no descriptor is (run B30).
#[unsafe(no_mangle)]
pub extern "system" fn RegSetKeySecurity(key: HKey, info: u32, descriptor: GuestPtr<SecurityDescriptor>) -> Win32 {
    let set = || {
        let descriptor = given(descriptor)?;
        let key = Key::of(key)?;
        let arguments = [key.handle().wide(), info.into(), descriptor.addr()];
        match gate_call(&RawCall::new(Sysno::MinwineSetKeySecurity, &arguments)) {
            NtStatus::ACCESS_VIOLATION => Err(Win32::INVALID_PARAMETER),
            status => check(status),
        }
    };
    set().into()
}

/// The `IO_STATUS_BLOCK` of every request of `RegNotifyChangeKeyValue` that does not wait:
/// the event tells of the change, so no one reads it (D306).
static CHANGE_IOSB: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

/// `LSTATUS RegNotifyChangeKeyValue(HKEY hKey, BOOL bWatchSubtree, DWORD dwNotifyFilter,
/// HANDLE hEvent, BOOL fAsynchronous)`
#[unsafe(no_mangle)]
pub extern "system" fn RegNotifyChangeKeyValue(
    key: HKey,
    tree: u32,
    filter: u32,
    event: Handle,
    asynchronous: u32,
) -> Win32 {
    let watch = || {
        if asynchronous != 0 && event.is_null() {
            return Err(Win32::INVALID_PARAMETER);
        }
        let key = Key::of(key)?;
        let mut own = IoStatusBlock::default();
        let iosb = if asynchronous != 0 { GuestPtr::new(CHANGE_IOSB.as_ptr() as u64) } else { GuestPtr::of(&mut own) };
        check(ntdll::NtNotifyChangeKey(
            key.handle(),
            event,
            FnPtr::null(),
            IoContext::NONE,
            iosb,
            filter & !notify::THREAD_AGNOSTIC,
            (tree != 0).into(),
            GuestPtr::null(),
            0,
            (asynchronous != 0).into(),
        ))
    };
    watch().into()
}

/// `LSTATUS RegFlushKey(HKEY hKey)`
#[unsafe(no_mangle)]
pub extern "system" fn RegFlushKey(key: HKey) -> Win32 {
    Key::of(key).and_then(|key| check(ntdll::NtFlushKey(key.handle()))).into()
}
