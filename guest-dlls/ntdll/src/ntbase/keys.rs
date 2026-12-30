//! The registry calls ntdll can make of others (D1301): hives loaded and
//! unloaded with flags, and keys opened in a transaction. No transaction can
//! exist (D307).

use core::ffi::c_void;

use guest_common::handle::Handle;
use nt_types::NtStatus;
use nt_types::abi::ObjectAttributes;

use super::{code, take};
use crate::ptr::GuestPtr;
use crate::stubs;

/// `CM_EXTENDED_PARAMETER`: a type in the first byte, and the value.
type ExtendedParameter = [u64; 2];

/// `CM_EXTENDED_PARAMETER_TYPE`: the parameters `NtLoadKey3` knows.
const TRUST_CLASS_KEY: u64 = 1;
const EVENT: u64 = 2;
const FILE_ACCESS_TOKEN: u64 = 3;
/// `REG_FORCE_UNLOAD`.
const FORCE_UNLOAD: u32 = 1;

/// The status of an open in a transaction: no handle is one's, and NULL is a bad
/// handle too (run 52106714478, D1417).
const NO_TRANSACTION: NtStatus = NtStatus::INVALID_HANDLE;

/// The trust class key and the event of `count` `CM_EXTENDED_PARAMETER`s at
/// `at`. One of another type, or given twice, is `STATUS_INVALID_PARAMETER_4` (phnt).
fn parameters(at: GuestPtr<ExtendedParameter>, count: u32) -> Result<(Handle, Handle), NtStatus> {
    let mut found = [None; 4];
    for i in 0..count as usize {
        let [head, value] = take(at.add(i))?;
        let slot = found
            .get_mut(head as usize)
            .filter(|s| (TRUST_CLASS_KEY..=FILE_ACCESS_TOKEN).contains(&head) && s.is_none());
        *slot.ok_or(NtStatus::INVALID_PARAMETER_4)? = Some(value);
    }
    // The token a hive's file is opened with: files are opened the same
    // whatever a thread impersonates (D1300), so it would say nothing.
    if found[FILE_ACCESS_TOKEN as usize].is_some() {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    let handle = |kind: u64| found[kind as usize].map_or(Handle::NULL, Handle::from_wide);
    Ok((handle(TRUST_CLASS_KEY), handle(EVENT)))
}

super::calls! {
    /// `NTSTATUS NtOpenKeyTransacted(PHANDLE KeyHandle, ACCESS_MASK
    /// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, HANDLE
    /// TransactionHandle)`
    fn NtOpenKeyTransacted raw_NtOpenKeyTransacted(_key: GuestPtr<Handle>, _access: u32, _attributes: GuestPtr<ObjectAttributes>, _transaction: Handle) {
        NO_TRANSACTION
    }
    /// `NTSTATUS NtOpenKeyTransactedEx(PHANDLE KeyHandle, ACCESS_MASK
    /// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, ULONG OpenOptions,
    /// HANDLE TransactionHandle)`
    fn NtOpenKeyTransactedEx raw_NtOpenKeyTransactedEx(
        _key: GuestPtr<Handle>, _access: u32, _attributes: GuestPtr<ObjectAttributes>, _options: u32, _transaction: Handle
    ) {
        NO_TRANSACTION
    }
    /// `NTSTATUS NtLoadKey2(POBJECT_ATTRIBUTES TargetKey, POBJECT_ATTRIBUTES
    /// SourceFile, ULONG Flags)`: `NtLoadKeyEx` with neither a trust class key,
    /// an event nor a root handle.
    fn NtLoadKey2 raw_NtLoadKey2(target: GuestPtr<ObjectAttributes>, file: GuestPtr<ObjectAttributes>, flags: u32) {
        stubs::NtLoadKeyEx(target, file, flags, Handle::NULL, Handle::NULL, 0, GuestPtr::null(), GuestPtr::null())
    }
    /// `NTSTATUS NtLoadKey3(POBJECT_ATTRIBUTES TargetKey, POBJECT_ATTRIBUTES
    /// SourceFile, ULONG Flags, PCM_EXTENDED_PARAMETER ExtendedParameters,
    /// ULONG ExtendedParameterCount, ACCESS_MASK DesiredAccess, PHANDLE
    /// RootHandle, PVOID Reserved)`
    fn NtLoadKey3 raw_NtLoadKey3(
        target: GuestPtr<ObjectAttributes>, file: GuestPtr<ObjectAttributes>, flags: u32, list: GuestPtr<ExtendedParameter>, count: u32, access: u32, root: GuestPtr<Handle>, reserved: GuestPtr<c_void>
    ) {
        if !reserved.is_null() {
            return NtStatus::INVALID_PARAMETER_8;
        }
        match parameters(list, count) {
            Err(s) => s,
            Ok((trust, event)) => {
                stubs::NtLoadKeyEx(target, file, flags, trust, event, access, root, GuestPtr::null())
            }
        }
    }
    /// `NTSTATUS NtUnloadKey2(POBJECT_ATTRIBUTES TargetKey, ULONG Flags)`.
    /// `REG_FORCE_UNLOAD` unloads a hive nobody has open; the forcing itself is
    /// not done (`STATUS_NOT_SUPPORTED`).
    fn NtUnloadKey2 raw_NtUnloadKey2(target: GuestPtr<ObjectAttributes>, flags: u32) {
        if flags & !FORCE_UNLOAD != 0 {
            return NtStatus::INVALID_PARAMETER;
        }
        match stubs::NtUnloadKey(target) {
            NtStatus::CANNOT_DELETE if flags == FORCE_UNLOAD => NtStatus::NOT_SUPPORTED,
            s => s,
        }
    }
    /// `NTSTATUS NtLockRegistryKey(HANDLE KeyHandle)`: the hive's pages kept in
    /// memory, for a holder of `SeLockMemoryPrivilege` (inferred).
    fn NtLockRegistryKey raw_NtLockRegistryKey(_key: Handle) {
        code(Err(NtStatus::PRIVILEGE_NOT_HELD))
    }
}
