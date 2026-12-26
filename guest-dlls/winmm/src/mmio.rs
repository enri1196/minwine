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

use crate::handle::{HGlobal, HMmio};
use crate::imports::{self as k, GlobalBlock, HeapBlock, ProcessHeap, RwLock};
use crate::mme::code;
use crate::ptr::{self, GuestFn, GuestPtr, GuestSlice, units, units_mut};
use crate::strings::{self, Str};
use crate::{Handle, f};

const CP_ACP: u32 = 0;
const INVALID_HANDLE_VALUE: Handle = Handle::from_wide(u64::MAX);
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

/// `LPMMIOPROC` (`mmiscapi.h`): the file's `MMIOINFO`, a message and its two
/// arguments.
type IoProc = extern "system" fn(info: GuestPtr<MmioInfo>, msg: u32, a: Ptr, b: Ptr) -> Ptr;

/// An open file.
#[derive(Clone, Copy)]
struct Open {
    file: GuestPtr<MmioInfo>,
    /// Its procedure takes UTF-16 names.
    wide: bool,
    /// The buffer is winmm's to free.
    owned: bool,
}

/// An I/O procedure and the names it takes.
#[derive(Clone, Copy)]
struct Proc {
    code: u32,
    at: GuestFn<IoProc>,
    wide: bool,
}

/// A list on the process heap that a `static` can hold: `Vec::new_in` is not
/// `const`, so the list is made when the first item comes.
struct List<T>(Option<Vec<T, ProcessHeap>>);

impl<T> List<T> {
    fn items(&self) -> &[T] {
        self.0.as_deref().unwrap_or(&[])
    }

    fn items_mut(&mut self) -> &mut Vec<T, ProcessHeap> {
        self.0.get_or_insert_with(|| Vec::new_in(ProcessHeap::new()))
    }
}

struct State {
    files: List<Open>,
    procs: List<Proc>,
}

static STATE: RwLock<State> = RwLock::new(State { files: List(None), procs: List(None) });

/// The open file whose handle is `h`.
fn opened(h: HMmio) -> Option<Open> {
    STATE.read().files.items().iter().find(|o| o.file.addr() == h.wide()).copied()
}

/// Note whether the buffer of `file` is winmm's to free.
fn own(file: GuestPtr<MmioInfo>, owned: bool) {
    let mut state = STATE.write();
    if let Some(o) = state.files.items_mut().iter_mut().find(|o| o.file == file) {
        o.owned = owned;
    }
}

/// The guest side of [`Io`] for an open file.
struct Guest(GuestPtr<MmioInfo>);

impl Io for Guest {
    fn send(&mut self, file: &mut File, msg: u32, a: u64, b: u64) -> i32 {
        store(self.0, file);
        let r = send(self.0, msg, nt_types::narrow(a), nt_types::narrow(b));
        *file = File::load(&self.0.read());
        r as u32 as i32
    }
    fn copy(&mut self, dst: u64, src: u64, len: u64) {
        ptr::copy(dst, src, len);
    }
    fn grow(&mut self, buffer: u64, len: u32) -> Option<u64> {
        // Fixed or moveable: a buffer the program gave with a growth in
        // `adwInfo[0]` came from GlobalAlloc (documented).
        let g = HGlobal::from_wide(k::GlobalHandle(GuestPtr::new(buffer)));
        if g.is_null() {
            return None;
        }
        k::GlobalUnlock(g);
        let (g, grown) = GlobalBlock::borrowed(g.wide(), |b| b.reallocate(GMEM_MOVEABLE, u64::from(len)))?;
        let p = k::GlobalLock(HGlobal::from_wide(g));
        (grown && p != 0).then_some(p)
    }
    fn scratch(&self) -> u64 {
        self.0.add(1).addr()
    }
    fn load(&mut self, src: u64, out: &mut [u8]) {
        ptr::read_bytes_into(GuestPtr::new(src), out);
    }
    fn store(&mut self, dst: u64, bytes: &[u8]) {
        ptr::write_bytes(GuestPtr::new(dst), bytes);
    }
}

/// `f` into the file's `MMIOINFO`.
fn store(file: GuestPtr<MmioInfo>, f: &File) {
    let mut i = file.read();
    f.save(&mut i);
    file.write(i);
}

/// Send `msg` to the procedure that `info` names.
fn send(info: GuestPtr<MmioInfo>, msg: u32, a: Ptr, b: Ptr) -> Ptr {
    let proc = nt_types::wide(field!(info, MmioInfo.proc).read());
    if proc == 0 {
        return 0;
    }
    GuestFn::<IoProc>::new(proc).call((info, msg, a, b))
}

/// Run `work` on the open file `h`; `bad` for another value.
fn on<R>(h: HMmio, bad: R, work: impl FnOnce(&mut Guest, &mut File) -> R) -> R {
    let Some(Open { file, .. }) = opened(h) else { return bad };
    let mut f = File::load(&file.read());
    let r = work(&mut Guest(file), &mut f);
    store(file, &f);
    r
}

// ------------------------------------------------------------ names

/// The NUL-terminated UTF-16 of the name; its length. `None` when it is too
/// long or cannot be converted.
fn read_name(name: Str, out: &mut [u16; PATH]) -> Option<usize> {
    match name {
        Str::Ansi(name) => {
            let n = k::MultiByteToWideChar(CP_ACP, 0, name, -1, units_mut(out), PATH as i32);
            (n > 0).then(|| n as usize - 1)
        }
        Str::Wide(name) => strings::copy_in(name, out),
    }
}

/// `src`'s first `n` units in the ANSI code page into the `len` bytes at
/// `dst`; false when they do not fit.
fn to_ansi(src: &[u16], n: i32, dst: GuestPtr<u8>, len: usize) -> bool {
    let (default, used) = (GuestPtr::null(), GuestPtr::null());
    k::WideCharToMultiByte(CP_ACP, 0, units(src), n, dst, len as i32, default, used) > 0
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
                to_ansi(u, -1, GuestPtr::of(&mut b).cast(), 2 * PATH);
                Name::Ansi(b)
            }
        }
    }
    /// The name as a message's argument.
    fn arg(&self) -> Ptr {
        match self {
            Name::None => 0,
            Name::Wide(u) => units(u).arg(),
            Name::Ansi(b) => nt_types::narrow(b.as_ptr() as u64),
        }
    }
}

/// `path` (NUL-terminated) into the caller's name buffer.
fn write_name(name: Str, path: &[u16]) -> bool {
    let n = path.iter().position(|&c| c == 0).unwrap_or(path.len());
    if n >= CALLER_PATH {
        return false;
    }
    match name {
        Str::Ansi(name) => to_ansi(path, n as i32 + 1, name, CALLER_PATH),
        Str::Wide(name) => {
            strings::copy_out(name, &path[..n]);
            true
        }
    }
}

// ------------------------------------------------------------ the I/O procedures

/// The `DOS ` procedure with ANSI names, which `mmioInstallIOProcA` finds.
extern "system" fn dos_proc_a(info: GuestPtr<MmioInfo>, msg: u32, a: Ptr, b: Ptr) -> Ptr {
    dos(info, msg, a, b, false)
}

/// And with UTF-16 names, which winmm's own opens use.
extern "system" fn dos_proc_w(info: GuestPtr<MmioInfo>, msg: u32, a: Ptr, b: Ptr) -> Ptr {
    dos(info, msg, a, b, true)
}

fn dos(info: GuestPtr<MmioInfo>, msg: u32, a: Ptr, b: Ptr, wide: bool) -> Ptr {
    nt_types::narrow(i64::from(dos_message(info, msg, nt_types::wide(a), nt_types::wide(b), wide)) as u64)
}

/// The `DOS ` procedure: a file whose handle is in `adwInfo[0]`. `a` and `b`
/// are what `msg` says: names, a buffer and its size, a position.
fn dos_message(i: GuestPtr<MmioInfo>, msg: u32, a: u64, b: u64, wide: bool) -> i32 {
    let handle = || Handle::from_wide(GuestSlice::from(field!(i, MmioInfo.info)).get(0).into());
    let disk = field!(i, MmioInfo.disk_offset);
    let mut n = 0u32;
    match msg {
        m::MMIOM_OPEN if a == 0 => {
            // The handle the program put there, at its own position.
            let at = k::SetFilePointer(handle(), 0, GuestPtr::null(), m::SEEK_CUR);
            if at == u32::MAX {
                return m::MMIOERR_INVALIDFILE as i32;
            }
            disk.write(at as i32);
            0
        }
        m::MMIOM_OPEN => {
            let mut path = [0u16; PATH];
            if read_name(Str::at(a, wide), &mut path).is_none() {
                return m::MMIOERR_INVALIDFILE as i32;
            }
            let (access, share, disposition) = m::open_mode(field!(i, MmioInfo.flags).read());
            let (path, normal) = (units(&path), FILE_ATTRIBUTE_NORMAL);
            let h = Handle::from_wide(k::CreateFileW(path, access, share, 0, disposition, normal, Handle::NULL));
            if h == INVALID_HANDLE_VALUE || h.is_null() {
                return m::file_error(ptr::last_error(), m::MMIOERR_INVALIDFILE) as i32;
            }
            GuestSlice::from(field!(i, MmioInfo.info)).set(0, h.wide() as u32);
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
            let (buffer, done) = (GuestPtr::<u8>::new(a), GuestPtr::of(&mut n));
            let ok = if msg == m::MMIOM_READ {
                k::ReadFile(handle(), buffer, b as u32, done, 0)
            } else {
                k::WriteFile(handle(), buffer, b as u32, done, 0)
            };
            if ok == 0 {
                return -1;
            }
            disk.write(disk.read().wrapping_add(n as i32));
            n as i32
        }
        m::MMIOM_SEEK => {
            let at = k::SetFilePointer(handle(), a as u32 as i32, GuestPtr::null(), b as u32);
            if at == u32::MAX {
                return -1;
            }
            disk.write(at as i32);
            at as i32
        }
        m::MMIOM_RENAME => {
            let (mut old, mut new) = ([0u16; PATH], [0u16; PATH]);
            let named = |at: u64, path: &mut [u16; PATH]| at != 0 && read_name(Str::at(at, wide), path).is_some();
            if a == 0 || b == 0 || !named(a, &mut old) || !named(b, &mut new) {
                return m::MMIOERR_FILENOTFOUND as i32;
            }
            if k::MoveFileW(units(&old), units(&new)) == 0 {
                return m::file_error(ptr::last_error(), m::MMIOERR_CANNOTOPEN) as i32;
            }
            0
        }
        _ => 0,
    }
}

/// The `MEM ` procedure: the buffer is the file, so it has nothing to read,
/// write or seek itself.
extern "system" fn mem_proc(_info: GuestPtr<MmioInfo>, msg: u32, _a: Ptr, _b: Ptr) -> Ptr {
    match msg {
        m::MMIOM_READ | m::MMIOM_WRITE | m::MMIOM_WRITEFLUSH | m::MMIOM_SEEK => nt_types::narrow(u64::MAX),
        m::MMIOM_RENAME => m::MMIOERR_FILENOTFOUND as Ptr,
        _ => 0,
    }
}

/// The procedure installed for `code`, the last one first; else winmm's.
fn find_proc(code: u32, wide: bool) -> Option<Proc> {
    let installed = STATE.read().procs.items().iter().rev().find(|p| p.code == code).copied();
    installed.or_else(|| {
        let (at, wide) = match code {
            m::FOURCC_DOS => (if wide { f!(dos_proc_w) } else { f!(dos_proc_a) }, wide),
            m::FOURCC_MEM => (f!(mem_proc), true),
            _ => return None,
        };
        Some(Proc { code, at: GuestFn::new(at), wide })
    })
}

/// `mmioInstallIOProc*(fccIOProc, pIOProc, dwFlags)`: the address of the
/// procedure installed, removed or found, or 0.
pub fn install(code: u32, proc: u64, flags: u32, wide: bool) -> u64 {
    if flags & m::MMIO_FINDPROC != 0 {
        return find_proc(code, wide).map_or(0, |p| p.at.addr());
    }
    let mut state = STATE.write();
    if flags & m::MMIO_REMOVEPROC != 0 {
        let at = state.procs.items().iter().rposition(|p| p.code == code);
        return at.map_or(0, |at| state.procs.items_mut().remove(at).at.addr());
    }
    if flags & m::MMIO_INSTALLPROC == 0 || proc == 0 || state.procs.items_mut().try_reserve(1).is_err() {
        return 0;
    }
    state.procs.items_mut().push(Proc { code, at: GuestFn::new(proc), wide });
    proc
}

/// The procedure `mmioOpen` and `mmioRename` use, as documented: the
/// caller's, the one of its code, the one the name's extension asks for,
/// and else a file on disk. `None`: a code no procedure is installed for.
fn choose(i: &MmioInfo, name: Option<&[u16]>, wide: bool) -> Option<Proc> {
    let given = nt_types::wide(i.proc);
    if given != 0 {
        // Its buffer is an ordinary one, whatever the code says.
        let code = if i.proc_code == m::FOURCC_MEM { 0 } else { i.proc_code };
        return Some(Proc { code, at: GuestFn::new(given), wide });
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
fn about_name(name: Str, path: &[u16; PATH], flags: u32) -> Result<HMmio, u32> {
    const TRUE: HMmio = HMmio::from_wide(1);
    let temp = flags & m::MMIO_GETTEMP != 0;
    if flags & m::MMIO_DELETE != 0 && !temp {
        return if k::DeleteFileW(units(path)) != 0 {
            Ok(TRUE)
        } else {
            Err(m::file_error(ptr::last_error(), m::MMIOERR_FILENOTFOUND))
        };
    }
    let mut full = [0u16; PATH];
    let mut part = GuestPtr::<u16>::null();
    let n = k::GetFullPathNameW(units(path), PATH as u32, units_mut(&mut full), GuestPtr::of(&mut part)) as usize;
    if temp {
        // The name is a directory and a prefix; without a directory, the
        // temporary one.
        let mut prefix = [0u16; 4];
        let mut dir = [0u16; PATH];
        let separator = |c: &u16| b"\\/:".iter().any(|&b| u16::from(b) == *c);
        if n != 0 && n < PATH && path.iter().any(separator) {
            let head = if part.is_null() { n } else { ((part.addr() - units(&full).addr()) / 2) as usize };
            dir[..head].copy_from_slice(&full[..head]);
            prefix[..3].copy_from_slice(&[0, 1, 2].map(|i| full.get(head + i).copied().unwrap_or(0)));
        } else {
            k::GetTempPathW(PATH as u32, units_mut(&mut dir));
            prefix[..3].copy_from_slice(&path[..3]);
        }
        let mut temp = [0u16; PATH];
        if k::GetTempFileNameW(units(&dir), units(&prefix), 0, units_mut(&mut temp)) == 0 {
            return Err(m::MMIOERR_FILENOTFOUND);
        }
        return if write_name(name, &temp) {
            Ok(HMmio::from_wide(MMSYSERR_NOERROR.into()))
        } else {
            k::DeleteFileW(units(&temp));
            Err(m::MMIOERR_FILENOTFOUND)
        };
    }
    if n == 0 || n >= PATH {
        return Err(m::MMIOERR_INVALIDFILE);
    }
    if flags & m::MMIO_EXIST != 0 {
        let a = k::GetFileAttributesW(units(&full));
        if a == INVALID_FILE_ATTRIBUTES || a & FILE_ATTRIBUTE_DIRECTORY != 0 {
            return Err(m::MMIOERR_FILENOTFOUND);
        }
    }
    if write_name(name, &full) { Ok(TRUE) } else { Err(m::MMIOERR_OUTOFMEMORY) }
}

/// `mmioOpen*(pszFileName, pmmioinfo, fdwOpen)`.
pub fn open(name: Str, info: GuestPtr<MmioInfo>, flags: u32) -> HMmio {
    let given = if info.is_null() { MmioInfo::default() } else { info.read() };
    let r = open_file(name, &given, flags);
    if !info.is_null() {
        field!(info, MmioInfo.error).write(r.err().unwrap_or(0));
    }
    r.unwrap_or_else(|e| {
        let temp = !name.is_null() && flags & m::MMIO_GETTEMP != 0;
        if temp { HMmio::from_wide(e.into()) } else { HMmio::NULL }
    })
}

fn open_file(name: Str, given: &MmioInfo, flags: u32) -> Result<HMmio, u32> {
    let mut path = [0u16; PATH];
    let n = if name.is_null() { Some(0) } else { read_name(name, &mut path) };
    let n = n.ok_or(m::MMIOERR_INVALIDFILE)?;
    if flags & (m::MMIO_DELETE | m::MMIO_PARSE | m::MMIO_EXIST | m::MMIO_GETTEMP) != 0 {
        return if name.is_null() { Err(m::MMIOERR_INVALIDFILE) } else { about_name(name, &path, flags) };
    }
    let proc = choose(given, (!name.is_null()).then_some(&path[..n]), name.is_wide()).ok_or(m::MMIOERR_CANNOTOPEN)?;
    let room = HeapBlock::new_zeroed(size_of::<MmioInfo>() as u64 + SCRATCH).ok_or(m::MMIOERR_OUTOFMEMORY)?;
    let file = GuestPtr::<MmioInfo>::new(room.addr());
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
        proc: nt_types::narrow(proc.at.addr()),
        task: given.task,
        info: given.info,
        handle: file.arg(),
        ..MmioInfo::default()
    };
    f.save(&mut i);
    file.write(i);
    let listed = {
        let mut state = STATE.write();
        let listed = state.files.items_mut().try_reserve(1).is_ok();
        if listed {
            state.files.items_mut().push(Open { file, wide: proc.wide, owned: mine.is_some() });
        }
        listed
    };
    let r = if listed {
        // The list's now: `discard` frees it.
        mine.map(GlobalBlock::into_raw);
        let name = Name::new((!name.is_null()).then_some(&path), proc.wide);
        send(file, m::MMIOM_OPEN, name.arg(), 0) as u32
    } else {
        m::MMIOERR_OUTOFMEMORY
    };
    if r != 0 {
        discard(file);
        return Err(r);
    }
    // An adopted handle begins at its own position.
    let disk = field!(file, MmioInfo.disk_offset).read();
    field!(file, MmioInfo.buffer_offset).write(disk);
    Ok(HMmio::from_wide(room.into_raw()))
}

/// Take `file` off the list and free its buffer if it is winmm's.
fn discard(file: GuestPtr<MmioInfo>) {
    let o = {
        let mut state = STATE.write();
        let at = state.files.items().iter().position(|o| o.file == file);
        at.map(|at| state.files.items_mut().swap_remove(at))
    };
    if o.is_some_and(|o| o.owned) {
        drop(GlobalBlock::from_raw(nt_types::wide(field!(file, MmioInfo.buffer).read())));
    }
}

/// `mmioClose(hmmio, fuClose)`: the file is gone whatever is answered, the
/// first error of the last write and the procedure's close.
pub fn close(h: HMmio, flags: u32) -> u32 {
    let Some(Open { file, .. }) = opened(h) else { return MMSYSERR_INVALHANDLE };
    let flushed = flush(h, 0);
    let closed = send(file, m::MMIOM_CLOSE, flags as Ptr, 0) as u32;
    discard(file);
    drop(HeapBlock::from_raw(file.addr()));
    if flushed != 0 { flushed } else { closed }
}

/// `mmioRename*(pszFileName, pszNewFileName, pmmioinfo, fdwRename)`.
pub fn rename(old: Str, new: Str, info: GuestPtr<MmioInfo>) -> u32 {
    let (mut from, mut to) = ([0u16; PATH], [0u16; PATH]);
    if old.is_null() || new.is_null() {
        return MMSYSERR_INVALPARAM;
    }
    let (Some(n), Some(_)) = (read_name(old, &mut from), read_name(new, &mut to)) else {
        return m::MMIOERR_INVALIDFILE;
    };
    let mut i = if info.is_null() { MmioInfo::default() } else { info.read() };
    let Some(proc) = choose(&i, Some(&from[..n]), old.is_wide()) else { return m::MMIOERR_CANNOTOPEN };
    i.proc_code = proc.code;
    i.proc = nt_types::narrow(proc.at.addr());
    let (from, to) = (Name::new(Some(&from), proc.wide), Name::new(Some(&to), proc.wide));
    send(GuestPtr::of(&mut i), m::MMIOM_RENAME, from.arg(), to.arg()) as u32
}

// ------------------------------------------------------------ an open file

/// `mmioRead(hmmio, pch, cch)`.
pub fn read(h: HMmio, dst: GuestPtr<u8>, n: i32) -> i32 {
    on(h, -1, |io, f| m::read(io, f, dst.addr(), n))
}

/// `mmioWrite(hmmio, pch, cch)`.
pub fn write(h: HMmio, src: GuestPtr<u8>, n: i32) -> i32 {
    on(h, -1, |io, f| m::write(io, f, src.addr(), n))
}

/// `mmioSeek(hmmio, lOffset, iOrigin)`.
pub fn seek(h: HMmio, offset: i32, origin: u32) -> i32 {
    on(h, -1, |io, f| m::seek(io, f, offset, origin))
}

/// `mmioFlush(hmmio, fuFlush)`.
pub fn flush(h: HMmio, flags: u32) -> u32 {
    on(h, MMSYSERR_INVALHANDLE, |io, f| code(m::flush(io, f, flags & m::MMIO_EMPTYBUF != 0)))
}

/// `mmioGetInfo(hmmio, pmmioinfo, fuInfo)`.
pub fn get_info(h: HMmio, info: GuestPtr<MmioInfo>) -> u32 {
    let Some(Open { file, .. }) = opened(h) else { return MMSYSERR_INVALHANDLE };
    if info.is_null() {
        return MMSYSERR_INVALPARAM;
    }
    info.write(file.read());
    MMSYSERR_NOERROR
}

/// `mmioSetInfo(hmmio, pmmioinfo, fuInfo)`: what `mmioGetInfo` gave, as the
/// program changed it: the pointers it moved, `MMIO_DIRTY`, the procedure.
pub fn set_info(h: HMmio, info: GuestPtr<MmioInfo>) -> u32 {
    let Some(o) = opened(h) else { return MMSYSERR_INVALHANDLE };
    if info.is_null() {
        return MMSYSERR_INVALPARAM;
    }
    let (old, mut i) = (o.file.read(), info.read());
    i.handle = old.handle;
    if i.proc == 0 {
        i.proc = find_proc(i.proc_code, o.wide).map_or(old.proc, |p| nt_types::narrow(p.at.addr()));
    }
    if o.owned && i.buffer != old.buffer {
        drop(GlobalBlock::from_raw(nt_types::wide(old.buffer)));
        own(o.file, false);
    }
    o.file.write(i);
    MMSYSERR_NOERROR
}

/// `mmioAdvance(hmmio, pmmioinfo, fuAdvance)`: on the program's copy of the
/// pointers, if it gives one, which then gets the new ones.
pub fn advance(h: HMmio, info: GuestPtr<MmioInfo>, flags: u32) -> u32 {
    on(h, MMSYSERR_INVALHANDLE, |io, f| {
        if !info.is_null() {
            let theirs = File::load(&info.read());
            f.flags = theirs.flags;
            f.next = theirs.next;
            f.end_read = theirs.end_read;
        }
        let r = code(m::advance(io, f, flags & m::MMIO_WRITE != 0));
        if !info.is_null() {
            store(io.0, f);
            info.write(io.0.read());
        }
        r
    })
}

/// `mmioSetBuffer(hmmio, pchBuffer, cchBuffer, fuBuffer)`: the program's
/// buffer, one of winmm's for NULL, none for a size of 0. A memory file's
/// own buffer is resized, and one the program gives is its new contents
/// (inferred).
pub fn set_buffer(h: HMmio, buffer: GuestPtr<u8>, len: i32) -> u32 {
    let Some(o) = opened(h) else { return MMSYSERR_INVALHANDLE };
    let Ok(len) = u32::try_from(len) else { return MMSYSERR_INVALPARAM };
    on(h, MMSYSERR_INVALHANDLE, |io, f| {
        if f.memory && buffer.is_null() {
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
        let mine = if buffer.is_null() && len != 0 { GlobalBlock::new(u64::from(len)) } else { None };
        let new = mine.as_ref().map_or(buffer.addr(), GlobalBlock::addr);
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
        own(o.file, mine.is_some());
        f.flags = f.flags & !m::MMIO_ALLOCBUF | if mine.is_some() { m::MMIO_ALLOCBUF } else { 0 };
        mine.map(GlobalBlock::into_raw);
        code(r)
    })
}

/// `mmioSendMessage(hmmio, uMsg, lParam1, lParam2)`.
pub fn send_message(h: HMmio, msg: u32, a: Ptr, b: Ptr) -> Ptr {
    let Some(Open { file, .. }) = opened(h) else { return MMSYSERR_INVALHANDLE as Ptr };
    send(file, msg, a, b)
}

/// `mmioStringToFOURCC*(sz, uFlags)`.
pub fn string_to_fourcc(s: Str, flags: u32) -> u32 {
    m::string_to_fourcc((0..4).map(|i| s.get(i)), flags & m::MMIO_TOUPPER != 0)
}

// ------------------------------------------------------------ chunks

/// Run `work` on the open file `h` and the program's chunk `ck`.
fn on_chunk(
    h: HMmio,
    ck: GuestPtr<MmCkInfo>,
    work: impl FnOnce(&mut Guest, &mut File, &mut MmCkInfo) -> Result<(), u32>,
) -> u32 {
    if ck.is_null() {
        return if opened(h).is_none() { MMSYSERR_INVALHANDLE } else { MMSYSERR_INVALPARAM };
    }
    on(h, MMSYSERR_INVALHANDLE, |io, f| {
        let mut c = ck.read();
        let r = work(io, f, &mut c);
        ck.write(c);
        code(r)
    })
}

/// `mmioDescend(hmmio, pmmcki, pmmckiParent, fuDescend)`.
pub fn descend(h: HMmio, ck: GuestPtr<MmCkInfo>, parent: GuestPtr<MmCkInfo>, flags: u32) -> u32 {
    let parent = (!parent.is_null()).then(|| parent.read());
    on_chunk(h, ck, |io, f, c| m::descend(io, f, c, parent.as_ref(), flags))
}

/// `mmioAscend(hmmio, pmmcki, fuAscend)`.
pub fn ascend(h: HMmio, ck: GuestPtr<MmCkInfo>) -> u32 {
    on_chunk(h, ck, m::ascend)
}

/// `mmioCreateChunk(hmmio, pmmcki, fuCreate)`.
pub fn create_chunk(h: HMmio, ck: GuestPtr<MmCkInfo>, flags: u32) -> u32 {
    on_chunk(h, ck, |io, f, c| m::create_chunk(io, f, c, flags))
}
