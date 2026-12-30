//! An INF's install section carried out (Learn, `SetupInstallFromInfSection`
//! and "INF DDInstall Section"): `CopyFiles`, `RenFiles` and `DelFiles` through a
//! file queue, then `DelReg` and `AddReg`. A section that asks for a directive
//! that is not here fails with `ERROR_CALL_NOT_IMPLEMENTED` before anything is
//! changed, and is logged.
//!
//! No signature is asked of an INF or its files: minwine keeps no catalogues
//! (D1629).

use guest_common::hwnd::Hwnd;
use guest_common::log::log;
use inf::copy::{Arch, copy_style, is_cabinet, style};

use crate::cabinet::{Callback, Context, Param};
use crate::di::DevInfoData;
use crate::error::{Error, bool_of, done};
use crate::files;
use crate::imports as k;
use crate::inffile::{HInf, InfFile};
use crate::ptr::{FnPtr, GuestPtr, start_of};
use crate::queue::{HQueue, Listener, Queue};
use crate::registry;
use crate::set::{HDevInfo, HKey};
use crate::text::{BACKSLASH, Chars};
use crate::units::{Units, Width, ascii, empty, give, given, join, path, wanted, z};

/// `SPINST_*`, what of a section is carried out.
mod part {
    pub const LOGCONFIG: u32 = 0x1;
    pub const INIFILES: u32 = 0x2;
    pub const REGISTRY: u32 = 0x4;
    pub const INI2REG: u32 = 0x8;
    pub const FILES: u32 = 0x10;
    pub const BITREG: u32 = 0x20;
    pub const REGSVR: u32 = 0x40;
    pub const UNREGSVR: u32 = 0x80;
    pub const PROFILEITEMS: u32 = 0x100;
    pub const COPYINF: u32 = 0x200;
    /// Whatever the flags say.
    pub const ANY: u32 = u32::MAX;
}

/// The directives that are not here.
const ABSENT: [(u32, &str); 10] = [
    (part::LOGCONFIG, "LogConfig"),
    (part::INIFILES, "UpdateInis"),
    (part::INIFILES, "UpdateIniFields"),
    (part::INI2REG, "Ini2Reg"),
    (part::BITREG, "BitReg"),
    (part::REGSVR, "RegisterDlls"),
    (part::UNREGSVR, "UnregisterDlls"),
    (part::PROFILEITEMS, "ProfileItems"),
    (part::COPYINF, "CopyINF"),
    (part::ANY, "Needs"),
];

const ARCH: Arch = if cfg!(target_pointer_width = "64") { Arch::Amd64 } else { Arch::X86 };

/// What each value of the `name` directives in `section` says.
pub fn directive(
    file: &InfFile,
    section: u32,
    name: &str,
    mut each: impl FnMut(&[u16]) -> Result<(), Error>,
) -> Result<(), Error> {
    for line in 0..file.inf.line_count(section) {
        if !file.inf.has_key(section, line) || !file.inf.raw(section, line, 0).is_some_and(|key| inf::is(key, name)) {
            continue;
        }
        for field in 1..=file.inf.field_count(section, line).unwrap_or(0) {
            let value = file.field(section, line, field)?;
            if !value.is_empty() {
                each(&value)?;
            }
        }
    }
    Ok(())
}

/// The files of one installation: where they come from and go to.
struct Files<'a> {
    file: &'a InfFile,
    /// The INF that lays the disks out.
    layout: &'a InfFile,
    root: Units,
    style: u32,
    queue: &'a Queue,
}

impl Files<'_> {
    /// The folder the files of a section go to.
    fn target(&self, section: Option<&[u16]>) -> Result<Units, Error> {
        let to = self.file.inf.destination(section);
        let folder = self.file.folder(to.dir)?;
        match to.line {
            Some((s, line)) => path(&folder, &self.file.field(s, line, 2)?),
            None => Ok(folder),
        }
    }

    /// Where a file is, and the cabinet it may be in instead.
    fn source(&self, name: &[u16]) -> Result<(Units, Option<Units>), Error> {
        let Some(origin) = self.layout.inf.origin(name, ARCH) else { return Ok((path(&self.root, name)?, None)) };
        let (s, line) = origin.file;
        let mut folder = join(&[&self.root])?;
        let mut cabinet = None;
        if let Some((s, line)) = origin.disk {
            if self.style & style::SOURCEPATH_ABSOLUTE == 0 {
                folder = path(&folder, trim(&self.layout.field(s, line, 4)?))?;
            }
            let tag = self.layout.field(s, line, 2)?;
            if is_cabinet(&tag) {
                cabinet = Some(path(&folder, &tag)?);
            }
        }
        let under = path(&folder, trim(&self.layout.field(s, line, 2)?))?;
        Ok((path(&under, name)?, cabinet))
    }

    fn copy(&self, folder: &[u16], target: &[u16], source: &[u16], flags: u32) -> Result<(), Error> {
        let (from, cabinet) = self.source(if source.is_empty() { target } else { source })?;
        self.queue.copy(from, cabinet, path(folder, target)?, copy_style(flags, self.style))
    }

    /// Queue what `section` asks for.
    fn section(&self, section: u32) -> Result<(), Error> {
        directive(self.file, section, "CopyFiles", |value| {
            // A file by its own name.
            if let [at, name @ ..] = value
                && *at == b'@' as u16
            {
                return self.copy(&self.target(None)?, name, &[], 0);
            }
            let folder = self.target(Some(value))?;
            self.lines(value, |s, line| {
                let field = |n| self.file.field(s, line, n);
                let flags = self.file.inf.int(s, line, 4).unwrap_or(0) as u32;
                self.copy(&folder, &field(1)?, &field(2)?, flags)
            })
        })?;
        directive(self.file, section, "RenFiles", |value| {
            let folder = self.target(Some(value))?;
            self.lines(value, |s, line| {
                let field = |n| path(&folder, &self.file.field(s, line, n)?);
                self.queue.rename(field(2)?, field(1)?)
            })
        })?;
        directive(self.file, section, "DelFiles", |value| {
            let folder = self.target(Some(value))?;
            self.lines(value, |s, line| self.queue.delete(path(&folder, &self.file.field(s, line, 1)?)?))
        })
    }

    /// The lines of the section a directive names; there may be none of it.
    fn lines(&self, name: &[u16], mut each: impl FnMut(u32, u32) -> Result<(), Error>) -> Result<(), Error> {
        let Some(s) = self.file.inf.section(name) else { return Ok(()) };
        (0..self.file.inf.line_count(s)).try_for_each(|line| each(s, line))
    }
}

/// A folder of an INF without the backslash some write in front.
fn trim(folder: &[u16]) -> &[u16] {
    folder.strip_prefix(&[BACKSLASH]).unwrap_or(folder)
}

/// Refuse a section with a directive that is not here, if the caller wants it.
fn check(file: &InfFile, section: u32, parts: u32) -> Result<(), Error> {
    ABSENT.iter().filter(|(part, _)| part & parts != 0).try_for_each(|(_, name)| {
        directive(file, section, name, |_| {
            log(&[b"setupapi.dll: limit inf-directives: an INF asks for ", name.as_bytes()]);
            Err(Error::NotImplemented)
        })
    })
}

/// What `SetupInstallFromInfSection` is asked for.
struct Install {
    owner: Hwnd,
    inf: HInf,
    section: Chars,
    parts: u32,
    relative: HKey,
    root: Chars,
    style: u32,
    callback: FnPtr<Callback>,
    context: GuestPtr<Context>,
    width: Width,
}

impl Install {
    fn run(&self) -> Result<(), Error> {
        let file = self.inf.file()?;
        let section = file.inf.section(&wanted(self.section)?).ok_or(Error::SectionNotFound)?;
        check(&file, section, self.parts)?;
        if self.parts & part::FILES != 0 {
            let callback = self.callback.get().ok_or(Error::InvalidParameter)?;
            let queue = Queue::new();
            queue_files(&file, &file, section, self.root, self.style, &queue)?;
            queue.commit(self.owner, &Listener { callback, context: self.context, width: self.width })?;
        }
        if self.parts & part::REGISTRY != 0 {
            registry::install(&file, section, self.relative)?;
        }
        Ok(())
    }
}

fn queue_files(
    file: &InfFile,
    layout: &InfFile,
    section: u32,
    root: Chars,
    style: u32,
    queue: &Queue,
) -> Result<(), Error> {
    let root = match given(root)? {
        Some(root) => root,
        None => join(&[&file.folder])?,
    };
    Files { file, layout, root, style, queue }.section(section)
}

/// `BOOL SetupInstallFromInfSectionW(HWND Owner, HINF, PCWSTR SectionName, UINT
/// Flags, HKEY RelativeKeyRoot, PCWSTR SourceRootPath, UINT CopyFlags,
/// PSP_FILE_CALLBACK_W MsgHandler, PVOID Context, HDEVINFO, PSP_DEVINFO_DATA)`:
/// the device is not used.
#[unsafe(no_mangle)]
pub extern "system" fn SetupInstallFromInfSectionW(
    owner: Hwnd,
    inf: HInf,
    section: GuestPtr<u16>,
    parts: u32,
    relative: HKey,
    root: GuestPtr<u16>,
    style: u32,
    callback: FnPtr<Callback>,
    context: GuestPtr<Context>,
    _devices: HDevInfo,
    _device: GuestPtr<DevInfoData>,
) -> u32 {
    let (section, root, width) = (Chars::Wide(section), Chars::Wide(root), Width::Wide);
    bool_of(Install { owner, inf, section, parts, relative, root, style, callback, context, width }.run())
}

#[unsafe(no_mangle)]
pub extern "system" fn SetupInstallFromInfSectionA(
    owner: Hwnd,
    inf: HInf,
    section: GuestPtr<u8>,
    parts: u32,
    relative: HKey,
    root: GuestPtr<u8>,
    style: u32,
    callback: FnPtr<Callback>,
    context: GuestPtr<Context>,
    _devices: HDevInfo,
    _device: GuestPtr<DevInfoData>,
) -> u32 {
    let (section, root, width) = (Chars::Ansi(section), Chars::Ansi(root), Width::Ansi);
    bool_of(Install { owner, inf, section, parts, relative, root, style, callback, context, width }.run())
}

fn queue_section(inf: HInf, layout: HInf, queue: HQueue, section: Chars, root: Chars, style: u32) -> u32 {
    let queued = || {
        let file = inf.file()?;
        let layout = if layout.is_null() { file.clone() } else { layout.file()? };
        let section = file.inf.section(&wanted(section)?).ok_or(Error::SectionNotFound)?;
        queue_files(&file, &layout, section, root, style, &*queue.queue()?)
    };
    bool_of(queued())
}

/// `BOOL SetupInstallFilesFromInfSectionW(HINF, HINF LayoutInfHandle, HSPFILEQ,
/// PCWSTR SectionName, PCWSTR SourceRootPath, UINT CopyFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupInstallFilesFromInfSectionW(
    inf: HInf,
    layout: HInf,
    queue: HQueue,
    section: GuestPtr<u16>,
    root: GuestPtr<u16>,
    style: u32,
) -> u32 {
    queue_section(inf, layout, queue, Chars::Wide(section), Chars::Wide(root), style)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetupInstallFilesFromInfSectionA(
    inf: HInf,
    layout: HInf,
    queue: HQueue,
    section: GuestPtr<u8>,
    root: GuestPtr<u8>,
    style: u32,
) -> u32 {
    queue_section(inf, layout, queue, Chars::Ansi(section), Chars::Ansi(root), style)
}

/// Where `SetupCopyOEMInf` says the INF went: its path, the buffer's characters,
/// how many it takes, and the file's name in the buffer.
type Destination = (Chars, u32, GuestPtr<u32>, GuestPtr<Param>);

fn copy_inf(name: Chars, style: u32, (to, size, required, component): Destination) -> Result<(), Error> {
    const FILE_EXISTS: Error = Error::Other(guest_common::win32::Win32(80));
    /// `SP_COPY_OEMINF_CATALOG_ONLY`: there are no catalogues here.
    const CATALOG_ONLY: u32 = 0x4_0000;
    let source = files::full(&wanted(name)?)?;
    let bytes = files::read(&source)?;
    let folder = path(&files::windows_folder()?, &ascii("INF")?)?;
    // The first number that is free, or that has this very file.
    let mut target = empty();
    let mut there = false;
    for n in 0..=0xFFFFu32 {
        let mut digits = [0u16; 5];
        let mut left = n;
        let first = (0..5).rev().find(|&i| {
            digits[i] = b'0' as u16 + (left % 10) as u16;
            left /= 10;
            left == 0
        });
        let file = join(&[&ascii("oem")?, &digits[first.unwrap_or(0)..], &ascii(".inf")?])?;
        target = path(&folder, &file)?;
        if !files::exists(&target)? {
            break;
        }
        if files::read(&target)? == bytes {
            there = true;
            break;
        }
    }
    if !there && style & (style::REPLACEONLY | CATALOG_ONLY) != 0 {
        return Err(Error::FileNotFound);
    }
    if !there {
        files::make_folder_of(&target)?;
        done(k::CopyFileW(start_of(&z(&source)?), start_of(&z(&target)?), 1))?;
    }
    if !to.is_null() || !required.is_null() {
        give(&target, to, size, required)?;
    }
    if !component.is_null() && !to.is_null() {
        // The name's place counts the characters of the folder in front.
        let front = &target[..folder.len() + 1];
        component.write(match to {
            Chars::Wide(to) => to.add(front.len()).arg(),
            Chars::Ansi(to) => {
                let n = k::WideCharToMultiByte(
                    0,
                    0,
                    start_of(front),
                    front.len() as i32,
                    GuestPtr::null(),
                    0,
                    GuestPtr::null(),
                    GuestPtr::null(),
                );
                to.add(n as usize).arg()
            }
        });
    }
    if there && style & style::NOOVERWRITE != 0 {
        return Err(FILE_EXISTS);
    }
    if style & style::DELETESOURCE != 0 {
        k::DeleteFileW(start_of(&z(&source)?));
    }
    Ok(())
}

/// `BOOL SetupCopyOEMInfW(PCWSTR SourceInfFileName, PCWSTR
/// OEMSourceMediaLocation, DWORD OEMSourceMediaType, DWORD CopyStyle, PWSTR
/// DestinationInfFileName, DWORD Size, PDWORD RequiredSize, PWSTR
/// *DestinationInfFileNameComponent)`: into `%windir%\INF` as `oem<n>.inf`.
/// Where the INF came from is not kept, and its catalogue is not installed.
#[unsafe(no_mangle)]
pub extern "system" fn SetupCopyOEMInfW(
    name: GuestPtr<u16>,
    _location: GuestPtr<u16>,
    _kind: u32,
    style: u32,
    to: GuestPtr<u16>,
    size: u32,
    required: GuestPtr<u32>,
    component: GuestPtr<Param>,
) -> u32 {
    bool_of(copy_inf(Chars::Wide(name), style, (Chars::Wide(to), size, required, component)))
}

#[unsafe(no_mangle)]
pub extern "system" fn SetupCopyOEMInfA(
    name: GuestPtr<u8>,
    _location: GuestPtr<u8>,
    _kind: u32,
    style: u32,
    to: GuestPtr<u8>,
    size: u32,
    required: GuestPtr<u32>,
    component: GuestPtr<Param>,
) -> u32 {
    bool_of(copy_inf(Chars::Ansi(name), style, (Chars::Ansi(to), size, required, component)))
}
