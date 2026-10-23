//! Environment blocks (M4) over `rtl::env`: query, set, expand, create.
//! `Environment == NULL` means the process's block
//! (`RTL_USER_PROCESS_PARAMETERS.Environment`), used under the PEB lock. A
//! changed process block is a new allocation; the old one is freed.

use nt_types::layout::process_parameters as pp;
use nt_types::memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE};
use nt_types::{Handle, NtStatus};
use rtl::env;

use crate::process::{RtlAcquirePebLock, RtlReleasePebLock, params};
use crate::ptr::{self, addr_of, read_u16, read_u64, write_u16, write_u64};
use crate::strings::{Str, get, set};
use crate::stubs;

/// Longest block followed, in units (bounds a corrupt block).
const MAX_BLOCK_UNITS: usize = 1 << 20;

/// The size in units of the block at `addr`, up to and with the final NUL.
pub(crate) fn block_units(addr: u64) -> usize {
    let mut i = 0usize;
    while i + 1 < MAX_BLOCK_UNITS {
        if read_u16(addr + 2 * i as u64) == 0 && read_u16(addr + 2 * i as u64 + 2) == 0 {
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

fn name_units<'a>(s: Str) -> &'a [u8] {
    ptr::bytes(s.buf, s.len as usize & !1)
}

/// UTF-16 units of guest bytes, into a heap scratch buffer.
fn to_units(b: &[u8]) -> Option<crate::path::Scratch> {
    let mut s = crate::path::Scratch::new(b.len() / 2)?;
    for (i, u) in s.slice().iter_mut().enumerate() {
        *u = u16::from_le_bytes([b[2 * i], b[2 * i + 1]]);
    }
    Some(s)
}

/// Find `name` in the block at `env`: the value's start address and units.
fn lookup(env: u64, name: &[u8]) -> Result<Option<(u64, usize)>, NtStatus> {
    let mut n = to_units(name).ok_or(NtStatus::NO_MEMORY)?;
    let b = block(env);
    Ok(env::find(b, n.slice()).map(|(start, len)| (env + 2 * start as u64, len)))
}

/// `NTSTATUS RtlQueryEnvironmentVariable_U(PVOID Environment, PCUNICODE_STRING Name,
/// PUNICODE_STRING Value)`: `STATUS_BUFFER_TOO_SMALL` with `Value->Length`
/// set to what is needed.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryEnvironmentVariable_U(environment: u64, name: u64, value: u64) -> u32 {
    let lock = environment == 0;
    if lock {
        RtlAcquirePebLock();
    }
    let r = (|| {
        let found = lookup(which(environment), name_units(get(name)))?;
        let (at, len) = found.ok_or(NtStatus::VARIABLE_NOT_FOUND)?;
        let mut v = get(value);
        let bytes = 2 * len;
        if bytes > 0xFFFE {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        v.len = bytes as u16;
        set(value, v);
        if bytes > v.max as usize {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        ptr::copy(v.buf, at, bytes as u64);
        if bytes + 2 <= v.max as usize {
            write_u16(v.buf + bytes as u64, 0);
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
        let (at, len) = lookup(which(environment), n)?.ok_or(NtStatus::VARIABLE_NOT_FOUND)?;
        if ret != 0 {
            write_u64(ret, len as u64);
        }
        if len as u64 >= value_len {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        ptr::copy(value, at, 2 * len as u64);
        write_u16(value + 2 * len as u64, 0);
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

/// Allocate a block of `units` units with `NtAllocateVirtualMemory`, as
/// Windows does for environments.
fn allocate(units: usize) -> u64 {
    let (mut base, mut size) = (0u64, 2 * units as u64);
    let s = stubs::NtAllocateVirtualMemory(
        Handle::CURRENT_PROCESS.0,
        addr_of(&mut base),
        0,
        addr_of(&mut size),
        MEM_RESERVE | MEM_COMMIT,
        PAGE_READWRITE,
    );
    if s == 0 { base } else { 0 }
}

fn release(block: u64) {
    let (mut base, mut size) = (block, 0u64);
    stubs::NtFreeVirtualMemory(Handle::CURRENT_PROCESS.0, addr_of(&mut base), addr_of(&mut size), MEM_RELEASE);
}

/// `NTSTATUS RtlSetEnvironmentVariable(PVOID *Environment, PCUNICODE_STRING Name,
/// PCUNICODE_STRING Value)`: a NULL `Value` removes the variable.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetEnvironmentVariable(environment: u64, name: u64, value: u64) -> u32 {
    let n = get(name);
    let Some(mut nu) = to_units(name_units(n)) else { return NtStatus::NO_MEMORY.to_raw() };
    if !env::valid_name(nu.slice()) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let mut vu = match value {
        0 => None,
        v => match to_units(name_units(get(v))) {
            Some(s) => Some(s),
            None => return NtStatus::NO_MEMORY.to_raw(),
        },
    };
    let process = environment == 0;
    if process {
        RtlAcquirePebLock();
    }
    let slot = if process { params() + pp::ENVIRONMENT as u64 } else { environment };
    let old = read_u64(slot);
    let r = (|| {
        let b = block(old);
        let v = vu.as_mut().map(|s| &*s.slice());
        let units = env::set_len(b, nu.slice(), v);
        let new = allocate(units);
        if new == 0 {
            return Err(NtStatus::NO_MEMORY);
        }
        let used = env::set(b, nu.slice(), v, ptr::bytes_mut(new, 2 * units));
        write_u64(slot, new);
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
pub extern "system" fn RtlExpandEnvironmentStrings_U(environment: u64, source: u64, dest: u64, ret: u64) -> u32 {
    let src = get(source);
    let Some(mut su) = to_units(name_units(src)) else { return NtStatus::NO_MEMORY.to_raw() };
    let lock = environment == 0;
    if lock {
        RtlAcquirePebLock();
    }
    let b = block(which(environment));
    let d = get(dest);
    let room = d.max as usize / 2;
    let Some(mut out) = crate::path::Scratch::new(room) else {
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
    for (i, &u) in out.slice()[..n].iter().enumerate() {
        write_u16(d.buf + 2 * i as u64, u);
    }
    write_u16(d.buf + 2 * n as u64, 0);
    set(dest, Str { len: 2 * n as u16, ..d });
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlCreateEnvironment(BOOLEAN CloneCurrentEnvironment, PVOID *Environment)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateEnvironment(clone: u8, environment: u64) -> u32 {
    RtlAcquirePebLock();
    let src = read_u64(params() + pp::ENVIRONMENT as u64);
    let units = if clone != 0 { block_units(src) } else { 2 };
    let new = allocate(units);
    if new != 0 {
        if clone != 0 {
            ptr::copy(new, src, 2 * units as u64);
        }
        write_u64(environment, new);
    }
    RtlReleasePebLock();
    if new == 0 { NtStatus::NO_MEMORY.to_raw() } else { NtStatus::SUCCESS.to_raw() }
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
