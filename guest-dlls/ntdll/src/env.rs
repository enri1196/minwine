//! Environment blocks (M4) over `rtl::env`: query, set, expand, create.
//! `Environment == NULL` means the process's block
//! (`RTL_USER_PROCESS_PARAMETERS.Environment`), used under the PEB lock. A
//! changed process block is a new allocation; the old one is freed.

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{RtlUserProcessParameters, UnicodeString};
use rtl::env;

use crate::convert::{RtlMultiByteToUnicodeN, RtlOemToUnicodeN};
use crate::heap::VirtualRegion;
use crate::path::{Scratch, copy_in, scratch};
use crate::process::{RtlAcquirePebLock, RtlReleasePebLock};
use crate::ptr::{self, GuestPtr, GuestSlice, write_ptr};
use crate::strings::set;
use nt_types::Ptr;

/// Longest block followed, in units (bounds a corrupt block).
const MAX_BLOCK_UNITS: usize = 1 << 20;

/// The size in units of the block at `addr`, up to and with the final NUL.
pub(crate) fn block_units(addr: u64) -> usize {
    let units = GuestPtr::<u16>::new(addr);
    let mut i = 0usize;
    while i + 1 < MAX_BLOCK_UNITS {
        if units.add(i).read() == 0 && units.add(i + 1).read() == 0 {
            return i + 2;
        }
        i += 1;
    }
    MAX_BLOCK_UNITS
}

/// The block's bytes. An empty block is a lone NUL pair.
fn block<'a>(addr: u64) -> &'a [u8] {
    ptr::bytes(addr, 2 * block_units(addr))
}

/// `RTL_USER_PROCESS_PARAMETERS.Environment`: the process's block.
fn process_environment() -> GuestPtr<nt_types::Ptr> {
    field!(ptr::process_parameters(), RtlUserProcessParameters.environment)
}

/// The process's block, or `env` if given.
fn which(env: u64) -> u64 {
    if env != 0 { env } else { nt_types::wide(process_environment().read()) }
}

/// The units of a `UNICODE_STRING` (an odd last byte left out), copied
/// into a heap scratch buffer.
fn name_units(s: UnicodeString) -> Option<Scratch> {
    let n = s.length as usize / 2;
    let mut out = scratch(n)?;
    GuestSlice::new(GuestPtr::from(s.buffer), n).read_into(&mut out);
    Some(out)
}

/// UTF-16 units of guest bytes, into a heap scratch buffer.
fn to_units(b: &[u8]) -> Option<Scratch> {
    let mut s = scratch(b.len() / 2)?;
    for (i, u) in s.iter_mut().enumerate() {
        *u = u16::from_le_bytes([b[2 * i], b[2 * i + 1]]);
    }
    Some(s)
}

/// Find the name `n` in the block at `env`: the value's start address and
/// units.
fn lookup(env: u64, n: Option<Scratch>) -> Result<Option<(u64, usize)>, NtStatus> {
    let n = n.ok_or(NtStatus::NO_MEMORY)?;
    let b = block(env);
    Ok(env::find(b, &n).map(|(start, len)| (env + 2 * start as u64, len)))
}

/// The value of the variable `name` in the process's block, copied under
/// the PEB lock; `None` without one.
pub(crate) fn query(name: &[u16]) -> Result<Option<Scratch>, NtStatus> {
    RtlAcquirePebLock();
    let env = which(0);
    let r = match env::find(block(env), name) {
        None => Ok(None),
        Some((start, len)) => match scratch(len) {
            None => Err(NtStatus::NO_MEMORY),
            Some(mut v) => {
                GuestSlice::new(GuestPtr::new(env + 2 * start as u64), len).read_into(&mut v);
                Ok(Some(v))
            }
        },
    };
    RtlReleasePebLock();
    r
}

/// `NTSTATUS RtlQueryEnvironmentVariable_U(PVOID Environment, PCUNICODE_STRING Name,
/// PUNICODE_STRING Value)`: `STATUS_BUFFER_TOO_SMALL` with `Value->Length`
/// set to what is needed.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryEnvironmentVariable_U(environment: Ptr, name: Ptr, value: Ptr) -> u32 {
    let environment = nt_types::wide(environment);
    let name = GuestPtr::<UnicodeString>::new(nt_types::wide(name));
    let value = GuestPtr::<UnicodeString>::new(nt_types::wide(value));
    let lock = environment == 0;
    if lock {
        RtlAcquirePebLock();
    }
    let r = (|| {
        let found = lookup(which(environment), name_units(name.read()))?;
        let (at, len) = found.ok_or(NtStatus::VARIABLE_NOT_FOUND)?;
        let mut v = value.read();
        let bytes = 2 * len;
        if bytes > 0xFFFE {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        v.length = bytes as u16;
        set(value, v);
        if bytes > v.maximum_length as usize {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        ptr::copy(v.buffer.addr(), at, bytes as u64);
        if bytes + 2 <= v.maximum_length as usize {
            GuestPtr::from(v.buffer.add(len)).write(0);
        }
        Ok(())
    })();
    if lock {
        RtlReleasePebLock();
    }
    match r {
        Ok(()) => NtStatus::SUCCESS.to_raw(),
        Err(s) => s.to_raw(),
    }
}

/// `NTSTATUS RtlQueryEnvironmentVariable(PVOID Environment, PCWSTR Name, SIZE_T NameLength,
/// PWSTR Value, SIZE_T ValueLength, PSIZE_T ReturnLength)`: lengths in
/// units; `ReturnLength` is the value's length without the NUL.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryEnvironmentVariable(
    environment: Ptr,
    name: Ptr,
    name_len: Ptr,
    value: Ptr,
    value_len: Ptr,
    ret: Ptr,
) -> u32 {
    let environment = nt_types::wide(environment);
    let name = nt_types::wide(name);
    let name_len = nt_types::wide(name_len);
    let value = nt_types::wide(value);
    let value_len = nt_types::wide(value_len);
    let ret = nt_types::wide(ret);
    let lock = environment == 0;
    if lock {
        RtlAcquirePebLock();
    }
    let r = (|| {
        let n = ptr::bytes(name, 2 * name_len as usize);
        let (at, len) = lookup(which(environment), to_units(n))?.ok_or(NtStatus::VARIABLE_NOT_FOUND)?;
        if ret != 0 {
            write_ptr(ret, len as u64);
        }
        if len as u64 >= value_len {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        ptr::copy(value, at, 2 * len as u64);
        GuestPtr::<u16>::new(value).add(len).write(0);
        Ok(())
    })();
    if lock {
        RtlReleasePebLock();
    }
    match r {
        Ok(()) => NtStatus::SUCCESS.to_raw(),
        Err(s) => s.to_raw(),
    }
}

/// A block of `units` units in fresh pages, as Windows allocates
/// environments.
fn allocate(units: usize) -> Option<VirtualRegion> {
    VirtualRegion::commit(2 * units as u64).ok()
}

/// Release an environment block the caller or the PEB handed back.
fn release(block: u64) {
    drop(VirtualRegion::from_raw(block));
}

/// `NTSTATUS RtlSetEnvironmentVariable(PVOID *Environment, PCUNICODE_STRING Name,
/// PCUNICODE_STRING Value)`: a NULL `Value` removes the variable.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetEnvironmentVariable(environment: Ptr, name: Ptr, value: Ptr) -> u32 {
    let name = GuestPtr::<UnicodeString>::new(nt_types::wide(name));
    let value = GuestPtr::<UnicodeString>::new(nt_types::wide(value));
    let value = (!value.is_null()).then(|| name_units(value.read()));
    set_variable(nt_types::wide(environment), name_units(name.read()), value)
}

/// `NTSTATUS RtlSetEnvironmentVar(PVOID *Environment, PCWSTR Name, SIZE_T
/// NameLength, PCWSTR Value, SIZE_T ValueLength)`: lengths in characters; a
/// NULL `Value` removes the variable.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetEnvironmentVar(
    environment: Ptr,
    name: Ptr,
    name_len: Ptr,
    value: Ptr,
    value_len: Ptr,
) -> u32 {
    let (name_len, value_len) = (nt_types::wide(name_len) as usize, nt_types::wide(value_len) as usize);
    if name_len > MAX_BLOCK_UNITS || (value != 0 && value_len > MAX_BLOCK_UNITS) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let value = (value != 0).then(|| copy_in(nt_types::wide(value), value_len));
    set_variable(nt_types::wide(environment), copy_in(nt_types::wide(name), name_len), value)
}

/// Set the variable `name` to `value`, or remove it for `None`, in the block
/// `*environment`, or the process's for NULL. A text that is itself `None`
/// found no memory.
fn set_variable(environment: u64, name: Option<Scratch>, value: Option<Option<Scratch>>) -> u32 {
    let Some(nu) = name else { return NtStatus::NO_MEMORY.to_raw() };
    if !env::valid_name(&nu) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let vu = match value {
        Some(None) => return NtStatus::NO_MEMORY.to_raw(),
        Some(text) => text,
        None => None,
    };
    let process = environment == 0;
    if process {
        RtlAcquirePebLock();
    }
    let slot = if process { process_environment() } else { GuestPtr::new(environment) };
    let old = slot.read();
    let r = (|| -> Result<(), NtStatus> {
        let b = block(nt_types::wide(old));
        let v = vu.as_deref();
        let units = env::set_len(b, &nu, v);
        let mut new = allocate(units).ok_or(NtStatus::NO_MEMORY)?;
        // The new block, still only `new`'s: its `2 * units` bytes.
        let used = env::set(b, &nu, v, new.as_mut_bytes());
        // The slot's environment now (the PEB's or the caller's).
        slot.write(nt_types::narrow(new.into_raw()));
        if process {
            field!(ptr::process_parameters(), RtlUserProcessParameters.environment_size)
                .write(nt_types::narrow(2 * used as u64));
        }
        release(nt_types::wide(old));
        Ok(())
    })();
    if process {
        RtlReleasePebLock();
    }
    match r {
        Ok(()) => NtStatus::SUCCESS.to_raw(),
        Err(s) => s.to_raw(),
    }
}

/// `NTSTATUS RtlExpandEnvironmentStrings_U(PVOID Environment, PCUNICODE_STRING Source,
/// PUNICODE_STRING Destination, PULONG ReturnedLength)`: `ReturnedLength`
/// in bytes with the NUL.
#[unsafe(no_mangle)]
pub extern "system" fn RtlExpandEnvironmentStrings_U(environment: Ptr, source: Ptr, dest: Ptr, ret: Ptr) -> u32 {
    let environment = nt_types::wide(environment);
    let source = GuestPtr::<UnicodeString>::new(nt_types::wide(source));
    let dest = GuestPtr::<UnicodeString>::new(nt_types::wide(dest));
    let ret = nt_types::wide(ret);
    let Some(su) = name_units(source.read()) else { return NtStatus::NO_MEMORY.to_raw() };
    let lock = environment == 0;
    if lock {
        RtlAcquirePebLock();
    }
    let b = block(which(environment));
    let d = dest.read();
    let room = d.maximum_length as usize / 2;
    let Some(mut out) = scratch(room) else {
        if lock {
            RtlReleasePebLock();
        }
        return NtStatus::NO_MEMORY.to_raw();
    };
    let n = env::expand(&su, |name| env::find(b, name), b, &mut out);
    if lock {
        RtlReleasePebLock();
    }
    if ret != 0 {
        ptr::write_u32(ret, 2 * (n as u32 + 1));
    }
    if n + 1 > room || 2 * n > 0xFFFE {
        return NtStatus::BUFFER_TOO_SMALL.to_raw();
    }
    let to = GuestPtr::from(d.buffer);
    GuestSlice::new(to, n).copy_from(&out[..n]);
    to.add(n).write(0);
    set(dest, UnicodeString { length: 2 * n as u16, ..d });
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlExpandEnvironmentStrings(PVOID Environment, PCWSTR Source,
/// SIZE_T SourceLength, PWSTR Destination, SIZE_T DestinationLength,
/// PSIZE_T ReturnLength)`: `_U` with counted strings, lengths in units;
/// `ReturnLength` the units needed with the NUL (inferred from `_U`'s
/// bytes; phnt's prototype, not observed). A packed runtime (the PS PC SDK's
/// `runtime.dll`) finds it by walking ntdll's exports.
#[unsafe(no_mangle)]
pub extern "system" fn RtlExpandEnvironmentStrings(
    environment: Ptr,
    source: Ptr,
    source_len: Ptr,
    dest: Ptr,
    dest_len: Ptr,
    ret: Ptr,
) -> u32 {
    let environment = nt_types::wide(environment);
    let source = nt_types::wide(source);
    let source_len = nt_types::wide(source_len);
    let dest = nt_types::wide(dest);
    let dest_len = nt_types::wide(dest_len);
    let ret = nt_types::wide(ret);
    let n = source_len as usize;
    if n > MAX_BLOCK_UNITS || (source == 0 && n != 0) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let Some(su) = to_units(ptr::bytes(source, 2 * n)) else { return NtStatus::NO_MEMORY.to_raw() };
    let room = (dest_len as usize).min(MAX_BLOCK_UNITS);
    let Some(mut out) = scratch(room) else { return NtStatus::NO_MEMORY.to_raw() };
    let lock = environment == 0;
    if lock {
        RtlAcquirePebLock();
    }
    let b = block(which(environment));
    let n = env::expand(&su, |name| env::find(b, name), b, &mut out);
    if lock {
        RtlReleasePebLock();
    }
    if ret != 0 {
        ptr::write_ptr(ret, n as u64 + 1);
    }
    if n + 1 > room || dest == 0 {
        return NtStatus::BUFFER_TOO_SMALL.to_raw();
    }
    let to = GuestPtr::<u16>::new(dest);
    GuestSlice::new(to, n).copy_from(&out[..n]);
    to.add(n).write(0);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlCreateEnvironment(BOOLEAN CloneCurrentEnvironment, PVOID *Environment)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateEnvironment(clone: u8, environment: Ptr) -> u32 {
    RtlCreateEnvironmentEx(0, environment, if clone != 0 { 0 } else { CREATE_EMPTY })
}

/// `RTL_CREATE_ENVIRONMENT_TRANSLATE`: the source has ANSI characters.
const CREATE_TRANSLATE: u32 = 1;
/// `RTL_CREATE_ENVIRONMENT_TRANSLATE_FROM_OEM`: with it, OEM ones.
const CREATE_FROM_OEM: u32 = 2;
/// `RTL_CREATE_ENVIRONMENT_EMPTY`.
const CREATE_EMPTY: u32 = 4;

/// `NTSTATUS RtlCreateEnvironmentEx(PVOID SourceEnvironment, PVOID
/// *Environment, ULONG Flags)`: a copy of the source, or of the process's
/// block for NULL. phnt has the flags; an unknown one, or
/// `TRANSLATE_FROM_OEM` without `TRANSLATE`, is `STATUS_INVALID_PARAMETER`
/// (inferred). The process's own block is never translated.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateEnvironmentEx(source: Ptr, environment: Ptr, flags: u32) -> u32 {
    let (source, environment) = (nt_types::wide(source), nt_types::wide(environment));
    if flags & !(CREATE_TRANSLATE | CREATE_FROM_OEM | CREATE_EMPTY) != 0
        || flags & (CREATE_TRANSLATE | CREATE_FROM_OEM) == CREATE_FROM_OEM
    {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let new = if flags & CREATE_EMPTY != 0 {
        allocate(2)
    } else if source != 0 && flags & CREATE_TRANSLATE != 0 {
        translated(source, flags & CREATE_FROM_OEM != 0)
    } else {
        let lock = source == 0;
        if lock {
            RtlAcquirePebLock();
        }
        let source = which(source);
        let units = block_units(source);
        let new = allocate(units);
        if let Some(new) = &new {
            ptr::copy(new.addr(), source, 2 * units as u64);
        }
        if lock {
            RtlReleasePebLock();
        }
        new
    };
    let Some(new) = new else { return NtStatus::NO_MEMORY.to_raw() };
    // The caller's, for `RtlDestroyEnvironment`.
    write_ptr(environment, new.into_raw());
    NtStatus::SUCCESS.to_raw()
}

/// The UTF-16 block of the ANSI, or OEM, block at `source`.
fn translated(source: u64, oem: bool) -> Option<VirtualRegion> {
    let bytes = GuestPtr::<u8>::new(source);
    let ends = |i: &usize| bytes.add(*i).read() == 0 && bytes.add(i + 1).read() == 0;
    let n = (0..MAX_BLOCK_UNITS - 1).find(ends)? + 2;
    // A character of either code page is at most a unit a byte.
    let new = allocate(n)?;
    let convert = if oem { RtlOemToUnicodeN } else { RtlMultiByteToUnicodeN };
    convert(nt_types::narrow(new.addr()), 2 * n as u32, 0, nt_types::narrow(source), n as u32);
    Some(new)
}

/// `NTSTATUS RtlSetEnvironmentStrings(PCWSTR NewEnvironment, SIZE_T
/// NewEnvironmentSize)`: a copy of the block becomes the process's. The size
/// is in bytes; a block without two NULs at its end is
/// `STATUS_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetEnvironmentStrings(new: Ptr, size: Ptr) -> u32 {
    let (new, size) = (nt_types::wide(new), nt_types::wide(size) as usize);
    if new == 0 || !size.is_multiple_of(2) || !(4..=2 * MAX_BLOCK_UNITS).contains(&size) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let Some(copy) = allocate(size / 2) else { return NtStatus::NO_MEMORY.to_raw() };
    ptr::copy(copy.addr(), new, size as u64);
    if !ptr::bytes(copy.addr(), size).ends_with(&[0; 4]) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    RtlSetCurrentEnvironment(nt_types::narrow(copy.into_raw()), 0)
}

/// `NTSTATUS RtlDestroyEnvironment(PVOID Environment)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyEnvironment(environment: Ptr) -> u32 {
    let environment = nt_types::wide(environment);
    release(environment);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlSetCurrentEnvironment(PVOID Environment, PVOID *PreviousEnvironment)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetCurrentEnvironment(environment: Ptr, previous: Ptr) -> u32 {
    let environment = nt_types::wide(environment);
    let previous = nt_types::wide(previous);
    RtlAcquirePebLock();
    let slot = process_environment();
    let old = slot.read();
    slot.write(nt_types::narrow(environment));
    field!(ptr::process_parameters(), RtlUserProcessParameters.environment_size)
        .write(nt_types::narrow(2 * block_units(environment) as u64));
    RtlReleasePebLock();
    if previous != 0 {
        write_ptr(previous, nt_types::wide(old));
    } else {
        release(nt_types::wide(old));
    }
    NtStatus::SUCCESS.to_raw()
}
