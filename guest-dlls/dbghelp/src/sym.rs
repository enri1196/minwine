//! The symbol handler's part a crash reporter uses (D774): options,
//! initialisation per caller handle, module bases and function tables,
//! `StackWalk64` over the x64 unwind data, exported names as symbols, and
//! the module list.
//!
//! minwine's dbghelp reads no PDB: the only symbols are the modules'
//! exports (`SymFromAddr` and `SymGetSymFromAddr64` answer the nearest
//! export at or below an address, `SYMFLAG_EXPORT`), and there are no line
//! numbers. Only the
//! calling process is known: its modules come from its loader list, and its
//! memory is read directly (a `ReadMemoryRoutine` is not called).

use core::sync::atomic::{AtomicU32, Ordering};
use nt_types::Ptr;
use nt_types::SPtr;

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, set_last_error};
use guest_common::sync::SpinLock;
use nt_types::abi::{
    ImagehlpModule64, ImagehlpSymbol64, LdrDataTableEntry, Peb, PebLdrData, ProcessBasicInformation, StackFrame64,
    SymbolInfo,
};
use pe_core::image::{ImageExportDirectory, ImageFileHeader, ImageNtHeaders64, ImageOptionalHeader64};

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

/// The modules `SymLoadModule64` was called for, as (handle, base) (D1202):
/// a second load of one is told apart. [`EVERY`] stands for all of them:
/// `SymInitialize` with `fInvadeProcess`. Past the table's end a load is
/// not remembered, and a second one succeeds again.
static LOADED: SpinLock<[(u64, u64); 256]> = SpinLock::new([(0, 0); 256]);
const EVERY: u64 = u64::MAX;

/// Remember that `h` loaded `base`; false when it had.
fn note_loaded(h: u64, base: u64) -> bool {
    LOADED.with(|l| {
        if l.iter().any(|&(s, b)| s == h && (b == base || b == EVERY)) {
            return false;
        }
        if let Some(e) = l.iter_mut().find(|e| e.0 == 0) {
            *e = (h, base);
        }
        true
    })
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

/// Whether `h` is a process: `NtQueryInformationProcess` takes it.
fn names_process(h: u64) -> bool {
    let mut info = ProcessBasicInformation::default();
    let size = size_of::<ProcessBasicInformation>() as u32;
    imports::NtQueryInformationProcess(h, 0, addr_of(&mut info), size, 0) == 0
}

/// `BOOL SymInitialize(HANDLE hProcess, PCSTR UserSearchPath, BOOL
/// fInvadeProcess)`: Learn lets `hProcess` be any unique nonzero value. A
/// second call with a live handle succeeds again (inferred); NULL is
/// `ERROR_INVALID_HANDLE` (inferred). The search path is not used: no
/// symbol file is read. `fInvadeProcess` loads every module (Learn), which
/// only `SymLoadModule64` can tell here; with it a value that names no process
/// fails (observed, native run 51756426351, D1240). Its error,
/// `ERROR_INVALID_HANDLE`, and that no session is left are inferred.
#[unsafe(no_mangle)]
pub extern "system" fn SymInitialize(h: SPtr, _path: Ptr, invade: u32) -> u32 {
    let h = nt_types::wide_s(h);
    if h == 0 || invade != 0 && !names_process(h) {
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
    if ok && invade != 0 {
        note_loaded(h, EVERY);
    }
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
    if found {
        LOADED.with(|l| l.iter_mut().filter(|e| e.0 == h).for_each(|e| *e = (0, 0)));
    }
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
/// reports the context's own frame, each later one unwinds a frame, from the
/// second on one that made a call.
const STARTED: u64 = 0x6D77_7374_6B77_6C6B;
const UNWOUND: u64 = STARTED + 1;

/// `BOOL StackWalk64(DWORD MachineType, HANDLE hProcess, HANDLE hThread,
/// LPSTACKFRAME64 StackFrame, PVOID ContextRecord, ...)`: the DLL's own
/// machine only (another is `ERROR_INVALID_PARAMETER`); the context is
/// unwound in place, as Learn says it may be. The frame's PC, return
/// address, stack pointer (`AddrStack`), RBP or EBP (`AddrFrame`) and function
/// table entry are filled. The walk ends (FALSE) when the next PC is 0.
/// The read, table and module-base routines are not called: the calling
/// process's memory and unwind data are used directly. In the 32-bit DLL
/// `ContextRecord` may be NULL (Learn): the frame's PC, `AddrFrame` and
/// `AddrStack` say where the walk is (D1193).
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
    if machine != walk::MACHINE || frame == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let f = GuestPtr::<StackFrame64>::new(frame);
    let mut own = walk::Context::default();
    let ctx = if ctx != 0 {
        ctx
    } else {
        let at = |a: GuestPtr<nt_types::abi::Address64>| a.read().offset;
        let pc = at(field!(f, StackFrame64.addr_pc));
        let (stack, base) = (at(field!(f, StackFrame64.addr_stack)), at(field!(f, StackFrame64.addr_frame)));
        if !walk::from_frame(&mut own, pc, stack, base) {
            return fail(ERROR_INVALID_PARAMETER);
        }
        addr_of(&mut own)
    };
    let started = field!(f, StackFrame64.reserved).cast::<u64>();
    let was = started.read();
    let first = was != STARTED && was != UNWOUND;
    if !first {
        walk::unwind(ctx, was == STARTED);
    }
    started.write(if first { STARTED } else { UNWOUND });
    let regs = walk::registers(ctx);
    if regs.pc == 0 {
        return FALSE;
    }
    let put = |a: nt_types::abi::Address64, at: GuestPtr<nt_types::abi::Address64>| at.write(a);
    let flat = |offset| nt_types::abi::Address64 { offset, segment: 0, _pad0: 0, mode: FLAT };
    put(flat(regs.pc), field!(f, StackFrame64.addr_pc));
    put(flat(walk::return_address(ctx, first)), field!(f, StackFrame64.addr_return));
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
    let n = modules(&mut list);
    for &(base, size) in &list[..n] {
        let mut name = [0u8; PATH_BYTES];
        if !module_path(base, &mut name) {
            continue;
        }
        if call_module_callback(callback, addr_of(&mut name), base, size, context) == 0 {
            break;
        }
    }
    TRUE
}

/// Room for a module's path in ANSI: `MAX_PATH` characters and the NUL.
const PATH_BYTES: usize = 4 * 260 + 1;

/// The base and size of each loaded module, in load order, copied under the
/// loader lock; how many.
fn modules(list: &mut [(u64, u32); MAX_MODULES]) -> usize {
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
    n
}

/// `BOOL (CALLBACK *)(PCSTR ModuleName, DWORD64 ModuleBase, ULONG ModuleSize,
/// PVOID UserContext)`: in 32-bit code the base takes two stack slots, which
/// the callback pops (D1193).
fn call_module_callback(f: u64, name: u64, base: u64, size: u32, context: u64) -> u32 {
    let size = u64::from(size);
    if cfg!(target_arch = "x86") {
        ptr::call5(f, name, base, 0, size, context) as u32
    } else {
        ptr::call4(f, name, base, size, context) as u32
    }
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

// ------------------------------------------------------------ modules (D1202)

/// `IMAGEHLP_MODULE64` up to its loaded image's name, the smallest one Learn
/// has: its later members came with later versions.
const MODULE_MIN: u32 = 584;
/// `SymNone`, `SymExport` of `SYM_TYPE`.
const SYM_NONE: u32 = 0;
const SYM_EXPORT: u32 = 4;

/// The file name of the path `p`.
fn file_name(p: &[u8]) -> &[u8] {
    let n = p.iter().position(|&c| c == 0).unwrap_or(p.len());
    let p = &p[..n];
    &p[p.iter().rposition(|&c| matches!(c, b'\\' | b'/' | b':')).map_or(0, |i| i + 1)..]
}

/// The loaded module whose file name is that of the path at `image` (ANSI).
fn by_name(image: u64) -> Option<u64> {
    let want = file_name(ptr::bytes(image, ptr::strlen(image)));
    let mut list = [(0u64, 0u32); MAX_MODULES];
    let n = modules(&mut list);
    list[..n].iter().map(|&(base, _)| base).find(|&base| {
        let mut path = [0u8; PATH_BYTES];
        module_path(base, &mut path) && file_name(&path).eq_ignore_ascii_case(want)
    })
}

/// `DWORD64 SymLoadModule64(HANDLE hProcess, HANDLE hFile, PCSTR ImageName,
/// PCSTR ModuleName, DWORD64 BaseOfDll, DWORD SizeOfDll)`: the module's
/// base. One loaded already is 0 with ERROR_SUCCESS (Learn). The symbols are
/// the exports of modules this process has loaded, so any other module is 0
/// with ERROR_MOD_NOT_FOUND: no image and no symbol file is read. Without a
/// base the module is found by the image's file name (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SymLoadModule64(h: SPtr, _file: SPtr, image: Ptr, _module: Ptr, base: u64, _size: u32) -> u64 {
    let (h, image) = (nt_types::wide_s(h), nt_types::wide(image));
    if !live(h) {
        set_last_error(ERROR_INVALID_HANDLE);
        return 0;
    }
    let mut found = 0u64;
    if base != 0 {
        imports::RtlPcToFileHeader(base, addr_of(&mut found));
        found = if found == base { base } else { 0 };
    } else if image != 0 {
        found = by_name(image).unwrap_or(0);
    }
    if found == 0 {
        set_last_error(ERROR_MOD_NOT_FOUND);
        return 0;
    }
    set_last_error(0);
    if note_loaded(h, found) { found } else { 0 }
}

/// `BOOL SymSetSearchPath(HANDLE hProcess, PCSTR SearchPath)`: accepted. No
/// symbol file is read, so nothing is searched for on the path.
#[unsafe(no_mangle)]
pub extern "system" fn SymSetSearchPath(h: SPtr, _path: Ptr) -> u32 {
    if live(nt_types::wide_s(h)) { TRUE } else { fail(ERROR_INVALID_HANDLE) }
}

/// `text` cut to fit `out` with its NUL.
fn put_text(out: &mut [u8], text: &[u8]) {
    let n = text.len().min(out.len() - 1);
    out[..n].copy_from_slice(&text[..n]);
}

/// How many names the module at `base` exports.
fn export_names(base: u64) -> u32 {
    let mut size = 0u32;
    let dir = imports::RtlImageDirectoryEntryToData(base, 1, 0, addr_of(&mut size));
    if dir == 0 {
        return 0;
    }
    field!(GuestPtr::<ImageExportDirectory>::new(dir), ImageExportDirectory.number_of_names).read()
}

/// `BOOL SymGetModuleInfo64(HANDLE hProcess, DWORD64 qwAddr,
/// PIMAGEHLP_MODULE64 ModuleInfo)`: the module holding the address, from its
/// headers and the loader list. Its symbols are its exports (`SymExport`),
/// or none (`SymNone`). `SizeOfStruct` says how much is written; one below
/// Learn's first members is ERROR_INVALID_PARAMETER (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SymGetModuleInfo64(h: SPtr, addr: u64, info: Ptr) -> u32 {
    let (h, info) = (nt_types::wide_s(h), nt_types::wide(info));
    if !live(h) {
        return fail(ERROR_INVALID_HANDLE);
    }
    if info == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let size = field!(GuestPtr::<ImagehlpModule64>::new(info), ImagehlpModule64.size_of_struct).read();
    if size < MODULE_MIN {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let base = SymGetModuleBase64(nt_types::narrow(h), addr);
    let nt = if base == 0 { 0 } else { imports::RtlImageNtHeader(base) };
    let mut path = [0u8; PATH_BYTES];
    if nt == 0 || !module_path(base, &mut path) {
        return fail(ERROR_MOD_NOT_FOUND);
    }
    // The file header, and the optional header up to its checksum, are the
    // same in both widths' images.
    let nt = GuestPtr::<ImageNtHeaders64>::new(nt);
    let file = field!(nt, ImageNtHeaders64.file_header);
    let optional = field!(nt, ImageNtHeaders64.optional_header);
    let symbols = export_names(base);
    let mut m = ImagehlpModule64 {
        size_of_struct: size,
        _pad0: 0,
        base_of_image: base,
        image_size: field!(optional, ImageOptionalHeader64.size_of_image).read(),
        time_date_stamp: field!(file, ImageFileHeader.time_date_stamp).read(),
        check_sum: field!(optional, ImageOptionalHeader64.check_sum).read(),
        num_syms: symbols,
        sym_type: if symbols == 0 { SYM_NONE } else { SYM_EXPORT },
        module_name: [0; 32],
        image_name: [0; 256],
        loaded_image_name: [0; 256],
        loaded_pdb_name: [0; 256],
        cv_sig: 0,
        cv_data: [0; 780],
        pdb_sig: 0,
        pdb_sig70: [0; 4],
        pdb_age: 0,
        pdb_unmatched: 0,
        dbg_unmatched: 0,
        line_numbers: 0,
        global_symbols: 0,
        type_info: 0,
        source_indexed: 0,
        publics: 0,
        machine_type: u32::from(field!(file, ImageFileHeader.machine).read()),
        reserved: 0,
    };
    let full = &path[..path.iter().position(|&c| c == 0).unwrap_or(0)];
    let name = file_name(full);
    put_text(&mut m.module_name, &name[..name.iter().rposition(|&c| c == b'.').unwrap_or(name.len())]);
    put_text(&mut m.image_name, full);
    put_text(&mut m.loaded_image_name, full);
    ptr::copy(info, addr_of(&mut m), u64::from(size.min(size_of::<ImagehlpModule64>() as u32)));
    TRUE
}

/// `BOOL SymGetSymFromAddr64(HANDLE hProcess, DWORD64 qwAddr, PDWORD64
/// pdwDisplacement, PIMAGEHLP_SYMBOL64 Symbol)`: `SymFromAddr`'s answer in
/// the older structure. The name and its NUL take at most `MaxNameLength`
/// characters, as they do there.
#[unsafe(no_mangle)]
pub extern "system" fn SymGetSymFromAddr64(h: SPtr, addr: u64, displacement: Ptr, symbol: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let (displacement, symbol) = (nt_types::wide(displacement), nt_types::wide(symbol));
    if !live(h) {
        return fail(ERROR_INVALID_HANDLE);
    }
    if symbol == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let base = SymGetModuleBase64(nt_types::narrow(h), addr);
    let Some((at, name)) = (base != 0).then(|| nearest_export(base, addr)).flatten() else {
        return fail(ERROR_MOD_NOT_FOUND);
    };
    let s = GuestPtr::<ImagehlpSymbol64>::new(symbol);
    field!(s, ImagehlpSymbol64.address).write(at);
    field!(s, ImagehlpSymbol64.size).write(0);
    field!(s, ImagehlpSymbol64.flags).write(SYMFLAG_EXPORT);
    let max = field!(s, ImagehlpSymbol64.max_name_length).read() as usize;
    if max > 0 {
        let out = field!(s, ImagehlpSymbol64.name).addr();
        let n = ptr::strlen(name).min(max - 1);
        ptr::copy(out, name, n as u64);
        GuestPtr::<u8>::new(out).add(n).write(0);
    }
    if displacement != 0 {
        GuestPtr::<u64>::new(displacement).write(addr - at);
    }
    TRUE
}
