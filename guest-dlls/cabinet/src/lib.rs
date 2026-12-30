//! Our cabinet.dll (M11, D1627): the File Decompression Interface of `fdi.h`,
//! which takes files out of a cabinet through functions of the caller's (Learn,
//! "FDICreate", "FDICopy", "FDIIsCabinet", "FDIDestroy"). `crates/cab` reads the
//! cabinet: stored, MSZIP and LZX data.
//!
//! The cabinet is read whole, and a folder decompressed whole when its first
//! file is wanted. The caller's memory functions hold the `HFDI` alone; the
//! rest is the process heap's.
//!
//! Not here (`docs/status.md`): a cabinet that is a part of a set, Quantum data,
//! the FCI functions that write cabinets, and the Compression API of Windows 8.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod error;
mod imports;

use alloc::vec::Vec;

use cab::{Cabinet, Entry, Header};
use guest_common::log::log;
use guest_common::ptr::{FnPtr, GuestFn, GuestPtr, start_of, start_of_mut};
use nt_types::Ptr;
use nt_types::abi::{CabErf, FdiCabinetInfo, FdiContext, FdiNotification};

use error::{Error, R};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

// Each function at its `exports.def` ordinal, by which setup programs import it.
guest_common::own_entry! { FDICreate, FDIIsCabinet, FDICopy, FDIDestroy }

/// The memory of `crates/cab` and zune-inflate, which name no allocator.
#[global_allocator]
static HEAP: imports::ProcessHeap = imports::ProcessHeap::new();

/// A file handle of the caller's `pfnopen`, or of its `fdintCOPY_FILE`.
type File = Ptr;
/// -1, a function's failure.
const FAILED: File = File::MAX;

/// `PFNALLOC`.
type Alloc = extern "C" fn(u32) -> GuestPtr<FdiContext>;
/// `PFNFREE`.
type Free = extern "C" fn(GuestPtr<FdiContext>);
/// `PFNOPEN`: the path, `_O_*` flags and `_S_*` mode.
type Open = extern "C" fn(GuestPtr<u8>, i32, i32) -> File;
/// `PFNREAD` and `PFNWRITE`.
type Transfer = extern "C" fn(File, GuestPtr<u8>, u32) -> u32;
/// `PFNCLOSE`.
type Close = extern "C" fn(File) -> i32;
/// `PFNSEEK`: the distance, from where `SEEK_*` says.
type Seek = extern "C" fn(File, i32, i32) -> i32;
/// `PFNFDINOTIFY`.
type Notify = extern "C" fn(u32, GuestPtr<FdiNotification>) -> Ptr;

const SEEK_SET: i32 = 0;
const SEEK_CUR: i32 = 1;

/// `FDINOTIFICATIONTYPE`.
mod tell {
    pub const CABINET_INFO: u32 = 0;
    pub const COPY_FILE: u32 = 2;
    pub const CLOSE_FILE_INFO: u32 = 3;
}

/// "FDI", in an `HFDI`'s block while it is one.
const SIGNATURE: u32 = u32::from_le_bytes(*b"FDI\0");

/// The functions of an `HFDI`.
#[derive(Clone, Copy)]
struct Caller {
    at: GuestPtr<FdiContext>,
    given: FdiContext,
}

impl Caller {
    fn of(at: GuestPtr<FdiContext>) -> Option<Caller> {
        if at.is_null() {
            return None;
        }
        let given = at.read();
        (given.signature == SIGNATURE).then_some(Caller { at, given })
    }

    fn function<F: guest_common::ptr::Signature>(address: Ptr) -> GuestFn<F> {
        GuestFn::new(nt_types::wide(address))
    }

    fn open(&self, path: &[u8]) -> R<File> {
        /// `_O_BINARY` and `_O_RDONLY`.
        const READ: i32 = 0x8000;
        /// `_S_IREAD` and `_S_IWRITE`.
        const MODE: i32 = 0x180;
        match Self::function::<Open>(self.given.open).call((start_of(path), READ, MODE)) {
            FAILED => Err(Error::CabinetNotFound),
            file => Ok(file),
        }
    }

    fn close(&self, file: File) {
        Self::function::<Close>(self.given.close).call((file,));
    }

    /// Up to `into.len()` bytes: how many there were.
    fn read(&self, file: File, into: &mut [u8]) -> R<usize> {
        let read = Self::function::<Transfer>(self.given.read);
        let mut done = 0;
        while done < into.len() {
            let left = &mut into[done..];
            let n = read.call((file, start_of_mut(left), left.len() as u32));
            match n as usize {
                0 => break,
                n if n <= left.len() => done += n,
                _ => return Err(Error::CorruptCabinet),
            }
        }
        Ok(done)
    }

    fn write(&self, file: File, bytes: &[u8]) -> R<()> {
        // What FDI gives at a time: a block's output at most.
        for part in bytes.chunks(cab::BLOCK) {
            let n = part.len() as u32;
            if Self::function::<Transfer>(self.given.write).call((file, start_of(part), n)) != n {
                return Err(Error::TargetFile);
            }
        }
        Ok(())
    }

    fn seek(&self, file: File, distance: i32, from: i32) -> i32 {
        Self::function::<Seek>(self.given.seek).call((file, distance, from))
    }

    /// The header of the cabinet where the file stands, which is there again
    /// afterwards.
    fn header(&self, file: File) -> R<Header> {
        let start = self.seek(file, 0, SEEK_CUR);
        let mut bytes = [0u8; Header::BYTES];
        let read = self.read(file, &mut bytes);
        self.seek(file, start, SEEK_SET);
        let read = read?;
        Header::read(&bytes[..read]).map_err(|_| Error::NotACabinet)
    }

    /// The whole cabinet.
    fn cabinet(&self, file: File) -> R<Vec<u8>> {
        let size = self.header(file)?.size as usize;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(size).map_err(|_| Error::AllocFail)?;
        bytes.resize(size, 0);
        if self.read(file, &mut bytes)? != size {
            return Err(Error::CorruptCabinet);
        }
        Ok(bytes)
    }

    /// The `BOOL` of a result, an error in the caller's `ERF`. A success leaves
    /// that alone: programs give `FDICreate` one on a stack that is gone by the
    /// next call, so a write there breaks them (D1627).
    fn answer(&self, r: R<()>) -> u32 {
        let erf = GuestPtr::<CabErf>::new(nt_types::wide(self.given.erf));
        if let Err(e) = r
            && !erf.is_null()
        {
            erf.write(CabErf { oper: e as i32, kind: 0, error: 1 });
        }
        r.is_ok().into()
    }
}

/// `HFDI FDICreate(PFNALLOC, PFNFREE, PFNOPEN, PFNREAD, PFNWRITE, PFNCLOSE,
/// PFNSEEK, int cpuType, PERF)`: the processor's type says nothing any more.
pub extern "C" fn FDICreate(
    alloc: FnPtr<Alloc>,
    free: FnPtr<Free>,
    open: FnPtr<Open>,
    read: FnPtr<Transfer>,
    write: FnPtr<Transfer>,
    close: FnPtr<Close>,
    seek: FnPtr<Seek>,
    _cpu: i32,
    erf: GuestPtr<CabErf>,
) -> GuestPtr<FdiContext> {
    let ptr = nt_types::narrow;
    let given = FdiContext {
        signature: SIGNATURE,
        alloc: ptr(alloc.addr()),
        free: ptr(free.addr()),
        open: ptr(open.addr()),
        read: ptr(read.addr()),
        write: ptr(write.addr()),
        close: ptr(close.addr()),
        seek: ptr(seek.addr()),
        erf: erf.arg(),
    };
    if !erf.is_null() {
        erf.write(CabErf::default());
    }
    let at = alloc.get().map_or(GuestPtr::null(), |f| f.call((size_of::<FdiContext>() as u32,)));
    if at.is_null() {
        if !erf.is_null() {
            erf.write(CabErf { oper: Error::AllocFail as i32, kind: 0, error: 1 });
        }
        return at;
    }
    at.write(given);
    at
}

/// `BOOL FDIDestroy(HFDI)`
pub extern "C" fn FDIDestroy(fdi: GuestPtr<FdiContext>) -> u32 {
    let Some(caller) = Caller::of(fdi) else { return 0 };
    caller.at.write(FdiContext::default());
    Caller::function::<Free>(caller.given.free).call((caller.at,));
    1
}

/// `BOOL FDIIsCabinet(HFDI, INT_PTR hf, PFDICABINETINFO)`: a cabinet of
/// another version than 1.3 is one, with `FDIERROR_UNKNOWN_CABINET_VERSION`. That
/// a file is no cabinet is an answer, and not told in the `ERF`: InstallShield's
/// setups ask of their `.msi` when theirs is gone (D1627).
pub extern "C" fn FDIIsCabinet(fdi: GuestPtr<FdiContext>, file: File, info: GuestPtr<FdiCabinetInfo>) -> u32 {
    let Some(caller) = Caller::of(fdi) else { return 0 };
    let header = caller.header(file).and_then(|h| match h.version {
        (1, 3) => Ok(h),
        _ => Err(Error::UnknownCabinetVersion),
    });
    if header == Err(Error::NotACabinet) {
        return 0;
    }
    caller.answer(header.map(|h| {
        if !info.is_null() {
            info.write(FdiCabinetInfo {
                size: h.size,
                folders: h.folders,
                files: h.files,
                set_id: h.set_id,
                index: h.index,
                reserve: h.reserve.into(),
                has_previous: h.previous.into(),
                has_next: h.next.into(),
            });
        }
    }))
}

/// A NUL-terminated string's bytes, the NUL not among them.
fn bytes_of(text: GuestPtr<u8>) -> R<Vec<u8>> {
    let mut out = Vec::new();
    if text.is_null() {
        return Ok(out);
    }
    for c in (0..).map(|i| text.add(i).read()).take_while(|&c| c != 0) {
        out.try_reserve(1).map_err(|_| Error::AllocFail)?;
        out.push(c);
    }
    Ok(out)
}

fn with_nul(mut text: Vec<u8>) -> R<Vec<u8>> {
    text.try_reserve(1).map_err(|_| Error::AllocFail)?;
    text.push(0);
    Ok(text)
}

/// One `FDICopy`.
struct Copy<'a> {
    caller: &'a Caller,
    notify: GuestFn<Notify>,
    user: Ptr,
}

impl Copy<'_> {
    /// Tell the caller: its answer, -1 of which ends the copy.
    fn tell(&self, what: u32, about: FdiNotification) -> R<Ptr> {
        let mut about = FdiNotification { user: self.user, ..about };
        match self.notify.call((what, GuestPtr::of(&mut about))) {
            FAILED => Err(Error::UserAbort),
            answer => Ok(answer),
        }
    }

    fn file(&self, entry: &Entry, data: impl FnOnce() -> R<Vec<u8>>, kept: &mut Option<(u16, Vec<u8>)>) -> R<()> {
        /// `_A_EXEC`: run it after the extraction.
        const EXEC: u16 = 0x40;
        let name = with_nul(entry.bytes.clone())?;
        let about = FdiNotification {
            cb: entry.size as i32,
            psz1: start_of(&name).arg(),
            date: entry.date,
            time: entry.time,
            attributes: entry.attributes,
            folder: entry.folder,
            ..Default::default()
        };
        let target = self.tell(tell::COPY_FILE, about)?;
        if target == 0 {
            return Ok(());
        }
        let written = || {
            if kept.as_ref().is_none_or(|(folder, _)| *folder != entry.folder) {
                // The last folder's memory goes first.
                *kept = None;
                *kept = Some((entry.folder, data()?));
            }
            let all = kept.as_ref().map_or(&[][..], |(_, all)| all);
            let bytes = entry.range().and_then(|r| all.get(r)).ok_or(Error::CorruptCabinet)?;
            self.caller.write(target, bytes)
        };
        if let Err(e) = written() {
            self.caller.close(target);
            return Err(e);
        }
        // The caller closes the file, whatever it answers.
        let run = i32::from(entry.attributes & EXEC != 0);
        let about = FdiNotification { cb: run, file: target, attributes: entry.attributes & !EXEC, ..about };
        match self.tell(tell::CLOSE_FILE_INFO, about)? {
            0 => Err(Error::UserAbort),
            _ => Ok(()),
        }
    }

    fn all(&self, bytes: &[u8], path: &[u8]) -> R<()> {
        let header = Header::read(bytes)?;
        let cabinet = Cabinet::parse(bytes)?;
        // No next cabinet, and no disk that holds it.
        let none = [0u8];
        let about = FdiNotification {
            psz1: start_of(&none).arg(),
            psz2: start_of(&none).arg(),
            psz3: start_of(path).arg(),
            set_id: header.set_id,
            index: header.index,
            ..Default::default()
        };
        self.tell(tell::CABINET_INFO, about)?;
        let mut kept = None;
        for entry in cabinet.files() {
            self.file(entry, || Ok(cabinet.folder(entry.folder)?), &mut kept)?;
        }
        Ok(())
    }
}

fn copy(caller: &Caller, name: GuestPtr<u8>, path: GuestPtr<u8>, notify: FnPtr<Notify>, user: Ptr) -> R<()> {
    let notify = notify.get().ok_or(Error::UserAbort)?;
    let path = bytes_of(path)?;
    let mut whole = path.clone();
    whole.extend_from_slice(&bytes_of(name)?);
    let whole = with_nul(whole)?;
    let file = caller.open(&whole)?;
    let bytes = caller.cabinet(file);
    caller.close(file);
    let r = Copy { caller, notify, user }.all(&bytes?, &with_nul(path)?);
    if let Err(Error::Spanned) = r {
        log(&[
            b"cabinet.dll: limit cabinet-sets: a cabinet that is part of a set is not read: ",
            &whole[..whole.len() - 1],
        ]);
    }
    r
}

/// `BOOL FDICopy(HFDI, char *pszCabinet, char *pszCabPath, int flags,
/// PFNFDINOTIFY, PFNFDIDECRYPT, void *pvUser)`: the path ends with its
/// separator. The flags and the decryption function are not used (Learn).
pub extern "C" fn FDICopy(
    fdi: GuestPtr<FdiContext>,
    cabinet: GuestPtr<u8>,
    path: GuestPtr<u8>,
    _flags: i32,
    notify: FnPtr<Notify>,
    _decrypt: Ptr,
    user: Ptr,
) -> u32 {
    let Some(caller) = Caller::of(fdi) else { return 0 };
    caller.answer(copy(&caller, cabinet, path, notify, user))
}
