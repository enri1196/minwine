//! Delay-load resolution (M9 Task 41 slice 5, D667 item 4):
//! `LdrResolveDelayLoadedAPI` and `LdrResolveDelayLoadsFromDll`, as native
//! run r1 of `m9_delayload_probe` shows 10.0.26100's. The rules live in
//! `rtl::delayload` (host-tested); here they run on guest memory and the
//! loader's calls:
//!
//! - a DLL is loaded with `LdrLoadDll` (the default search) and pinned with
//!   `LdrAddRefDll(LDR_ADDREF_DLL_PIN)`, so `FreeLibrary` never unloads it
//!   (r1: `refs=32`); its `DllMain` runs as for any load;
//! - an import is found with `LdrGetProcedureAddress`;
//! - a module-handle or IAT slot whose page is not writable (MSVC's
//!   read-only `.didat`) is made read-write for the write and restored;
//! - the hooks are called with the Win64 convention, the DLL hook with a
//!   `DELAYLOAD_INFO` on this stack.
//!
//! Neither function sets the thread's last error (r1: `e=0`).

use nt_types::NtStatus;
use rtl::delayload::{self, Env, INFO_SIZE, Import, Info};

use crate::ptr::{self, addr_of, read_u8, read_u32, read_u64};
use crate::stubs;

/// `LDR_ADDREF_DLL_PIN`.
const ADDREF_PIN: u32 = 1;
/// `NtCurrentProcess()`.
const CURRENT_PROCESS: u64 = u64::MAX;
/// `PAGE_READWRITE`.
const PAGE_READWRITE: u32 = 0x04;
/// The protections a write needs no change for: `PAGE_READWRITE`,
/// `PAGE_WRITECOPY`, `PAGE_EXECUTE_READWRITE`, `PAGE_EXECUTE_WRITECOPY`.
const WRITABLE: u32 = 0x04 | 0x08 | 0x40 | 0x80;
/// `MEMORY_BASIC_INFORMATION.Protect`.
const MBI_PROTECT: usize = 36;
/// The longest DLL name loaded (`MAX_PATH` units, the NUL excluded).
const MAX_NAME: usize = 259;

/// `UNICODE_STRING` and `ANSI_STRING` (the buffer's units differ).
#[repr(C)]
struct Counted {
    len: u16,
    max: u16,
    buf: u64,
}

/// Run `write` on the eight bytes at `addr`, making their page read-write
/// first when it is not, and restoring its protection after.
fn writable(addr: u64, write: impl FnOnce()) {
    let mut mbi = [0u64; 6];
    let s = stubs::NtQueryVirtualMemory(CURRENT_PROCESS, addr, 0, addr_of(&mut mbi), 48, 0);
    let protect = read_u32(addr_of(&mut mbi) + MBI_PROTECT as u64);
    if s != 0 || protect & WRITABLE != 0 {
        write();
        return;
    }
    let (mut base, mut size, mut old) = (addr, 8u64, 0u32);
    let changed = stubs::NtProtectVirtualMemory(
        CURRENT_PROCESS,
        addr_of(&mut base),
        addr_of(&mut size),
        PAGE_READWRITE,
        addr_of(&mut old),
    ) == 0;
    write();
    if changed {
        let (mut base, mut size, mut unused) = (addr, 8u64, 0u32);
        stubs::NtProtectVirtualMemory(
            CURRENT_PROCESS,
            addr_of(&mut base),
            addr_of(&mut size),
            old,
            addr_of(&mut unused),
        );
    }
}

/// The process as `rtl::delayload` needs it.
struct Guest;

impl Env for Guest {
    fn read_u8(&self, addr: u64) -> u8 {
        read_u8(addr)
    }

    fn read_u32(&self, addr: u64) -> u32 {
        read_u32(addr)
    }

    fn read_u64(&self, addr: u64) -> u64 {
        read_u64(addr)
    }

    fn load(&mut self, name: u64) -> Result<u64, NtStatus> {
        let n = ptr::strlen(name);
        if n > MAX_NAME {
            return Err(NtStatus::NAME_TOO_LONG);
        }
        let mut units = [0u16; MAX_NAME + 1];
        for (i, u) in units.iter_mut().enumerate().take(n) {
            *u = rtl::cp1252::to_unicode(read_u8(name + i as u64));
        }
        let mut us = Counted { len: (2 * n) as u16, max: (2 * n + 2) as u16, buf: addr_of(&mut units) };
        let mut h = 0u64;
        let s = stubs::LdrLoadDll(0, 0, addr_of(&mut us), addr_of(&mut h));
        if s != 0 {
            return Err(NtStatus(s));
        }
        match stubs::LdrAddRefDll(ADDREF_PIN, h) {
            0 => Ok(h),
            s => Err(NtStatus(s)),
        }
    }

    fn procedure(&mut self, module: u64, import: Import) -> Result<u64, NtStatus> {
        let mut addr = 0u64;
        let s = match import {
            Import::Name(name) => {
                let n = ptr::strlen(name).min(0xFFFE) as u16;
                let mut a = Counted { len: n, max: n + 1, buf: name };
                stubs::LdrGetProcedureAddress(module, addr_of(&mut a), 0, addr_of(&mut addr))
            }
            Import::Ordinal(o) => stubs::LdrGetProcedureAddress(module, 0, u32::from(o), addr_of(&mut addr)),
        };
        if s == 0 { Ok(addr) } else { Err(NtStatus(s)) }
    }

    fn store_module(&mut self, slot: u64, module: u64) -> u64 {
        let mut held = module;
        writable(slot, || {
            held = match ptr::cas_u64_seen(slot, 0, module) {
                Ok(()) => module,
                Err(other) => other,
            };
        });
        held
    }

    fn write_slot(&mut self, slot: u64, value: u64) {
        writable(slot, || ptr::store_u64_release(slot, value));
    }

    fn dll_hook(&mut self, hook: u64, reason: u32, info: &Info) -> u64 {
        let mut block = [0u64; INFO_SIZE / 8];
        let bytes = info.to_bytes();
        for (q, c) in block.iter_mut().zip(bytes.as_chunks::<8>().0) {
            *q = u64::from_le_bytes(*c);
        }
        ptr::call2(hook, u64::from(reason), addr_of(&mut block))
    }

    fn system_hook(&mut self, hook: u64, dll_name: u64, proc: u64) -> u64 {
        ptr::call2(hook, dll_name, proc)
    }
}

/// `PVOID LdrResolveDelayLoadedAPI(PVOID ParentModuleBase,
/// PCIMAGE_DELAYLOAD_DESCRIPTOR DelayloadDescriptor,
/// PDELAYLOAD_FAILURE_DLL_CALLBACK FailureDllHook,
/// PDELAYLOAD_FAILURE_SYSTEM_ROUTINE FailureSystemHook,
/// PIMAGE_THUNK_DATA ThunkAddress, ULONG Flags)` (phnt's `ntldr.h`):
/// `Flags` is reserved and not read.
#[unsafe(no_mangle)]
pub extern "system" fn LdrResolveDelayLoadedAPI(
    base: u64,
    descriptor: u64,
    dll_hook: u64,
    sys_hook: u64,
    thunk: u64,
    _flags: u32,
) -> u64 {
    delayload::resolve(&mut Guest, base, descriptor, dll_hook, sys_hook, thunk)
}

/// `NTSTATUS LdrResolveDelayLoadsFromDll(PVOID ParentModuleBase,
/// PCSTR TargetDllName, ULONG Flags)` (phnt's `ntldr.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrResolveDelayLoadsFromDll(base: u64, name: u64, flags: u32) -> u32 {
    if flags != 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let name = ptr::bytes(name, ptr::strlen(name));
    delayload::resolve_from_dll(&mut Guest, base, name, flags).to_raw()
}
