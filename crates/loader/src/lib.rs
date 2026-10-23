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
//! - M4: DLL initialisation order, `DllMain`, static TLS, the three PEB LDR
//!   lists, `LoadLibrary`/`GetProcAddress`, fail-closed import thunks and
//!   synthesized modules for `docs/known-dlls.txt`.
//!
//! Image bytes always arrive through broker file requests; the loader never
//! opens host files (plan M5). The API set schema is compiled in
//! ([`apiset`]), so the loader reads no files at all.

use std::collections::BTreeMap;
use std::fmt;

use pe::{ExportTarget, Exports, Image, PeError, Symbol};

pub mod apiset;
mod apiset_table;
pub mod process;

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
    /// The module has no export of that name or ordinal. M4 binds these to
    /// fail-closed thunks instead.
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
    /// The image has a TLS directory; static TLS arrives in M4 (D29).
    StaticTlsUnsupported,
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
            LoadError::StaticTlsUnsupported => f.write_str("the image has a TLS directory: static TLS arrives in M4"),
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
    pub fn from_image(name: &str, base: u64, mapped: &[u8], image: &Image) -> Result<Module, LoadError> {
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
        let mut module = self.find_dll(importer, dll)?;
        let mut current = symbol;
        for _ in 0..=MAX_FORWARDER_DEPTH {
            let target = module
                .exports
                .get(current)
                .ok_or_else(|| LoadError::ExportNotFound { dll: module.name.clone(), symbol: current.clone() })?;
            match target {
                ExportTarget::Rva(rva) => return Ok((&module.name, module.base.wrapping_add(*rva as u64))),
                // The forwarding module is the importer for API set
                // exceptions (kernel32 forwarding to an API set reaches
                // kernelbase, not itself).
                ExportTarget::Forward(f) => {
                    module = self.find_dll(&module.name, &forwarder_module(&f.dll))?;
                    current = &f.symbol;
                }
            }
        }
        Err(LoadError::ForwarderTooDeep { dll: module_key(dll), symbol: symbol.clone() })
    }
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
    let mut bindings = Vec::new();
    for imp in pe::imports(mapped, image)? {
        for e in imp.entries {
            let (provider, address) = table.resolve(importer, &imp.dll, &e.symbol)?;
            bindings.push(Binding {
                slot_rva: e.slot_rva,
                dll: imp.dll.clone(),
                symbol: e.symbol,
                provider: provider.to_string(),
                address,
            });
        }
    }
    for b in &bindings {
        pe::write_iat_slot(mapped, b.slot_rva, b.address)?;
    }
    Ok(bindings)
}

#[cfg(test)]
mod tests;
