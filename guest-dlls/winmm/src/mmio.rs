//! The multimedia file functions (D1189): files through the `DOS ` I/O
//! procedure, memory files, and the program's own procedures, installed or
//! given to the open.
//!
//! An `HMMIO` is the address of a heap block of the file's own that begins
//! with its `MMIOINFO`, the block the I/O procedures get. [`STATE`] lists
//! the open ones, so a stale handle is refused, and the installed
//! procedures; no procedure is called under its lock. As on Windows, one
//! file's calls are the program's to serialize. The decisions are
//! `crates/winmm`'s (`mmio`).

use alloc::vec::Vec;
use guest_common::field;
use mm::code::{MMSYSERR_INVALHANDLE, MMSYSERR_INVALPARAM, MMSYSERR_NOERROR};
use mm::mmio::{self as m, File, Io};
use nt_types::Ptr;
use nt_types::abi::{MmCkInfo, MmioInfo};

use crate::f;
use crate::imports::{self as k, GlobalBlock, HeapBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice, Locked};

const CP_ACP: u32 = 0;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const GMEM_MOVEABLE: u32 = 0x2;
/// A path, in UTF-16 units with the NUL.
const PATH: usize = 261;
/// The caller's buffer for `MMIO_PARSE`, `MMIO_EXIST` and `MMIO_GETTEMP`
/// (documented: 128 characters at least).
const CALLER_PATH: usize = 128;
/// The scratch bytes after a file's `MMIOINFO` ([`Io::scratch`]).
const SCRATCH: u64 = 12;

/// An open file.
#[derive(Clone, Copy)]
struct Open {
    handle: u64,
    /// Its procedure takes UTF-16 names.
    wide: bool,
    /// The buffer is winmm's to free.
    owned: bool,
}

/// An I/O procedure and the names it takes.
#[derive(Clone, Copy)]
struct Proc {
    code: u32,
    addr: u64,
    wide: bool,
}

struct State {
    files: Vec<Open, ProcessHeap>,
    procs: Vec<Proc, ProcessHeap>,
}

static STATE: Locked<State> = Locked::new();

/// Make the tables (at attach); false without memory.
pub fn init() -> bool {
    STATE.init(State { files: Vec::new_in(ProcessHeap::new()), procs: Vec::new_in(ProcessHeap::new()) })
}

fn opened(h: u64) -> Option<Open> {
    STATE.with(|st| st.files.iter().find(|o| h != 0 && o.handle == h).copied())
}

fn own(h: u64, owned: bool) {
    STATE.with(|st| st.files.iter_mut().filter(|o| o.handle == h).for_each(|o| o.owned = owned));
}

fn block(h: u64) -> GuestPtr<MmioInfo> {
    GuestPtr::new(h)
}

/// The guest side of [`Io`] for the file `h`.
struct Guest(u64);

impl Io for Guest {
    fn send(&mut self, file: &mut File, msg: u32, a: u64, b: u64) -> i32 {
        store(self.0, file);
        let r = send(self.0, msg, a, b);
        *file = File::load(&block(self.0).read());
        r as u32 as i32
    }
    fn copy(&mut self, dst: u64, src: u64, len: u64) {
        ptr::copy(dst, src, len);
    }
    fn grow(&mut self, buffer: u64, len: u32) -> Option<u64> {
        // Fixed or moveable: a buffer the program gave with a growth in
        // `adwInfo[0]` came from GlobalAlloc (documented).
        let g = k::GlobalHandle(buffer);
        if g == 0 {
            return None;
        }
        k::GlobalUnlock(g);
        let (g, grown) = GlobalBlock::borrowed(g, |b| b.reallocate(GMEM_MOVEABLE, u64::from(len)))?;
        let p = k::GlobalLock(g);
        (grown && p != 0).then_some(p)
    }
    fn scratch(&self) -> u64 {
        block(self.0).add(1).addr()
    }
    fn load(&mut self, src: u64, out: &mut [u8]) {
        ptr::read_bytes_into(GuestPtr::new(src), out);
    }
    fn store(&mut self, dst: u64, bytes: &[u8]) {
        ptr::write_bytes(GuestPtr::new(dst), bytes);
    }
}

fn store(h: u64, file: &File) {
    let mut i = block(h).read();
    file.save(&mut i);
    block(h).write(i);
}

/// Send `msg` to the procedure of the `MMIOINFO` at `h`.
fn send(h: u64, msg: u32, a: u64, b: u64) -> u64 {
    let proc = nt_types::wide(field!(block(h), MmioInfo.proc).read());
    if proc == 0 {
        return 0;
    }
    ptr::call4(proc, h, u64::from(msg), a, b)
}

/// Run `work` on the open file `h`; `bad` for another value.
fn on<R>(h: u64, bad: R, work: impl FnOnce(&mut Guest, &mut File) -> R) -> R {
    if opened(h).is_none() {
        return bad;
    }
    let mut file = File::load(&block(h).read());
    let r = work(&mut Guest(h), &mut file);
    store(h, &file);
    r
}

fn code(r: Result<(), u32>) -> u32 {
    r.err().unwrap_or(MMSYSERR_NOERROR)
}

// ------------------------------------------------------------ names

/// The NUL-terminated UTF-16 of the name at `name`; its length. `None` when
/// it is too long or cannot be converted.
fn read_name(name: u64, wide: bool, out: &mut [u16; PATH]) -> Option<usize> {
    if !wide {
        let n = k::MultiByteToWideChar(CP_ACP, 0, name, -1, out.as_mut_ptr() as u64, PATH as i32);
        return (n > 0).then(|| n as usize - 1);
    }
    let src = GuestSlice::new(GuestPtr::<u16>::new(name), PATH);
    (0..PATH).find(|&i| {
        out[i] = src.get(i);
        out[i] == 0
    })
}

/// A name in the form a procedure takes, for one message.
enum Name {
    None,
    Wide([u16; PATH]),
    Ansi([u8; 2 * PATH]),
}

impl Name {
    fn new(units: Option<&[u16; PATH]>, wide: bool) -> Name {
        match units {
            None => Name::None,
            Some(u) if wide => Name::Wide(*u),
            Some(u) => {
                let mut b = [0u8; 2 * PATH];
                k::WideCharToMultiByte(CP_ACP, 0, u.as_ptr() as u64, -1, b.as_mut_ptr() as u64, b.len() as i32, 0, 0);
                Name::Ansi(b)
            }
        }
    }
    fn addr(&self) -> u64 {
        match self {
            Name::None => 0,
            Name::Wide(u) => u.as_ptr() as u64,
            Name::Ansi(b) => b.as_ptr() as u64,
        }
    }
}

/// `path` (NUL-terminated) into the caller's name buffer.
fn write_name(name: u64, wide: bool, path: &[u16]) -> bool {
    let n = path.iter().position(|&c| c == 0).unwrap_or(path.len());
    if n >= CALLER_PATH {
        return false;
    }
    if wide {
        let dst = GuestSlice::new(GuestPtr::<u16>::new(name), n + 1);
        path[..n].iter().chain(&[0]).enumerate().for_each(|(i, &c)| dst.set(i, c));
        return true;
    }
    k::WideCharToMultiByte(CP_ACP, 0, path.as_ptr() as u64, n as i32 + 1, name, CALLER_PATH as i32, 0, 0) > 0
}

// ------------------------------------------------------------ the I/O procedures

/// The `DOS ` procedure with ANSI names, which `mmioInstallIOProcA` finds.
pub extern "system" fn dos_proc_a(info: Ptr, msg: u32, a: Ptr, b: Ptr) -> Ptr {
    dos(nt_types::wide(info), msg, nt_types::wide(a), nt_types::wide(b), false)
}

/// And with UTF-16 names, which winmm's own opens use.
pub extern "system" fn dos_proc_w(info: Ptr, msg: u32, a: Ptr, b: Ptr) -> Ptr {
    dos(nt_types::wide(info), msg, nt_types::wide(a), nt_types::wide(b), true)
}

fn dos(info: u64, msg: u32, a: u64, b: u64, wide: bool) -> Ptr {
    nt_types::narrow(i64::from(dos_message(info, msg, a, b, wide)) as u64)
}

/// The `DOS ` procedure: a file whose handle is in `adwInfo[0]`.
fn dos_message(info: u64, msg: u32, a: u64, b: u64, wide: bool) -> i32 {
    let i = block(info);
    let handle = || u64::from(GuestSlice::from(field!(i, MmioInfo.info)).get(0));
    let disk = field!(i, MmioInfo.disk_offset);
    let mut n = 0u32;
    match msg {
        m::MMIOM_OPEN if a == 0 => {
            // The handle the program put there, at its own position.
            let at = k::SetFilePointer(handle(), 0, 0, m::SEEK_CUR);
            if at == u32::MAX {
                return m::MMIOERR_INVALIDFILE as i32;
            }
            disk.write(at as i32);
            0
        }
        m::MMIOM_OPEN => {
            let mut path = [0u16; PATH];
            if read_name(a, wide, &mut path).is_none() {
                return m::MMIOERR_INVALIDFILE as i32;
            }
            let (access, share, disposition) = m::open_mode(field!(i, MmioInfo.flags).read());
            let h = k::CreateFileW(path.as_ptr() as u64, access, share, 0, disposition, FILE_ATTRIBUTE_NORMAL, 0);
            if h == INVALID_HANDLE_VALUE || h == 0 {
                return m::file_error(ptr::last_error(), m::MMIOERR_INVALIDFILE) as i32;
            }
            GuestSlice::from(field!(i, MmioInfo.info)).set(0, h as u32);
            disk.write(0);
            0
        }
        m::MMIOM_CLOSE if a as u32 & m::MMIO_FHOPEN != 0 => 0,
        m::MMIOM_CLOSE => {
            if k::CloseHandle(handle()) == 0 {
                return m::MMIOERR_CANNOTCLOSE as i32;
            }
            0
        }
        m::MMIOM_READ | m::MMIOM_WRITE | m::MMIOM_WRITEFLUSH => {
            let got = ptr::addr_of(&mut n);
            let ok = if msg == m::MMIOM_READ {
                k::ReadFile(handle(), a, b as u32, got, 0)
            } else {
                k::WriteFile(handle(), a, b as u32, got, 0)
            };
            if ok == 0 {
                return -1;
            }
            disk.write(disk.read().wrapping_add(n as i32));
            n as i32
        }
        m::MMIOM_SEEK => {
            let at = k::SetFilePointer(handle(), a as u32 as i32, 0, b as u32);
            if at == u32::MAX {
                return -1;
            }
            disk.write(at as i32);
            at as i32
        }
        m::MMIOM_RENAME => {
            let (mut old, mut new) = ([0u16; PATH], [0u16; PATH]);
            if a == 0 || b == 0 || read_name(a, wide, &mut old).is_none() || read_name(b, wide, &mut new).is_none() {
                return m::MMIOERR_FILENOTFOUND as i32;
            }
            if k::MoveFileW(old.as_ptr() as u64, new.as_ptr() as u64) == 0 {
                return m::file_error(ptr::last_error(), m::MMIOERR_CANNOTOPEN) as i32;
            }
            0
        }
        _ => 0,
    }
}

/// The `MEM ` procedure: the buffer is the file, so it has nothing to read,
/// write or seek itself.
pub extern "system" fn mem_proc(_info: Ptr, msg: u32, _a: Ptr, _b: Ptr) -> Ptr {
    match msg {
        m::MMIOM_READ | m::MMIOM_WRITE | m::MMIOM_WRITEFLUSH | m::MMIOM_SEEK => nt_types::narrow(u64::MAX),
        m::MMIOM_RENAME => m::MMIOERR_FILENOTFOUND as Ptr,
        _ => 0,
    }
}

/// The procedure installed for `code`, the last one first; else winmm's.
fn find_proc(code: u32, wide: bool) -> Option<Proc> {
    let installed = STATE.with(|st| st.procs.iter().rev().find(|p| p.code == code).copied());
    installed.or_else(|| match code {
        m::FOURCC_DOS => Some(Proc { code, addr: if wide { f!(dos_proc_w) } else { f!(dos_proc_a) }, wide }),
        m::FOURCC_MEM => Some(Proc { code, addr: f!(mem_proc), wide: true }),
        _ => None,
    })
}

/// `mmioInstallIOProc*(fccIOProc, pIOProc, dwFlags)`: the procedure
/// installed, removed or found, or NULL.
pub fn install(code: u32, proc: u64, flags: u32, wide: bool) -> u64 {
    if flags & m::MMIO_FINDPROC != 0 {
        return find_proc(code, wide).map_or(0, |p| p.addr);
    }
    if flags & m::MMIO_REMOVEPROC != 0 {
        return STATE.with(|st| {
            let at = st.procs.iter().rposition(|p| p.code == code);
            at.map_or(0, |at| st.procs.remove(at).addr)
        });
    }
    if flags & m::MMIO_INSTALLPROC == 0 || proc == 0 {
        return 0;
    }
    STATE.with(|st| {
        if st.procs.try_reserve(1).is_err() {
            return 0;
        }
        st.procs.push(Proc { code, addr: proc, wide });
        proc
    })
}

/// The procedure `mmioOpen` and `mmioRename` use, as documented: the
/// caller's, the one of its code, the one the name's extension asks for,
/// and else a file on disk. `None`: a code no procedure is installed for.
fn choose(i: &MmioInfo, name: Option<&[u16]>, wide: bool) -> Option<Proc> {
    let given = nt_types::wide(i.proc);
    if given != 0 {
        // Its buffer is an ordinary one, whatever the code says.
        let code = if i.proc_code == m::FOURCC_MEM { 0 } else { i.proc_code };
        return Some(Proc { code, addr: given, wide });
    }
    if i.proc_code != 0 {
        return find_proc(i.proc_code, true);
    }
    name.and_then(m::name_code).and_then(|c| find_proc(c, true)).or_else(|| find_proc(m::FOURCC_DOS, true))
}

// ------------------------------------------------------------ open and close

/// `MMIO_DELETE`, `MMIO_PARSE`, `MMIO_EXIST` and `MMIO_GETTEMP`: about a
/// name, without a file. The answer is the `HMMIO`: TRUE, but
/// `MMSYSERR_NOERROR` for `MMIO_GETTEMP`, whose failure is an error code too
/// (documented).
fn about_name(name: u64, path: &[u16; PATH], flags: u32, wide: bool) -> Result<u64, u32> {
    let p = path.as_ptr() as u64;
    let temp = flags & m::MMIO_GETTEMP != 0;
    if flags & m::MMIO_DELETE != 0 && !temp {
        return if k::DeleteFileW(p) != 0 {
            Ok(1)
        } else {
            Err(m::file_error(ptr::last_error(), m::MMIOERR_FILENOTFOUND))
        };
    }
    let mut full = [0u16; PATH];
    let mut part = nt_types::narrow(0);
    let n = k::GetFullPathNameW(p, PATH as u32, full.as_mut_ptr() as u64, ptr::addr_of(&mut part)) as usize;
    let part = nt_types::wide(part);
    if temp {
        // The name is a directory and a prefix; without a directory, the
        // temporary one.
        let mut prefix = [0u16; 4];
        let mut dir = [0u16; PATH];
        let separator = |c: &u16| b"\\/:".iter().any(|&b| u16::from(b) == *c);
        if n != 0 && n < PATH && path.iter().any(separator) {
            let head = if part == 0 { n } else { ((part - full.as_ptr() as u64) / 2) as usize };
            dir[..head].copy_from_slice(&full[..head]);
            prefix[..3].copy_from_slice(&[0, 1, 2].map(|i| full.get(head + i).copied().unwrap_or(0)));
        } else {
            k::GetTempPathW(PATH as u32, dir.as_mut_ptr() as u64);
            prefix[..3].copy_from_slice(&path[..3]);
        }
        let mut temp = [0u16; PATH];
        if k::GetTempFileNameW(dir.as_ptr() as u64, prefix.as_ptr() as u64, 0, temp.as_mut_ptr() as u64) == 0 {
            return Err(m::MMIOERR_FILENOTFOUND);
        }
        return if write_name(name, wide, &temp) {
            Ok(u64::from(MMSYSERR_NOERROR))
        } else {
            k::DeleteFileW(temp.as_ptr() as u64);
            Err(m::MMIOERR_FILENOTFOUND)
        };
    }
    if n == 0 || n >= PATH {
        return Err(m::MMIOERR_INVALIDFILE);
    }
    if flags & m::MMIO_EXIST != 0 {
        let a = k::GetFileAttributesW(full.as_ptr() as u64);
        if a == INVALID_FILE_ATTRIBUTES || a & FILE_ATTRIBUTE_DIRECTORY != 0 {
            return Err(m::MMIOERR_FILENOTFOUND);
        }
    }
    if write_name(name, wide, &full) { Ok(1) } else { Err(m::MMIOERR_OUTOFMEMORY) }
}

/// `mmioOpen*(pszFileName, pmmioinfo, fdwOpen)`.
pub fn open(name: u64, info: u64, flags: u32, wide: bool) -> u64 {
    let given = if info == 0 { MmioInfo::default() } else { block(info).read() };
    let r = open_file(name, &given, flags, wide);
    if info != 0 {
        field!(block(info), MmioInfo.error).write(r.err().unwrap_or(0));
    }
    r.unwrap_or_else(|e| if name != 0 && flags & m::MMIO_GETTEMP != 0 { u64::from(e) } else { 0 })
}

fn open_file(name: u64, given: &MmioInfo, flags: u32, wide: bool) -> Result<u64, u32> {
    let mut path = [0u16; PATH];
    let n = if name == 0 { Some(0) } else { read_name(name, wide, &mut path) };
    let n = n.ok_or(m::MMIOERR_INVALIDFILE)?;
    if flags & (m::MMIO_DELETE | m::MMIO_PARSE | m::MMIO_EXIST | m::MMIO_GETTEMP) != 0 {
        return if name == 0 { Err(m::MMIOERR_INVALIDFILE) } else { about_name(name, &path, flags, wide) };
    }
    let proc = choose(given, (name != 0).then_some(&path[..n]), wide).ok_or(m::MMIOERR_CANNOTOPEN)?;
    let file = HeapBlock::new_zeroed(size_of::<MmioInfo>() as u64 + SCRATCH).ok_or(m::MMIOERR_OUTOFMEMORY)?;
    let h = file.addr();
    // The flag says whose the buffer is, as `mmioGetInfo` shows it.
    let mut f = File { flags: flags & !m::MMIO_ALLOCBUF, memory: proc.code == m::FOURCC_MEM, ..File::default() };
    let (theirs, len) = (nt_types::wide(given.buffer), given.buffer_len.max(0) as u32);
    let len = if len == 0 && flags & m::MMIO_ALLOCBUF != 0 && !f.memory { m::DEFAULT_BUFFER } else { len };
    let mut mine = None;
    if theirs != 0 {
        f.attach(theirs, len);
        if f.memory && flags & m::MMIO_CREATE == 0 {
            // The buffer is a whole file already.
            f.end_read = f.end_write;
        }
    } else if len != 0 || f.memory {
        let b = GlobalBlock::new(u64::from(len.max(1))).ok_or(m::MMIOERR_OUTOFMEMORY)?;
        f.attach(b.addr(), len);
        f.flags |= m::MMIO_ALLOCBUF;
        mine = Some(b);
    }
    let mut i = MmioInfo {
        proc_code: proc.code,
        proc: nt_types::narrow(proc.addr),
        task: given.task,
        info: given.info,
        handle: nt_types::narrow(h),
        ..MmioInfo::default()
    };
    f.save(&mut i);
    block(h).write(i);
    let listed = STATE.with(|st| {
        let room = st.files.try_reserve(1).is_ok();
        if room {
            st.files.push(Open { handle: h, wide: proc.wide, owned: mine.is_some() });
        }
        room
    });
    let r = if listed {
        // The list's now: `discard` frees it.
        mine.map(GlobalBlock::into_raw);
        let name = Name::new((name != 0).then_some(&path), proc.wide);
        send(h, m::MMIOM_OPEN, name.addr(), 0) as u32
    } else {
        m::MMIOERR_OUTOFMEMORY
    };
    if r != 0 {
        discard(h);
        return Err(r);
    }
    // An adopted handle begins at its own position.
    let disk = field!(block(h), MmioInfo.disk_offset).read();
    field!(block(h), MmioInfo.buffer_offset).write(disk);
    let _ = file.into_raw();
    Ok(h)
}

/// Take `h` off the list and free its buffer if it is winmm's.
fn discard(h: u64) {
    let o = STATE.with(|st| {
        let at = st.files.iter().position(|o| o.handle == h);
        at.map(|at| st.files.swap_remove(at))
    });
    if o.is_some_and(|o| o.owned) {
        drop(GlobalBlock::from_raw(nt_types::wide(field!(block(h), MmioInfo.buffer).read())));
    }
}

/// `mmioClose(hmmio, fuClose)`: the file is gone whatever is answered, the
/// first error of the last write and the procedure's close.
pub fn close(h: u64, flags: u32) -> u32 {
    if opened(h).is_none() {
        return MMSYSERR_INVALHANDLE;
    }
    let flushed = flush(h, 0);
    let closed = send(h, m::MMIOM_CLOSE, u64::from(flags), 0) as u32;
    discard(h);
    drop(HeapBlock::from_raw(h));
    if flushed != 0 { flushed } else { closed }
}

/// `mmioRename*(pszFileName, pszNewFileName, pmmioinfo, fdwRename)`.
pub fn rename(old: u64, new: u64, info: u64, wide: bool) -> u32 {
    let (mut from, mut to) = ([0u16; PATH], [0u16; PATH]);
    if old == 0 || new == 0 {
        return MMSYSERR_INVALPARAM;
    }
    let (Some(n), Some(_)) = (read_name(old, wide, &mut from), read_name(new, wide, &mut to)) else {
        return m::MMIOERR_INVALIDFILE;
    };
    let mut i = if info == 0 { MmioInfo::default() } else { block(info).read() };
    let Some(proc) = choose(&i, Some(&from[..n]), wide) else { return m::MMIOERR_CANNOTOPEN };
    i.proc_code = proc.code;
    i.proc = nt_types::narrow(proc.addr);
    let (from, to) = (Name::new(Some(&from), proc.wide), Name::new(Some(&to), proc.wide));
    send(ptr::addr_of(&mut i), m::MMIOM_RENAME, from.addr(), to.addr()) as u32
}

// ------------------------------------------------------------ an open file

/// `mmioRead(hmmio, pch, cch)`.
pub fn read(h: u64, dst: u64, n: i32) -> i32 {
    on(h, -1, |io, f| m::read(io, f, dst, n))
}

/// `mmioWrite(hmmio, pch, cch)`.
pub fn write(h: u64, src: u64, n: i32) -> i32 {
    on(h, -1, |io, f| m::write(io, f, src, n))
}

/// `mmioSeek(hmmio, lOffset, iOrigin)`.
pub fn seek(h: u64, offset: i32, origin: u32) -> i32 {
    on(h, -1, |io, f| m::seek(io, f, offset, origin))
}

/// `mmioFlush(hmmio, fuFlush)`.
pub fn flush(h: u64, flags: u32) -> u32 {
    on(h, MMSYSERR_INVALHANDLE, |io, f| code(m::flush(io, f, flags & m::MMIO_EMPTYBUF != 0)))
}

/// `mmioGetInfo(hmmio, pmmioinfo, fuInfo)`.
pub fn get_info(h: u64, info: u64) -> u32 {
    if opened(h).is_none() {
        return MMSYSERR_INVALHANDLE;
    }
    if info == 0 {
        return MMSYSERR_INVALPARAM;
    }
    block(info).write(block(h).read());
    MMSYSERR_NOERROR
}

/// `mmioSetInfo(hmmio, pmmioinfo, fuInfo)`: what `mmioGetInfo` gave, as the
/// program changed it: the pointers it moved, `MMIO_DIRTY`, the procedure.
pub fn set_info(h: u64, info: u64) -> u32 {
    let Some(o) = opened(h) else { return MMSYSERR_INVALHANDLE };
    if info == 0 {
        return MMSYSERR_INVALPARAM;
    }
    let (old, mut i) = (block(h).read(), block(info).read());
    i.handle = old.handle;
    if i.proc == 0 {
        i.proc = find_proc(i.proc_code, o.wide).map_or(old.proc, |p| nt_types::narrow(p.addr));
    }
    if o.owned && i.buffer != old.buffer {
        drop(GlobalBlock::from_raw(nt_types::wide(old.buffer)));
        own(h, false);
    }
    block(h).write(i);
    MMSYSERR_NOERROR
}

/// `mmioAdvance(hmmio, pmmioinfo, fuAdvance)`: on the program's copy of the
/// pointers, if it gives one, which then gets the new ones.
pub fn advance(h: u64, info: u64, flags: u32) -> u32 {
    on(h, MMSYSERR_INVALHANDLE, |io, f| {
        if info != 0 {
            let theirs = File::load(&block(info).read());
            f.flags = theirs.flags;
            f.next = theirs.next;
            f.end_read = theirs.end_read;
        }
        let r = code(m::advance(io, f, flags & m::MMIO_WRITE != 0));
        if info != 0 {
            store(h, f);
            block(info).write(block(h).read());
        }
        r
    })
}

/// `mmioSetBuffer(hmmio, pchBuffer, cchBuffer, fuBuffer)`: the program's
/// buffer, one of winmm's for NULL, none for a size of 0. A memory file's
/// own buffer is resized, and one the program gives is its new contents
/// (inferred).
pub fn set_buffer(h: u64, buffer: u64, len: i32) -> u32 {
    let Some(o) = opened(h) else { return MMSYSERR_INVALHANDLE };
    let Ok(len) = u32::try_from(len) else { return MMSYSERR_INVALPARAM };
    on(h, MMSYSERR_INVALHANDLE, |io, f| {
        if f.memory && buffer == 0 {
            let held = f.end_read.max(f.next) - f.buffer;
            if !o.owned || u64::from(len) < held {
                return m::MMIOERR_CANNOTEXPAND;
            }
            let Some(new) = io.grow(f.buffer, len.max(1)) else { return m::MMIOERR_OUTOFMEMORY };
            let (next, end) = (f.next - f.buffer, f.end_read - f.buffer);
            f.attach(new, len);
            f.next += next;
            f.end_read += end;
            return MMSYSERR_NOERROR;
        }
        let mine = if buffer == 0 && len != 0 { GlobalBlock::new(u64::from(len)) } else { None };
        let new = mine.as_ref().map_or(buffer, GlobalBlock::addr);
        if new == 0 && len != 0 {
            return m::MMIOERR_OUTOFMEMORY;
        }
        let old = f.buffer;
        let r = if f.memory {
            f.attach(new, len);
            f.end_read = f.end_write;
            Ok(())
        } else {
            m::rebuffer(io, f, new, len)
        };
        if r.is_err() && f.buffer == old {
            return code(r);
        }
        if o.owned {
            drop(GlobalBlock::from_raw(old));
        }
        own(h, mine.is_some());
        f.flags = f.flags & !m::MMIO_ALLOCBUF | if mine.is_some() { m::MMIO_ALLOCBUF } else { 0 };
        mine.map(GlobalBlock::into_raw);
        code(r)
    })
}

/// `mmioSendMessage(hmmio, uMsg, lParam1, lParam2)`.
pub fn send_message(h: u64, msg: u32, a: u64, b: u64) -> u64 {
    if opened(h).is_none() {
        return u64::from(MMSYSERR_INVALHANDLE);
    }
    send(h, msg, a, b)
}

/// `mmioStringToFOURCC*(sz, uFlags)`.
pub fn string_to_fourcc(s: u64, flags: u32, wide: bool) -> u32 {
    let (w, a) = (GuestSlice::new(GuestPtr::<u16>::new(s), 4), GuestSlice::new(GuestPtr::<u8>::new(s), 4));
    let chars = (0..4).map(|i| if wide { w.get(i) } else { a.get(i).into() });
    m::string_to_fourcc(chars, flags & m::MMIO_TOUPPER != 0)
}

// ------------------------------------------------------------ chunks

/// Run `work` on the open file `h` and the program's chunk at `ck`.
fn on_chunk(h: u64, ck: u64, work: impl FnOnce(&mut Guest, &mut File, &mut MmCkInfo) -> Result<(), u32>) -> u32 {
    if ck == 0 {
        return if opened(h).is_none() { MMSYSERR_INVALHANDLE } else { MMSYSERR_INVALPARAM };
    }
    on(h, MMSYSERR_INVALHANDLE, |io, f| {
        let p = GuestPtr::<MmCkInfo>::new(ck);
        let mut c = p.read();
        let r = work(io, f, &mut c);
        p.write(c);
        code(r)
    })
}

/// `mmioDescend(hmmio, pmmcki, pmmckiParent, fuDescend)`.
pub fn descend(h: u64, ck: u64, parent: u64, flags: u32) -> u32 {
    let parent = (parent != 0).then(|| GuestPtr::<MmCkInfo>::new(parent).read());
    on_chunk(h, ck, |io, f, c| m::descend(io, f, c, parent.as_ref(), flags))
}

/// `mmioAscend(hmmio, pmmcki, fuAscend)`.
pub fn ascend(h: u64, ck: u64) -> u32 {
    on_chunk(h, ck, m::ascend)
}

/// `mmioCreateChunk(hmmio, pmmcki, fuCreate)`.
pub fn create_chunk(h: u64, ck: u64, flags: u32) -> u32 {
    on_chunk(h, ck, |io, f, c| m::create_chunk(io, f, c, flags))
}
