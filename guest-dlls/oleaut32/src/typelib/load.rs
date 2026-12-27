//! Libraries from files, from the resources of DLLs and through monikers, and
//! their entries in the registry (D1321).

use core::sync::atomic::Ordering;

use automation::typelib::layout::{Known, adapt};
use automation::typelib::{Pick, WIN64, flag, kind, msft, standard};
use com::guid::{self, ole};
use com::hr;
use guest_common::object::{Answer, Com, OK, Shared, Weak, check, code, received};
use guest_common::ptr::{self, GuestPtr, GuestSlice, addr_of};
use guest_common::sync::SpinLock;
use nt_types::abi::IMonikerVtbl;
use nt_types::{Ptr, narrow, wide};

use super::{IID_ITYPELIB, Lib, Library, Page, own_lib, wanted};
use crate::base::{HEAP, Vector, append, copied, push, text, with_nul, zeroed};
use crate::bstr::Bstr;
use crate::class::{self, HKEY_CLASSES_ROOT, registry, set};
use crate::imports as k;
use crate::late::ole32;

const BACKSLASH: u16 = b'\\' as u16;
const DOT: u16 = b'.' as u16;

// ------------------------------------------------------------ those that are loaded

/// A library that was read, as long as somebody has it; or one that is being
/// made and has a [`number`].
struct Loaded {
    id: u32,
    path: Vector<u16>,
    /// `None` for one that is being made: it is not found by what it says.
    guid: Option<[u8; 16]>,
    version: [u16; 2],
    lib: Weak<Lib>,
}

struct List {
    last: u32,
    all: Option<Vector<Loaded>>,
}

static LOADED: SpinLock<List> = SpinLock::new(List { last: 0, all: None });
static STANDARD: SpinLock<Option<Shared<Lib>>> = SpinLock::new(None);

/// The library that a condition finds. A reference is only taken for the one
/// that fits: the last release of another would come back here.
fn loaded(is: impl Fn(&Loaded) -> bool) -> Option<Shared<Lib>> {
    LOADED.with(|l| l.all.iter().flatten().find(|e| is(e))?.lib.get())
}

/// Put a library in the list, and give it its number.
fn remember(lib: &Shared<Lib>, path: &[u16]) -> Result<u32, u32> {
    let (guid, version) = lib.read(|l| (l.guid, l.version));
    let guid = (!lib.is_made()).then_some(guid);
    let mut e = Loaded { id: 0, path: copied(path)?, guid, version, lib: Weak::new() };
    e.lib.set(lib);
    LOADED.with(|l| {
        l.last += 1;
        e.id = l.last;
        push(l.all.get_or_insert_with(|| Vector::new_in(HEAP)), e)?;
        lib.listed.store(l.last, Ordering::Relaxed);
        Ok(l.last)
    })
}

/// The number of a library, by which [`listed`] finds it while it is there.
/// The caller sees to it that no other thread gives it one.
pub fn number(lib: &Shared<Lib>) -> Result<u32, u32> {
    match lib.listed.load(Ordering::Relaxed) {
        0 => remember(lib, &[]),
        n => Ok(n),
    }
}

pub fn listed(id: u32) -> Option<Shared<Lib>> {
    loaded(|e| e.id == id)
}

/// A library's last reference is gone.
pub fn forget(lib: &Lib) {
    let id = lib.listed.load(Ordering::Relaxed);
    if id != 0 {
        let gone = LOADED.with(|l| {
            let all = l.all.as_mut()?;
            all.iter().position(|e| e.id == id).map(|i| all.swap_remove(i))
        });
        drop(gone);
    }
}

/// The library that is not in a file: "stdole".
pub fn standard() -> Result<Shared<Lib>, u32> {
    const SYSTEM: u8 = if size_of::<Ptr>() == 8 { WIN64 } else { 1 };
    if let Some(l) = STANDARD.with(|s| s.clone()) {
        return Ok(l);
    }
    let new = Lib::fixed(standard::library(&HEAP, SYSTEM)?, Vector::new_in(HEAP))?;
    // Another thread may have been first; the new one is dropped outside.
    Ok(STANDARD.with(|s| s.get_or_insert_with(|| new.clone()).clone()))
}

// ------------------------------------------------------------ files

/// Call a function that fills a buffer of so many units and says how many it
/// has or needs.
fn filled(f: impl Fn(u64, u32) -> u32) -> Result<Option<Vector<u16>>, u32> {
    let mut v = Vector::new_in(HEAP);
    let mut size = 260;
    loop {
        v.clear();
        v.try_reserve_exact(size as usize).map_err(|_| hr::E_OUTOFMEMORY)?;
        v.resize(size as usize, 0u16);
        match f(v.as_mut_ptr() as u64, size) {
            0 => return Ok(None),
            n if n < size => {
                v.truncate(n as usize);
                return Ok(Some(v));
            }
            n => size = n + 1,
        }
    }
}

pub fn full_name(name: &[u16]) -> Result<Vector<u16>, u32> {
    let name = with_nul(name)?;
    filled(|b, n| k::GetFullPathNameW(name.as_ptr() as u64, n, b, 0))?.ok_or(hr::E_INVALIDARG)
}

fn exists(path: &[u16]) -> Result<bool, u32> {
    const NONE: u32 = u32::MAX;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    let a = k::GetFileAttributesW(with_nul(path)?.as_ptr() as u64);
    Ok(a != NONE && a & FILE_ATTRIBUTE_DIRECTORY == 0)
}

pub fn has_path(name: &[u16]) -> bool {
    name.iter().any(|&c| b"\\/:".iter().any(|&b| c == b.into()))
}

/// The full name of the file, if there is one.
fn found(name: &[u16]) -> Result<Option<Vector<u16>>, u32> {
    if has_path(name) {
        let full = full_name(name)?;
        return Ok(exists(&full)?.then_some(full));
    }
    let name = with_nul(name)?;
    filled(|b, n| k::SearchPathW(0, name.as_ptr() as u64, 0, n, b, 0))
}

/// An open file.
struct File(u64);
impl Drop for File {
    fn drop(&mut self) {
        k::CloseHandle(self.0);
    }
}

fn open(path: &[u16], access: u32, how: u32) -> Option<File> {
    const FILE_SHARE_READ: u32 = 1;
    let path = with_nul(path).ok()?;
    let h = k::CreateFileW(path.as_ptr() as u64, access, FILE_SHARE_READ, 0, how, 0x80, 0);
    (h != u64::MAX && h != u64::from(u32::MAX)).then_some(File(h))
}

/// At most `most` bytes of the file, from its beginning.
fn read_file(path: &[u16], most: u64) -> Result<Vector<u8>, u32> {
    const GENERIC_READ: u32 = 0x8000_0000;
    const OPEN_EXISTING: u32 = 3;
    let f = open(path, GENERIC_READ, OPEN_EXISTING).ok_or(hr::TYPE_E_CANTLOADLIBRARY)?;
    let mut size = 0u64;
    if k::GetFileSizeEx(f.0, addr_of(&mut size)) == 0 {
        return Err(hr::TYPE_E_INVDATAREAD);
    }
    let size = u32::try_from(size.min(most)).map_err(|_| hr::TYPE_E_SIZETOOBIG)?;
    let mut b = zeroed(size as usize)?;
    let mut done = 0u32;
    if k::ReadFile(f.0, b.as_mut_ptr() as u64, size, addr_of(&mut done), 0) == 0 {
        return Err(hr::TYPE_E_INVDATAREAD);
    }
    b.truncate(done as usize);
    Ok(b)
}

pub fn write_file(path: &[u16], b: &[u8]) -> Answer {
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const CREATE_ALWAYS: u32 = 2;
    let f = open(path, GENERIC_WRITE, CREATE_ALWAYS).ok_or(hr::TYPE_E_IOERROR)?;
    let n = u32::try_from(b.len()).map_err(|_| hr::TYPE_E_SIZETOOBIG)?;
    let mut done = 0u32;
    if k::WriteFile(f.0, b.as_ptr() as u64, n, addr_of(&mut done), 0) == 0 || done != n {
        return Err(hr::TYPE_E_IOERROR);
    }
    OK
}

/// A type library resource of the DLL or program; the first one without a
/// number (Learn; that it has number 1 is how compilers write it).
fn resource(path: &[u16], id: Option<u16>) -> Result<Vector<u8>, u32> {
    const AS_DATA: u32 = 0x2 | 0x20;
    const KIND: [u16; 8] = crate::late::units("TYPELIB");
    let kind = KIND;
    let module = k::LoadLibraryExW(with_nul(path)?.as_ptr() as u64, 0, AS_DATA);
    if module == 0 {
        return Err(hr::TYPE_E_CANTLOADLIBRARY);
    }
    let bytes = (|| {
        let r = k::FindResourceW(module, id.unwrap_or(1).into(), kind.as_ptr() as u64);
        let n = if r == 0 { 0 } else { k::SizeofResource(module, r) };
        let p = if n == 0 { 0 } else { k::LockResource(k::LoadResource(module, r)) };
        if p == 0 {
            return Err(hr::TYPE_E_CANTLOADLIBRARY);
        }
        let mut b = Vector::new_in(HEAP);
        b.try_reserve_exact(n as usize).map_err(|_| hr::E_OUTOFMEMORY)?;
        b.extend(GuestSlice::<u8>::new(GuestPtr::new(p), n as usize).iter());
        Ok(b)
    })();
    k::FreeLibrary(module);
    bytes
}

/// `LIBFLAG_FHASDISKIMAGE`: "The type library exists in a persisted form on
/// disk."
const HAS_DISK_IMAGE: u16 = 8;

/// The library in `b`, with the sizes that its records have in this process.
fn parse(b: &[u8]) -> Result<Library, u32> {
    let mut l = msft::read(&HEAP, &Page, b)?;
    l.flags |= HAS_DISK_IMAGE;
    if l.pointer() != POINTER {
        let mut known = Vector::new_in(HEAP);
        for i in &l.imports {
            push(&mut known, imported_size(i.library, i.kind, i.pick)?)?;
        }
        adapt(&HEAP, &mut l, if POINTER == 8 { WIN64 } else { 1 }, &known)?;
    }
    Ok(l)
}

const POINTER: u32 = size_of::<Ptr>() as u32;

/// What is known of a value of an imported type in this process, without its
/// library: that of a record in another file than the standard library's is not
/// looked for, as files can import each other.
fn imported_size(library: [u8; 16], k: u8, pick: Pick) -> Result<Known<'static>, u32> {
    let sized = |size, align| Ok(Known { size, align, ..Known::default() });
    match k {
        kind::ENUM => sized(4, 4),
        kind::INTERFACE | kind::DISPATCH | kind::COCLASS => sized(POINTER, POINTER as u16),
        _ if library == standard::GUID => standard()?.read(|l| match standard::find(l, pick).map(|i| &l.types[i]) {
            Some(t) => sized(t.size, t.align),
            None => sized(0, 0),
        }),
        _ => sized(0, 0),
    }
}

/// The number at the end of `file.dll\3`, and what is before it.
fn numbered(name: &[u16]) -> Option<(&[u16], u16)> {
    let at = name.iter().rposition(|&c| c == BACKSLASH)?;
    let (file, digits) = (&name[..at], &name[at + 1..]);
    let digit = |c: u16| u8::try_from(c).ok().filter(u8::is_ascii_digit).map(|c| u16::from(c - b'0'));
    if digits.is_empty() {
        return None;
    }
    digits.iter().try_fold(0u16, |n, &c| n.checked_mul(10)?.checked_add(digit(c)?)).map(|n| (file, n))
}

/// The folder of a library's file, which `path` may name with a number.
pub fn folder(path: &[u16]) -> Result<&[u16], u32> {
    let file = match numbered(path) {
        Some((file, _)) if exists(file)? => file,
        _ => path,
    };
    Ok(&file[..file.iter().rposition(|&c| c == BACKSLASH).unwrap_or(0)])
}

/// What a moniker of that name is bound to.
fn foreign(name: &[u16]) -> Result<Com, u32> {
    let called = |r: Option<u32>| check(r.ok_or(hr::TYPE_E_CANTLOADLIBRARY)?);
    let name = with_nul(name)?;
    let context = received(|o| called(ole32::CreateBindCtx(0, narrow(o))))?;
    let mut eaten = 0u32;
    let moniker = received(|o| {
        let (n, eaten) = (narrow(name.as_ptr() as u64), narrow(addr_of(&mut eaten)));
        called(ole32::MkParseDisplayName(narrow(context.addr()), n, eaten, narrow(o)))
    })?;
    let mut iid = IID_ITYPELIB;
    received(|o| {
        guest_common::invoke!(moniker.addr(), IMonikerVtbl.bind_to_object(&context, 0u64, addr_of(&mut iid), o))
    })
}

/// A library that was found, and the full name of its file.
enum Got {
    Own(Shared<Lib>),
    Foreign(Com),
}

fn load(name: &[u16]) -> Result<Got, u32> {
    let mut number = None;
    let mut path = found(name)?;
    if path.is_none()
        && let Some((file, n)) = numbered(name)
    {
        path = found(file)?;
        number = Some(n);
    }
    let Some(path) = path else {
        let from = name.iter().rposition(|&c| c == BACKSLASH).map_or(0, |i| i + 1);
        if super::same(0, &name[from..], &class::text(standard::FILE)?) {
            return standard().map(Got::Own);
        }
        return foreign(name).map(Got::Foreign).map_err(|_| hr::TYPE_E_CANTLOADLIBRARY);
    };
    let mut key = copied(&path)?;
    if let Some(n) = number {
        push(&mut key, BACKSLASH)?;
        append(&mut key, &decimal(n)?)?;
    }
    let is = |e: &Loaded| super::same(0, &e.path, &key);
    if let Some(l) = loaded(is) {
        return Ok(Got::Own(l));
    }
    let program = read_file(&path, 2)? == *b"MZ";
    let bytes = if program { resource(&path, number)? } else { read_file(&path, u32::MAX.into())? };
    if !program && !msft::is_library(&bytes) {
        return foreign(name).map(Got::Foreign).map_err(|_| hr::TYPE_E_CANTLOADLIBRARY);
    }
    let lib = Lib::fixed(parse(&bytes)?, copied(&key)?)?;
    // Another thread may have been first.
    if let Some(l) = loaded(is) {
        return Ok(Got::Own(l));
    }
    remember(&lib, &key)?;
    Ok(Got::Own(lib))
}

fn decimal(mut n: u16) -> Result<Vector<u16>, u32> {
    let mut v = Vector::new_in(HEAP);
    loop {
        push(&mut v, u16::from(b'0') + n % 10)?;
        n /= 10;
        if n == 0 {
            v.reverse();
            return Ok(v);
        }
    }
}

/// The library that an import of a library in `from` names.
pub fn imported(guid: &[u8; 16], version: [u16; 2], lcid: u32, file: &[u16], from: &[u16]) -> Result<Shared<Lib>, u32> {
    if *guid == standard::GUID {
        return standard();
    }
    if let Some(l) = loaded(|e| e.guid == Some(*guid) && e.version == version) {
        return Ok(l);
    }
    let own = |name: &[u16]| match load(name)? {
        Got::Own(l) if l.read(|l| l.guid == *guid) => Ok(l),
        _ => Err(hr::TYPE_E_CANTLOADLIBRARY),
    };
    if let Ok(l) = registered(guid, version, lcid).and_then(|p| own(&p)) {
        return Ok(l);
    }
    // Beside the library, and where files are looked for.
    let dir = from.iter().rposition(|&c| c == BACKSLASH).map_or(0, |i| i + 1);
    let mut beside = copied(&from[..dir])?;
    append(&mut beside, file)?;
    own(&beside).or_else(|_| own(file)).map_err(|_| hr::TYPE_E_CANTLOADLIBRARY)
}

/// `HRESULT LoadTypeLibEx(LPCOLESTR szFile, REGKIND regkind, ITypeLib
/// **pptlib)`
pub extern "system" fn LoadTypeLibEx(file: Ptr, how: u32, out: Ptr) -> u32 {
    const REGKIND_DEFAULT: u32 = 0;
    const REGKIND_REGISTER: u32 = 1;
    const REGKIND_NONE: u32 = 2;
    code((|| {
        let out = wanted(wide(out))?;
        // The two flags that ask for the sizes of the other kind of process
        // are not known here.
        if file == 0 || how > REGKIND_NONE {
            return Err(hr::E_INVALIDARG);
        }
        let name = text(wide(file))?;
        let got = load(&name)?;
        let com = match &got {
            Got::Own(l) => l.interface(0),
            Got::Foreign(c) => c.clone(),
        };
        if let Got::Own(l) = &got
            && (how == REGKIND_REGISTER || how == REGKIND_DEFAULT && !has_path(&name))
        {
            let path = l.path()?;
            // The standard library has no file to name.
            if !path.is_empty() {
                let r = register(HKEY_CLASSES_ROOT, l, &path, None);
                if how == REGKIND_REGISTER {
                    r?;
                }
            }
        }
        com.give(out);
        OK
    })())
}

/// `HRESULT LoadTypeLib(LPCOLESTR szFile, ITypeLib **pptlib)`
pub extern "system" fn LoadTypeLib(file: Ptr, out: Ptr) -> u32 {
    LoadTypeLibEx(file, 0, out)
}

// ------------------------------------------------------------ the registry

const KEY_READ: u32 = 0x2_0019;
const PLATFORM: &str = if size_of::<Ptr>() == 8 { "win64" } else { "win32" };
const OTHER_PLATFORM: &str = if size_of::<Ptr>() == 8 { "win32" } else { "win64" };
/// The proxies of dispinterfaces and of automation's own interfaces.
const PS_DISPATCH: [u8; 16] = ole(0x0002_0420);
const PS_AUTOMATION: [u8; 16] = ole(0x0002_0424);
/// `HKEY_CURRENT_USER`, and the classes there.
const HKEY_CURRENT_USER: u64 = 0xFFFF_FFFF_8000_0001;
const USER_CLASSES: &str = "Software\\Classes\\";

/// An open key.
pub struct Key(u64);
impl Drop for Key {
    fn drop(&mut self) {
        k::RegCloseKey(self.0);
    }
}

impl Key {
    pub fn open(root: u64, name: &[u16]) -> Option<Key> {
        let name = with_nul(name).ok()?;
        let mut h: Ptr = 0;
        let r = k::RegOpenKeyExW(root, name.as_ptr() as u64, 0, KEY_READ, addr_of(&mut h));
        (r == 0).then(|| Key(wide(h)))
    }

    /// The name of its `i`th key.
    fn child(&self, i: u32) -> Option<Vector<u16>> {
        // Names of 255 characters are the longest that there are.
        let mut name = [0u16; 256];
        let mut n = name.len() as u32;
        let r = k::RegEnumKeyExW(self.0, i, name.as_mut_ptr() as u64, addr_of(&mut n), 0, 0, 0, 0);
        if r == 0 { copied(name.get(..n as usize)?).ok() } else { None }
    }

    /// Its text.
    pub fn value(&self) -> Option<Vector<u16>> {
        const REG_SZ: u32 = 1;
        const REG_EXPAND_SZ: u32 = 2;
        let (mut kind, mut n) = (0u32, 0u32);
        if k::RegQueryValueExW(self.0, 0, 0, addr_of(&mut kind), 0, addr_of(&mut n)) != 0 {
            return None;
        }
        let mut v = Vector::new_in(HEAP);
        v.try_reserve_exact(n as usize / 2 + 1).ok()?;
        v.resize(n as usize / 2 + 1, 0u16);
        let r = k::RegQueryValueExW(self.0, 0, 0, addr_of(&mut kind), v.as_mut_ptr() as u64, addr_of(&mut n));
        let end = v.iter().position(|&c| c == 0)?;
        v.truncate(end);
        (r == 0 && (kind == REG_SZ || kind == REG_EXPAND_SZ)).then_some(v)
    }
}

/// `n` in hexadecimal, as the keys have versions and locales.
fn hex(n: u32) -> Result<Vector<u16>, u32> {
    let mut v = Vector::new_in(HEAP);
    let digits = (32 - n.leading_zeros()).div_ceil(4).max(1);
    for i in (0..digits).rev() {
        push(&mut v, b"0123456789abcdef"[(n >> (4 * i) & 0xF) as usize].into())?;
    }
    Ok(v)
}

fn from_hex(s: &[u16]) -> Option<u32> {
    let digit = |c: u16| char::from_u32(c.into()).and_then(|c| c.to_digit(16));
    if s.is_empty() || s.len() > 8 {
        return None;
    }
    s.iter().try_fold(0, |n, &c| Some(n << 4 | digit(c)?))
}

fn id(g: &[u8; 16]) -> Result<Vector<u16>, u32> {
    copied(&guid::format(g)[..guid::TEXT_UNITS - 1])
}

/// `TypeLib\{guid}`, without a NUL.
fn library_key(g: &[u8; 16]) -> Result<Vector<u16>, u32> {
    let mut v = class::text("TypeLib\\")?;
    append(&mut v, &id(g)?)?;
    Ok(v)
}

fn version_name(v: [u16; 2]) -> Result<Vector<u16>, u32> {
    let mut s = hex(v[0].into())?;
    push(&mut s, DOT)?;
    append(&mut s, &hex(v[1].into())?)?;
    Ok(s)
}

/// The file of a registered library, by Learn's rule for versions: the same
/// one, or one with the same major and the largest minor version above. The
/// locale is the one asked for, its language, none, or (inferred) any.
fn registered(g: &[u8; 16], version: [u16; 2], lcid: u32) -> Result<Vector<u16>, u32> {
    let none = hr::TYPE_E_LIBNOTREGISTERED;
    let lib = Key::open(HKEY_CLASSES_ROOT, &library_key(g)?).ok_or(none)?;
    let mut best: Option<(u16, Vector<u16>)> = None;
    for name in (0..).map_while(|i| lib.child(i)) {
        let Some(dot) = name.iter().position(|&c| c == DOT) else { continue };
        let of = |s: &[u16]| from_hex(s).and_then(|n| u16::try_from(n).ok());
        let (Some(major), Some(minor)) = (of(&name[..dot]), of(&name[dot + 1..])) else { continue };
        let better = best.as_ref().is_none_or(|(b, _)| *b != version[1] && (minor > *b || minor == version[1]));
        if major == version[0] && minor >= version[1] && better {
            best = Some((minor, name));
        }
    }
    let version = Key::open(lib.0, &best.ok_or(none)?.1).ok_or(none)?;
    let file = |locale: &[u16]| {
        let locale = Key::open(version.0, locale)?;
        let of = |p: &str| Key::open(locale.0, &class::text(p).ok()?)?.value();
        of(PLATFORM).or_else(|| of(OTHER_PLATFORM))
    };
    for l in [lcid, lcid & 0x3FF, 0] {
        if let Some(f) = file(&hex(l)?) {
            return Ok(f);
        }
    }
    let mut any = (0..).map_while(|i| version.child(i)).filter(|n| from_hex(n).is_some());
    any.find_map(|n| file(&n)).ok_or(none)
}

/// `HRESULT LoadRegTypeLib(REFGUID rguid, WORD wVerMajor, WORD wVerMinor,
/// LCID lcid, ITypeLib **pptlib)`
pub extern "system" fn LoadRegTypeLib(guid: Ptr, major: u16, minor: u16, lcid: u32, out: Ptr) -> u32 {
    code((|| {
        let out = wanted(wide(out))?;
        if guid == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let guid = guest_common::object::read_guid(wide(guid));
        match from_registry(&guid, [major, minor], lcid)? {
            Got::Own(l) => l.interface(0).give(out),
            Got::Foreign(c) => c.give(out),
        }
        OK
    })())
}

fn is_standard(guid: &[u8; 16], version: [u16; 2]) -> bool {
    *guid == standard::GUID && version == standard::VERSION
}

fn from_registry(guid: &[u8; 16], version: [u16; 2], lcid: u32) -> Result<Got, u32> {
    match registered(guid, version, lcid) {
        Ok(path) => load(&path),
        Err(_) if is_standard(guid, version) => standard().map(Got::Own),
        Err(e) => Err(e),
    }
}

/// The library with a GUID, if it is one of our own.
pub fn own_registered(guid: &[u8; 16], version: [u16; 2], lcid: u32) -> Result<Shared<Lib>, u32> {
    match from_registry(guid, version, lcid)? {
        Got::Own(l) => Ok(l),
        Got::Foreign(_) => Err(hr::TYPE_E_UNSUPFORMAT),
    }
}

/// `HRESULT QueryPathOfRegTypeLib(REFGUID guid, USHORT wMaj, USHORT wMin,
/// LCID lcid, LPBSTR lpbstrPathName)`
pub extern "system" fn QueryPathOfRegTypeLib(guid: Ptr, major: u16, minor: u16, lcid: u32, out: Ptr) -> u32 {
    code((|| {
        let out = wanted(wide(out))?;
        if guid == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let guid = guest_common::object::read_guid(wide(guid));
        let version = [major, minor];
        let path = match registered(&guid, version, lcid) {
            // Where Windows has it, and what `LoadTypeLib` knows.
            Err(_) if is_standard(&guid, version) => {
                let mut p = filled(k::GetSystemDirectoryW)?.ok_or(hr::TYPE_E_LIBNOTREGISTERED)?;
                push(&mut p, BACKSLASH)?;
                append(&mut p, &class::text(standard::FILE)?)?;
                p
            }
            r => r?,
        };
        ptr::write_ptr(out, Bstr::new(&path)?.into_raw());
        OK
    })())
}

/// Where the entries of a library go: the machine's classes, or the user's.
fn below(root: u64) -> Result<(u64, Vector<u16>), u32> {
    if root == HKEY_CLASSES_ROOT { Ok((root, Vector::new_in(HEAP))) } else { Ok((root, class::text(USER_CLASSES)?)) }
}

/// The entries of a library, and of its interfaces that automation's proxies
/// can serve.
fn register(root: u64, lib: &Shared<Lib>, path: &[u16], help: Option<&[u16]>) -> Answer {
    let (root, prefix) = below(root)?;
    let access = |e: u32| if e == hr::E_OUTOFMEMORY { e } else { hr::TYPE_E_REGISTRYACCESS };
    let put = |key: &[&[u16]], name: Option<&str>, value: &[u16]| {
        let mut all = Vector::new_in(HEAP);
        append(&mut all, &prefix)?;
        key.iter().try_for_each(|k| append(&mut all, k))?;
        let name = name.map(|n| with_nul(&class::text(n)?)).transpose()?;
        set(root, &with_nul(&all)?, name.as_deref(), value).map_err(access)
    };
    let word = |s: &str| class::text(s);
    let (guid, version, lcid, flags, system, title) = lib.read(|l| {
        let title = l.doc.text.as_deref().or(l.name.as_deref()).unwrap_or(&[]);
        Ok::<_, u32>((l.guid, l.version, l.lcid, l.flags, l.system, copied(title)?))
    })?;
    let mut own = library_key(&guid)?;
    push(&mut own, BACKSLASH)?;
    let version = version_name(version)?;
    append(&mut own, &version)?;
    put(&[&own], None, &title)?;
    let platform = if system == WIN64 { "\\win64" } else { "\\win32" };
    put(&[&own, &[BACKSLASH], &hex(lcid)?, &word(platform)?], None, path)?;
    put(&[&own, &word("\\FLAGS")?], None, &decimal(flags & !HAS_DISK_IMAGE)?)?;
    let dir = help.map_or_else(|| folder(path), Ok)?;
    put(&[&own, &word("\\HELPDIR")?], None, dir)?;

    let count = lib.read(|l| l.types.len());
    for i in 0..count {
        let Some((iid, name, proxy)) = lib.read(|l| {
            let t = l.types.get(i)?;
            let served = t.flags & flag::OLEAUTOMATION != 0 && matches!(t.kind, kind::INTERFACE | kind::DISPATCH);
            let proxy = match t.kind {
                _ if served || t.dual() => PS_AUTOMATION,
                kind::DISPATCH => PS_DISPATCH,
                _ => return None,
            };
            Some((t.guid, copied(&t.name), proxy))
        }) else {
            continue;
        };
        let mut key = word("Interface\\")?;
        append(&mut key, &id(&iid)?)?;
        put(&[&key], None, &name?)?;
        put(&[&key, &word("\\ProxyStubClsid32")?], None, &id(&proxy)?)?;
        put(&[&key, &word("\\TypeLib")?], None, &id(&guid)?)?;
        put(&[&key, &word("\\TypeLib")?], Some("Version"), &version)?;
    }
    OK
}

fn register_given(root: u64, lib: Ptr, path: Ptr, help: Ptr) -> u32 {
    code((|| {
        if lib == 0 || path == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let lib = own_lib(wide(lib)).ok_or(hr::E_INVALIDARG)?;
        let help = (help != 0).then(|| text(wide(help))).transpose()?;
        register(root, &lib, &text(wide(path))?, help.as_deref())
    })())
}

/// `HRESULT RegisterTypeLib(ITypeLib *ptlib, LPCOLESTR szFullPath, LPCOLESTR
/// szHelpDir)`
pub extern "system" fn RegisterTypeLib(lib: Ptr, path: Ptr, help: Ptr) -> u32 {
    register_given(HKEY_CLASSES_ROOT, lib, path, help)
}

/// `HRESULT RegisterTypeLibForUser(ITypeLib *ptlib, OLECHAR *szFullPath,
/// OLECHAR *szHelpDir)`
pub extern "system" fn RegisterTypeLibForUser(lib: Ptr, path: Ptr, help: Ptr) -> u32 {
    register_given(HKEY_CURRENT_USER, lib, path, help)
}

/// Remove a key and all in it. One that is not there is no error.
fn remove(root: u64, key: &[u16]) -> Answer {
    const ERROR_FILE_NOT_FOUND: i32 = 2;
    match k::RegDeleteTreeW(root, with_nul(key)?.as_ptr() as u64) {
        ERROR_FILE_NOT_FOUND => OK,
        e => registry(e).map_err(|_| hr::TYPE_E_REGISTRYACCESS),
    }
}

/// What [`register`] made, for one version, locale and system; what is empty
/// then goes too.
fn unregister(root: u64, guid: &[u8; 16], version: [u16; 2], lcid: u32, system: u32) -> Answer {
    let none = hr::TYPE_E_REGISTRYACCESS;
    let platform = match system {
        s if s == WIN64.into() => "win64",
        1 => "win32",
        0 => "win16",
        _ => return Err(hr::E_INVALIDARG),
    };
    let (root, mut all) = below(root)?;
    append(&mut all, &library_key(guid)?)?;
    let lib = copied(&all)?;
    let whole = |a: &[u16], b: &[u16]| {
        let mut v = copied(a)?;
        push(&mut v, BACKSLASH)?;
        append(&mut v, b)?;
        Ok::<_, u32>(v)
    };
    let own = whole(&lib, &version_name(version)?)?;
    let locale = whole(&own, &hex(lcid)?)?;
    let file = whole(&locale, &class::text(platform)?)?;
    // The interfaces are in the library's file, which may be gone already.
    let path = Key::open(root, &file).ok_or(none)?.value();
    let interfaces = path.and_then(|p| load(&p).ok());
    remove(root, &file)?;
    let empty = |key: &[u16]| Key::open(root, key).is_none_or(|k| k.child(0).is_none());
    if empty(&locale) {
        remove(root, &locale)?;
    }
    let locales =
        Key::open(root, &own).map(|k| (0..).map_while(|i| k.child(i)).filter(|n| from_hex(n).is_some()).count());
    if locales.is_none_or(|n| n == 0) {
        remove(root, &own)?;
        if let Some(Got::Own(l)) = interfaces {
            forget_interfaces(root, &l, guid)?;
        }
    }
    if empty(&lib) {
        remove(root, &lib)?;
    }
    OK
}

/// The entries of the library's interfaces that name it.
fn forget_interfaces(root: u64, lib: &Shared<Lib>, guid: &[u8; 16]) -> Answer {
    let prefix = below(root)?.1;
    let of_library = id(guid)?;
    for i in 0..lib.read(|l| l.types.len()) {
        let what =
            lib.read(|l| l.types.get(i).filter(|t| matches!(t.kind, kind::INTERFACE | kind::DISPATCH)).map(|t| t.guid));
        let Some(iid) = what else { continue };
        let mut key = copied(&prefix)?;
        append(&mut key, &class::text("Interface\\")?)?;
        append(&mut key, &id(&iid)?)?;
        let mut names = copied(&key)?;
        append(&mut names, &class::text("\\TypeLib")?)?;
        let ours = Key::open(root, &names).and_then(|k| k.value()).is_some_and(|v| super::same(0, &v, &of_library));
        if ours {
            remove(root, &key)?;
        }
    }
    OK
}

fn unregister_given(root: u64, guid: Ptr, major: u16, minor: u16, lcid: u32, system: u32) -> u32 {
    code((|| {
        if guid == 0 {
            return Err(hr::E_INVALIDARG);
        }
        unregister(root, &guest_common::object::read_guid(wide(guid)), [major, minor], lcid, system)
    })())
}

/// `HRESULT UnRegisterTypeLib(REFGUID libID, WORD wVerMajor, WORD wVerMinor,
/// LCID lcid, SYSKIND syskind)`
pub extern "system" fn UnRegisterTypeLib(guid: Ptr, major: u16, minor: u16, lcid: u32, system: u32) -> u32 {
    unregister_given(HKEY_CLASSES_ROOT, guid, major, minor, lcid, system)
}

/// `HRESULT UnRegisterTypeLibForUser(REFGUID libID, WORD wMajorVerNum, WORD
/// wMinorVerNum, LCID lcid, SYSKIND syskind)`
pub extern "system" fn UnRegisterTypeLibForUser(guid: Ptr, major: u16, minor: u16, lcid: u32, system: u32) -> u32 {
    unregister_given(HKEY_CURRENT_USER, guid, major, minor, lcid, system)
}
