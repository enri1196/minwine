//! Which file of an INF goes where: `[DestinationDirs]`, `[SourceDisksFiles]`
//! and `[SourceDisksNames]` (Learn, "INF CopyFiles Directive" and the
//! reference of each section), and what a copy's flags ask of
//! `SetupInstallFile`.

use crate::{Alloc, Inf, is, number};

/// The architecture whose decorated sections come before the plain ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    X86,
    Amd64,
}

/// The directory of a system's own files, `%11%`: where files go that
/// `[DestinationDirs]` says nothing of.
pub const SYSTEM: u32 = 11;

/// Where the files of a section go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Destination {
    /// The directory's number.
    pub dir: u32,
    /// The section and line whose second value is the folder under it.
    pub line: Option<(u32, u32)>,
}

/// Where a file is copied from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origin {
    /// The line of `[SourceDisksFiles]`: `file = disk[,subfolder[,size]]`.
    pub file: (u32, u32),
    /// The line of `[SourceDisksNames]`:
    /// `disk = description[,tag or cabinet[,unused[,path[,flags]]]]`.
    pub disk: Option<(u32, u32)>,
}

impl<A: Alloc> Inf<A> {
    /// The number in a line's field.
    pub fn int(&self, section: u32, line: u32, field: u32) -> Option<i32> {
        self.raw(section, line, field).and_then(number)
    }

    /// Where the files of the `CopyFiles`, `DelFiles` or `RenFiles` section
    /// `section` go; `None` stands for a file named by the directive itself
    /// (`@file`).
    pub fn destination(&self, section: Option<&[u16]>) -> Destination {
        let own = section.and_then(|name| {
            let s = self.section_named("DestinationDirs")?;
            Some((s, self.find(s, name, 0)?))
        });
        let line = own.or_else(|| self.find_named("DestinationDirs", "DefaultDestDir"));
        let dir = line.and_then(|(s, l)| self.int(s, l, 1)).map_or(SYSTEM, |n| n as u32);
        Destination { dir, line }
    }

    /// Where `file` comes from; `None` if the INF does not say, which means
    /// the folder of the INF itself.
    pub fn origin(&self, file: &[u16], arch: Arch) -> Option<Origin> {
        let (files, names) = match arch {
            Arch::X86 => ("SourceDisksFiles.x86", "SourceDisksNames.x86"),
            Arch::Amd64 => ("SourceDisksFiles.amd64", "SourceDisksNames.amd64"),
        };
        let (s, line) = [files, "SourceDisksFiles"].into_iter().find_map(|name| {
            let s = self.section_named(name)?;
            Some((s, self.find(s, file, 0)?))
        })?;
        let id = self.int(s, line, 1);
        let disk = [names, "SourceDisksNames"].into_iter().find_map(|name| {
            let s = self.section_named(name)?;
            let line = (0..self.line_count(s)).find(|&i| self.has_key(s, i) && self.int(s, i, 0) == id)?;
            Some((s, line))
        });
        Some(Origin { file: (s, line), disk })
    }
}

/// Whether a file of `[SourceDisksNames]` is a cabinet rather than a tag file.
pub fn is_cabinet(name: &[u16]) -> bool {
    name.len() > 4 && is(&name[name.len() - 4..], ".cab")
}

/// The `SP_COPY_*` styles of `setupapi.h`.
pub mod style {
    pub const DELETESOURCE: u32 = 0x1;
    pub const REPLACEONLY: u32 = 0x2;
    /// `SP_COPY_NEWER`, also `SP_COPY_NEWER_OR_SAME`.
    pub const NEWER: u32 = 0x4;
    pub const NOOVERWRITE: u32 = 0x8;
    pub const NODECOMP: u32 = 0x10;
    pub const LANGUAGEAWARE: u32 = 0x20;
    pub const SOURCE_ABSOLUTE: u32 = 0x40;
    pub const SOURCEPATH_ABSOLUTE: u32 = 0x80;
    pub const IN_USE_NEEDS_REBOOT: u32 = 0x100;
    pub const FORCE_IN_USE: u32 = 0x200;
    pub const NOSKIP: u32 = 0x400;
    pub const FORCE_NOOVERWRITE: u32 = 0x1000;
    pub const FORCE_NEWER: u32 = 0x2000;
    pub const WARNIFSKIP: u32 = 0x4000;
    pub const NEWER_ONLY: u32 = 0x1_0000;
}

/// The style of one file's copy: the caller's, with what the `COPYFLG_*`
/// value of the file's line in the INF asks.
pub fn copy_style(flags: u32, caller: u32) -> u32 {
    const MAP: [(u32, u32); 8] = [
        (0x1, style::WARNIFSKIP),
        (0x2, style::NOSKIP),
        (0x8, style::FORCE_IN_USE),
        (0x10, style::NOOVERWRITE),
        (0x20, style::NEWER),
        (0x40, style::NEWER_ONLY),
        (0x400, style::REPLACEONLY),
        (0x800, style::NODECOMP),
    ];
    /// `COPYFLG_NOVERSIONCHECK`.
    const NO_VERSION_CHECK: u32 = 0x4;
    let s = MAP.iter().filter(|(flag, _)| flags & flag != 0).fold(caller, |s, (_, style)| s | style);
    if flags & NO_VERSION_CHECK != 0 { s & !(style::NEWER | style::NEWER_ONLY | style::FORCE_NEWER) } else { s }
}
