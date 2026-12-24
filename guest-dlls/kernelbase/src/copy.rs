//! The file copy of `CopyFileExW`, `CopyFile2` and `MoveFileWithProgressW`
//! (M9 Task 17, D302): 1 MiB chunks, each copied on the host by
//! `FSCTL_MINWINE_COPY_RANGE` (a read/write loop where that is refused),
//! with the progress routine or the `CopyFile2` messages between chunks on
//! the calling thread, the cancel flag read after each, and the cleanup
//! Windows does (native runs r1 and r2).

use core::mem::size_of;

use guest_common::field;
use guest_common::ptr::{self, Arg64, GuestPtr, Pod, addr_of, read_u32};
use nt_types::abi::{
    Copyfile2ChunkFinished, Copyfile2ChunkStarted, Copyfile2Message, Copyfile2StreamFinished, Copyfile2StreamStarted,
    DuplicateExtentsData,
};
use nt_types::file::{access as acc, attribute, fsctl, info_class as ic};
use nt_types::{NtStatus, Ptr, SPtr};

use crate::base::{self, IoStatusBlock, err};
use crate::file;
use crate::imports;
use crate::imports::HeapBlock;

/// The chunk Windows copies (r1: one call per 1 MiB).
const CHUNK: u64 = 1 << 20;

/// `COPY_FILE_*` flags Windows documents; any other bit is
/// `ERROR_INVALID_PARAMETER` (r1).
const VALID_FLAGS: u32 = 0x0000_0001 // FAIL_IF_EXISTS
    | 0x0000_0002 // RESTARTABLE
    | 0x0000_0004 // OPEN_SOURCE_FOR_WRITE
    | 0x0000_0008 // ALLOW_DECRYPTED_DESTINATION
    | 0x0000_0080 // DIRECTORY
    | 0x0000_0800 // COPY_SYMLINK
    | 0x0000_1000 // NO_BUFFERING
    | 0x0000_2000 // REQUEST_SECURITY_PRIVILEGES
    | 0x0000_4000 // RESUME_FROM_PAUSE
    | 0x0000_8000 // SKIP_ALTERNATE_STREAMS
    | 0x0004_0000 // NO_OFFLOAD
    | 0x0020_0000 // OPEN_AND_COPY_REPARSE_POINT
    | 0x0040_0000 // IGNORE_EDP_BLOCK
    | 0x0080_0000 // IGNORE_SOURCE_ENCRYPTION
    | 0x0200_0000 // DONT_REQUEST_DEST_WRITE_DAC
    | 0x0400_0000 // DISABLE_PRE_ALLOCATION
    | 0x0800_0000 // ENABLE_LOW_FREE_SPACE_MODE
    | 0x1000_0000 // REQUEST_COMPRESSED_TRAFFIC
    | 0x2000_0000; // ENABLE_SPARSE_COPY
pub const COPY_FILE_FAIL_IF_EXISTS: u32 = 1;

/// `ERROR_REQUEST_ABORTED`.
pub const REQUEST_ABORTED: u32 = 1235;
const SHARING_VIOLATION: u32 = 32;

/// `dwCallbackReason`.
const CALLBACK_CHUNK_FINISHED: u64 = 0;
const CALLBACK_STREAM_SWITCH: u64 = 1;
/// `PROGRESS_*`.
const PROGRESS_CANCEL: u32 = 1;
const PROGRESS_STOP: u32 = 2;
const PROGRESS_QUIET: u32 = 3;

/// `COPYFILE2_MESSAGE_TYPE`.
const C2_CHUNK_STARTED: u32 = 1;
const C2_CHUNK_FINISHED: u32 = 2;
const C2_STREAM_STARTED: u32 = 3;
const C2_STREAM_FINISHED: u32 = 4;

/// Who hears about the copy.
#[derive(Clone, Copy)]
pub enum Reporter {
    None,
    /// `CopyFileEx`'s `LPPROGRESS_ROUTINE` and its `lpData`.
    Ex {
        routine: u64,
        data: u64,
    },
    /// `CopyFile2`'s `PCOPYFILE2_PROGRESS_ROUTINE` and its context.
    Two {
        routine: u64,
        context: u64,
    },
}

/// What the routine asked for.
#[derive(PartialEq, Eq)]
enum Next {
    Go,
    /// Fail with `ERROR_REQUEST_ABORTED` and delete the destination.
    Cancel,
    /// Fail with `ERROR_REQUEST_ABORTED` and leave the destination
    /// (`PROGRESS_STOP` at the first call, r1).
    Stop,
}

struct Copy {
    rep: Reporter,
    cancel: u64,
    src: u64,
    dst: u64,
    size: u64,
    msg: Option<HeapBlock>,
}

impl Copy {
    /// `CopyFileEx`'s routine with `reason` after `done` bytes.
    fn call_ex(&mut self, reason: u64, done: u64, first: bool) -> Next {
        let Reporter::Ex { routine, data } = self.rep else { return Next::Go };
        if routine == 0 {
            return Next::Go;
        }
        // `LPPROGRESS_ROUTINE`: four `LARGE_INTEGER`s (8 bytes each on any
        // stack), two `DWORD`s, two `HANDLE`s and the `LPVOID`.
        type Routine = extern "system" fn(Arg64, Arg64, Arg64, Arg64, u32, u32, Ptr, Ptr, Ptr) -> u32;
        let (size, done) = (Arg64(self.size), Arg64(done));
        let (src, dst, data) = (nt_types::narrow(self.src), nt_types::narrow(self.dst), nt_types::narrow(data));
        let r = ptr::GuestFn::<Routine>::new(routine).call((size, done, size, done, 1, reason as u32, src, dst, data));
        match r {
            PROGRESS_CANCEL => Next::Cancel,
            PROGRESS_STOP if first => Next::Stop,
            PROGRESS_STOP => Next::Cancel,
            PROGRESS_QUIET => {
                self.rep = Reporter::None;
                Next::Go
            }
            // PROGRESS_CONTINUE, and any other value (r1).
            _ => Next::Go,
        }
    }

    /// One `CopyFile2` message of `kind`, whose `Info` arm `info` makes
    /// from the stream number (1) and the two handles. The message is
    /// zeroed whole first, so every byte the arm leaves out is zero.
    fn message<I: Pod>(&mut self, kind: u32, info: impl FnOnce(u32, SPtr, SPtr) -> I) -> Next {
        const { assert!(size_of::<I>() <= size_of::<[u64; 9]>()) };
        let Reporter::Two { routine, context } = self.rep else { return Next::Go };
        if routine == 0 {
            return Next::Go;
        }
        let Some(m) = self.msg.as_ref().map(|b| GuestPtr::<Copyfile2Message>::new(b.addr())) else {
            return Next::Go;
        };
        m.write(Copyfile2Message { message_type: kind, ..Default::default() });
        field!(m, Copyfile2Message.info).cast::<I>().write(info(
            1,
            nt_types::narrow(self.src),
            nt_types::narrow(self.dst),
        ));
        match ptr::call2(routine, m.addr(), context) as u32 {
            // COPYFILE2_PROGRESS_CANCEL and _STOP (r1: both delete).
            1 | 2 => Next::Cancel,
            3 => {
                self.rep = Reporter::None;
                Next::Go
            }
            _ => Next::Go,
        }
    }

    fn stream_finished(&mut self, done: u64) {
        let size = self.size;
        self.message(C2_STREAM_FINISHED, |stream_number, source_file, destination_file| Copyfile2StreamFinished {
            stream_number,
            source_file,
            destination_file,
            stream_size: size,
            stream_bytes_transferred: done,
            total_file_size: size,
            total_bytes_transferred: done,
            ..Default::default()
        });
    }

    /// Is `*pbCancel` (`*pfCancel`) set?
    fn cancelled(&self) -> bool {
        self.cancel != 0 && read_u32(self.cancel) != 0
    }
}

/// Copy `[off, off + n)`: on the host, or through a read and a write.
/// Returns the bytes copied (fewer at the source's end) or the status.
fn chunk(src: u64, dst: u64, off: u64, n: u64, buf: &mut Option<HeapBlock>) -> Result<u64, u32> {
    let mut input = DuplicateExtentsData {
        file_handle: nt_types::narrow(src),
        _pad0: Default::default(),
        source_file_offset: off as i64,
        target_file_offset: off as i64,
        byte_count: n as i64,
    };
    let mut iosb = IoStatusBlock::default();
    let s = imports::NtFsControlFile(
        dst,
        0,
        0,
        0,
        addr_of(&mut iosb),
        fsctl::MINWINE_COPY_RANGE,
        addr_of(&mut input),
        size_of::<DuplicateExtentsData>() as u32,
        0,
        0,
    );
    if s == 0 {
        return Ok(nt_types::wide(iosb.information));
    }
    if s != NtStatus::INVALID_DEVICE_REQUEST.to_raw() {
        return Err(s);
    }
    // Refused (not two host files): read and write.
    if buf.is_none() {
        *buf = Some(HeapBlock::new(CHUNK).ok_or(NtStatus::NO_MEMORY.to_raw())?);
    }
    let b = buf.as_ref().expect("allocated").addr();
    let mut at = off as i64;
    let mut iosb = IoStatusBlock::default();
    let s = imports::NtReadFile(src, 0, 0, 0, addr_of(&mut iosb), b, n as u32, addr_of(&mut at), 0);
    if s == NtStatus::END_OF_FILE.to_raw() {
        return Ok(0);
    }
    if !NtStatus(s).is_success() {
        return Err(s);
    }
    let got = iosb.information;
    let mut at = off as i64;
    let mut iosb = IoStatusBlock::default();
    let s = imports::NtWriteFile(dst, 0, 0, 0, addr_of(&mut iosb), b, nt_types::wide(got) as u32, addr_of(&mut at), 0);
    if !NtStatus(s).is_success() {
        return Err(s);
    }
    Ok(nt_types::wide(got))
}

/// The source's file id and an existing destination's: the same file
/// through any alias is a sharing violation (r1).
fn same_file(src: u64, to: u64) -> bool {
    let probe = file::CreateFileW(nt_types::narrow(to), acc::FILE_READ_ATTRIBUTES, 7, 0, 3, 0, 0);
    if probe == base::INVALID_HANDLE_VALUE {
        return false;
    }
    let a = file::query::<1>(src, ic::FILE_INTERNAL_INFORMATION);
    let b = file::query::<1>(probe, ic::FILE_INTERNAL_INFORMATION);
    base::close(probe);
    matches!((a, b), (Ok(x), Ok(y)) if x == y)
}

/// The copy. `Err` is the Win32 error to report (the last error is set by
/// the caller).
pub fn copy_file(from: u64, to: u64, flags: u32, rep: Reporter, cancel: u64) -> Result<(), u32> {
    if flags & !VALID_FLAGS != 0 {
        return Err(err::INVALID_PARAMETER);
    }
    // The source: read, sharing read, write and delete (r1, r2).
    let src = file::CreateFileW(nt_types::narrow(from), acc::GENERIC_READ, 7, 0, 3, 0x0800_0000, 0);
    if src == base::INVALID_HANDLE_VALUE {
        return Err(ptr::last_error());
    }
    let r = copy_open(src, to, flags, rep, cancel);
    base::close(src);
    r
}

fn copy_open(src: u64, to: u64, flags: u32, rep: Reporter, cancel: u64) -> Result<(), u32> {
    let basic = file::query::<5>(src, ic::FILE_BASIC_INFORMATION).map_err(base::nt_error)?;
    let standard = file::query::<3>(src, ic::FILE_STANDARD_INFORMATION).map_err(base::nt_error)?;
    let size = standard[1];
    if same_file(src, to) {
        return Err(SHARING_VIOLATION);
    }
    // The copy's attributes: the source's, with ARCHIVE, without the
    // sparse and not-indexed flags (r1, r2); READONLY once the data is in.
    let attrs = ((basic[4] as u32) & !(attribute::DIRECTORY | attribute::SPARSE_FILE | 0x2000 | attribute::NORMAL))
        | attribute::ARCHIVE;
    let creation = if flags & COPY_FILE_FAIL_IF_EXISTS != 0 { 1 } else { 2 };
    // The destination: write, sharing read and write, no delete (r1, r2).
    let dst =
        file::CreateFileW(nt_types::narrow(to), acc::GENERIC_WRITE, 3, 0, creation, attrs & !attribute::READONLY, 0);
    if dst == base::INVALID_HANDLE_VALUE {
        return Err(ptr::last_error());
    }
    let msg = match rep {
        Reporter::Two { .. } => HeapBlock::new(size_of::<Copyfile2Message>() as u64),
        _ => None,
    };
    let mut c = Copy { rep, cancel, src, dst, size, msg };
    let r = run(&mut c);
    let keep = match r {
        Ok(()) => {
            let mut times = [0, 0, basic[2], 0, attrs as u64];
            file::set_info(dst, ic::FILE_BASIC_INFORMATION, addr_of(&mut times), 40);
            true
        }
        Err((_, Next::Stop)) => true,
        Err(_) => false,
    };
    base::close(dst);
    if !keep {
        crate::fileops::DeleteFileW(nt_types::narrow(to));
    }
    r.map_err(|(e, _)| e)
}

/// The size, the first call, the chunks and their calls.
fn run(c: &mut Copy) -> Result<(), (u32, Next)> {
    let abort = |next: Next| (REQUEST_ABORTED, next);
    let mut eof = c.size;
    let s = file::set_info(c.dst, ic::FILE_END_OF_FILE_INFORMATION, addr_of(&mut eof), 8);
    if !NtStatus(s).is_success() {
        return Err((base::nt_error(s), Next::Cancel));
    }
    let size = c.size;
    let mut next = c.call_ex(CALLBACK_STREAM_SWITCH, 0, true);
    if next == Next::Go {
        next = c.message(C2_STREAM_STARTED, |stream_number, source_file, destination_file| Copyfile2StreamStarted {
            stream_number,
            source_file,
            destination_file,
            stream_size: size,
            total_file_size: size,
            ..Default::default()
        });
    }
    if next == Next::Go && c.cancelled() {
        next = Next::Cancel;
    }
    if next != Next::Go {
        c.stream_finished(0);
        return Err(abort(next));
    }
    let mut buf = None;
    let mut done = 0u64;
    let mut number = 0u64;
    while done < size {
        let n = (size - done).min(CHUNK);
        // The chunk size a started chunk reports: 1 MiB, or the whole file
        // when it is smaller (r1: 5 for a 5-byte file, 1 MiB for the 1-byte
        // last chunk of a larger one).
        let mut next =
            c.message(C2_CHUNK_STARTED, |stream_number, source_file, destination_file| Copyfile2ChunkStarted {
                stream_number,
                source_file,
                destination_file,
                chunk_number: number,
                chunk_size: CHUNK.min(size),
                stream_size: size,
                total_file_size: size,
                ..Default::default()
            });
        if next == Next::Go && c.cancelled() {
            next = Next::Cancel;
        }
        if next != Next::Go {
            c.stream_finished(0);
            return Err(abort(next));
        }
        let got = match chunk(c.src, c.dst, done, n, &mut buf) {
            Ok(got) => got,
            Err(s) => return Err((base::nt_error(s), Next::Cancel)),
        };
        if got == 0 {
            break;
        }
        done += got;
        let mut next = c.call_ex(CALLBACK_CHUNK_FINISHED, done, false);
        if next == Next::Go {
            next =
                c.message(C2_CHUNK_FINISHED, |stream_number, source_file, destination_file| Copyfile2ChunkFinished {
                    stream_number,
                    source_file,
                    destination_file,
                    chunk_number: number,
                    chunk_size: got,
                    stream_size: size,
                    stream_bytes_transferred: done,
                    total_file_size: size,
                    total_bytes_transferred: done,
                    ..Default::default()
                });
        }
        if next == Next::Go && c.cancelled() {
            next = Next::Cancel;
        }
        if next != Next::Go {
            c.stream_finished(0);
            return Err(abort(next));
        }
        number += 1;
    }
    c.stream_finished(done);
    Ok(())
}
