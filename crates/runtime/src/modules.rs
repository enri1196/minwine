//! The module loader of the guest process (plan M3, M4; D46, D55).
//!
//! - ntdll is always loaded, then the exe. A DLL named without a path, by
//!   a static import or `LdrLoadDll`, is looked for in the executable's actual directory, then in
//!   `C:\Windows\System32`. API set hosts and Windows' KnownDLLs
//!   (`docs/known-dlls.txt`, D769) come from System32 only, as Windows loads
//!   them from the system directory. A DLL that is a file of an assembly the
//!   exe's manifest depends on comes from that assembly before all of these
//!   (D1198). A load either completes,
//!   with every import bound, or leaves nothing behind.
//! - Every module gets an `LDR_DATA_TABLE_ENTRY` in a region the runtime
//!   owns, chained into the PEB's three lists ([`loader::ldr`]). This table
//!   stays the authority; the lists are never read back.
//! - Static TLS: each module with a TLS directory gets an index, written to
//!   its `_tls_index` slot, and a block in every thread's array, which
//!   `ThreadLocalStoragePointer` points at. The arrays have room for every
//!   module and never move; a module loaded later gets a block in every
//!   live thread (M6, D73).
//! - Thread notifications (M6): [`Modules::thread_steps`] lists the TLS
//!   callbacks and `DllMain`s to call with `DLL_THREAD_ATTACH` or
//!   `DLL_THREAD_DETACH`.
//! - A missing export of a static import binds to a fail-closed thunk; a
//!   missing statically imported DLL listed in `docs/known-dlls.txt` is
//!   synthesized ([`loader::thunks`]). `LdrLoadDll` and
//!   `LdrGetProcedureAddress` never produce either.
//! - `DllMain` and the TLS callbacks are guest code: this module only says
//!   what to call ([`InitStep`]), in initialization order, and the runtime
//!   calls it (`crate::dispatch`) without holding the module lock.
//! - Reference counts: modules loaded with the process are pinned; a
//!   dynamic load counts one reference for the caller and one per importer,
//!   and `LdrUnloadDll` unloads a module and the dependencies it alone held.
//!
//! Image files are opened through the NT layer ([`ModuleEnv::open_image`]),
//! never by a host path; [`crate::image`] reads or maps them.

use std::mem::{offset_of, size_of};

use loader::ldr::{self, EntryInfo, LdrSlot, List};
use loader::{LoadError, MAX_FORWARDER_DEPTH, MAX_MODULES, Module, ModuleTable, apiset, module_key, thunks};
use nt_types::NtStatus;
use nt_types::abi::{
    InvertedFunctionTable, InvertedFunctionTableEntry, LdrDataTableEntry as Le, ListEntry, PebLdrData, Plain, Teb,
};
use nt_types::layout::PAGE_SIZE;
use pe::{Image, Symbol};

use crate::RunError;
use crate::image::{Contents, ImageFile, Opened};
use crate::process::{reserve_image, reserve_preferred, write_image};
use crate::vm::{Host, MemType, Protect, Vm, VmError};

/// The NT paths of the directories DLLs are searched in.
#[cfg(test)]
pub const APP: &str = r"\??\C:\app\";
pub const SYSTEM32: &str = r"\??\C:\Windows\System32\";
/// Where a process whose exe is i386 finds the system's DLLs (D1126).
pub const SYSWOW64: &str = r"\??\C:\Windows\SysWOW64\";

/// The syscall number the fail-closed thunks call (D54).
const THUNK_SYSNO: u32 = nt_types::Sysno::MinwineFailClosedThunk as u32;

/// Most fail-closed thunks in a process (plan §8, invariant 5).
pub const MAX_THUNKS: usize = 1 << 16;

/// Largest TLS block of one module (template plus zero fill).
pub const MAX_TLS_BLOCK: u64 = 16 << 20;

/// `DLL_PROCESS_DETACH`, `DLL_PROCESS_ATTACH`, `DLL_THREAD_ATTACH`,
/// `DLL_THREAD_DETACH`.
pub const DLL_PROCESS_DETACH: u64 = 0;
pub const DLL_PROCESS_ATTACH: u64 = 1;
pub const DLL_THREAD_ATTACH: u64 = 2;
pub const DLL_THREAD_DETACH: u64 = 3;

/// A thread's TLS pointer array: one page, room for every module.
const TLS_ARRAY_SIZE: u64 = PAGE_SIZE;
const _: () = assert!(TLS_ARRAY_SIZE as usize >= 8 * MAX_MODULES);

/// What the loader needs from the process.
pub trait ModuleEnv {
    type H: Host;
    /// The image file (a DLL) at an NT path, through the NT layer
    /// (`Runtime::open_image`, D831, D1064).
    fn open_image(&mut self, nt_path: &str) -> Result<ImageFile, NtStatus>;
    /// Run `f` on the VA manager. Not called while a broker call is in
    /// progress, so implementations may lock.
    fn vm<R>(&mut self, f: impl FnOnce(&mut Vm<Self::H>) -> R) -> R;
    /// The files that a DLL's manifest and its assemblies are read from
    /// (D1625); `None` reads no such manifest.
    fn files(&self) -> Option<&dyn crate::actctx::Files> {
        None
    }
    /// A diagnostic line for the broker (`MinwineLog`, D66).
    fn log(&mut self, _msg: &str) {}
    /// A failed procedure lookup, `dll!symbol` with D735's marker for an
    /// absent DLL, for the lookup-miss log (D745).
    fn lookup_miss(&mut self, _what: &str) {}
}

/// Where a DLL named without a path is looked for, and its dependencies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Search {
    /// `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR`: the directory of the DLL being
    /// loaded comes first, for its dependencies (D445).
    pub dll_dir: bool,
    pub app: bool,
    pub system32: bool,
}

impl Search {
    /// The application directory, then `C:\Windows\System32`.
    pub const DEFAULT: Search = Search { dll_dir: false, app: true, system32: true };
    pub const SYSTEM32: Search = Search { dll_dir: false, app: false, system32: true };
    /// `LOAD_WITH_ALTERED_SEARCH_PATH`'s order: the directory of the DLL
    /// being loaded, then System32 (D957).
    pub const ALTERED: Search = Search { dll_dir: true, app: false, system32: true };

    /// The `LOAD_LIBRARY_SEARCH_*` flags `LdrLoadDll` gets in its search
    /// path argument: the DLL's directory (0x100, D445), application
    /// directory (0x200), System32 (0x800), default directories (0x1000,
    /// application directory and System32). Without one of those, the
    /// default order. `LOAD_LIBRARY_SEARCH_USER_DIRS` adds nothing here:
    /// kernelbase tries the added directories itself (D179). The flags
    /// apply to the DLL and its dependencies (LoadLibraryExW).
    /// `LOAD_WITH_ALTERED_SEARCH_PATH` (0x8) alone, which kernelbase passes
    /// for a path: the DLL's directory in the application directory's place,
    /// then System32 (D957).
    pub fn from_flags(flags: u32) -> Search {
        let dll_dir = flags & 0x100 != 0;
        let app = flags & (0x200 | 0x1000) != 0;
        let system32 = flags & (0x800 | 0x1000) != 0;
        if dll_dir || app || system32 {
            Search { dll_dir, app, system32 }
        } else if flags & 0x8 != 0 {
            Search::ALTERED
        } else {
            Search::DEFAULT
        }
    }
}

/// A DLL `LdrLoadDll` should load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// A file name, searched for.
    Name(String),
    /// A full path: its NT path and its DOS path.
    Path { nt: String, dos: String },
}

impl Request {
    /// The module key of the file it names.
    pub fn key(&self) -> String {
        match self {
            Request::Name(n) => module_key(n),
            Request::Path { dos, .. } => module_key(dos.rsplit('\\').next().unwrap_or(dos)),
        }
    }
}

/// Parse the name `LdrLoadDll` received: a file name, or an absolute path
/// (`C:\...`, `\\?\C:\...` or `\??\C:\...`). A relative path is resolved by
/// kernelbase before it gets here, so it is not found.
pub fn parse_request(name: &str) -> Result<Request, LoadError> {
    let not_found = || LoadError::DllNotFound(name.to_string());
    let name = name.replace('/', "\\");
    if !name.contains('\\') {
        loader::process::image_path(&name).map_err(|_| not_found())?;
        return Ok(Request::Name(name));
    }
    let dos = name.strip_prefix(r"\??\").or_else(|| name.strip_prefix(r"\\?\")).unwrap_or(&name);
    let b = dos.as_bytes();
    if b.len() < 4 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
        return Err(not_found());
    }
    let file = dos.rsplit('\\').next().unwrap_or("");
    loader::process::image_path(file).map_err(|_| not_found())?;
    if dos.split('\\').any(|c| c.is_empty() || c == "." || c == "..") {
        return Err(not_found());
    }
    Ok(Request::Path { nt: format!(r"\??\{dos}"), dos: dos.to_string() })
}

/// The directories of an `LdrLoadDll` search path string (D908, D912),
/// each with one trailing backslash.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DllPath {
    /// Searched after the application directory and before System32 (the
    /// DLL directory of `SetDllDirectory`).
    pub before_system: Vec<String>,
    /// Searched after System32 (the current directory of the standard
    /// order, D912).
    pub after_system: Vec<String>,
}

impl DllPath {
    /// Parse a search path string: `;`-separated entries; those before the
    /// first empty entry go before System32, those after it after System32
    /// (minwine's convention between ntdll and the loader, D912). Entries
    /// that are drive-absolute paths (`C:\dir`, also with a `\\?\` or
    /// `\??\` prefix) are kept; relative, UNC and malformed ones are left
    /// out, as are repeats.
    pub fn parse(path: &str) -> DllPath {
        let mut p = DllPath::default();
        let mut after = false;
        for entry in path.split(';') {
            if entry.is_empty() {
                after = true;
                continue;
            }
            let Some(dir) = absolute_dir(entry) else { continue };
            if p.before_system.contains(&dir) || p.after_system.contains(&dir) {
                continue;
            }
            if after { p.after_system.push(dir) } else { p.before_system.push(dir) }
        }
        p
    }

    pub fn is_empty(&self) -> bool {
        self.before_system.is_empty() && self.after_system.is_empty()
    }
}

/// A drive-absolute directory with one trailing backslash, or `None`.
fn absolute_dir(entry: &str) -> Option<String> {
    let entry = entry.replace('/', "\\");
    let dos = entry.strip_prefix(r"\??\").or_else(|| entry.strip_prefix(r"\\?\")).unwrap_or(&entry);
    let b = dos.as_bytes();
    if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
        return None;
    }
    let dos = dos.trim_end_matches('\\');
    if dos.split('\\').skip(1).any(|c| c.is_empty() || c == "." || c == "..") {
        return None;
    }
    Some(format!("{dos}\\"))
}

/// The guest-visible status for a failed load.
pub fn status_of(e: &RunError) -> NtStatus {
    match e {
        RunError::Load(l) => match l {
            LoadError::DllNotFound(_) | LoadError::ApiSetNoHost(_) => NtStatus::DLL_NOT_FOUND,
            LoadError::ExportNotFound { symbol: Symbol::Ordinal(_), .. } => NtStatus::ORDINAL_NOT_FOUND,
            LoadError::ExportNotFound { .. } | LoadError::ForwarderTooDeep { .. } => NtStatus::ENTRYPOINT_NOT_FOUND,
            LoadError::TooManyModules => NtStatus::INSUFFICIENT_RESOURCES,
            _ => NtStatus::INVALID_IMAGE_FORMAT,
        },
        RunError::Vm { .. } => NtStatus::NO_MEMORY,
        RunError::Status { status, .. } => *status,
        _ => NtStatus::UNSUCCESSFUL,
    }
}

/// A module's static TLS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlsInfo {
    pub index: u32,
    /// The initialized part of each thread's block.
    template: Vec<u8>,
    zero_fill: u32,
}

/// One thread's static TLS.
#[derive(Debug)]
struct TlsThread {
    teb: u64,
    /// The pointer array (`ThreadLocalStoragePointer`).
    array: u64,
    /// Its blocks, by TLS index.
    blocks: std::collections::BTreeMap<u32, u64>,
}

/// The compiled context of a DLL's own manifest (D1625). It stays for the
/// rest of the process, as the process's own does.
#[derive(Debug)]
struct DllContext {
    blob: Vec<u8>,
    /// Where the guest has it.
    at: u64,
}

/// A mapped module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedModule {
    /// [`module_key`] of its file name.
    pub name: String,
    pub base: u64,
    pub size: u64,
    /// The entry point, if the image has one.
    pub entry: Option<u64>,
    /// The DOS path it was loaded from.
    pub path: String,
    pub is_exe: bool,
    /// A stand-in for a missing known DLL (no image, no exports).
    pub synthetic: bool,
    /// The modules it imports (keys).
    pub deps: Vec<String>,
    pub tls: Option<TlsInfo>,
    /// The TLS callback array's address (`AddressOfCallBacks`), read as
    /// the callbacks are called (D968).
    pub tls_callbacks: Option<u64>,
    pub refs: u32,
    pub pinned: bool,
    /// Initialization done: `DllMain(PROCESS_ATTACH)` returned TRUE, or
    /// there was nothing to call.
    pub attached: bool,
    /// Initialization in progress: a `DllMain` that loads its own DLL gets
    /// the handle, not a second call.
    pub initializing: bool,
    /// [`Modules::release`] gave it up; [`Modules::finish_unload`] follows
    /// (D1078).
    unloading: bool,
    /// Its `DLL_PROCESS_DETACH` has begun: it gets no other (D1078).
    detached: bool,
    /// `LdrDisableThreadCalloutsForDll` (M6 skips its thread notifications).
    pub thread_calls: bool,
    /// The exception directory (`.pdata`): RVA and size in bytes (M7).
    pub exception: (u32, u32),
    slot: usize,
    /// The DLL context its entry point runs in, an index in
    /// [`Modules::dll_contexts`] (D1625).
    context: Option<usize>,
}

/// One module's initialization or detach: its TLS callbacks, then its
/// `DllMain` (for DLLs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitStep {
    pub name: String,
    pub base: u64,
    /// The TLS callback array, if the module has one: its entries are read
    /// one by one as they are called, as Windows' loader does (D968).
    pub callbacks: Option<u64>,
    /// `DllMain`; `None` for the exe and for DLLs without an entry point.
    pub entry: Option<u64>,
}

/// The region holding `PEB_LDR_DATA` and the entries.
#[derive(Debug)]
struct LdrRegion {
    base: u64,
    /// The `PEB_LDR_DATA`: the region's own until
    /// [`Modules::move_ldr_data`].
    ldr: u64,
    slots: Vec<bool>,
}

/// The region's memory, minwine's own: `PEB_LDR_DATA` gets the first page,
/// the slots (each an entry and its name) the rest.
#[repr(C)]
struct LdrRegionLayout {
    ldr: PebLdrData,
    _pad: [u8; PAGE_SIZE as usize - size_of::<PebLdrData>()],
    slots: [LdrSlot; MAX_MODULES],
}

const _: () = assert!(offset_of!(LdrRegionLayout, slots) == PAGE_SIZE as usize);
const _: () = assert!(size_of::<LdrSlot>() == ldr::SLOT_SIZE);

impl LdrRegion {
    const SIZE: u64 = size_of::<LdrRegionLayout>() as u64;

    fn new(base: u64) -> LdrRegion {
        LdrRegion { base, ldr: base + offset_of!(LdrRegionLayout, ldr) as u64, slots: vec![false; MAX_MODULES] }
    }

    /// The `PEB_LDR_DATA`'s address.
    fn ldr_addr(&self) -> u64 {
        self.ldr
    }

    /// Slot `i`'s address: its entry's.
    fn slot_addr(&self, i: usize) -> u64 {
        self.base + (offset_of!(LdrRegionLayout, slots) + i * size_of::<LdrSlot>()) as u64
    }
}

/// Regions of fail-closed thunks: the common stub, then 16-byte thunks.
#[derive(Debug, Default)]
struct ThunkPool {
    /// (base, thunks used) per region.
    regions: Vec<(u64, usize)>,
    /// `dll!Function` per thunk id.
    names: Vec<String>,
}

impl ThunkPool {
    const REGION: u64 = 0x1_0000;
    const PER_REGION: usize = (Self::REGION as usize - thunks::STUB_SIZE) / thunks::THUNK_SIZE;

    fn get<H: Host>(&mut self, vm: &mut Vm<H>, name: String, wow64: bool) -> Result<u64, VmError> {
        if self.names.len() >= MAX_THUNKS {
            return Err(VmError::NoMemory { size: thunks::THUNK_SIZE as u64 });
        }
        if self.regions.last().is_none_or(|r| r.1 >= Self::PER_REGION) {
            let b = vm.reserve(None, Self::REGION, MemType::Private, Protect::ReadWrite)?;
            vm.commit(b, Self::REGION, Protect::ReadWrite)?;
            let stub = if wow64 { thunks::stub32(THUNK_SYSNO) } else { thunks::stub(THUNK_SYSNO) };
            vm.write(b, &stub)?;
            vm.protect(b, Self::REGION, Protect::ExecuteRead)?;
            self.regions.push((b, 0));
        }
        let id = self.names.len() as u32;
        let (base, used) = self.regions.last_mut().expect("a region");
        let at = *base + (thunks::STUB_SIZE + *used * thunks::THUNK_SIZE) as u64;
        let page = at & !(PAGE_SIZE - 1);
        // Written while read-write, then executable again: never both.
        vm.protect(page, PAGE_SIZE, Protect::ReadWrite)?;
        let w = vm.write(at, &thunks::thunk(at, *base, id));
        vm.protect(page, PAGE_SIZE, Protect::ExecuteRead)?;
        w?;
        *used += 1;
        self.names.push(name);
        Ok(at)
    }
}

/// The modules of the process.
#[derive(Debug, Default)]
pub struct Modules {
    app_dir: Option<String>,
    table: ModuleTable,
    /// In load order.
    loaded: Vec<LoadedModule>,
    /// Keys, in initialization order (the exe is not in it).
    init_order: Vec<String>,
    ldr: Option<LdrRegion>,
    thunks: ThunkPool,
    /// TLS indexes in use.
    tls_used: Vec<bool>,
    /// The threads with static TLS: every live thread once it has a TEB.
    tls_threads: Vec<TlsThread>,
    /// Modules loaded now are pinned (process start).
    pin_new: bool,
    shutdown: bool,
    /// The last epoch written to `KiUserInvertedFunctionTable` (M7).
    table_epoch: u32,
    /// During a `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR` load: the directory of
    /// the DLL being loaded, with its trailing backslash (D445).
    load_dir: Option<String>,
    /// During a `LdrLoadDll` given a search path string (D908, D912):
    /// its directories, searched around System32 for the DLL and its
    /// dependencies.
    dll_path: DllPath,
    /// The embedder's export redirects (D790, D837): DLL paths whose
    /// images are mapped but never run, their exports leading to another
    /// module's.
    redirects: Vec<ExportRedirect>,
    /// The embedder's added exports (D1610): names a dynamic lookup finds
    /// though the module has no such export.
    added_exports: Vec<AddedExport>,
    /// The process was created by `NtCreateUserProcess`, which takes a DLL
    /// as its image (D991): the main image may be one.
    dll_main_image: bool,
    /// The exe's preferred range, held by [`Modules::hold_exe_range`].
    exe_range: Option<u64>,
    /// The exe is i386 (WoW64, D1126): every module is a PE32 image from
    /// SysWOW64, and nothing 64-bit is bound into one (D1130).
    wow64: bool,
    /// The compiled context of the exe's manifest, whose assemblies' files
    /// come before every other place a DLL is searched in (D1198).
    context: Option<Vec<u8>>,
    /// The compiled contexts of DLLs' own manifests (D1625), each once.
    dll_contexts: Vec<DllContext>,
    /// The one that the modules being loaded belong to: that of the nearest
    /// importer with a manifest. An index in `dll_contexts`.
    loading: Option<usize>,
}

/// An export redirect (D790, generic since D837): loads of the DLL at
/// `module` (a DOS path, compared case-insensitively) map its image without
/// running any of its code, and each of its exports becomes a jump to the
/// same-named export of `target` (a DOS path), which loads under its own
/// name. The embedder fills the table; children inherit it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportRedirect {
    /// DOS path of the DLL whose image is mapped but never run.
    pub module: String,
    /// DOS path of the DLL whose exports serve it.
    pub target: String,
}

/// An added export (D1610): a dynamic lookup (`LdrGetProcedureAddress`) of
/// `name` in `module` that finds no such export answers with `export` of
/// `target`, which loads for it. The module's own exports come first, its
/// export table does not change, and static imports, ordinals and every other
/// name are untouched. The embedder fills the table; children inherit it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddedExport {
    /// File name of the module that is asked.
    pub module: String,
    /// The name asked for, compared exactly.
    pub name: String,
    /// DOS path of the DLL whose export answers.
    pub target: String,
    /// That export's name.
    pub export: String,
}

/// `jmp [rip+0]` followed by the 8-byte target: the jump written at each
/// export of a redirected image (D790).
pub const EXPORT_JUMP_SIZE: usize = 14;

/// The size of the same in an i386 image: `jmp rel32` (D1181).
pub const EXPORT_JUMP_SIZE_X86: usize = 5;

/// The jump bytes to `target`.
pub fn export_jump(target: u64) -> [u8; EXPORT_JUMP_SIZE] {
    // `jmp qword ptr [rip+0]`, then the target it reads.
    let t = target.to_le_bytes();
    [0xff, 0x25, 0, 0, 0, 0, t[0], t[1], t[2], t[3], t[4], t[5], t[6], t[7]]
}

/// The jump bytes at `at` of an i386 image to `target`: both lie in the low
/// 4 GiB, where every distance fits (D1181).
pub fn export_jump_x86(at: u64, target: u64) -> [u8; EXPORT_JUMP_SIZE_X86] {
    let d = (target as u32).wrapping_sub(at as u32 + EXPORT_JUMP_SIZE_X86 as u32).to_le_bytes();
    [0xe9, d[0], d[1], d[2], d[3]]
}

/// Where the jumps of a redirected image go (D790): each `(rva, target)`
/// must lie in an executable section with room for the whole jump, and no
/// two may overlap (an RVA named twice with one target is one site).
/// Returns the sites sorted, or why the image cannot be redirected.
pub fn export_jump_sites(image: &Image, mut sites: Vec<(u32, u64)>) -> Result<Vec<(u32, u64)>, String> {
    let jump = if image.pe32plus { EXPORT_JUMP_SIZE } else { EXPORT_JUMP_SIZE_X86 } as u32;
    sites.sort_unstable();
    sites.dedup();
    for w in sites.windows(2) {
        if w[0].0 == w[1].0 {
            return Err(format!("RVA {:#x} is exported with two targets", w[0].0));
        }
        if (w[1].0 - w[0].0) < jump {
            return Err(format!("exports at {:#x} and {:#x} are closer than a jump", w[0].0, w[1].0));
        }
    }
    for &(rva, _) in &sites {
        let end = rva as u64 + jump as u64;
        let ok = image.sections.iter().any(|sec| {
            sec.prot.execute && rva >= sec.rva && end <= sec.rva as u64 + sec.virtual_size.min(sec.raw_size) as u64
        });
        if !ok {
            return Err(format!("export at {rva:#x} is not code"));
        }
    }
    Ok(sites)
}

/// What a dynamic load produced.
#[derive(Debug)]
pub struct Loaded {
    pub base: u64,
    /// Calls to make, in order, to initialize what the load added.
    pub steps: Vec<InitStep>,
}

/// The DLL that starts managed programs (D1621).
const MSCOREE: &str = "mscoree.dll";

impl Modules {
    pub fn new() -> Self {
        Modules { pin_new: true, ..Self::default() }
    }

    /// The process's exe is i386 (D1126): set before ntdll loads.
    pub fn set_wow64(&mut self) {
        self.wow64 = true;
    }

    pub fn is_wow64(&self) -> bool {
        self.wow64
    }

    /// The exe's activation context: set before any module loads.
    pub fn set_activation_context(&mut self, context: Option<Vec<u8>>) {
        self.context = context;
    }

    /// Parse an image as this process loads it: PE32+ x86-64, or PE32 i386
    /// in a WoW64 process. An IL-only one has no code to bind or run (D1621).
    fn parse(&self, bytes: &[u8]) -> Result<Image, LoadError> {
        let r = if self.wow64 { pe::parse_x86(bytes) } else { pe::parse(bytes) };
        let mut image = r.map_err(LoadError::Pe)?;
        pe::managed::drop_native_start(bytes, &mut image);
        Ok(image)
    }

    /// Set before even ntdll is loaded, so every application search uses
    /// the executable's actual translated directory.
    pub fn set_application_path(&mut self, image_path: &str) -> Result<(), LoadError> {
        let Request::Path { .. } = parse_request(image_path)? else {
            return Err(LoadError::BadFileName(image_path.into()));
        };
        if image_path.encode_utf16().count() > ldr::MAX_FULL_NAME {
            return Err(LoadError::BadFileName(image_path.into()));
        }
        let (dir, _) = image_path.rsplit_once('\\').expect("validated absolute path");
        self.app_dir = Some(format!("{dir}\\"));
        Ok(())
    }

    /// The export redirects (D790, D837): replaces the table.
    pub fn set_export_redirects(&mut self, redirects: Vec<ExportRedirect>) {
        self.redirects = redirects;
    }

    /// The added exports (D1610): replaces the table.
    pub fn set_added_exports(&mut self, added: Vec<AddedExport>) {
        self.added_exports = added;
    }

    /// Let the main image be a DLL (D991): a process `NtCreateUserProcess`
    /// created. Its entry then runs as the process's start, as an exe's.
    pub fn allow_dll_main_image(&mut self) {
        self.dll_main_image = true;
    }

    /// The export redirects in force.
    pub fn export_redirects(&self) -> &[ExportRedirect] {
        &self.redirects
    }

    pub fn loaded(&self) -> &[LoadedModule] {
        &self.loaded
    }

    pub fn get(&self, name: &str) -> Option<&LoadedModule> {
        let key = module_key(name);
        self.loaded.iter().find(|m| m.name == key)
    }

    fn get_mut(&mut self, key: &str) -> Option<&mut LoadedModule> {
        self.loaded.iter_mut().find(|m| m.name == key)
    }

    /// The DOS path of the module loaded at `base` (D1118).
    pub fn path_of(&self, base: u64) -> Option<&str> {
        self.by_base(base).map(|m| m.path.as_str())
    }

    fn by_base(&self, base: u64) -> Option<&LoadedModule> {
        self.loaded.iter().find(|m| m.base == base)
    }

    /// The address of `FullDllName.Buffer` in the loader entry of `m`: a
    /// pointer to its name, 4 bytes in a WoW64 process (D1326).
    pub(crate) fn name_pointer(&self, m: &LoadedModule) -> u64 {
        use nt_types::abi::{LdrDataTableEntry as E, UnicodeString};
        let at = if self.wow64 {
            // An x86 UNICODE_STRING: two lengths of 2 bytes, then the pointer.
            E::x86_offset("full_dll_name") + 4
        } else {
            offset_of!(E, full_dll_name) + offset_of!(UnicodeString, buffer)
        };
        self.ldr.as_ref().map_or(0, |r| r.slot_addr(m.slot) + at as u64)
    }

    /// `PEB.Ldr`: the `PEB_LDR_DATA` address, once a module is loaded.
    pub fn ldr_data(&self) -> Option<u64> {
        self.ldr.as_ref().map(LdrRegion::ldr_addr)
    }

    /// The name of fail-closed thunk `id` (`dll!Function`).
    pub fn thunk_name(&self, id: u32) -> Option<&str> {
        self.thunks.names.get(id as usize).map(String::as_str)
    }

    /// Process start is over: modules loaded from now on are counted, not
    /// pinned.
    pub fn end_process_start(&mut self) {
        self.pin_new = false;
    }

    /// The DLL name `importer` gets for `dll`, after API set mapping, and
    /// whether it must come from System32.
    fn host_name(dll: &str, importer: &str) -> Result<(String, bool), LoadError> {
        Ok(match apiset::lookup(dll) {
            Some(set) => {
                let host =
                    set.host_for(&module_key(importer)).ok_or_else(|| LoadError::ApiSetNoHost(dll.to_string()))?;
                (module_key(host), true)
            }
            // Windows' KnownDLLs come from the system directory, whatever
            // the application ships (D769).
            None => {
                let key = module_key(dll);
                let known = thunks::is_system_known_dll(&key);
                (key, known)
            }
        })
    }

    /// Hold the range the exe asks for, until [`Modules::load_exe`] takes it.
    /// Windows maps the exe before any DLL, so a DLL that has to move never
    /// lands on an exe that cannot (D1135). A range that is taken, or an
    /// image no exe can be, is left for `load_exe` to answer.
    pub fn hold_exe_range<E: ModuleEnv>(&mut self, env: &mut E, bytes: &[u8]) -> Result<(), RunError> {
        if let Ok(image) = self.parse(bytes) {
            self.exe_range = env.vm(|vm| reserve_preferred(vm, &image))?;
        }
        Ok(())
    }

    /// Load the exe from its bytes, with its imports. Returns its image and
    /// base.
    pub fn load_exe<E: ModuleEnv>(
        &mut self,
        env: &mut E,
        image_path: &str,
        bytes: &[u8],
    ) -> Result<(Image, u64), RunError> {
        let image = self.parse(bytes)?;
        let (_, file_name) = image_path.rsplit_once('\\').ok_or_else(|| LoadError::BadFileName(image_path.into()))?;
        loader::process::image_path(file_name)?;
        self.set_application_path(image_path)?;
        loader::process::check_image(&image, file_name, image.is_dll && self.dll_main_image)?;
        let mut added = Vec::new();
        let path = image_path.to_string();
        let key = module_key(file_name);
        let contents = Contents::Laid(pe::map(bytes, &image));
        let r = self.map_and_bind(env, &key, &path, &image, contents, Search::DEFAULT, 0, &mut added, true);
        match r {
            Ok(base) => {
                self.commit_refs(&added, None);
                self.write_function_table(env);
                if image.dirs.clr.is_some() {
                    self.enter_managed(env, base)?;
                }
                Ok((image, base))
            }
            Err(e) => {
                self.roll_back(env, &added);
                Err(e)
            }
        }
    }

    /// A managed exe starts in `mscoree!_CorExeMain`, whatever its headers
    /// give as the entry point (D1621). [`Modules::map_and_bind`] loaded
    /// mscoree with it.
    fn enter_managed<E: ModuleEnv>(&mut self, env: &mut E, base: u64) -> Result<(), RunError> {
        const START: &str = "_CorExeMain";
        let missing = |status| RunError::Status { what: format!("{MSCOREE}!{START}"), status };
        let mscoree = self.get(MSCOREE).map(|m| m.base).ok_or_else(|| missing(NtStatus::DLL_NOT_FOUND))?;
        let (start, _) = self.procedure(env, mscoree, &Symbol::Name(START.into())).map_err(missing)?;
        if let Some(m) = self.loaded.iter_mut().find(|m| m.base == base) {
            m.entry = Some(start);
        }
        Ok(())
    }

    /// Where the process's program starts, if it has an entry point.
    pub fn exe_entry(&self) -> Option<u64> {
        self.loaded.iter().find(|m| m.is_exe)?.entry
    }

    /// Load `dll` (as `importer` names it, searched in the default order)
    /// with its imports, unless it is loaded already, and pin it. Returns
    /// its base. For ntdll and forwarder targets; `LdrLoadDll` goes through
    /// [`Modules::load_dynamic`].
    pub fn load_dll<E: ModuleEnv>(&mut self, env: &mut E, dll: &str, importer: &str) -> Result<u64, RunError> {
        let mut added = Vec::new();
        let r =
            self.load_dll_inner(env, &Request::Name(dll.to_string()), importer, Search::DEFAULT, 0, false, &mut added);
        match r {
            Ok(base) => {
                self.commit_refs(&added, None);
                if let Some(m) = self.loaded.iter_mut().find(|m| m.base == base) {
                    m.pinned = true;
                }
                self.write_function_table(env);
                Ok(base)
            }
            Err(e) => {
                self.roll_back(env, &added);
                Err(e)
            }
        }
    }

    /// `LdrLoadDll`: load what `req` names, count a reference for the
    /// caller, and say what to initialize.
    pub fn load_dynamic<E: ModuleEnv>(
        &mut self,
        env: &mut E,
        req: &Request,
        search: Search,
    ) -> Result<Loaded, RunError> {
        self.load_dynamic_in(env, req, search, &DllPath::default())
    }

    /// [`Modules::load_dynamic`] with the directories of a search path
    /// string ([`DllPath`], D908, D912) around System32, for the DLL and
    /// its dependencies.
    pub fn load_dynamic_in<E: ModuleEnv>(
        &mut self,
        env: &mut E,
        req: &Request,
        search: Search,
        dll_path: &DllPath,
    ) -> Result<Loaded, RunError> {
        if self.shutdown {
            return Err(RunError::Status {
                what: "loading during process shutdown".into(),
                status: NtStatus::DLL_INIT_FAILED,
            });
        }
        // LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR: "The lpFileName parameter must
        // specify a fully qualified path" (LoadLibraryExW, D445).
        self.load_dir = match (search.dll_dir, req) {
            (false, _) => None,
            (true, Request::Path { dos, .. }) => dos.rsplit_once('\\').map(|(dir, _)| format!("{dir}\\")),
            (true, Request::Name(_)) => {
                return Err(RunError::Status {
                    what: "LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR without a full path".into(),
                    status: NtStatus::INVALID_PARAMETER,
                });
            }
        };
        self.dll_path = dll_path.clone();
        let mut added = Vec::new();
        let r = self.load_dll_inner(env, req, "", search, 0, false, &mut added);
        self.load_dir = None;
        self.dll_path = DllPath::default();
        let base = match r {
            Ok(b) => b,
            Err(e) => {
                self.roll_back(env, &added);
                return Err(e);
            }
        };
        let root = self.by_base(base).map(|m| m.name.clone()).expect("just loaded");
        self.commit_refs(&added, Some(&root));
        if let Err(e) = self.setup_tls(env, &added) {
            // Undo the whole load, including the reference just counted.
            let (_, names) = self.release(base).unwrap_or_default();
            self.finish_unload(env, &names);
            return Err(e);
        }
        // A module that was loaded already adds nothing: the table stays as
        // it is (the common LoadLibrary of a held DLL).
        if !added.is_empty() {
            self.write_function_table(env);
        }
        Ok(Loaded { base, steps: self.init_steps(&root) })
    }

    #[allow(clippy::too_many_arguments)]
    fn load_dll_inner<E: ModuleEnv>(
        &mut self,
        env: &mut E,
        req: &Request,
        importer: &str,
        search: Search,
        depth: u32,
        static_import: bool,
        added: &mut Vec<String>,
    ) -> Result<u64, RunError> {
        let mut side_by_side = None;
        let (key, search) = match req {
            Request::Name(n) => {
                let (key, system_only) = Self::host_name(n, importer)?;
                if apiset::lookup(n).is_none() {
                    // The importer's manifest, then the program's.
                    let own = self.loading.map(|i| &self.dll_contexts[i].blob);
                    side_by_side = own
                        .into_iter()
                        .chain(&self.context)
                        .find_map(|c| crate::actctx::dll_path(c, &key))
                        .and_then(|p| parse_request(&p).ok());
                }
                (key, if system_only { Search::SYSTEM32 } else { search })
            }
            Request::Path { .. } => (req.key(), search),
        };
        if let Some(m) = self.get(&key) {
            return Ok(m.base);
        }
        if depth > MAX_FORWARDER_DEPTH {
            return Err(LoadError::TooManyModules.into());
        }
        let req = side_by_side.as_ref().unwrap_or(req);
        let (path, file) = match self.open_dll(env, req, &key, search) {
            Ok(found) => found,
            Err(RunError::Load(LoadError::DllNotFound(_))) if static_import && thunks::is_known_dll(&key) => {
                return self.synthesize(env, &key, added);
            }
            Err(e) => return Err(e),
        };
        let mut file = Opened::new(file, self.wow64)?;
        loader::process::check_image(&file.image, &key, true)?;
        // An executable loaded as a library is not started.
        if !file.image.is_dll {
            file.image.entry_rva = 0;
        }
        let target = self.redirects.iter().find(|r| path.eq_ignore_ascii_case(&r.module)).map(|r| r.target.clone());
        let manifest = file.resource(crate::actctx::RT_MANIFEST, crate::actctx::DLL_MANIFEST);
        let own = manifest.filter(|_| file.image.is_dll).and_then(|m| self.dll_context(env, &path, &m));
        // Nothing of the file stays but the laid-out image, or its mapping,
        // while the imports load, which may read more files (D831).
        let (image, contents) = file.contents(target.is_none())?;
        // Without a manifest of its own it has its importer's context.
        let importers = self.loading;
        self.loading = own.or(importers);
        let base = match (target, contents) {
            (Some(target), Contents::Laid(mapped)) => {
                self.map_redirected(env, &key, &path, &image, mapped, &target, search, depth, added)
            }
            (_, contents) => self.map_and_bind(env, &key, &path, &image, contents, search, depth, added, false),
        };
        self.loading = importers;
        base
    }

    /// The context of the DLL at `path`, whose own manifest is `manifest`:
    /// its place in `dll_contexts`. `None`, and a line in the log, when the
    /// manifest names an assembly that is not there: the DLL is then loaded
    /// without it, where Windows refuses the DLL (D1625).
    fn dll_context<E: ModuleEnv>(&mut self, env: &mut E, path: &str, manifest: &[u8]) -> Option<usize> {
        let blob = match crate::actctx::dll_context(env.files()?, path, manifest, self.wow64) {
            Ok(b) => b,
            Err(e) => {
                env.log(&format!("{path}: its side-by-side configuration does not hold (manifest error {e:?})"));
                return None;
            }
        };
        if let Some(i) = self.dll_contexts.iter().position(|c| c.blob == blob) {
            return Some(i);
        }
        let bytes = blob.clone();
        let placed = env.vm(|vm| {
            crate::process::place(vm, "activation context", None, bytes.len(), Protect::ReadOnly, |_| Ok(bytes))
        });
        let at = placed.map_err(|e| env.log(&format!("{path}: {e}"))).ok()?;
        self.dll_contexts.push(DllContext { blob, at });
        Some(self.dll_contexts.len() - 1)
    }

    /// Where the guest has the context that the entry point of the module at
    /// `base` runs in, if that is not the process's (D1625).
    pub fn entry_context(&self, base: u64) -> Option<u64> {
        let i = self.by_base(base)?.context?;
        Some(self.dll_contexts[i].at)
    }

    /// D790, D837: map a redirected DLL so that none of its code runs. No
    /// entry point (no `DllMain`), no TLS index or callbacks, its imports
    /// not bound (nothing of its code reads its IAT, and binding would load
    /// and run its dependencies), no exception table. The target loads
    /// under its own name; each export of the image gets a jump to the
    /// target's export of the same name, or to a fail-closed thunk when the
    /// target has none. The jumps are written before the image's pages get their
    /// protections, so no page is ever writable and executable.
    #[allow(clippy::too_many_arguments)]
    fn map_redirected<E: ModuleEnv>(
        &mut self,
        env: &mut E,
        key: &str,
        path: &str,
        image: &Image,
        mut mapped: Vec<u8>,
        target: &str,
        search: Search,
        depth: u32,
        added: &mut Vec<String>,
    ) -> Result<u64, RunError> {
        if self.loaded.len() >= MAX_MODULES {
            return Err(LoadError::TooManyModules.into());
        }
        let target_req = parse_request(target)?;
        let target_key = target_req.key();
        let base = env.vm(|vm| reserve_image(vm, image, &mut mapped))?;
        let exports = match pe::exports(&mapped, image) {
            Ok(e) => e.unwrap_or_default(),
            Err(e) => {
                let _ = env.vm(|vm| vm.release(base));
                return Err(LoadError::Pe(e).into());
            }
        };
        let size = image.size_of_image as u64;
        if let Err(e) =
            self.register(env, key, path, base, size, None, false, false, vec![target_key.clone()], None, None, added)
        {
            let _ = env.vm(|vm| vm.release(base));
            return Err(e);
        }
        self.table.insert(Module::from_image(key, base, &mapped, image)?)?;
        let target_base = self.load_dll_inner(env, &target_req, key, search, depth + 1, false, added)?;
        let target_exports = self.table.get(&target_key).map(|m| m.exports.clone()).unwrap_or_default();
        let named: std::collections::BTreeMap<u16, &str> = exports.names().map(|(n, i)| (i, n)).collect();
        let mut sites = Vec::new();
        for (index, target) in exports.targets().enumerate() {
            let Some(target) = target else { continue };
            let pe::ExportTarget::Rva(rva) = target else {
                return Err(RunError::Status {
                    what: format!("{path}: a forwarded export cannot be redirected (D790, D837)"),
                    status: NtStatus::INVALID_IMAGE_FORMAT,
                });
            };
            let name = named.get(&(index as u16)).copied();
            let to = match name.and_then(|n| target_exports.by_name(n)) {
                Some(pe::ExportTarget::Rva(r)) => target_base + r as u64,
                _ => {
                    let what = match name {
                        Some(n) => format!("{key}!{n}"),
                        None => format!("{key}!#{}", exports.ordinal_base as usize + index),
                    };
                    let (pool, wow64) = (&mut self.thunks, self.wow64);
                    env.vm(|vm| pool.get(vm, what, wow64))
                        .map_err(|err| RunError::Vm { what: "fail-closed thunk", err })?
                }
            };
            sites.push((rva, to));
        }
        let sites = export_jump_sites(image, sites).map_err(|why| RunError::Status {
            what: format!("{path}: {why} (D790, D837)"),
            status: NtStatus::INVALID_IMAGE_FORMAT,
        })?;
        for &(rva, to) in &sites {
            let at = rva as usize;
            if image.pe32plus {
                mapped[at..at + EXPORT_JUMP_SIZE].copy_from_slice(&export_jump(to));
            } else {
                mapped[at..at + EXPORT_JUMP_SIZE_X86].copy_from_slice(&export_jump_x86(base + rva as u64, to));
            }
        }
        env.vm(|vm| write_image(vm, image, base, &mapped))?;
        env.log(&format!(
            "{key} is mapped without running it (an export redirect); its {} exports lead to {target_key} (D790, D837)",
            sites.len()
        ));
        Ok(base)
    }

    /// Find and open a DLL: its DOS path and file.
    fn open_dll<E: ModuleEnv>(
        &mut self,
        env: &mut E,
        req: &Request,
        key: &str,
        search: Search,
    ) -> Result<(String, ImageFile), RunError> {
        let not_found = |s: NtStatus| {
            matches!(
                s,
                NtStatus::OBJECT_NAME_NOT_FOUND | NtStatus::OBJECT_PATH_NOT_FOUND | NtStatus::OBJECT_NAME_INVALID
            )
        };
        let candidates: Vec<(String, String)> = match req {
            Request::Path { nt, dos } => vec![(nt.clone(), dos.clone())],
            Request::Name(_) => {
                let mut c = Vec::new();
                if search.dll_dir
                    && let Some(dir) = self.load_dir.as_deref()
                {
                    let dos = format!("{dir}{key}");
                    c.push((format!(r"\??\{dos}"), dos));
                }
                if search.app
                    && let Some(app) = self.app_dir.as_deref()
                {
                    let dos = format!("{app}{key}");
                    c.push((format!(r"\??\{dos}"), dos));
                }
                // The search path string's directories (D908, D912), in the
                // standard order only: the DLL directory after the
                // application directory, the current directory after
                // System32. One that repeats the application directory or
                // System32 is not read again.
                let standard = search.app && search.system32;
                // A 32-bit process's come from SysWOW64, recorded under
                // System32, as GetModuleFileNameW reports them (D1128).
                let nt_system = if self.wow64 { SYSWOW64 } else { SYSTEM32 };
                let system = r"C:\Windows\System32\";
                let again = |dir: &str| {
                    dir.eq_ignore_ascii_case(system)
                        || self.app_dir.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(dir))
                };
                if standard {
                    for dir in self.dll_path.before_system.iter().filter(|d| !again(d)) {
                        let dos = format!("{dir}{key}");
                        c.push((format!(r"\??\{dos}"), dos));
                    }
                }
                if search.system32 {
                    c.push((format!("{nt_system}{key}"), format!(r"{system}{key}")));
                }
                if standard {
                    for dir in self.dll_path.after_system.iter().filter(|d| !again(d)) {
                        let dos = format!("{dir}{key}");
                        c.push((format!(r"\??\{dos}"), dos));
                    }
                }
                c
            }
        };
        for (nt, dos) in candidates {
            if dos.encode_utf16().count() > ldr::MAX_FULL_NAME {
                return Err(RunError::Status { what: format!("module name {dos}"), status: NtStatus::NAME_TOO_LONG });
            }
            // A path under System32 is SysWOW64's for 32-bit code, as its
            // file calls see it (D1128, D1136).
            let name: Vec<u16> = nt.encode_utf16().collect();
            let nt = match nt_abi::wow64::redirect_system32(&name, true) {
                Some(n) if self.wow64 => String::from_utf16_lossy(&n),
                _ => nt,
            };
            match env.open_image(&nt) {
                Ok(file) => return Ok((dos, file)),
                Err(s) if not_found(s) => continue,
                Err(status) => return Err(RunError::Status { what: format!("reading {dos}"), status }),
            }
        }
        Err(LoadError::DllNotFound(key.to_string()).into())
    }

    /// A stand-in for a missing known DLL: a header page, no exports; a PE32
    /// one in a 32-bit process, whose thunks are 32-bit code (D1135, D1172).
    fn synthesize<E: ModuleEnv>(&mut self, env: &mut E, key: &str, added: &mut Vec<String>) -> Result<u64, RunError> {
        if self.loaded.len() >= MAX_MODULES {
            return Err(LoadError::TooManyModules.into());
        }
        let size = 0x1_0000u64;
        let wow64 = self.wow64;
        let base = env
            .vm(|vm| -> Result<u64, VmError> {
                let b = vm.reserve(None, size, MemType::Image, Protect::ReadOnly)?;
                vm.commit(b, PAGE_SIZE, Protect::ReadWrite)?;
                let header = match wow64 {
                    true => thunks::synthetic_header32(b as u32, size as u32),
                    false => thunks::synthetic_header(b, size as u32),
                };
                vm.write(b, &header)?;
                vm.protect(b, PAGE_SIZE, Protect::ReadOnly)?;
                Ok(b)
            })
            .map_err(|err| RunError::Vm { what: "synthesized module", err })?;
        env.log(&format!("{key} is not available; its functions fail closed"));
        let path = format!(r"C:\Windows\System32\{key}");
        self.register(env, key, &path, base, size, None, false, true, Vec::new(), None, None, added)?;
        self.table.insert(Module::mock(key, base, pe::Exports::default()))?;
        Ok(base)
    }

    /// Record a mapped module: the table entry, its LDR entry, and the
    /// load-order lists.
    #[allow(clippy::too_many_arguments)]
    fn register<E: ModuleEnv>(
        &mut self,
        env: &mut E,
        key: &str,
        path: &str,
        base: u64,
        size: u64,
        entry: Option<u64>,
        is_exe: bool,
        synthetic: bool,
        deps: Vec<String>,
        tls: Option<TlsInfo>,
        tls_callbacks: Option<u64>,
        added: &mut Vec<String>,
    ) -> Result<(), RunError> {
        let ldr_err = |err| RunError::Vm { what: "loader data", err };
        let x86 = self.wow64;
        if self.ldr.is_none() {
            let r = env.vm(|vm| -> Result<u64, VmError> {
                let b = vm.reserve(None, LdrRegion::SIZE, MemType::Private, Protect::ReadWrite)?;
                vm.commit(b, LdrRegion::SIZE, Protect::ReadWrite)?;
                vm.write(b, &ldr::ldr_data(b, x86))?;
                Ok(b)
            });
            self.ldr = Some(LdrRegion::new(r.map_err(ldr_err)?));
        }
        let region = self.ldr.as_mut().expect("created above");
        let slot = region.slots.iter().position(|u| !u).ok_or(LoadError::TooManyModules)?;
        region.slots[slot] = true;
        let at = region.slot_addr(slot);
        let mut flags = Le::IN_LEGACY_LISTS;
        if !is_exe {
            flags |= Le::IMAGE_DLL;
        }
        if self.pin_new {
            flags |= Le::PROCESS_STATIC_IMPORT;
        }
        let info = EntryInfo {
            base,
            entry_point: entry.unwrap_or(0),
            size_of_image: size as u32,
            full_name: path,
            flags,
            load_count: if self.pin_new { Le::PINNED_LOAD_COUNT } else { 1 },
            tls_index: tls.as_ref().map_or(0xFFFF, |t| t.index as u16),
            time_date_stamp: 0,
            original_base: base,
            load_reason: if self.pin_new { Le::LOAD_REASON_STATIC_DEPENDENCY } else { Le::LOAD_REASON_DYNAMIC_LOAD },
        };
        env.vm(|vm| vm.write(at, &ldr::entry(&info, at, x86))).map_err(ldr_err)?;
        self.loaded.push(LoadedModule {
            name: key.to_string(),
            base,
            size,
            entry,
            path: path.to_string(),
            is_exe,
            synthetic,
            deps,
            tls,
            tls_callbacks,
            refs: 0,
            pinned: self.pin_new || is_exe,
            attached: false,
            initializing: false,
            unloading: false,
            detached: false,
            thread_calls: true,
            exception: (0, 0),
            slot,
            context: self.loading,
        });
        added.push(key.to_string());
        self.write_lists(env)
    }

    /// Keep the `PEB_LDR_DATA` in ntdll's own data from now on, where Windows
    /// has it (D1643). Before guest code runs, which would know the old place.
    /// An ntdll without the export (a test's) leaves it in the region.
    pub fn move_ldr_data<E: ModuleEnv>(&mut self, env: &mut E) -> Result<(), RunError> {
        let symbol = Symbol::Name("minwine_ldr_data".into());
        let Ok((_, at)) = self.table.resolve("ntdll.dll", "ntdll.dll", &symbol) else { return Ok(()) };
        let Some(region) = &mut self.ldr else { return Ok(()) };
        region.ldr = at;
        env.vm(|vm| vm.write(at, &ldr::ldr_data(at, self.wow64)))
            .map_err(|err| RunError::Vm { what: "loader data", err })?;
        self.write_lists(env)
    }

    /// Chain the LDR entries into the PEB's lists, as the table says.
    fn write_lists<E: ModuleEnv>(&self, env: &mut E) -> Result<(), RunError> {
        let Some(region) = &self.ldr else { return Ok(()) };
        let addr = |m: &LoadedModule| region.slot_addr(m.slot);
        // The program first, as Windows' list has it (inferred: not
        // documented; m10_witcher_imports observes it), then the rest in
        // the order they loaded (D771).
        let exe_first = self.loaded.iter().filter(|m| m.is_exe).chain(self.loaded.iter().filter(|m| !m.is_exe));
        let order: Vec<u64> = exe_first.map(addr).collect();
        let init: Vec<u64> = self.init_order.iter().filter_map(|n| self.get(n)).map(addr).collect();
        // A WoW64 process's lists are 32-bit code's (D1132).
        let x86 = self.wow64;
        let mut writes = ldr::link(region.ldr_addr(), List::Load, &order, x86);
        writes.extend(ldr::link(region.ldr_addr(), List::Memory, &order, x86));
        writes.extend(ldr::link(region.ldr_addr(), List::Initialization, &init, x86));
        for m in self.loaded.iter().filter(|m| !self.init_order.contains(&m.name)) {
            writes.push(ldr::unlink(addr(m), List::Initialization, x86));
        }
        env.vm(|vm| -> Result<(), VmError> {
            // One `LIST_ENTRY` store each (16 bytes, 8 in x86), in this order.
            for (at, flink, blink) in writes {
                if x86 {
                    let b = [(flink as u32).to_le_bytes(), (blink as u32).to_le_bytes()].concat();
                    vm.write(at, &b)?;
                } else {
                    let mut b = [0u8; ListEntry::SIZE];
                    ListEntry { flink, blink }.write_to(&mut b);
                    vm.write(at, &b)?;
                }
            }
            Ok(())
        })
        .map_err(|err| RunError::Vm { what: "loader data", err })
    }

    /// Set bits in a module's LDR `Flags`.
    fn set_ldr_flags<E: ModuleEnv>(&self, env: &mut E, key: &str, set: u32) {
        let (Some(region), Some(m)) = (&self.ldr, self.get(key)) else { return };
        let flags = if self.wow64 { Le::x86_offset("flags") } else { offset_of!(Le, flags) };
        let at = region.slot_addr(m.slot) + (offset_of!(LdrSlot, entry) + flags) as u64;
        env.vm(|vm| {
            let mut b = [0u8; 4];
            if vm.read(at, &mut b).is_ok() {
                let _ = vm.write(at, &(u32::from_le_bytes(b) | set).to_le_bytes());
            }
        });
    }

    /// Reserve, relocate, assign TLS, register, load the imports (searched
    /// as `search` says), bind, write or map.
    #[allow(clippy::too_many_arguments)]
    fn map_and_bind<E: ModuleEnv>(
        &mut self,
        env: &mut E,
        key: &str,
        path: &str,
        image: &Image,
        mut mapped: Contents,
        search: Search,
        depth: u32,
        added: &mut Vec<String>,
        is_exe: bool,
    ) -> Result<u64, RunError> {
        if self.loaded.len() >= MAX_MODULES {
            return Err(LoadError::TooManyModules.into());
        }
        if self.get(key).is_some() {
            return Err(LoadError::DuplicateModule(key.to_string()).into());
        }
        let base = match self.exe_range.take_if(|_| is_exe) {
            Some(b) => b,
            None => env.vm(|vm| mapped.reserve(vm, image))?,
        };
        let entry = (image.entry_rva != 0).then(|| base + image.entry_rva as u64);
        let (tls, callbacks) = match self.assign_tls(&mut mapped, image, base) {
            Ok(t) => t,
            Err(e) => {
                let _ = env.vm(|vm| vm.release(base));
                return Err(e);
            }
        };
        let mut imports = match pe::imports(&mapped, image) {
            Ok(i) => i,
            Err(e) => {
                self.free_tls_index(&tls);
                let _ = env.vm(|vm| vm.release(base));
                return Err(LoadError::Pe(e).into());
            }
        };
        // The runtime's DLL starts a managed exe, which need not import it: an
        // x64 one has no import table (D1621).
        if is_exe && image.dirs.clr.is_some() && !imports.iter().any(|i| i.dll.eq_ignore_ascii_case(MSCOREE)) {
            imports.push(pe::ImportDll { dll: MSCOREE.into(), entries: Vec::new() });
        }
        let mut deps = Vec::new();
        for imp in &imports {
            if let Ok((k, _)) = Self::host_name(&imp.dll, key)
                && k != key
                && !deps.contains(&k)
            {
                deps.push(k);
            }
        }
        // Registered before its imports load, so import cycles resolve.
        let size = image.size_of_image as u64;
        if let Err(e) =
            self.register(env, key, path, base, size, entry, is_exe, false, deps, tls.clone(), callbacks, added)
        {
            self.free_tls_index(&tls);
            let _ = env.vm(|vm| vm.release(base));
            return Err(e);
        }
        self.table.insert(Module::from_image(key, base, &mapped, image)?)?;
        if let (Some(m), Some(d)) = (self.get_mut(key), image.dirs.exception) {
            m.exception = (d.rva, d.size);
        }
        for imp in &imports {
            self.load_dll_inner(env, &Request::Name(imp.dll.clone()), key, search, depth + 1, true, added)?;
        }
        // A forwarder can lead to a DLL nothing imports yet (kernel32 to
        // kernelbase): load it, as Windows does, and bind again. Each round
        // loads one more module, so this ends.
        let slots = loop {
            let (table, thunk_pool, wow64) = (&self.table, &mut self.thunks, self.wow64);
            let r = env.vm(|vm| {
                loader::resolve_imports(&imports, key, table, |e| match e {
                    LoadError::ExportNotFound { dll, symbol } => {
                        thunk_pool.get(vm, format!("{dll}!{symbol}"), wow64).map_err(|_| LoadError::TooManyModules)
                    }
                    e => Err(e),
                })
            });
            match r {
                Ok(slots) => break slots,
                Err(LoadError::DllNotFound(dll)) if self.get(&dll).is_none() => {
                    self.load_dll_inner(env, &Request::Name(dll.clone()), key, search, depth + 1, false, added)?;
                    // It initializes before the module that needed it.
                    if let Some(m) = self.get_mut(key)
                        && !m.deps.contains(&dll)
                    {
                        m.deps.push(dll);
                    }
                }
                Err(e) => return Err(e.into()),
            }
        };
        for (rva, address) in slots {
            // `pe::imports` checked that every slot lies in the image.
            if image.pe32plus {
                mapped.write(rva, &address.to_le_bytes());
            } else {
                // A PE32 image has 4-byte slots (D1126).
                let address = u32::try_from(address)
                    .map_err(|_| LoadError::Pe(pe::PeError::BadImportDirectory { reason: "IAT value above 4 GiB" }))?;
                mapped.write(rva, &address.to_le_bytes());
            }
        }
        env.vm(|vm| mapped.place(vm, image, base))?;
        Ok(base)
    }

    /// Give a module with a TLS directory an index, written to its
    /// `_tls_index` slot in `mapped`. Returns the TLS state and the
    /// callback array's address.
    fn assign_tls(
        &mut self,
        mapped: &mut Contents,
        image: &Image,
        base: u64,
    ) -> Result<(Option<TlsInfo>, Option<u64>), RunError> {
        let Some(t) = pe::tls(&*mapped, image, base).map_err(LoadError::Pe)? else { return Ok((None, None)) };
        if t.template_size as u64 + t.zero_fill as u64 > MAX_TLS_BLOCK {
            return Err(LoadError::Pe(pe::PeError::BadTlsDirectory { reason: "TLS block too large" }).into());
        }
        if self.tls_used.is_empty() {
            self.tls_used = vec![false; MAX_MODULES];
        }
        let index = self.tls_used.iter().position(|u| !u).ok_or(LoadError::TooManyModules)?;
        self.tls_used[index] = true;
        // `pe::tls` checked that both lie in the image.
        mapped.write(t.index_rva, &(index as u32).to_le_bytes());
        let template = pe::bytes_at(&*mapped, t.template_rva, t.template_size as usize).expect("in the image");
        let callbacks = t.callbacks_rva.map(|rva| base + rva as u64);
        Ok((Some(TlsInfo { index: index as u32, template, zero_fill: t.zero_fill }), callbacks))
    }

    fn free_tls_index(&mut self, tls: &Option<TlsInfo>) {
        if let Some(t) = tls
            && let Some(u) = self.tls_used.get_mut(t.index as usize)
        {
            *u = false;
        }
    }

    /// The main thread's TEB is known: lay out its static TLS for every
    /// module loaded so far.
    pub fn set_main_teb<E: ModuleEnv>(&mut self, env: &mut E, teb: u64) -> Result<(), RunError> {
        self.add_thread(env, teb)
    }

    /// A thread with TEB `teb` starts (M6): give it a TLS pointer array and
    /// a block for every module with static TLS.
    pub fn add_thread<E: ModuleEnv>(&mut self, env: &mut E, teb_addr: u64) -> Result<(), RunError> {
        if self.tls_threads.iter().any(|t| t.teb == teb_addr) {
            return Ok(());
        }
        let slot32 = self.tls_slot32(teb_addr);
        let array = env
            .vm(|vm| -> Result<u64, VmError> {
                let a = vm.reserve(None, TLS_ARRAY_SIZE, MemType::Private, Protect::ReadWrite)?;
                vm.commit(a, TLS_ARRAY_SIZE, Protect::ReadWrite)?;
                vm.write(teb_addr + offset_of!(Teb, thread_local_storage_pointer) as u64, &a.to_le_bytes())?;
                // 32-bit code reads the TEB32's pointer (D1132).
                if let Some(at) = slot32 {
                    vm.write(at, &(a as u32).to_le_bytes())?;
                }
                Ok(a)
            })
            .map_err(|err| RunError::Vm { what: "static TLS", err })?;
        self.tls_threads.push(TlsThread { teb: teb_addr, array, blocks: Default::default() });
        let all: Vec<String> = self.loaded.iter().map(|m| m.name.clone()).collect();
        self.setup_tls(env, &all)
    }

    /// The thread with TEB `teb` ends (`LdrShutdownThread`): free its
    /// blocks and its array.
    pub fn remove_thread<E: ModuleEnv>(&mut self, env: &mut E, teb_addr: u64) {
        let Some(i) = self.tls_threads.iter().position(|t| t.teb == teb_addr) else { return };
        let t = self.tls_threads.remove(i);
        let slot32 = self.tls_slot32(teb_addr);
        env.vm(|vm| {
            for &b in t.blocks.values() {
                let _ = vm.release(b);
            }
            let _ = vm.write(teb_addr + offset_of!(Teb, thread_local_storage_pointer) as u64, &0u64.to_le_bytes());
            if let Some(at) = slot32 {
                let _ = vm.write(at, &0u32.to_le_bytes());
            }
            let _ = vm.release(t.array);
        });
    }

    /// In a WoW64 process, the TEB32's `ThreadLocalStoragePointer` of the
    /// thread whose TEB64 is at `teb_addr`.
    fn tls_slot32(&self, teb_addr: u64) -> Option<u64> {
        self.wow64.then(|| {
            teb_addr
                + u64::from(loader::process::x86::TEB32_OFFSET)
                + Teb::x86_offset("thread_local_storage_pointer") as u64
        })
    }

    /// The block of module `name` in the thread with TEB `teb`.
    pub fn tls_block(&self, teb_addr: u64, name: &str) -> Option<u64> {
        let index = self.get(name)?.tls.as_ref()?.index;
        self.tls_threads.iter().find(|t| t.teb == teb_addr)?.blocks.get(&index).copied()
    }

    /// Allocate every thread's TLS blocks for `names` that it lacks.
    fn setup_tls<E: ModuleEnv>(&mut self, env: &mut E, names: &[String]) -> Result<(), RunError> {
        let tls_err = |err| RunError::Vm { what: "static TLS", err };
        for name in names {
            let Some(t) = self.get(name).and_then(|m| m.tls.clone()) else { continue };
            for thread in &mut self.tls_threads {
                if thread.blocks.contains_key(&t.index) {
                    continue;
                }
                let size = (t.template.len() as u64 + t.zero_fill as u64).max(1);
                let array = thread.array;
                let x86 = self.wow64;
                let block = env
                    .vm(|vm| -> Result<u64, VmError> {
                        let b = vm.reserve(None, size, MemType::Private, Protect::ReadWrite)?;
                        vm.commit(b, size, Protect::ReadWrite)?;
                        vm.write(b, &t.template)?;
                        // A pointer-sized element: 4 bytes for 32-bit code (D1132).
                        if x86 {
                            vm.write(array + 4 * t.index as u64, &(b as u32).to_le_bytes())?;
                        } else {
                            vm.write(array + 8 * t.index as u64, &b.to_le_bytes())?;
                        }
                        Ok(b)
                    })
                    .map_err(tls_err)?;
                thread.blocks.insert(t.index, block);
            }
        }
        Ok(())
    }

    /// Count the references a successful load created: one per importer
    /// for each dependency, and one for the caller of `LdrLoadDll`.
    fn commit_refs(&mut self, added: &[String], root: Option<&str>) {
        for name in added {
            let deps = self.get(name).map(|m| m.deps.clone()).unwrap_or_default();
            for d in deps {
                if let Some(m) = self.get_mut(&d) {
                    m.refs += 1;
                }
            }
        }
        if let Some(r) = root
            && let Some(m) = self.get_mut(r)
        {
            m.refs += 1;
        }
    }

    fn roll_back<E: ModuleEnv>(&mut self, env: &mut E, added: &[String]) {
        let mut release = Vec::new();
        for name in added.iter().rev() {
            self.table.remove(name);
            if let Some(i) = self.loaded.iter().position(|m| &m.name == name) {
                let m = self.loaded.remove(i);
                self.free_tls_index(&m.tls);
                if let Some(r) = self.ldr.as_mut() {
                    r.slots[m.slot] = false;
                }
                release.push(m.base);
            }
        }
        let _ = self.write_lists(env);
        // Out of the function table before the memory goes (D77).
        self.write_function_table(env);
        for base in release {
            let _ = env.vm(|vm| vm.release(base));
        }
    }

    /// Rewrite ntdll's `KiUserInvertedFunctionTable` from the loaded
    /// modules, sorted by base (D77). The epoch is odd while the entries
    /// change, so a reader on another thread retries. Called under the
    /// loader lock at the end of every load and before an unload releases
    /// memory; nothing happens until ntdll, which holds the table, is
    /// loaded.
    fn write_function_table<E: ModuleEnv>(&mut self, env: &mut E) {
        type Table = InvertedFunctionTable;
        /// The header's bytes, before the entries.
        const TABLE_HEADER: usize = offset_of!(Table, table_entry);
        const ENTRY: usize = size_of::<InvertedFunctionTableEntry>();
        // A 32-bit process has no x64 unwind data to publish (D1130).
        if self.wow64 {
            return;
        }
        let symbol = Symbol::Name("KiUserInvertedFunctionTable".into());
        let Ok((_, at)) = self.table.resolve("ntdll.dll", "ntdll.dll", &symbol) else { return };
        let mut images: Vec<&LoadedModule> = self.loaded.iter().collect();
        images.sort_by_key(|m| m.base);
        images.truncate(Table::MAX_ENTRIES);
        let mut entries = vec![0u8; images.len() * ENTRY];
        for (m, e) in images.iter().zip(entries.as_chunks_mut::<ENTRY>().0) {
            let (rva, size) = m.exception;
            let function_table = if size != 0 { m.base + rva as u64 } else { 0 };
            InvertedFunctionTableEntry {
                function_table,
                image_base: m.base,
                size_of_image: m.size as u32,
                size_of_table: size,
            }
            .write_to(e);
        }
        // The header, written in one store after the entries: `CurrentSize`,
        // `MaximumSize`, `Epoch` (still odd) and `Overflow` (0).
        let mut header = [0u8; TABLE_HEADER];
        (images.len() as u32).write_to(&mut header[offset_of!(Table, current_size)..]);
        (Table::MAX_ENTRIES as u32).write_to(&mut header[offset_of!(Table, maximum_size)..]);
        let busy = self.table_epoch.wrapping_add(1) | 1;
        let done = busy.wrapping_add(1);
        busy.write_to(&mut header[offset_of!(Table, epoch)..]);
        // Four separate stores in this order, which readers rely on (D688
        // rule 10): the epoch odd, the entries, the header, the epoch even.
        let epoch = at + offset_of!(Table, epoch) as u64;
        let r = env.vm(|vm| -> Result<(), VmError> {
            vm.write(epoch, &busy.to_le_bytes())?;
            vm.write(at + offset_of!(Table, table_entry) as u64, &entries)?;
            vm.write(at, &header)?;
            vm.write(epoch, &done.to_le_bytes())
        });
        match r {
            Ok(()) => self.table_epoch = done,
            Err(e) => env.log(&format!("KiUserInvertedFunctionTable: {e}")),
        }
    }

    /// The initialization steps for `root` and what it depends on that is
    /// not initialized yet, dependencies first.
    pub fn init_steps(&self, root: &str) -> Vec<InitStep> {
        let deps = |n: &str| self.get(n).map(|m| m.deps.clone()).unwrap_or_default();
        let done = |n: &str| self.get(n).is_none_or(|m| m.attached || m.initializing);
        loader::init_order(&module_key(root), deps, done)
            .into_iter()
            .filter_map(|n| self.get(&n))
            .map(|m| InitStep {
                name: m.name.clone(),
                base: m.base,
                callbacks: m.tls_callbacks,
                entry: if m.is_exe { None } else { m.entry },
            })
            .collect()
    }

    /// A module's initialization is starting: it joins the initialization
    /// order list (the exe never does).
    pub fn begin_init<E: ModuleEnv>(&mut self, env: &mut E, key: &str) {
        if let Some(m) = self.get_mut(key) {
            m.initializing = true;
        }
        if self.get(key).is_some_and(|m| !m.is_exe) && !self.init_order.iter().any(|n| n == key) {
            self.init_order.push(key.to_string());
            let _ = self.write_lists(env);
        }
    }

    /// A module's initialization succeeded.
    pub fn end_init<E: ModuleEnv>(&mut self, env: &mut E, key: &str) {
        if let Some(m) = self.get_mut(key) {
            m.attached = true;
            m.initializing = false;
        }
        self.set_ldr_flags(env, key, Le::ENTRY_PROCESSED | Le::PROCESS_ATTACH_CALLED);
    }

    /// Process shutdown (`LdrShutdownProcess`, or the exe's entry point
    /// returned): the detach steps for every initialized module, the DLLs
    /// in reverse initialization order, then the exe's TLS callbacks (as
    /// Windows's LdrShutdownProcess does; Wine does not call them). ntdll's
    /// own entry is never called for detach. A second call returns nothing.
    /// `PEB_LDR_DATA.ShutdownInProgress` is set first
    /// (`RtlDllShutdownInProgress`).
    pub fn shutdown_steps<E: ModuleEnv>(&mut self, env: &mut E) -> Vec<InitStep> {
        if std::mem::replace(&mut self.shutdown, true) {
            return Vec::new();
        }
        if let Some(region) = &self.ldr {
            let at = region.ldr_addr() + offset_of!(PebLdrData, shutdown_in_progress) as u64;
            env.vm(|vm| {
                let _ = vm.write(at, &[1]);
            });
        }
        let mut steps = Vec::new();
        for name in self.init_order.iter().rev() {
            if let Some(m) = self.get(name)
                && m.attached
                && m.name != "ntdll.dll"
            {
                steps.push(InitStep { name: m.name.clone(), base: m.base, callbacks: m.tls_callbacks, entry: m.entry });
            }
        }
        if let Some(exe) = self.loaded.iter().find(|m| m.is_exe && m.tls_callbacks.is_some()) {
            steps.push(InitStep { name: exe.name.clone(), base: exe.base, callbacks: exe.tls_callbacks, entry: None });
        }
        steps
    }

    /// The detach of the module at `base` is starting. False if it began
    /// before: a detach that ends the process leaves its module in the
    /// shutdown's steps, and is not to run twice (D1078).
    pub fn begin_detach(&mut self, base: u64) -> bool {
        let Some(m) = self.loaded.iter_mut().find(|m| m.base == base) else { return false };
        !std::mem::replace(&mut m.detached, true)
    }

    /// The thread notifications (M6): for `DLL_THREAD_ATTACH`, every
    /// initialized module that takes thread calls, in initialization order,
    /// then the exe's TLS callbacks; for `DLL_THREAD_DETACH` the modules in
    /// reverse, then the exe's callbacks, as Windows's loader does. ntdll
    /// is included: its own `DllMain` keeps the list of TEBs. Nothing once
    /// the process is shutting down.
    pub fn thread_steps(&self, attach: bool) -> Vec<InitStep> {
        if self.shutdown {
            return Vec::new();
        }
        let step = |m: &LoadedModule| InitStep {
            name: m.name.clone(),
            base: m.base,
            callbacks: m.tls_callbacks,
            entry: if m.is_exe { None } else { m.entry },
        };
        let wanted = |n: &String| self.get(n).filter(|m| m.attached && m.thread_calls);
        let mut steps: Vec<InitStep> = if attach {
            self.init_order.iter().filter_map(wanted).map(step).collect()
        } else {
            self.init_order.iter().rev().filter_map(wanted).map(step).collect()
        };
        if let Some(exe) = self.loaded.iter().find(|m| m.is_exe && m.tls_callbacks.is_some()) {
            steps.push(step(exe));
        }
        steps
    }

    /// Is the process shutting down (`RtlDllShutdownInProgress`)?
    pub fn shutting_down(&self) -> bool {
        self.shutdown
    }

    /// `LdrUnloadDll`: drop a reference to the module at `base`. If it was
    /// the last, the module and the dependencies only it held are to be
    /// unloaded: returns their detach steps (to call first) and their keys
    /// (for [`Modules::finish_unload`]). Pinned modules stay, and a module
    /// given up already is not given up again, whatever references its
    /// detach takes and drops (D1078).
    ///
    /// Once the process is shutting down nothing is given up (D1077): the
    /// caller may be the module itself, in its detach, and
    /// [`Modules::shutdown_steps`] has every detach already. That Windows
    /// answers success and unloads nothing there is inferred, not observed.
    pub fn release(&mut self, base: u64) -> Result<(Vec<InitStep>, Vec<String>), NtStatus> {
        let root = self.by_base(base).ok_or(NtStatus::DLL_NOT_FOUND)?;
        if root.pinned || self.shutdown {
            return Ok((Vec::new(), Vec::new()));
        }
        let mut go = Vec::new();
        let mut work = vec![root.name.clone()];
        while let Some(name) = work.pop() {
            let Some(m) = self.get_mut(&name) else { continue };
            if m.pinned || m.unloading {
                continue;
            }
            m.refs = m.refs.saturating_sub(1);
            if m.refs > 0 {
                continue;
            }
            m.unloading = true;
            work.extend(m.deps.clone());
            go.push(name);
        }
        let steps = self
            .init_order
            .iter()
            .rev()
            .filter(|n| go.contains(n))
            .filter_map(|n| self.get(n))
            .filter(|m| m.attached)
            .map(|m| InitStep { name: m.name.clone(), base: m.base, callbacks: m.tls_callbacks, entry: m.entry })
            .collect();
        Ok((steps, go))
    }

    /// Unmap modules [`Modules::release`] gave up, after their detach calls.
    pub fn finish_unload<E: ModuleEnv>(&mut self, env: &mut E, names: &[String]) {
        // A release that only dropped a reference changes no list or table.
        if names.is_empty() {
            return;
        }
        let mut release = Vec::new();
        for name in names {
            let Some(i) = self.loaded.iter().position(|m| &m.name == name) else { continue };
            let m = self.loaded.remove(i);
            self.table.remove(name);
            self.init_order.retain(|n| n != name);
            if let Some(r) = self.ldr.as_mut() {
                r.slots[m.slot] = false;
            }
            if let Some(t) = &m.tls {
                for thread in &mut self.tls_threads {
                    if let Some(block) = thread.blocks.remove(&t.index) {
                        let array = thread.array;
                        let _ = env.vm(|vm| {
                            let _ = vm.write(array + 8 * t.index as u64, &0u64.to_le_bytes());
                            vm.release(block)
                        });
                    }
                }
                self.free_tls_index(&m.tls);
            }
            release.push(m.base);
        }
        let _ = self.write_lists(env);
        // Out of the function table before the memory goes (D77).
        self.write_function_table(env);
        for base in release {
            let _ = env.vm(|vm| vm.release(base));
        }
    }

    /// Has [`Modules::release`] given up the module at `base`, which is still mapped?
    pub fn leaving(&self, base: u64) -> bool {
        self.by_base(base).is_some_and(|m| m.unloading)
    }

    /// `LdrAddRefDll`: count a reference, or with `LDR_ADDREF_DLL_PIN` (1)
    /// pin the module.
    pub fn add_ref(&mut self, flags: u32, base: u64) -> Result<(), NtStatus> {
        if flags & !1 != 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let key = self.by_base(base).ok_or(NtStatus::DLL_NOT_FOUND)?.name.clone();
        let m = self.get_mut(&key).expect("found above");
        if flags & 1 != 0 {
            m.pinned = true;
        } else {
            m.refs = m.refs.saturating_add(1);
        }
        Ok(())
    }

    /// `LdrDisableThreadCalloutsForDll`.
    pub fn disable_thread_calls<E: ModuleEnv>(&mut self, env: &mut E, base: u64) -> Result<(), NtStatus> {
        let key = self.by_base(base).ok_or(NtStatus::DLL_NOT_FOUND)?.name.clone();
        if let Some(m) = self.get_mut(&key) {
            m.thread_calls = false;
        }
        self.set_ldr_flags(env, &key, Le::DONT_CALL_FOR_THREADS);
        Ok(())
    }

    /// `LdrGetDllHandle`: the base of a loaded module, by file name or path,
    /// API set names included.
    pub fn dll_handle(&self, name: &str) -> Result<u64, NtStatus> {
        let file = name.rsplit(['\\', '/']).next().unwrap_or(name);
        let (key, _) = Self::host_name(file, "").map_err(|_| NtStatus::DLL_NOT_FOUND)?;
        self.get(&key).map(|m| m.base).ok_or(NtStatus::DLL_NOT_FOUND)
    }

    /// `LdrGetProcedureAddress`: the address of `symbol` in the module at
    /// `base`, following forwarders and loading their DLLs, and the
    /// initialization steps of what that loaded. A name the module lacks may
    /// be an added export (D1610). Never a thunk.
    pub fn procedure<E: ModuleEnv>(
        &mut self,
        env: &mut E,
        base: u64,
        symbol: &Symbol,
    ) -> Result<(u64, Vec<InitStep>), NtStatus> {
        let name = self.table.by_base(base).ok_or(NtStatus::DLL_NOT_FOUND)?.name.clone();
        let mut steps = Vec::new();
        for _ in 0..=MAX_FORWARDER_DEPTH {
            match self.table.resolve(&name, &name, symbol) {
                Ok((_, addr)) => return Ok((addr, steps)),
                Err(LoadError::DllNotFound(dll)) => {
                    // A forwarder's target stays loaded: it is pinned.
                    let target = self.load_dll(env, &dll, &name).map_err(|e| status_of(&e))?;
                    let key = self.by_base(target).map(|m| m.name.clone()).expect("just loaded");
                    let all: Vec<String> = self.loaded.iter().map(|m| m.name.clone()).collect();
                    self.setup_tls(env, &all).map_err(|e| status_of(&e))?;
                    steps.extend(self.init_steps(&key));
                }
                Err(LoadError::ExportNotFound { dll, symbol: missing }) => {
                    if let Symbol::Name(asked) = symbol
                        && let Some((addr, more)) = self.added_export(env, &name, asked)
                    {
                        steps.extend(more);
                        return Ok((addr, steps));
                    }
                    // D745: name every miss in the lookup-miss log (D735's
                    // absent DLLs marked, not a real one of the name, which
                    // exports something: D1215); the answer is Windows' for
                    // a missing export.
                    let empty = self.table.get(&dll).is_some_and(|m| m.exports.targets().next().is_none());
                    let absent = if empty && thunks::is_absent_dll(&dll) { " (absent DLL, D735)" } else { "" };
                    env.lookup_miss(&format!("{dll}!{missing}{absent}"));
                    return Err(match missing {
                        Symbol::Ordinal(_) => NtStatus::ORDINAL_NOT_FOUND,
                        Symbol::Name(_) => NtStatus::ENTRYPOINT_NOT_FOUND,
                    });
                }
                Err(LoadError::ForwarderTooDeep { dll, symbol }) => {
                    env.lookup_miss(&format!("{dll}!{symbol} (forwarder chain too deep)"));
                    return Err(NtStatus::ENTRYPOINT_NOT_FOUND);
                }
                Err(e) => return Err(status_of(&RunError::Load(e))),
            }
        }
        env.lookup_miss(&format!("{name}!{symbol} (forwarder chain too deep)"));
        Err(NtStatus::ENTRYPOINT_NOT_FOUND)
    }

    /// The added export (D1610) `name` of the module `module` (its key), and
    /// the initialization steps of what it loaded. `None` when there is none,
    /// or, logged, when its target cannot be loaded or lacks the export: the
    /// lookup then misses as without it.
    fn added_export<E: ModuleEnv>(&mut self, env: &mut E, module: &str, name: &str) -> Option<(u64, Vec<InitStep>)> {
        let a = self.added_exports.iter().find(|a| a.name == name && module_key(&a.module) == module)?.clone();
        let mut added = Vec::new();
        match self.added_export_target(env, &a, module, &mut added) {
            Ok(found) => Some(found),
            Err(e) => {
                self.roll_back(env, &added);
                env.log(&format!("{module}!{name}: {} of {} does not answer it: {e} (D1610)", a.export, a.target));
                None
            }
        }
    }

    /// Load `a`'s target, unless it is loaded, and find its export. What was
    /// loaded and is to go again after an error is left in `added`.
    fn added_export_target<E: ModuleEnv>(
        &mut self,
        env: &mut E,
        a: &AddedExport,
        importer: &str,
        added: &mut Vec<String>,
    ) -> Result<(u64, Vec<InitStep>), RunError> {
        let target = parse_request(&a.target)?;
        let base = self.load_dll_inner(env, &target, importer, Search::DEFAULT, 0, false, added)?;
        let key = self.by_base(base).map(|m| m.name.clone()).expect("just loaded");
        let (_, addr) = self.table.resolve(&key, &key, &Symbol::Name(a.export.clone()))?;
        // The target stays loaded, pinned, as a forwarder's does.
        let new = std::mem::take(added);
        self.commit_refs(&new, None);
        if let Some(m) = self.get_mut(&key) {
            m.pinned = true;
        }
        self.write_function_table(env);
        self.setup_tls(env, &new)?;
        Ok((addr, self.init_steps(&key)))
    }
}

#[cfg(test)]
mod tests;
