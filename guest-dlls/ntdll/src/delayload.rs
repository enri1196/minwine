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
//!   read-only `.didat`) is made read-write for the write and restored, by one thread at a
//!   time (D1428): another one's write would find the page read-only again, or leave it
//!   writable;
//! - the hooks are called with the Win64 convention, the DLL hook with a
//!   `DELAYLOAD_INFO` on this stack.
//!
//! Neither function sets the thread's last error (r1: `e=0`).

use core::ffi::c_void;
use core::mem::size_of;

use guest_common::handle::{HModule, Handle};
use nt_types::abi::{
    AnsiString, BuffPtr, DelayloadInfo, ImageDelayloadDescriptor, MemoryBasicInformation, UnicodeString,
};
use nt_types::memory::{PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_READWRITE, PAGE_WRITECOPY};
use nt_types::{NtStatus, Ptr};
use pe_core::image::Format;
use rtl::delayload::{self, Env, Import, Info};

use crate::dllnotify::LoaderLock;
use crate::heap::ProcessHeap;
use crate::ptr::{self, FnPtr, GuestFn, GuestPtr, GuestSlice, read_u8, read_u32};
use crate::stubs;

/// `LDR_ADDREF_DLL_PIN`.
const ADDREF_PIN: u32 = 1;
/// The protections a write needs no change for.
const WRITABLE: u32 = PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
/// The longest DLL name loaded (`MAX_PATH` units, the NUL excluded).
const MAX_NAME: usize = 259;

/// What an import address table and a module-handle slot hold.
type Slot = GuestPtr<GuestPtr<c_void>>;

/// The protection of the page of `slot`.
fn protection(slot: Slot) -> Option<u32> {
    let mut info = MemoryBasicInformation::default();
    let (process, out) = (Handle::CURRENT_PROCESS, GuestPtr::of(&mut info).cast());
    let size = size_of::<MemoryBasicInformation>();
    let status = stubs::NtQueryVirtualMemory(process, slot.cast(), 0, out, size, GuestPtr::null());
    (status == NtStatus::SUCCESS).then_some(info.protect)
}

/// Give the page of `slot` the protection `new`: did it have another, and has it this now?
fn protect(slot: Slot, new: u32) -> bool {
    let (mut base, mut size, mut old) = (slot.cast(), size_of::<Ptr>(), 0u32); // raw-address: a size, as wide as a pointer
    let (base, size) = (GuestPtr::of(&mut base), GuestPtr::of(&mut size));
    let process = Handle::CURRENT_PROCESS;
    stubs::NtProtectVirtualMemory(process, base, size, new, GuestPtr::of(&mut old)) == NtStatus::SUCCESS
}

/// Run `write` on the pointer at `slot`, making its page read-write
/// first when it is not, and restoring its protection after. The loader's lock keeps the
/// other threads that resolve an import away, whose slot may be on the page too.
fn writable<R>(slot: Slot, write: impl FnOnce() -> R) -> R {
    ptr::keeping(LoaderLock::take(), |_| {
        let old = protection(slot).filter(|old| old & WRITABLE == 0 && protect(slot, PAGE_READWRITE));
        let done = write();
        if let Some(old) = old {
            protect(slot, old);
        }
        done
    })
    .1
}

/// The process as `rtl::delayload`, which has numbers for its addresses, needs it.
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
        let name = GuestPtr::<u8>::new(name); // raw-address: `Env` has numbers
        for (u, b) in units.iter_mut().zip(GuestSlice::new(name, n).iter()) {
            *u = rtl::cp1252::to_unicode(b);
        }
        let mut us = UnicodeString::terminated(BuffPtr::of(&units), n);
        let mut module = HModule::NULL;
        let (name, out) = (GuestPtr::of(&mut us), GuestPtr::of(&mut module));
        match stubs::LdrLoadDll(GuestPtr::null(), GuestPtr::null(), name, out) {
            NtStatus::SUCCESS => {}
            status => return Err(status),
        }
        match stubs::LdrAddRefDll(ADDREF_PIN, module) {
            NtStatus::SUCCESS => Ok(module.wide()), // raw-address: `Env` has numbers
            status => Err(status),
        }
    }

    fn procedure(&mut self, module: u64, import: Import) -> Result<u64, NtStatus> {
        let module = HModule::from_wide(module);
        let mut address = GuestPtr::<c_void>::null();
        let out = GuestPtr::of(&mut address);
        let status = match import {
            Import::Name(name) => {
                let n = ptr::strlen(name).min(0xFFFE) as u16;
                let mut a = AnsiString { length: n, maximum_length: n + 1, buffer: BuffPtr::new(name) }; // raw-address: `Env` has numbers
                stubs::LdrGetProcedureAddress(module, GuestPtr::of(&mut a), 0, out)
            }
            Import::Ordinal(o) => stubs::LdrGetProcedureAddress(module, GuestPtr::null(), o.into(), out),
        };
        match status {
            NtStatus::SUCCESS => Ok(address.addr()), // raw-address: `Env` has numbers
            status => Err(status),
        }
    }

    fn store_module(&mut self, slot: u64, module: u64) -> u64 {
        let slot = Slot::new(slot);
        let own = GuestPtr::new(module); // raw-address: `Env` has numbers
        let seen = writable(slot, || slot.compare_exchange_seen(GuestPtr::null(), own));
        seen.err().unwrap_or(own).addr() // raw-address: `Env` has numbers
    }

    fn write_slot(&mut self, slot: u64, value: u64) {
        let slot = Slot::new(slot);
        writable(slot, || slot.store(GuestPtr::new(value))); // raw-address: `Env` has numbers
    }

    fn dll_hook(&mut self, hook: u64, reason: u32, info: &Info) -> u64 {
        // The `DELAYLOAD_INFO` on this stack, every byte of it written.
        let mut block = info.delayload_info();
        GuestFn::<DllHook>::new(hook).call((reason, GuestPtr::of(&mut block))).addr() // raw-address: `Env` has numbers
    }

    fn system_hook(&mut self, hook: u64, dll_name: u64, proc: u64) -> u64 {
        let (dll_name, proc) = (GuestPtr::new(dll_name), GuestPtr::new(proc)); // raw-address: `Env` has numbers
        GuestFn::<SystemHook>::new(hook).call((dll_name, proc)).addr() // raw-address: `Env` has numbers
    }
}

/// `PDELAYLOAD_FAILURE_DLL_CALLBACK`
type DllHook = extern "system" fn(reason: u32, info: GuestPtr<DelayloadInfo>) -> GuestPtr<c_void>;
/// `PDELAYLOAD_FAILURE_SYSTEM_ROUTINE`: the names of the DLL and of the procedure, or its
/// ordinal.
type SystemHook = extern "system" fn(dll: GuestPtr<u8>, procedure: GuestPtr<u8>) -> GuestPtr<c_void>;

/// `PVOID LdrResolveDelayLoadedAPI(PVOID ParentModuleBase,
/// PCIMAGE_DELAYLOAD_DESCRIPTOR DelayloadDescriptor,
/// PDELAYLOAD_FAILURE_DLL_CALLBACK FailureDllHook,
/// PDELAYLOAD_FAILURE_SYSTEM_ROUTINE FailureSystemHook,
/// PIMAGE_THUNK_DATA ThunkAddress, ULONG Flags)` (phnt's `ntldr.h`):
/// `Flags` is reserved and not read.
#[unsafe(no_mangle)]
pub extern "system" fn LdrResolveDelayLoadedAPI(
    base: HModule,
    descriptor: GuestPtr<ImageDelayloadDescriptor>,
    dll_hook: FnPtr<DllHook>,
    sys_hook: FnPtr<SystemHook>,
    thunk: Slot,
    _flags: u32,
) -> GuestPtr<c_void> {
    let (dll_hook, sys_hook) = (dll_hook.addr(), sys_hook.addr()); // raw-address: `rtl::delayload` has numbers
    let (descriptor, thunk) = (descriptor.addr(), thunk.addr()); // raw-address: `rtl::delayload` has numbers
    GuestPtr::new(delayload::resolve(&mut Guest, base.wide(), descriptor, dll_hook, sys_hook, thunk)) // raw-address: `rtl::delayload` has numbers
}

/// What `f` does with the text at `name`. It is copied in: the loads run `DllMain`s,
/// program code that may change it (D688 rule 1). Any name a load can take fits on the
/// stack; a longer one, which can still match a descriptor, goes to the heap.
fn with_name(name: GuestPtr<u8>, f: impl FnOnce(&[u8]) -> NtStatus) -> NtStatus {
    let name = GuestSlice::new(name, ptr::strlen(name.addr())); // raw-address: `ptr::strlen` has a number
    let mut copy = [0u8; MAX_NAME + 1];
    if let Some(on_stack) = copy.get_mut(..name.len()) {
        name.read_into(on_stack);
        return f(on_stack);
    }
    match guest_common::to_vec_in!(name, ProcessHeap::new()) {
        // A `DllMain` or bad memory that raises lets the copy go.
        Some(on_heap) => ptr::keeping(on_heap, |on_heap| f(on_heap)).1,
        None => NtStatus::NO_MEMORY,
    }
}

/// `NTSTATUS LdrResolveDelayLoadsFromDll(PVOID ParentModuleBase,
/// PCSTR TargetDllName, ULONG Flags)` (phnt's `ntldr.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrResolveDelayLoadsFromDll(base: HModule, name: GuestPtr<u8>, flags: u32) -> NtStatus {
    if flags != 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    with_name(name, |name| delayload::resolve_from_dll(&mut Guest, base.wide(), name, flags)) // raw-address: `rtl::delayload` has numbers
}

/// `NTSTATUS LdrQueryOptionalDelayLoadedAPI(PVOID ParentModuleBase, PCSTR
/// DllName, PCSTR ProcedureName, ULONG Flags)`: Learn's
/// `QueryOptionalDelayLoadedAPI`. That a DLL the image does not delay-load is
/// `STATUS_DLL_NOT_FOUND` is inferred from `LdrResolveDelayLoadsFromDll`.
#[unsafe(no_mangle)]
pub extern "system" fn LdrQueryOptionalDelayLoadedAPI(
    base: HModule,
    name: GuestPtr<u8>,
    procedure: GuestPtr<u8>,
    flags: u32,
) -> NtStatus {
    let procedure = procedure.addr(); // raw-address: `rtl::delayload` has numbers
    with_name(name, |name| delayload::query(&mut Guest, base.wide(), name, procedure, flags)) // raw-address: `rtl::delayload` has numbers
}
