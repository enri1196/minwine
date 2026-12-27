//! What the registry says of file types, protocols and programs (D740 item 5,
//! M11, D1324): the `Assoc*` functions, and the `IQueryAssociations` object
//! with the same answers.
//!
//! `shell::assoc` has the rules. A query reads the class, the extension's own
//! key, the class's `BaseClass` and the `*` or `Folder` class, in that order
//! (inferred: Learn names the last three as fallbacks and no order). The
//! user's choices of the Settings program are not read: minwine has none.

use com::guid::{self, IID_IUNKNOWN};
use com::hr;
use guest_common::ptr::{self, GuestPtr};
use guest_common::{exports, exports_aw, field};
use nt_types::abi::Guid;
use nt_types::{Ptr, SPtr, wide, wide_s};
use shell::assoc::{self, Kind, Place};
use shell::text::Text;

use crate::base::{self, Wide, addr_of, g};
use crate::imports::{self as k, HeapBlock};
use crate::paths::at;
use crate::strings::task_string;

const HKEY_CLASSES_ROOT: u64 = 0xFFFF_FFFF_8000_0000;
const HKEY_LOCAL_MACHINE: u64 = 0xFFFF_FFFF_8000_0002;
const KEY_READ: u32 = 0x2_0019;
const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
/// `RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ` (expanded, as `RegGetValue` does).
const RRF_RT_SZ: u32 = 0x2 | 0x4;
/// `RRF_RT_ANY | RRF_NOEXPAND`.
const RRF_AS_IT_IS: u32 = 0xFFFF | 0x1000_0000;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_MORE_DATA: u32 = 234;
/// `HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED)`.
const NOT_SUPPORTED: u32 = 0x8007_0032;
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;

const CLSID_QUERYASSOCIATIONS: [u8; 16] =
    guid::of(0xa070_34fd, 0x6caa, 0x4954, [0xac, 0x3f, 0x97, 0xa2, 0x72, 0x16, 0xf9, 0x8a]);
const IID_IQUERYASSOCIATIONS: [u8; 16] =
    guid::of(0xc46c_a590, 0x3c3f, 0x11d2, [0xbe, 0xe6, 0x00, 0x00, 0xf8, 0x05, 0xca, 0x57]);

type Answer<T> = Result<T, u32>;

/// A piece of a registry path.
#[derive(Clone, Copy)]
enum P<'a> {
    A(&'a str),
    W(&'a [u16]),
}

/// The pieces in one, with a terminator.
fn join(parts: &[P]) -> Answer<Wide> {
    let mut path = base::empty();
    parts
        .iter()
        .try_for_each(|p| match p {
            P::A(s) => base::push(&mut path, s.encode_utf16()),
            P::W(s) => base::push(&mut path, s.iter().copied()),
        })
        .and_then(|()| base::push(&mut path, [0]))
        .ok_or(hr::E_OUTOFMEMORY)?;
    Ok(path)
}

/// The caller's string, NULL being `None`.
fn given(p: u64, wide: bool) -> Answer<Option<Wide>> {
    if p == 0 {
        return Ok(None);
    }
    base::text_of(p, wide).map(Some).ok_or(hr::E_OUTOFMEMORY)
}

/// A key below `root`, 0 when it is not there.
fn open(root: u64, path: &[P], sam: u32) -> Answer<u64> {
    let mut key: SPtr = 0;
    let r = k::RegOpenKeyExW(root, at(&join(path)?), 0, sam, addr_of(&mut key));
    Ok(if r == 0 { wide_s(key) } else { 0 })
}

/// The class `name`: of the machine alone when the flags leave out the user's
/// settings.
fn class(flags: u32, name: &[P]) -> Answer<u64> {
    if flags & (assoc::ASSOCF_NOUSERSETTINGS | assoc::ASSOCF_PER_MACHINE_ONLY) == 0 {
        return open(HKEY_CLASSES_ROOT, name, KEY_READ);
    }
    let machine = open(HKEY_LOCAL_MACHINE, &[P::A("Software\\Classes")], KEY_READ)?;
    if machine == 0 {
        return Ok(0);
    }
    let key = open(machine, name, KEY_READ);
    k::RegCloseKey(machine);
    key
}

/// A text value below `key`, without its terminator; the default one for an
/// empty name.
fn value(key: u64, sub: &[P], name: &[P]) -> Answer<Option<Wide>> {
    let (sub, name) = (join(sub)?, join(name)?);
    let mut size = 0u32;
    loop {
        // One unit more than asked for: a value may lack its terminator.
        let mut text = base::zeros::<u16>(size as usize / 2 + 1).ok_or(hr::E_OUTOFMEMORY)?;
        size = 2 * text.len() as u32;
        match k::RegGetValueW(key, at(&sub), at(&name), RRF_RT_SZ, 0, text.as_mut_ptr() as u64, addr_of(&mut size)) {
            0 => {
                text.truncate(g(at(&text), true).len());
                return Ok(Some(text));
            }
            ERROR_MORE_DATA => {}
            _ => return Ok(None),
        }
    }
}

/// A value with something in it.
fn filled(key: u64, sub: &[P], name: &[P]) -> Answer<Option<Wide>> {
    Ok(value(key, sub, name)?.filter(|v| !v.is_empty()))
}

/// The text itself, or the resource that `@file,-id` names.
fn direct(text: Wide) -> Answer<Wide> {
    const MOST: usize = 1024;
    if text.first() != Some(&0x40) {
        return Ok(text);
    }
    let mut from = text;
    base::push(&mut from, [0]).ok_or(hr::E_OUTOFMEMORY)?;
    let mut to = base::zeros::<u16>(MOST).ok_or(hr::E_OUTOFMEMORY)?;
    if k::SHLoadIndirectString(at(&from), to.as_mut_ptr() as u64, MOST as u32, 0) != hr::S_OK {
        return Err(assoc::NO_ASSOCIATION);
    }
    to.truncate(g(at(&to), true).len());
    Ok(to)
}

/// What `Init` finds: open keys, 0 for the ones that are not there, and the
/// name of the class. It is the holder's to close.
#[derive(Clone, Copy, Default)]
struct Found {
    class: u64,
    /// The extension's key, when it is not the class itself.
    ext: u64,
    base: u64,
    /// `*`, `Folder`.
    rest: u64,
    /// Heap text with its terminator, or 0.
    name: u64,
}

impl Found {
    /// As an object keeps it.
    fn words(self) -> [u64; 5] {
        [self.class, self.ext, self.base, self.rest, self.name]
    }

    fn of_words([class, ext, base, rest, name]: [u64; 5]) -> Found {
        Found { class, ext, base, rest, name }
    }

    fn close(self) {
        for key in [self.class, self.ext, self.base, self.rest] {
            if key != 0 {
                k::RegCloseKey(key);
            }
        }
        drop(HeapBlock::from_raw(self.name));
    }

    /// The keys that a query reads.
    fn keys(&self, flags: u32) -> impl Iterator<Item = u64> + use<> {
        let base = if flags & assoc::ASSOCF_IGNOREBASECLASS == 0 { self.base } else { 0 };
        [self.class, self.ext, base, self.rest].into_iter().filter(|&key| key != 0)
    }

    /// What the first key with an answer gives.
    fn first<T>(&self, flags: u32, ask: impl Fn(u64) -> Answer<Option<T>>) -> Answer<T> {
        for key in self.keys(flags) {
            if let Some(v) = ask(key)? {
                return Ok(v);
            }
        }
        Err(assoc::NO_ASSOCIATION)
    }

    fn named(&mut self, name: &[u16]) -> Answer<()> {
        let block = HeapBlock::from_units(name.iter().copied()).ok_or(hr::E_OUTOFMEMORY)?;
        self.name = block.into_raw();
        Ok(())
    }

    /// The keys of an association string, or of a key of the caller's.
    fn find(flags: u32, name: Option<&[u16]>, key: u64) -> Answer<Found> {
        let mut f = Found::default();
        let filled = f.fill(flags, name, key);
        if filled.is_err() {
            f.close();
        }
        filled.map(|()| f)
    }

    fn fill(&mut self, flags: u32, name: Option<&[u16]>, key: u64) -> Answer<()> {
        let Some(name) = name else {
            if key == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let mut own: SPtr = 0;
            let r = k::RegOpenKeyExW(key, 0, 0, KEY_READ, addr_of(&mut own));
            if r != 0 {
                return Err(hr::from_win32(r));
            }
            self.class = wide_s(own);
            return self.with_base(flags);
        };
        match assoc::kind(name, flags) {
            Kind::Extension => {
                let ext = class(flags, &[P::W(name)])?;
                let progid = if ext == 0 { None } else { filled(ext, &[], &[])? };
                match progid {
                    Some(progid) => {
                        self.ext = ext;
                        self.class = class(flags, &[P::W(&progid)])?;
                        self.named(&progid)?;
                    }
                    None => self.class = ext,
                }
                if self.class == 0 && flags & assoc::ASSOCF_INIT_IGNOREUNKNOWN == 0 {
                    self.class = class(flags, &[P::A("Unknown")])?;
                }
            }
            Kind::Clsid => {
                self.class = class(flags, &[P::A("CLSID\\"), P::W(name)])?;
                if self.class != 0
                    && flags & assoc::ASSOCF_INIT_NOREMAPCLSID == 0
                    && let Some(progid) = filled(self.class, &[P::A("ProgID")], &[])?
                {
                    let mapped = class(flags, &[P::W(&progid)])?;
                    if mapped != 0 {
                        k::RegCloseKey(self.class);
                        self.class = mapped;
                        self.named(&progid)?;
                    }
                }
            }
            Kind::Executable => self.class = class(flags, &[P::A("Applications\\"), P::W(assoc::file_name(name))])?,
            Kind::ProgId | Kind::Uri => {
                let name = if flags & assoc::ASSOCF_IS_FULL_URI != 0 { &name[..assoc::scheme(name)] } else { name };
                if !name.is_empty() {
                    self.class = class(flags, &[P::W(name)])?;
                    self.named(name)?;
                }
            }
        }
        for (flag, name) in [(assoc::ASSOCF_INIT_DEFAULTTOSTAR, "*"), (assoc::ASSOCF_INIT_DEFAULTTOFOLDER, "Folder")] {
            if flags & flag != 0 && self.rest == 0 {
                self.rest = class(flags, &[P::A(name)])?;
            }
        }
        if self.class == 0 && self.rest == 0 {
            return Err(assoc::NO_ASSOCIATION);
        }
        self.with_base(flags)
    }

    fn with_base(&mut self, flags: u32) -> Answer<()> {
        if self.class != 0
            && let Some(name) = filled(self.class, &[], &[P::A("BaseClass")])?
        {
            self.base = class(flags, &[P::W(&name)])?;
        }
        Ok(())
    }

    /// A value of `sub` below the verb: `extra`, or each key's default one.
    fn of_verb(&self, flags: u32, extra: Option<&[u16]>, sub: &str, name: &str) -> Answer<Wide> {
        self.first(flags, |key| match verb(key, extra)? {
            Some(v) => filled(key, &[P::A("shell\\"), P::W(&v), P::A("\\"), P::A(sub)], &[P::A(name)]),
            None => Ok(None),
        })
    }

    /// The program that the verb starts. A name without a folder is given
    /// with the one that `SearchPath` finds it in (inferred).
    fn program(&self, flags: u32, extra: Option<&[u16]>) -> Answer<Wide> {
        let command = self.of_verb(flags, extra, "command", "")?;
        let mut path = join(&[P::W(&command[assoc::program(&command, flags & assoc::ASSOCF_REMAPRUNDLL != 0)])])?;
        if path.len() == 1 {
            return Err(assoc::NO_ASSOCIATION);
        }
        if assoc::file_name(&path).len() == path.len() {
            const MOST: usize = 1024;
            let mut whole = base::zeros::<u16>(MOST).ok_or(hr::E_OUTOFMEMORY)?;
            let exe = join(&[P::A(".exe")])?;
            let n = k::SearchPathW(0, at(&path), at(&exe), MOST as u32, whole.as_mut_ptr() as u64, 0) as usize;
            if (1..MOST).contains(&n) {
                whole.truncate(n + 1);
                path = whole;
            }
        }
        // What a missing program answers is inferred.
        if flags & assoc::ASSOCF_VERIFY != 0 && k::GetFileAttributesW(at(&path)) == INVALID_FILE_ATTRIBUTES {
            return Err(hr::from_win32(ERROR_FILE_NOT_FOUND));
        }
        path.pop();
        Ok(path)
    }

    /// The `Applications` key of the verb's program.
    fn application(&self, flags: u32, extra: Option<&[u16]>) -> Answer<(Wide, u64)> {
        let program = self.program(flags, extra)?;
        let key = class(flags, &[P::A("Applications\\"), P::W(assoc::file_name(&program))])?;
        Ok((program, key))
    }

    /// Learn, "Application Registration": `FriendlyAppName`, else the version
    /// information's `FileDescription`, else the file's name.
    fn app_name(&self, flags: u32, extra: Option<&[u16]>) -> Answer<Wide> {
        let (program, key) = self.application(flags, extra)?;
        if key != 0 {
            let name = filled(key, &[], &[P::A("FriendlyAppName")]);
            k::RegCloseKey(key);
            if let Some(name) = name? {
                return direct(name);
            }
        }
        if let Some(name) = description(&program)? {
            return Ok(name);
        }
        let mut name = join(&[P::W(assoc::file_name(&program))])?;
        name.pop();
        Ok(name)
    }

    /// The string `what`, without a terminator.
    fn string(&self, flags: u32, what: u32, extra: Option<&[u16]>) -> Answer<Wide> {
        match assoc::place(what).ok_or(hr::E_INVALIDARG)? {
            Place::Command => {
                let command = self.of_verb(flags, extra, "command", "")?;
                if flags & assoc::ASSOCF_VERIFY != 0 {
                    self.program(flags, extra)?;
                }
                Ok(command)
            }
            Place::Executable => self.program(flags, extra),
            Place::AppName => self.app_name(flags, extra),
            Place::DocName => self.first(flags, |key| match filled(key, &[], &[P::A("FriendlyTypeName")])? {
                Some(name) => direct(name).map(Some),
                // The extension's own default value is the class's name.
                None if key == self.ext => Ok(None),
                None => filled(key, &[], &[]),
            }),
            Place::Value(name) => self.first(flags, |key| value(key, &[], &[P::A(name)])),
            Place::Subkey(sub) => self.first(flags, |key| filled(key, &[P::A(sub)], &[])),
            Place::ExtraValue(sub) => {
                self.first(flags, |key| value(key, &[P::A(sub)], &[P::W(extra.unwrap_or_default())]))
            }
            Place::ExtraSubkey(sub) => {
                let extra = extra.ok_or(hr::E_INVALIDARG)?;
                self.first(flags, |key| filled(key, &[P::A(sub), P::A("\\"), P::W(extra)], &[]))
            }
            Place::Verb(sub, name) => self.of_verb(flags, extra, sub, name),
            Place::Dde(sub) => self.dde(flags, extra, sub),
            Place::Name if self.name == 0 => Err(assoc::NO_ASSOCIATION),
            Place::Name => base::text_of(self.name, true).ok_or(hr::E_OUTOFMEMORY),
            Place::Unknown => Err(NOT_SUPPORTED),
        }
    }

    /// Learn, "How to Associate Verbs with DDE Commands": what stands for a
    /// subkey that is not there.
    fn dde(&self, flags: u32, extra: Option<&[u16]>, sub: &str) -> Answer<Wide> {
        let command = self.of_verb(flags, extra, "ddeexec", "")?;
        let own = match sub {
            "\\ifexec" => self.of_verb(flags, extra, "ddeexec\\ifexec", ""),
            "\\application" => self.of_verb(flags, extra, "ddeexec\\application", ""),
            "\\topic" => self.of_verb(flags, extra, "ddeexec\\topic", ""),
            _ => return Ok(command),
        };
        match (own, sub) {
            (Err(assoc::NO_ASSOCIATION), "\\ifexec") => Ok(command),
            (Err(assoc::NO_ASSOCIATION), "\\application") => self.of_verb(flags, extra, "command", ""),
            (Err(assoc::NO_ASSOCIATION), _) => {
                let mut topic = join(&[P::A("System")])?;
                topic.pop();
                Ok(topic)
            }
            (own, _) => own,
        }
    }

    /// The key `what` as one of the caller's own.
    fn key(&self, flags: u32, what: u32, extra: Option<&[u16]>) -> Answer<u64> {
        let (key, own) = match what {
            // ASSOCKEY_SHELLEXECCLASS: the key that has the verb.
            1 => match extra {
                Some(v) => (
                    self.first(flags, |key| {
                        let sub = open(key, &[P::A("shell\\"), P::W(v)], KEY_READ)?;
                        if sub == 0 {
                            return Ok(None);
                        }
                        k::RegCloseKey(sub);
                        Ok(Some(key))
                    })?,
                    false,
                ),
                None => (self.keys(flags).next().unwrap_or(0), false),
            },
            2 => (self.application(flags, extra)?.1, true),
            3 => (self.class, false),
            4 => (self.base, false),
            _ => return Err(hr::E_INVALIDARG),
        };
        if key == 0 {
            return Err(assoc::NO_ASSOCIATION);
        }
        let mut out: SPtr = 0;
        let r = k::RegOpenKeyExW(key, 0, 0, MAXIMUM_ALLOWED, addr_of(&mut out));
        if own {
            k::RegCloseKey(key);
        }
        if r == 0 { Ok(wide_s(out)) } else { Err(hr::from_win32(r)) }
    }

    /// A value's bytes: `ASSOCDATA_MSIDESCRIPTOR`, `_EDITFLAGS` and `_VALUE`.
    /// Learn describes no form for the others.
    fn data(&self, flags: u32, what: u32, extra: Option<&[u16]>, out: u64, size: u64) -> Answer<()> {
        let from = |key: u64, sub: &[P], name: &[P]| -> Answer<Option<()>> {
            let (sub, name) = (join(sub)?, join(name)?);
            match k::RegGetValueW(key, at(&sub), at(&name), RRF_AS_IT_IS, 0, out, size) {
                0 => Ok(Some(())),
                ERROR_FILE_NOT_FOUND => Ok(None),
                e => Err(hr::from_win32(e)),
            }
        };
        if out != 0 && size == 0 {
            return Err(hr::E_INVALIDARG);
        }
        match what {
            1 => self.first(flags, |key| match verb(key, extra)? {
                Some(v) => from(key, &[P::A("shell\\"), P::W(&v), P::A("\\command")], &[P::A("command")]),
                None => Ok(None),
            }),
            5 => self.first(flags, |key| from(key, &[], &[P::A("EditFlags")])),
            6 => self.first(flags, |key| from(key, &[], &[P::W(extra.unwrap_or_default())])),
            2..=4 => Err(NOT_SUPPORTED),
            _ => Err(hr::E_INVALIDARG),
        }
    }
}

/// `extra`, or the key's default verb: the one that `shell` names, else
/// `open`, else the first there is (Learn, `ShellExecuteEx`'s page).
fn verb(key: u64, extra: Option<&[u16]>) -> Answer<Option<Wide>> {
    let text = |t: &[u16]| {
        let mut v = base::empty();
        base::push(&mut v, t.iter().copied()).map(|()| Some(v)).ok_or(hr::E_OUTOFMEMORY)
    };
    if let Some(v) = extra {
        return text(v);
    }
    let named = filled(key, &[P::A("shell")], &[])?;
    if let Some(list) = named {
        return text(&list[..assoc::first_verb(&list)]);
    }
    let shell = open(key, &[P::A("shell")], KEY_READ)?;
    if shell == 0 {
        return Ok(None);
    }
    let mut name = [0u16; 256];
    let mut n = name.len() as u32;
    let opens = open(shell, &[P::A("open")], KEY_READ)?;
    if opens != 0 {
        k::RegCloseKey(opens);
        n = "open".encode_utf16().zip(&mut name).map(|(c, to)| *to = c).count() as u32;
    } else if k::RegEnumKeyExW(shell, 0, addr_of(&mut name), addr_of(&mut n), 0, 0, 0, 0) != 0 {
        n = 0;
    }
    k::RegCloseKey(shell);
    if n == 0 { Ok(None) } else { text(&name[..n as usize]) }
}

/// The `FileDescription` of a program's version information, in its first
/// language.
fn description(program: &[u16]) -> Answer<Option<Wide>> {
    let path = join(&[P::W(program)])?;
    let size = k::GetFileVersionInfoSizeW(at(&path), 0);
    if size == 0 {
        return Ok(None);
    }
    let block = base::zeros::<u8>(size as usize).ok_or(hr::E_OUTOFMEMORY)?;
    let block = block.as_ptr() as u64;
    if k::GetFileVersionInfoW(at(&path), 0, size, block) == 0 {
        return Ok(None);
    }
    let query = |sub: &Wide| {
        let (mut p, mut n): (Ptr, u32) = (0, 0);
        let ok = k::VerQueryValueW(block, at(sub), addr_of(&mut p), addr_of(&mut n)) != 0;
        (ok && p != 0 && n != 0).then_some((wide(p), n))
    };
    let translation = match query(&join(&[P::A("\\VarFileInfo\\Translation")])?) {
        Some((p, 4..)) => GuestPtr::<[u16; 2]>::new(p).read(),
        // US English in UTF-16.
        _ => [0x409, 0x4B0],
    };
    let mut digits = [0u16; 8];
    digits.iter_mut().enumerate().for_each(|(i, d)| {
        let v = translation[i / 4] >> (12 - 4 * (i % 4)) & 0xF;
        *d = u16::from(b"0123456789ABCDEF"[usize::from(v)]);
    });
    let sub = join(&[P::A("\\StringFileInfo\\"), P::W(&digits), P::A("\\FileDescription")])?;
    match query(&sub) {
        Some((p, _)) => Ok(Some(base::text_of(p, true).ok_or(hr::E_OUTOFMEMORY)?).filter(|t| !t.is_empty())),
        None => Ok(None),
    }
}

/// Give `text` to a buffer of `*pcch` characters. Without a buffer the answer
/// is `S_FALSE` and the size; one that is too small gets what fits, or with
/// `ASSOCF_NOTRUNCATE` nothing, `E_POINTER` and the size.
fn give(text: &[u16], flags: u32, out: u64, pcch: u64, wide: bool) -> u32 {
    let Some(need) = base::width(text, wide).map(|n| n + 1) else { return hr::E_OUTOFMEMORY };
    let have = ptr::read_u32(pcch) as usize;
    ptr::write_u32(pcch, need as u32);
    if out == 0 {
        return hr::S_FALSE;
    }
    if have == 0 || (have < need && flags & assoc::ASSOCF_NOTRUNCATE != 0) {
        return hr::E_POINTER;
    }
    match base::put(text, out, have, wide) {
        Some((n, _)) => {
            ptr::write_u32(pcch, n as u32 + 1);
            hr::S_OK
        }
        None => hr::E_OUTOFMEMORY,
    }
}

/// Ask the keys of a string or of `key`, which are closed after it.
fn ask<T>(
    flags: u32,
    name: u64,
    key: u64,
    extra: u64,
    wide: bool,
    f: impl FnOnce(&Found, Option<&[u16]>) -> Answer<T>,
) -> Answer<T> {
    let (name, extra) = (given(name, wide)?, given(extra, wide)?);
    let found = Found::find(flags, name.as_deref(), key)?;
    let r = f(&found, extra.as_deref());
    found.close();
    r
}

fn status(r: Answer<()>) -> u32 {
    r.err().unwrap_or(hr::S_OK)
}

exports_aw! {
    /// `HRESULT AssocQueryString(ASSOCF flags, ASSOCSTR str, LPCTSTR pszAssoc,
    /// LPCTSTR pszExtra, LPTSTR pszOut, DWORD *pcchOut)`.
    fn AssocQueryStringA/AssocQueryStringW(flags: u32, what: u32, name: Ptr, extra: Ptr, out: Ptr, pcch: Ptr; wide) -> u32 {
        if name == 0 || pcch == 0 {
            return hr::E_INVALIDARG;
        }
        ask(flags, name, 0, extra, wide, |f, extra| f.string(flags, what, extra))
            .map_or_else(|e| e, |text| give(&text, flags, out, pcch, wide))
    }

    /// `HRESULT AssocQueryStringByKey(ASSOCF flags, ASSOCSTR str, HKEY hkAssoc,
    /// LPCTSTR pszExtra, LPTSTR pszOut, DWORD *pcchOut)`.
    fn AssocQueryStringByKeyA/AssocQueryStringByKeyW(flags: u32, what: u32, key: SPtr, extra: Ptr, out: Ptr, pcch: Ptr; wide) -> u32 {
        if key == 0 || pcch == 0 {
            return hr::E_INVALIDARG;
        }
        ask(flags, 0, key, extra, wide, |f, extra| f.string(flags, what, extra))
            .map_or_else(|e| e, |text| give(&text, flags, out, pcch, wide))
    }

    /// `HRESULT AssocQueryKey(ASSOCF flags, ASSOCKEY key, LPCTSTR pszAssoc,
    /// LPCTSTR pszExtra, HKEY *phkeyOut)`: the caller closes the key.
    fn AssocQueryKeyA/AssocQueryKeyW(flags: u32, what: u32, name: Ptr, extra: Ptr, out: Ptr; wide) -> u32 {
        if out == 0 {
            return hr::E_INVALIDARG;
        }
        ptr::write_ptr(out, 0);
        if name == 0 {
            return hr::E_INVALIDARG;
        }
        ask(flags, name, 0, extra, wide, |f, extra| f.key(flags, what, extra))
            .map_or_else(|e| e, |key| { ptr::write_ptr(out, key); hr::S_OK })
    }
}

exports! {
    /// `BOOL AssocIsDangerous(LPCWSTR pszAssoc)`: `shell::assoc`'s list, the
    /// extensions registered with the class of one of it, and the classes
    /// with `FTA_AlwaysUnsafe`.
    fn AssocIsDangerous(name: Ptr) -> u32 {
        u32::from(name != 0 && given(name, true).ok().flatten().is_some_and(|name| dangerous(&name) == Ok(true)))
    }

    /// `HRESULT AssocGetPerceivedType(LPCWSTR pszExt, PERCEIVED *ptype,
    /// PERCEIVEDFLAG *pflag, LPWSTR *ppszType)`: the type that minwine knows,
    /// else the extension's `PerceivedType`. The name is in task memory
    /// (inferred), and an extension without a type fails as a missing file
    /// does (inferred).
    fn AssocGetPerceivedType(ext: Ptr, kind: Ptr, flag: Ptr, name: Ptr) -> u32 {
        const SOFTCODED: u32 = 1;
        const HARDCODED: u32 = 2;
        if name != 0 {
            ptr::write_ptr(name, 0);
        }
        if ext == 0 || kind == 0 || flag == 0 {
            return hr::E_INVALIDARG;
        }
        let perceived = || -> Answer<Option<(i32, u32, Wide)>> {
            let ext = given(ext, true)?.unwrap_or_else(base::empty);
            if let Some((kind, known)) = assoc::perceived_builtin(&ext) {
                let mut text = join(&[P::A(known)])?;
                text.pop();
                return Ok(Some((kind, HARDCODED, text)));
            }
            if ext.is_empty() {
                return Ok(None);
            }
            let text = filled(HKEY_CLASSES_ROOT, &[P::W(&ext)], &[P::A("PerceivedType")])?;
            Ok(text.map(|t| (assoc::perceived_name(&t), SOFTCODED, t)))
        };
        let (value, source, text) = match perceived() {
            Ok(Some(found)) => found,
            other => {
                ptr::write_u32(kind, assoc::UNSPECIFIED as u32);
                ptr::write_u32(flag, 0);
                return other.err().unwrap_or(hr::from_win32(ERROR_FILE_NOT_FOUND));
            }
        };
        ptr::write_u32(kind, value as u32);
        ptr::write_u32(flag, source);
        if name != 0 {
            let Some(text) = task_string(&text, true) else { return hr::E_OUTOFMEMORY };
            ptr::write_ptr(name, text);
        }
        hr::S_OK
    }
}

fn dangerous(name: &[u16]) -> Answer<bool> {
    if assoc::is_dangerous(name) || assoc::is_dangerous_class(name) {
        return Ok(true);
    }
    if name.is_empty() {
        return Ok(false);
    }
    // The class that an extension names need not be there.
    let own = if name[0] == 0x2E { filled(HKEY_CLASSES_ROOT, &[P::W(name)], &[])? } else { None };
    let class = own.as_deref().unwrap_or(name);
    if assoc::is_dangerous_class(class) {
        return Ok(true);
    }
    match Found::find(assoc::ASSOCF_INIT_IGNOREUNKNOWN, Some(name), 0) {
        Ok(found) => {
            let (mut flags, mut size) = (0u32, 4u32);
            let read = found.data(0, 5, None, addr_of(&mut flags), addr_of(&mut size));
            found.close();
            if read.is_ok() && flags & assoc::FTA_ALWAYS_UNSAFE != 0 {
                return Ok(true);
            }
        }
        Err(assoc::NO_ASSOCIATION) => {}
        Err(e) => return Err(e),
    }
    let class = join(&[P::W(class)])?;
    for ext in assoc::dangerous() {
        if let Some(mut of) = filled(HKEY_CLASSES_ROOT, &[P::A(ext)], &[])? {
            base::push(&mut of, [0]).ok_or(hr::E_OUTOFMEMORY)?;
            if k::StrCmpIW(at(&of), at(&class)) == 0 {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// `IQueryAssociationsVtbl` with the methods' types.
#[repr(C)]
struct Methods {
    query_interface: extern "system" fn(Ptr, Ptr, Ptr) -> u32,
    add_ref: extern "system" fn(Ptr) -> u32,
    release: extern "system" fn(Ptr) -> u32,
    init: extern "system" fn(Ptr, u32, Ptr, SPtr, SPtr) -> u32,
    get_string: extern "system" fn(Ptr, u32, u32, Ptr, Ptr, Ptr) -> u32,
    get_key: extern "system" fn(Ptr, u32, u32, Ptr, Ptr) -> u32,
    get_data: extern "system" fn(Ptr, u32, u32, Ptr, Ptr, Ptr) -> u32,
    get_enum: extern "system" fn(Ptr, u32, u32, Ptr, Ptr, Ptr) -> u32,
}

static VTBL: Methods = Methods { query_interface, add_ref, release, init, get_string, get_key, get_data, get_enum };

/// An `IQueryAssociations`: heap memory. The program holds its address, and
/// uses it from one thread at a time, as Learn has `Init` replace the keys.
#[repr(C)]
struct Query {
    /// The vtable, pointer-sized.
    vt: u64,
    refs: u32,
    _pad: u32,
    /// [`Found::words`].
    found: [u64; 5],
}

fn query(this: Ptr) -> GuestPtr<Query> {
    GuestPtr::new(wide(this))
}

extern "system" fn query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let (iid, out) = (wide(iid), wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    ptr::write_ptr(out, 0);
    if iid == 0 {
        return hr::E_INVALIDARG;
    }
    let iid = GuestPtr::<[u8; 16]>::new(iid).read();
    if iid != IID_IUNKNOWN && iid != IID_IQUERYASSOCIATIONS {
        return hr::E_NOINTERFACE;
    }
    add_ref(this);
    ptr::write_ptr(out, wide(this));
    hr::S_OK
}

extern "system" fn add_ref(this: Ptr) -> u32 {
    ptr::fetch_add_u32(field!(query(this), Query.refs).addr(), 1) + 1
}

extern "system" fn release(this: Ptr) -> u32 {
    let left = ptr::fetch_add_u32(field!(query(this), Query.refs).addr(), u32::MAX) - 1;
    if left == 0 {
        Found::of_words(field!(query(this), Query.found).read()).close();
        drop(HeapBlock::from_raw(wide(this)));
    }
    left
}

extern "system" fn init(this: Ptr, flags: u32, name: Ptr, key: SPtr, _window: SPtr) -> u32 {
    let at = field!(query(this), Query.found);
    let found = given(wide(name), true).and_then(|name| Found::find(flags, name.as_deref(), wide_s(key)));
    match found {
        Ok(new) => {
            Found::of_words(at.read()).close();
            at.write(new.words());
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// Ask the object's keys: before `Init` there are none.
fn of<T>(this: Ptr, extra: Ptr, f: impl FnOnce(&Found, Option<&[u16]>) -> Answer<T>) -> Answer<T> {
    let extra = given(wide(extra), true)?;
    f(&Found::of_words(field!(query(this), Query.found).read()), extra.as_deref())
}

extern "system" fn get_string(this: Ptr, flags: u32, what: u32, extra: Ptr, out: Ptr, pcch: Ptr) -> u32 {
    if pcch == 0 {
        return hr::E_INVALIDARG;
    }
    of(this, extra, |f, extra| f.string(flags, what, extra))
        .map_or_else(|e| e, |text| give(&text, flags, wide(out), wide(pcch), true))
}

extern "system" fn get_key(this: Ptr, flags: u32, what: u32, extra: Ptr, out: Ptr) -> u32 {
    let out = wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    ptr::write_ptr(out, 0);
    status(of(this, extra, |f, extra| f.key(flags, what, extra)).map(|key| ptr::write_ptr(out, key)))
}

extern "system" fn get_data(this: Ptr, flags: u32, what: u32, extra: Ptr, out: Ptr, size: Ptr) -> u32 {
    status(of(this, extra, |f, extra| f.data(flags, what, extra, wide(out), wide(size))))
}

/// "This method is not implemented" (Learn).
extern "system" fn get_enum(_this: Ptr, _flags: u32, _what: u32, _extra: Ptr, _iid: Ptr, out: Ptr) -> u32 {
    if out != 0 {
        ptr::write_ptr(wide(out), 0);
    }
    hr::E_NOTIMPL
}

/// `HRESULT AssocCreate(CLSID clsid, REFIID riid, LPVOID *ppv)`: the class
/// comes by value. One other than `CLSID_QueryAssociations` is not there
/// (inferred error).
#[unsafe(no_mangle)]
pub extern "system" fn AssocCreate(class: Guid, iid: Ptr, out: Ptr) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    ptr::write_ptr(wide(out), 0);
    if class.to_bytes() != CLSID_QUERYASSOCIATIONS {
        return hr::CLASS_E_CLASSNOTAVAILABLE;
    }
    let Some(block) = HeapBlock::new_zeroed(size_of::<Query>() as u64) else { return hr::E_OUTOFMEMORY };
    let this = block.into_raw();
    let p = GuestPtr::<Query>::new(this);
    field!(p, Query.vt).write(&VTBL as *const Methods as u64);
    field!(p, Query.refs).write(1);
    let r = query_interface(nt_types::narrow(this), iid, out);
    release(nt_types::narrow(this));
    r
}
