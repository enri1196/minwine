//! The symbol handler's part a crash reporter uses (D774): options,
//! initialisation per caller handle, module bases and function tables,
//! `StackWalk64` over the x64 unwind data, exported names as symbols, and
//! the module list.
//!
//! minwine's dbghelp reads no PDB: the only symbols are the modules'
//! exports (`SymFromAddr` answers the nearest export at or below an
//! address, `SYMFLAG_EXPORT`), and there are no line numbers. Only the
//! calling process is known: its modules come from its loader list, and its
//! memory is read directly (a `ReadMemoryRoutine` is not called).

use core::sync::atomic::{AtomicU32, Ordering};
use nt_types::{Ptr, SPtr, narrow};

use guest_common::field;
use guest_common::ptr::{self, Arg64, GuestFn, GuestPtr, addr_of, set_last_error};
use guest_common::sync::SpinLock;
use nt_types::abi::{LdrDataTableEntry, Peb, PebLdrData, StackFrame64, SymbolInfo};
use pe_core::image::ImageExportDirectory;

use crate::{imports, walk};

const TRUE: u32 = 1;
const FALSE: u32 = 0;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_MOD_NOT_FOUND: u32 = 126;
const ERROR_INVALID_ADDRESS: u32 = 487;
/// `AddrModeFlat`.
const FLAT: u32 = 3;
/// `SYMFLAG_EXPORT`, `SymTagPublicSymbol`.
const SYMFLAG_EXPORT: u32 = 0x200;
const SYM_TAG_PUBLIC_SYMBOL: u32 = 10;
/// `SYMOPT_UNDNAME`: the default options (observed, native run
/// 48516471360, D778).
const DEFAULT_OPTIONS: u32 = 0x2;

fn fail(e: u32) -> u32 {
    set_last_error(e);
    FALSE
}

static OPTIONS: AtomicU32 = AtomicU32::new(DEFAULT_OPTIONS);

/// The handles `SymInitialize` was called with and `SymCleanup` not yet.
const SESSIONS: usize = 16;
static LIVE: SpinLock<[u64; SESSIONS]> = SpinLock::new([0; SESSIONS]);

fn live(h: u64) -> bool {
    h != 0 && LIVE.with(|l| l.contains(&h))
}

/// `DWORD SymSetOptions(DWORD SymOptions)`: the options now in force.
#[unsafe(no_mangle)]
pub extern "system" fn SymSetOptions(options: u32) -> u32 {
    OPTIONS.store(options, Ordering::Relaxed);
    options
}

/// `DWORD SymGetOptions(void)`.
#[unsafe(no_mangle)]
pub extern "system" fn SymGetOptions() -> u32 {
    OPTIONS.load(Ordering::Relaxed)
}

/// `BOOL SymInitialize(HANDLE hProcess, PCSTR UserSearchPath, BOOL
/// fInvadeProcess)`: Learn lets `hProcess` be any unique nonzero value. A
/// second call with a live handle succeeds again (inferred); NULL is
/// `ERROR_INVALID_HANDLE` (inferred). The search path is not used: no
/// symbol file is read.
#[unsafe(no_mangle)]
pub extern "system" fn SymInitialize(h: SPtr, _path: Ptr, _invade: u32) -> u32 {
    let h = nt_types::wide_s(h);
    if h == 0 {
        return fail(ERROR_INVALID_HANDLE);
    }
    let ok = LIVE.with(|l| {
        if l.contains(&h) {
            return true;
        }
        match l.iter_mut().find(|s| **s == 0) {
            Some(s) => {
                *s = h;
                true
            }
            None => false,
        }
    });
    if ok { TRUE } else { fail(ERROR_INVALID_PARAMETER) }
}

/// `BOOL SymInitializeW(HANDLE hProcess, PCWSTR UserSearchPath, BOOL
/// fInvadeProcess)`.
#[unsafe(no_mangle)]
pub extern "system" fn SymInitializeW(h: SPtr, path: Ptr, invade: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let path = nt_types::wide(path);
    SymInitialize(nt_types::narrow(h), nt_types::narrow(path), invade)
}

/// `BOOL SymCleanup(HANDLE hProcess)`: a handle not initialised is
/// `ERROR_INVALID_HANDLE` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SymCleanup(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    let found = h != 0
        && LIVE.with(|l| match l.iter_mut().find(|s| **s == h) {
            Some(s) => {
                *s = 0;
                true
            }
            None => false,
        });
    if found { TRUE } else { fail(ERROR_INVALID_HANDLE) }
}

/// `BOOL SymRefreshModuleList(HANDLE hProcess)`: the modules are read from
/// the loader list on each call, so there is nothing to refresh.
#[unsafe(no_mangle)]
pub extern "system" fn SymRefreshModuleList(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    if live(h) { TRUE } else { fail(ERROR_INVALID_HANDLE) }
}

/// `DWORD64 SymGetModuleBase64(HANDLE hProcess, DWORD64 qwAddr)`: the base
/// of the module holding the address, or 0.
#[unsafe(no_mangle)]
pub extern "system" fn SymGetModuleBase64(_h: SPtr, addr: u64) -> u64 {
    let mut base = 0u64;
    imports::RtlPcToFileHeader(addr, addr_of(&mut base));
    if base == 0 {
        set_last_error(ERROR_MOD_NOT_FOUND);
    }
    base
}

/// `PVOID SymFunctionTableAccess64(HANDLE hProcess, DWORD64 AddrBase)`: the
/// `RUNTIME_FUNCTION` covering the address, or NULL.
#[unsafe(no_mangle)]
pub extern "system" fn SymFunctionTableAccess64(_h: SPtr, addr: u64) -> u64 {
    walk::function_entry(addr)
}

/// `StackFrame64.reserved[0]` once a walk has started: the first call
/// reports the context's own frame, each later one unwinds a frame.
const STARTED: u64 = 0x6D77_7374_6B77_6C6B;

/// `BOOL StackWalk64(DWORD MachineType, HANDLE hProcess, HANDLE hThread,
/// LPSTACKFRAME64 StackFrame, PVOID ContextRecord, ...)`: the DLL's own
/// machine only (another is `ERROR_INVALID_PARAMETER`); the context is
/// unwound in place, as Learn says it may be. The frame's PC, return
/// address, stack pointer (`AddrStack`), RBP or EBP (`AddrFrame`) and function
/// table entry are filled. The walk ends (FALSE) when the next PC is 0.
/// The read, table and module-base routines are not called: the calling
/// process's memory and unwind data are used directly.
#[unsafe(no_mangle)]
pub extern "system" fn StackWalk64(
    machine: u32,
    _process: SPtr,
    _thread: SPtr,
    frame: Ptr,
    ctx: Ptr,
    _read: Ptr,
    _table: Ptr,
    _module_base: Ptr,
    _translate: Ptr,
) -> u32 {
    let frame = nt_types::wide(frame);
    let ctx = nt_types::wide(ctx);
    if machine != walk::MACHINE || frame == 0 || ctx == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let f = GuestPtr::<StackFrame64>::new(frame);
    let started = field!(f, StackFrame64.reserved).cast::<u64>();
    if started.read() == STARTED {
        walk::unwind(ctx);
    } else {
        started.write(STARTED);
    }
    let regs = walk::registers(ctx);
    if regs.pc == 0 {
        return FALSE;
    }
    let put = |a: nt_types::abi::Address64, at: GuestPtr<nt_types::abi::Address64>| at.write(a);
    let flat = |offset| nt_types::abi::Address64 { offset, segment: 0, _pad0: 0, mode: FLAT };
    put(flat(regs.pc), field!(f, StackFrame64.addr_pc));
    put(flat(walk::return_address(ctx)), field!(f, StackFrame64.addr_return));
    put(flat(regs.frame), field!(f, StackFrame64.addr_frame));
    put(flat(regs.stack), field!(f, StackFrame64.addr_stack));
    field!(f, StackFrame64.func_table_entry).write(nt_types::narrow(walk::function_entry(regs.pc)));
    TRUE
}

/// The nearest export at or below `addr` in the module at `base`: its
/// address and its name's address.
fn nearest_export(base: u64, addr: u64) -> Option<(u64, u64)> {
    const IMAGE_DIRECTORY_ENTRY_EXPORT: u16 = 0;
    let mut size = 0u32;
    let dir = imports::RtlImageDirectoryEntryToData(base, 1, IMAGE_DIRECTORY_ENTRY_EXPORT, addr_of(&mut size));
    if dir == 0 {
        return None;
    }
    let dir_rva = dir - base;
    let dir = GuestPtr::<ImageExportDirectory>::new(dir);
    let names = field!(dir, ImageExportDirectory.number_of_names).read().min(0x10_0000) as usize;
    let at = |r: u32| base + u64::from(r);
    let functions = GuestPtr::<u32>::new(at(field!(dir, ImageExportDirectory.address_of_functions).read()));
    let name_rvas = GuestPtr::<u32>::new(at(field!(dir, ImageExportDirectory.address_of_names).read()));
    let ordinals = GuestPtr::<u16>::new(at(field!(dir, ImageExportDirectory.address_of_name_ordinals).read()));
    let rva = addr.checked_sub(base)?;
    let mut best: Option<(u64, u64)> = None;
    for i in 0..names {
        let ordinal = usize::from(ordinals.add(i).read());
        let f = u64::from(functions.add(ordinal).read());
        // A forwarder's "address" is its text inside the directory.
        let forwarder = f >= dir_rva && f < dir_rva + u64::from(size);
        if f <= rva && !forwarder && best.is_none_or(|(b, _)| f > b - base) {
            best = Some((base + f, at(name_rvas.add(i).read())));
        }
    }
    best
}

/// `BOOL SymFromAddr(HANDLE hProcess, DWORD64 Address, PDWORD64
/// Displacement, PSYMBOL_INFO Symbol)`: the nearest export at or below the
/// address, `SYMFLAG_EXPORT`, its name cut to `MaxNameLen` (with the
/// NUL); an address in no module, or below every export, is
/// `ERROR_MOD_NOT_FOUND` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SymFromAddr(h: SPtr, addr: u64, displacement: Ptr, symbol: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let displacement = nt_types::wide(displacement);
    let symbol = nt_types::wide(symbol);
    if !live(h) {
        return fail(ERROR_INVALID_HANDLE);
    }
    let base = SymGetModuleBase64(nt_types::narrow(h), addr);
    let Some((at, name)) = (base != 0).then(|| nearest_export(base, addr)).flatten() else {
        return fail(ERROR_MOD_NOT_FOUND);
    };
    let s = GuestPtr::<SymbolInfo>::new(symbol);
    let max = field!(s, SymbolInfo.max_name_len).read();
    let len = ptr::strlen(name) as u32;
    field!(s, SymbolInfo.type_index).write(0);
    field!(s, SymbolInfo.index).write(0);
    field!(s, SymbolInfo.size).write(0);
    field!(s, SymbolInfo.mod_base).write(base);
    field!(s, SymbolInfo.flags).write(SYMFLAG_EXPORT);
    field!(s, SymbolInfo.value).write(0);
    field!(s, SymbolInfo.address).write(at);
    field!(s, SymbolInfo.register).write(0);
    field!(s, SymbolInfo.scope).write(0);
    field!(s, SymbolInfo.tag).write(SYM_TAG_PUBLIC_SYMBOL);
    field!(s, SymbolInfo.name_len).write(len);
    if max > 0 {
        let out = field!(s, SymbolInfo.name).addr();
        let n = len.min(max - 1);
        ptr::copy(out, name, u64::from(n));
        GuestPtr::<u8>::new(out).add(n as usize).write(0);
    }
    if displacement != 0 {
        ptr::write_u64(displacement, addr - at);
    }
    TRUE
}

/// `BOOL SymGetLineFromAddr64(HANDLE hProcess, DWORD64 qwAddr, PDWORD
/// pdwDisplacement, PIMAGEHLP_LINE64 Line64)`: no line information is read,
/// so there is none: `ERROR_INVALID_ADDRESS` (inferred: Windows' answer for
/// a module without a PDB).
#[unsafe(no_mangle)]
pub extern "system" fn SymGetLineFromAddr64(h: SPtr, _addr: u64, _displacement: Ptr, _line: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    if !live(h) {
        return fail(ERROR_INVALID_HANDLE);
    }
    fail(ERROR_INVALID_ADDRESS)
}

/// `PENUMLOADED_MODULES_CALLBACK64(ModuleName, ModuleBase, ModuleSize,
/// UserContext)`: the base has 64 bits in a 32-bit program too.
type LoadedModule = extern "system" fn(Ptr, Arg64, u32, Ptr) -> u32;

/// Most modules `EnumerateLoadedModules64` lists.
const MAX_MODULES: usize = 1024;

/// `BOOL EnumerateLoadedModules64(HANDLE hProcess,
/// PENUMLOADED_MODULES_CALLBACK64 EnumLoadedModulesCallback, PVOID
/// UserContext)`: the callback gets each module's full path (ANSI), base
/// and size, in load order, until it returns FALSE. The list is copied
/// under the loader lock and the callback called after.
#[unsafe(no_mangle)]
pub extern "system" fn EnumerateLoadedModules64(_h: SPtr, callback: Ptr, context: Ptr) -> u32 {
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    if callback == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut list = [(0u64, 0u32); MAX_MODULES];
    let mut n = 0;
    let mut cookie = 0u64;
    let locked = imports::LdrLockLoaderLock(0, 0, addr_of(&mut cookie)) == 0;
    let ldr = GuestPtr::<PebLdrData>::new(nt_types::wide(field!(ptr::peb(), Peb.ldr).read()));
    let head = field!(ldr, PebLdrData.in_load_order_module_list).addr();
    let mut link = ptr::read_ptr(head);
    while link != head && link != 0 && n < MAX_MODULES {
        let e = GuestPtr::<LdrDataTableEntry>::new(link);
        list[n] = (
            nt_types::wide(field!(e, LdrDataTableEntry.dll_base).read()),
            field!(e, LdrDataTableEntry.size_of_image).read(),
        );
        n += 1;
        link = ptr::read_ptr(link);
    }
    if locked {
        imports::LdrUnlockLoaderLock(0, cookie);
    }
    for &(base, size) in &list[..n] {
        let mut name = [0u8; 4 * 260 + 1];
        if !module_path(base, &mut name) {
            continue;
        }
        let callback = GuestFn::<LoadedModule>::new(callback);
        if callback.call((narrow(addr_of(&mut name)), Arg64(base), size, narrow(context))) == 0 {
            break;
        }
    }
    TRUE
}

/// The full path of the module at `base`, in ANSI, NUL-terminated.
fn module_path(base: u64, out: &mut [u8]) -> bool {
    let mut e = 0u64;
    let mut found = false;
    let mut cookie = 0u64;
    let locked = imports::LdrLockLoaderLock(0, 0, addr_of(&mut cookie)) == 0;
    let ldr = GuestPtr::<PebLdrData>::new(nt_types::wide(field!(ptr::peb(), Peb.ldr).read()));
    let head = field!(ldr, PebLdrData.in_load_order_module_list).addr();
    let mut link = ptr::read_ptr(head);
    while link != head && link != 0 {
        let entry = GuestPtr::<LdrDataTableEntry>::new(link);
        if field!(entry, LdrDataTableEntry.dll_base).read() == nt_types::narrow(base) {
            e = link;
            found = true;
            break;
        }
        link = ptr::read_ptr(link);
    }
    if found {
        let name = field!(GuestPtr::<LdrDataTableEntry>::new(e), LdrDataTableEntry.full_dll_name).read();
        let mut written = 0u32;
        let cap = (out.len() - 1) as u32;
        imports::RtlUnicodeToMultiByteN(
            addr_of(&mut out[0]),
            cap,
            addr_of(&mut written),
            name.buffer.addr(),
            u32::from(name.length),
        );
        out[written.min(cap) as usize] = 0;
    }
    if locked {
        imports::LdrUnlockLoaderLock(0, cookie);
    }
    found
}
