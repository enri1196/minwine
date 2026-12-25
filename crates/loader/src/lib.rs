//! The loader. Runs in the guest process (plan §2): compatibility, not
//! security.
//!
//! Milestones (plan §5):
//! - M1: module table; import binding by name and ordinal; forwarders
//!   (named and `#ordinal`); API set resolution from `api/apiset.txt`; TLS
//!   directory parsing. Delay-load imports are left to the image's own
//!   `__delayLoadHelper2`.
//! - M2: PEB/TEB construction, `RTL_USER_PROCESS_PARAMETERS`, the
//!   environment block and `KUSER_SHARED_DATA`, as bytes ([`process`]);
//!   the runtime maps them.
//! - M3: the runtime loads ntdll and the exe's imports from
//!   `C:\Windows\System32` with this module table, and answers `LdrLoadDll`,
//!   `LdrGetDllHandle` and `LdrGetProcedureAddress` from it (D46).
//! - M4: DLL initialisation order ([`init_order`]), the three PEB LDR lists
//!   ([`ldr`]), fail-closed import thunks and synthesized modules for
//!   `docs/known-dlls.txt` ([`thunks`], [`bind_imports_with`]). The runtime
//!   maps the bytes and calls `DllMain` and the TLS callbacks.
//!
//! Image bytes always arrive through broker file requests; the loader never
//! opens host files (plan M5). The API set schema is compiled in
//! ([`apiset`]), so the loader reads no files at all.

use std::collections::BTreeMap;
use std::fmt;

use pe::{ExportTarget, Exports, Image, ImageBytes, Import, ImportDll, PeError, Symbol};

/// The API set schema, which `rtl` has for ntdll too (D1167).
pub use rtl::apiset;

pub mod ldr;
pub mod process;
pub mod thunks;

/// Bound on forwarder hops (`a.X -> b.Y -> ...`) before giving up, so a
/// forwarder cycle fails instead of looping.
pub const MAX_FORWARDER_DEPTH: u32 = 16;

/// Bound on the modules of a process (plan §8, invariant 5).
pub const MAX_MODULES: usize = 256;

/// Why a module could not be loaded or bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    Pe(PeError),
    /// No module of that name in the table (after API set mapping).
    DllNotFound(String),
    /// An API set the schema lists with no host.
    ApiSetNoHost(String),
    /// The module has no export of that name or ordinal. Static imports
    /// bind these to fail-closed thunks instead (M4).
    ExportNotFound {
        dll: String,
        symbol: Symbol,
    },
    /// A forwarder chain longer than [`MAX_FORWARDER_DEPTH`] (or a cycle).
    ForwarderTooDeep {
        dll: String,
        symbol: Symbol,
    },
    DuplicateModule(String),
    /// `minwine run` was given a DLL.
    NotAnExecutable,
    /// A managed (.NET) image (plan §1 non-goal).
    Managed,
    /// A DLL was expected (`LdrLoadDll`, an import) but the image is an
    /// executable.
    NotADll(String),
    /// More modules than [`MAX_MODULES`].
    TooManyModules,
    /// A file name that is not a valid Windows file name.
    BadFileName(String),
    /// The command line exceeds [`process::MAX_COMMAND_LINE`] characters.
    CommandLineTooLong,
    /// An environment variable with an empty name, or a name containing `=`
    /// or NUL, or a value containing NUL.
    BadEnvironment(String),
    /// The environment block exceeds [`process::MAX_ENVIRONMENT`] bytes.
    EnvironmentTooLarge,
    /// The runtime data exceeds [`process::MAX_RUNTIME_DATA`] bytes.
    RuntimeDataTooLarge,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Pe(e) => e.fmt(f),
            LoadError::DllNotFound(n) => write!(f, "{n} not found"),
            LoadError::ApiSetNoHost(n) => write!(f, "API set {n} has no host"),
            LoadError::ExportNotFound { dll, symbol } => write!(f, "{dll} does not export {symbol}"),
            LoadError::ForwarderTooDeep { dll, symbol } => {
                write!(f, "forwarder chain from {dll}!{symbol} is longer than {MAX_FORWARDER_DEPTH}")
            }
            LoadError::DuplicateModule(n) => write!(f, "{n} is already loaded"),
            LoadError::NotAnExecutable => f.write_str("the image is a DLL, not an executable"),
            LoadError::Managed => f.write_str("managed (.NET) executables are not supported"),
            LoadError::NotADll(n) => write!(f, "{n} is not a DLL"),
            LoadError::TooManyModules => write!(f, "more than {MAX_MODULES} modules"),
            LoadError::BadFileName(n) => write!(f, "{n:?} is not a valid Windows file name"),
            LoadError::CommandLineTooLong => {
                write!(f, "the command line is longer than {} characters", process::MAX_COMMAND_LINE)
            }
            LoadError::BadEnvironment(k) => write!(f, "invalid environment variable {k:?}"),
            LoadError::EnvironmentTooLarge => {
                write!(f, "the environment block is larger than {} bytes", process::MAX_ENVIRONMENT)
            }
            LoadError::RuntimeDataTooLarge => {
                write!(f, "the runtime data is larger than {} bytes", process::MAX_RUNTIME_DATA)
            }
        }
    }
}

impl std::error::Error for LoadError {}

impl From<PeError> for LoadError {
    fn from(e: PeError) -> Self {
        LoadError::Pe(e)
    }
}

/// The name a module is known by: lowercased, with `.dll` appended when it
/// has no extension (as `LoadLibrary` does).
pub fn module_key(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    if n.contains('.') { n } else { format!("{n}.dll") }
}

/// The module part of a forwarder (`kernelbase` in `kernelbase.Sleep`)
/// always names a DLL, even when it contains dots itself.
fn forwarder_module(dll: &str) -> String {
    let n = dll.to_ascii_lowercase();
    if n.ends_with(".dll") { n } else { format!("{n}.dll") }
}

/// A loaded (or mock) module: where it is and what it exports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    /// [`module_key`] of its file name.
    pub name: String,
    pub base: u64,
    pub exports: Exports,
}

impl Module {
    /// A module from a mapped, relocated image.
    pub fn from_image(
        name: &str,
        base: u64,
        mapped: &(impl ImageBytes + ?Sized),
        image: &Image,
    ) -> Result<Module, LoadError> {
        let exports = pe::exports(mapped, image)?.unwrap_or_default();
        Ok(Module { name: module_key(name), base, exports })
    }

    /// A module described only by its exports (tests, and M4's synthesized
    /// modules).
    pub fn mock(name: &str, base: u64, exports: Exports) -> Module {
        Module { name: module_key(name), base, exports }
    }
}

/// Where an import ended up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub slot_rva: u32,
    /// The DLL as the importing image names it.
    pub dll: String,
    pub symbol: Symbol,
    /// The module that finally provides the export, after API sets and
    /// forwarders.
    pub provider: String,
    pub address: u64,
}

/// The modules of a process, by [`module_key`].
#[derive(Clone, Debug, Default)]
pub struct ModuleTable {
    modules: BTreeMap<String, Module>,
}

impl ModuleTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, m: Module) -> Result<(), LoadError> {
        if self.modules.contains_key(&m.name) {
            return Err(LoadError::DuplicateModule(m.name));
        }
        self.modules.insert(m.name.clone(), m);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&Module> {
        self.modules.get(&module_key(name))
    }

    /// Remove a module (a load that failed half-way is rolled back).
    pub fn remove(&mut self, name: &str) -> Option<Module> {
        self.modules.remove(&module_key(name))
    }

    /// The module loaded at `base`.
    pub fn by_base(&self, base: u64) -> Option<&Module> {
        self.modules.values().find(|m| m.base == base)
    }

    pub fn len(&self) -> usize {
        self.modules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.modules.is_empty()
    }

    /// The module a DLL name refers to when `importer` asks for it. API set
    /// names go through the schema first, honouring importer exceptions;
    /// names the schema doesn't know are looked up as ordinary DLLs, as
    /// Windows does.
    pub fn find_dll(&self, importer: &str, dll: &str) -> Result<&Module, LoadError> {
        let name = match apiset::lookup(dll) {
            Some(set) => set.host_for(&module_key(importer)).ok_or_else(|| LoadError::ApiSetNoHost(dll.to_string()))?,
            None => dll,
        };
        self.get(name).ok_or_else(|| LoadError::DllNotFound(module_key(name)))
    }

    /// The address of `symbol` in `dll` as `importer` sees it, following
    /// forwarders. Returns the providing module's name and the address.
    pub fn resolve(&self, importer: &str, dll: &str, symbol: &Symbol) -> Result<(&str, u64), LoadError> {
        self.resolve_in(self.find_dll(importer, dll)?, dll, symbol, 0)
    }

    /// [`ModuleTable::resolve`] from the module `dll` leads to. `hint` is
    /// the import's ([`Import::hint`]).
    fn resolve_in<'a>(
        &'a self,
        mut module: &'a Module,
        dll: &str,
        symbol: &Symbol,
        hint: u16,
    ) -> Result<(&'a str, u64), LoadError> {
        let mut hint = Some(hint);
        let mut current = std::borrow::Cow::Borrowed(symbol);
        for _ in 0..=MAX_FORWARDER_DEPTH {
            // The hint is about the DLL the image names, not about one its
            // export leads to.
            let target = match (&*current, hint.take()) {
                (Symbol::Name(n), Some(hint)) => module.exports.by_hint(n, hint),
                (symbol, _) => module.exports.get(symbol),
            };
            let target = target
                .ok_or_else(|| LoadError::ExportNotFound { dll: module.name.clone(), symbol: (*current).clone() })?;
            match target {
                ExportTarget::Rva(rva) => return Ok((&module.name, module.base.wrapping_add(rva as u64))),
                // The forwarding module is the importer for API set
                // exceptions (kernel32 forwarding to an API set reaches
                // kernelbase, not itself).
                ExportTarget::Forward(f) => {
                    module = self.find_dll(&module.name, &forwarder_module(&f.dll))?;
                    current = std::borrow::Cow::Owned(f.symbol);
                }
            }
        }
        Err(LoadError::ForwarderTooDeep { dll: module_key(dll), symbol: symbol.clone() })
    }
}

/// The order to initialise newly loaded modules in: every module after the
/// modules it imports (a post-order walk from `root` over `deps`), skipping
/// those `done` says are initialised already. A cycle is broken where it is
/// first met, as Windows does. Modules `deps` does not list have no imports.
pub fn init_order(root: &str, deps: impl Fn(&str) -> Vec<String>, done: impl Fn(&str) -> bool) -> Vec<String> {
    let mut order = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    // An explicit stack instead of recursion: (module, next dependency).
    let mut stack: Vec<(String, Vec<String>, usize)> = Vec::new();
    if done(root) {
        return order;
    }
    seen.insert(root.to_string());
    stack.push((root.to_string(), deps(root), 0));
    while let Some((name, ds, i)) = stack.last_mut() {
        if let Some(d) = ds.get(*i).cloned() {
            *i += 1;
            if !done(&d) && seen.insert(d.clone()) {
                let next = deps(&d);
                stack.push((d, next, 0));
            }
        } else {
            order.push(std::mem::take(name));
            stack.pop();
        }
    }
    order
}

/// Parse, lay out and relocate an image for `base`.
pub fn map_at(bytes: &[u8], base: u64) -> Result<(Image, Vec<u8>), LoadError> {
    let image = pe::parse(bytes)?;
    let mut mapped = pe::map(bytes, &image);
    pe::relocate(&mut mapped, &image, base)?;
    Ok((image, mapped))
}

/// Bind every static import of a mapped image (named `importer`) against
/// `table`: each IAT slot receives the resolved address. Nothing is written
/// unless every import resolves. The delay-load IAT is not touched.
pub fn bind_imports(
    mapped: &mut [u8],
    image: &Image,
    importer: &str,
    table: &ModuleTable,
) -> Result<Vec<Binding>, LoadError> {
    bind_imports_with(mapped, image, importer, table, Err)
}

/// [`bind_imports`], with `missing` deciding what a missing export binds
/// to: it gets the [`LoadError::ExportNotFound`] and returns an address
/// (M4: a fail-closed thunk) or the error. Other errors fail the bind.
pub fn bind_imports_with(
    mapped: &mut [u8],
    image: &Image,
    importer: &str,
    table: &ModuleTable,
    mut missing: impl FnMut(LoadError) -> Result<u64, LoadError>,
) -> Result<Vec<Binding>, LoadError> {
    let mut bindings = Vec::new();
    let imports = pe::imports(mapped, image)?;
    each_import(&imports, importer, table, &mut missing, |imp, e, provider, address| {
        let (dll, symbol) = (imp.dll.clone(), e.symbol.clone());
        bindings.push(Binding { slot_rva: e.slot_rva, dll, symbol, provider: provider.to_string(), address });
    })?;
    for b in &bindings {
        // A PE32 image (WoW64, D1126) has 4-byte slots.
        if image.pe32plus {
            pe::write_iat_slot(mapped, b.slot_rva, b.address)?;
        } else {
            pe::write_iat_slot32(mapped, b.slot_rva, b.address)?;
        }
    }
    Ok(bindings)
}

/// The IAT slots of a module's static imports with the address each gets, in
/// the image's order, or the first error: [`bind_imports_with`] without the
/// writing, for imports parsed before (D1064).
pub fn resolve_imports(
    imports: &[ImportDll],
    importer: &str,
    table: &ModuleTable,
    mut missing: impl FnMut(LoadError) -> Result<u64, LoadError>,
) -> Result<Vec<(u32, u64)>, LoadError> {
    let mut slots = Vec::with_capacity(imports.iter().map(|i| i.entries.len()).sum());
    each_import(imports, importer, table, &mut missing, |_, e, _, address| slots.push((e.slot_rva, address)))?;
    Ok(slots)
}

/// Resolve every import in order and give it to `bound` with its provider
/// (empty when `missing` answered) and address.
fn each_import(
    imports: &[ImportDll],
    importer: &str,
    table: &ModuleTable,
    missing: &mut dyn FnMut(LoadError) -> Result<u64, LoadError>,
    mut bound: impl FnMut(&ImportDll, &Import, &str, u64),
) -> Result<(), LoadError> {
    for imp in imports {
        // The DLL's module once, not for each symbol. One that imports
        // nothing is not looked for.
        let mut module = None;
        for e in &imp.entries {
            let from = match module {
                Some(m) => m,
                None => *module.insert(table.find_dll(importer, &imp.dll)?),
            };
            match table.resolve_in(from, &imp.dll, &e.symbol, e.hint) {
                Ok((provider, address)) => bound(imp, e, provider, address),
                Err(err @ LoadError::ExportNotFound { .. }) => bound(imp, e, "", missing(err)?),
                Err(err) => return Err(err),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
