//! The registry calls ntdll can make of others (D1301): hives loaded and
//! unloaded with flags, and keys opened in a transaction. No transaction can
//! exist (D307).

use nt_types::{NtStatus, Ptr, SPtr, Sysno, wide, wide_s};

use super::{code, take};
use crate::stubs::call;

/// `CM_EXTENDED_PARAMETER_TYPE`: the parameters `NtLoadKey3` knows.
const TRUST_CLASS_KEY: u64 = 1;
const EVENT: u64 = 2;
const FILE_ACCESS_TOKEN: u64 = 3;
/// `REG_FORCE_UNLOAD`.
const FORCE_UNLOAD: u32 = 1;

/// The status of a key call for the transaction `h`, as
/// `NtCreateKeyTransacted`'s.
fn no_transaction(h: u64) -> u32 {
    if h == 0 { NtStatus::INVALID_TRANSACTION.0 } else { NtStatus::INVALID_HANDLE.0 }
}

/// The trust class key and the event of `count` `CM_EXTENDED_PARAMETER`s at
/// `at`: a type in the first byte, then the value 8 bytes in. One of another
/// type, or given twice, is `STATUS_INVALID_PARAMETER_4` (phnt).
fn parameters(at: u64, count: u32) -> Result<(u64, u64), NtStatus> {
    let mut found = [None; 4];
    for i in 0..u64::from(count) {
        let mut p = [0u8; 16];
        take(at.wrapping_add(16 * i), &mut p)?;
        let [head, value] = [0, 8].map(|o| p[o..].first_chunk().map_or(0, |b| u64::from_le_bytes(*b)));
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
    Ok((found[TRUST_CLASS_KEY as usize].unwrap_or(0), found[EVENT as usize].unwrap_or(0)))
}

super::calls! {
    /// `NTSTATUS NtOpenKeyTransacted(PHANDLE KeyHandle, ACCESS_MASK
    /// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, HANDLE
    /// TransactionHandle)`
    fn NtOpenKeyTransacted raw_NtOpenKeyTransacted(_key: Ptr, _access: u32, _attributes: Ptr, transaction: SPtr) {
        no_transaction(wide_s(transaction))
    }
    /// `NTSTATUS NtOpenKeyTransactedEx(PHANDLE KeyHandle, ACCESS_MASK
    /// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, ULONG OpenOptions,
    /// HANDLE TransactionHandle)`
    fn NtOpenKeyTransactedEx raw_NtOpenKeyTransactedEx(
        _key: Ptr, _access: u32, _attributes: Ptr, _options: u32, transaction: SPtr
    ) {
        no_transaction(wide_s(transaction))
    }
    /// `NTSTATUS NtLoadKey2(POBJECT_ATTRIBUTES TargetKey, POBJECT_ATTRIBUTES
    /// SourceFile, ULONG Flags)`: `NtLoadKeyEx` with neither a trust class key,
    /// an event nor a root handle.
    fn NtLoadKey2 raw_NtLoadKey2(target: Ptr, file: Ptr, flags: u32) {
        call(Sysno::NtLoadKeyEx, &[wide(target), wide(file), flags.into(), 0, 0, 0, 0, 0])
    }
    /// `NTSTATUS NtLoadKey3(POBJECT_ATTRIBUTES TargetKey, POBJECT_ATTRIBUTES
    /// SourceFile, ULONG Flags, PCM_EXTENDED_PARAMETER ExtendedParameters,
    /// ULONG ExtendedParameterCount, ACCESS_MASK DesiredAccess, PHANDLE
    /// RootHandle, PVOID Reserved)`
    fn NtLoadKey3 raw_NtLoadKey3(
        target: Ptr, file: Ptr, flags: u32, list: Ptr, count: u32, access: u32, root: Ptr, reserved: Ptr
    ) {
        if reserved != 0 {
            return NtStatus::INVALID_PARAMETER_8.0;
        }
        match parameters(wide(list), count) {
            Err(s) => s.0,
            Ok((trust, event)) => call(
                Sysno::NtLoadKeyEx,
                &[wide(target), wide(file), flags.into(), trust, event, access.into(), wide(root), 0],
            ),
        }
    }
    /// `NTSTATUS NtUnloadKey2(POBJECT_ATTRIBUTES TargetKey, ULONG Flags)`.
    /// `REG_FORCE_UNLOAD` unloads a hive nobody has open; the forcing itself is
    /// not done (`STATUS_NOT_SUPPORTED`).
    fn NtUnloadKey2 raw_NtUnloadKey2(target: Ptr, flags: u32) {
        if flags & !FORCE_UNLOAD != 0 {
            return NtStatus::INVALID_PARAMETER.0;
        }
        match call(Sysno::NtUnloadKey, &[wide(target)]) {
            s if s == NtStatus::CANNOT_DELETE.0 && flags == FORCE_UNLOAD => NtStatus::NOT_SUPPORTED.0,
            s => s,
        }
    }
    /// `NTSTATUS NtLockRegistryKey(HANDLE KeyHandle)`: the hive's pages kept in
    /// memory, for a holder of `SeLockMemoryPrivilege` (inferred).
    fn NtLockRegistryKey raw_NtLockRegistryKey(_key: SPtr) {
        code(Err(NtStatus::PRIVILEGE_NOT_HELD))
    }
}
