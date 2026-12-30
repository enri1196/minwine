//! Open INF files and their lines (Learn, "INF File Processing Functions"):
//! `crates/inf` reads the text; a handle names the open file.

use guest_common::log::log;
use inf::{Inf, Reason};
use nt_types::abi::InfContext;

use crate::error::{Error, bool_of, or};
use crate::files;
use crate::imports::{self as k, ProcessHeap};
use crate::ptr::GuestPtr;
use crate::table::{Shared, Table};
use crate::text::{BACKSLASH, Chars};
use crate::units::{self, Units, given, join, path, wanted};

guest_common::handle_types! {
    /// An `HINF`.
    HInf;
}

impl HInf {
    /// `INVALID_HANDLE_VALUE`.
    pub const INVALID: HInf = HInf::new(nt_types::Ptr::MAX); // raw-address: every bit of a handle

    /// The file it names.
    pub fn file(self) -> Result<Shared<InfFile>, Error> {
        INFS.get(self.wide()) // raw-address: the table is kept by the handle's number
    }
}

static INFS: Table<InfFile> = Table::new();

/// The styles an INF can have (`setupapi.h`).
const OLDNT: u32 = 1;
const WIN4: u32 = 2;

pub struct InfFile {
    pub inf: Inf<ProcessHeap>,
    /// The folder it is in: `%01%`, and where its files are unless the caller
    /// says otherwise.
    pub folder: Units,
    style: u32,
}

/// Append the folder that a number stands for in an INF (Learn, "Using Dirids"):
/// those of the system and the shell's of all users that programs install to.
fn folder_of(number: u32, own: &[u16], out: &mut Units) -> Result<bool, Error> {
    let of = |variable: &str| {
        let name = units::z(&units::ascii(variable)?)?;
        files::filled(|to, room| k::GetEnvironmentVariableW(crate::ptr::start_of(&name), to, room))
    };
    let (base, under) = match number {
        1 => (join(&[own])?, ""),
        10 => (files::windows_folder()?, ""),
        11 => (files::system_folder()?, ""),
        12 => (files::system_folder()?, "drivers"),
        17 => (files::windows_folder()?, "INF"),
        18 => (files::windows_folder()?, "Help"),
        20 => (files::windows_folder()?, "Fonts"),
        24 | 30 | 54 => (join(&[&files::windows_folder()?[..3]])?, ""),
        25 => (files::windows_folder()?, ""),
        50 => (files::windows_folder()?, "system"),
        53 => (of("USERPROFILE")?, ""),
        // An absolute path follows.
        0xFFFF | 0xFFFF_FFFF => (units::empty(), ""),
        // 0x4000 and a CSIDL: common AppData, Program Files, its x86 form and
        // the common files.
        0x4023 => (of("ProgramData")?, ""),
        0x4026 => (of("ProgramFiles")?, ""),
        0x402A => (of("ProgramFiles(x86)")?, ""),
        0x402B => (of("CommonProgramFiles")?, ""),
        _ => return Ok(false),
    };
    inf::append(out, &path(&base, &units::ascii(under)?)?)?;
    Ok(true)
}

impl InfFile {
    fn read(name: &[u16], style: u32, class: Option<&[u16]>, line: &mut u32) -> Result<InfFile, Error> {
        let name = Self::find(name)?;
        let bytes = files::read(&name)?;
        let text = match &bytes[..] {
            [0xFF, 0xFE, wide @ ..] => {
                let mut out = units::empty();
                out.try_reserve_exact(wide.len() / 2).map_err(|_| Error::NotEnoughMemory)?;
                out.extend(wide.as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)));
                out
            }
            [0xEF, 0xBB, 0xBF, utf8 @ ..] => units::from_ansi(utf8, 65001)?,
            ansi => units::from_ansi(ansi, 0)?,
        };
        let inf = Inf::parse(&text, k::GetUserDefaultLangID(), ProcessHeap::new()).map_err(|bad| {
            *line = bad.line;
            match bad.reason {
                Reason::ExpectedSection => Error::ExpectedSectionName,
                Reason::BadSection => Error::BadSectionNameLine,
                Reason::SectionNameTooLong => Error::SectionNameTooLong,
                Reason::NoMemory => Error::NotEnoughMemory,
            }
        })?;
        let folder = join(&[&name[..name.iter().rposition(|&u| u == BACKSLASH).unwrap_or(0)]])?;
        let mut file = InfFile { inf, folder, style: OLDNT };
        let version = |key| match file.inf.find_named("Version", key) {
            Some((section, line)) => file.text(section, line, 1),
            None => Ok(None),
        };
        let signature = version("Signature")?.unwrap_or_else(units::empty);
        if ["$Windows NT$", "$CHICAGO$", "$Windows 95$"].iter().any(|s| inf::is(&signature, s)) {
            if let Some(class) = class
                && !version("Class")?.is_some_and(|c| inf::same(&c, class))
            {
                return Err(Error::ClassMismatch);
            }
            file.style = WIN4;
        }
        if file.style & style == 0 { Err(Error::WrongInfStyle) } else { Ok(file) }
    }

    /// A name without a folder is looked for in the INF folder, then in the
    /// system's (Learn, `SetupOpenInfFile`).
    fn find(name: &[u16]) -> Result<Units, Error> {
        if name.contains(&BACKSLASH) || name.contains(&(b'/' as u16)) {
            return files::full(name);
        }
        let inf = path(&path(&files::windows_folder()?, &units::ascii("INF")?)?, name)?;
        if files::exists(&inf)? { Ok(inf) } else { path(&files::system_folder()?, name) }
    }

    /// The folder `number` stands for.
    pub fn folder(&self, number: u32) -> Result<Units, Error> {
        let mut out = units::empty();
        if folder_of(number, &self.folder, &mut out)? {
            return Ok(out);
        }
        log(&[b"setupapi.dll: limit inf-folders: a folder number of an INF is not known here"]);
        Err(Error::NotImplemented)
    }

    /// Append the folder for the text of a field. The parser knows one error,
    /// no memory; a folder that is not to be had leaves the number as written.
    fn dirs(&self) -> impl FnMut(u32, &mut Units) -> Result<bool, inf::NoMemory> {
        |number, out| match folder_of(number, &self.folder, out) {
            Err(Error::NotEnoughMemory) => Err(inf::NoMemory),
            found => Ok(found.unwrap_or(false)),
        }
    }

    /// A field with its strings and folders put in; its key for 0.
    pub fn text(&self, section: u32, line: u32, field: u32) -> Result<Option<Units>, Error> {
        Ok(self.inf.text(section, line, field, &mut self.dirs())?)
    }

    /// [`text`](Self::text), empty for a field that is not there.
    pub fn field(&self, section: u32, line: u32, field: u32) -> Result<Units, Error> {
        Ok(self.text(section, line, field)?.unwrap_or_else(units::empty))
    }

    fn joined(&self, section: u32, line: u32) -> Result<Units, Error> {
        self.inf.join(section, line, &mut self.dirs())?.ok_or(Error::LineNotFound)
    }

    fn section(&self, name: &[u16]) -> Result<u32, Error> {
        self.inf.section(name).ok_or(Error::SectionNotFound)
    }

    /// The first line from `from` on, or the first with `key`.
    fn line(&self, section: u32, key: Option<&[u16]>, from: u32) -> Result<u32, Error> {
        let found = match key {
            Some(key) => self.inf.find(section, key, from),
            None => (from < self.inf.line_count(section)).then_some(from),
        };
        found.ok_or(Error::LineNotFound)
    }
}

fn open(name: Chars, class: Chars, style: u32, error_line: GuestPtr<u32>) -> Result<HInf, Error> {
    let mut line = 0;
    let read = || {
        let (name, class) = (wanted(name)?, given(class)?);
        INFS.insert(InfFile::read(&name, style, class.as_deref(), &mut line)?)
    };
    let number = { read }();
    if !error_line.is_null() {
        error_line.write(line);
    }
    number.map(|n| HInf::from_wide(n.into()))
}

/// `HINF SetupOpenInfFileW(PCWSTR FileName, PCWSTR InfClass, DWORD InfStyle,
/// PUINT ErrorLine)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupOpenInfFileW(
    name: GuestPtr<u16>,
    class: GuestPtr<u16>,
    style: u32,
    line: GuestPtr<u32>,
) -> HInf {
    or(open(Chars::Wide(name), Chars::Wide(class), style, line), HInf::INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetupOpenInfFileA(
    name: GuestPtr<u8>,
    class: GuestPtr<u8>,
    style: u32,
    line: GuestPtr<u32>,
) -> HInf {
    or(open(Chars::Ansi(name), Chars::Ansi(class), style, line), HInf::INVALID)
}

/// `VOID SetupCloseInfFile(HINF)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupCloseInfFile(inf: HInf) {
    or(INFS.remove(inf.wide()), ()); // raw-address: the table is kept by the handle's number
}

/// The file and place of a line.
fn context(at: GuestPtr<InfContext>) -> Result<(Shared<InfFile>, InfContext), Error> {
    if at.is_null() {
        return Err(Error::InvalidParameter);
    }
    let at = at.read();
    Ok((INFS.get(nt_types::wide(at.inf))?, at)) // raw-address: the table is kept by the handle's number
}

fn find(
    inf: HInf,
    section: Chars,
    key: impl FnOnce() -> Result<Option<Units>, Error>,
    from: u32,
) -> Result<InfContext, Error> {
    let file = inf.file()?;
    let section = file.section(&wanted(section)?)?;
    let line = file.line(section, key()?.as_deref(), from)?;
    let inf = nt_types::narrow(inf.wide()); // raw-address: INFCONTEXT keeps the number
    Ok(InfContext { inf, current: inf, section, line })
}

fn first(inf: HInf, section: Chars, key: Chars, to: GuestPtr<InfContext>) -> u32 {
    bool_of(find(inf, section, || given(key), 0).map(|found| to.write(found)))
}

/// `BOOL SetupFindFirstLineW(HINF, PCWSTR Section, PCWSTR Key, PINFCONTEXT)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupFindFirstLineW(
    inf: HInf,
    section: GuestPtr<u16>,
    key: GuestPtr<u16>,
    to: GuestPtr<InfContext>,
) -> u32 {
    first(inf, Chars::Wide(section), Chars::Wide(key), to)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetupFindFirstLineA(
    inf: HInf,
    section: GuestPtr<u8>,
    key: GuestPtr<u8>,
    to: GuestPtr<InfContext>,
) -> u32 {
    first(inf, Chars::Ansi(section), Chars::Ansi(key), to)
}

fn next(from: GuestPtr<InfContext>, key: Chars, to: GuestPtr<InfContext>) -> u32 {
    let found = || {
        let (file, at) = context(from)?;
        let line = file.line(at.section, given(key)?.as_deref(), at.line + 1)?;
        to.write(InfContext { line, ..at });
        Ok(())
    };
    bool_of(found())
}

/// `BOOL SetupFindNextLine(PINFCONTEXT ContextIn, PINFCONTEXT ContextOut)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupFindNextLine(from: GuestPtr<InfContext>, to: GuestPtr<InfContext>) -> u32 {
    next(from, Chars::Wide(GuestPtr::null()), to)
}

/// `BOOL SetupFindNextMatchLineW(PINFCONTEXT ContextIn, PCWSTR Key,
/// PINFCONTEXT ContextOut)`: no key is the next line.
#[unsafe(no_mangle)]
pub extern "system" fn SetupFindNextMatchLineW(
    from: GuestPtr<InfContext>,
    key: GuestPtr<u16>,
    to: GuestPtr<InfContext>,
) -> u32 {
    next(from, Chars::Wide(key), to)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetupFindNextMatchLineA(
    from: GuestPtr<InfContext>,
    key: GuestPtr<u8>,
    to: GuestPtr<InfContext>,
) -> u32 {
    next(from, Chars::Ansi(key), to)
}

/// `BOOL SetupGetLineByIndexW(HINF, PCWSTR Section, DWORD Index, PINFCONTEXT)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupGetLineByIndexW(
    inf: HInf,
    section: GuestPtr<u16>,
    index: u32,
    to: GuestPtr<InfContext>,
) -> u32 {
    bool_of(find(inf, Chars::Wide(section), || Ok(None), index).map(|found| to.write(found)))
}

#[unsafe(no_mangle)]
pub extern "system" fn SetupGetLineByIndexA(
    inf: HInf,
    section: GuestPtr<u8>,
    index: u32,
    to: GuestPtr<InfContext>,
) -> u32 {
    bool_of(find(inf, Chars::Ansi(section), || Ok(None), index).map(|found| to.write(found)))
}

fn line_count(inf: HInf, section: Chars) -> i32 {
    let count = || {
        let file = inf.file()?;
        Ok(file.inf.line_count(file.section(&wanted(section)?)?) as i32)
    };
    or(count(), -1)
}

/// `LONG SetupGetLineCountW(HINF, PCWSTR Section)`: -1 for no section.
#[unsafe(no_mangle)]
pub extern "system" fn SetupGetLineCountW(inf: HInf, section: GuestPtr<u16>) -> i32 {
    line_count(inf, Chars::Wide(section))
}

#[unsafe(no_mangle)]
pub extern "system" fn SetupGetLineCountA(inf: HInf, section: GuestPtr<u8>) -> i32 {
    line_count(inf, Chars::Ansi(section))
}

/// `DWORD SetupGetFieldCount(PINFCONTEXT)`: the values, the key not counted.
#[unsafe(no_mangle)]
pub extern "system" fn SetupGetFieldCount(at: GuestPtr<InfContext>) -> u32 {
    let count = || {
        let (file, at) = context(at)?;
        file.inf.field_count(at.section, at.line).ok_or(Error::LineNotFound)
    };
    or(count(), 0)
}

/// Where a text goes: the buffer, its characters and how many it takes.
type Buffer = (Chars, u32, GuestPtr<u32>);

fn string_field(at: GuestPtr<InfContext>, field: u32, (to, size, required): Buffer) -> u32 {
    let found = || {
        let (file, at) = context(at)?;
        let text = file.text(at.section, at.line, field)?.ok_or(Error::InvalidParameter)?;
        units::give(&text, to, size, required)
    };
    bool_of(found())
}

/// `BOOL SetupGetStringFieldW(PINFCONTEXT, DWORD FieldIndex, PWSTR ReturnBuffer,
/// DWORD ReturnBufferSize, PDWORD RequiredSize)`: the key for 0.
#[unsafe(no_mangle)]
pub extern "system" fn SetupGetStringFieldW(
    at: GuestPtr<InfContext>,
    field: u32,
    to: GuestPtr<u16>,
    size: u32,
    required: GuestPtr<u32>,
) -> u32 {
    string_field(at, field, (Chars::Wide(to), size, required))
}

#[unsafe(no_mangle)]
pub extern "system" fn SetupGetStringFieldA(
    at: GuestPtr<InfContext>,
    field: u32,
    to: GuestPtr<u8>,
    size: u32,
    required: GuestPtr<u32>,
) -> u32 {
    string_field(at, field, (Chars::Ansi(to), size, required))
}

/// `BOOL SetupGetIntField(PINFCONTEXT, DWORD FieldIndex, PINT)`: an empty field
/// is 0, and one that is no number `ERROR_INVALID_DATA` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SetupGetIntField(at: GuestPtr<InfContext>, field: u32, to: GuestPtr<i32>) -> u32 {
    let found = || {
        let (file, at) = context(at)?;
        let text = file.text(at.section, at.line, field)?.ok_or(Error::InvalidParameter)?;
        let n = if text.is_empty() { Some(0) } else { inf::number(&text) };
        to.write(n.ok_or(Error::InvalidData)?);
        Ok(())
    };
    bool_of(found())
}

fn line_text(at: GuestPtr<InfContext>, inf: HInf, section: Chars, key: Chars, (to, size, required): Buffer) -> u32 {
    let found = || {
        let (file, at) =
            if at.is_null() { (inf.file()?, find(inf, section, || wanted(key).map(Some), 0)?) } else { context(at)? };
        units::give(&file.joined(at.section, at.line)?, to, size, required)
    };
    bool_of(found())
}

/// `BOOL SetupGetLineTextW(PINFCONTEXT, HINF, PCWSTR Section, PCWSTR Key,
/// PWSTR ReturnBuffer, DWORD ReturnBufferSize, PDWORD RequiredSize)`: the
/// context's line, or the one with the key in the section.
#[unsafe(no_mangle)]
pub extern "system" fn SetupGetLineTextW(
    at: GuestPtr<InfContext>,
    inf: HInf,
    section: GuestPtr<u16>,
    key: GuestPtr<u16>,
    to: GuestPtr<u16>,
    size: u32,
    required: GuestPtr<u32>,
) -> u32 {
    line_text(at, inf, Chars::Wide(section), Chars::Wide(key), (Chars::Wide(to), size, required))
}

#[unsafe(no_mangle)]
pub extern "system" fn SetupGetLineTextA(
    at: GuestPtr<InfContext>,
    inf: HInf,
    section: GuestPtr<u8>,
    key: GuestPtr<u8>,
    to: GuestPtr<u8>,
    size: u32,
    required: GuestPtr<u32>,
) -> u32 {
    line_text(at, inf, Chars::Ansi(section), Chars::Ansi(key), (Chars::Ansi(to), size, required))
}

/// `SP_INF_INFORMATION` with no version data: the style and the number of INF
/// files. What Windows puts behind them is not documented.
const INFORMATION: u32 = 12;

fn information(
    spec: u64,
    name: impl FnOnce() -> Chars,
    search: u32,
    (to, size): (GuestPtr<u32>, u32),
    required: GuestPtr<u32>,
) -> u32 {
    /// `INFINFO_INF_SPEC_IS_HINF` and `INFINFO_INF_NAME_IS_ABSOLUTE`; the rest
    /// search folders.
    const IS_HINF: u32 = 1;
    const SEARCHES: core::ops::RangeInclusive<u32> = 2..=5;
    let found = || {
        let style = match search {
            IS_HINF => INFS.get(spec)?.style,
            s if SEARCHES.contains(&s) => InfFile::read(&wanted(name())?, OLDNT | WIN4, None, &mut 0)?.style,
            _ => return Err(Error::InvalidParameter),
        };
        if !required.is_null() {
            required.write(INFORMATION);
        }
        match (to.is_null(), size) {
            (true, 0) => return Ok(()),
            (true, _) => return Err(Error::InvalidParameter),
            (false, n) if n < INFORMATION => return Err(Error::InsufficientBuffer),
            _ => {}
        }
        to.write(style);
        to.add(1).write(1);
        to.add(2).write(0);
        Ok(())
    };
    bool_of({ found }())
}

/// `BOOL SetupGetInfInformationW(LPCVOID InfSpec, DWORD SearchControl,
/// PSP_INF_INFORMATION, DWORD ReturnBufferSize, PDWORD RequiredSize)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupGetInfInformationW(
    spec: GuestPtr<u16>,
    search: u32,
    to: GuestPtr<u32>,
    size: u32,
    required: GuestPtr<u32>,
) -> u32 {
    information(spec.addr(), || Chars::Wide(spec), search, (to, size), required) // raw-address: a handle or a text
}

#[unsafe(no_mangle)]
pub extern "system" fn SetupGetInfInformationA(
    spec: GuestPtr<u8>,
    search: u32,
    to: GuestPtr<u32>,
    size: u32,
    required: GuestPtr<u32>,
) -> u32 {
    information(spec.addr(), || Chars::Ansi(spec), search, (to, size), required) // raw-address: a handle or a text
}
