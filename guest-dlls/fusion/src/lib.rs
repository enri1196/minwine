//! Our fusion.dll (M11, D1634): the global assembly cache of .NET Framework
//! 1.0 to 3.5 (Learn, "Fusion (Unmanaged API Reference)"), which programs load
//! with mscoree.dll's `LoadLibraryShim`. An assembly is installed as Windows
//! has it, at `C:\Windows\assembly\<GAC folder>\<name>\<version>_<culture>_
//! <key token>\`; mscoree.dll has Wine Mono look there.
//!
//! - [`cache`]: the cache, its enumerator, installing and uninstalling;
//! - [`name`]: names; [`files`]: paths and files.
//!
//! Not here (`docs/status.md`): the check of a strong name's signature, who
//! installed an assembly, assemblies of more than one file, and the cache of
//! .NET Framework 4.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod cache;
mod error;
mod files;
mod imports;
mod name;

use guest_common::com::{IAssemblyCache, IAssemblyEnum, IAssemblyName, IUnknown};
use guest_common::handle::{FileHandle, Handle};
use guest_common::object::{Answer, OK, code};
use guest_common::ptr::GuestPtr;

use error::E_INVALIDARG;

guest_common::explicit_allocators_only!();
guest_common::dll_entry!();

/// Say what a program asked for that is not here.
fn limit(what: &[u8]) {
    guest_common::log::log(&[b"fusion.dll: limit ", what]);
}

/// `ASM_CACHE_FLAGS`.
mod part {
    pub const ZAP: u32 = 0x1;
    pub const GAC: u32 = 0x2;
    pub const DOWNLOAD: u32 = 0x4;
    pub const ROOT: u32 = 0x8;
}

/// `HRESULT CreateAssemblyCache(IAssemblyCache **ppAsmCache, DWORD
/// dwReserved)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateAssemblyCache(out: GuestPtr<GuestPtr<IAssemblyCache>>, _reserved: u32) -> u32 {
    if out.is_null() {
        return E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    code(cache::cache(out))
}

/// `HRESULT CreateAssemblyNameObject(LPASSEMBLYNAME *ppAssemblyNameObj,
/// LPCWSTR szAssemblyName, DWORD dwFlags, LPVOID pvReserved)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateAssemblyNameObject(
    out: GuestPtr<GuestPtr<IAssemblyName>>,
    text: GuestPtr<u16>,
    flags: u32,
    _reserved: GuestPtr<u8>,
) -> u32 {
    const PARSE_DISPLAY_NAME: u32 = 1;
    if out.is_null() {
        return E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    let make = || -> Answer {
        let name = if flags & PARSE_DISPLAY_NAME != 0 { name::parse(text)? } else { name::simple(text)? };
        name::NameObject::new(name)?.into_com().give(out);
        OK
    };
    code(make())
}

/// `HRESULT CreateAssemblyEnum(IAssemblyEnum **pEnum, IUnknown *pUnkReserved,
/// IAssemblyName *pName, DWORD dwFlags, LPVOID pvReserved)`: of the assemblies
/// in the GAC; the caches of native images and of downloads are empty.
#[unsafe(no_mangle)]
pub extern "system" fn CreateAssemblyEnum(
    out: GuestPtr<GuestPtr<IAssemblyEnum>>,
    _unknown: GuestPtr<IUnknown>,
    name: GuestPtr<IAssemblyName>,
    flags: u32,
    _reserved: GuestPtr<u8>,
) -> u32 {
    if out.is_null() {
        return E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    let make = || match flags {
        part::GAC if name.is_null() => cache::assemblies(None, out),
        part::GAC => cache::assemblies(Some(&name::of(name)?.name()), out),
        part::ZAP | part::DOWNLOAD => cache::none(out),
        _ => Err(E_INVALIDARG),
    };
    code(make())
}

/// `HRESULT GetCachePath(ASM_CACHE_FLAGS dwCacheFlags, LPWSTR pwzCachePath,
/// PDWORD pcchPath)`: the length counts the NUL. The user's cache of downloads
/// has no folder here.
#[unsafe(no_mangle)]
pub extern "system" fn GetCachePath(flags: u32, to: GuestPtr<u16>, units: GuestPtr<u32>) -> u32 {
    if units.is_null() {
        return E_INVALIDARG;
    }
    let path = || -> Answer {
        let root = cache::root()?;
        let path = match flags {
            part::ZAP => root.with(cache::NATIVE_IMAGES)?,
            part::GAC => root.with(r"\GAC")?,
            part::ROOT => root,
            _ => return Err(E_INVALIDARG),
        };
        files::give(path.get(), to, units)?;
        OK
    };
    code(path())
}
