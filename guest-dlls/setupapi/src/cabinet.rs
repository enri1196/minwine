//! `SetupIterateCabinet` (Learn): the files of a cabinet, one after the other,
//! to a function of the program's that says where each goes. `crates/cab` reads
//! the cabinet; its lists and zune-inflate name no allocator, so this DLL has a
//! global one (D1627).

use cab::{Cabinet, Entry, NAME_IS_UTF};
use guest_common::log::log;
use nt_types::Ptr;
use nt_types::abi::{CabinetInfo, FileInCabinet, FilePaths};

use crate::error::{Error, bool_of};
use crate::files;
use crate::imports::ProcessHeap;
use crate::ptr::{FnPtr, GuestFn, GuestPtr, start_of_mut};
use crate::text::{BACKSLASH, Chars};
use crate::units::{self, Text, Units, Width, wanted};

#[global_allocator]
static HEAP: ProcessHeap = ProcessHeap::new();

/// What the caller of a function with a [`Callback`] has it called with: its own.
pub enum Context {}

/// A parameter of a notification.
pub type Param = Ptr; // raw-address: a number or a pointer, as the notification says

/// `PSP_FILE_CALLBACK`: the caller's context, an `SPFILENOTIFY_*` and its two
/// parameters.
pub type Callback = extern "system" fn(GuestPtr<Context>, u32, Param, Param) -> u32;

/// `SPFILENOTIFY_*` of a cabinet.
mod tell {
    pub const CABINET_INFO: u32 = 0x10;
    pub const FILE_IN_CABINET: u32 = 0x11;
    pub const FILE_EXTRACTED: u32 = 0x13;
}

/// `FILEOP_*`, what the program answers for a file.
const ABORT: u32 = 0;
const DO_IT: u32 = 1;
const SKIP: u32 = 2;

/// The characters of a `FILE_IN_CABINET_INFO` with its `FullTargetName`, in
/// 16-bit units: enough for both widths, and aligned for the pointer in front.
#[repr(C, align(8))]
struct Record([u16; Self::UNITS]);

impl Record {
    const UNITS: usize = FileInCabinet::TARGET / 2 + FileInCabinet::TARGET_ROOM;

    /// What the program wrote as the target's name.
    fn target(&mut self, width: Width) -> Result<Units, Error> {
        let at = start_of_mut(&mut self.0).cast::<u8>().add(FileInCabinet::TARGET);
        // The program's name ends within the array, or here.
        let last = FileInCabinet::TARGET_ROOM - 1;
        match width {
            Width::Ansi => {
                at.add(last).write(0);
                wanted(Chars::Ansi(at))
            }
            Width::Wide => {
                at.cast::<u16>().add(last).write(0);
                wanted(Chars::Wide(at.cast()))
            }
        }
    }
}

fn error_of(e: cab::CabError) -> Error {
    match e {
        cab::CabError::NoMemory => Error::NotEnoughMemory,
        cab::CabError::Spanned => {
            log(&[b"setupapi.dll: limit cabinet-sets: a cabinet that is part of a set is not read"]);
            Error::NotImplemented
        }
        _ => Error::InvalidData,
    }
}

fn name_of(entry: &Entry) -> Result<Units, Error> {
    const CP_UTF8: u32 = 65001;
    units::from_ansi(&entry.bytes, if entry.attributes & NAME_IS_UTF != 0 { CP_UTF8 } else { 0 })
}

/// Take `wanted`'s file out of the cabinet `name` into `to`.
pub fn extract(name: &[u16], file: &[u16], to: &[u16]) -> Result<(), Error> {
    let bytes = files::read(name)?;
    let cabinet = Cabinet::parse(&bytes).map_err(error_of)?;
    for entry in cabinet.files() {
        if inf::same(&name_of(entry)?, file) {
            let folder = cabinet.folder(entry.folder).map_err(error_of)?;
            return write(entry, &folder, to);
        }
    }
    Err(Error::FileNotFound)
}

fn write(entry: &Entry, folder: &[u8], to: &[u16]) -> Result<(), Error> {
    let data = entry.range().and_then(|r| folder.get(r)).ok_or(Error::InvalidData)?;
    files::write(to, data, entry.date, entry.time, entry.attributes)
}

fn iterate(name: Units, width: Width, callback: GuestFn<Callback>, context: GuestPtr<Context>) -> Result<(), Error> {
    let name = files::full(&name)?;
    let bytes = files::read(&name)?;
    let cabinet = Cabinet::parse(&bytes).map_err(error_of)?;
    let header = cab::Header::read(&bytes).map_err(error_of)?;
    let split = name.iter().rposition(|&u| u == BACKSLASH).map_or(0, |at| at + 1);
    let (path, file, none) =
        (Text::new(&name[..split], width)?, Text::new(&name[split..], width)?, Text::new(&[], width)?);
    let mut about = CabinetInfo {
        path: path.arg(),
        file: file.arg(),
        disk: none.arg(),
        set_id: header.set_id,
        number: header.index,
    };
    let answered =
        |answer: u32| if answer == 0 { Ok(()) } else { Err(Error::Other(guest_common::win32::Win32(answer))) };
    answered(callback.call((context, tell::CABINET_INFO, GuestPtr::of(&mut about).arg(), 0)))?;
    let whole = Text::new(&name, width)?;
    // The folder last decompressed: the files of one follow each other.
    let mut kept: Option<(u16, alloc::vec::Vec<u8>)> = None;
    for entry in cabinet.files() {
        let inside = Text::new(&name_of(entry)?, width)?;
        let mut record = Record([0; Record::UNITS]);
        let at = start_of_mut(&mut record.0).cast::<FileInCabinet>();
        at.write(FileInCabinet {
            name: inside.arg(),
            size: entry.size,
            error: 0,
            date: entry.date,
            time: entry.time,
            attributes: entry.attributes,
        });
        match callback.call((context, tell::FILE_IN_CABINET, at.arg(), whole.arg())) {
            DO_IT => {}
            SKIP => continue,
            // Which error Windows leaves is not known.
            ABORT => return Err(Error::Cancelled),
            _ => return Err(Error::InvalidParameter),
        }
        let target = files::full(&record.target(width)?)?;
        if kept.as_ref().is_none_or(|(folder, _)| *folder != entry.folder) {
            // The last folder's memory goes first.
            drop(kept.take());
            kept = Some((entry.folder, cabinet.folder(entry.folder).map_err(error_of)?));
        }
        let written = write(entry, kept.as_ref().map_or(&[][..], |(_, all)| all), &target);
        let target = Text::new(&target, width)?;
        let mut paths = FilePaths {
            target: target.arg(),
            source: whole.arg(),
            error: written.map_or_else(Error::code, |()| 0),
            flags: 0,
        };
        answered(callback.call((context, tell::FILE_EXTRACTED, GuestPtr::of(&mut paths).arg(), 0)))?;
        written?;
    }
    Ok(())
}

fn start(name: Chars, width: Width, callback: FnPtr<Callback>, context: GuestPtr<Context>) -> u32 {
    let callback = callback.get().ok_or(Error::InvalidParameter);
    bool_of(callback.and_then(|callback| iterate(wanted(name)?, width, callback, context)))
}

/// `BOOL SetupIterateCabinetW(PCWSTR CabinetFile, DWORD Reserved,
/// PSP_FILE_CALLBACK_W MsgHandler, PVOID Context)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupIterateCabinetW(
    name: GuestPtr<u16>,
    _reserved: u32,
    callback: FnPtr<Callback>,
    context: GuestPtr<Context>,
) -> u32 {
    start(Chars::Wide(name), Width::Wide, callback, context)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetupIterateCabinetA(
    name: GuestPtr<u8>,
    _reserved: u32,
    callback: FnPtr<Callback>,
    context: GuestPtr<Context>,
) -> u32 {
    start(Chars::Ansi(name), Width::Ansi, callback, context)
}
