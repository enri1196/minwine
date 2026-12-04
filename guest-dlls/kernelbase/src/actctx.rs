//! The Win32 activation-context functions (D315) over ntdll's `Rtl*`
//! ones. `CreateActCtxW` parses and compiles the manifest here, in the
//! guest (D313), and hands the compiled context to
//! `RtlCreateActivationContext`.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, read_u64};
use manifest::blob::{ASM_PRIVATE, ASM_STORE, Blob};
use manifest::compile::{self, Ident, Source};
use manifest::{Error, schema, store, text};
use nt_types::abi::{ActCtxA, ActCtxW};

use crate::base::{self, TRUE, Wide, err};
use crate::imports::{self, HeapBlock};

/// The compiled context `PEB.ActivationContextData` names (D314), viewed
/// for the process's life as ntdll views it (`ptr::peb_activation_context`,
/// D689): the PEB's contexts are never freed or changed.
pub fn process_blob() -> Option<Blob<'static>> {
    let peb = read_u64(ptr::teb() + nt_types::layout::teb::PEB as u64);
    let a = read_u64(peb + nt_types::layout::peb::ACTIVATION_CONTEXT_DATA as u64);
    if a == 0 {
        return None;
    }
    Blob::new(ptr::peb_activation_context(a, blob_total(a) as usize)).ok()
}

/// The size of the compiled context at `addr`: its header's total, the
/// third `u32` (D313).
fn blob_total(addr: u64) -> u64 {
    u64::from(GuestPtr::<u32>::new(addr).add(2).read())
}

/// `ACTCTX_FLAG_*`.
const FLAG_RESOURCE_NAME_VALID: u32 = 0x8;
const FLAG_SET_PROCESS_DEFAULT: u32 = 0x10;
const FLAG_ASSEMBLY_DIRECTORY_VALID: u32 = 0x4;
const FLAG_HMODULE_VALID: u32 = 0x80;
const FLAGS_KNOWN: u32 = 0xFF;

const ERROR_MOD_NOT_FOUND: u32 = 126;
const ERROR_RESOURCE_DATA_NOT_FOUND: u32 = 1812;
const ERROR_RESOURCE_TYPE_NOT_FOUND: u32 = 1813;
const ERROR_RESOURCE_NAME_NOT_FOUND: u32 = 1814;
const ERROR_SXS_PROCESS_DEFAULT_ALREADY_SET: u32 = 14011;

/// Assemblies one `CreateActCtx` loads (a bound of this implementation).
const MAX_ITEMS: usize = 16;
const PATH: usize = 1040;

/// A manifest's text in a heap block, with the DOS paths it came with.
struct Item {
    block: HeapBlock,
    start: usize,
    len: usize,
    dir: [u8; PATH],
    dir_n: usize,
    man: [u8; PATH],
    man_n: usize,
    flags: u32,
}

struct GuestSource {
    items: [Option<Item>; MAX_ITEMS],
    n: usize,
    app: [u8; PATH],
    app_n: usize,
}

fn as_str(b: &[u8]) -> &str {
    core::str::from_utf8(b).unwrap_or("")
}

/// Read a whole file named by a UTF-8 DOS path; `None` sets the last error.
fn read(path: &str) -> Option<(HeapBlock, u32)> {
    let mut w = [0u16; PATH];
    let mut n = 0;
    for u in path.encode_utf16() {
        if n + 1 >= w.len() {
            base::set_error(err::FILENAME_EXCED_RANGE);
            return None;
        }
        w[n] = u;
        n += 1;
    }
    w[n] = 0;
    crate::file_version::read_whole(addr_of(&mut w), 0)
}

/// Decode a manifest's bytes into a heap block.
fn decoded(bytes: &[u8]) -> Result<(HeapBlock, usize, usize), Error> {
    text::check_size(bytes.len())?;
    let scratch_n = text::scratch_len(bytes);
    let own = HeapBlock::new(scratch_n.max(bytes.len()) as u64).ok_or(Error::TooMany)?;
    let dst = ptr::bytes_mut(own.addr(), scratch_n.max(bytes.len()));
    if scratch_n == 0 {
        dst[..bytes.len()].copy_from_slice(bytes);
        let s = text::decode(&dst[..bytes.len()], &mut [])?;
        let start = s.as_ptr() as usize - own.addr() as usize;
        let len = s.len();
        return Ok((own, start, len));
    }
    let s = text::decode(bytes, dst)?;
    let len = s.len();
    Ok((own, 0, len))
}

fn put(dst: &mut [u8; PATH], s: &str) -> usize {
    let n = s.len().min(PATH);
    dst[..n].copy_from_slice(&s.as_bytes()[..n]);
    n
}

impl GuestSource {
    fn add(&mut self, bytes: &[u8], dir: &str, man: &str, flags: u32) -> Result<usize, Error> {
        for (i, item) in self.items.iter().enumerate().take(self.n) {
            if let Some(it) = item
                && as_str(&it.man[..it.man_n]).eq_ignore_ascii_case(man)
            {
                return Ok(i);
            }
        }
        if self.n == MAX_ITEMS {
            return Err(Error::TooMany);
        }
        let (block, start, len) = decoded(bytes)?;
        let mut it = Item { block, start, len, dir: [0; PATH], dir_n: 0, man: [0; PATH], man_n: 0, flags };
        it.dir_n = put(&mut it.dir, dir);
        it.man_n = put(&mut it.man, man);
        self.items[self.n] = Some(it);
        self.n += 1;
        Ok(self.n - 1)
    }

    fn item(&self, i: usize) -> &Item {
        self.items[i].as_ref().expect("an added item")
    }

    fn private(&mut self, path: &str, id: &Ident) -> Result<Option<usize>, Error> {
        let Some((b, n)) = read(path) else { return Ok(None) };
        let bytes = ptr::bytes(b.addr(), n as usize);
        let idx = self.add(bytes, path.rsplit_once('\\').map_or("", |(d, _)| d), path, ASM_PRIVATE)?;
        struct Own(Option<Ident>);
        impl<'a> schema::Visitor<'a> for Own {
            fn identity(&mut self, id: &schema::Identity<'a>) -> Result<(), Error> {
                self.0 = Some(Ident::of(id, false)?);
                Ok(())
            }
        }
        let mut own = Own(None);
        schema::parse(self.text(idx), &mut own)?;
        let ok = own.0.is_some_and(|o| {
            o.name.as_str().eq_ignore_ascii_case(id.name.as_str()) && (id.version.is_none() || o.version == id.version)
        });
        if !ok {
            // Not the assembly asked for: forget it.
            self.items[idx] = None;
            self.n -= 1;
            return Ok(None);
        }
        Ok(Some(idx))
    }
}

impl Source for GuestSource {
    fn text(&self, i: usize) -> &str {
        let it = self.item(i);
        as_str(&ptr::bytes(it.block.addr(), it.start + it.len)[it.start..])
    }
    fn dir(&self, i: usize) -> &str {
        let it = self.item(i);
        as_str(&it.dir[..it.dir_n])
    }
    fn manifest_path(&self, i: usize) -> &str {
        let it = self.item(i);
        as_str(&it.man[..it.man_n])
    }
    fn flags(&self, i: usize) -> u32 {
        self.item(i).flags
    }

    fn load(&mut self, _from: usize, id: &Ident) -> Result<Option<usize>, Error> {
        let mut buf = [0u8; 512];
        if let Some(name) = store::file_name(id, &mut buf) {
            let mut path = [0u8; PATH];
            let mut n = put(&mut path, store::DIR);
            path[n] = b'\\';
            n += 1;
            let k = name.len().min(PATH - n);
            path[n..n + k].copy_from_slice(&name.as_bytes()[..k]);
            n += k;
            let p = as_str(&path[..n]);
            if let Some((b, len)) = read(p) {
                return self.add(ptr::bytes(b.addr(), len as usize), store::FILES_DIR, p, ASM_STORE).map(Some);
            }
            if let Some((_, t)) = store::FILES.iter().find(|(f, _)| *f == name) {
                return self.add(t.as_bytes(), store::FILES_DIR, p, ASM_STORE).map(Some);
            }
        }
        let name = id.name.as_str();
        if name.is_empty() || name.contains(['\\', '/', ':']) || name == "." || name == ".." {
            return Ok(None);
        }
        let app = self.app;
        let app = as_str(&app[..self.app_n]);
        let mut p = [0u8; PATH];
        for sub in [false, true] {
            let mut n = put(&mut p, app);
            let mut push = |s: &str| {
                let k = s.len().min(PATH - n);
                p[n..n + k].copy_from_slice(&s.as_bytes()[..k]);
                n += k;
            };
            push("\\");
            push(name);
            if sub {
                push("\\");
                push(name);
            }
            push(".manifest");
            let path = p;
            if let Some(i) = self.private(as_str(&path[..n]), id)? {
                return Ok(Some(i));
            }
        }
        Ok(None)
    }
}

/// A NUL-terminated wide string as UTF-8 in `out`.
fn utf8_of(w: u64, out: &mut [u8; PATH]) -> usize {
    let units = ptr::wide_str(GuestPtr::new(w)).iter();
    let mut k = 0;
    for c in char::decode_utf16(units) {
        let mut t = [0u8; 4];
        let s = c.unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut t);
        if k + s.len() > PATH {
            break;
        }
        out[k..k + s.len()].copy_from_slice(s.as_bytes());
        k += s.len();
    }
    k
}

fn create(actctx: u64) -> Result<u64, u32> {
    if actctx == 0 {
        return Err(err::INVALID_PARAMETER);
    }
    // Read field by field, each when it is needed, as before (D689 §4).
    let actctx = GuestPtr::<ActCtxW>::new(actctx);
    let size = field!(actctx, ActCtxW.cb_size).read();
    let flags = field!(actctx, ActCtxW.flags).read();
    let source = field!(actctx, ActCtxW.source).read();
    if size == 0 || flags & !FLAGS_KNOWN != 0 {
        return Err(err::INVALID_PARAMETER);
    }
    if source == 0 {
        // Without a source: a module's resource is 126 (run r2), a module
        // alone 14001 (fixture run r1), nothing at all 87.
        return Err(match (flags & FLAG_HMODULE_VALID != 0, flags & FLAG_RESOURCE_NAME_VALID != 0) {
            (true, true) => ERROR_MOD_NOT_FOUND,
            (true, false) => manifest::ERROR_SXS_CANT_GEN_ACTCTX,
            _ => err::INVALID_PARAMETER,
        });
    }
    // The full path of the source, and its directory for private
    // assemblies (or lpAssemblyDirectory).
    let full = HeapBlock::new(2 * 32768).ok_or(err::NOT_ENOUGH_MEMORY)?;
    let n = crate::fileops::GetFullPathNameW(source, 32768, full.addr(), 0);
    if n == 0 || n >= 32768 {
        return Err(ptr::last_error());
    }
    let mut src_path = [0u8; PATH];
    let src_n = utf8_of(full.addr(), &mut src_path);
    let (file, len) = crate::file_version::read_whole(full.addr(), 0).ok_or_else(ptr::last_error)?;
    let bytes = ptr::bytes(file.addr(), len as usize);
    let is_image = bytes.starts_with(b"MZ");
    let manifest: &[u8] = if flags & FLAG_RESOURCE_NAME_VALID != 0 {
        let name = field!(actctx, ActCtxW.resource_name).read();
        if name >> 16 != 0 {
            // Resource names that are strings are not supported (D315).
            return Err(ERROR_RESOURCE_NAME_NOT_FOUND);
        }
        match crate::file_version::resource_file::resource(bytes, 24, name as u32) {
            Ok(Some(m)) => m,
            Ok(None) => return Err(ERROR_RESOURCE_NAME_NOT_FOUND),
            Err(_) => return Err(ERROR_RESOURCE_DATA_NOT_FOUND),
        }
    } else if is_image {
        return Err(ERROR_RESOURCE_TYPE_NOT_FOUND);
    } else {
        bytes
    };
    let mut src = GuestSource { items: [const { None }; MAX_ITEMS], n: 0, app: [0; PATH], app_n: 0 };
    let src_str = as_str(&src_path[..src_n]);
    let dir = if flags & FLAG_ASSEMBLY_DIRECTORY_VALID != 0 && field!(actctx, ActCtxW.assembly_directory).read() != 0 {
        let mut d = [0u8; PATH];
        let k = utf8_of(field!(actctx, ActCtxW.assembly_directory).read(), &mut d);
        src.app_n = put(&mut src.app, as_str(&d[..k]).trim_end_matches('\\'));
        as_str(&src.app[..src.app_n])
    } else {
        src.app_n = put(&mut src.app, src_str.rsplit_once('\\').map_or("", |(d, _)| d));
        as_str(&src.app[..src.app_n])
    };
    let mut dir_copy = [0u8; PATH];
    let dir_n = put(&mut dir_copy, dir);
    let built = (|| -> Result<HeapBlock, Error> {
        src.add(manifest, as_str(&dir_copy[..dir_n]), src_str, 0)?;
        let r = compile::roster(&mut src)?;
        let size = compile::compile(&src, &r, &mut [])?;
        let out = HeapBlock::new(size as u64).ok_or(Error::TooMany)?;
        compile::compile(&src, &r, ptr::bytes_mut(out.addr(), size))?;
        Ok(out)
    })();
    let blob = built.map_err(|e| if e == Error::TooMany { err::NOT_ENOUGH_MEMORY } else { e.win32() })?;
    if flags & FLAG_SET_PROCESS_DEFAULT != 0 {
        // The process default, when the process has none: NULL, error 0
        // (runs r2 and fixture r1). The compiled context stays for the
        // process's life. One already set is 14011 (not measured).
        let field = read_u64(ptr::teb() + nt_types::layout::teb::PEB as u64)
            + nt_types::layout::peb::ACTIVATION_CONTEXT_DATA as u64;
        if read_u64(field) != 0 {
            return Err(ERROR_SXS_PROCESS_DEFAULT_ALREADY_SET);
        }
        let len = blob_total(blob.addr());
        let keep = HeapBlock::new(len).ok_or(err::NOT_ENOUGH_MEMORY)?;
        ptr::copy(keep.addr(), blob.addr(), len);
        if !ptr::cas_u64(field, 0, keep.addr()) {
            return Err(ERROR_SXS_PROCESS_DEFAULT_ALREADY_SET);
        }
        // The PEB's for the rest of the process.
        let _ = keep.into_raw();
        return Ok(0);
    }
    let mut h = 0u64;
    let s = imports::RtlCreateActivationContext(0, blob.addr(), 0, 0, 0, addr_of(&mut h));
    if s != 0 {
        return Err(rtl::error::dos_error(s));
    }
    Ok(h)
}

/// `HANDLE CreateActCtxW(PCACTCTXW pActCtx)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateActCtxW(actctx: u64) -> u64 {
    match create(actctx) {
        Ok(h) => {
            base::set_error(0);
            h
        }
        Err(e) => {
            base::set_error(e);
            base::INVALID_HANDLE_VALUE
        }
    }
}

/// `HANDLE CreateActCtxA(PCACTCTXA pActCtx)`: the strings converted from
/// the ANSI code page, then `CreateActCtxW`.
#[unsafe(no_mangle)]
pub extern "system" fn CreateActCtxA(actctx: u64) -> u64 {
    if actctx == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return base::INVALID_HANDLE_VALUE;
    }
    // One 56-byte read, as the seven words before (D689 §4).
    let a = GuestPtr::<ActCtxA>::new(actctx).read();
    // Strings (not integer resource IDs) converted; the copies live until
    // the W call returns.
    let conv = |a: u64| if a >> 16 == 0 { Some(None) } else { Wide::from_ansi(a).map(Some) };
    let (Some(src), Some(dir), Some(res), Some(app)) =
        (Wide::from_ansi(a.source), conv(a.assembly_directory), conv(a.resource_name), conv(a.application_name))
    else {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return base::INVALID_HANDLE_VALUE;
    };
    let or = |c: &Option<Wide>, a: u64| c.as_ref().map_or(a, Wide::ptr);
    let mut w = ActCtxW {
        cb_size: a.cb_size,
        flags: a.flags,
        source: src.ptr(),
        processor_architecture: a.processor_architecture,
        lang_id: a.lang_id,
        _pad: a._pad,
        assembly_directory: or(&dir, a.assembly_directory),
        resource_name: or(&res, a.resource_name),
        application_name: or(&app, a.application_name),
        module: a.module,
    };
    CreateActCtxW(addr_of(&mut w))
}

/// `void AddRefActCtx(HANDLE hActCtx)`
#[unsafe(no_mangle)]
pub extern "system" fn AddRefActCtx(h: u64) {
    imports::RtlAddRefActivationContext(h);
}

/// `void ReleaseActCtx(HANDLE hActCtx)`
#[unsafe(no_mangle)]
pub extern "system" fn ReleaseActCtx(h: u64) {
    imports::RtlReleaseActivationContext(h);
}

/// `BOOL ZombifyActCtx(HANDLE hActCtx)`
#[unsafe(no_mangle)]
pub extern "system" fn ZombifyActCtx(h: u64) -> u32 {
    base::bool_of(imports::RtlZombifyActivationContext(h))
}

/// `BOOL ActivateActCtx(HANDLE hActCtx, ULONG_PTR *lpCookie)`
#[unsafe(no_mangle)]
pub extern "system" fn ActivateActCtx(h: u64, cookie: u64) -> u32 {
    base::bool_of(imports::RtlActivateActivationContext(0, h, cookie))
}

/// `BOOL DeactivateActCtx(DWORD dwFlags, ULONG_PTR ulCookie)`: an earlier
/// frame's or an unknown cookie raises (D315).
#[unsafe(no_mangle)]
pub extern "system" fn DeactivateActCtx(flags: u32, cookie: u64) -> u32 {
    if flags & !1 != 0 {
        return base::fail(err::INVALID_PARAMETER);
    }
    imports::RtlDeactivateActivationContext(flags, cookie);
    TRUE
}

/// `BOOL GetCurrentActCtx(HANDLE *lphActCtx)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentActCtx(out: u64) -> u32 {
    if out == 0 {
        return base::fail(err::INVALID_PARAMETER);
    }
    base::bool_of(imports::RtlGetActiveActivationContext(out))
}

/// `QUERY_ACTCTX_FLAG_*` to ntdll's.
fn query_flags(f: u32) -> Option<u32> {
    if f & !(0x4 | 0x8 | 0x10 | 0x8000_0000) != 0 {
        return None;
    }
    let mut r = f & 0x8000_0000;
    if f & 0x4 != 0 {
        r |= 1;
    }
    if f & 0x8 != 0 {
        r |= 2;
    }
    if f & 0x10 != 0 {
        r |= 4;
    }
    Some(r)
}

/// `BOOL QueryActCtxW(DWORD dwFlags, HANDLE hActCtx, PVOID pvSubInstance, ULONG ulInfoClass,
/// PVOID pvBuffer, SIZE_T cbBuffer, SIZE_T *pcbWrittenOrRequired)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryActCtxW(flags: u32, h: u64, sub: u64, class: u32, buf: u64, len: u64, ret: u64) -> u32 {
    let Some(f) = query_flags(flags) else { return base::fail(err::INVALID_PARAMETER) };
    base::bool_of(imports::RtlQueryInformationActivationContext(f, h, sub, class, buf, len, ret))
}

/// `BOOL QueryActCtxSettingsW(DWORD dwFlags, HANDLE hActCtx, PCWSTR settingsNameSpace,
/// PCWSTR settingName, PWSTR pvBuffer, SIZE_T dwBuffer, SIZE_T *pdwWrittenOrRequired)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryActCtxSettingsW(
    flags: u32,
    h: u64,
    ns: u64,
    name: u64,
    buf: u64,
    size: u64,
    written: u64,
) -> u32 {
    base::bool_of(imports::RtlQueryActivationContextApplicationSettings(flags, h, ns, name, buf, size, written))
}

/// `BOOL FindActCtxSectionStringW(DWORD dwFlags, const GUID *lpExtensionGuid, ULONG ulSectionId,
/// LPCWSTR lpStringToFind, PACTCTX_SECTION_KEYED_DATA ReturnedData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindActCtxSectionStringW(flags: u32, ext: u64, section: u32, key: u64, data: u64) -> u32 {
    if key == 0 {
        return base::fail(err::INVALID_PARAMETER);
    }
    let n = ptr::wcslen(key);
    if n > 0x7FFE {
        return base::fail(err::INVALID_PARAMETER);
    }
    let mut us = [0u64; 2];
    us[0] = (2 * n as u64) | ((2 * n as u64 + 2) << 16);
    us[1] = key;
    base::bool_of(imports::RtlFindActivationContextSectionString(flags, ext, section, addr_of(&mut us), data))
}

/// `BOOL FindActCtxSectionStringA(...)`: the key converted from the ANSI
/// code page.
#[unsafe(no_mangle)]
pub extern "system" fn FindActCtxSectionStringA(flags: u32, ext: u64, section: u32, key: u64, data: u64) -> u32 {
    if key == 0 {
        return base::fail(err::INVALID_PARAMETER);
    }
    let Some(w) = Wide::from_ansi(key) else { return base::fail(err::NOT_ENOUGH_MEMORY) };
    FindActCtxSectionStringW(flags, ext, section, w.ptr(), data)
}

/// `BOOL FindActCtxSectionGuid(DWORD dwFlags, const GUID *lpExtensionGuid, ULONG ulSectionId,
/// const GUID *lpGuidToFind, PACTCTX_SECTION_KEYED_DATA ReturnedData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindActCtxSectionGuid(flags: u32, ext: u64, section: u32, guid: u64, data: u64) -> u32 {
    base::bool_of(imports::RtlFindActivationContextSectionGuid(flags, ext, section, guid, data))
}

/// For `QueueUserAPC` and new threads (D315): the active context with a
/// reference, 0 for none.
pub fn active() -> u64 {
    let mut h = 0u64;
    if imports::RtlGetActiveActivationContext(addr_of(&mut h)) != 0 {
        return 0;
    }
    h
}

/// Run `f` with `h` activated (0: as is), then release `h`: a user APC's
/// context (D315). A new thread's is a frame `CreateRemoteThreadEx` pushes
/// on its stack instead (D685).
pub fn with_context<R>(h: u64, f: impl FnOnce() -> R) -> R {
    let activated = Activated::new(h);
    let r = f();
    drop(activated);
    r
}

/// A user APC's context while it runs (D689 §5): activated when made, and
/// when it goes, deactivated (which raises on an early deactivation,
/// D315) if the activation succeeded, then released. The same imports in
/// the same order as before; for 0 it does nothing.
struct Activated {
    h: u64,
    /// The activation's cookie, `None` when it failed.
    cookie: Option<u64>,
}

impl Activated {
    fn new(h: u64) -> Activated {
        if h == 0 {
            return Activated { h, cookie: None };
        }
        let mut cookie = 0u64;
        let activated = imports::RtlActivateActivationContext(0, h, addr_of(&mut cookie)) == 0;
        Activated { h, cookie: activated.then_some(cookie) }
    }
}

impl Drop for Activated {
    fn drop(&mut self) {
        if self.h == 0 {
            return;
        }
        if let Some(cookie) = self.cookie {
            imports::RtlDeactivateActivationContext(0, cookie);
        }
        imports::RtlReleaseActivationContext(self.h);
    }
}
