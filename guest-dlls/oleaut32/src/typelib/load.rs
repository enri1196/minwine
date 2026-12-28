//! Libraries from files, from the resources of DLLs and through monikers, and
//! their entries in the registry (D1321).

use core::sync::atomic::Ordering;

use automation::typelib::layout::{Known, adapt};
use automation::typelib::{Pick, WIN64, flag, kind, msft, standard};
use com::guid::{self, ole};
use com::hr;
use guest_common::com::{BStr, Com, Guid, ITypeLib, Identified, guid_at, received};
use guest_common::object::{Answer, OK, Shared, Weak, code};
use guest_common::ptr::{GuestPtr, GuestSlice, start_of, start_of_mut};
use guest_common::sync::SpinLock;
use nt_types::Ptr;

use super::{Lib, Library, Page, Sizes, lib_com, own_lib, same_file, text, there, wanted};
use crate::base::{HEAP, Vector, append, copied, copied_in, push, text_len, with_nul};
use crate::bstr::Bstr;
use crate::class;
use crate::handle::{HKey, Loaded as Module};
use crate::imports::{self as k, RwLock};
use crate::late::ole32;
use crate::system::{self, File, Key, set};

const BACKSLASH: u16 = b'\\' as u16;
const DOT: u16 = b'.' as u16;

// ------------------------------------------------------------ those that are loaded

/// A library that was read, as long as somebody has it; or one that is being
/// made and has a [`number`].
struct Loaded {
    id: u32,
    path: Vector<u16>,
    /// `None` for one that only has a number: it is not found by what it says.
    guid: Option<Guid>,
    version: [u16; 2],
    /// One file is as many libraries as there are of these.
    sizes: Sizes,
    lib: Weak<Lib>,
}

struct List {
    last: u32,
    all: Option<Vector<Loaded>>,
}

impl List {
    /// The library that a condition finds. A reference is only taken for the one
    /// that fits: the last release of another would come back here.
    fn find(&self, is: impl Fn(&Loaded) -> bool) -> Option<Shared<Lib>> {
        self.all.iter().flatten().find_map(|e| if is(e) { e.lib.get() } else { None })
    }

    /// Put `lib`, which is in no list yet, in this one: its number.
    fn add(&mut self, lib: &Shared<Lib>, mut e: Loaded) -> Result<u32, u32> {
        e.id = self.last + 1;
        e.lib.set(lib);
        push(self.all.get_or_insert_with(|| Vector::new_in(HEAP)), e)?;
        self.last += 1;
        lib.listed.store(self.last, Ordering::Relaxed);
        Ok(self.last)
    }
}

/// No other lock of this DLL's is taken while it is held.
static LOADED: RwLock<List> = RwLock::new(List { last: 0, all: None });
/// By their [`Sizes`].
static STANDARD: SpinLock<[Option<Shared<Lib>>; 3]> = SpinLock::new([const { None }; 3]);

/// The number of a library, by which [`listed`] finds it while it is there.
pub fn number(lib: &Shared<Lib>) -> Result<u32, u32> {
    let mut loaded = LOADED.write();
    match lib.listed.load(Ordering::Relaxed) {
        0 => {
            let path = Vector::new_in(HEAP);
            loaded.add(lib, Loaded { id: 0, path, guid: None, version: [0; 2], sizes: Sizes::HERE, lib: Weak::new() })
        }
        n => Ok(n),
    }
}

pub fn listed(id: u32) -> Option<Shared<Lib>> {
    LOADED.read().find(|e| e.id == id)
}

/// A library's last reference is gone.
pub fn forget(lib: &Lib) {
    let id = lib.listed.load(Ordering::Relaxed);
    if id != 0
        && let Some(all) = &mut LOADED.write().all
        && let Some(i) = all.iter().position(|e| e.id == id)
    {
        all.swap_remove(i);
    }
}

/// The library that is not in a file: "stdole".
pub fn standard(sizes: Sizes) -> Result<Shared<Lib>, u32> {
    let at = sizes as usize;
    if let Some(l) = STANDARD.with(|s| s[at].clone()) {
        return Ok(l);
    }
    // Windows' file is one for 32-bit systems.
    let system = if sizes == Sizes::Wide { WIN64 } else { WIN32 };
    let new = Lib::fixed(standard::library(&HEAP, system)?, Vector::new_in(HEAP), sizes)?;
    // Another thread may have been first; the new one is dropped outside.
    Ok(STANDARD.with(|s| s[at].get_or_insert_with(|| new.clone()).clone()))
}

// ------------------------------------------------------------ files

/// Call a function that fills a buffer of so many units and says how many it
/// has or needs.
fn filled(f: impl Fn(GuestPtr<u16>, u32) -> u32) -> Result<Option<Vector<u16>>, u32> {
    let mut v = Vector::new_in(HEAP);
    let mut size = 260;
    loop {
        v.clear();
        v.try_reserve_exact(size as usize).map_err(|_| hr::E_OUTOFMEMORY)?;
        v.resize(size as usize, 0u16);
        match f(start_of_mut(&mut v), size) {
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
    filled(|b, n| k::GetFullPathNameW(start_of(&name), n, b, GuestPtr::null()))?.ok_or(hr::E_INVALIDARG)
}

fn exists(path: &[u16]) -> Result<bool, u32> {
    const NONE: u32 = u32::MAX;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    let a = k::GetFileAttributesW(start_of(&with_nul(path)?));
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
    filled(|b, n| k::SearchPathW(GuestPtr::null(), start_of(&name), GuestPtr::null(), n, b, GuestPtr::null()))
}

/// What is in the file; `None` for a program, whose library is a resource. It is
/// looked at and read as one file: another may have its name a moment later.
fn read_file(path: &[u16]) -> Result<Option<Vector<u8>>, u32> {
    const SIGNATURE: &[u8] = b"MZ";
    let f = File::existing(path).ok_or(hr::TYPE_E_CANTLOADLIBRARY)?;
    let size = f.size().ok_or(hr::TYPE_E_INVDATAREAD)?;
    let size = u32::try_from(size).map_err(|_| hr::TYPE_E_SIZETOOBIG)? as usize;
    let read = |n| f.read(n).map_err(|_| hr::TYPE_E_INVDATAREAD);
    let mut b = read(size.min(SIGNATURE.len()))?;
    if b == *SIGNATURE {
        return Ok(None);
    }
    let rest = read(size - b.len())?;
    append(&mut b, &rest)?;
    Ok(Some(b))
}

pub fn write_file(path: &[u16], b: &[u8]) -> Answer {
    const FILE_SHARE_READ: u32 = 1;
    File::new(path, FILE_SHARE_READ).ok_or(hr::TYPE_E_IOERROR)?.write(b).map_err(|_| hr::TYPE_E_IOERROR)?;
    OK
}

/// A type library resource of the DLL or program; the first one without a
/// number (Learn; that it has number 1 is how compilers write it).
fn resource(path: &[u16], id: Option<u16>) -> Result<Vector<u8>, u32> {
    const AS_DATA: u32 = 0x2 | 0x20;
    static KIND: [u16; 8] = crate::late::units("TYPELIB");
    let module = Module::new(path, AS_DATA)?.ok_or(hr::TYPE_E_CANTLOADLIBRARY)?;
    let r = k::FindResourceW(module.get(), GuestPtr::new(id.unwrap_or(1).into()), start_of(&KIND));
    let n = if r.is_null() { 0 } else { k::SizeofResource(module.get(), r) };
    let p = if n == 0 { GuestPtr::null() } else { k::LockResource(k::LoadResource(module.get(), r)) };
    if p.is_null() {
        return Err(hr::TYPE_E_CANTLOADLIBRARY);
    }
    copied_in(GuestSlice::new(p, n as usize))
}

/// `LIBFLAG_FHASDISKIMAGE`: "The type library exists in a persisted form on
/// disk."
const HAS_DISK_IMAGE: u16 = 8;
/// `SYSKIND`s.
const WIN16: u8 = 0;
const WIN32: u8 = 1;

/// The library in `b`, with those sizes. One for 16-bit systems is taken for one
/// for 32-bit ones (D27).
fn parse(b: &[u8], sizes: Sizes) -> Result<Library, u32> {
    let mut l = msft::read(&HEAP, &Page, b)?;
    l.flags |= HAS_DISK_IMAGE;
    if l.system == WIN16 {
        l.system = WIN32;
    }
    let word = sizes.word(&l);
    if l.pointer() != word {
        let mut known = Vector::new_in(HEAP);
        for i in &l.imports {
            push(&mut known, imported_size(i.library, i.kind, i.pick, sizes, word)?)?;
        }
        adapt(&HEAP, &mut l, if word == 8 { WIN64 } else { WIN32 }, &known)?;
    }
    Ok(l)
}

/// What is known of a value of an imported type with those sizes, without its
/// library: that of a record in another file than the standard library's is not
/// looked for, as files can import each other.
fn imported_size(library: Guid, k: u8, pick: Pick, sizes: Sizes, word: u32) -> Result<Known<'static>, u32> {
    let sized = |size, align| Ok(Known { size, align, ..Known::default() });
    match k {
        kind::ENUM => sized(4, 4),
        kind::INTERFACE | kind::DISPATCH | kind::COCLASS => sized(word, word as u16),
        _ if library == standard::GUID => {
            standard(sizes)?.read(|l| match standard::find(l, pick).map(|i| &l.types[i]) {
                Some(t) => sized(t.size, t.align),
                None => sized(0, 0),
            })
        }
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
fn foreign(name: &[u16]) -> Result<Com<ITypeLib>, u32> {
    const NONE: u32 = hr::TYPE_E_CANTLOADLIBRARY;
    let name = with_nul(name)?;
    let context = received(|out| ole32::CreateBindCtx(0, out).unwrap_or(NONE))?;
    let mut eaten = 0u32;
    let moniker = received(|out| {
        ole32::MkParseDisplayName(context.ptr(), start_of(&name), GuestPtr::of(&mut eaten), out).unwrap_or(NONE)
    })?;
    received(|out| moniker.ptr().bind_to_object(context.ptr(), GuestPtr::null(), guid_at(&ITypeLib::IID), out.cast()))
}

/// A library that was found: one that this DLL reads, or what a moniker names.
enum Got {
    Own(Shared<Lib>),
    Foreign(Com<ITypeLib>),
}

impl Got {
    fn into_com(self) -> Com<ITypeLib> {
        match self {
            Got::Own(l) => lib_com(l),
            Got::Foreign(c) => c,
        }
    }
}

fn load(name: &[u16], sizes: Sizes) -> Result<Got, u32> {
    match own(name, sizes)? {
        Some(l) => Ok(Got::Own(l)),
        None => foreign(name).map(Got::Foreign).map_err(|_| hr::TYPE_E_CANTLOADLIBRARY),
    }
}

/// The library in the file of that name; `None` when there is none that is a
/// library.
fn own(name: &[u16], sizes: Sizes) -> Result<Option<Shared<Lib>>, u32> {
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
        let known = same_file(&name[from..], &class::text(standard::FILE)?);
        return known.then(|| standard(sizes)).transpose();
    };
    let mut key = copied(&path)?;
    if let Some(n) = number {
        push(&mut key, BACKSLASH)?;
        append(&mut key, &decimal(n)?)?;
    }
    if let Some(l) = LOADED.read().find(|e| e.sizes == sizes && same_file(&e.path, &key)) {
        return Ok(Some(l));
    }
    let bytes = match read_file(&path)? {
        None => resource(&path, number)?,
        Some(b) if msft::is_library(&b) => b,
        Some(_) => return Ok(None),
    };
    let l = parse(&bytes, sizes)?;
    let (guid, version) = (Some(l.guid), l.version);
    let entry = Loaded { id: 0, path: copied(&key)?, guid, version, sizes, lib: Weak::new() };
    let lib = Lib::fixed(l, key, sizes)?;
    // Another thread may have been first: two would be two libraries. The new one
    // goes after the lock.
    let mut loaded = LOADED.write();
    if let Some(l) = loaded.find(|e| e.sizes == sizes && same_file(&e.path, &entry.path)) {
        return Ok(Some(l));
    }
    loaded.add(&lib, entry)?;
    drop(loaded);
    Ok(Some(lib))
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

/// The library that an import of a library in `from` names. No moniker is asked:
/// only this DLL's own can be it. That it has the sizes of the one that names it is
/// inferred.
pub fn imported(
    guid: &Guid,
    version: [u16; 2],
    lcid: u32,
    file: &[u16],
    from: &[u16],
    sizes: Sizes,
) -> Result<Shared<Lib>, u32> {
    if *guid == standard::GUID {
        return standard(sizes);
    }
    if let Some(l) = LOADED.read().find(|e| e.sizes == sizes && e.guid == Some(*guid) && e.version == version) {
        return Ok(l);
    }
    let own = |name: &[u16]| {
        let l = own(name, sizes)?.filter(|l| l.read(|l| l.guid == *guid));
        l.ok_or(hr::TYPE_E_CANTLOADLIBRARY)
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
pub extern "system" fn LoadTypeLibEx(file: GuestPtr<u16>, how: u32, out: GuestPtr<GuestPtr<ITypeLib>>) -> u32 {
    const REGKIND_DEFAULT: u32 = 0;
    const REGKIND_REGISTER: u32 = 1;
    const REGKIND_NONE: u32 = 2;
    const LOAD_TLB_AS_32BIT: u32 = 0x20;
    const LOAD_TLB_AS_64BIT: u32 = 0x40;
    const AS_THE_FILE: u32 = LOAD_TLB_AS_32BIT | LOAD_TLB_AS_64BIT;
    code((|| {
        wanted(out)?;
        let sizes = match how & AS_THE_FILE {
            0 => Sizes::HERE,
            LOAD_TLB_AS_32BIT => Sizes::Narrow,
            LOAD_TLB_AS_64BIT => Sizes::Wide,
            _ => Sizes::File,
        };
        let how = how & !AS_THE_FILE;
        if how > REGKIND_NONE {
            return Err(hr::E_INVALIDARG);
        }
        let name = text(file)?;
        let got = load(&name, sizes)?;
        if let Got::Own(l) = &got
            && (how == REGKIND_REGISTER || how == REGKIND_DEFAULT && !has_path(&name))
            // The standard library has no file to name.
            && !l.path().is_empty()
        {
            let r = register(HKey::CLASSES_ROOT, l, l.path(), None);
            if how == REGKIND_REGISTER {
                r?;
            }
        }
        got.into_com().give(out);
        OK
    })())
}

/// `HRESULT LoadTypeLib(LPCOLESTR szFile, ITypeLib **pptlib)`
pub extern "system" fn LoadTypeLib(file: GuestPtr<u16>, out: GuestPtr<GuestPtr<ITypeLib>>) -> u32 {
    LoadTypeLibEx(file, 0, out)
}

// ------------------------------------------------------------ the registry

const PLATFORM: &str = if size_of::<Ptr>() == 8 { "win64" } else { "win32" };
const OTHER_PLATFORM: &str = if size_of::<Ptr>() == 8 { "win32" } else { "win64" };
/// The proxies of dispinterfaces and of automation's own interfaces.
const PS_DISPATCH: Guid = ole(0x0002_0420);
const PS_AUTOMATION: Guid = ole(0x0002_0424);
/// The classes in `HKEY_CURRENT_USER`.
const USER_CLASSES: &str = "Software\\Classes\\";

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

fn id(g: &Guid) -> Result<Vector<u16>, u32> {
    copied(&guid::format(g)[..guid::TEXT_UNITS - 1])
}

/// `TypeLib\{guid}`, without a NUL.
fn library_key(g: &Guid) -> Result<Vector<u16>, u32> {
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
/// locale is the one asked for, its language or none, and no other (native run D28).
/// FFFF.FFFF is any version; that it is the largest is inferred.
fn registered(g: &Guid, version: [u16; 2], lcid: u32) -> Result<Vector<u16>, u32> {
    let none = hr::TYPE_E_LIBNOTREGISTERED;
    let lib = Key::open(HKey::CLASSES_ROOT, &library_key(g)?).ok_or(none)?;
    let any = version == [u16::MAX; 2];
    let mut best: Option<([u16; 2], Vector<u16>)> = None;
    for name in (0..).map_while(|i| lib.child(i)) {
        let Some(dot) = name.iter().position(|&c| c == DOT) else { continue };
        let of = |s: &[u16]| from_hex(s).and_then(|n| u16::try_from(n).ok());
        let (Some(major), Some(minor)) = (of(&name[..dot]), of(&name[dot + 1..])) else { continue };
        let found = [major, minor];
        let fits = any || major == version[0] && minor >= version[1];
        let better = |(b, _): &([u16; 2], _)| *b != version && (found > *b || found == version);
        if fits && best.as_ref().is_none_or(better) {
            best = Some((found, name));
        }
    }
    let version = Key::open(lib.handle(), &best.ok_or(none)?.1).ok_or(none)?;
    let file = |locale: &[u16]| {
        let locale = Key::open(version.handle(), locale)?;
        let of = |p: &str| Key::open(locale.handle(), &class::text(p).ok()?)?.value();
        of(PLATFORM).or_else(|| of(OTHER_PLATFORM))
    };
    for l in [lcid, lcid & 0x3FF, 0] {
        if let Some(f) = file(&hex(l)?) {
            return Ok(f);
        }
    }
    Err(none)
}

/// `HRESULT LoadRegTypeLib(REFGUID rguid, WORD wVerMajor, WORD wVerMinor,
/// LCID lcid, ITypeLib **pptlib)`
pub extern "system" fn LoadRegTypeLib(
    guid: GuestPtr<Guid>,
    major: u16,
    minor: u16,
    lcid: u32,
    out: GuestPtr<GuestPtr<ITypeLib>>,
) -> u32 {
    code((|| {
        wanted(out)?;
        let guid = there(guid)?.read();
        from_registry(&guid, [major, minor], lcid)?.into_com().give(out);
        OK
    })())
}

fn is_standard(guid: &Guid, version: [u16; 2]) -> bool {
    *guid == standard::GUID && version == standard::VERSION
}

fn from_registry(guid: &Guid, version: [u16; 2], lcid: u32) -> Result<Got, u32> {
    match registered(guid, version, lcid) {
        Ok(path) => load(&path, Sizes::HERE),
        Err(_) if is_standard(guid, version) => standard(Sizes::HERE).map(Got::Own),
        Err(e) => Err(e),
    }
}

/// The library with a GUID, if it is one of our own.
pub fn own_registered(guid: &Guid, version: [u16; 2], lcid: u32) -> Result<Shared<Lib>, u32> {
    match from_registry(guid, version, lcid)? {
        Got::Own(l) => Ok(l),
        Got::Foreign(_) => Err(hr::TYPE_E_UNSUPFORMAT),
    }
}

/// `HRESULT QueryPathOfRegTypeLib(REFGUID guid, USHORT wMaj, USHORT wMin,
/// LCID lcid, LPBSTR lpbstrPathName)`
pub extern "system" fn QueryPathOfRegTypeLib(
    guid: GuestPtr<Guid>,
    major: u16,
    minor: u16,
    lcid: u32,
    out: GuestPtr<GuestPtr<BStr>>,
) -> u32 {
    code((|| {
        wanted(out)?;
        let guid = there(guid)?.read();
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
        Bstr::new(&path)?.give(out);
        OK
    })())
}

/// Where the entries of a library go: the machine's classes, or the user's.
fn below(root: HKey) -> Result<(HKey, Vector<u16>), u32> {
    if root == HKey::CLASSES_ROOT { Ok((root, Vector::new_in(HEAP))) } else { Ok((root, class::text(USER_CLASSES)?)) }
}

/// The entries of a library, and of its interfaces that automation's proxies
/// can serve.
fn register(root: HKey, lib: &Shared<Lib>, path: &[u16], help: Option<&[u16]>) -> Answer {
    let (root, prefix) = below(root)?;
    let access = |e: u32| if e == hr::E_OUTOFMEMORY { e } else { hr::TYPE_E_REGISTRYACCESS };
    let put = |key: &[&[u16]], name: Option<&str>, value: &[u16]| {
        let mut all = Vector::new_in(HEAP);
        append(&mut all, &prefix)?;
        key.iter().try_for_each(|k| append(&mut all, k))?;
        let name = name.map(class::text).transpose()?;
        set(root, &all, name.as_deref(), value).map_err(access)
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

    let interfaces = lib.read(|l| {
        let mut all = Vector::new_in(HEAP);
        for t in &l.types {
            let served = t.flags & flag::OLEAUTOMATION != 0 && matches!(t.kind, kind::INTERFACE | kind::DISPATCH);
            let proxy = match t.kind {
                _ if served || t.dual() => PS_AUTOMATION,
                kind::DISPATCH => PS_DISPATCH,
                _ => continue,
            };
            push(&mut all, (t.guid, copied(&t.name)?, proxy))?;
        }
        Ok::<_, u32>(all)
    })?;
    for (iid, name, proxy) in &interfaces {
        let mut key = word("Interface\\")?;
        append(&mut key, &id(iid)?)?;
        put(&[&key], None, name)?;
        put(&[&key, &word("\\ProxyStubClsid32")?], None, &id(proxy)?)?;
        put(&[&key, &word("\\TypeLib")?], None, &id(&guid)?)?;
        put(&[&key, &word("\\TypeLib")?], Some("Version"), &version)?;
    }
    OK
}

fn register_given(root: HKey, lib: GuestPtr<ITypeLib>, path: GuestPtr<u16>, help: GuestPtr<u16>) -> u32 {
    code((|| {
        there(lib)?;
        text_len(there(path)?);
        if !help.is_null() {
            text_len(help);
        }
        let lib = own_lib(lib).ok_or(hr::E_INVALIDARG)?;
        let help = if help.is_null() { None } else { Some(text(help)?) };
        register(root, &lib, &text(path)?, help.as_deref())
    })())
}

/// `HRESULT RegisterTypeLib(ITypeLib *ptlib, LPCOLESTR szFullPath, LPCOLESTR
/// szHelpDir)`
pub extern "system" fn RegisterTypeLib(lib: GuestPtr<ITypeLib>, path: GuestPtr<u16>, help: GuestPtr<u16>) -> u32 {
    register_given(HKey::CLASSES_ROOT, lib, path, help)
}

/// `HRESULT RegisterTypeLibForUser(ITypeLib *ptlib, OLECHAR *szFullPath,
/// OLECHAR *szHelpDir)`
pub extern "system" fn RegisterTypeLibForUser(
    lib: GuestPtr<ITypeLib>,
    path: GuestPtr<u16>,
    help: GuestPtr<u16>,
) -> u32 {
    register_given(HKey::CURRENT_USER, lib, path, help)
}

/// Remove a key and all in it.
fn remove(root: HKey, key: &[u16]) -> Result<(), u32> {
    system::remove(root, key).map_err(|_| hr::TYPE_E_REGISTRYACCESS)
}

/// What [`register`] made, for one version, locale and system; what is empty
/// then goes too.
fn unregister(root: HKey, guid: &Guid, version: [u16; 2], lcid: u32, system: u32) -> Answer {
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
    let interfaces = path.and_then(|p| self::own(&p, Sizes::HERE).ok().flatten());
    remove(root, &file)?;
    let empty = |key: &[u16]| Key::open(root, key).is_none_or(|k| k.child(0).is_none());
    if empty(&locale) {
        remove(root, &locale)?;
    }
    let locales =
        Key::open(root, &own).map(|k| (0..).map_while(|i| k.child(i)).filter(|n| from_hex(n).is_some()).count());
    if locales.is_none_or(|n| n == 0) {
        remove(root, &own)?;
        if let Some(l) = interfaces {
            forget_interfaces(root, &l, guid)?;
        }
    }
    if empty(&lib) {
        remove(root, &lib)?;
    }
    OK
}

/// The entries of the library's interfaces that name it.
fn forget_interfaces(root: HKey, lib: &Shared<Lib>, guid: &Guid) -> Answer {
    let prefix = below(root)?.1;
    let of_library = id(guid)?;
    let interfaces = lib.read(|l| {
        let mut all = Vector::new_in(HEAP);
        let types = l.types.iter().filter(|t| matches!(t.kind, kind::INTERFACE | kind::DISPATCH));
        types.map(|t| t.guid).try_for_each(|g| push(&mut all, g))?;
        Ok::<_, u32>(all)
    })?;
    for iid in &interfaces {
        let mut key = copied(&prefix)?;
        append(&mut key, &class::text("Interface\\")?)?;
        append(&mut key, &id(iid)?)?;
        let mut names = copied(&key)?;
        append(&mut names, &class::text("\\TypeLib")?)?;
        if Key::open(root, &names).and_then(|k| k.value()).is_some_and(|v| same_file(&v, &of_library)) {
            remove(root, &key)?;
        }
    }
    OK
}

fn unregister_given(root: HKey, guid: GuestPtr<Guid>, major: u16, minor: u16, lcid: u32, system: u32) -> u32 {
    code((|| unregister(root, &there(guid)?.read(), [major, minor], lcid, system))())
}

/// `HRESULT UnRegisterTypeLib(REFGUID libID, WORD wVerMajor, WORD wVerMinor,
/// LCID lcid, SYSKIND syskind)`
pub extern "system" fn UnRegisterTypeLib(guid: GuestPtr<Guid>, major: u16, minor: u16, lcid: u32, system: u32) -> u32 {
    unregister_given(HKey::CLASSES_ROOT, guid, major, minor, lcid, system)
}

/// `HRESULT UnRegisterTypeLibForUser(REFGUID libID, WORD wMajorVerNum, WORD
/// wMinorVerNum, LCID lcid, SYSKIND syskind)`
pub extern "system" fn UnRegisterTypeLibForUser(
    guid: GuestPtr<Guid>,
    major: u16,
    minor: u16,
    lcid: u32,
    system: u32,
) -> u32 {
    unregister_given(HKey::CURRENT_USER, guid, major, minor, lcid, system)
}
