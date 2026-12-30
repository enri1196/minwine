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

use guest_common::field;
use guest_common::handle::{HModule, Handle};
use nt_types::abi::{Address64, ImagehlpModule64, ImagehlpSymbol64, ProcessBasicInformation, StackFrame64, SymbolInfo};
use pe_core::image::{ImageFileHeader, ImageNtHeaders64, ImageOptionalHeader64};

use crate::address::Address;
use crate::answer::{Error, bool_of};
use crate::modules::{Export, Module, Modules, file_name};
use crate::ptr::{self, GuestFn, GuestPtr};
use crate::sessions::{Loaded, SESSIONS};
use crate::{imports, walk};

/// `AddrModeFlat`.
const FLAT: u32 = 3;
/// `SYMFLAG_EXPORT`, `SymTagPublicSymbol`.
const SYMFLAG_EXPORT: u32 = 0x200;
const SYM_TAG_PUBLIC_SYMBOL: u32 = 10;
/// `SYMOPT_UNDNAME`: the default options (observed, native run
/// 48516471360, D778).
const DEFAULT_OPTIONS: u32 = 0x2;

static OPTIONS: AtomicU32 = AtomicU32::new(DEFAULT_OPTIONS);

/// What the program may give and dbghelp does not look at (partial).
pub mod untouched {
    /// `IMAGEHLP_LINE64`.
    pub struct Line;
    /// The four routines of `StackWalk64`.
    pub struct Routine;
}
use untouched::{Line, Routine};

/// `PENUMLOADED_MODULES_CALLBACK64`: `BOOL (CALLBACK *)(PCSTR ModuleName,
/// DWORD64 ModuleBase, ULONG ModuleSize, PVOID UserContext)`. In 32-bit code the
/// base takes two stack slots, which the callback pops (D1193).
type ModuleFn = extern "system" fn(GuestPtr<u8>, ptr::Arg64, u32, GuestPtr<u8>) -> u32;

/// Fails unless the session is live.
fn live(session: Handle) -> Result<(), Error> {
    if SESSIONS.lock().is_live(session) { Ok(()) } else { Err(Error::InvalidHandle) }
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
fn names_process(h: Handle) -> bool {
    let mut info = ProcessBasicInformation::default();
    let size = size_of::<ProcessBasicInformation>() as u32;
    imports::NtQueryInformationProcess(h, 0, GuestPtr::of(&mut info).cast(), size, GuestPtr::null()) == 0
}

/// [`SymInitialize`], whatever the search path is made of.
fn initialize(session: Handle, invade: bool) -> Result<(), Error> {
    if session.is_null() || invade && !names_process(session) {
        return Err(Error::InvalidHandle);
    }
    let mut sessions = SESSIONS.lock();
    if !sessions.begin(session) {
        return Err(Error::InvalidParameter);
    }
    if invade {
        sessions.note_loaded(session, Loaded::Every);
    }
    Ok(())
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
pub extern "system" fn SymInitialize(session: Handle, _path: GuestPtr<u8>, invade: u32) -> u32 {
    bool_of(initialize(session, invade != 0))
}

/// `BOOL SymInitializeW(HANDLE hProcess, PCWSTR UserSearchPath, BOOL
/// fInvadeProcess)`.
#[unsafe(no_mangle)]
pub extern "system" fn SymInitializeW(session: Handle, _path: GuestPtr<u16>, invade: u32) -> u32 {
    bool_of(initialize(session, invade != 0))
}

/// `BOOL SymCleanup(HANDLE hProcess)`: a handle not initialised is
/// `ERROR_INVALID_HANDLE` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SymCleanup(session: Handle) -> u32 {
    let ended = SESSIONS.lock().end(session);
    bool_of(if ended { Ok(()) } else { Err(Error::InvalidHandle) })
}

/// `BOOL SymRefreshModuleList(HANDLE hProcess)`: the modules are read from
/// the loader list on each call, so there is nothing to refresh.
#[unsafe(no_mangle)]
pub extern "system" fn SymRefreshModuleList(session: Handle) -> u32 {
    bool_of(live(session))
}

/// `DWORD64 SymGetModuleBase64(HANDLE hProcess, DWORD64 qwAddr)`: the base
/// of the module holding the address, or 0.
#[unsafe(no_mangle)]
pub extern "system" fn SymGetModuleBase64(_session: Handle, at: Address) -> Address {
    let mut base = HModule::NULL;
    if let Some(at) = at.place() {
        imports::RtlPcToFileHeader(at, GuestPtr::of(&mut base));
    }
    if base.is_null() {
        Error::ModNotFound.leave();
    }
    base.into()
}

/// `PVOID SymFunctionTableAccess64(HANDLE hProcess, DWORD64 AddrBase)`: the
/// `RUNTIME_FUNCTION` covering the address, or NULL.
#[unsafe(no_mangle)]
pub extern "system" fn SymFunctionTableAccess64(_session: Handle, at: Address) -> GuestPtr<walk::FunctionEntry> {
    walk::function_entry(at)
}

/// How far the walk of a `STACKFRAME64` is, as its `Reserved[0]` keeps it. The
/// first call reports the context's own frame, each later one unwinds a frame,
/// from the second on one that made a call.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    First,
    Second,
    Later,
}

impl Step {
    const STARTED: u64 = 0x6D77_7374_6B77_6C6B;
    const UNWOUND: u64 = Step::STARTED + 1;

    /// The step this call takes; the next one is noted.
    fn take(note: GuestPtr<u64>) -> Step {
        let step = match note.read() {
            Step::STARTED => Step::Second,
            Step::UNWOUND => Step::Later,
            _ => Step::First,
        };
        note.write(if step == Step::First { Step::STARTED } else { Step::UNWOUND });
        step
    }
}

/// `BOOL StackWalk64(DWORD MachineType, HANDLE hProcess, HANDLE hThread,
/// LPSTACKFRAME64 StackFrame, PVOID ContextRecord, ...)`: the DLL's own
/// machine only (another is `ERROR_INVALID_PARAMETER`); the context is
/// unwound in place, as Learn says it may be. The frame's PC, return
/// address, stack pointer (`AddrStack`), RBP or EBP (`AddrFrame`) and function
/// table entry are filled. The walk ends (FALSE) when the next PC is 0, or
/// where the stack cannot be read.
/// The read, table and module-base routines are not called: the calling
/// process's memory and unwind data are used directly. In the 32-bit DLL
/// `ContextRecord` may be NULL (Learn): the frame's PC, `AddrFrame` and
/// `AddrStack` say where the walk is (D1193).
#[unsafe(no_mangle)]
pub extern "system" fn StackWalk64(
    machine: u32,
    _process: Handle,
    _thread: Handle,
    frame: GuestPtr<StackFrame64>,
    context: GuestPtr<walk::Context>,
    _read: GuestPtr<Routine>,
    _table: GuestPtr<Routine>,
    _module_base: GuestPtr<Routine>,
    _translate: GuestPtr<Routine>,
) -> u32 {
    if machine != walk::MACHINE || frame.is_null() {
        return bool_of(Err(Error::InvalidParameter));
    }
    let given = if context.is_null() { walk::from_frame(&frame.read()) } else { Some(context.read()) };
    let Some(mut c) = given else { return bool_of(Err(Error::InvalidParameter)) };
    let step = Step::take(field!(frame, StackFrame64.reserved).cast());
    if step != Step::First {
        walk::unwind(&mut c, step == Step::Second);
        if !context.is_null() {
            context.write(c);
        }
    }
    let regs = walk::registers(&c);
    if regs.pc == Address::NULL {
        return 0;
    }
    walk::unwind(&mut c, step == Step::First);
    let caller = walk::registers(&c).pc;
    let put = |a: Address, at: GuestPtr<Address64>| {
        at.write(Address64 { offset: a.get(), segment: 0, _pad0: 0, mode: FLAT });
    };
    put(regs.pc, field!(frame, StackFrame64.addr_pc));
    put(caller, field!(frame, StackFrame64.addr_return));
    put(regs.frame, field!(frame, StackFrame64.addr_frame));
    put(regs.stack, field!(frame, StackFrame64.addr_stack));
    field!(frame, StackFrame64.func_table_entry).write(walk::function_entry(regs.pc).arg());
    1
}

/// The nearest export at or below `at` in its module, and that module.
fn symbol(modules: &Modules, at: Address) -> Result<(Module<'_>, Export<'_>), Error> {
    let module = modules.holding(at).ok_or(Error::ModNotFound)?;
    let export = module.nearest_export(at).ok_or(Error::ModNotFound)?;
    Ok((module, export))
}

/// Store how far above the symbol the address is, if the program asks.
fn put_displacement(out: GuestPtr<u64>, e: &Export<'_>) {
    if !out.is_null() {
        out.write(e.displacement);
    }
}

/// The work of [`SymFromAddr`] and [`SymFromAddrW`], whose structures differ in the
/// name's characters only: `put_name` copies the name to the structure, with room for so many
/// characters, and gives its length.
fn from_addr(
    session: Handle,
    at: Address,
    displacement: GuestPtr<u64>,
    out: GuestPtr<SymbolInfo>,
    put_name: impl FnOnce(&Export<'_>, GuestPtr<u8>, u32) -> u32,
) -> Result<(), Error> {
    live(session)?;
    if out.is_null() {
        return Err(Error::InvalidParameter);
    }
    let modules = Modules::lock();
    let (module, export) = symbol(&modules, at)?;
    let room = field!(out, SymbolInfo.max_name_len).read();
    let name_len = put_name(&export, field!(out, SymbolInfo.name).cast(), room);
    field!(out, SymbolInfo.type_index).write(0);
    field!(out, SymbolInfo.index).write(0);
    field!(out, SymbolInfo.size).write(0);
    field!(out, SymbolInfo.mod_base).write(Address::from(module.base()).get());
    field!(out, SymbolInfo.flags).write(SYMFLAG_EXPORT);
    field!(out, SymbolInfo.value).write(0);
    field!(out, SymbolInfo.address).write(export.address.get());
    field!(out, SymbolInfo.register).write(0);
    field!(out, SymbolInfo.scope).write(0);
    field!(out, SymbolInfo.tag).write(SYM_TAG_PUBLIC_SYMBOL);
    field!(out, SymbolInfo.name_len).write(name_len);
    put_displacement(displacement, &export);
    Ok(())
}

/// `BOOL SymFromAddr(HANDLE hProcess, DWORD64 Address, PDWORD64
/// Displacement, PSYMBOL_INFO Symbol)`: the nearest export at or below the
/// address, `SYMFLAG_EXPORT`, its name cut to `MaxNameLen` (with the
/// NUL); an address in no module, or below every export, is
/// `ERROR_MOD_NOT_FOUND` (inferred). A NULL `Symbol` is
/// `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SymFromAddr(
    session: Handle,
    at: Address,
    displacement: GuestPtr<u64>,
    out: GuestPtr<SymbolInfo>,
) -> u32 {
    bool_of(from_addr(session, at, displacement, out, |export, name, room| export.copy_name(name, room)))
}

/// `BOOL SymFromAddrW(HANDLE hProcess, DWORD64 Address, PDWORD64
/// Displacement, PSYMBOL_INFOW Symbol)`: [`SymFromAddr`] with the name in UTF-16
/// (D1640). `SYMBOL_INFOW` has it in the same place.
#[unsafe(no_mangle)]
pub extern "system" fn SymFromAddrW(
    session: Handle,
    at: Address,
    displacement: GuestPtr<u64>,
    out: GuestPtr<SymbolInfo>,
) -> u32 {
    bool_of(from_addr(session, at, displacement, out, |export, name, room| export.copy_wide_name(name.cast(), room)))
}

/// `BOOL SymGetLineFromAddr64(HANDLE hProcess, DWORD64 qwAddr, PDWORD
/// pdwDisplacement, PIMAGEHLP_LINE64 Line64)`: no line information is read,
/// so there is none: `ERROR_INVALID_ADDRESS` (inferred: Windows' answer for
/// a module without a PDB).
#[unsafe(no_mangle)]
pub extern "system" fn SymGetLineFromAddr64(
    session: Handle,
    _at: Address,
    _displacement: GuestPtr<u32>,
    _line: GuestPtr<Line>,
) -> u32 {
    bool_of(live(session).and(Err(Error::InvalidAddress)))
}

/// Most modules `EnumerateLoadedModules64` lists.
const MAX_MODULES: usize = 1024;

/// `BOOL EnumerateLoadedModules64(HANDLE hProcess,
/// PENUMLOADED_MODULES_CALLBACK64 EnumLoadedModulesCallback, PVOID
/// UserContext)`: the callback gets each module's full path (ANSI), base
/// and size, in load order, until it returns FALSE. The list is copied
/// under the loader lock and the callback called after. A module freed
/// meanwhile is left out.
#[unsafe(no_mangle)]
pub extern "system" fn EnumerateLoadedModules64(
    _process: Handle,
    callback: GuestPtr<ModuleFn>,
    context: GuestPtr<u8>,
) -> u32 {
    if callback.is_null() {
        return bool_of(Err(Error::InvalidParameter));
    }
    let callback = GuestFn::<ModuleFn>::new(callback.addr());
    let mut list = [(HModule::NULL, 0); MAX_MODULES];
    let mut n = 0;
    for (slot, m) in list.iter_mut().zip(Modules::lock().iter()) {
        *slot = (m.base(), m.size());
        n += 1;
    }
    for &(base, size) in &list[..n] {
        let path = Modules::lock().based_at(base).map(Module::ansi_path);
        let Some(mut path) = path else { continue };
        if callback.call((path.text(), ptr::Arg64(base.wide()), size, context)) == 0 {
            break;
        }
    }
    1
}

// ------------------------------------------------------------ modules (D1202)

/// `IMAGEHLP_MODULE64` up to its loaded image's name, the smallest one Learn
/// has: its later members came with later versions.
const MODULE_MIN: u32 = 584;
/// `SymNone`, `SymExport` of `SYM_TYPE`.
const SYM_NONE: u32 = 0;
const SYM_EXPORT: u32 = 4;

/// `DWORD64 SymLoadModule64(HANDLE hProcess, HANDLE hFile, PCSTR ImageName,
/// PCSTR ModuleName, DWORD64 BaseOfDll, DWORD SizeOfDll)`: the module's
/// base. One loaded already is 0 with ERROR_SUCCESS (Learn). The symbols are
/// the exports of modules this process has loaded, so any other module is 0
/// with ERROR_MOD_NOT_FOUND: no image and no symbol file is read. Without a
/// base the module is found by the image's file name (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SymLoadModule64(
    session: Handle,
    _file: Handle,
    image: GuestPtr<u8>,
    _name: GuestPtr<u8>,
    base: Address,
    _size: u32,
) -> Address {
    let find = || {
        live(session)?;
        let modules = Modules::lock();
        let found = if base != Address::NULL {
            base.place().and_then(|at| modules.based_at(HModule::from_wide(at.addr())))
        } else if !image.is_null() {
            let want = file_name(ptr::bytes(image.addr(), ptr::strlen(image.addr())));
            modules.iter().find(|m| m.ansi_path().file_name().eq_ignore_ascii_case(want))
        } else {
            None
        };
        found.map(Module::base).ok_or(Error::ModNotFound)
    };
    match find() {
        Ok(module) => {
            ptr::set_last_error(0);
            let new = SESSIONS.lock().note_loaded(session, Loaded::Module(module));
            if new { module.into() } else { Address::NULL }
        }
        Err(e) => {
            e.leave();
            Address::NULL
        }
    }
}

/// `BOOL SymSetSearchPath(HANDLE hProcess, PCSTR SearchPath)`: accepted. No
/// symbol file is read, so nothing is searched for on the path.
#[unsafe(no_mangle)]
pub extern "system" fn SymSetSearchPath(session: Handle, _path: GuestPtr<u8>) -> u32 {
    bool_of(live(session))
}

/// `text` cut to fit `out` with its NUL.
fn put_text(out: &mut [u8], text: &[u8]) {
    let n = text.len().min(out.len() - 1);
    out[..n].copy_from_slice(&text[..n]);
}

/// `BOOL SymGetModuleInfo64(HANDLE hProcess, DWORD64 qwAddr,
/// PIMAGEHLP_MODULE64 ModuleInfo)`: the module holding the address, from its
/// headers and the loader list. Its symbols are its exports (`SymExport`),
/// or none (`SymNone`). `SizeOfStruct` says how much is written; one below
/// Learn's first members is ERROR_INVALID_PARAMETER (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SymGetModuleInfo64(session: Handle, at: Address, out: GuestPtr<ImagehlpModule64>) -> u32 {
    let find = || {
        live(session)?;
        if out.is_null() {
            return Err(Error::InvalidParameter);
        }
        let size = field!(out, ImagehlpModule64.size_of_struct).read();
        if size < MODULE_MIN {
            return Err(Error::InvalidParameter);
        }
        let modules = Modules::lock();
        let module = modules.holding(at).ok_or(Error::ModNotFound)?;
        let headers = module.headers().ok_or(Error::ModNotFound)?;
        let file = field!(headers, ImageNtHeaders64.file_header);
        let optional = field!(headers, ImageNtHeaders64.optional_header);
        let symbols = module.export_names();
        let mut m = ImagehlpModule64 {
            size_of_struct: size,
            _pad0: 0,
            base_of_image: Address::from(module.base()).get(),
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
            machine_type: field!(file, ImageFileHeader.machine).read().into(),
            reserved: 0,
        };
        let path = module.ansi_path();
        let name = path.file_name();
        put_text(&mut m.module_name, &name[..name.iter().rposition(|&c| c == b'.').unwrap_or(name.len())]);
        put_text(&mut m.image_name, path.bytes());
        put_text(&mut m.loaded_image_name, path.bytes());
        let written = u64::from(size).min(size_of::<ImagehlpModule64>() as u64);
        ptr::copy(out.addr(), GuestPtr::of(&mut m).addr(), written);
        Ok(())
    };
    bool_of(find())
}

/// `BOOL SymGetSymFromAddr64(HANDLE hProcess, DWORD64 qwAddr, PDWORD64
/// pdwDisplacement, PIMAGEHLP_SYMBOL64 Symbol)`: `SymFromAddr`'s answer in
/// the older structure. The name and its NUL take at most `MaxNameLength`
/// characters, as they do there.
#[unsafe(no_mangle)]
pub extern "system" fn SymGetSymFromAddr64(
    session: Handle,
    at: Address,
    displacement: GuestPtr<u64>,
    out: GuestPtr<ImagehlpSymbol64>,
) -> u32 {
    let find = || {
        live(session)?;
        if out.is_null() {
            return Err(Error::InvalidParameter);
        }
        let modules = Modules::lock();
        let (_, export) = symbol(&modules, at)?;
        field!(out, ImagehlpSymbol64.address).write(export.address.get());
        field!(out, ImagehlpSymbol64.size).write(0);
        field!(out, ImagehlpSymbol64.flags).write(SYMFLAG_EXPORT);
        let room = field!(out, ImagehlpSymbol64.max_name_length).read();
        export.copy_name(field!(out, ImagehlpSymbol64.name).cast(), room);
        put_displacement(displacement, &export);
        Ok(())
    };
    bool_of(find())
}
