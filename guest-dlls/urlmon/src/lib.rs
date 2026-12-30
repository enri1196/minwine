//! Our urlmon.dll (M11, D1628): `URLDownloadToFileA` and `URLDownloadToFileW`
//! over our wininet.dll. Every other function of Windows' is absent: monikers,
//! security zones, MIME sniffing and `IUri`.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod imports;

use alloc::vec::Vec;

use guest_common::handle::{FileHandle, Handle};
use guest_common::log::log;
use guest_common::ptr::{FnPtr, GuestPtr, start_of, start_of_mut, wide_str};
use nt_types::abi::UrlComponents;

use imports::{self as k, ProcessHeap};

guest_common::dll_entry!();
guest_common::explicit_allocators_only!();

guest_common::handle_types! {
    /// An `HINTERNET` of our wininet.dll.
    HInternet;
}

type Units = Vec<u16, ProcessHeap>;

/// `E_INVALIDARG`, `E_OUTOFMEMORY` and `E_ABORT`.
const INVALID_ARGUMENT: u32 = 0x8007_0057;
const OUT_OF_MEMORY: u32 = 0x8007_000E;
const ABORT: u32 = 0x8000_4004;
/// `INET_E_INVALID_URL`, `INET_E_DOWNLOAD_FAILURE` and
/// `INET_E_UNKNOWN_PROTOCOL` (`urlmon.h`).
const INVALID_URL: u32 = 0x800C_0002;
const DOWNLOAD_FAILURE: u32 = 0x800C_0008;
const UNKNOWN_PROTOCOL: u32 = 0x800C_000D;

/// `IBindStatusCallback::OnProgress`: this, how much of how much, a
/// `BINDSTATUS_*` and its text.
type OnProgress = extern "system" fn(GuestPtr<u8>, u32, u32, u32, GuestPtr<u16>) -> u32;
/// An `IBindStatusCallback`: its vtable.
type Callback = GuestPtr<FnPtr<OnProgress>>;
/// `OnProgress`' place in the vtable.
const ON_PROGRESS: usize = 6;

/// `BINDSTATUS_*`.
const BEGIN_DOWNLOAD: u32 = 4;
const DOWNLOADING: u32 = 5;
const END_DOWNLOAD: u32 = 6;

/// A wininet handle, closed at its end.
struct Open(HInternet);

impl Open {
    fn new(h: HInternet) -> Result<Open, u32> {
        if h.is_null() { Err(DOWNLOAD_FAILURE) } else { Ok(Open(h)) }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        k::InternetCloseHandle(self.0);
    }
}

/// The file being written, which goes again unless the download ends well.
struct Target {
    file: FileHandle,
    name: GuestPtr<u16>,
    whole: bool,
}

impl Target {
    fn new(name: GuestPtr<u16>) -> Result<Target, u32> {
        const GENERIC_WRITE: u32 = 0x4000_0000;
        const CREATE_ALWAYS: u32 = 2;
        const NORMAL: u32 = 0x80;
        let file = k::CreateFileW(name, GENERIC_WRITE, 0, GuestPtr::null(), CREATE_ALWAYS, NORMAL, Handle::NULL);
        if file == FileHandle::INVALID { Err(DOWNLOAD_FAILURE) } else { Ok(Target { file, name, whole: false }) }
    }

    fn write(&self, bytes: &[u8]) -> Result<(), u32> {
        let mut n = 0u32;
        let ok = k::WriteFile(self.file, start_of(bytes), bytes.len() as u32, GuestPtr::of(&mut n), GuestPtr::null());
        if ok != 0 && n as usize == bytes.len() { Ok(()) } else { Err(DOWNLOAD_FAILURE) }
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        k::CloseHandle(self.file.into());
        if !self.whole {
            k::DeleteFileW(self.name);
        }
    }
}

/// `len` units at `at` with a NUL behind them.
fn copy(at: GuestPtr<u16>, len: usize) -> Result<Units, u32> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(len + 1).map_err(|_| OUT_OF_MEMORY)?;
    v.extend((0..len).map(|i| at.add(i).read()));
    v.push(0);
    Ok(v)
}

/// The number a response's header has, by `HTTP_QUERY_*`.
fn number(request: &Open, what: u32) -> Option<u32> {
    const AS_NUMBER: u32 = 0x2000_0000;
    let (mut value, mut len) = (0u32, 4u32);
    let ok = k::HttpQueryInfoW(
        request.0,
        what | AS_NUMBER,
        GuestPtr::of(&mut value),
        GuestPtr::of(&mut len),
        GuestPtr::null(),
    );
    (ok != 0).then_some(value)
}

/// Tell the caller's object how far it is; it may end the download.
fn progress(callback: GuestPtr<Callback>, done: u32, all: u32, status: u32, url: &Units) -> Result<(), u32> {
    if callback.is_null() {
        return Ok(());
    }
    let Some(f) = callback.read().add(ON_PROGRESS).read().get() else { return Ok(()) };
    match f.call((callback.cast(), done, all, status, start_of(url))) {
        ABORT => Err(ABORT),
        _ => Ok(()),
    }
}

fn download(url: GuestPtr<u16>, file: GuestPtr<u16>, callback: GuestPtr<Callback>) -> Result<(), u32> {
    const SCHEME_HTTP: i32 = 3;
    const SCHEME_HTTPS: i32 = 4;
    const SERVICE_HTTP: u32 = 3;
    const FLAG_SECURE: u32 = 0x0080_0000;
    const STATUS_CODE: u32 = 19;
    const CONTENT_LENGTH: u32 = 5;
    if url.is_null() || file.is_null() {
        return Err(INVALID_ARGUMENT);
    }
    let url = copy(url, wide_str(url).len())?;
    // A length asks for a pointer into the URL.
    let mut parts = UrlComponents {
        struct_size: size_of::<UrlComponents>() as u32,
        host_name_length: 1,
        url_path_length: 1,
        extra_info_length: 1,
        ..Default::default()
    };
    if k::InternetCrackUrlW(start_of(&url), 0, 0, GuestPtr::of(&mut parts)) == 0 {
        return Err(INVALID_URL);
    }
    if !matches!(parts.n_scheme, SCHEME_HTTP | SCHEME_HTTPS) {
        log(&[b"urlmon.dll: limit urlmon-protocols: only http and https URLs are downloaded"]);
        return Err(UNKNOWN_PROTOCOL);
    }
    let part = |at, len: u32| copy(GuestPtr::new(nt_types::wide(at)), len as usize);
    let host = part(parts.host_name, parts.host_name_length)?;
    // The path and what follows it are one text in the URL.
    let path = part(parts.url_path, parts.url_path_length + parts.extra_info_length)?;
    let none = GuestPtr::null();
    let agent = copy(GuestPtr::null(), 0)?;
    let session = Open::new(k::InternetOpenW(start_of(&agent), 0, none, none, 0))?;
    let port = u32::from(parts.port);
    let connect = Open::new(k::InternetConnectW(session.0, start_of(&host), port, none, none, SERVICE_HTTP, 0, 0))?;
    let secure = if parts.n_scheme == SCHEME_HTTPS { FLAG_SECURE } else { 0 };
    let path = start_of(&path);
    let request = Open::new(k::HttpOpenRequestW(connect.0, none, path, none, none, GuestPtr::null(), secure, 0))?;
    if k::HttpSendRequestW(request.0, none, 0, GuestPtr::null(), 0) == 0
        || number(&request, STATUS_CODE).is_none_or(|code| !(200..300).contains(&code))
    {
        return Err(DOWNLOAD_FAILURE);
    }
    let length = number(&request, CONTENT_LENGTH);
    let all = length.unwrap_or(0);
    let mut target = Target::new(file)?;
    progress(callback, 0, all, BEGIN_DOWNLOAD, &url)?;
    let mut buffer = Vec::new_in(ProcessHeap::new());
    buffer.try_reserve_exact(0x4000).map_err(|_| OUT_OF_MEMORY)?;
    buffer.resize(0x4000, 0u8);
    let mut done = 0u32;
    loop {
        let mut n = 0u32;
        let to = start_of_mut(&mut buffer);
        if k::InternetReadFile(request.0, to, buffer.len() as u32, GuestPtr::of(&mut n)) == 0 {
            return Err(DOWNLOAD_FAILURE);
        }
        if n == 0 {
            break;
        }
        target.write(&buffer[..n as usize])?;
        done = done.saturating_add(n);
        progress(callback, done, all.max(done), DOWNLOADING, &url)?;
    }
    // The server went away before its end.
    if length.is_some_and(|length| done < length) {
        return Err(DOWNLOAD_FAILURE);
    }
    target.whole = true;
    drop(target);
    progress(callback, done, done, END_DOWNLOAD, &url)
}

fn hresult(r: Result<(), u32>) -> u32 {
    r.map_or_else(|e| e, |()| 0)
}

/// `HRESULT URLDownloadToFileW(LPUNKNOWN pCaller, LPCWSTR szURL, LPCWSTR
/// szFileName, DWORD dwReserved, LPBINDSTATUSCALLBACK lpfnCB)`: a file that
/// the download did not get whole is not left there.
#[unsafe(no_mangle)]
pub extern "system" fn URLDownloadToFileW(
    _caller: GuestPtr<u8>,
    url: GuestPtr<u16>,
    file: GuestPtr<u16>,
    _reserved: u32,
    callback: GuestPtr<Callback>,
) -> u32 {
    hresult(download(url, file, callback))
}

/// `URLDownloadToFileA`: [`URLDownloadToFileW`] with ANSI strings.
#[unsafe(no_mangle)]
pub extern "system" fn URLDownloadToFileA(
    _caller: GuestPtr<u8>,
    url: GuestPtr<u8>,
    file: GuestPtr<u8>,
    _reserved: u32,
    callback: GuestPtr<Callback>,
) -> u32 {
    let wide = |text: GuestPtr<u8>| {
        if text.is_null() {
            return Err(INVALID_ARGUMENT);
        }
        // CP_ACP, up to the NUL.
        let n = k::MultiByteToWideChar(0, 0, text, -1, GuestPtr::null(), 0);
        let mut v: Units = Vec::new_in(ProcessHeap::new());
        v.try_reserve_exact(n as usize + 1).map_err(|_| OUT_OF_MEMORY)?;
        v.resize(n as usize + 1, 0);
        k::MultiByteToWideChar(0, 0, text, -1, start_of_mut(&mut v), n);
        Ok(v)
    };
    let r = wide(url).and_then(|url| wide(file).map(|file| (url, file)));
    hresult(r.and_then(|(url, file)| download(start_of(&url), start_of(&file), callback)))
}
