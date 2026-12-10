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

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, set_last_error};
use guest_common::sync::SpinLock;
use nt_types::abi::{Context, LdrDataTableEntry, Peb, PebLdrData, StackFrame64, SymbolInfo};
use pe_core::image::ImageExportDirectory;

use crate::imports;

const TRUE: u32 = 1;
const FALSE: u32 = 0;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_MOD_NOT_FOUND: u32 = 126;
const ERROR_INVALID_ADDRESS: u32 = 487;
const IMAGE_FILE_MACHINE_AMD64: u32 = 0x8664;
/// `AddrModeFlat`.
const FLAT: u32 = 3;
/// `SYMFLAG_EXPORT`, `SymTagPublicSymbol`.
const SYMFLAG_EXPORT: u32 = 0x200;
const SYM_TAG_PUBLIC_SYMBOL: u32 = 10;
/// `SYMOPT_UNDNAME | SYMOPT_DEFERRED_LOADS`: the default options
/// (inferred; m10_witcher_imports observes Windows').
const DEFAULT_OPTIONS: u32 = 0x2 | 0x4;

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
pub extern "system" fn SymInitialize(h: u64, _path: u64, _invade: u32) -> u32 {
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
pub extern "system" fn SymInitializeW(h: u64, path: u64, invade: u32) -> u32 {
    SymInitialize(h, path, invade)
}

/// `BOOL SymCleanup(HANDLE hProcess)`: a handle not initialised is
/// `ERROR_INVALID_HANDLE` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SymCleanup(h: u64) -> u32 {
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
pub extern "system" fn SymRefreshModuleList(h: u64) -> u32 {
    if live(h) { TRUE } else { fail(ERROR_INVALID_HANDLE) }
}

/// `DWORD64 SymGetModuleBase64(HANDLE hProcess, DWORD64 qwAddr)`: the base
/// of the module holding the address, or 0.
#[unsafe(no_mangle)]
pub extern "system" fn SymGetModuleBase64(_h: u64, addr: u64) -> u64 {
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
pub extern "system" fn SymFunctionTableAccess64(_h: u64, addr: u64) -> u64 {
    let mut base = 0u64;
    imports::RtlLookupFunctionEntry(addr, addr_of(&mut base), 0)
}

/// Unwind `ctx` (the program's CONTEXT) one frame: through its function's
/// unwind data, or as a leaf (the return address at RSP).
fn unwind(ctx: u64) {
    let c = GuestPtr::<Context>::new(ctx);
    let pc = field!(c, Context.rip).read();
    let mut base = 0u64;
    let function = imports::RtlLookupFunctionEntry(pc, addr_of(&mut base), 0);
    if function == 0 {
        let rsp = field!(c, Context.rsp).read();
        field!(c, Context.rip).write(ptr::read_u64(rsp));
        field!(c, Context.rsp).write(rsp.wrapping_add(8));
        return;
    }
    let (mut data, mut frame) = (0u64, 0u64);
    imports::RtlVirtualUnwind(0, base, pc, function, ctx, addr_of(&mut data), addr_of(&mut frame), 0);
}

/// `StackFrame64.reserved[0]` once a walk has started: the first call
/// reports the context's own frame, each later one unwinds a frame.
const STARTED: u64 = 0x6D77_7374_6B77_6C6B;

/// `BOOL StackWalk64(DWORD MachineType, HANDLE hProcess, HANDLE hThread,
/// LPSTACKFRAME64 StackFrame, PVOID ContextRecord, ...)`: x64 only
/// (another machine is `ERROR_INVALID_PARAMETER`); the context is
/// unwound in place, as Learn says it may be. The frame's PC, return
/// address, stack pointer (`AddrStack`), RBP (`AddrFrame`) and function
/// table entry are filled. The walk ends (FALSE) when the next PC is 0.
/// The read, table and module-base routines are not called: the calling
/// process's memory and unwind data are used directly.
#[unsafe(no_mangle)]
pub extern "system" fn StackWalk64(
    machine: u32,
    _process: u64,
    _thread: u64,
    frame: u64,
    ctx: u64,
    _read: u64,
    _table: u64,
    _module_base: u64,
    _translate: u64,
) -> u32 {
    if machine != IMAGE_FILE_MACHINE_AMD64 || frame == 0 || ctx == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let f = GuestPtr::<StackFrame64>::new(frame);
    let started = field!(f, StackFrame64.reserved).cast::<u64>();
    if started.read() == STARTED {
        unwind(ctx);
    } else {
        started.write(STARTED);
    }
    let c = GuestPtr::<Context>::new(ctx);
    let pc = field!(c, Context.rip).read();
    if pc == 0 {
        return FALSE;
    }
    // The return address: one frame unwound on a copy.
    let mut copy = Context::default();
    ptr::copy(addr_of(&mut copy), ctx, size_of::<Context>() as u64);
    unwind(addr_of(&mut copy));
    let put = |a: nt_types::abi::Address64, at: GuestPtr<nt_types::abi::Address64>| at.write(a);
    let flat = |offset| nt_types::abi::Address64 { offset, segment: 0, _pad0: 0, mode: FLAT };
    put(flat(pc), field!(f, StackFrame64.addr_pc));
    put(flat(copy.rip), field!(f, StackFrame64.addr_return));
    put(flat(field!(c, Context.rbp).read()), field!(f, StackFrame64.addr_frame));
    put(flat(field!(c, Context.rsp).read()), field!(f, StackFrame64.addr_stack));
    field!(f, StackFrame64.func_table_entry).write(SymFunctionTableAccess64(0, pc));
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
pub extern "system" fn SymFromAddr(h: u64, addr: u64, displacement: u64, symbol: u64) -> u32 {
    if !live(h) {
        return fail(ERROR_INVALID_HANDLE);
    }
    let base = SymGetModuleBase64(h, addr);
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
pub extern "system" fn SymGetLineFromAddr64(h: u64, _addr: u64, _displacement: u64, _line: u64) -> u32 {
    if !live(h) {
        return fail(ERROR_INVALID_HANDLE);
    }
    fail(ERROR_INVALID_ADDRESS)
}

/// Most modules `EnumerateLoadedModules64` lists.
const MAX_MODULES: usize = 1024;

/// `BOOL EnumerateLoadedModules64(HANDLE hProcess,
/// PENUMLOADED_MODULES_CALLBACK64 EnumLoadedModulesCallback, PVOID
/// UserContext)`: the callback gets each module's full path (ANSI), base
/// and size, in load order, until it returns FALSE. The list is copied
/// under the loader lock and the callback called after.
#[unsafe(no_mangle)]
pub extern "system" fn EnumerateLoadedModules64(_h: u64, callback: u64, context: u64) -> u32 {
    if callback == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut list = [(0u64, 0u32); MAX_MODULES];
    let mut n = 0;
    let mut cookie = 0u64;
    let locked = imports::LdrLockLoaderLock(0, 0, addr_of(&mut cookie)) == 0;
    let ldr = GuestPtr::<PebLdrData>::new(field!(ptr::peb(), Peb.ldr).read());
    let head = field!(ldr, PebLdrData.in_load_order_module_list).addr();
    let mut link = ptr::read_u64(head);
    while link != head && link != 0 && n < MAX_MODULES {
        let e = GuestPtr::<LdrDataTableEntry>::new(link);
        list[n] = (field!(e, LdrDataTableEntry.dll_base).read(), field!(e, LdrDataTableEntry.size_of_image).read());
        n += 1;
        link = ptr::read_u64(link);
    }
    if locked {
        imports::LdrUnlockLoaderLock(0, cookie);
    }
    for &(base, size) in &list[..n] {
        let mut name = [0u8; 4 * 260 + 1];
        if !module_path(base, &mut name) {
            continue;
        }
        if ptr::call4(callback, addr_of(&mut name), base, u64::from(size), context) as u32 == 0 {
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
    let ldr = GuestPtr::<PebLdrData>::new(field!(ptr::peb(), Peb.ldr).read());
    let head = field!(ldr, PebLdrData.in_load_order_module_list).addr();
    let mut link = ptr::read_u64(head);
    while link != head && link != 0 {
        let entry = GuestPtr::<LdrDataTableEntry>::new(link);
        if field!(entry, LdrDataTableEntry.dll_base).read() == base {
            e = link;
            found = true;
            break;
        }
        link = ptr::read_u64(link);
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
