//! The multimedia file functions' logic (D1189): buffered reads, writes and
//! seeks over an I/O procedure, memory files, and RIFF chunks, by
//! Microsoft's documentation of `mmiscapi.h`.
//!
//! The guest DLL keeps each file's `MMIOINFO`, calls the I/O procedures and
//! reaches the program's memory ([`Io`]); everything else is decided here,
//! on a [`File`], the fields of the `MMIOINFO` that change. What the
//! documentation leaves open is marked "inferred": no native run showed it.

use nt_types::abi::{MmCkInfo, MmioInfo};

pub const MMIOERR_FILENOTFOUND: u32 = 257;
pub const MMIOERR_OUTOFMEMORY: u32 = 258;
pub const MMIOERR_CANNOTOPEN: u32 = 259;
pub const MMIOERR_CANNOTCLOSE: u32 = 260;
pub const MMIOERR_CANNOTREAD: u32 = 261;
pub const MMIOERR_CANNOTWRITE: u32 = 262;
pub const MMIOERR_CANNOTSEEK: u32 = 263;
pub const MMIOERR_CANNOTEXPAND: u32 = 264;
pub const MMIOERR_CHUNKNOTFOUND: u32 = 265;
pub const MMIOERR_UNBUFFERED: u32 = 266;
pub const MMIOERR_PATHNOTFOUND: u32 = 267;
pub const MMIOERR_ACCESSDENIED: u32 = 268;
pub const MMIOERR_SHARINGVIOLATION: u32 = 269;
pub const MMIOERR_NETWORKERROR: u32 = 270;
pub const MMIOERR_TOOMANYOPENFILES: u32 = 271;
pub const MMIOERR_INVALIDFILE: u32 = 272;

pub const MMIO_WRITE: u32 = 0x1;
pub const MMIO_READWRITE: u32 = 0x2;
pub const MMIO_RWMODE: u32 = 0x3;
pub const MMIO_EXCLUSIVE: u32 = 0x10;
pub const MMIO_DENYWRITE: u32 = 0x20;
pub const MMIO_DENYREAD: u32 = 0x30;
pub const MMIO_SHAREMODE: u32 = 0x70;
pub const MMIO_CREATE: u32 = 0x1000;
pub const MMIO_PARSE: u32 = 0x100;
pub const MMIO_DELETE: u32 = 0x200;
pub const MMIO_EXIST: u32 = 0x4000;
pub const MMIO_ALLOCBUF: u32 = 0x1_0000;
pub const MMIO_GETTEMP: u32 = 0x2_0000;
pub const MMIO_DIRTY: u32 = 0x1000_0000;
/// `mmioClose`: leave the file handle open.
pub const MMIO_FHOPEN: u32 = 0x10;
/// `mmioFlush`: empty the buffer after writing it.
pub const MMIO_EMPTYBUF: u32 = 0x10;
/// `mmioStringToFOURCC`: in capitals.
pub const MMIO_TOUPPER: u32 = 0x10;
pub const MMIO_INSTALLPROC: u32 = 0x1_0000;
pub const MMIO_REMOVEPROC: u32 = 0x2_0000;
pub const MMIO_FINDPROC: u32 = 0x4_0000;
pub const MMIO_FINDCHUNK: u32 = 0x10;
pub const MMIO_FINDRIFF: u32 = 0x20;
pub const MMIO_FINDLIST: u32 = 0x40;
pub const MMIO_CREATERIFF: u32 = 0x20;
pub const MMIO_CREATELIST: u32 = 0x40;

pub const MMIOM_READ: u32 = 0;
pub const MMIOM_WRITE: u32 = 1;
pub const MMIOM_SEEK: u32 = 2;
pub const MMIOM_OPEN: u32 = 3;
pub const MMIOM_CLOSE: u32 = 4;
pub const MMIOM_WRITEFLUSH: u32 = 5;
pub const MMIOM_RENAME: u32 = 6;

pub const SEEK_SET: u32 = 0;
pub const SEEK_CUR: u32 = 1;
pub const SEEK_END: u32 = 2;

/// The buffer of `MMIO_ALLOCBUF` with no `cchBuffer` (documented: 8K).
pub const DEFAULT_BUFFER: u32 = 8192;

/// `mmioFOURCC(b0, b1, b2, b3)`.
pub const fn fourcc(b: [u8; 4]) -> u32 {
    u32::from_le_bytes(b)
}

pub const FOURCC_DOS: u32 = fourcc(*b"DOS ");
pub const FOURCC_MEM: u32 = fourcc(*b"MEM ");
pub const FOURCC_RIFF: u32 = fourcc(*b"RIFF");
pub const FOURCC_LIST: u32 = fourcc(*b"LIST");

/// `mmioStringToFOURCC`: the first four characters, spaces after a shorter
/// string, `upper` for `MMIO_TOUPPER`. The characters are cut to bytes (a
/// FOURCC has no others).
pub fn string_to_fourcc(chars: impl Iterator<Item = u16>, upper: bool) -> u32 {
    let mut b = *b"    ";
    for (slot, c) in b.iter_mut().zip(chars.take_while(|&c| c != 0)) {
        *slot = if upper { (c as u8).to_ascii_uppercase() } else { c as u8 };
    }
    fourcc(b)
}

/// The I/O procedure a file name asks for: `name.ext+element` names `EXT `
/// (documented: the extension before the last `+`, in capitals).
pub fn name_code(name: &[u16]) -> Option<u32> {
    let plus = name.iter().rposition(|&c| c == u16::from(b'+'))?;
    let dot = name[..plus].iter().rposition(|&c| c == u16::from(b'.'))?;
    let ext = &name[dot + 1..plus];
    let sep = |c: &u16| *c == u16::from(b'\\') || *c == u16::from(b'/');
    if ext.is_empty() || ext.len() > 4 || ext.iter().any(sep) {
        return None;
    }
    Some(string_to_fourcc(ext.iter().copied(), true))
}

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_SHARE_READ: u32 = 1;
const FILE_SHARE_WRITE: u32 = 2;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;

/// `CreateFile`'s access, share mode and disposition for `mmioOpen`'s
/// flags. `MMIO_CREATE` truncates and gives both accesses, as `OpenFile`'s
/// `OF_CREATE` does; no sharing flag (`MMIO_COMPAT`) shares both.
pub fn open_mode(flags: u32) -> (u32, u32, u32) {
    let create = flags & MMIO_CREATE != 0;
    let access = match flags & MMIO_RWMODE {
        _ if create => GENERIC_READ | GENERIC_WRITE,
        MMIO_WRITE => GENERIC_WRITE,
        MMIO_READWRITE => GENERIC_READ | GENERIC_WRITE,
        _ => GENERIC_READ,
    };
    let share = match flags & MMIO_SHAREMODE {
        MMIO_EXCLUSIVE => 0,
        MMIO_DENYWRITE => FILE_SHARE_READ,
        MMIO_DENYREAD => FILE_SHARE_WRITE,
        _ => FILE_SHARE_READ | FILE_SHARE_WRITE,
    };
    (access, share, if create { CREATE_ALWAYS } else { OPEN_EXISTING })
}

/// The `MMIOERR_*` of a Win32 error code of an open, a delete or a rename;
/// `other` for a code without one.
pub fn file_error(code: u32, other: u32) -> u32 {
    match code {
        2 => MMIOERR_FILENOTFOUND,
        3 => MMIOERR_PATHNOTFOUND,
        4 => MMIOERR_TOOMANYOPENFILES,
        5 => MMIOERR_ACCESSDENIED,
        8 | 14 => MMIOERR_OUTOFMEMORY,
        32 | 33 => MMIOERR_SHARINGVIOLATION,
        53 | 64 | 65 | 67 => MMIOERR_NETWORKERROR,
        _ => other,
    }
}

/// What the logic asks of the guest DLL: the file's I/O procedure and the
/// program's memory, by address.
pub trait Io {
    /// Send `msg` to the file's I/O procedure, which sees `f` in its
    /// `MMIOINFO` and may change it (its `lDiskOffset` always moves).
    fn send(&mut self, f: &mut File, msg: u32, a: u64, b: u64) -> i32;
    /// `memmove`.
    fn copy(&mut self, dst: u64, src: u64, len: u64);
    /// Resize a memory file's buffer; its new address.
    fn grow(&mut self, buffer: u64, len: u32) -> Option<u64>;
    /// Twelve bytes of guest memory of the file's own.
    fn scratch(&self) -> u64;
    fn load(&mut self, src: u64, out: &mut [u8]);
    fn store(&mut self, dst: u64, bytes: &[u8]);
}

/// An open file: the `MMIOINFO` fields the functions work on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct File {
    /// `dwFlags`: `MMIO_DIRTY` says the buffer holds bytes to write.
    pub flags: u32,
    /// A memory file (`FOURCC_MEM`): the buffer is the file.
    pub memory: bool,
    /// `pchBuffer`; a file without a buffer has 0 or a buffer of no size.
    pub buffer: u64,
    /// `cchBuffer`.
    pub len: u32,
    pub next: u64,
    pub end_read: u64,
    pub end_write: u64,
    pub buffer_offset: i32,
    pub disk_offset: i32,
    /// `adwInfo[0]`: how much a memory file grows at least, 0 for never.
    pub expand: u32,
}

impl File {
    pub fn load(i: &MmioInfo) -> File {
        File {
            flags: i.flags,
            memory: i.proc_code == FOURCC_MEM,
            buffer: nt_types::wide(i.buffer),
            len: i.buffer_len.max(0) as u32,
            next: nt_types::wide(i.next),
            end_read: nt_types::wide(i.end_read),
            end_write: nt_types::wide(i.end_write),
            buffer_offset: i.buffer_offset,
            disk_offset: i.disk_offset,
            expand: i.info[0],
        }
    }

    /// Put the fields back; `adwInfo` is the I/O procedure's.
    pub fn save(&self, i: &mut MmioInfo) {
        i.flags = self.flags;
        i.buffer = nt_types::narrow(self.buffer);
        i.buffer_len = self.len as i32;
        i.next = nt_types::narrow(self.next);
        i.end_read = nt_types::narrow(self.end_read);
        i.end_write = nt_types::narrow(self.end_write);
        i.buffer_offset = self.buffer_offset;
        i.disk_offset = self.disk_offset;
    }

    /// Give the file the `len` bytes at `buffer` (0: none), empty and at the
    /// position the file has.
    pub fn attach(&mut self, buffer: u64, len: u32) {
        self.buffer = buffer;
        self.len = len;
        self.next = buffer;
        self.end_read = buffer;
        self.end_write = buffer + u64::from(len);
    }

    /// Reads, writes and seeks go through the buffer. `pchBuffer` of a size
    /// of 0 is kept, but the file has no buffer.
    pub fn buffered(&self) -> bool {
        self.memory || (self.buffer != 0 && self.len != 0)
    }

    fn position(&self) -> i64 {
        i64::from(self.buffer_offset) + (self.next.wrapping_sub(self.buffer) as i64)
    }

    fn dirty(&self) -> bool {
        self.flags & MMIO_DIRTY != 0
    }

    /// The end of what the buffer holds. A program that wrote through
    /// `pchNext` set `MMIO_DIRTY` and may have passed `pchEndRead`.
    fn end(&self) -> u64 {
        if self.dirty() { self.end_read.max(self.next) } else { self.end_read }
    }

    fn move_disk(&mut self, io: &mut impl Io, to: i32) -> Result<(), u32> {
        if self.disk_offset != to && io.send(self, MMIOM_SEEK, i64::from(to) as u64, u64::from(SEEK_SET)) == -1 {
            return Err(MMIOERR_CANNOTSEEK);
        }
        Ok(())
    }

    /// Send a read, write or seek of a file without a buffer: its position is
    /// the disk's.
    fn pass(&mut self, io: &mut impl Io, msg: u32, a: u64, b: u64) -> i32 {
        let r = io.send(self, msg, a, b);
        self.buffer_offset = self.disk_offset;
        r
    }
}

/// `mmioFlush`, and what every move of the buffer does first: write a dirty
/// buffer; then, for `empty`, drop its contents and start it at the
/// position.
pub fn flush(io: &mut impl Io, f: &mut File, empty: bool) -> Result<(), u32> {
    if f.memory || !f.buffered() {
        return Ok(());
    }
    if f.dirty() {
        f.end_read = f.end();
        let n = f.end_read.wrapping_sub(f.buffer).min(u64::from(f.len));
        if n > 0 {
            f.move_disk(io, f.buffer_offset)?;
            if io.send(f, MMIOM_WRITE, f.buffer, n) as i64 != n as i64 {
                return Err(MMIOERR_CANNOTWRITE);
            }
        }
        f.flags &= !MMIO_DIRTY;
    }
    if empty {
        f.buffer_offset = f.position() as i32;
        f.next = f.buffer;
        f.end_read = f.buffer;
    }
    Ok(())
}

/// Fill the buffer from the position.
fn fill(io: &mut impl Io, f: &mut File) -> Result<(), u32> {
    flush(io, f, true)?;
    f.move_disk(io, f.buffer_offset)?;
    let got = io.send(f, MMIOM_READ, f.buffer, u64::from(f.len));
    if got < 0 {
        return Err(MMIOERR_CANNOTREAD);
    }
    f.end_read = f.buffer + u64::from((got as u32).min(f.len));
    Ok(())
}

/// Make a memory file's buffer hold `need` bytes at least.
fn expand(io: &mut impl Io, f: &mut File, need: u64) -> Result<(), u32> {
    if f.expand == 0 {
        return Err(MMIOERR_CANNOTEXPAND);
    }
    let len = need.max(u64::from(f.len) + u64::from(f.expand));
    if len > i32::MAX as u64 {
        return Err(MMIOERR_OUTOFMEMORY);
    }
    let new = io.grow(f.buffer, len as u32).ok_or(MMIOERR_OUTOFMEMORY)?;
    f.next = new + (f.next - f.buffer);
    f.end_read = new + (f.end_read - f.buffer);
    f.buffer = new;
    f.len = len as u32;
    f.end_write = new + len;
    Ok(())
}

/// `mmioAdvance`: the next buffer to read from, or room to write into. The
/// file's position does not move. A memory file has no next buffer to read;
/// to write, it grows when it is full.
pub fn advance(io: &mut impl Io, f: &mut File, write: bool) -> Result<(), u32> {
    if !f.buffered() {
        return Err(MMIOERR_UNBUFFERED);
    }
    if f.memory {
        f.end_read = f.end();
        return if write && f.next >= f.end_write { expand(io, f, 0) } else { Ok(()) };
    }
    if write { flush(io, f, true) } else { fill(io, f) }
}

/// `mmioRead`: the bytes read, 0 at the end of the file, -1 for an error. A
/// negative count is an error (inferred).
pub fn read(io: &mut impl Io, f: &mut File, dst: u64, n: i32) -> i32 {
    if n <= 0 {
        return n.signum();
    }
    if !f.buffered() {
        return f.pass(io, MMIOM_READ, dst, n as u64);
    }
    let n = n as u64;
    let mut got = 0;
    loop {
        let take = f.end().saturating_sub(f.next).min(n - got);
        if take > 0 {
            io.copy(dst + got, f.next, take);
            f.next += take;
            got += take;
        }
        if got == n || f.memory {
            return got as i32;
        }
        let left = n - got;
        if left >= u64::from(f.len) {
            // As large as the buffer: straight into the program's memory.
            if flush(io, f, true).and_then(|()| f.move_disk(io, f.buffer_offset)).is_err() {
                return -1;
            }
            let r = io.send(f, MMIOM_READ, dst + got, left);
            if r < 0 {
                return -1;
            }
            f.buffer_offset += r;
            return got as i32 + r;
        }
        if fill(io, f).is_err() {
            return -1;
        }
        if f.end_read == f.next {
            return got as i32;
        }
    }
}

/// `mmioWrite`: the bytes written, or -1. A memory file that cannot grow
/// takes what fits and answers -1 (inferred).
pub fn write(io: &mut impl Io, f: &mut File, src: u64, n: i32) -> i32 {
    if n <= 0 {
        return n.signum();
    }
    if !f.buffered() {
        return f.pass(io, MMIOM_WRITE, src, n as u64);
    }
    let n = n as u64;
    let mut done = 0;
    if f.memory {
        let need = f.next - f.buffer + n;
        let grown = if need > u64::from(f.len) { expand(io, f, need) } else { Ok(()) };
        let take = n.min(f.end_write.saturating_sub(f.next));
        io.copy(f.next, src, take);
        f.next += take;
        f.end_read = f.end_read.max(f.next);
        return if grown.is_ok() { n as i32 } else { -1 };
    }
    while done < n {
        let left = n - done;
        if f.next >= f.end_write || left >= u64::from(f.len) {
            if flush(io, f, true).is_err() {
                return -1;
            }
            if left >= u64::from(f.len) {
                if f.move_disk(io, f.buffer_offset).is_err()
                    || io.send(f, MMIOM_WRITE, src + done, left) as i64 != left as i64
                {
                    return -1;
                }
                f.buffer_offset += left as i32;
                return n as i32;
            }
        }
        let take = left.min(f.end_write - f.next);
        io.copy(f.next, src + done, take);
        f.next += take;
        f.end_read = f.end_read.max(f.next);
        f.flags |= MMIO_DIRTY;
        done += take;
    }
    n as i32
}

/// `mmioSeek`: the new position, or -1. For `SEEK_END`, `offset` counts back
/// from the end (documented). A memory file's positions are those of its
/// buffer (inferred); its end is the end of its data.
pub fn seek(io: &mut impl Io, f: &mut File, offset: i32, origin: u32) -> i32 {
    if !f.buffered() {
        if origin != SEEK_END {
            return f.pass(io, MMIOM_SEEK, i64::from(offset) as u64, u64::from(origin));
        }
        let end = f.pass(io, MMIOM_SEEK, 0, u64::from(SEEK_END));
        let to = i64::from(end) - i64::from(offset);
        if end < 0 || !(0..=i64::from(i32::MAX)).contains(&to) {
            return -1;
        }
        return f.pass(io, MMIOM_SEEK, to as u64, u64::from(SEEK_SET));
    }
    f.end_read = f.end();
    let offset = i64::from(offset);
    let target = match origin {
        SEEK_SET => offset,
        SEEK_CUR => f.position() + offset,
        SEEK_END if f.memory => (f.end_read - f.buffer) as i64 - offset,
        SEEK_END => {
            if flush(io, f, false).is_err() {
                return -1;
            }
            let end = io.send(f, MMIOM_SEEK, 0, u64::from(SEEK_END));
            if end < 0 {
                return -1;
            }
            i64::from(end) - offset
        }
        _ => return -1,
    };
    let Ok(at) = i32::try_from(target) else { return -1 };
    if at < 0 {
        return -1;
    }
    if f.memory {
        if at as u32 > f.len {
            return -1;
        }
        f.next = f.buffer + at as u64;
        return at;
    }
    let first = i64::from(f.buffer_offset);
    let held = (f.end_read - f.buffer) as i64;
    if target < first || target > first + held {
        if flush(io, f, true).is_err() {
            return -1;
        }
        f.buffer_offset = at;
        f.next = f.buffer;
        f.end_read = f.buffer;
    } else {
        f.next = f.buffer + (target - first) as u64;
    }
    at
}

/// `mmioSetBuffer`: another buffer (none for 0 or a size of 0) at the same
/// position, once the old one is written.
pub fn rebuffer(io: &mut impl Io, f: &mut File, buffer: u64, len: u32) -> Result<(), u32> {
    flush(io, f, true)?;
    f.attach(buffer, len);
    if f.buffered() { Ok(()) } else { f.move_disk(io, f.buffer_offset) }
}

// ------------------------------------------------------------ chunks

/// The size of a chunk's data with its pad byte.
fn padded(size: u32) -> i64 {
    i64::from(size) + i64::from(size & 1)
}

/// Read `out.len()` bytes (12 at most); false at the end of the file.
fn take(io: &mut impl Io, f: &mut File, out: &mut [u8]) -> bool {
    let at = io.scratch();
    if read(io, f, at, out.len() as i32) != out.len() as i32 {
        return false;
    }
    io.load(at, out);
    true
}

fn put(io: &mut impl Io, f: &mut File, bytes: &[u8]) -> bool {
    let at = io.scratch();
    io.store(at, bytes);
    write(io, f, at, bytes.len() as i32) == bytes.len() as i32
}

fn seek_to(io: &mut impl Io, f: &mut File, to: i64) -> bool {
    i32::try_from(to).is_ok_and(|to| seek(io, f, to, SEEK_SET) == to)
}

/// `mmioDescend`: into the chunk at the position, or with one of the
/// `MMIO_FIND*` flags into the next one of that kind before the end of
/// `parent`. The position is then the chunk's data, after the form type of
/// a RIFF or LIST chunk. A wanted ID or form type of 0 is any. When none is
/// found, `ck` is the last chunk looked at (that it changes is Windows'
/// behaviour; to what is inferred).
pub fn descend(
    io: &mut impl Io,
    f: &mut File,
    ck: &mut MmCkInfo,
    parent: Option<&MmCkInfo>,
    flags: u32,
) -> Result<(), u32> {
    let wanted = if flags & MMIO_FINDRIFF != 0 {
        Some((FOURCC_RIFF, ck.kind))
    } else if flags & MMIO_FINDLIST != 0 {
        Some((FOURCC_LIST, ck.kind))
    } else if flags & MMIO_FINDCHUNK != 0 {
        Some((ck.id, 0))
    } else {
        None
    };
    if wanted.is_some() {
        *ck = MmCkInfo::default();
    }
    let limit = parent.map(|p| i64::from(p.data_offset) + i64::from(p.size));
    loop {
        let at = seek(io, f, 0, SEEK_CUR);
        if at < 0 {
            return Err(MMIOERR_CANNOTSEEK);
        }
        let at = i64::from(at);
        let mut head = [0u8; 8];
        if limit.is_some_and(|l| at >= l) || !take(io, f, &mut head) {
            return Err(MMIOERR_CHUNKNOTFOUND);
        }
        let [a, b, c, d, s0, s1, s2, s3] = head;
        let (id, size) = (fourcc([a, b, c, d]), u32::from_le_bytes([s0, s1, s2, s3]));
        let mut kind = 0;
        if id == FOURCC_RIFF || id == FOURCC_LIST {
            let mut form = [0u8; 4];
            if !take(io, f, &mut form) {
                return Err(MMIOERR_CHUNKNOTFOUND);
            }
            kind = fourcc(form);
        }
        *ck = MmCkInfo { id, size, kind, data_offset: (at + 8) as u32, flags: 0 };
        if wanted.is_none_or(|(i, k)| (i == 0 || i == id) && (k == 0 || k == kind)) {
            return Ok(());
        }
        if !seek_to(io, f, at + 8 + padded(size)) {
            return Err(MMIOERR_CHUNKNOTFOUND);
        }
    }
}

/// `mmioAscend`: to the end of the chunk, its pad byte included. For a
/// chunk `mmioCreateChunk` made (`MMIO_DIRTY`), the position is the end of
/// its data: the pad byte is written and a wrong size is corrected, in the
/// file and in `ck`.
pub fn ascend(io: &mut impl Io, f: &mut File, ck: &mut MmCkInfo) -> Result<(), u32> {
    let data = i64::from(ck.data_offset);
    if ck.flags & MMIO_DIRTY != 0 {
        let at = seek(io, f, 0, SEEK_CUR);
        let size = i64::from(at) - data;
        if at < 0 || size < 0 {
            return Err(MMIOERR_CANNOTSEEK);
        }
        let size = size as u32;
        if size & 1 != 0 && !put(io, f, &[0]) {
            return Err(MMIOERR_CANNOTWRITE);
        }
        if size != ck.size {
            if !seek_to(io, f, data - 4) {
                return Err(MMIOERR_CANNOTSEEK);
            }
            if !put(io, f, &size.to_le_bytes()) {
                return Err(MMIOERR_CANNOTWRITE);
            }
            ck.size = size;
        }
    }
    if seek_to(io, f, data + padded(ck.size)) { Ok(()) } else { Err(MMIOERR_CANNOTSEEK) }
}

/// `mmioCreateChunk`: a chunk's header at the position, with the form type
/// for `MMIO_CREATERIFF` and `MMIO_CREATELIST`; `ck` gets its data's
/// position and `MMIO_DIRTY`.
pub fn create_chunk(io: &mut impl Io, f: &mut File, ck: &mut MmCkInfo, flags: u32) -> Result<(), u32> {
    let form = if flags & MMIO_CREATERIFF != 0 {
        Some(FOURCC_RIFF)
    } else if flags & MMIO_CREATELIST != 0 {
        Some(FOURCC_LIST)
    } else {
        None
    };
    let at = seek(io, f, 0, SEEK_CUR);
    if at < 0 {
        return Err(MMIOERR_CANNOTSEEK);
    }
    if let Some(id) = form {
        ck.id = id;
    }
    ck.data_offset = at as u32 + 8;
    ck.flags = MMIO_DIRTY;
    let mut head = [0u8; 12];
    for (slot, word) in head.as_chunks_mut::<4>().0.iter_mut().zip([ck.id, ck.size, ck.kind]) {
        *slot = word.to_le_bytes();
    }
    let n = if form.is_some() { 12 } else { 8 };
    if put(io, f, &head[..n]) { Ok(()) } else { Err(MMIOERR_CANNOTWRITE) }
}
