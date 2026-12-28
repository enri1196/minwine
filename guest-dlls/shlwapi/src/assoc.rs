//! What the registry says of file types, protocols and programs (D740 item 5, M11,
//! D1324, D1467): the `Assoc*` functions, and the `IQueryAssociations` object with the
//! same answers.
//!
//! `shell::assoc` has the rules, which the runs C43 and C45 of the typing work show. The
//! user's choices of the Settings program are not read: minwine has none.

use com::guid;
use com::hr;
use guest_common::com::{Com, Guid, IQueryAssociations, IUnknown};
use guest_common::object::{OK, Shared, create};
use guest_common::{class, implement};
use shell::assoc::{self, Datum, Named, Perceived, Place};

use crate::handle::{HKey, Hwnd, RegKey, Win32};
use crate::imports::{self as k, CoTaskBlock, ProcessHeap, RwLock};
use crate::ptr::{GuestPtr, GuestSlice, give, give_object, keeping, start_of_mut, wide_str};
use crate::text::{Case, NoMemory, Text, Unit, copied, letter, optional, put, task_text, zeros};
use crate::widths;

const CLSID_QUERYASSOCIATIONS: Guid =
    guid::of(0xa070_34fd, 0x6caa, 0x4954, [0xac, 0x3f, 0x97, 0xa2, 0x72, 0x16, 0xf9, 0x8a]);

/// `E` is an `HRESULT`.
type Answer<T> = Result<T, u32>;

// ---------------------------------------------------------- the registry

/// A piece of a registry path.
#[derive(Clone, Copy)]
enum Part<'a> {
    Ascii(&'a str),
    Units(&'a [u16]),
}
use Part::{Ascii, Units};

/// The pieces in one.
fn joined(parts: &[Part]) -> Result<Text, NoMemory> {
    let mut path = Text::new();
    for part in parts {
        match part {
            Ascii(s) => path.push(s.encode_utf16())?,
            Units(units) => path.push(units.iter().copied())?,
        }
    }
    Ok(path)
}

/// A key below `root`, to read it.
fn open(root: HKey, path: &[Part]) -> Answer<Option<RegKey>> {
    const KEY_READ: u32 = 0x2_0019;
    let path = joined(path)?;
    Ok(RegKey::opened(|out| k::RegOpenKeyExW(root, path.ptr(), 0, KEY_READ, out)).ok())
}

/// The class `prefix` and `name`. `ASSOCF_NOUSERSETTINGS` and `ASSOCF_PER_MACHINE_ONLY` leave the
/// user's classes in (runs C43 and C46).
fn class(prefix: &str, name: &[u16]) -> Answer<Option<RegKey>> {
    open(HKey::CLASSES_ROOT, &[Ascii(prefix), Units(name)])
}

/// The program's own key with all the rights it can have, which it closes.
fn reopened(key: HKey) -> Answer<RegKey> {
    const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
    RegKey::opened(|out| k::RegOpenKeyExW(key, GuestPtr::null(), 0, MAXIMUM_ALLOWED, out))
        .map_err(|e| hr::from_win32(e.0))
}

/// A text value below `key`, expanded as `RegGetValue` does; the default one for an empty
/// name.
fn value(key: HKey, sub: &[Part], name: &str) -> Answer<Option<Text>> {
    /// `RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ`.
    const RRF_RT_SZ: u32 = 0x2 | 0x4;
    let (sub, name) = (joined(sub)?, joined(&[Ascii(name)])?);
    let mut room = 64;
    loop {
        let (mut size, mut answer) = (2 * room as u32, Win32::SUCCESS);
        let text = Text::filled(room, |to| {
            let (data, size) = (to.ptr().cast(), GuestPtr::of(&mut size));
            answer = k::RegGetValueW(key, sub.ptr(), name.ptr(), RRF_RT_SZ, GuestPtr::null(), data, size);
            if answer == Win32::SUCCESS { wide_str(to.ptr()).len() } else { 0 }
        })?;
        match answer {
            Win32::SUCCESS => return Ok(Some(text)),
            // Another thread may make it longer still.
            Win32::MORE_DATA => room = (size as usize / 2 + 1).max(2 * room),
            _ => return Ok(None),
        }
    }
}

/// A value with something in it.
fn filled(key: HKey, sub: &[Part], name: &str) -> Answer<Option<Text>> {
    Ok(value(key, sub, name)?.filter(|v| !v.is_empty()))
}

/// The bytes of a value as they are.
fn bytes(key: HKey, sub: &[Part], name: &[Part]) -> Answer<Option<alloc::vec::Vec<u8, ProcessHeap>>> {
    /// `RRF_RT_ANY | RRF_NOEXPAND`.
    const RRF_AS_IT_IS: u32 = 0xFFFF | 0x1000_0000;
    let (sub, name) = (joined(sub)?, joined(name)?);
    let mut size = 64u32;
    loop {
        let mut data = zeros::<u8>(size as usize)?;
        let (to, room) = (start_of_mut(&mut data), GuestPtr::of(&mut size));
        match k::RegGetValueW(key, sub.ptr(), name.ptr(), RRF_AS_IT_IS, GuestPtr::null(), to, room) {
            Win32::SUCCESS => {
                data.truncate(size as usize);
                return Ok(Some(data));
            }
            Win32::MORE_DATA => size = size.max(2 * data.len() as u32),
            Win32::FILE_NOT_FOUND => return Ok(None),
            e => return Err(hr::from_win32(e.0)),
        }
    }
}

/// The text itself, or the resource that `@file,-id` names.
fn direct(text: Text) -> Answer<Text> {
    const MOST: usize = 1024;
    if text.units().first() != Some(&u16::from(b'@')) {
        return Ok(text);
    }
    let mut answer = hr::S_OK;
    let loaded = Text::filled(MOST, |to| {
        answer = k::SHLoadIndirectString(text.ptr(), to.ptr(), MOST as u32, GuestPtr::null());
        if answer == hr::S_OK { wide_str(to.ptr()).len() } else { 0 }
    })?;
    if answer == hr::S_OK { Ok(loaded) } else { Err(assoc::NO_ASSOCIATION) }
}

/// `extra`, or the key's default verb: the first that `shell` names, there or not, else
/// `open`, else the first there is.
fn verb(key: HKey, extra: Option<&Text>) -> Answer<Option<Text>> {
    if let Some(verb) = extra {
        return if verb.is_empty() { Ok(None) } else { Ok(Some(joined(&[Units(verb.units())])?)) };
    }
    if let Some(list) = filled(key, &[Ascii("shell")], "")? {
        return Ok(Some(joined(&[Units(&list.units()[..assoc::first_verb(list.units())])])?));
    }
    let Some(shell) = open(key, &[Ascii("shell")])? else { return Ok(None) };
    if open(shell.get(), &[Ascii("open")])?.is_some() {
        return Ok(Some(joined(&[Ascii("open")])?));
    }
    /// The longest name of a key.
    const MOST: usize = 256;
    let none = GuestPtr::null();
    let first = Text::filled(MOST, |to| {
        let mut n = to.len() as u32;
        let count = GuestPtr::of(&mut n);
        let found = k::RegEnumKeyExW(shell.get(), 0, to.ptr(), count, none, none.cast(), none, GuestPtr::null());
        if found == Win32::SUCCESS { n as usize } else { 0 }
    })?;
    Ok(Some(first).filter(|name| !name.is_empty()))
}

/// A value of `sub` below the key's verb.
fn verb_value(key: HKey, extra: Option<&Text>, sub: &str, name: &str) -> Answer<Option<Text>> {
    match verb(key, extra)? {
        Some(verb) => filled(key, &[Ascii("shell\\"), Units(verb.units()), Ascii(sub)], name),
        None => Ok(None),
    }
}

// ---------------------------------------------------------- the programs

/// The file that starts as `name`: as `SearchPath` finds it, an `.exe` without an
/// extension.
fn found_program(name: &Text) -> Answer<Option<Text>> {
    let exe = joined(&[Ascii(".exe")])?;
    let mut room = 260;
    loop {
        let mut need = 0;
        let path = Text::filled(room, |to| {
            let (none, size) = (GuestPtr::null(), to.len() as u32);
            need = k::SearchPathW(none, name.ptr(), exe.ptr(), size, to.ptr(), GuestPtr::null()) as usize;
            if need < room { need } else { 0 }
        })?;
        if need < room {
            return Ok(Some(path).filter(|path| !path.is_empty()));
        }
        room = need + 1;
    }
}

/// A text of a program's version information, in its first language.
fn version_text(program: &Text, what: &str) -> Answer<Option<Text>> {
    let size = k::GetFileVersionInfoSizeW(program.ptr(), GuestPtr::null());
    if size == 0 {
        return Ok(None);
    }
    let mut block = zeros::<u8>(size as usize)?;
    let block = start_of_mut(&mut block);
    if k::GetFileVersionInfoW(program.ptr(), 0, size, block) == 0 {
        return Ok(None);
    }
    // The place of a value in the block, and its length: of a text in units, of anything else
    // in bytes.
    let query = |sub: &Text| {
        let (mut at, mut n) = (GuestPtr::<u16>::null(), 0u32);
        let found = k::VerQueryValueW(block, sub.ptr(), GuestPtr::of(&mut at), GuestPtr::of(&mut n)) != 0;
        (found && !at.is_null() && n != 0).then_some((at, n as usize))
    };
    let translation = match query(&joined(&[Ascii("\\VarFileInfo\\Translation")])?) {
        Some((at, 4..)) => [at.read(), at.add(1).read()],
        // US English in UTF-16.
        _ => [0x409, 0x4B0],
    };
    let mut digits = [0u16; 8];
    digits.iter_mut().enumerate().for_each(|(i, d)| {
        let v = translation[i / 4] >> (12 - 4 * (i % 4)) & 0xF;
        *d = u16::from(b"0123456789ABCDEF"[usize::from(v)]);
    });
    let sub = joined(&[Ascii("\\StringFileInfo\\"), Units(&digits), Ascii("\\"), Ascii(what)])?;
    let Some((at, n)) = query(&sub) else { return Ok(None) };
    // Whether it is a text, the file says: no more units are taken than the block has.
    let rest = (size as usize).saturating_sub(at.cast::<u8>().count_from(block)) / 2;
    let text = u16::copied(GuestSlice::new(at, n.min(rest)))?.up_to_nul();
    Ok(Some(text).filter(|text| !text.is_empty()))
}

/// Learn, "Application Registration": `FriendlyAppName`, else the version information's
/// `FileDescription`, else the file's name without its extension (run C47).
fn app_name(program: &Text) -> Answer<Text> {
    let file = assoc::file_name(program.units());
    if let Some(key) = class("Applications\\", file)?
        && let Some(name) = filled(key.get(), &[], "FriendlyAppName")?
    {
        return direct(name);
    }
    match version_text(program, "FileDescription")? {
        Some(name) => Ok(name),
        None => Ok(joined(&[Units(assoc::stem(file))])?),
    }
}

/// The program that `command` starts, a file that is there. With `as_it_is` a name in quotes is
/// the answer, there or not.
fn started(command: &Text, as_it_is: bool) -> Answer<Text> {
    let program = assoc::program(command.units());
    let name = joined(&[Units(&command.units()[program.name.clone()])])?;
    if name.is_empty() {
        return Err(program.error());
    }
    if as_it_is && program.quoted {
        return Ok(name);
    }
    found_program(&name)?.ok_or(program.error())
}

/// `answer`, with `error` for any but the one of the memory.
fn or_error<T>(answer: Answer<T>, error: u32) -> Answer<T> {
    answer.map_err(|e| if e == hr::E_OUTOFMEMORY { e } else { error })
}

// -------------------------------------------------------- the keys found

/// What a query is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Extension,
    Clsid,
    Executable,
    Class,
    /// A class by a key of the program's.
    Key,
}

/// What `Init` finds.
struct Found {
    kind: Kind,
    /// `ASSOCF_*` of `Init`.
    flags: u32,
    /// The extension, the class or the ID; for a program what was given, a path or a
    /// name.
    name: Text,
    /// The extension's own key.
    ext: Option<RegKey>,
    /// The class that the extension's key names.
    named: Option<Text>,
    /// The key of the class.
    class: Option<RegKey>,
}

// The object that queries share while another thread gives theirs new keys.
class! { Found in ProcessHeap { IUnknown } }

impl Found {
    /// The keys of an association string.
    fn of(flags: u32, text: &Text) -> Answer<Found> {
        let mut found = Found { kind: Kind::Class, flags, name: Text::new(), ext: None, named: None, class: None };
        match assoc::named(text.units(), flags) {
            Named::Extension(ext) => {
                found.kind = Kind::Extension;
                found.name = joined(&[Units(ext)])?;
                // The dot alone has no key.
                if ext.len() > 1 {
                    found.ext = class("", ext)?;
                }
                if let Some(ext) = &found.ext {
                    found.named = filled(ext.get(), &[], "")?;
                }
                if let Some(progid) = &found.named {
                    found.class = class("", progid.units())?;
                }
            }
            Named::Clsid(id) => {
                found.kind = Kind::Clsid;
                found.name = joined(&[Units(id)])?;
                found.class = class("CLSID\\", id)?;
            }
            Named::Executable(file) => {
                found.kind = Kind::Executable;
                found.name = joined(&[Units(text.units())])?;
                let end = if file.contains(&u16::from(b'.')) { "" } else { ".exe" };
                if !file.is_empty() {
                    let file = joined(&[Units(file), Ascii(end)])?;
                    found.class = class("Applications\\", file.units())?;
                }
            }
            Named::Class(name) => {
                found.name = joined(&[Units(name)])?;
                found.class = class("", name)?;
            }
        }
        Ok(found)
    }

    /// The class at a key of the program's.
    fn of_key(flags: u32, key: HKey) -> Answer<Found> {
        const KEY_READ: u32 = 0x2_0019;
        let own = RegKey::opened(|out| k::RegOpenKeyExW(key, GuestPtr::null(), 0, KEY_READ, out));
        let class = own.map_err(|e| hr::from_win32(e.0))?;
        Ok(Found { kind: Kind::Key, flags, name: Text::new(), ext: None, named: None, class: Some(class) })
    }

    /// The key that a query is about: the class, or the extension's own when it names none.
    fn own(&self) -> Option<&RegKey> {
        self.class.as_ref().or(self.ext.as_ref().filter(|_| self.named.is_none()))
    }

    /// What the first key with an answer gives. After the class comes `Unknown` when there is
    /// none (run C48), then the keys for files of a kind, those of the extension and of its
    /// perceived type, and `*` (`Folder` with its flag). That the perceived type's comes after
    /// the extension's is inferred from Learn. `BaseClass` is not followed (run C45).
    fn first<T>(&self, mut ask: impl FnMut(HKey) -> Answer<Option<T>>) -> Answer<T> {
        let is_file = self.kind == Kind::Extension;
        if let Some(key) = self.own()
            && let Some(answer) = ask(key.get())?
        {
            return Ok(answer);
        }
        let mut below = |prefix: &str, name: &[u16]| match class(prefix, name)? {
            Some(key) => ask(key.get()),
            None => Ok(None),
        };
        let has = |flag: u32| self.flags & flag != 0;
        if is_file
            && self.class.is_none()
            && !has(assoc::ASSOCF_INIT_IGNOREUNKNOWN)
            && let Some(answer) = below("Unknown", &[])?
        {
            return Ok(answer);
        }
        const OF_SYSTEM: &str = "SystemFileAssociations\\";
        if is_file && self.name.units().len() > 1 {
            if let Some(answer) = below(OF_SYSTEM, self.name.units())? {
                return Ok(answer);
            }
            let kind = perceived(self.name.units())?.and_then(|(found, own)| match own {
                Some(name) => Some(name),
                None => joined(&[Ascii(found.name()?)]).ok(),
            });
            if let Some(kind) = kind
                && let Some(answer) = below(OF_SYSTEM, kind.units())?
            {
                return Ok(answer);
            }
        }
        let rest = [
            (has(assoc::ASSOCF_INIT_DEFAULTTOFOLDER), "Folder"),
            (is_file || has(assoc::ASSOCF_INIT_DEFAULTTOSTAR), "*"),
        ];
        for (_, name) in rest.into_iter().filter(|(wanted, _)| *wanted) {
            if let Some(answer) = below(name, &[])? {
                return Ok(answer);
            }
        }
        Err(assoc::NO_ASSOCIATION)
    }

    /// A value of `sub` below the verb.
    fn of_verb(&self, extra: Option<&Text>, sub: &str, name: &str) -> Answer<Text> {
        self.first(|key| verb_value(key, extra, sub, name))
    }

    /// What a query answers for a value that no key has.
    fn missing(&self) -> u32 {
        match (self.kind, &self.class) {
            (Kind::Class | Kind::Key, Some(_)) => assoc::NO_FILE,
            _ => assoc::NO_ASSOCIATION,
        }
    }

    /// The program that the verb starts, as [`started`] has it.
    fn program(&self, extra: Option<&Text>, as_it_is: bool) -> Answer<Text> {
        started(&self.of_verb(extra, "\\command", "")?, as_it_is)
    }

    /// Whether the class `Unknown` would answer a query without a verb. Windows' own opens every
    /// file; a prefix need not have it, and what it answers is told all the same.
    fn unknown_opens(&self, extra: Option<&Text>) -> bool {
        let looked_at = self.flags & assoc::ASSOCF_INIT_IGNOREUNKNOWN == 0;
        self.kind == Kind::Extension && self.class.is_none() && extra.is_none() && looked_at
    }

    /// The icon of a class: its own, or the program of its verb `open`, whatever the verb asked
    /// for, its default one and what the program's own key says (runs C45 and C47). An ID and a
    /// kind of file have only the first (run C48), and a program none.
    fn icon(&self) -> Answer<Text> {
        if self.kind == Kind::Executable {
            return Err(assoc::NO_ASSOCIATION);
        }
        let own = self.own().filter(|_| self.kind != Kind::Clsid).map(RegKey::get);
        self.first(|key| {
            let icon = filled(key, &[Ascii("DefaultIcon")], "")?;
            if icon.is_some() || own != Some(key) {
                return Ok(icon);
            }
            match filled(key, &[Ascii("shell\\open\\command")], "")?.map(|command| started(&command, false)) {
                Some(Err(hr::E_OUTOFMEMORY)) => Err(hr::E_OUTOFMEMORY),
                Some(program) => Ok(program.ok()),
                None => Ok(None),
            }
        })
    }

    /// `ASSOCSTR_SUPPORTED_URI_PROTOCOLS`: of what has a command `file:`, `*:` for a file that
    /// only `Unknown` opens, and the name of a protocol with its colon (runs C43, C46 and C47).
    fn protocols(&self, extra: Option<&Text>) -> Answer<Text> {
        let command = self.of_verb(extra, "\\command", "");
        let answer = match (self.kind, &self.class) {
            (Kind::Extension, None) if self.unknown_opens(extra) => {
                let own = self.ext.as_ref().map(|key| verb_value(key.get(), extra, "\\command", "")).transpose()?;
                if own.flatten().is_some() { "file:" } else { "*:" }
            }
            (Kind::Extension | Kind::Executable, _) => command.map(|_| "file:")?,
            (Kind::Clsid, _) | (_, None) => return Err(assoc::NO_ASSOCIATION),
            (Kind::Class | Kind::Key, Some(key)) => {
                command?;
                value(key.get(), &[], "URL Protocol")?.ok_or(assoc::NO_FILE)?;
                // A class by its key has no name to give (run C48).
                if self.name.is_empty() {
                    return Err(assoc::NO_FILE);
                }
                return Ok(joined(&[Units(self.name.units()), Ascii(":")])?);
            }
        };
        Ok(joined(&[Ascii(answer)])?)
    }

    /// A value of the class, whose lack says what the class is.
    fn of_class(&self, name: &str) -> Answer<Text> {
        self.first(|key| filled(key, &[], name))
            .map_err(|e| if e == assoc::NO_ASSOCIATION { self.missing() } else { e })
    }

    /// `ASSOCSTR_FRIENDLYAPPNAME`.
    fn app_name(&self, extra: Option<&Text>) -> Answer<Text> {
        if self.kind != Kind::Executable {
            // That it comes before a program that is not there is inferred.
            return match or_error(self.of_verb(extra, "", "FriendlyAppName"), assoc::NO_ASSOCIATION) {
                Err(assoc::NO_ASSOCIATION) => app_name(&or_error(self.program(extra, false), assoc::NO_ASSOCIATION)?),
                name => direct(name?),
            };
        }
        match self.program(extra, false) {
            Err(hr::E_OUTOFMEMORY) => Err(hr::E_OUTOFMEMORY),
            Err(_) if k::GetFileAttributesW(self.name.ptr()) == crate::paths::INVALID_FILE_ATTRIBUTES => {
                // One that has a key says so (runs C43 and C47).
                Err(if self.class.is_some() { assoc::NOT_FOUND } else { assoc::NO_ASSOCIATION })
            }
            Err(_) => app_name(&self.name),
            Ok(program) => app_name(&program),
        }
    }

    /// `ASSOCSTR_FRIENDLYDOCNAME`: the class's name, or for an extension the class that it
    /// names and that is not there, or `EXT File`.
    fn doc_name(&self) -> Answer<Text> {
        if matches!(self.kind, Kind::Clsid | Kind::Executable) {
            return Err(assoc::NO_ASSOCIATION);
        }
        if let Some(key) = &self.class {
            if let Some(name) = filled(key.get(), &[], "FriendlyTypeName")? {
                return direct(name);
            }
            if let Some(name) = filled(key.get(), &[], "")? {
                return Ok(name);
            }
        }
        if self.kind != Kind::Extension {
            return Err(self.missing());
        }
        if let (None, Some(lost)) = (&self.class, &self.named) {
            return Ok(joined(&[Units(lost.units())])?);
        }
        let mut name = Text::of(self.name.units().iter().skip(1).map(|&c| letter(c, Case::Upper)))?;
        name.push(" File".encode_utf16())?;
        Ok(name)
    }

    /// `ASSOCSTR_PROGID`.
    fn class_name(&self) -> Answer<Text> {
        let own = match (self.kind, &self.class) {
            (Kind::Extension, class) => match &self.named {
                Some(name) if class.is_some() => Some(joined(&[Units(name.units())])?),
                _ if self.flags & assoc::ASSOCF_INIT_IGNOREUNKNOWN == 0 => Some(joined(&[Ascii("Unknown")])?),
                _ => None,
            },
            (Kind::Class, Some(_)) => Some(joined(&[Units(self.name.units())])?),
            (Kind::Clsid, Some(key)) => filled(key.get(), &[Ascii("ProgID")], "")?,
            _ => None,
        };
        own.ok_or(self.missing())
    }

    /// The string at `place`.
    fn string(&self, place: Place, extra: Option<&Text>) -> Answer<Text> {
        match place {
            Place::Command => self.of_verb(extra, "\\command", ""),
            Place::Executable => self.program(extra, false),
            Place::Icon => self.program(extra, true),
            Place::AppName => self.app_name(extra),
            Place::Publisher => {
                let program = or_error(self.program(extra, false), assoc::NO_ASSOCIATION)?;
                version_text(&program, "CompanyName")?.ok_or(assoc::NOT_FOUND)
            }
            Place::DocName => self.doc_name(),
            Place::Name => self.class_name(),
            Place::Verbless(_) | Place::Tip(_) if extra.is_some() => Err(self.missing()),
            Place::Value(name) | Place::Verbless(name) => self.of_class(name),
            Place::Tip(name) => match self.of_class(name) {
                Err(assoc::NO_ASSOCIATION) if self.kind == Kind::Extension => Ok(joined(&[Ascii(assoc::TIP)])?),
                tip => tip,
            },
            Place::OfExtension(name) => {
                let value = self.ext.as_ref().map(|key| filled(key.get(), &[], name)).transpose()?.flatten();
                value.ok_or(self.missing())
            }
            Place::DefaultIcon => self.icon(),
            Place::ExtraSubkey(sub) => {
                let extra = extra.filter(|extra| !extra.is_empty()).ok_or(self.missing())?;
                self.first(|key| filled(key, &[Ascii(sub), Ascii("\\"), Units(extra.units())], ""))
                    .map_err(|e| if e == assoc::NO_ASSOCIATION { self.missing() } else { e })
            }
            Place::Verb(sub, name) => {
                let sub = joined(&[Ascii("\\"), Ascii(sub)])?;
                self.first(|key| match verb(key, extra)? {
                    Some(verb) => filled(key, &[Ascii("shell\\"), Units(verb.units()), Units(sub.units())], name),
                    None => Ok(None),
                })
            }
            Place::DdeApplication => match self.of_verb(extra, "\\ddeexec\\application", "") {
                Err(assoc::NO_ASSOCIATION) => Ok(joined(&[Units(assoc::stem(self.program(extra, false)?.units()))])?),
                own => own,
            },
            Place::DdeTopic => match self.of_verb(extra, "\\ddeexec\\topic", "") {
                Err(assoc::NO_ASSOCIATION) => {
                    // It takes a command.
                    if !self.unknown_opens(extra) {
                        self.of_verb(extra, "\\command", "")?;
                    }
                    Ok(joined(&[Ascii("System")])?)
                }
                own => own,
            },
            Place::Protocol => self.protocols(extra),
            Place::Gone => Err(hr::E_INVALIDARG),
        }
    }

    /// The key `what` as one of the program's own.
    fn key(&self, what: u32, extra: Option<&Text>) -> Answer<RegKey> {
        match what {
            // ASSOCKEY_SHELLEXECCLASS: the one that has the verb.
            1 => self.first(|key| {
                let Some(verb) = verb(key, extra)? else { return Ok(None) };
                let has = open(key, &[Ascii("shell\\"), Units(verb.units())])?.is_some();
                if has { reopened(key).map(Some) } else { Ok(None) }
            }),
            // ASSOCKEY_APP: the program's.
            2 if self.kind == Kind::Executable => reopened(self.class.as_ref().ok_or(assoc::NO_ASSOCIATION)?.get()),
            2 => {
                let program = or_error(self.program(extra, false), assoc::NO_ASSOCIATION)?;
                let key = class("Applications\\", assoc::file_name(program.units()))?;
                reopened(key.ok_or(assoc::NO_ASSOCIATION)?.get())
            }
            // ASSOCKEY_CLASS: the first there is.
            3 => self.first(|key| reopened(key).map(Some)).map_err(|e| match (e, self.kind) {
                (assoc::NO_ASSOCIATION, Kind::Class | Kind::Clsid | Kind::Executable) => assoc::NOT_FOUND,
                _ => e,
            }),
            // ASSOCKEY_BASECLASS: that of every file, which each Windows has. A prefix of
            // minwine's has none until a program makes it: there the class of `BaseClass`, as
            // Learn has it, is better than no key.
            4 if self.kind == Kind::Extension => {
                const ASSOCF_IGNOREBASECLASS: u32 = 0x200;
                let own = self.class.as_ref().filter(|_| self.flags & ASSOCF_IGNOREBASECLASS == 0);
                let base = match (class("*", &[])?, own) {
                    (None, Some(own)) => match filled(own.get(), &[], "BaseClass")? {
                        Some(name) => class("", name.units())?,
                        None => None,
                    },
                    (all, _) => all,
                };
                reopened(base.ok_or(assoc::NO_ASSOCIATION)?.get())
            }
            4 => Err(assoc::NOT_FOUND),
            _ => Err(hr::E_INVALIDARG),
        }
    }

    /// The bytes of a value.
    fn data(&self, what: u32, extra: Option<&Text>) -> Answer<alloc::vec::Vec<u8, ProcessHeap>> {
        match assoc::datum(what, extra.is_some()) {
            Datum::Error(e) => Err(e),
            Datum::Value(name) => self.first(|key| match extra {
                Some(name) => bytes(key, &[], &[Units(name.units())]),
                None => bytes(key, &[], &[Ascii(name)]),
            }),
            Datum::Descriptor => self.first(|key| match verb(key, extra)? {
                Some(verb) => {
                    let sub = [Ascii("shell\\"), Units(verb.units()), Ascii("\\command")];
                    bytes(key, &sub, &[Ascii("command")])
                }
                None => Ok(None),
            }),
        }
    }
}

// ------------------------------------------------------- the functions

/// Give the program the answer to a query of a string, in a buffer of `room` units, which
/// `*count` said before there was an answer to lose. A failure leaves an empty text and the
/// count as it is; a text that is too long is cut, or with `ASSOCF_NOTRUNCATE` left out.
///
/// The functions for bytes are another matter (run C46): they leave the buffer alone when they
/// fail, want room for two bytes a unit, and call a text whole that they cut, whose length they
/// say.
fn give_text<T: Unit>(answer: Answer<Text>, flags: u32, out: GuestPtr<T>, room: u32, count: GuestPtr<u32>) -> u32 {
    let room = room as usize;
    let text = match answer {
        Ok(text) => text,
        Err(e) => {
            if T::WIDE && !out.is_null() && room != 0 {
                out.write(T::NUL);
            }
            return e;
        }
    };
    let whole = flags & assoc::ASSOCF_NOTRUNCATE != 0;
    let given = |text: &mut Text| -> Result<u32, NoMemory> {
        if !T::WIDE {
            let (answer, n) = match (out.is_null(), room) {
                (true, _) => (hr::S_FALSE, text.byte_len()),
                (_, 0) => (hr::S_OK, 0),
                _ => (hr::S_OK, put(text.units(), out, room)?.len + 1),
            };
            count.write(n as u32);
            return Ok(answer);
        }
        let need = text.units().len() + 1;
        let answer = if out.is_null() {
            hr::S_FALSE
        } else if room == 0 {
            if whole { hr::E_POINTER } else { hr::E_INVALIDARG }
        } else if whole && need > room {
            out.write(T::NUL);
            hr::E_POINTER
        } else if put(text.units(), out, room)?.is_whole() {
            hr::S_OK
        } else {
            shell::hr::INSUFFICIENT_BUFFER
        };
        count.write(need as u32);
        Ok(answer)
    };
    keeping(text, given).1.unwrap_or_else(u32::from)
}

/// Give the program its key, NULL for none.
fn give_key(key: Answer<RegKey>, out: GuestPtr<HKey>) -> u32 {
    match key {
        Ok(key) => {
            keeping(key, |key| out.write(key.get())).0.into_handle();
            hr::S_OK
        }
        Err(e) => e,
    }
}

widths! {
    /// `HRESULT AssocQueryString(ASSOCF flags, ASSOCSTR str, LPCTSTR pszAssoc,
    /// LPCTSTR pszExtra, LPTSTR pszOut, DWORD *pcchOut)`.
    fn AssocQueryStringA/AssocQueryStringW(
        flags: u32, what: u32, name: GuestPtr<T>, extra: GuestPtr<T>, out: GuestPtr<T>, count: GuestPtr<u32>,
    ) -> u32 {
        let (Some(place), false, false) = (assoc::place(what), name.is_null(), count.is_null()) else {
            return hr::E_INVALIDARG;
        };
        let (name, extra) = (T::measure(name), optional(extra));
        if name.is_empty() {
            return hr::E_INVALIDARG;
        }
        let room = count.read();
        let answer = || {
            let (name, extra) = (T::copied(name)?, copied(extra)?);
            Found::of(flags, &name)?.string(place, extra.as_ref())
        };
        give_text(answer(), flags, out, room, count)
    }

    /// `HRESULT AssocQueryStringByKey(ASSOCF flags, ASSOCSTR str, HKEY hkAssoc,
    /// LPCTSTR pszExtra, LPTSTR pszOut, DWORD *pcchOut)`.
    fn AssocQueryStringByKeyA/AssocQueryStringByKeyW(
        flags: u32, what: u32, key: HKey, extra: GuestPtr<T>, out: GuestPtr<T>, count: GuestPtr<u32>,
    ) -> u32 {
        let (Some(place), false, false) = (assoc::place(what), key.is_null(), count.is_null()) else {
            return hr::E_INVALIDARG;
        };
        let (extra, room) = (optional(extra), count.read());
        let answer = || {
            let extra = copied(extra)?;
            Found::of_key(flags, key)?.string(place, extra.as_ref())
        };
        give_text(answer(), flags, out, room, count)
    }

    /// `HRESULT AssocQueryKey(ASSOCF flags, ASSOCKEY key, LPCTSTR pszAssoc,
    /// LPCTSTR pszExtra, HKEY *phkeyOut)`: the caller closes the key.
    fn AssocQueryKeyA/AssocQueryKeyW(
        flags: u32, what: u32, name: GuestPtr<T>, extra: GuestPtr<T>, out: GuestPtr<HKey>,
    ) -> u32 {
        out.write(HKey::NULL);
        if name.is_null() {
            return hr::E_INVALIDARG;
        }
        let (name, extra) = (T::measure(name), optional(extra));
        if name.is_empty() {
            return hr::E_INVALIDARG;
        }
        let answer = || {
            let (name, extra) = (T::copied(name)?, copied(extra)?);
            Found::of(flags, &name)?.key(what, extra.as_ref())
        };
        give_key(answer(), out)
    }
}

/// `BOOL AssocIsDangerous(LPCWSTR pszAssoc)`: `shell::assoc`'s list, the extensions
/// registered with the class of one of it, and the classes with `FTA_AlwaysUnsafe`.
#[unsafe(no_mangle)]
pub extern "system" fn AssocIsDangerous(name: GuestPtr<u16>) -> u32 {
    let Some(name) = optional(name) else { return 0 };
    let dangerous = || dangerous(&u16::copied(name)?);
    (dangerous() == Ok(true)).into()
}

fn dangerous(name: &Text) -> Answer<bool> {
    let units = name.units();
    if assoc::is_dangerous(units) || assoc::is_dangerous_class(units) {
        return Ok(true);
    }
    // The class that an extension names need not be there.
    let found = Found::of(assoc::ASSOCF_INIT_IGNOREUNKNOWN, name)?;
    let class = found.named.as_ref().unwrap_or(name);
    if assoc::is_dangerous_class(class.units()) {
        return Ok(true);
    }
    const EDIT_FLAGS: u32 = 5;
    match found.data(EDIT_FLAGS, None) {
        Ok(flags) => {
            let mut value = [0u8; 4];
            value.iter_mut().zip(&flags).for_each(|(to, b)| *to = *b);
            if u32::from_le_bytes(value) & assoc::FTA_ALWAYS_UNSAFE != 0 {
                return Ok(true);
            }
        }
        Err(hr::E_OUTOFMEMORY) => return Err(hr::E_OUTOFMEMORY),
        Err(_) => {}
    }
    for ext in assoc::dangerous() {
        if let Some(of) = filled(HKey::CLASSES_ROOT, &[Ascii(ext)], "")?
            && k::StrCmpIW(of.ptr(), class.ptr()) == 0
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The type of an extension, and the name that the registry has for it.
fn perceived(ext: &[u16]) -> Answer<Option<(Perceived, Option<Text>)>> {
    if let Some(built_in) = assoc::perceived_builtin(ext) {
        return Ok(Some((built_in, None)));
    }
    if !ext.is_empty()
        && let Some(name) = filled(HKey::CLASSES_ROOT, &[Units(ext)], "PerceivedType")?
    {
        return Ok(Some((assoc::perceived_registered(name.units()), Some(name))));
    }
    Ok(assoc::perceived_default(ext).map(|of| (of, None)))
}

/// `HRESULT AssocGetPerceivedType(LPCWSTR pszExt, PERCEIVED *ptype, PERCEIVEDFLAG *pflag,
/// LPWSTR *ppszType)`: the type that the shell knows, else the extension's
/// `PerceivedType`. The name is the caller's to free with `CoTaskMemFree` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn AssocGetPerceivedType(
    ext: GuestPtr<u16>,
    kind: GuestPtr<i32>,
    flags: GuestPtr<u32>,
    name: GuestPtr<GuestPtr<u16>>,
) -> u32 {
    kind.write(assoc::UNSPECIFIED);
    flags.write(0);
    if !name.is_null() {
        name.write(GuestPtr::null());
    }
    let ext = u16::measure(ext);
    let found = || perceived(u16::copied(ext)?.units());
    let (found, own) = match found() {
        Ok(Some(found)) => found,
        Ok(None) => return assoc::NO_FILE,
        Err(e) => return e,
    };
    // A type that the shell knows has the shell's spelling.
    let text = match (found.name(), &own) {
        _ if name.is_null() => None,
        (Some(known), _) => Some(joined(&[Ascii(known)]).and_then(|known| task_text::<u16>(known.units()))),
        (None, Some(own)) => Some(task_text::<u16>(own.units())),
        (None, None) => None,
    };
    drop(own);
    match text.transpose() {
        Ok(Some(text)) => {
            let text = text.into_ptr();
            give(name, text, || drop(CoTaskBlock::from_ptr(text)));
        }
        Ok(None) => {}
        Err(e) => return e.into(),
    }
    kind.write(found.kind);
    flags.write(found.flags);
    if found.kind == assoc::UNSPECIFIED { hr::E_FAIL } else { hr::S_OK }
}

// ---------------------------------------------------------- the object

/// An `IQueryAssociations`. Another thread may ask it while `Init` gives it new keys: each
/// query goes on with those that it found.
struct Query {
    /// `None` before `Init`, and after one that failed (run C45).
    found: RwLock<Option<Shared<Found>>>,
}

class! { Query in ProcessHeap { IQueryAssociations } }

impl Query {
    fn set(&self, new: Option<Shared<Found>>) {
        // The keys that were there close with no lock held.
        let old = core::mem::replace(&mut *self.found.write(), new);
        drop(old);
    }

    fn get(&self) -> Answer<Shared<Found>> {
        self.found.read().as_ref().map(Shared::clone).ok_or(assoc::NO_ASSOCIATION)
    }
}

implement! {
    IQueryAssociations for Query {
        fn init(s: Uncounted, flags: u32, name: GuestPtr<u16>, key: HKey, _window: Hwnd) {
            s.set(None);
            // Of a key and a name the key counts (run C48).
            let found = match optional(name) {
                _ if !key.is_null() => Found::of_key(flags, key)?,
                None => return Err(hr::E_INVALIDARG),
                Some(name) if name.is_empty() => return Err(hr::E_INVALIDARG),
                Some(name) => Found::of(flags, &u16::copied(name)?)?,
            };
            s.set(Some(create(found)?));
            OK
        }
        fn get_string(
            s: Uncounted, flags: u32, what: u32, extra: GuestPtr<u16>, out: GuestPtr<u16>, count: GuestPtr<u32>,
        ) {
            let (Some(place), false) = (assoc::place(what), count.is_null()) else { return Err(hr::E_INVALIDARG) };
            let (extra, room) = (optional(extra), count.read());
            let answer = || {
                let extra = copied(extra)?;
                s.get()?.string(place, extra.as_ref())
            };
            Ok(give_text(answer(), flags, out, room, count))
        }
        fn get_key(s: Uncounted, _flags: u32, what: u32, extra: GuestPtr<u16>, out: GuestPtr<HKey>) {
            out.write(HKey::NULL);
            let extra = optional(extra);
            let answer = || {
                let extra = copied(extra)?;
                s.get()?.key(what, extra.as_ref())
            };
            Ok(give_key(answer(), out))
        }
        fn get_data(
            s: Uncounted, _flags: u32, what: u32, extra: GuestPtr<u16>, out: GuestPtr<u8>, size: GuestPtr<u32>,
        ) {
            let extra = optional(extra);
            let answer = || {
                let extra = copied(extra)?;
                s.get()?.data(what, extra.as_ref())
            };
            // What does not fit is left out, and the size says so; without one there is no
            // room (run C45).
            keeping(answer()?, |data| {
                if size.is_null() {
                    return;
                }
                if !out.is_null() {
                    let n = data.len().min(size.read() as usize);
                    GuestSlice::new(out, n).copy_from(&data[..n]);
                }
                size.write(data.len() as u32);
            });
            OK
        }
        /// "This method is not implemented" (Learn).
        fn get_enum(
            _s: Uncounted, _flags: u32, _what: u32, _extra: GuestPtr<u16>, _iid: GuestPtr<Guid>,
            out: GuestPtr<GuestPtr<IUnknown>>,
        ) {
            out.write(GuestPtr::null());
            Err(hr::E_NOTIMPL)
        }
    }
}

/// `HRESULT AssocCreate(CLSID clsid, REFIID riid, LPVOID *ppv)`: the class comes by value.
/// One other than `CLSID_QueryAssociations`, or its interface's ID, is not there.
#[unsafe(no_mangle)]
pub extern "system" fn AssocCreate(
    class: nt_types::abi::Guid,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let class = class.to_bytes();
    if out.is_null() || (class != CLSID_QUERYASSOCIATIONS && class != guest_common::com::iid::IID_IQUERYASSOCIATIONS) {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    let iid = iid.read();
    let made = || -> Answer<Com<IUnknown>> {
        let query: Com<IQueryAssociations> = create(Query { found: RwLock::new(None) })?.into_com();
        query.ptr().query_as(&iid)
    };
    match made() {
        Ok(made) => {
            give_object(made, out);
            hr::S_OK
        }
        Err(e) => e,
    }
}
