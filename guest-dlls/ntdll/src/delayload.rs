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

use core::mem::size_of;

use nt_types::NtStatus;
use nt_types::abi::{AnsiString, BuffPtr, MemoryBasicInformation, UnicodeString};
use pe_core::image::Format;
use rtl::delayload::{self, Env, Import, Info};

use crate::heap::ProcessHeap;
use crate::ptr::{self, GuestPtr, GuestSlice, addr_of, read_u8, read_u32};
use crate::stubs;
use nt_types::Ptr;

/// `LDR_ADDREF_DLL_PIN`.
const ADDREF_PIN: u32 = 1;
/// `NtCurrentProcess()`.
const CURRENT_PROCESS: u64 = u64::MAX;
/// `PAGE_READWRITE`.
const PAGE_READWRITE: u32 = 0x04;
/// The protections a write needs no change for: `PAGE_READWRITE`,
/// `PAGE_WRITECOPY`, `PAGE_EXECUTE_READWRITE`, `PAGE_EXECUTE_WRITECOPY`.
const WRITABLE: u32 = 0x04 | 0x08 | 0x40 | 0x80;
/// The longest DLL name loaded (`MAX_PATH` units, the NUL excluded).
const MAX_NAME: usize = 259;

/// Run `write` on the pointer at `addr`, making their page read-write
/// first when it is not, and restoring its protection after.
fn writable(addr: u64, write: impl FnOnce()) {
    let mut mbi = MemoryBasicInformation::default();
    let len = size_of::<MemoryBasicInformation>() as u64;
    let s = stubs::NtQueryVirtualMemory(
        nt_types::narrow(CURRENT_PROCESS),
        nt_types::narrow(addr),
        0,
        nt_types::narrow(addr_of(&mut mbi)),
        nt_types::narrow(len),
        0,
    );
    if s != 0 || mbi.protect & WRITABLE != 0 {
        write();
        return;
    }
    let (mut base, mut size, mut old) = (addr, size_of::<Ptr>() as u64, 0u32);
    let changed = stubs::NtProtectVirtualMemory(
        nt_types::narrow(CURRENT_PROCESS),
        nt_types::narrow(addr_of(&mut base)),
        nt_types::narrow(addr_of(&mut size)),
        PAGE_READWRITE,
        nt_types::narrow(addr_of(&mut old)),
    ) == 0;
    write();
    if changed {
        let (mut base, mut size, mut unused) = (addr, size_of::<Ptr>() as u64, 0u32);
        stubs::NtProtectVirtualMemory(
            nt_types::narrow(CURRENT_PROCESS),
            nt_types::narrow(addr_of(&mut base)),
            nt_types::narrow(addr_of(&mut size)),
            old,
            nt_types::narrow(addr_of(&mut unused)),
        );
    }
}

/// The process as `rtl::delayload` needs it.
struct Guest;

impl Env for Guest {
    const FORMAT: Format = if cfg!(target_arch = "x86") { Format::Pe32 } else { Format::Pe32Plus };

    fn read_u8(&self, addr: u64) -> u8 {
        read_u8(addr)
    }

    fn read_u32(&self, addr: u64) -> u32 {
        read_u32(addr)
    }

    fn read_ptr(&self, addr: u64) -> u64 {
        ptr::read_ptr(addr)
    }

    fn load(&mut self, name: u64) -> Result<u64, NtStatus> {
        let n = ptr::strlen(name);
        if n > MAX_NAME {
            return Err(NtStatus::NAME_TOO_LONG);
        }
        let mut units = [0u16; MAX_NAME + 1];
        for (u, b) in units.iter_mut().zip(GuestSlice::new(GuestPtr::<u8>::new(name), n).iter()) {
            *u = rtl::cp1252::to_unicode(b);
        }
        let mut us = UnicodeString::terminated(BuffPtr::of(&units), n);
        let mut h = 0u64;
        let s = stubs::LdrLoadDll(0, 0, nt_types::narrow(addr_of(&mut us)), nt_types::narrow(addr_of(&mut h)));
        if s != 0 {
            return Err(NtStatus(s));
        }
        match stubs::LdrAddRefDll(ADDREF_PIN, nt_types::narrow(h)) {
            0 => Ok(h),
            s => Err(NtStatus(s)),
        }
    }

    fn procedure(&mut self, module: u64, import: Import) -> Result<u64, NtStatus> {
        let mut addr = 0u64;
        let s = match import {
            Import::Name(name) => {
                let n = ptr::strlen(name).min(0xFFFE) as u16;
                let mut a = AnsiString { length: n, maximum_length: n + 1, buffer: BuffPtr::new(name) };
                stubs::LdrGetProcedureAddress(
                    nt_types::narrow(module),
                    nt_types::narrow(addr_of(&mut a)),
                    0,
                    nt_types::narrow(addr_of(&mut addr)),
                )
            }
            Import::Ordinal(o) => stubs::LdrGetProcedureAddress(
                nt_types::narrow(module),
                0,
                u32::from(o),
                nt_types::narrow(addr_of(&mut addr)),
            ),
        };
        if s == 0 { Ok(addr) } else { Err(NtStatus(s)) }
    }

    fn store_module(&mut self, slot: u64, module: u64) -> u64 {
        let mut held = module;
        writable(slot, || {
            held = match ptr::cas_ptr_seen(slot, 0, module) {
                Ok(()) => module,
                Err(other) => other,
            };
        });
        held
    }

    fn write_slot(&mut self, slot: u64, value: u64) {
        writable(slot, || ptr::store_ptr_release(slot, value));
    }

    fn dll_hook(&mut self, hook: u64, reason: u32, info: &Info) -> u64 {
        // The `DELAYLOAD_INFO` on this stack, every byte of it written.
        let mut block = info.delayload_info();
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
    base: Ptr,
    descriptor: Ptr,
    dll_hook: Ptr,
    sys_hook: Ptr,
    thunk: Ptr,
    _flags: u32,
) -> u64 {
    let base = nt_types::wide(base);
    let descriptor = nt_types::wide(descriptor);
    let dll_hook = nt_types::wide(dll_hook);
    let sys_hook = nt_types::wide(sys_hook);
    let thunk = nt_types::wide(thunk);
    delayload::resolve(&mut Guest, base, descriptor, dll_hook, sys_hook, thunk)
}

/// `NTSTATUS LdrResolveDelayLoadsFromDll(PVOID ParentModuleBase,
/// PCSTR TargetDllName, ULONG Flags)` (phnt's `ntldr.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrResolveDelayLoadsFromDll(base: Ptr, name: Ptr, flags: u32) -> u32 {
    let base = nt_types::wide(base);
    let name = nt_types::wide(name);
    if flags != 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    // The name is copied in: the loads run `DllMain`s, program code that
    // may change it (D688 rule 1). Any name a load can take fits on the
    // stack; a longer one, which can still match a descriptor, goes to
    // the heap.
    let name = GuestSlice::new(GuestPtr::<u8>::new(name), ptr::strlen(name));
    let mut copy = [0u8; MAX_NAME + 1];
    if let Some(on_stack) = copy.get_mut(..name.len()) {
        name.read_into(on_stack);
        return delayload::resolve_from_dll(&mut Guest, base, on_stack, flags).to_raw();
    }
    match guest_common::to_vec_in!(name, ProcessHeap::new()) {
        Some(on_heap) => delayload::resolve_from_dll(&mut Guest, base, &on_heap, flags).to_raw(),
        None => NtStatus::NO_MEMORY.to_raw(),
    }
}

/// `NTSTATUS LdrQueryOptionalDelayLoadedAPI(PVOID ParentModuleBase, PCSTR
/// DllName, PCSTR ProcedureName, ULONG Flags)`: Learn's
/// `QueryOptionalDelayLoadedAPI`. That a DLL the image does not delay-load is
/// `STATUS_DLL_NOT_FOUND` is inferred from `LdrResolveDelayLoadsFromDll`.
#[unsafe(no_mangle)]
pub extern "system" fn LdrQueryOptionalDelayLoadedAPI(base: Ptr, name: Ptr, procedure: Ptr, flags: u32) -> u32 {
    let name = nt_types::wide(name);
    let name = GuestSlice::new(GuestPtr::<u8>::new(name), ptr::strlen(name));
    // Copied, as above.
    match guest_common::to_vec_in!(name, ProcessHeap::new()) {
        Some(name) => {
            delayload::query(&mut Guest, nt_types::wide(base), &name, nt_types::wide(procedure), flags).to_raw()
        }
        None => NtStatus::NO_MEMORY.to_raw(),
    }
}
