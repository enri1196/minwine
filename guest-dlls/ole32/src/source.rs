//! Where a compound file's bytes are (D1318): a file, the program's
//! `ILockBytes`, or a snapshot of a file others may write too.

use com::hr;
use guest_common::invoke;
use guest_common::object::Com;
use guest_common::ptr::Arg64;
use nt_types::abi::{ILockBytesVtbl, StatStg};
use ole_core::{Bytes, cfb};

use crate::base::{HEAP, Vector, copied, text, with_nul, zeroed};
use crate::imports::{self as k, CoTaskBlock};
use crate::ptr::addr_of;

pub const GENERIC_READ: u32 = 0x8000_0000;
pub const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const INVALID_HANDLE: u64 = nt_types::wide_s(nt_types::narrow(u64::MAX));

/// `CreateFile`'s dispositions.
pub const CREATE_NEW: u32 = 1;
pub const CREATE_ALWAYS: u32 = 2;
pub const OPEN_EXISTING: u32 = 3;
pub const OPEN_ALWAYS: u32 = 4;

/// The `STG_E_*` of a Win32 error: the errors MS-DOS had keep their number
/// in the storage facility, the rest is an `HRESULT` of Win32's own.
pub fn stg_error(e: u32) -> u32 {
    match e {
        0 => hr::STG_E_UNKNOWN,
        // ERROR_FILE_EXISTS and ERROR_ALREADY_EXISTS.
        80 | 183 => hr::STG_E_FILEALREADYEXISTS,
        // ERROR_NOT_ENOUGH_MEMORY and ERROR_OUTOFMEMORY.
        8 | 14 => hr::STG_E_INSUFFICIENTMEMORY,
        // ERROR_HANDLE_DISK_FULL and ERROR_DISK_FULL.
        39 | 112 => hr::STG_E_MEDIUMFULL,
        // ERROR_INVALID_NAME.
        123 => hr::STG_E_INVALIDNAME,
        2 | 3 | 5 | 6 | 19 | 29 | 30 | 32 | 33 => hr::STG_E_INVALIDFUNCTION - 1 + e,
        _ => hr::from_win32(e),
    }
}

fn last() -> u32 {
    stg_error(k::GetLastError())
}

/// A file handle, closed with the value.
#[derive(Debug)]
pub struct Handle(u64);

impl Drop for Handle {
    fn drop(&mut self) {
        k::CloseHandle(self.0);
    }
}

/// An open file and its full path.
#[derive(Debug)]
pub struct Disk {
    handle: Handle,
    pub path: Vector<u16>,
}

/// How [`Disk::open`] opens.
#[derive(Clone, Copy, Debug)]
pub struct How {
    pub access: u32,
    pub share: u32,
    pub disposition: u32,
    pub delete: bool,
    pub unbuffered: bool,
}

pub fn full_path(name: &[u16]) -> Result<Vector<u16>, u32> {
    let name = with_nul(name)?;
    let mut n = 260u32;
    loop {
        let mut buf = copied(&[0u16; 0])?;
        buf.try_reserve(n as usize).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
        buf.resize(n as usize, 0);
        let got = k::GetFullPathNameW(name.as_ptr() as u64, n, buf.as_mut_ptr() as u64, 0);
        if got == 0 {
            return Err(last());
        }
        if got < n {
            buf.truncate(got as usize);
            return Ok(buf);
        }
        n = got + 1;
    }
}

/// A new name for a temporary file, in the user's directory for them.
pub fn temporary() -> Result<Vector<u16>, u32> {
    let mut dir = [0u16; 262];
    let n = k::GetTempPathW(262, addr_of(&mut dir));
    if n == 0 || n > 261 {
        return Err(hr::STG_E_PATHNOTFOUND);
    }
    let mut name = [0u16; 262];
    let mut prefix = [0x7E, 0x44, 0x46, 0]; // "~DF"
    if k::GetTempFileNameW(addr_of(&mut dir), addr_of(&mut prefix), 0, addr_of(&mut name)) == 0 {
        return Err(last());
    }
    text(addr_of(&mut name))
}

impl Disk {
    pub fn open(name: &[u16], how: How) -> Result<Disk, u32> {
        let path = full_path(name)?;
        let named = with_nul(&path)?;
        let delete = if how.delete { FILE_FLAG_DELETE_ON_CLOSE } else { 0 };
        let direct = if how.unbuffered { FILE_FLAG_NO_BUFFERING } else { 0 };
        let flags = FILE_ATTRIBUTE_NORMAL | delete | direct;
        let h = k::CreateFileW(named.as_ptr() as u64, how.access, how.share, 0, how.disposition, flags, 0);
        if h == INVALID_HANDLE || h == u64::MAX || h == u64::from(u32::MAX) {
            return Err(last());
        }
        Ok(Disk { handle: Handle(h), path })
    }

    fn seek(&self, to: u64) -> Result<(), u32> {
        if k::SetFilePointerEx(self.handle.0, to, 0, 0) == 0 { Err(last()) } else { Ok(()) }
    }

    /// The file's times: created, accessed, written.
    pub fn times(&self) -> [u64; 3] {
        let mut t = [0u64; 3];
        let at = addr_of(&mut t);
        k::GetFileTime(self.handle.0, at, at + 8, at + 16);
        t
    }

    pub fn set_times(&self, t: [Option<u64>; 3]) -> Result<(), u32> {
        set_times(self.handle.0, t)
    }
}

/// `SetFileTime`, a `None` left as it is.
fn set_times(h: u64, t: [Option<u64>; 3]) -> Result<(), u32> {
    let mut v = t.map(Option::unwrap_or_default);
    let at = |i: usize, v: &mut [u64; 3]| if t[i].is_some() { addr_of(v) + 8 * i as u64 } else { 0 };
    let (c, a, m) = (at(0, &mut v), at(1, &mut v), at(2, &mut v));
    if k::SetFileTime(h, c, a, m) == 0 { Err(last()) } else { Ok(()) }
}

impl Bytes for Disk {
    fn read_at(&mut self, at: u64, buf: &mut [u8]) -> Result<usize, u32> {
        self.seek(at)?;
        let mut done = 0;
        while done < buf.len() {
            let n = (buf.len() - done).min(1 << 30) as u32;
            let mut got = 0u32;
            if k::ReadFile(self.handle.0, buf[done..].as_mut_ptr() as u64, n, addr_of(&mut got), 0) == 0 {
                return Err(last());
            }
            if got == 0 {
                break;
            }
            done += got as usize;
        }
        Ok(done)
    }

    fn write_at(&mut self, at: u64, data: &[u8]) -> Result<(), u32> {
        self.seek(at)?;
        for part in data.chunks(1 << 30) {
            let mut put = 0u32;
            let n = part.len() as u32;
            if k::WriteFile(self.handle.0, part.as_ptr() as u64, n, addr_of(&mut put), 0) == 0 {
                return Err(last());
            }
            if put != n {
                return Err(hr::STG_E_MEDIUMFULL);
            }
        }
        Ok(())
    }

    fn size(&mut self) -> Result<u64, u32> {
        let mut n = 0u64;
        if k::GetFileSizeEx(self.handle.0, addr_of(&mut n)) == 0 { Err(last()) } else { Ok(n) }
    }

    fn set_size(&mut self, size: u64) -> Result<(), u32> {
        self.seek(size)?;
        if k::SetEndOfFile(self.handle.0) == 0 { Err(last()) } else { Ok(()) }
    }

    fn flush(&mut self) -> Result<(), u32> {
        if k::FlushFileBuffers(self.handle.0) == 0 { Err(last()) } else { Ok(()) }
    }
}

/// A file's contents as they were when it was opened. The transactions of
/// one opening do not see what others commit meanwhile; a commit writes
/// the whole image back.
#[derive(Debug)]
pub struct Image {
    bytes: Vector<u8>,
    home: Disk,
    /// The header's count of saves, when `home` was last read or written.
    saves: Option<u32>,
    /// A file made in transacted mode: nothing is written home before the
    /// first commit (Learn, `StgCreateDocfile`).
    held: bool,
}

const HEADER: usize = 512;

impl Image {
    /// What the file holds now.
    pub fn of(mut home: Disk) -> Result<Image, u32> {
        let bytes = read_all(&mut home)?;
        let saves = cfb::saves_of(&bytes);
        Ok(Image { bytes, home, saves, held: false })
    }

    /// Nothing yet, for a new compound file that will replace the one at
    /// `home` when it is committed.
    pub fn replacing(mut home: Disk) -> Result<Image, u32> {
        let saves = Image::saves_at(&mut home)?;
        Ok(Image { bytes: Vector::new_in(HEAP), home, saves, held: true })
    }

    fn saves_at(home: &mut Disk) -> Result<Option<u32>, u32> {
        let mut h = [0u8; HEADER];
        let n = home.read_at(0, &mut h)?;
        Ok(cfb::saves_of(&h[..n]))
    }

    /// Whether nobody else committed since: else `STG_E_NOTCURRENT`.
    fn is_current(&mut self) -> Result<(), u32> {
        if Image::saves_at(&mut self.home)? == self.saves { Ok(()) } else { Err(hr::STG_E_NOTCURRENT) }
    }
}

impl Bytes for Image {
    fn read_at(&mut self, at: u64, buf: &mut [u8]) -> Result<usize, u32> {
        let from = usize::try_from(at).unwrap_or(usize::MAX).min(self.bytes.len());
        let n = buf.len().min(self.bytes.len() - from);
        buf[..n].copy_from_slice(&self.bytes[from..from + n]);
        Ok(n)
    }

    fn write_at(&mut self, at: u64, data: &[u8]) -> Result<(), u32> {
        let from = usize::try_from(at).map_err(|_| hr::STG_E_MEDIUMFULL)?;
        let end = from.checked_add(data.len()).ok_or(hr::STG_E_MEDIUMFULL)?;
        if end > self.bytes.len() {
            self.set_size(end as u64)?;
        }
        self.bytes[from..end].copy_from_slice(data);
        Ok(())
    }

    fn size(&mut self) -> Result<u64, u32> {
        Ok(self.bytes.len() as u64)
    }

    fn set_size(&mut self, size: u64) -> Result<(), u32> {
        let n = usize::try_from(size).map_err(|_| hr::STG_E_MEDIUMFULL)?;
        let more = n.saturating_sub(self.bytes.len());
        self.bytes.try_reserve(more).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
        self.bytes.resize(n, 0);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), u32> {
        if self.held {
            return Ok(());
        }
        self.home.write_at(0, &self.bytes)?;
        self.home.set_size(self.bytes.len() as u64)?;
        self.home.flush()?;
        self.saves = cfb::saves_of(&self.bytes);
        Ok(())
    }
}

/// The program's `ILockBytes`.
#[derive(Debug)]
pub struct Program(pub Com);

impl Program {
    fn stat(&self, flag: u32) -> Result<StatStg, u32> {
        let mut st = StatStg::default();
        invoke!(self.0.addr(), ILockBytesVtbl.stat(addr_of(&mut st), flag))?;
        Ok(st)
    }
}

impl Bytes for Program {
    fn read_at(&mut self, at: u64, buf: &mut [u8]) -> Result<usize, u32> {
        let mut done = 0;
        while done < buf.len() {
            let n = (buf.len() - done).min(1 << 30) as u32;
            let mut got = 0u32;
            let to = buf[done..].as_mut_ptr() as u64;
            invoke!(self.0.addr(), ILockBytesVtbl.read_at(Arg64(at + done as u64), to, n, addr_of(&mut got)))?;
            if got == 0 {
                break;
            }
            done += got.min(n) as usize;
        }
        Ok(done)
    }

    fn write_at(&mut self, at: u64, data: &[u8]) -> Result<(), u32> {
        let mut done = 0;
        while done < data.len() {
            let n = (data.len() - done).min(1 << 30) as u32;
            let mut put = 0u32;
            let from = data[done..].as_ptr() as u64;
            invoke!(self.0.addr(), ILockBytesVtbl.write_at(Arg64(at + done as u64), from, n, addr_of(&mut put)))?;
            if put == 0 {
                return Err(hr::STG_E_WRITEFAULT);
            }
            done += put.min(n) as usize;
        }
        Ok(())
    }

    fn size(&mut self) -> Result<u64, u32> {
        Ok(self.stat(1)?.size)
    }

    fn set_size(&mut self, size: u64) -> Result<(), u32> {
        invoke!(self.0.addr(), ILockBytesVtbl.set_size(Arg64(size))).map(|_| ())
    }

    fn flush(&mut self) -> Result<(), u32> {
        invoke!(self.0.addr(), ILockBytesVtbl.flush()).map(|_| ())
    }
}

/// The byte array of an open compound file.
#[derive(Debug)]
pub enum Source {
    Disk(Disk),
    Image(Image),
    Program(Program),
}

impl Source {
    fn get(&mut self) -> &mut dyn Bytes {
        match self {
            Source::Disk(d) => d,
            Source::Image(i) => i,
            Source::Program(p) => p,
        }
    }

    fn disk(&self) -> Option<&Disk> {
        match self {
            Source::Disk(d) | Source::Image(Image { home: d, .. }) => Some(d),
            Source::Program(_) => None,
        }
    }

    pub fn is_file(&self) -> bool {
        self.disk().is_some()
    }

    /// The root storage's name: the file's path, or what the `ILockBytes`
    /// calls itself, if it does.
    pub fn name(&self) -> Result<Option<Vector<u16>>, u32> {
        if let Some(d) = self.disk() {
            return Ok(Some(copied(&d.path)?));
        }
        let Source::Program(p) = self else { return Ok(None) };
        let name = nt_types::wide(p.stat(0)?.name);
        let Some(owned) = CoTaskBlock::from_raw(name) else { return Ok(None) };
        text(owned.addr()).map(Some)
    }

    /// The times of the file: created, accessed, written.
    pub fn times(&self) -> Option<[u64; 3]> {
        self.disk().map(Disk::times)
    }

    pub fn set_times(&self, t: [Option<u64>; 3]) -> Result<(), u32> {
        self.disk().map_or(Ok(()), |d| d.set_times(t))
    }

    /// For `STGC_ONLYIFCURRENT`: what keeps others from writing is current.
    pub fn is_current(&mut self) -> Result<(), u32> {
        match self {
            Source::Image(i) => i.is_current(),
            _ => Ok(()),
        }
    }

    /// `IRootStorage::SwitchToFile`: the array goes on in the new file
    /// `name`, with the contents it has now.
    pub fn switch_to(&mut self, name: &[u16]) -> Result<(), u32> {
        if !self.is_file() {
            return Err(hr::STG_E_INVALIDFUNCTION);
        }
        let access = GENERIC_READ | GENERIC_WRITE;
        let how = How { access, share: 0, disposition: CREATE_NEW, delete: false, unbuffered: false };
        let mut new = Disk::open(name, how)?;
        let mut buf = zeroed(1 << 16).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
        let mut at = 0;
        loop {
            let n = self.get().read_at(at, &mut buf)?;
            if n == 0 {
                break;
            }
            new.write_at(at, &buf[..n])?;
            at += n as u64;
        }
        new.flush()?;
        *self = Source::Disk(new);
        Ok(())
    }

    /// The new compound file is complete: commits write it from now on.
    pub fn made(&mut self) {
        if let Source::Image(i) = self {
            i.held = false;
        }
    }
}

/// All the bytes of `b`.
pub fn read_all(b: &mut dyn Bytes) -> Result<Vector<u8>, u32> {
    let n = usize::try_from(b.size()?).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
    let mut v = zeroed(n).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
    let got = b.read_at(0, &mut v)?;
    v.truncate(got);
    Ok(v)
}

impl Bytes for Source {
    fn read_at(&mut self, at: u64, buf: &mut [u8]) -> Result<usize, u32> {
        self.get().read_at(at, buf)
    }
    fn write_at(&mut self, at: u64, data: &[u8]) -> Result<(), u32> {
        self.get().write_at(at, data)
    }
    fn size(&mut self) -> Result<u64, u32> {
        self.get().size()
    }
    fn set_size(&mut self, size: u64) -> Result<(), u32> {
        self.get().set_size(size)
    }
    fn flush(&mut self) -> Result<(), u32> {
        self.get().flush()
    }
}

/// `StgSetTimes` on the file `name`.
pub fn set_file_times(name: &[u16], t: [Option<u64>; 3]) -> Result<(), u32> {
    // Writing attributes only: another opening does not stop it.
    const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
    let how =
        How { access: FILE_WRITE_ATTRIBUTES, share: 7, disposition: OPEN_EXISTING, delete: false, unbuffered: false };
    Disk::open(name, how)?.set_times(t)
}
