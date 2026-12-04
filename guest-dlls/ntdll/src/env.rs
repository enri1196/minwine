//! Environment blocks (M4) over `rtl::env`: query, set, expand, create.
//! `Environment == NULL` means the process's block
//! (`RTL_USER_PROCESS_PARAMETERS.Environment`), used under the PEB lock. A
//! changed process block is a new allocation; the old one is freed.

use nt_types::NtStatus;
use nt_types::abi::UnicodeString;
use nt_types::layout::process_parameters as pp;
use rtl::env;

use crate::heap::VirtualRegion;
use crate::path::Scratch;
use crate::process::{RtlAcquirePebLock, RtlReleasePebLock, params};
use crate::ptr::{self, GuestPtr, GuestSlice, read_u64, write_u64};
use crate::strings::set;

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

/// The process's block, or `env` if given.
fn which(env: u64) -> u64 {
    if env != 0 { env } else { read_u64(params() + pp::ENVIRONMENT as u64) }
}

/// The units of a `UNICODE_STRING` (an odd last byte left out), copied
/// into a heap scratch buffer.
fn name_units(s: UnicodeString) -> Option<Scratch> {
    let n = s.length as usize / 2;
    let mut out = Scratch::new(n)?;
    GuestSlice::new(GuestPtr::from(s.buffer), n).read_into(out.slice());
    Some(out)
}

/// UTF-16 units of guest bytes, into a heap scratch buffer.
fn to_units(b: &[u8]) -> Option<Scratch> {
    let mut s = Scratch::new(b.len() / 2)?;
    for (i, u) in s.slice().iter_mut().enumerate() {
        *u = u16::from_le_bytes([b[2 * i], b[2 * i + 1]]);
    }
    Some(s)
}

/// Find the name `n` in the block at `env`: the value's start address and
/// units.
fn lookup(env: u64, n: Option<Scratch>) -> Result<Option<(u64, usize)>, NtStatus> {
    let mut n = n.ok_or(NtStatus::NO_MEMORY)?;
    let b = block(env);
    Ok(env::find(b, n.slice()).map(|(start, len)| (env + 2 * start as u64, len)))
}

/// `NTSTATUS RtlQueryEnvironmentVariable_U(PVOID Environment, PCUNICODE_STRING Name,
/// PUNICODE_STRING Value)`: `STATUS_BUFFER_TOO_SMALL` with `Value->Length`
/// set to what is needed.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryEnvironmentVariable_U(
    environment: u64,
    name: GuestPtr<UnicodeString>,
    value: GuestPtr<UnicodeString>,
) -> u32 {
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
    environment: u64,
    name: u64,
    name_len: u64,
    value: u64,
    value_len: u64,
    ret: u64,
) -> u32 {
    let lock = environment == 0;
    if lock {
        RtlAcquirePebLock();
    }
    let r = (|| {
        let n = ptr::bytes(name, 2 * name_len as usize);
        let (at, len) = lookup(which(environment), to_units(n))?.ok_or(NtStatus::VARIABLE_NOT_FOUND)?;
        if ret != 0 {
            write_u64(ret, len as u64);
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
pub extern "system" fn RtlSetEnvironmentVariable(
    environment: u64,
    name: GuestPtr<UnicodeString>,
    value: GuestPtr<UnicodeString>,
) -> u32 {
    let Some(mut nu) = name_units(name.read()) else { return NtStatus::NO_MEMORY.to_raw() };
    if !env::valid_name(nu.slice()) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let mut vu = if value.is_null() {
        None
    } else {
        match name_units(value.read()) {
            Some(s) => Some(s),
            None => return NtStatus::NO_MEMORY.to_raw(),
        }
    };
    let process = environment == 0;
    if process {
        RtlAcquirePebLock();
    }
    let slot = if process { params() + pp::ENVIRONMENT as u64 } else { environment };
    let old = read_u64(slot);
    let r = (|| -> Result<(), NtStatus> {
        let b = block(old);
        let v = vu.as_mut().map(|s| &*s.slice());
        let units = env::set_len(b, nu.slice(), v);
        let new = allocate(units).ok_or(NtStatus::NO_MEMORY)?;
        let used = env::set(b, nu.slice(), v, ptr::bytes_mut(new.addr(), 2 * units));
        // The slot's environment now (the PEB's or the caller's).
        write_u64(slot, new.into_raw());
        if process {
            ptr::write_u64(params() + pp::ENVIRONMENT_SIZE as u64, 2 * used as u64);
        }
        release(old);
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
pub extern "system" fn RtlExpandEnvironmentStrings_U(
    environment: u64,
    source: GuestPtr<UnicodeString>,
    dest: GuestPtr<UnicodeString>,
    ret: u64,
) -> u32 {
    let Some(mut su) = name_units(source.read()) else { return NtStatus::NO_MEMORY.to_raw() };
    let lock = environment == 0;
    if lock {
        RtlAcquirePebLock();
    }
    let b = block(which(environment));
    let d = dest.read();
    let room = d.maximum_length as usize / 2;
    let Some(mut out) = Scratch::new(room) else {
        if lock {
            RtlReleasePebLock();
        }
        return NtStatus::NO_MEMORY.to_raw();
    };
    let n = env::expand(su.slice(), |name| env::find(b, name), b, out.slice());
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
    GuestSlice::new(to, n).copy_from(&out.slice()[..n]);
    to.add(n).write(0);
    set(dest, UnicodeString { length: 2 * n as u16, ..d });
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlCreateEnvironment(BOOLEAN CloneCurrentEnvironment, PVOID *Environment)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateEnvironment(clone: u8, environment: u64) -> u32 {
    RtlAcquirePebLock();
    let src = read_u64(params() + pp::ENVIRONMENT as u64);
    let units = if clone != 0 { block_units(src) } else { 2 };
    let new = allocate(units);
    if let Some(new) = new.as_ref()
        && clone != 0
    {
        ptr::copy(new.addr(), src, 2 * units as u64);
    }
    RtlReleasePebLock();
    let Some(new) = new else { return NtStatus::NO_MEMORY.to_raw() };
    // The caller's, for `RtlDestroyEnvironment`.
    write_u64(environment, new.into_raw());
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlDestroyEnvironment(PVOID Environment)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyEnvironment(environment: u64) -> u32 {
    release(environment);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlSetCurrentEnvironment(PVOID Environment, PVOID *PreviousEnvironment)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetCurrentEnvironment(environment: u64, previous: u64) -> u32 {
    RtlAcquirePebLock();
    let slot = params() + pp::ENVIRONMENT as u64;
    let old = read_u64(slot);
    write_u64(slot, environment);
    ptr::write_u64(params() + pp::ENVIRONMENT_SIZE as u64, 2 * block_units(environment) as u64);
    RtlReleasePebLock();
    if previous != 0 {
        write_u64(previous, old);
    } else {
        release(old);
    }
    NtStatus::SUCCESS.to_raw()
}
