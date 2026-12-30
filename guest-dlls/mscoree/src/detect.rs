//! The flat functions setup programs ask for the .NET runtimes with (D1626):
//! which version runs here or is installed, where it is, and which one a file
//! was made for. .NET Framework 4 deprecates them, and Learn has them answer
//! for an earlier runtime where one is installed ("GetCORSystemDirectory
//! Function"); minwine says that 2.0 is.

use guest_common::ptr::{GuestSlice, last_error};

use crate::imports as k;
use crate::program;
use crate::text::{NoMemory, Wide};
use crate::{GuestPtr, HModule, Handle};

/// The runtimes the registry names (`registry::seed::dotnet_entries`).
const V2: &str = "v2.0.50727";
const V4: &str = "v4.0.30319";

/// A failure's HRESULT.
struct Failed(u32);

const E_POINTER: Failed = Failed(0x8000_4003);
const E_INVALIDARG: Failed = Failed(0x8007_0057);
const E_NOTIMPL: Failed = Failed(0x8000_4001);
const OUT_OF_MEMORY: Failed = Failed(0x8007_000E);
/// `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)`.
const INSUFFICIENT_BUFFER: Failed = Failed(0x8007_007A);
/// `HRESULT_FROM_WIN32(ERROR_BAD_FORMAT)`: no managed image.
const BAD_FORMAT: Failed = Failed(0x8007_000B);
/// `CLR_E_SHIM_RUNTIMELOAD`: no such runtime.
const RUNTIME_LOAD: Failed = Failed(0x8013_1700);

impl From<NoMemory> for Failed {
    fn from(_: NoMemory) -> Failed {
        OUT_OF_MEMORY
    }
}

type R<T> = Result<T, Failed>;

fn hresult(r: R<()>) -> u32 {
    r.map_or_else(|Failed(code)| code, |()| 0)
}

/// A caller's buffer of `room` units and where it wants the length, which
/// counts the NUL.
struct Out {
    buffer: GuestPtr<u16>,
    room: u32,
    length: GuestPtr<u32>,
}

impl Out {
    fn put(&self, text: &Wide) -> R<()> {
        let units = text.get().len() + 1;
        if !self.length.is_null() {
            self.length.write(units as u32);
        }
        if self.buffer.is_null() {
            return Err(E_POINTER);
        }
        if (self.room as usize) < units {
            return Err(INSUFFICIENT_BUFFER);
        }
        GuestSlice::new(self.buffer, units - 1).copy_from(text.get());
        self.buffer.add(units - 1).write(0);
        Ok(())
    }
}

fn wide(text: &str) -> R<Wide> {
    Ok(Wide::of(text.as_bytes())?)
}

/// The caller's string.
fn given(text: GuestPtr<u16>) -> R<Wide> {
    let mut out = Wide::new()?;
    guest_common::ptr::wide_str(text).iter().try_for_each(|c| out.push(&[c]))?;
    Ok(out)
}

/// `InstallRoot` for programs of a width.
fn root(of_64: bool) -> R<Wide> {
    let mut path = Wide::windows()?;
    path.push_str(if of_64 { r"\Microsoft.NET\Framework64\" } else { r"\Microsoft.NET\Framework\" })?;
    Ok(path)
}

const PROCESS_IS_64: bool = cfg!(target_pointer_width = "64");

/// The metadata's version of a managed file (ECMA-335 II.24.2.1), which is the
/// runtime it was made for.
fn made_for(path: GuestPtr<u16>) -> R<Wide> {
    const AS_DATAFILE: u32 = 0x2;
    let file = k::LoadLibraryExW(path, Handle::NULL, AS_DATAFILE);
    if file.is_null() {
        return Err(Failed(0x8007_0000 | last_error() & 0xFFFF));
    }
    let version = metadata_version(file);
    k::FreeLibrary(file);
    version
}

fn metadata_version(file: HModule) -> R<Wide> {
    /// "BSJB", and the longest version ECMA-335 lets a file have.
    const SIGNATURE: u32 = 0x424A_5342;
    const LONGEST: u32 = 255;
    let Some(header) = crate::mixed::header(file) else { return Err(BAD_FORMAT) };
    let base = HModule::from_wide(file.wide() & !3);
    let at = k::RtlImageRvaToVa(k::RtlImageNtHeader(base), base, header.meta_data.virtual_address, GuestPtr::null());
    let words = at.cast::<u32>();
    if at.is_null() || header.meta_data.size < 16 || words.read() != SIGNATURE {
        return Err(BAD_FORMAT);
    }
    let length = words.add(3).read();
    if length > LONGEST || length > header.meta_data.size - 16 {
        return Err(BAD_FORMAT);
    }
    let mut version = Wide::new()?;
    for c in GuestSlice::new(at.add(16), length as usize).iter().take_while(|&c| c != 0) {
        version.push(&[u16::from(c)])?;
    }
    Ok(version)
}

/// `HRESULT GetCORVersion(LPWSTR pbuffer, DWORD cchBuffer, DWORD *dwlength)`:
/// the runtime in the process, or the one these functions answer for.
#[unsafe(no_mangle)]
pub extern "system" fn GetCORVersion(buffer: GuestPtr<u16>, room: u32, length: GuestPtr<u32>) -> u32 {
    let text = wide(if program::running() { V4 } else { V2 });
    hresult(text.and_then(|t| Out { buffer, room, length }.put(&t)))
}

/// `HRESULT GetCORSystemDirectory(LPWSTR pbuffer, DWORD cchBuffer, DWORD
/// *dwlength)`: the folder of 2.0, in a process that runs 4 too (Learn), with
/// a backslash at its end.
#[unsafe(no_mangle)]
pub extern "system" fn GetCORSystemDirectory(buffer: GuestPtr<u16>, room: u32, length: GuestPtr<u32>) -> u32 {
    let path = root(PROCESS_IS_64).and_then(|mut path| {
        path.push_str(V2)?;
        path.push_str("\\")?;
        Ok(path)
    });
    hresult(path.and_then(|t| Out { buffer, room, length }.put(&t)))
}

/// `HRESULT GetFileVersion(LPCWSTR szFilename, LPWSTR szBuffer, DWORD
/// cchBuffer, DWORD *dwLength)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersion(
    file: GuestPtr<u16>,
    buffer: GuestPtr<u16>,
    room: u32,
    length: GuestPtr<u32>,
) -> u32 {
    if file.is_null() || length.is_null() {
        return E_POINTER.0;
    }
    hresult(made_for(file).and_then(|t| Out { buffer, room, length }.put(&t)))
}

/// `HRESULT LoadLibraryShim(LPCWSTR szDllName, LPCWSTR szVersion, LPVOID
/// pvReserved, HMODULE *phModDll)`: a DLL of a runtime's folder, or minwine's
/// own of that name: Windows' fusion.dll is in that folder, minwine's in
/// System32. No version asks for the latest before 4 (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LoadLibraryShim(
    name: GuestPtr<u16>,
    version: GuestPtr<u16>,
    _reserved: GuestPtr<u8>,
    out: GuestPtr<HModule>,
) -> u32 {
    /// `LOAD_WITH_ALTERED_SEARCH_PATH`.
    const FROM_ITS_FOLDER: u32 = 0x8;
    if name.is_null() || out.is_null() {
        return E_POINTER.0;
    }
    let load = || {
        let version = if version.is_null() { V2 } else { runtime(&given(version)?, false)? };
        let mut path = root(PROCESS_IS_64)?;
        path.push_str(version)?;
        path.push_str("\\")?;
        path.push(given(name)?.get())?;
        let mut module = k::LoadLibraryExW(path.at(), Handle::NULL, FROM_ITS_FOLDER);
        if module.is_null() {
            module = k::LoadLibraryExW(name, Handle::NULL, 0);
        }
        if module.is_null() {
            return Err(Failed(0x8007_0000 | last_error() & 0xFFFF));
        }
        out.write(module);
        Ok(())
    };
    hresult(load())
}

/// `RUNTIME_INFO_FLAGS`.
mod info {
    pub const UPGRADE_VERSION: u32 = 0x1;
    pub const REQUEST_IA64: u32 = 0x2;
    pub const REQUEST_AMD64: u32 = 0x4;
    pub const REQUEST_X86: u32 = 0x8;
    pub const DONT_RETURN_DIRECTORY: u32 = 0x10;
    pub const DONT_RETURN_VERSION: u32 = 0x20;
}

/// The installed runtime for a version somebody asks for.
fn runtime(asked: &Wide, upgrade: bool) -> R<&'static str> {
    let is = |v: &str| asked.get().iter().copied().eq(v.encode_utf16());
    match () {
        () if is(V4) => Ok(V4),
        () if is(V2) || upgrade => Ok(V2),
        () => Err(RUNTIME_LOAD),
    }
}

fn requested(exe: GuestPtr<u16>, version: GuestPtr<u16>, flags: u32, directory: &Out, name: &Out) -> R<()> {
    let of_64 = match flags & (info::REQUEST_IA64 | info::REQUEST_AMD64 | info::REQUEST_X86) {
        0 => PROCESS_IS_64,
        info::REQUEST_AMD64 => true,
        info::REQUEST_X86 => false,
        info::REQUEST_IA64 => return Err(RUNTIME_LOAD),
        _ => return Err(E_INVALIDARG),
    };
    let upgrade = flags & info::UPGRADE_VERSION != 0;
    let found = if !version.is_null() {
        runtime(&given(version)?, upgrade)?
    } else if !exe.is_null() {
        runtime(&made_for(exe)?, upgrade)?
    } else {
        V2
    };
    if flags & info::DONT_RETURN_DIRECTORY == 0 {
        directory.put(&root(of_64)?)?;
    }
    if flags & info::DONT_RETURN_VERSION == 0 {
        name.put(&wide(found)?)?;
    }
    Ok(())
}

/// `HRESULT GetRequestedRuntimeInfo(LPCWSTR pExe, LPCWSTR pwszVersion, LPCWSTR
/// pConfigurationFile, DWORD startupFlags, DWORD runtimeInfoFlags, LPWSTR
/// pDirectory, DWORD dwDirectory, DWORD *dwDirectoryLength, LPWSTR pVersion,
/// DWORD cchBuffer, DWORD *dwlength)`: the directory is the one above the
/// version's, so a caller puts the version behind it. A configuration file is
/// not read (`E_NOTIMPL`).
#[unsafe(no_mangle)]
pub extern "system" fn GetRequestedRuntimeInfo(
    exe: GuestPtr<u16>,
    version: GuestPtr<u16>,
    configuration: GuestPtr<u16>,
    _startup: u32,
    flags: u32,
    directory: GuestPtr<u16>,
    directory_room: u32,
    directory_length: GuestPtr<u32>,
    name: GuestPtr<u16>,
    name_room: u32,
    name_length: GuestPtr<u32>,
) -> u32 {
    if !configuration.is_null() {
        guest_common::log::log(&[b"mscoree.dll: limit mscoree-requested-config: a configuration file is not read"]);
        return E_NOTIMPL.0;
    }
    let directory = Out { buffer: directory, room: directory_room, length: directory_length };
    let name = Out { buffer: name, room: name_room, length: name_length };
    hresult(requested(exe, version, flags, &directory, &name))
}
