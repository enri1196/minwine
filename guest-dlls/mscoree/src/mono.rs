//! The functions of Mono's embedding API that mscoree.dll uses
//! (<https://www.mono-project.com/docs/advanced/embedding/>), called in the
//! `libmono-2.0` that the process loaded. They are `cdecl`, and their strings
//! are UTF-8.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::ptr::{FnPtr, GuestFn};
use nt_types::NtStatus;

use crate::imports as k;
use crate::text::{NoMemory, Wide};
use crate::{GuestPtr, HModule, Handle};

/// `MonoDomain`.
pub enum Domain {}
/// `MonoAssembly`.
pub enum Assembly {}
/// `MonoAssemblyName`.
pub enum AssemblyName {}
/// `MonoImage`.
pub enum Image {}
/// `MonoObject`.
pub enum Object {}

/// `MonoUnhandledExceptionFunc`.
pub type OnUnhandled = extern "C" fn(GuestPtr<Object>, GuestPtr<u8>);

/// `MonoAssemblyPreLoadFunc`.
pub type Preload = extern "C" fn(GuestPtr<AssemblyName>, GuestPtr<GuestPtr<u8>>, GuestPtr<u8>) -> GuestPtr<Assembly>;

/// The loaded `libmono-2.0`, 0 before [`load`].
static MODULE: AtomicU64 = AtomicU64::new(0);

/// The runtime's folder in `C:\Windows` (D1622).
const FOLDER: &str = r"\mono";
#[cfg(not(target_arch = "x86"))]
const LIBRARY: &str = r"\bin\libmono-2.0-x86_64.dll";
#[cfg(target_arch = "x86")]
const LIBRARY: &str = r"\bin\libmono-2.0-x86.dll";

/// The path `tail` in the runtime's folder.
pub fn path(tail: &str) -> Result<Wide, NoMemory> {
    let mut p = Wide::windows()?;
    p.push_str(FOLDER)?;
    p.push_str(tail)?;
    Ok(p)
}

/// Load Mono. `false` if minwine came without it.
pub fn load() -> Result<bool, NoMemory> {
    /// `LOAD_WITH_ALTERED_SEARCH_PATH`.
    const FROM_ITS_FOLDER: u32 = 0x8;
    let module = k::LoadLibraryExW(path(LIBRARY)?.at(), Handle::NULL, FROM_ITS_FOLDER);
    MODULE.store(module.wide(), Ordering::Release);
    Ok(!module.is_null())
}

/// The address of `name` (NUL-terminated), kept in `slot`. The library is the
/// one minwine ships, so a missing name is minwine's bug.
fn find(slot: &AtomicU64, name: &str) -> u64 {
    let known = slot.load(Ordering::Relaxed);
    if known != 0 {
        return known;
    }
    let module = HModule::from_wide(MODULE.load(Ordering::Acquire));
    let at = k::GetProcAddress(module, GuestPtr::new(name.as_ptr() as u64)).addr();
    if module.is_null() || at == 0 {
        guest_common::rt::fail_fast(NtStatus::ENTRYPOINT_NOT_FOUND);
    }
    slot.store(at, Ordering::Relaxed);
    at
}

macro_rules! mono {
    ($( fn $name:ident as $short:ident($($arg:ident: $ty:ty),* $(,)?) -> $ret:ty; )*) => { $(
        pub fn $short($($arg: $ty),*) -> $ret {
            static AT: AtomicU64 = AtomicU64::new(0);
            GuestFn::<extern "C" fn($($ty),*) -> $ret>::new(find(&AT, concat!(stringify!($name), "\0"))).call(($($arg,)*))
        }
    )* };
}

mono! {
    fn mono_assembly_load_from as assembly_of_image(
        image: GuestPtr<Image>, name: GuestPtr<u8>, status: GuestPtr<i32>,
    ) -> GuestPtr<Assembly>;
    fn mono_assembly_name_get_culture as culture(name: GuestPtr<AssemblyName>) -> GuestPtr<u8>;
    fn mono_assembly_name_get_name as simple_name(name: GuestPtr<AssemblyName>) -> GuestPtr<u8>;
    // In 16 hexadecimal digits and a NUL; NULL for a name without one.
    fn mono_assembly_name_get_pubkeytoken as key_token(name: GuestPtr<AssemblyName>) -> GuestPtr<u8>;
    fn mono_assembly_name_get_version as version(
        name: GuestPtr<AssemblyName>, minor: GuestPtr<u16>, build: GuestPtr<u16>, revision: GuestPtr<u16>,
    ) -> u16;
    fn mono_config_parse as config_parse(file: GuestPtr<u8>) -> ();
    fn mono_domain_assembly_open as assembly_open(domain: GuestPtr<Domain>, path: GuestPtr<u8>) -> GuestPtr<Assembly>;
    fn mono_domain_get as domain() -> GuestPtr<Domain>;
    fn mono_domain_set_config as set_config(
        domain: GuestPtr<Domain>, folder: GuestPtr<u8>, file: GuestPtr<u8>,
    ) -> ();
    fn mono_environment_exitcode_get as exit_code() -> u32;
    fn mono_get_root_domain as root_domain() -> GuestPtr<Domain>;
    fn mono_image_open_from_module_handle as image_of_module(
        module: HModule, name: GuestPtr<u8>, has_entry_point: i32, status: GuestPtr<i32>,
    ) -> GuestPtr<Image>;
    fn mono_install_assembly_preload_hook as on_preload(hook: FnPtr<Preload>, data: GuestPtr<u8>) -> ();
    fn mono_install_unhandled_exception_hook as on_unhandled(hook: FnPtr<OnUnhandled>, data: GuestPtr<u8>) -> ();
    fn mono_jit_exec as exec(
        domain: GuestPtr<Domain>, program: GuestPtr<Assembly>, argc: i32, argv: GuestPtr<GuestPtr<u8>>,
    ) -> u32;
    fn mono_jit_init_version as init(name: GuestPtr<u8>, version: GuestPtr<u8>) -> GuestPtr<Domain>;
    fn mono_marshal_get_vtfixup_ftnptr as slot_method(image: GuestPtr<Image>, token: u32, kind: u16) -> GuestPtr<u8>;
    fn mono_runtime_quit as quit() -> ();
    fn mono_set_dirs as set_dirs(lib: GuestPtr<u8>, etc: GuestPtr<u8>) -> ();
    fn mono_thread_attach as attach_thread(domain: GuestPtr<Domain>) -> GuestPtr<Object>;
    fn mono_thread_manage as wait_for_threads() -> ();
}
