//! The module loader of the guest process (plan M3, D46).
//!
//! - ntdll is always loaded, then the exe, whose static imports are bound
//!   against DLLs loaded from `C:\Windows\System32` (our guest DLLs). DLLs
//!   next to the exe, `DllMain` and static TLS arrive in M4.
//! - `LdrLoadDll`, `LdrGetDllHandle` and `LdrGetProcedureAddress` are
//!   answered from the same module table. Forwarders to a DLL that is not
//!   loaded load it, as on Windows.
//!
//! Image bytes come from the broker ([`ModuleEnv::read_system32`]), never
//! from host files. A load either completes, with every import bound, or
//! leaves nothing behind.

use loader::{LoadError, MAX_FORWARDER_DEPTH, MAX_MODULES, Module, ModuleTable, apiset, module_key};
use nt_types::NtStatus;
use pe::{Image, Symbol};

use crate::RunError;
use crate::process::{reserve_image, write_image};
use crate::vm::{Host, Vm};

/// The NT path of the system directory.
pub const SYSTEM32: &str = r"\??\C:\Windows\System32\";

/// `STATUS_ENTRYPOINT_NOT_FOUND`.
const ENTRYPOINT_NOT_FOUND: NtStatus = NtStatus(0xC000_0139);

/// What the loader needs from the process.
pub trait ModuleEnv {
    type H: Host;
    /// The bytes of `C:\Windows\System32\<name>`, through the broker.
    fn read_system32(&mut self, name: &str) -> Result<Vec<u8>, NtStatus>;
    /// Run `f` on the VA manager. Not called while a broker call is in
    /// progress, so implementations may lock.
    fn vm<R>(&mut self, f: impl FnOnce(&mut Vm<Self::H>) -> R) -> R;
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
}

/// The modules of the process.
#[derive(Debug, Default)]
pub struct Modules {
    table: ModuleTable,
    loaded: Vec<LoadedModule>,
}

/// The guest-visible status for a failed load.
pub fn status_of(e: &RunError) -> NtStatus {
    match e {
        RunError::Load(l) => match l {
            LoadError::DllNotFound(_) | LoadError::ApiSetNoHost(_) => NtStatus::DLL_NOT_FOUND,
            LoadError::ExportNotFound { symbol: Symbol::Ordinal(_), .. } => NtStatus::ORDINAL_NOT_FOUND,
            LoadError::ExportNotFound { .. } | LoadError::ForwarderTooDeep { .. } => ENTRYPOINT_NOT_FOUND,
            LoadError::StaticTlsUnsupported => NtStatus::NOT_SUPPORTED,
            LoadError::TooManyModules => NtStatus::INSUFFICIENT_RESOURCES,
            _ => NtStatus::INVALID_IMAGE_FORMAT,
        },
        RunError::Vm { .. } => NtStatus::NO_MEMORY,
        RunError::Status { status, .. } => *status,
        _ => NtStatus::UNSUCCESSFUL,
    }
}

/// The file name `LdrLoadDll` should look for: a bare name, or a path
/// inside `C:\Windows\System32`. Anything else is not found (DLLs next to
/// the exe load from M4).
pub fn system32_name(requested: &str) -> Result<String, LoadError> {
    let not_found = || LoadError::DllNotFound(requested.to_string());
    let (dir, file) = match requested.rfind(['\\', '/']) {
        Some(i) => (Some(&requested[..i]), &requested[i + 1..]),
        None => (None, requested),
    };
    if let Some(d) = dir {
        let d = d.strip_prefix(r"\??\").unwrap_or(d).replace('/', "\\");
        if !d.eq_ignore_ascii_case(r"C:\Windows\System32") {
            return Err(not_found());
        }
    }
    loader::process::image_path(file).map_err(|_| not_found())?;
    Ok(file.to_string())
}

impl Modules {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn loaded(&self) -> &[LoadedModule] {
        &self.loaded
    }

    pub fn get(&self, name: &str) -> Option<&LoadedModule> {
        let key = module_key(name);
        self.loaded.iter().find(|m| m.name == key)
    }

    /// The DLL name `importer` gets for `dll`, after API set mapping.
    fn host_name(dll: &str, importer: &str) -> Result<String, LoadError> {
        Ok(match apiset::lookup(dll) {
            Some(set) => {
                module_key(set.host_for(&module_key(importer)).ok_or_else(|| LoadError::ApiSetNoHost(dll.to_string()))?)
            }
            None => module_key(dll),
        })
    }

    /// Load the exe from its bytes, with its imports. Returns its image and
    /// base.
    pub fn load_exe<E: ModuleEnv>(
        &mut self,
        env: &mut E,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<(Image, u64), RunError> {
        let image = pe::parse(bytes).map_err(LoadError::Pe)?;
        loader::process::check_image(&image, file_name, false)?;
        let mut added = Vec::new();
        let r = self.map_and_bind(env, &module_key(file_name), &image, pe::map(bytes, &image), 0, &mut added);
        match r {
            Ok(base) => Ok((image, base)),
            Err(e) => {
                self.roll_back(env, &added);
                Err(e)
            }
        }
    }

    /// Load `dll` (as `importer` names it) and its imports, unless it is
    /// loaded already. Returns its base.
    pub fn load_dll<E: ModuleEnv>(&mut self, env: &mut E, dll: &str, importer: &str) -> Result<u64, RunError> {
        let mut added = Vec::new();
        let r = self.load_dll_inner(env, dll, importer, 0, &mut added);
        if r.is_err() {
            self.roll_back(env, &added);
        }
        r
    }

    fn load_dll_inner<E: ModuleEnv>(
        &mut self,
        env: &mut E,
        dll: &str,
        importer: &str,
        depth: u32,
        added: &mut Vec<String>,
    ) -> Result<u64, RunError> {
        let key = Self::host_name(dll, importer)?;
        if let Some(m) = self.get(&key) {
            return Ok(m.base);
        }
        if depth > MAX_FORWARDER_DEPTH {
            return Err(LoadError::TooManyModules.into());
        }
        let bytes = env.read_system32(&key).map_err(|s| match s {
            NtStatus::OBJECT_NAME_NOT_FOUND | NtStatus::OBJECT_PATH_NOT_FOUND | NtStatus::OBJECT_NAME_INVALID => {
                RunError::Load(LoadError::DllNotFound(key.clone()))
            }
            status => RunError::Status { what: format!("reading {key}"), status },
        })?;
        let image = pe::parse(&bytes).map_err(LoadError::Pe)?;
        loader::process::check_image(&image, &key, true)?;
        self.map_and_bind(env, &key, &image, pe::map(&bytes, &image), depth, added)
    }

    /// Reserve, relocate, register, load the imports, bind, write.
    fn map_and_bind<E: ModuleEnv>(
        &mut self,
        env: &mut E,
        key: &str,
        image: &Image,
        mut mapped: Vec<u8>,
        depth: u32,
        added: &mut Vec<String>,
    ) -> Result<u64, RunError> {
        if self.loaded.len() >= MAX_MODULES {
            return Err(LoadError::TooManyModules.into());
        }
        if self.get(key).is_some() {
            return Err(LoadError::DuplicateModule(key.to_string()).into());
        }
        let base = env.vm(|vm| reserve_image(vm, image, &mut mapped))?;
        // Registered before its imports load, so import cycles resolve.
        let entry = (image.entry_rva != 0).then(|| base + image.entry_rva as u64);
        self.loaded.push(LoadedModule { name: key.to_string(), base, size: image.size_of_image as u64, entry });
        added.push(key.to_string());
        self.table.insert(Module::from_image(key, base, &mapped, image)?)?;
        for imp in pe::imports(&mapped, image).map_err(LoadError::Pe)? {
            self.load_dll_inner(env, &imp.dll, key, depth + 1, added)?;
        }
        loader::bind_imports(&mut mapped, image, key, &self.table)?;
        env.vm(|vm| write_image(vm, image, base, &mapped))?;
        Ok(base)
    }

    fn roll_back<E: ModuleEnv>(&mut self, env: &mut E, added: &[String]) {
        for name in added.iter().rev() {
            self.table.remove(name);
            if let Some(i) = self.loaded.iter().position(|m| &m.name == name) {
                let m = self.loaded.remove(i);
                let _ = env.vm(|vm| vm.release(m.base));
            }
        }
    }

    /// `LdrGetDllHandle`: the base of a loaded module, API set names
    /// included.
    pub fn dll_handle(&self, name: &str) -> Result<u64, NtStatus> {
        let key = Self::host_name(name, "").map_err(|_| NtStatus::DLL_NOT_FOUND)?;
        self.get(&key).map(|m| m.base).ok_or(NtStatus::DLL_NOT_FOUND)
    }

    /// `LdrGetProcedureAddress`: the address of `symbol` in the module at
    /// `base`, following forwarders and loading their DLLs.
    pub fn procedure<E: ModuleEnv>(&mut self, env: &mut E, base: u64, symbol: &Symbol) -> Result<u64, NtStatus> {
        let name = self.table.by_base(base).ok_or(NtStatus::DLL_NOT_FOUND)?.name.clone();
        for _ in 0..=MAX_FORWARDER_DEPTH {
            match self.table.resolve(&name, &name, symbol) {
                Ok((_, addr)) => return Ok(addr),
                Err(LoadError::DllNotFound(dll)) => {
                    self.load_dll(env, &dll, &name).map_err(|e| status_of(&e))?;
                }
                Err(LoadError::ExportNotFound { symbol: Symbol::Ordinal(_), .. }) => {
                    return Err(NtStatus::ORDINAL_NOT_FOUND);
                }
                Err(LoadError::ExportNotFound { .. }) | Err(LoadError::ForwarderTooDeep { .. }) => {
                    return Err(NtStatus::PROCEDURE_NOT_FOUND);
                }
                Err(e) => return Err(status_of(&RunError::Load(e))),
            }
        }
        Err(NtStatus::PROCEDURE_NOT_FOUND)
    }
}

#[cfg(test)]
mod tests;
